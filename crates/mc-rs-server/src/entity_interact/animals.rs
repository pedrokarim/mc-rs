//! Animaux : nourrir (amour, croissance, soin), apprivoiser, assis/debout, tondre, traire,
//! teindre, nommer, laisse, selle et coffre.
//!
//! Effets relevés sur BDS 1.26.52.3 : ActorEvent 57 (manger, donnée = id de l'objet << 16),
//! drapeau InLove et ActorEvent 21 (cœurs) répétés, ActorEvent 6/7 (apprivoisement raté ou
//! réussi), drapeau Tamed + clé 5 (propriétaire) + clé 3 (collier rouge, 14), drapeau Sitting,
//! drapeau Sheared + son « shear », drapeau Leashed + clé 37 + son « lead.leash », ActorEvent 63
//! et son « lead.unleash » au détachement.

use std::net::SocketAddr;

use mc_rs_proto::packets::player::{entity_flags, ItemStack, MetadataValue};
use mc_rs_proto::packets::telemetry::interaction_type;
use rand::Rng;

use super::plan;
use super::state::{keys, set_meta, types};
use super::Ctx;
use crate::mob_entities::{MobEntity, MobKind, BABY_GROW_TICKS, LOVE_TICKS};

/// Identifiants d'ActorEvent (gophertunnel `ActorEvent*`).
pub mod event {
    pub const TAMING_FAILED: u32 = 6;
    pub const TAMING_SUCCEEDED: u32 = 7;
    pub const LOVE_HEARTS: u32 = 21;
    pub const FEED: u32 = 57;
    pub const BABY_EAT: u32 = 60;
    pub const LEASH_DESTROYED: u32 = 63;
}

/// Intervalle des cœurs d'un animal en amour (BDS : environ 0,8 s), en ticks serveur.
const HEARTS_INTERVAL: u64 = 80;
/// Laisse : au-delà de 6 blocs le mob est tiré, au-delà de 10 elle casse (Java et Bedrock).
const LEASH_PULL: f32 = 6.0;
const LEASH_BREAK: f32 = 10.0;
/// Un petit nourri gagne 10 % de sa croissance (`minecraft:ageable`, `grow_up` 0.1).
const GROW_PER_FEED: u32 = BABY_GROW_TICKS / 10;
/// Chevaux sauvages : durée avant de désarçonner (environ 2 s) et gain de tempérament.
pub const BUCK_TICKS: u32 = 200;
const TEMPER_STEP: u32 = 5;

/// Effet d'un repas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeedEffect {
    Love,
    Grow,
    Heal,
}

/// Pile d'objets par nom, avec le bloc des objets-blocs (comme `/give`).
pub fn stack(name: &str, count: u16) -> Option<ItemStack> {
    let id = crate::item_registry::network_id(name)?;
    let block = crate::inventory::item_to_block(id)
        .map(|b| b as i32)
        .unwrap_or(0);
    Some(ItemStack::new(id, count, block))
}

/// Nourrit un mob avec l'objet `item_id`. Ne touche qu'à l'état du mob.
pub fn feed(mob: &mut MobEntity, item_id: i32) -> Option<FeedEffect> {
    let name = crate::item_registry::item_name_by_id(item_id)?;
    if !plan::eats(mob.kind, name) || !plan::can_eat(mob) {
        return None;
    }
    if mob.baby {
        mob.baby_age = (mob.baby_age + GROW_PER_FEED).min(BABY_GROW_TICKS);
        return Some(FeedEffect::Grow);
    }
    let tame_required = matches!(mob.kind, MobKind::Wolf | MobKind::Cat);
    if mob.kind.is_breedable()
        && mob.in_love == 0
        && mob.breed_cooldown == 0
        && (!tame_required || mob.state.owner.is_some())
    {
        mob.in_love = LOVE_TICKS;
        mob.base.set_entity_flag(entity_flags::IN_LOVE, true);
        return Some(FeedEffect::Love);
    }
    Some(FeedEffect::Heal)
}

/// Tond un mouton (laine de sa couleur, 1 à 3) ou une meuh-champignon (5 champignons ; la
/// conversion en vache est faite par l'appelant). `None` si rien à tondre.
pub fn shear(mob: &mut MobEntity) -> Option<Vec<ItemStack>> {
    match mob.kind {
        MobKind::Sheep if !mob.sheared && !mob.baby => {
            mob.sheared = true;
            mob.base.set_entity_flag(entity_flags::SHEARED, true);
            let color = plan::COLOR_NAMES[usize::from(mob.state.color.min(15))];
            let count = rand::thread_rng().gen_range(1..=3);
            Some(
                stack(&format!("minecraft:{color}_wool"), count)
                    .into_iter()
                    .collect(),
            )
        }
        MobKind::Mooshroom if !mob.baby => {
            let brown = super::state::meta_int(&mob.base, keys::VARIANT) == Some(1);
            let name = if brown {
                "minecraft:brown_mushroom"
            } else {
                "minecraft:red_mushroom"
            };
            Some(stack(name, 5).into_iter().collect())
        }
        _ => None,
    }
}

/// Un petit hérite d'un de ses parents : couleur du mouton, propriétaire des animaux apprivoisés.
pub fn inherit_from_parents(baby: &mut MobEntity, a: Option<&MobEntity>, b: Option<&MobEntity>) {
    let parent = if rand::thread_rng().gen_bool(0.5) {
        a.or(b)
    } else {
        b.or(a)
    };
    let Some(parent) = parent else {
        return;
    };
    baby.base.properties = crate::entity_properties::born(
        baby.kind.actor_type(),
        &parent.base.properties,
        &mut rand::thread_rng(),
    );
    if baby.kind == MobKind::Sheep {
        baby.state.color = parent.state.color;
        set_meta(
            &mut baby.base,
            keys::COLOR,
            types::BYTE,
            MetadataValue::Byte(parent.state.color),
        );
    }
    if let Some(owner) = a.and_then(|p| p.state.owner).or(parent.state.owner) {
        baby.state.owner = Some(owner);
        baby.base.set_entity_flag(entity_flags::TAMED, true);
        set_meta(
            &mut baby.base,
            keys::OWNER,
            types::LONG,
            MetadataValue::Long(owner),
        );
    }
}

/// Données d'ActorEvent « manger » : identifiant de l'objet dans les 16 bits de poids fort (BDS).
fn eat_data(item_id: i32) -> i32 {
    item_id << 16
}

fn player_unique(ctx: &Ctx, addr: SocketAddr) -> i64 {
    ctx.connections
        .get(&addr)
        .map(|c| c.entity_unique_id)
        .unwrap_or(-1)
}

pub fn on_feed(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let held = ctx.held(addr);
    let unique = player_unique(ctx, addr);
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    let Some(effect) = feed(mob, held.id) else {
        return;
    };
    if effect == FeedEffect::Love {
        mob.state.love_cause = Some(unique);
    }
    ctx.consume_held(addr, 1);
    match effect {
        FeedEffect::Love => {
            ctx.actor_event(target, event::FEED, eat_data(held.id));
            ctx.sync_mob(target, keys::FLAG_KEYS);
            ctx.actor_event(target, event::LOVE_HEARTS, 0);
        }
        FeedEffect::Grow => ctx.actor_event(target, event::BABY_EAT, eat_data(held.id)),
        FeedEffect::Heal => {
            ctx.actor_event(target, event::FEED, eat_data(held.id));
            if let Some(bytes) = ctx.mobs.heal(target, 2.0) {
                ctx.send_dimension(
                    ctx.mobs.get(target).map(|m| m.base.dimension).unwrap_or(0),
                    mc_rs_proto::packets::packet_id::UPDATE_ATTRIBUTES,
                    &bytes,
                );
            }
        }
    }
}

/// Pose l'état « apprivoisé par `owner` » et ses métadonnées.
pub fn set_tamed(mob: &mut MobEntity, owner: i64) {
    mob.state.owner = Some(owner);
    mob.base.set_entity_flag(entity_flags::TAMED, true);
    mob.base.set_entity_flag(entity_flags::ANGRY, false);
    set_meta(
        &mut mob.base,
        keys::OWNER,
        types::LONG,
        MetadataValue::Long(owner),
    );
    if mob.kind == MobKind::Wolf {
        // Collier rouge (BDS : clé 3 = 14).
        mob.state.color = 14;
        set_meta(
            &mut mob.base,
            keys::COLOR,
            types::BYTE,
            MetadataValue::Byte(14),
        );
    }
    if matches!(
        mob.kind,
        MobKind::Horse | MobKind::Donkey | MobKind::Mule | MobKind::Llama
    ) {
        // Inventaire du cheval (BDS : clé 44 = 12, clé 45 = 2).
        set_meta(
            &mut mob.base,
            keys::CONTAINER_TYPE,
            types::BYTE,
            MetadataValue::Byte(12),
        );
        set_meta(
            &mut mob.base,
            keys::CONTAINER_SIZE,
            types::INT,
            MetadataValue::Int(2),
        );
    }
}

pub fn on_tame(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let unique = player_unique(ctx, addr);
    let held = ctx.held(addr);
    ctx.consume_held(addr, 1);
    // Une chance sur trois par objet (loup : os, chat : poisson, perroquet : graines).
    let success = rand::thread_rng().gen_range(0..3) == 0;
    let Some(parrot) = ctx.mobs.get(target).map(|m| m.kind == MobKind::Parrot) else {
        return;
    };
    // Each seed given to a parrot sends a Feeding statistic, and the one that tames it a Taming statistic after the
    // ActorEvent 57 (BDS 1.26.70.3, `succes/perroquet-apprivoise`).
    // shortcut: a wolf or a cat being tamed sends no statistic, not measured on BDS; to measure with a bone and a fish.
    if parrot {
        ctx.send_interaction(addr, target, interaction_type::FEEDING);
    }
    if !success {
        if parrot {
            // Relevé `ptame` (BDS 1.26.70.3) : chaque graine donne l'ActorEvent 57, puis 6 ou 7.
            ctx.actor_event(target, event::FEED, eat_data(held.id));
        }
        ctx.actor_event(target, event::TAMING_FAILED, 0);
        return;
    }
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    set_tamed(mob, unique);
    if matches!(mob.kind, MobKind::Wolf | MobKind::Cat) {
        mob.state.sitting = true;
        mob.base.set_entity_flag(entity_flags::SITTING, true);
        mob.base.velocity = [0.0; 3];
    }
    if parrot {
        // Le perroquet : ActorEvent 57 et 7, puis un SetActorData des seuls drapeaux et du propriétaire.
        ctx.actor_event(target, event::FEED, eat_data(held.id));
        ctx.send_interaction(addr, target, interaction_type::TAMING);
        ctx.actor_event(target, event::TAMING_SUCCEEDED, 0);
        ctx.sync_mob(target, &[keys::FLAGS, keys::OWNER]);
        return;
    }
    ctx.sync_mob(
        target,
        &[
            keys::FLAGS,
            keys::COLOR,
            keys::OWNER,
            keys::CONTAINER_TYPE,
            keys::CONTAINER_SIZE,
            keys::FLAGS_TWO,
        ],
    );
    ctx.actor_event(target, event::TAMING_SUCCEEDED, 0);
}

pub fn on_sit(ctx: &mut Ctx, target: u64, sit: bool) {
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    mob.state.sitting = sit;
    mob.base.set_entity_flag(entity_flags::SITTING, sit);
    mob.base.velocity = [0.0; 3];
    ctx.sync_mob(target, keys::FLAG_KEYS);
}

pub fn on_shear(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    let Some(drops) = shear(mob) else {
        return;
    };
    let (kind, position, yaw, dimension) = (
        mob.kind,
        mob.base.position,
        mob.base.yaw,
        mob.base.dimension,
    );
    ctx.mob_sound(target, "shear");
    if kind == MobKind::Mooshroom {
        // La meuh-champignon tondue devient une vache.
        if let Some(old) = ctx.mobs.remove(target) {
            crate::broadcast_entity_remove_culled(
                ctx.connections,
                ctx.raknet,
                old.base.entity_unique_id,
                &old.remove_packet(),
            );
            let mut cow = MobEntity::spawn(MobKind::Cow, position);
            cow.base.yaw = yaw;
            cow.base.dimension = old.base.dimension;
            ctx.mobs.insert(cow);
        }
    } else {
        ctx.sync_mob(target, keys::FLAG_KEYS);
    }
    for item in drops {
        ctx.drop_item(dimension, position, item);
    }
    let _ = addr; // shortcut: les cisailles ne s'usent pas, à brancher sur `durability` avec les outils.
}

pub fn on_milk(ctx: &mut Ctx, addr: SocketAddr, _target: u64, stew: bool) {
    let name = if stew {
        "minecraft:mushroom_stew"
    } else {
        "minecraft:milk_bucket"
    };
    if let Some(item) = stack(name, 1) {
        ctx.exchange_held(addr, item);
    }
}

pub fn on_dye(ctx: &mut Ctx, addr: SocketAddr, target: u64, color: u8) {
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    mob.state.color = color;
    set_meta(
        &mut mob.base,
        keys::COLOR,
        types::BYTE,
        MetadataValue::Byte(color),
    );
    ctx.consume_held(addr, 1);
    ctx.send_interaction(addr, target, interaction_type::COLORING);
    ctx.sync_mob(target, &[keys::COLOR]);
}

pub fn on_name(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let held = ctx.held(addr);
    let Some(name) = plan::name_tag_text(&held) else {
        return;
    };
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    mob.state.custom_name = Some(name.clone());
    mob.base.display_name = name.clone();
    set_meta(
        &mut mob.base,
        keys::NAME,
        types::STRING,
        MetadataValue::String(name),
    );
    mob.base
        .set_entity_flag(entity_flags::CAN_SHOW_NAMETAG, true);
    ctx.consume_held(addr, 1);
    ctx.sync_mob(target, &[keys::FLAGS, keys::NAME, keys::FLAGS_TWO]);
}

pub fn on_leash(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let unique = player_unique(ctx, addr);
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    mob.state.leash_holder = Some(unique);
    mob.base.set_entity_flag(entity_flags::LEASHED, true);
    set_meta(
        &mut mob.base,
        keys::LEASH_HOLDER,
        types::LONG,
        MetadataValue::Long(unique),
    );
    ctx.consume_held(addr, 1);
    ctx.send_interaction(addr, target, interaction_type::LEASHING);
    ctx.sync_mob(target, &[keys::FLAGS, keys::LEASH_HOLDER, keys::FLAGS_TWO]);
    ctx.mob_sound(target, "lead.leash");
}

/// Détache un mob ; la laisse tombe au sol si `drop`.
pub fn unleash(ctx: &mut Ctx, target: u64, drop: bool) {
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    if mob.state.leash_holder.take().is_none() {
        return;
    }
    mob.base.set_entity_flag(entity_flags::LEASHED, false);
    set_meta(
        &mut mob.base,
        keys::LEASH_HOLDER,
        types::LONG,
        MetadataValue::Long(-1),
    );
    let (dimension, position) = (mob.base.dimension, mob.base.position);
    ctx.sync_mob(target, &[keys::FLAGS, keys::LEASH_HOLDER, keys::FLAGS_TWO]);
    ctx.actor_event(target, event::LEASH_DESTROYED, 0);
    ctx.mob_sound(target, "lead.unleash");
    if drop && ctx.rule("doEntityDrops") {
        if let Some(lead) = stack("minecraft:lead", 1) {
            ctx.drop_item(dimension, position, lead);
        }
    }
}

pub fn on_saddle(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    mob.state.saddled = true;
    mob.base.set_entity_flag(entity_flags::SADDLED, true);
    ctx.consume_held(addr, 1);
    ctx.sync_mob(target, keys::FLAG_KEYS);
    ctx.mob_sound(target, "saddle");
}

pub fn on_chest(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    mob.state.chested = true;
    mob.state.chest_items = vec![ItemStack::AIR; super::entity_inventory::CHEST_SLOTS];
    mob.base.set_entity_flag(entity_flags::CHESTED, true);
    ctx.consume_held(addr, 1);
    ctx.sync_mob(target, keys::FLAG_KEYS);
}

/// Le cheval sauvage tente d'accepter son cavalier ; sinon il le désarçonne après
/// [`BUCK_TICKS`]. Renvoie `true` s'il est apprivoisé.
pub fn try_tame_by_riding(mob: &mut MobEntity, rider: i64) -> bool {
    let roll = rand::thread_rng().gen_range(0..100);
    if roll < mob.state.temper {
        set_tamed(mob, rider);
        return true;
    }
    mob.state.temper = (mob.state.temper + TEMPER_STEP).min(100);
    mob.state.buck_timer = BUCK_TICKS;
    false
}

pub fn tick(ctx: &mut Ctx, server_tick: u64) {
    // Naissances : son « born » du petit (BDS 1.26.66.1, `BabyMob` vrai), drapeaux des parents,
    // et 1 à 7 points d'expérience pour le joueur qui a nourri.
    let births = std::mem::take(&mut ctx.mobs.births);
    for (baby, a, b) in births {
        let cause = [a, b]
            .iter()
            .filter_map(|id| ctx.mobs.get(*id))
            .find_map(|m| m.state.love_cause);
        let position = ctx.mobs.get(a).map(|m| (m.base.dimension, m.base.position));
        for parent in [a, b] {
            if let Some(m) = ctx.mobs.get_mut(parent) {
                m.state.love_cause = None;
            }
            ctx.sync_mob(parent, keys::FLAG_KEYS);
        }
        if let (Some(_), Some((dim, pos))) = (cause, position) {
            let xp = rand::thread_rng().gen_range(1..=7);
            ctx.drop_xp(dim, pos, xp);
        }
        ctx.mob_sound(baby, "born");
    }

    if server_tick.is_multiple_of(HEARTS_INTERVAL) {
        let lovers: Vec<u64> = ctx
            .mobs
            .all()
            .filter(|m| m.in_love > 0)
            .map(|m| m.base.entity_runtime_id)
            .collect();
        for id in lovers {
            ctx.actor_event(id, event::LOVE_HEARTS, 0);
        }
    }

    // Laisses : traction au-delà de 6 blocs, rupture au-delà de 10.
    let leashed: Vec<(u64, i64, [f32; 3], i32)> = ctx
        .mobs
        .all()
        .filter_map(|m| {
            m.state.leash_holder.map(|h| {
                (
                    m.base.entity_runtime_id,
                    h,
                    m.base.position,
                    m.base.dimension,
                )
            })
        })
        .collect();
    for (id, holder, pos, dim) in leashed {
        // Porteur parti : BDS 1.26.66.1 garde la laisse (relevé après déconnexion, sauvegarde et reconnexion),
        // le mob attend sans être tiré.
        let Some(holder_conn) = ctx
            .player_addr(holder)
            .and_then(|a| ctx.connections.get(&a))
        else {
            continue;
        };
        let holder_pos = (holder_conn.current_dimension == dim).then_some(holder_conn.position);
        let Some(hp) = holder_pos else {
            unleash(ctx, id, true);
            continue;
        };
        // Position réseau du joueur = yeux ; la laisse tient à la main (≈ 0,8 sous les yeux).
        let (dx, dy, dz) = (hp[0] - pos[0], hp[1] - 0.8 - pos[1], hp[2] - pos[2]);
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if dist > LEASH_BREAK {
            unleash(ctx, id, true);
        } else if dist > LEASH_PULL {
            if let Some(m) = ctx.mobs.get_mut(id) {
                let pull = ((dist - LEASH_PULL) * 0.02).min(0.08);
                m.base.velocity[0] = dx / dist * pull * 5.0;
                m.base.velocity[2] = dz / dist * pull * 5.0;
                if dy > 0.5 && m.base.on_ground {
                    m.base.velocity[1] = 0.1;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str) -> i32 {
        crate::item_registry::network_id(name).expect(name)
    }

    #[test]
    fn feeding_sets_love_then_refuses_until_cooldown() {
        let mut cow = MobEntity::spawn(MobKind::Cow, [0.0, 64.0, 0.0]);
        assert_eq!(
            feed(&mut cow, item("minecraft:wheat")),
            Some(FeedEffect::Love)
        );
        assert!(cow.base.metadata.iter().any(|(k, _, v)| *k == 0
            && matches!(v, MetadataValue::Long(f) if f & entity_flags::IN_LOVE != 0)));
        // Déjà en amour et en pleine santé : refusé.
        assert_eq!(feed(&mut cow, item("minecraft:wheat")), None);
        // Mauvaise nourriture.
        let mut pig = MobEntity::spawn(MobKind::Pig, [0.0, 64.0, 0.0]);
        assert_eq!(feed(&mut pig, item("minecraft:wheat")), None);
        assert_eq!(
            feed(&mut pig, item("minecraft:carrot")),
            Some(FeedEffect::Love)
        );
    }

    #[test]
    fn feeding_a_baby_speeds_growth() {
        let mut calf = MobEntity::spawn_baby(MobKind::Cow, [0.0, 64.0, 0.0]);
        assert_eq!(
            feed(&mut calf, item("minecraft:wheat")),
            Some(FeedEffect::Grow)
        );
        assert_eq!(calf.baby_age, GROW_PER_FEED);
    }

    #[test]
    fn wolves_breed_only_when_tamed() {
        let mut wolf = MobEntity::spawn(MobKind::Wolf, [0.0, 64.0, 0.0]);
        assert_eq!(feed(&mut wolf, item("minecraft:beef")), None);
        set_tamed(&mut wolf, 7);
        assert_eq!(
            feed(&mut wolf, item("minecraft:beef")),
            Some(FeedEffect::Love)
        );
        assert_eq!(wolf.state.owner, Some(7));
        assert_eq!(
            super::super::state::meta_int(&wolf.base, keys::COLOR),
            Some(14)
        );
    }

    #[test]
    fn shearing_drops_wool_of_the_sheep_color() {
        let mut sheep = MobEntity::spawn(MobKind::Sheep, [0.0, 64.0, 0.0]);
        sheep.state.color = 14;
        let drops = shear(&mut sheep).expect("tonte");
        assert_eq!(drops[0].id, item("minecraft:red_wool"));
        assert!((1..=3).contains(&drops[0].count));
        assert!(shear(&mut sheep).is_none(), "déjà tondu");
    }

    #[test]
    fn wild_horse_temper_grows_until_tamed() {
        let mut horse = MobEntity::spawn(MobKind::Horse, [0.0, 64.0, 0.0]);
        let mut tries = 0;
        while !try_tame_by_riding(&mut horse, 3) {
            assert_eq!(horse.state.buck_timer, BUCK_TICKS);
            tries += 1;
            assert!(tries < 40, "le tempérament finit par atteindre 100");
        }
        assert_eq!(horse.state.owner, Some(3));
        assert_eq!(
            super::super::state::meta_int(&horse.base, keys::CONTAINER_SIZE),
            Some(2)
        );
    }
}

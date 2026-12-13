//! Allay, relevé sur BDS 1.26.70.3 (`allay.json` de BDS, scénarios `allay-fetch` et `allay-fetch2` de 18-MOB-AI) :
//! objet donné d'un clic, ramassage des objets pareils (`pickup_items`), retour au propriétaire et lancer
//! (`go_and_give_items_to_owner`), suivi du propriétaire (`follow_owner`).
//!
//! Ce module choisit la marche et la pose dans `Memory::routine` ; le vol est dans `ai::allay`. Il tourne avant le
//! tick des mobs : les distances sont celles de la position du tick précédent, comme les mesures faites sur BDS.

use std::net::SocketAddr;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{entity_flags, ItemStack, MetadataValue, TakeItemActor};

use super::state::{keys, set_meta, types};
use super::Ctx;
use crate::ai::memory::Routine;
use crate::item_entities::PendingItemEntitySpawn;
use crate::mob_entities::MobKind;

/// Vitesse de `pickup_items` (`speed_multiplier`) et de `go_and_give_items_to_owner` et `follow_owner`.
const PICKUP_SPEED: f32 = 6.0;
const OWNER_SPEED: f32 = 8.0;
/// Recherche d'objets de `pickup_items` : `max_dist` et `search_height`.
const SEARCH_RANGE: f32 = 32.0;
const SEARCH_HEIGHT: f32 = 32.0;
/// Ramassage : relevé sur trois objets, pris quand l'allay est passé de 2,73 ou 2,83 à 2,61, 2,54 ou 2,36 blocs
/// de l'objet (`goal_radius` 2,2 compté après le pas du tick).
const PICKUP_REACH: f32 = 2.7;
/// Lancer : relevé sur trois lancers, quand l'allay passe de 3,04 à 3,07 blocs des yeux du joueur à 2,63 à 2,89.
const THROW_REACH: f32 = 3.0;
/// L'objet lancé part 0,665 bloc au-dessus des pieds de l'allay (position réseau, centre de l'objet), soit 0,54 pour
/// ses pieds, à 0,2 bloc par tick vers un point 3,36 blocs au-dessus des pieds du joueur (3,25 à 3,44 relevés).
const THROW_HEIGHT: f32 = 0.54;
const THROW_AIM: f32 = 3.36;
const THROW_SPEED: f32 = 0.2;
/// `pickup_item_delay` : 3 s sans ramasser après un lancer.
const PICKUP_COOLDOWN: u32 = 60;
/// `follow_owner` : départ au-delà de 16 blocs, arrêt de la poussée à 4.
const FOLLOW_START: f32 = 16.0;
const FOLLOW_STOP: f32 = 4.0;
/// Clé du son d'ambiance (`ambient_sound_interval`) : `ambient.tame` tant qu'il tient un objet.
const SOUND_EVENT_KEY: u32 = 110;

/// État de l'allay porté par `MobState`.
// shortcut: la réserve (`chest_items[0]`) n'est ni sauvegardée ni lâchée à la mort, et le bloc musical
// (`stay_near_noteblock`, `go_and_give_items_to_noteblock`) n'est pas porté ; à reprendre avec un relevé de BDS
// sur un allay tué en portant des objets et sur un allay près d'un bloc musical joué.
#[derive(Clone, Debug, Default)]
pub struct AllayState {
    /// Ticks restants de `pickup_item_delay`.
    pub cooldown: u32,
    /// `follow_owner` en cours.
    pub following: bool,
}

/// Le clic donne l'objet tenu à un allay qui n'a rien, ou reprend celui de l'allay les mains vides.
pub fn can_interact(held: &ItemStack, allay_hand: Option<&ItemStack>) -> bool {
    held.is_air() != allay_hand.is_none_or(|item| item.is_air())
}

/// Clic droit sur un allay (`minecraft:interact`, `give_item` et `take_item`). Relevé : MobEquipment, bras du
/// joueur, son `item_given` (ou `item_taken`), puis drapeau USING_ITEM et propriétaire (clé 5) ; le son d'ambiance
/// change au tick suivant.
pub fn on_interact(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let held = ctx.held(addr);
    let Some(unique) = ctx.connections.get(&addr).map(|c| c.entity_unique_id) else {
        return;
    };
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    let taken = mob.equipment.mainhand.take().filter(|item| !item.is_air());
    let owner = if taken.is_some() {
        None
    } else {
        mob.equipment.mainhand = Some(ItemStack {
            count: 1,
            ..held.clone()
        });
        Some(unique)
    };
    mob.state.owner = owner;
    mob.base
        .set_entity_flag(entity_flags::USING_ITEM, owner.is_some());
    set_meta(
        &mut mob.base,
        keys::OWNER,
        types::LONG,
        MetadataValue::Long(owner.unwrap_or(-1)),
    );
    let equipment = mob.equipment.mainhand_packet(target);
    let unique_mob = mob.base.entity_unique_id;
    ctx.send_viewers(unique_mob, packet_id::MOB_EQUIPMENT, &equipment);
    ctx.swing_interact(addr, target);
    if let Some(item) = taken {
        ctx.mob_sound(target, "item_taken");
        give_player(ctx, addr, item);
    } else {
        ctx.consume_held(addr, 1);
        ctx.mob_sound(target, "item_given");
    }
    ctx.sync_mob(target, &[keys::FLAGS, keys::OWNER]);
}

/// Rend un objet au joueur : dans son inventaire (la pile pareille d'abord, comme BDS), sinon à ses pieds.
fn give_player(ctx: &mut Ctx, addr: SocketAddr, item: ItemStack) {
    let Some(conn) = ctx.connections.get_mut(&addr) else {
        return;
    };
    if !conn
        .inventory_manager
        .add_item_to_main(&mut conn.inventory, item.clone())
    {
        let (dimension, position) = (conn.current_dimension, conn.position);
        ctx.drop_item(dimension, position, item);
    }
}

/// Ce que fait l'allay ce tick.
enum Goal {
    /// Errance (`random_hover`).
    Hover,
    /// Objet au sol à ramasser (identifiant d'exécution).
    Fetch(u64),
    /// Rendre ce qu'il porte au propriétaire (adresse du joueur).
    Give(SocketAddr),
    /// Rejoindre le propriétaire.
    Follow(SocketAddr),
}

/// Un tick de jeu des allays.
pub fn tick(ctx: &mut Ctx) {
    let allays: Vec<u64> = ctx
        .mobs
        .all()
        .filter(|m| m.kind == MobKind::Allay)
        .map(|m| m.base.entity_runtime_id)
        .collect();
    for id in allays {
        tick_allay(ctx, id);
    }
}

fn tick_allay(ctx: &mut Ctx, id: u64) {
    let Some(mob) = ctx.mobs.get_mut(id) else {
        return;
    };
    let liked = mob.equipment.mainhand.clone().filter(|item| !item.is_air());
    let sound = if liked.is_some() {
        "ambient.tame"
    } else {
        "ambient"
    };
    let sound_changed = set_meta(
        &mut mob.base,
        SOUND_EVENT_KEY,
        types::STRING,
        MetadataValue::String(sound.into()),
    );
    let state = &mut mob.state.allay;
    state.cooldown = state.cooldown.saturating_sub(1);
    let (cooldown, following) = (state.cooldown, state.following);
    let (position, dimension) = (mob.base.position, mob.base.dimension);
    let stash = mob
        .state
        .chest_items
        .first()
        .filter(|item| !item.is_air())
        .cloned();
    let owner = mob.state.owner;
    if sound_changed {
        ctx.sync_mob(id, &[SOUND_EVENT_KEY]);
    }

    // Propriétaire présent dans la dimension de l'allay : adresse et position des yeux.
    let owner = owner
        .and_then(|unique| ctx.player_addr(unique))
        .and_then(|addr| {
            let conn = ctx.connections.get(&addr)?;
            (conn.current_dimension == dimension && conn.is_alive())
                .then_some((addr, conn.position))
        });
    let goal = match (&liked, owner) {
        (None, _) | (_, None) => Goal::Hover,
        (Some(liked), Some((addr, eyes))) => {
            let room = stash
                .as_ref()
                .is_none_or(|item| item.count < max_stack(item));
            let fetch = (cooldown == 0 && room)
                .then(|| nearest_item(ctx, liked, stash.as_ref(), position, dimension))
                .flatten();
            let distance = distance(position, eyes);
            match fetch {
                Some(item) => Goal::Fetch(item),
                None if stash.is_some() => Goal::Give(addr),
                None if distance > FOLLOW_START || (following && distance > FOLLOW_STOP) => {
                    Goal::Follow(addr)
                }
                None => Goal::Hover,
            }
        }
    };

    let routine = match goal {
        Goal::Hover => None,
        Goal::Fetch(item_id) => {
            let Some(item) = ctx.items.all().find(|i| i.entity_runtime_id == item_id) else {
                return;
            };
            let at = item.position;
            if distance(position, at) <= PICKUP_REACH {
                pick_up(ctx, id, item_id);
            }
            Some(routine_to(at, PICKUP_SPEED, None))
        }
        Goal::Give(addr) => {
            let eyes = ctx.connections.get(&addr).map(|c| c.position);
            let Some(eyes) = eyes else {
                return;
            };
            if distance(position, eyes) < THROW_REACH {
                throw_to(ctx, id, eyes);
            }
            Some(routine_to(eyes, OWNER_SPEED, None))
        }
        Goal::Follow(addr) => {
            let eyes = ctx.connections.get(&addr).map(|c| c.position);
            eyes.map(|eyes| routine_to(eyes, OWNER_SPEED, Some(FOLLOW_STOP)))
        }
    };
    if let Some(mob) = ctx.mobs.get_mut(id) {
        mob.state.allay.following = matches!(goal, Goal::Follow(_));
    }
    ctx.mobs.set_routine(id, routine);
}

fn routine_to(at: [f32; 3], speed: f32, stop: Option<f32>) -> Routine {
    Routine {
        target: Some(at.map(f64::from)),
        speed,
        look: None,
        stop_sq: stop.map(|s| f64::from(s * s)),
    }
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3)
        .map(|axis| (a[axis] - b[axis]).powi(2))
        .sum::<f32>()
        .sqrt()
}

/// Même objet que celui tenu (`pickup_same_items_as_in_hand`) et que celui déjà porté.
fn same_item(a: &ItemStack, b: &ItemStack) -> bool {
    a.id == b.id && a.meta == b.meta && a.extra_data == b.extra_data
}

/// Objet au sol le plus proche que l'allay peut prendre, dans la boîte de recherche de `pickup_items`.
fn nearest_item(
    ctx: &Ctx,
    liked: &ItemStack,
    stash: Option<&ItemStack>,
    position: [f32; 3],
    dimension: i32,
) -> Option<u64> {
    ctx.items
        .all()
        .filter(|item| {
            item.dimension == dimension
                && same_item(&item.item, liked)
                && stash.is_none_or(|s| same_item(&item.item, s))
                && (item.position[0] - position[0]).abs() <= SEARCH_RANGE
                && (item.position[2] - position[2]).abs() <= SEARCH_RANGE
                && (item.position[1] - position[1]).abs() <= SEARCH_HEIGHT
        })
        .min_by(|a, b| distance(a.position, position).total_cmp(&distance(b.position, position)))
        .map(|item| item.entity_runtime_id)
}

/// Ramassage : TakeItemActor (l'allay prend l'objet) et RemoveActor, comme le ramassage d'un joueur.
fn pick_up(ctx: &mut Ctx, id: u64, item_id: u64) {
    let room = {
        let Some(mob) = ctx.mobs.get(id) else {
            return;
        };
        let Some(item) = ctx.items.all().find(|i| i.entity_runtime_id == item_id) else {
            return;
        };
        let held = mob.state.chest_items.first().map_or(0, |s| s.count);
        max_stack(&item.item).saturating_sub(held)
    };
    let Some((removed, rest)) = ctx.items.take(item_id, room) else {
        return;
    };
    let take = TakeItemActor {
        item_actor_runtime_id: removed.entity_runtime_id,
        taker_actor_runtime_id: id,
    }
    .encode();
    let remove = removed.remove_packet();
    let viewers: Vec<SocketAddr> = ctx
        .connections
        .iter_mut()
        .filter(|(_, c)| c.is_in_game())
        .filter_map(|(addr, c)| {
            c.visible_entities
                .remove(&removed.entity_unique_id)
                .then_some(*addr)
        })
        .collect();
    for addr in viewers {
        ctx.send(addr, packet_id::TAKE_ITEM_ACTOR, &take);
        ctx.send(addr, packet_id::REMOVE_ACTOR, &remove);
    }
    if let Some(rest) = rest {
        crate::spawn_and_broadcast_item_entity(
            "allay",
            ctx.connections,
            ctx.raknet,
            ctx.items,
            rest,
        );
    }
    let taken = removed.item.count.min(room);
    let Some(mob) = ctx.mobs.get_mut(id) else {
        return;
    };
    match mob.state.chest_items.first_mut().filter(|s| !s.is_air()) {
        Some(stack) => stack.count += taken,
        None => {
            mob.state.chest_items = vec![ItemStack {
                count: taken,
                ..removed.item
            }];
        }
    }
}

fn max_stack(item: &ItemStack) -> u16 {
    crate::item_registry::item_name_by_id(item.id).map_or(64, crate::stack_sizes::max_stack_size)
}

/// Lancer vers le joueur de tout ce que l'allay porte, puis `pickup_item_delay`. Aucun son relevé sur BDS.
fn throw_to(ctx: &mut Ctx, id: u64, eyes: [f32; 3]) {
    let Some(mob) = ctx.mobs.get_mut(id) else {
        return;
    };
    let Some(item) = mob.state.chest_items.pop().filter(|item| !item.is_air()) else {
        return;
    };
    mob.state.chest_items.clear();
    mob.state.allay.cooldown = PICKUP_COOLDOWN;
    let [x, y, z] = mob.base.position;
    let from = [x, y + THROW_HEIGHT, z];
    let feet = eyes[1] - crate::connection::PLAYER_EYE_HEIGHT;
    let aim = [
        eyes[0] - from[0],
        feet + THROW_AIM - from[1],
        eyes[2] - from[2],
    ];
    let length = aim.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
    let spawn = PendingItemEntitySpawn {
        item,
        position: from,
        velocity: aim.map(|v| v / length * THROW_SPEED),
        dimension: mob.base.dimension,
        // Relevé : le joueur à 2,5 blocs l'attrape 0,31 à 0,41 s après le lancer.
        pickup_delay: 0,
    };
    crate::spawn_and_broadcast_item_entity("allay", ctx.connections, ctx.raknet, ctx.items, spawn);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirt(count: u16) -> ItemStack {
        ItemStack {
            id: 3,
            count,
            ..ItemStack::AIR
        }
    }

    #[test]
    fn interaction_gives_or_takes_back() {
        assert!(can_interact(&dirt(5), None));
        assert!(can_interact(&ItemStack::AIR, Some(&dirt(1))));
        assert!(!can_interact(&ItemStack::AIR, None));
        // Les deux mains pleines : rien (Java `Allay::mobInteract`).
        assert!(!can_interact(&dirt(5), Some(&dirt(1))));
    }
}

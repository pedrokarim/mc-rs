//! Ce qui relie un joueur au reste du serveur : envoi de sa boîte d'envoi ([`Outbox`]) aux
//! joueurs qui le voient, objets et orbes lâchés, messages, dégâts aux autres entités, et le coup
//! porté par un joueur (PMMP `Player::attackEntity`).

use std::collections::HashMap;
use std::net::SocketAddr;

use mc_rs_proto::packets::combat::{animate, animate_action, animate_with_data};
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::ItemStack;
use mc_rs_proto::packets::world::{LevelEvent, LevelSoundEvent};
use mc_rs_raknet::{RakNetServer, Reliability};
use rand::Rng;
use tracing::info;

use super::damage::{
    weakness_damage_multiplier, Attacker, AttackerKind, ChildProjectile, DamageCause,
    DamageModifier, DamageSource, DEFAULT_KNOCKBACK_VERTICAL_LIMIT,
};
use super::WorldRequest;
use crate::connection::Connection;
use crate::effects::{EffectInstance, EffectKind};
use crate::enchantments::EnchantmentKind;
use crate::item_entities::{ItemEntityManager, PendingItemEntitySpawn};
use crate::item_extra_data::enchantment_level;
use crate::mace;
use crate::mob_entities::{MobEntityManager, MobKind};
use crate::passive_entities::PassiveEntityManager;
use crate::projectile::ray::Aabb;
use crate::projectile::{trident, PLAYER_WIDTH};

/// Portée d'un coup au corps à corps (PMMP `Player::MAX_REACH_DISTANCE_ENTITY_INTERACTION`).
const MAX_REACH_ENTITY: f32 = 8.0;
/// Hauteur d'un joueur (PMMP `Human::getInitialSizeInfo`).
const PLAYER_HEIGHT: f32 = 1.8;

/// Ce dont le joueur a besoin pour agir sur le monde.
pub struct World<'a> {
    pub connections: &'a mut HashMap<SocketAddr, Connection>,
    pub raknet: &'a mut RakNetServer,
    pub item_entities: &'a mut ItemEntityManager,
    pub passive_entities: &'a mut PassiveEntityManager,
    pub mob_entities: &'a mut MobEntityManager,
}

fn send(
    conn: &mut Connection,
    raknet: &mut RakNetServer,
    addr: &SocketAddr,
    id: u32,
    payload: &[u8],
) {
    let pkt = conn.encode_compressed_packet(id, payload);
    let prep = conn.prepare_for_send(pkt);
    raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, true);
}

impl World<'_> {
    /// Vide la boîte d'envoi de chaque joueur : métadonnées et équipement changés, paquets pour
    /// lui et pour ceux qui le voient (joueurs en jeu de la même dimension), puis demandes au
    /// monde. Une demande peut en produire d'autres (épines) : quelques passes au plus.
    pub fn flush(&mut self) {
        for _ in 0..4 {
            let mut work = Vec::new();
            for (addr, conn) in self.connections.iter_mut() {
                if !conn.is_in_game() {
                    continue;
                }
                conn.flush_player_state();
                if !conn.player.out.is_empty() {
                    work.push((
                        *addr,
                        conn.current_dimension,
                        std::mem::take(&mut conn.player.out),
                    ));
                }
            }
            if work.is_empty() {
                return;
            }
            for (addr, dimension, out) in work {
                if let Some(conn) = self.connections.get_mut(&addr) {
                    for (id, payload) in &out.to_self {
                        send(conn, self.raknet, &addr, *id, payload);
                    }
                }
                if !out.to_viewers.is_empty() {
                    for (other_addr, other) in self.connections.iter_mut() {
                        if *other_addr == addr
                            || !other.is_in_game()
                            || other.current_dimension != dimension
                        {
                            continue;
                        }
                        for (id, payload) in &out.to_viewers {
                            send(other, self.raknet, other_addr, *id, payload);
                        }
                    }
                }
                for request in out.requests {
                    self.handle_request(dimension, request);
                }
            }
        }
    }

    fn handle_request(&mut self, dimension: i32, request: WorldRequest) {
        match request {
            WorldRequest::DropItem { stack, position } => {
                crate::spawn_and_broadcast_item_entity(
                    "player-drop",
                    self.connections,
                    self.raknet,
                    self.item_entities,
                    PendingItemEntitySpawn::with_scatter(stack, position).with_dimension(dimension),
                );
            }
            WorldRequest::ThrowItem {
                stack,
                position,
                direction,
                owner,
            } => {
                crate::spawn_and_broadcast_item_entity(
                    "player-drop",
                    self.connections,
                    self.raknet,
                    self.item_entities,
                    PendingItemEntitySpawn::with_throw(stack, position, direction)
                        .with_dimension(dimension)
                        .thrown_by(owner),
                );
            }
            WorldRequest::DropXp { position, amount } => {
                crate::spawn_and_broadcast_xp_orb(
                    self.connections,
                    self.raknet,
                    self.passive_entities,
                    dimension,
                    position,
                    amount,
                );
            }
            WorldRequest::BroadcastText(payload) => {
                crate::broadcast_packet_all(
                    self.connections,
                    self.raknet,
                    packet_id::TEXT,
                    &payload,
                );
            }
            WorldRequest::EffectReaction(reaction) => {
                self.mob_entities.effect_reactions.push(reaction);
            }
            WorldRequest::DamageEntity { runtime_id, source } => {
                let mut source = *source;
                self.damage_entity(runtime_id, &mut source);
            }
            WorldRequest::KnockBack {
                runtime_id,
                from,
                force,
                vertical_limit,
            } => match self.player_by_runtime_id(runtime_id) {
                Some(addr) => {
                    if let Some(conn) = self.connections.get_mut(&addr) {
                        let feet = conn.feet_position();
                        conn.knock_back(
                            feet[0] - from[0],
                            feet[2] - from[2],
                            force,
                            vertical_limit,
                        );
                    }
                }
                // Le recul des mobs a une composante verticale fixe de 0,4.
                None => self.mob_entities.apply_knockback(runtime_id, from, force),
            },
        }
    }

    fn player_by_runtime_id(&self, runtime_id: u64) -> Option<SocketAddr> {
        self.connections
            .iter()
            .find(|(_, c)| c.entity_runtime_id == runtime_id && c.is_in_game())
            .map(|(a, _)| *a)
    }

    /// Dégâts à une entité quelconque : un joueur passe par `Connection::attack`, un mob par son
    /// propre modèle (`MobEntityManager::apply_attack`, sans armure).
    pub fn damage_entity(&mut self, runtime_id: u64, source: &mut DamageSource) {
        if let Some(addr) = self.player_by_runtime_id(runtime_id) {
            if let Some(conn) = self.connections.get_mut(&addr) {
                conn.attack(source);
            }
            return;
        }
        if source.cancelled {
            return;
        }
        let attacker = source.attacker.as_ref().map(|a| a.runtime_id);
        // Coup annulé par le délai d'invulnérabilité du mob : `source.cancelled`, comme chez PMMP (ni
        // recul ni usure de l'arme).
        source.cancelled = !crate::apply_mob_hit_broadcast(
            self.mob_entities,
            self.connections,
            self.raknet,
            self.item_entities,
            crate::MobHit {
                runtime_id,
                damage: source.final_damage(),
                attacker_runtime_id: attacker,
                cause: source.cause,
                armor_breach: source.armor_breach,
            },
        );
    }

    /// L'auteur d'un coup venant d'un mob (`AttackerKind::Mob`), `None` si le mob n'existe plus.
    pub fn mob_attacker(&self, runtime_id: u64, position: [f32; 3]) -> Attacker {
        let actor_type = self
            .mob_entities
            .all()
            .find(|e| e.base.entity_runtime_id == runtime_id)
            .map(|e| e.kind.actor_type().to_string())
            .unwrap_or_default();
        Attacker {
            runtime_id,
            position,
            kind: AttackerKind::Mob { actor_type },
        }
    }

    /// Coup d'un mob sur un joueur : mêlée (`ENTITY_ATTACK`), flèche (`PROJECTILE`, avec le
    /// mouvement du projectile pour le recul) ou explosion (`ENTITY_EXPLOSION`). Vrai si le coup a porté.
    #[allow(clippy::too_many_arguments)]
    pub fn mob_hits_player(
        &mut self,
        attacker_runtime_id: u64,
        attacker_position: [f32; 3],
        target_runtime_id: u64,
        cause: DamageCause,
        damage: f32,
        projectile_motion: Option<[f32; 3]>,
        kinetic: Option<crate::ai::kinetic::Hit>,
    ) -> bool {
        let attacker = self.mob_attacker(attacker_runtime_id, attacker_position);
        let mut source = match projectile_motion {
            Some(motion) => DamageSource::by_child(
                Some(attacker),
                ChildProjectile {
                    is_trident: false,
                    motion,
                },
                damage,
            ),
            // Les mobs de mc-rs n'ont pas d'effets : ni Force ni Faiblesse.
            None => DamageSource::by_entity(attacker, cause, damage, 0, 0),
        };
        if let Some(hit) = kinetic {
            // cx-mounted-zombie-bds-01 : les reculs successifs portent aux ticks 119, 130, 141 et 152.
            source.attack_cooldown = 11;
            if !hit.knockback {
                source.knockback = 0.0;
            }
        }
        let Some(conn) = self
            .player_by_runtime_id(target_runtime_id)
            .and_then(|addr| self.connections.get_mut(&addr))
        else {
            return false;
        };
        conn.attack(&mut source);
        if !source.cancelled && kinetic.is_some() {
            let event = crate::combat_packets::encode_actor_event(
                attacker_runtime_id,
                crate::combat_packets::actor_event::KINETIC_DAMAGE_DEALT,
                1,
            );
            conn.player
                .out
                .to_all(mc_rs_proto::packets::packet_id::ACTOR_EVENT, event);
        }
        !source.cancelled
    }

    /// `Player::attackEntity`: melee hit of a player on another player or a mob.
    /// True if the hit landed.
    pub fn player_attack_entity(
        &mut self,
        attacker_addr: SocketAddr,
        target_runtime_id: u64,
    ) -> bool {
        let Some(attacker) = self.connections.get(&attacker_addr) else {
            return false;
        };
        if !attacker.is_alive() {
            return false;
        }
        let target_player = self
            .player_by_runtime_id(target_runtime_id)
            .filter(|a| *a != attacker_addr);
        let (target_feet, target_height, target_alive, target_kind, target_on_ground) =
            match target_player {
                Some(addr) => {
                    let t = &self.connections[&addr];
                    (
                        t.feet_position(),
                        PLAYER_HEIGHT,
                        t.is_alive(),
                        None,
                        t.on_ground,
                    )
                }
                None => match self.mob_entities.get(target_runtime_id) {
                    Some(mob) => (
                        mob.base.position,
                        mob.kind.size().1,
                        true,
                        Some(mob.kind),
                        mob.base.on_ground,
                    ),
                    None => return false,
                },
            };
        if !target_alive {
            return false;
        }

        let held = attacker.inventory.held_item().item.clone();
        let durable = crate::durability::durable_info(held.id);
        let is_trident = super::items::item_name(&held) == Some("minecraft:trident");
        let is_mace = mace::is_mace(super::items::item_name(&held));
        let spear = super::items::item_name(&held).and_then(crate::durability::spear_info);
        let attack_points = if is_trident {
            trident::MELEE_DAMAGE
        } else if is_mace {
            mace::ATTACK_POINTS
        } else if let Some(spear) = spear {
            spear.attack_points() as f32
        } else {
            durable.map_or(1, |d| d.attack_points()) as f32
        };
        // Java `MaceItem::canSmashAttack`: a fall of more than a block and a half, neither flying nor gliding.
        let fall = attacker.player.fall_distance;
        let smash =
            is_mace && !attacker.player.flying && !attacker.player.gliding && mace::can_smash(fall);
        let (strength, weakness) = attacker.attacker_effect_levels();
        let mut source = DamageSource::by_entity(
            attacker.as_attacker(),
            if smash {
                DamageCause::MaceSmash
            } else {
                DamageCause::EntityAttack
            },
            attack_points,
            strength,
            weakness,
        );
        source.armor_breach = mace::breach(enchantment_level(&held, EnchantmentKind::Breach));
        let wind_burst = if smash {
            enchantment_level(&held, EnchantmentKind::WindBurst)
        } else {
            0
        };
        source.disables_shield =
            durable.is_some_and(|d| d.tool_type == crate::durability::ToolType::Axe);
        if !can_interact(attacker, target_feet, MAX_REACH_ENTITY)
            || attacker.gamemode == 3
            || (target_player.is_some() && !attacker.game_rules.bool("pvp"))
        {
            source.cancelled = true;
        }

        // Sharpness, Smite and Bane of Arthropods raise the damage before armour.
        let sharpness = enchantment_level(&held, EnchantmentKind::Sharpness);
        let knockback_level = enchantment_level(&held, EnchantmentKind::Knockback);
        let fire_aspect = enchantment_level(&held, EnchantmentKind::FireAspect);
        let (smite, bane) = targeted_enchantment_levels(&held, target_kind);
        let impaling = if is_trident {
            enchantment_level(&held, EnchantmentKind::Impaling)
        } else {
            0
        };
        let impaling_bonus = if impaling > 0 {
            let width = target_kind.map_or(PLAYER_WIDTH, |kind| f64::from(kind.size().0));
            let feet = target_feet.map(f64::from);
            let body = Aabb::of_entity(feet, width, f64::from(target_height));
            // BDS keeps the half points for a throw, but rounds them in melee.
            attacker.chunk_cache.lock().map_or(0.0, |cache| {
                trident::impaling_bonus(impaling, &cache, feet, body).floor()
            })
        } else {
            0.0
        };
        let weapon_bonus = if sharpness > 0 {
            0.5 * (f32::from(sharpness) + 1.0)
        } else {
            0.0
        };
        source.set_modifier(
            DamageModifier::WeaponEnchantments,
            (weapon_bonus
                + targeted_damage_bonus(smite)
                + targeted_damage_bonus(bane)
                + impaling_bonus)
                * weakness_damage_multiplier(weakness),
        );
        if smash {
            let density = enchantment_level(&held, EnchantmentKind::Density);
            source.set_modifier(
                DamageModifier::Smash,
                mace::smash_bonus(fall) + mace::density_bonus(density, fall),
            );
        }
        if !attacker.is_sprinting
            && !attacker.player.flying
            && attacker.player.fall_distance > 0.0
            && !attacker.player.effects.has(EffectKind::Blindness)
            && !attacker.is_underwater()
        {
            let critical = source.final_damage() / 2.0;
            source.set_modifier(DamageModifier::Critical, critical);
        }
        let attacker_rid = attacker.entity_runtime_id;
        let attacker_feet = attacker.feet_position();
        let attacker_eyes = attacker.position;
        let dimension = attacker.current_dimension;
        let chunk_cache = attacker.chunk_cache.clone();

        match target_player {
            Some(addr) => {
                if let Some(target) = self.connections.get_mut(&addr) {
                    target.attack(&mut source);
                }
            }
            None => {
                if !source.cancelled {
                    self.damage_entity(target_runtime_id, &mut source);
                    if !source.cancelled && bane > 0 {
                        crate::mob_effects::apply_from_world(
                            self,
                            target_runtime_id,
                            bane_slowness(bane, &mut rand::thread_rng()),
                            1.0,
                        );
                    }
                    // Knockback of the mob (`Living::attack`: direction from the attacker).
                    self.mob_entities.apply_knockback(
                        target_runtime_id,
                        attacker_feet,
                        source.knockback,
                    );
                }
            }
        }

        let Some(attacker) = self.connections.get_mut(&attacker_addr) else {
            return false;
        };
        // Arm swing, seen by the others only.
        let swing = crate::combat_packets::encode_actor_event(
            attacker_rid,
            crate::combat_packets::actor_event::ARM_SWING,
            0,
        );
        attacker
            .player
            .out
            .to_viewers
            .push((packet_id::ACTOR_EVENT, swing));
        // Hit on a mob: sound at mid-height of the target (`cx-mace-sword`); hit on a player: sound 0.9 blocks
        // above the attacker's feet, and `attack.strong` even when a shield blocks it (BDS 1.26.70.3,
        // `bouclier/hache`).
        let sound_pos = if target_player.is_some() {
            [attacker_feet[0], attacker_feet[1] + 0.9, attacker_feet[2]]
        } else {
            [
                target_feet[0],
                target_feet[1] + target_height / 2.0,
                target_feet[2],
            ]
        };
        if source.cancelled && !source.blocked_by_shield {
            let sound = LevelSoundEvent::player_sound(LevelSoundEvent::ATTACK_NODAMAGE, sound_pos);
            attacker
                .player
                .out
                .to_all(packet_id::LEVEL_SOUND_EVENT, sound.encode());
            return false;
        }
        // BDS 1.26.66.1 does not send this sound back to the attacker, whose client already plays it (sword and
        // mace hits of `cx-mace-sword` and `cx-mace-enchant`).
        let sound = LevelSoundEvent::player_sound(LevelSoundEvent::ATTACK_STRONG, sound_pos);
        attacker
            .player
            .out
            .to_viewers
            .push((packet_id::LEVEL_SOUND_EVENT, sound.encode()));
        if source.blocked_by_shield {
            return false;
        }
        if source.modifier(DamageModifier::Critical) > 0.0 {
            let anim = animate_with_data(
                animate_action::CRITICAL_HIT,
                target_runtime_id,
                CRITICAL_HIT_DATA,
            );
            attacker.player.out.to_all(packet_id::ANIMATE, anim);
        }
        if source.modifier(DamageModifier::WeaponEnchantments) > 0.0 {
            let anim = animate(animate_action::MAGIC_CRITICAL_HIT, target_runtime_id);
            attacker.player.out.to_all(packet_id::ANIMATE, anim);
        }
        if smash {
            smash_attacker(
                attacker,
                target_feet,
                attacker_eyes,
                mace::smash_sound(target_on_ground, fall),
                wind_burst,
            );
        }

        // MeleeWeaponEnchantment::onPostAttack
        if knockback_level > 0 || fire_aspect > 0 {
            let force = f32::from(knockback_level) * 0.5;
            match target_player.and_then(|a| self.connections.get_mut(&a)) {
                Some(target) => {
                    if knockback_level > 0 {
                        let feet = target.feet_position();
                        target.knock_back(
                            feet[0] - attacker_feet[0],
                            feet[2] - attacker_feet[2],
                            force,
                            DEFAULT_KNOCKBACK_VERTICAL_LIMIT,
                        );
                    }
                    if fire_aspect > 0 {
                        target.set_on_fire(i32::from(fire_aspect) * 4);
                    }
                }
                None => {
                    if knockback_level > 0 {
                        self.mob_entities
                            .apply_knockback(target_runtime_id, attacker_feet, force);
                    }
                    // shortcut: mc-rs mobs only burn in sunlight, Fire Aspect does nothing to them; wire it when mobs have an "on fire" state
                }
            }
        }

        if smash {
            self.smash_neighbours(target_runtime_id, target_feet, dimension);
            if wind_burst > 0 {
                // shortcut: the burst opens no door and presses no button, never measured on BDS; measure it with a
                // door near the target
                if let Ok(mut cache) = chunk_cache.lock() {
                    let blocks = crate::block::world::BlockWorld::new(&mut cache);
                    crate::effect_reactions::wind::push_entities(
                        self,
                        &blocks,
                        dimension,
                        attacker_feet,
                        mace::WIND_BURST_RADIUS,
                        mace::wind_burst_launch(wind_burst),
                        Some(attacker_rid),
                    );
                }
            }
        }

        // Wear of the weapon and exhaustion, if the attacker survived (thorns).
        if let Some(attacker) = self.connections.get_mut(&attacker_addr) {
            if attacker.is_alive() {
                if let Some(durable) = durable {
                    attacker.damage_held_item(durable.attack_wear());
                } else if is_mace {
                    attacker.damage_held_item(mace::ATTACK_WEAR);
                } else if spear.is_some() {
                    attacker.damage_held_item(crate::durability::SPEAR_ATTACK_WEAR);
                }
                attacker.hunger.exhaust(&mut attacker.attributes, 0.1);
            }
        }
        info!(
            "[{}] coup sur {} : {:.1} dégâts",
            attacker_addr,
            target_runtime_id,
            source.final_damage()
        );
        true
    }

    /// Recul des entités proches de la cible d'un coup écrasant (Java `MaceItem::knockback`), avec la
    /// poussée de BDS (`mace::neighbour_knockback`). Cible et attaquant ne bougent pas.
    fn smash_neighbours(&mut self, target_runtime_id: u64, target_feet: [f32; 3], dimension: i32) {
        // shortcut: les joueurs proches ne sont pas repoussés, jamais mesuré sur BDS ; à relever avec deux bots
        for mob in self.mob_entities.all_mut().filter(|mob| {
            mob.base.dimension == dimension && mob.base.entity_runtime_id != target_runtime_id
        }) {
            let offset = std::array::from_fn(|axis| mob.base.position[axis] - target_feet[axis]);
            let resistance = crate::mob_definitions::get(mob.kind.actor_type())
                .and_then(|d| d.knockback_resistance)
                .unwrap_or(0.0);
            if let Some(push) = mace::neighbour_knockback(offset, resistance) {
                let velocity = &mut mob.base.velocity;
                velocity[0] += push[0];
                velocity[2] += push[2];
                // Comme le recul d'un coup, BDS ignore la vitesse verticale au repos (-0,078).
                velocity[1] = velocity[1].max(0.0) + push[1];
            }
        }
    }
}

/// Effets du coup écrasant sur l'attaquant, dans l'ordre des paquets de BDS : vitesse annulée, poussière
/// aux pieds de la cible, envol de Charge venteuse, puis les sons. La chute repart de zéro : le reste de la
/// Donnée de l'Animate du coup critique sur BDS 1.26.66.1.
const CRITICAL_HIT_DATA: f32 = 55.0;

/// descente (ou celle qui suit l'envol) fait ses dégâts habituels à l'atterrissage.
fn smash_attacker(
    attacker: &mut Connection,
    target_feet: [f32; 3],
    attacker_eyes: [f32; 3],
    sound: &'static str,
    wind_burst: u8,
) {
    attacker.player.fall_distance = 0.0;
    attacker.set_motion([0.0; 3]);
    let dust = LevelEvent {
        event_id: LevelEvent::PARTICLE_SMASH_ATTACK_GROUND_DUST,
        position: target_feet,
        event_data: 0,
    };
    attacker
        .player
        .out
        .to_all(packet_id::LEVEL_EVENT, dust.encode());
    let feet = attacker.feet_position();
    if wind_burst > 0 {
        attacker.set_motion([0.0, mace::wind_burst_launch(wind_burst), 0.0]);
        let gust = LevelEvent {
            event_id: LevelEvent::PARTICLE_WIND_EXPLOSION,
            position: feet,
            event_data: mace::WIND_BURST_PARTICLE_DATA,
        };
        attacker
            .player
            .out
            .to_all(packet_id::LEVEL_EVENT, gust.encode());
    }
    let smash = LevelSoundEvent::world_sound(sound, attacker_eyes);
    attacker
        .player
        .out
        .to_all(packet_id::LEVEL_SOUND_EVENT, smash.encode());
    if wind_burst > 0 {
        let burst = LevelSoundEvent::world_sound("wind_charge.burst", feet);
        attacker
            .player
            .out
            .to_all(packet_id::LEVEL_SOUND_EVENT, burst.encode());
    }
}

fn targeted_enchantment_levels(held: &ItemStack, target: Option<MobKind>) -> (u8, u8) {
    let smite = target
        .filter(|kind| kind.is_undead())
        .map_or(0, |_| enchantment_level(held, EnchantmentKind::Smite));
    let bane = target
        .filter(|kind| kind.has_family("arthropod"))
        .map_or(0, |_| {
            enchantment_level(held, EnchantmentKind::BaneOfArthropods)
        });
    (smite, bane)
}

/// BDS 1.26.66.1, coups sans Faiblesse : 2, 5, 7, 10 et 12 PV avant armure.
fn targeted_damage_bonus(level: u8) -> f32 {
    f32::from(u16::from(level) * 5 / 2)
}

/// Lenteur I pendant 20 ticks, prolongée d'un tirage de 0 à 10 × niveau − 1.
fn bane_slowness(level: u8, rng: &mut impl Rng) -> EffectInstance {
    let ticks = rng.gen_range(20..20 + 10 * i32::from(level));
    EffectInstance::new(EffectKind::Slowness, ticks, 0)
}

/// `Location::getDirectionVector` à partir du lacet et du tangage (degrés).
pub(crate) fn direction_vector(yaw: f32, pitch: f32) -> [f32; 3] {
    let (yaw, pitch) = (yaw.to_radians(), pitch.to_radians());
    let y = -pitch.sin();
    let xz = pitch.cos();
    [-xz * yaw.sin(), y, xz * yaw.cos()]
}

/// `Player::canInteract` : à portée des yeux et pas derrière le joueur.
fn can_interact(player: &Connection, target: [f32; 3], max_distance: f32) -> bool {
    let eye = player.position;
    let d = [target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]];
    if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > max_distance * max_distance {
        return false;
    }
    let dir = direction_vector(player.yaw, player.pitch);
    let dot = dir[0] * d[0] + dir[1] * d[1] + dir[2] * d[2];
    dot >= -(3f32.sqrt() / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smite_and_bane_damage_follow_bds_before_armor() {
        use crate::enchantments::{add_enchantment, EnchantmentInstance};

        let mut weapon = ItemStack::new(1, 1, 0);
        for (level, damage) in [0.0, 2.0, 5.0, 7.0, 10.0, 12.0].into_iter().enumerate() {
            assert_eq!(targeted_damage_bonus(level as u8), damage);
        }
        add_enchantment(
            &mut weapon,
            EnchantmentInstance::new(EnchantmentKind::Smite, 2),
        );
        add_enchantment(
            &mut weapon,
            EnchantmentInstance::new(EnchantmentKind::BaneOfArthropods, 3),
        );
        assert_eq!(
            targeted_enchantment_levels(&weapon, Some(MobKind::Zombie)),
            (2, 0)
        );
        assert_eq!(
            targeted_enchantment_levels(&weapon, Some(MobKind::Spider)),
            (0, 3)
        );
        assert_eq!(
            targeted_enchantment_levels(&weapon, Some(MobKind::Pig)),
            (0, 0)
        );
        assert_eq!(targeted_enchantment_levels(&weapon, None), (0, 0));
    }

    #[test]
    fn bane_slowness_uses_level_for_duration_only() {
        use rand::SeedableRng;

        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        for level in 1..=5 {
            let effects: Vec<_> = (0..1000).map(|_| bane_slowness(level, &mut rng)).collect();
            assert!(effects
                .iter()
                .all(|effect| effect.kind == EffectKind::Slowness
                    && effect.amplifier == 0
                    && effect.visible
                    && !effect.ambient));
            let durations = effects.iter().map(|effect| effect.duration_ticks);
            assert_eq!(durations.clone().min(), Some(20));
            assert_eq!(durations.max(), Some(19 + 10 * i32::from(level)));
        }
    }

    #[test]
    fn direction_vector_matches_pmmp() {
        // Lacet 0, tangage 0 : vers +Z.
        let d = direction_vector(0.0, 0.0);
        assert!(d[0].abs() < 1e-6 && d[1].abs() < 1e-6 && (d[2] - 1.0).abs() < 1e-6);
        // Lacet 90 : vers -X ; tangage 90 : vers le bas.
        let d = direction_vector(90.0, 0.0);
        assert!((d[0] + 1.0).abs() < 1e-6);
        let d = direction_vector(0.0, 90.0);
        assert!((d[1] + 1.0).abs() < 1e-6);
    }
}

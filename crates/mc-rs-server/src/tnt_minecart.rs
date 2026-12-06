//! Wagonnet à TNT (`minecraft:tnt_minecart`, un `MobKind`) : mèche et explosion. PMMP n'en a pas : comportement
//! relevé sur BDS 1.26.66.1 (harnais `invocations/wagonnet-tnt-*`), Java `MinecartTNT` pour ce que BDS ne montre
//! qu'une fois.
//!
//! - Chute : une chute de 4 blocs ou plus le fait exploser à l'arrivée (3 blocs : rien). Son de mèche, puis
//!   l'explosion à la position d'avant l'arrivée.
//! - Feu (`/damage … fire`, lave) : ActorEvent 31 et son `ignite` (LevelEvent 1005), drapeau IGNITED, mèche de
//!   80 ticks (clé 55, de 79 à 0), puis l'explosion.
//! - Rail d'activation alimenté : la même mèche, sans l'ActorEvent ni le son.
//! - Explosion voisine : le wagonnet détruit s'amorce avec une mèche courte.
//! - Éclair : détruit, il rend son objet sans exploser (`lightning.rs`).
//!
//! L'explosion a un rayon de 3 (donnée 3 du LevelEvent 2025, dans tous les cas relevés) et suit celle de la TNT
//! (`block::entities::explode`).

use std::collections::HashMap;
use std::net::SocketAddr;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{entity_flags, MetadataValue};
use mc_rs_proto::packets::world::LevelEvent;
use mc_rs_raknet::RakNetServer;
use rand::Rng;

use crate::block::world::BlockWorld;
use crate::connection::Connection;
use crate::entity_interact::state::{set_meta, types};
use crate::mob_entities::{MobEntityManager, MobKind};
use crate::world::block_registry::BLOCKS;
use crate::world::worlds::Worlds;

/// Rayon de l'explosion.
const RADIUS: f32 = 3.0;
/// Mèche allumée par le feu ou par un rail d'activation, en ticks de jeu.
const FUSE: u32 = 80;
/// Clé de la mèche restante (même clé que la TNT amorcée).
const FUSE_KEY: u32 = 55;
/// Chute au-delà de laquelle le wagonnet explose en touchant le sol (BDS 1.26.66.1 : 3 blocs, rien ; 4 et 5
/// blocs, explosion ; Java `MinecartTNT::causeFallDamage` à partir de 3).
const FALL_THRESHOLD: f32 = 3.5;
/// `ActorEvent::MINECART_TNT_PRIME_FUSE` et `LevelEvent::SOUND_IGNITE` (BedrockProtocol).
const PRIME_FUSE_EVENT: u32 = 31;
const SOUND_IGNITE: i32 = 1005;

/// Mèche d'un wagonnet détruit par une explosion : Java `MinecartTNT::destroy`, deux tirages de 0 à 19 ticks.
// shortcut: un seul relevé sur BDS 1.26.66.1 (16 ticks), loi reprise de Java ; à reprendre avec une série de TNT
// posées contre des wagonnets
fn explosion_fuse(rng: &mut impl Rng) -> u32 {
    rng.gen_range(0..20) + rng.gen_range(0..20) + 1
}

#[derive(Debug, Default)]
struct Cart {
    fuse: Option<u32>,
    fall: f32,
    last_feet: Option<[f32; 3]>,
    was_on_ground: bool,
}

/// Ce qui allume la mèche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Prime {
    /// Feu ou lave : mèche de 80 ticks, ActorEvent et son.
    Fire,
    /// Rail d'activation alimenté : mèche de 80 ticks, en silence.
    Rail,
    /// Explosion voisine : mèche courte, ActorEvent et son.
    Explosion,
}

/// L'état des wagonnets à TNT du serveur (mèche, chute), par identifiant d'exécution du mob.
#[derive(Debug, Default)]
pub struct TntMinecarts {
    carts: HashMap<u64, Cart>,
    /// Wagonnets à amorcer au prochain tick (`/damage` par le feu).
    requests: Vec<u64>,
    /// Explosions depuis le dernier tick (dimension, centre, rayon), qui amorcent les wagonnets à portée.
    explosions: Vec<(i32, [f32; 3], f32)>,
    /// Explosions des wagonnets de ce tick, pour les orbes et objets au sol qu'elles détruisent (`take_blasts`).
    blasts: Vec<(i32, [f32; 3], f32)>,
}

/// Ce que le tick des wagonnets à TNT touche.
pub struct World<'a> {
    pub connections: &'a mut HashMap<SocketAddr, Connection>,
    pub raknet: &'a mut RakNetServer,
    pub mob_entities: &'a mut MobEntityManager,
    pub worlds: &'a Worlds,
}

impl TntMinecarts {
    pub fn new() -> Self {
        Self::default()
    }

    /// `/damage` par le feu : la mèche s'allume au prochain tick.
    pub fn request_prime(&mut self, runtime_id: u64) {
        self.requests.push(runtime_id);
    }

    /// Une explosion (TNT, wagonnet) : les wagonnets à TNT à portée de ses dégâts s'amorcent au prochain tick.
    pub fn on_explosion(&mut self, dimension: i32, center: [f32; 3], radius: f32) {
        self.explosions.push((dimension, center, radius));
    }

    /// Explosions des wagonnets depuis le dernier appel (dimension, centre, rayon).
    pub fn take_blasts(&mut self) -> Vec<(i32, [f32; 3], f32)> {
        std::mem::take(&mut self.blasts)
    }

    /// Un tick de jeu, après le mouvement des mobs.
    pub fn tick(&mut self, world: &mut World) {
        let carts: Vec<(u64, [f32; 3], bool, i32)> = world
            .mob_entities
            .all()
            .filter(|m| m.kind == MobKind::TntMinecart)
            .map(|m| {
                (
                    m.base.entity_runtime_id,
                    m.base.position,
                    m.base.on_ground,
                    m.base.dimension,
                )
            })
            .collect();
        self.carts
            .retain(|id, _| carts.iter().any(|(rid, ..)| rid == id));
        let requests = std::mem::take(&mut self.requests);
        let explosions = std::mem::take(&mut self.explosions);
        let mut rng = rand::thread_rng();
        for (runtime_id, feet, on_ground, dimension) in carts {
            let cart = self.carts.entry(runtime_id).or_default();
            let mut prime = None;
            if requests.contains(&runtime_id) {
                prime = Some(Prime::Fire);
            }
            let hit_by_explosion = explosions.iter().any(|&(dim, center, radius)| {
                dim == dimension
                    && crate::explosion::Explosion {
                        radius,
                        ..crate::explosion::Explosion::new(
                            crate::explosion::ExplosionSource::Tnt,
                            center,
                        )
                    }
                    .entity_damage(feet)
                    .is_some()
            });
            if hit_by_explosion {
                prime = Some(Prime::Explosion);
            }
            if prime.is_none() {
                prime = world
                    .worlds
                    .get(dimension)
                    .lock()
                    .ok()
                    .and_then(|cache| block_prime(cache.peek_block_at(feet)));
            }
            // Chute : explosion à l'arrivée, à la position d'avant le contact.
            if let Some(last) = cart.last_feet {
                cart.fall += (last[1] - feet[1]).max(0.0);
            }
            let landed_hard = on_ground && !cart.was_on_ground && cart.fall > FALL_THRESHOLD;
            if on_ground {
                cart.fall = 0.0;
            }
            let before_landing = cart.last_feet.unwrap_or(feet);
            cart.last_feet = Some(feet);
            cart.was_on_ground = on_ground;
            if landed_hard {
                prime_packets(world, runtime_id, Prime::Fire, None);
                self.carts.remove(&runtime_id);
                explode(self, world, runtime_id, dimension, before_landing);
                continue;
            }
            let cart = self
                .carts
                .get_mut(&runtime_id)
                .expect("entrée créée plus haut");
            if let (Some(prime), None) = (prime, cart.fuse) {
                let fuse = match prime {
                    Prime::Explosion => explosion_fuse(&mut rng),
                    Prime::Fire | Prime::Rail => FUSE,
                };
                cart.fuse = Some(fuse);
                prime_packets(world, runtime_id, prime, Some(fuse));
                continue;
            }
            let Some(fuse) = cart.fuse.as_mut() else {
                continue;
            };
            *fuse = fuse.saturating_sub(1);
            if *fuse > 0 {
                let left = *fuse as i32 - 1;
                send_fuse(world, runtime_id, left);
            } else {
                self.carts.remove(&runtime_id);
                explode(self, world, runtime_id, dimension, feet);
            }
        }
    }
}

/// Bloc où se trouve le wagonnet qui allume sa mèche : lave, rail d'activation alimenté.
fn block_prime(block: u32) -> Option<Prime> {
    match crate::block::state::short_name(block) {
        "lava" | "flowing_lava" => Some(Prime::Fire),
        "activator_rail" if crate::block::redstone::rail::is_active(block) => Some(Prime::Rail),
        _ => None,
    }
}

/// Mèche allumée : ActorEvent 31 et son `ignite` (sauf par un rail), drapeau IGNITED et mèche restante. Un
/// wagonnet amorcé par une explosion n'envoie pas la mèche avant le tick suivant (BDS 1.26.66.1).
fn prime_packets(world: &mut World, runtime_id: u64, prime: Prime, fuse: Option<u32>) {
    let Some(mob) = world.mob_entities.get_mut(runtime_id) else {
        return;
    };
    let unique = mob.base.entity_unique_id;
    let network = mob.base.network_position();
    let mut packets = Vec::new();
    if prime != Prime::Rail {
        packets.push((
            packet_id::ACTOR_EVENT,
            crate::combat_packets::encode_actor_event(runtime_id, PRIME_FUSE_EVENT, 0),
        ));
        packets.push((
            packet_id::LEVEL_EVENT,
            LevelEvent {
                event_id: SOUND_IGNITE,
                position: network,
                event_data: 0,
            }
            .encode(),
        ));
    }
    mob.base.set_entity_flag(entity_flags::IGNITED, true);
    let mut keys = vec![0];
    if let (Some(fuse), false) = (fuse, prime == Prime::Explosion) {
        set_meta(
            &mut mob.base,
            FUSE_KEY,
            types::INT,
            MetadataValue::Int(fuse as i32 - 1),
        );
        keys.push(FUSE_KEY);
    }
    packets.push((
        packet_id::SET_ACTOR_DATA,
        mob.base.metadata_delta_packet(&keys),
    ));
    for (id, payload) in packets {
        crate::broadcast_entity_packet_culled(
            world.connections,
            world.raknet,
            unique,
            id,
            &payload,
        );
    }
}

/// Mèche restante (clé 55), envoyée à chaque tick.
fn send_fuse(world: &mut World, runtime_id: u64, left: i32) {
    let Some(mob) = world.mob_entities.get_mut(runtime_id) else {
        return;
    };
    set_meta(
        &mut mob.base,
        FUSE_KEY,
        types::INT,
        MetadataValue::Int(left),
    );
    let unique = mob.base.entity_unique_id;
    let payload = mob.base.metadata_delta_packet(&[FUSE_KEY]);
    crate::broadcast_entity_packet_culled(
        world.connections,
        world.raknet,
        unique,
        packet_id::SET_ACTOR_DATA,
        &payload,
    );
}

/// Explosion du wagonnet en `center` : il disparaît entre les particules et le son, comme la TNT, les blocs
/// cassent, les joueurs à portée sont touchés et les wagonnets voisins s'amorcent.
fn explode(
    carts: &mut TntMinecarts,
    world: &mut World,
    runtime_id: u64,
    dimension: i32,
    center: [f32; 3],
) {
    let Some(mob) = world.mob_entities.remove(runtime_id) else {
        return;
    };
    let unique = mob.base.entity_unique_id;
    for conn in world.connections.values_mut() {
        conn.visible_entities.remove(&unique);
    }
    let remove = (packet_id::REMOVE_ACTOR, mob.remove_packet());
    let hit = match world.worlds.get(dimension).lock() {
        Ok(mut cache) => {
            let mut w = BlockWorld::new(&mut cache);
            crate::block::entities::explode(&mut w, dimension, center, unique, remove, RADIUS)
        }
        Err(_) => None,
    };
    if let Some(hit) = hit {
        for conn in world.connections.values_mut() {
            conn.take_block_entity_hit(&hit);
        }
        carts.on_explosion(dimension, center, RADIUS);
        carts.blasts.push((dimension, center, RADIUS));
    }
}

/// Bloc aux pieds d'une entité, sans charger de chunk (air hors des chunks chargés).
pub(crate) trait PeekAt {
    fn peek_block_at(&self, feet: [f32; 3]) -> u32;
}

impl PeekAt for crate::world::chunk_cache::ChunkCache {
    fn peek_block_at(&self, feet: [f32; 3]) -> u32 {
        let [x, y, z] = feet.map(|v| v.floor() as i32);
        self.peek_block(x, y, z).unwrap_or(BLOCKS.air)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explosion_fuse_follows_java() {
        let mut rng = rand::thread_rng();
        for _ in 0..200 {
            assert!((1..=39).contains(&explosion_fuse(&mut rng)));
        }
    }

    #[test]
    fn lava_and_powered_activator_rail_prime() {
        assert_eq!(block_prime(BLOCKS.get("minecraft:lava")), Some(Prime::Fire));
        assert_eq!(block_prime(BLOCKS.air), None);
        let rail = BLOCKS.get("minecraft:activator_rail");
        let powered = crate::block::state::with_bool(rail, "rail_data_bit", true).unwrap();
        assert_eq!(block_prime(powered), Some(Prime::Rail));
        let unpowered = crate::block::state::with_bool(rail, "rail_data_bit", false).unwrap();
        assert_eq!(block_prime(unpowered), None);
    }
}

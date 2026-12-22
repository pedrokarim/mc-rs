pub mod burning;
mod motion;

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;

use rand::Rng;

use mc_rs_proto::packets::player::{
    AddItemActor, ItemStack, ItemStackWrapper, MetadataValue, MoveActorAbsolute, RemoveEntity,
    SetActorMotion,
};

use crate::entity;
use crate::player_registry::{self, PlayerRegistry};
use crate::world::chunk_cache::ChunkCache;

// Les objets au sol vivent au rythme du jeu (20 ticks par seconde) : `tick` n'avance qu'un appel sur
// `SERVER_TICKS_PER_GAME_TICK`. Vitesses en blocs par tick de jeu, comme sur le réseau.
use crate::tick_clock::SERVER_TICKS_PER_GAME_TICK;

/// Délai de ramassage par défaut, en ticks de jeu (PMMP `World::dropItem`, `$delay = 10`).
pub const DEFAULT_PICKUP_DELAY: u32 = 10;
/// Délai de ramassage d'un objet jeté par un joueur (PMMP `Player::dropItem`).
const THROWN_PICKUP_DELAY: u32 = 40;
/// Height above the feet from which a player throws an item. BDS 1.26.70.3 sends it at feet + 1.245 in all 241
/// player throws of the bench records, network offset included (PMMP `Player::dropItem` uses 1.3).
pub const THROW_HEIGHT: f32 = 1.12;
/// Largest horizontal spread added to a thrown item's velocity, in a random direction (Java `Player.drop`). In the
/// same 241 throws, the gap to 0.3 along the look is at most 0.0198, quartiles 0.004, 0.009 and 0.014; none vertical.
const THROW_SPREAD: f32 = 0.02;
/// Vitesse d'un objet jeté, dans la direction du regard. BDS 1.26.66.1 lance à 0,3 bloc par tick
/// (relevé du 4 décembre 2026, regard horizontal) ; PMMP lance à 0,4.
const THROW_SPEED: f32 = 0.3;
// PMMP `ItemEntity::DEFAULT_DESPAWN_DELAY` = 6000 ticks de jeu (5 min).
const DESPAWN_AFTER_TICKS: u32 = 6000;
/// Demi-largeur et hauteur de la boîte d'un objet au sol (PMMP `ItemEntity::getInitialSizeInfo`, 0,25).
const ITEM_HALF_WIDTH: f32 = 0.125;
const ITEM_HEIGHT: f32 = 0.25;
/// Position envoyée au client : le centre de la boîte, 0,125 au-dessus de sa base (PMMP
/// `ItemEntity::getOffsetPosition` ; BDS pose de même un objet au repos sur la pierre de y = 199 en 200,125).
const NETWORK_Y_OFFSET: f32 = 0.125;
/// Boîte du joueur (PMMP `Human::getInitialSizeInfo`) et marge de ramassage (`Player::checkNearEntities` :
/// `expandedCopy(1, 0.5, 1)`).
const PLAYER_HALF_WIDTH: f32 = 0.3;
const PLAYER_HEIGHT: f32 = 1.8;
const PLAYER_EYE_HEIGHT: f32 = 1.62;
const PICKUP_REACH: [f32; 2] = [1.0, 0.5];

// Physique de PMMP `ItemEntity`, par tick de jeu : gravité 0,04, frottement de l'air 0,02 appliqué avant la
// gravité (`applyDragBeforeGravity`), frottement du bloc sous l'objet (0,6 pour la plupart) en plus au sol
// (`Entity::tryChangeMovement`).
const GRAVITY: f32 = 0.04;
const AIR_DRAG: f32 = 0.98;
const GROUND_FRICTION: f32 = 0.6;
/// En dessous, une composante de vitesse est nulle (PMMP `Entity::MOTION_THRESHOLD`).
const MOTION_THRESHOLD: f32 = 0.00001;
const MOVEMENT_EPSILON: f32 = 1.0 / 128.0;

#[derive(Clone)]
pub struct PendingItemEntitySpawn {
    pub item: ItemStack,
    pub position: [f32; 3],
    /// Blocs par tick de jeu.
    pub velocity: [f32; 3],
    /// Dimension où faire apparaître l'item (0=overworld par défaut).
    pub dimension: i32,
    /// Ticks de jeu avant que l'objet puisse être ramassé.
    pub pickup_delay: u32,
    /// Identifiant unique du joueur qui a jeté l'objet (métadonnée 5), `NO_OWNER` sinon.
    pub owner: i64,
}

/// Objet sans lanceur : métadonnée 5 à -1 chez BDS 1.26.70.3.
pub const NO_OWNER: i64 = -1;

impl PendingItemEntitySpawn {
    /// Fixe la dimension de spawn (builder).
    pub fn with_dimension(mut self, dimension: i32) -> Self {
        self.dimension = dimension;
        self
    }

    /// Objet jeté par le joueur `owner` (identifiant unique) : BDS 1.26.70.3 le met dans la métadonnée 5
    /// (`objets-au-sol/jeter-objet`, `demandes-de-pile/lacher`).
    pub fn thrown_by(mut self, owner: i64) -> Self {
        self.owner = owner;
        self
    }

    /// Spawn with zero velocity (used for items that appear already at rest,
    /// e.g. persistence restore).
    pub fn stationary(item: ItemStack, position: [f32; 3]) -> Self {
        Self {
            item,
            position,
            velocity: [0.0, 0.0, 0.0],
            dimension: 0,
            pickup_delay: DEFAULT_PICKUP_DELAY,
            owner: NO_OWNER,
        }
    }

    /// Objet lâché avec le mouvement aléatoire de PMMP `World::dropItem` :
    /// (rand × 0,2 − 0,1 ; 0,2 ; rand × 0,2 − 0,1), relevé tel quel sur BDS.
    pub fn with_scatter(item: ItemStack, position: [f32; 3]) -> Self {
        let mut rng = rand::thread_rng();
        let vx: f32 = rng.gen::<f32>() * 0.2 - 0.1;
        let vz: f32 = rng.gen::<f32>() * 0.2 - 0.1;
        Self {
            item,
            position,
            velocity: [vx, 0.2, vz],
            dimension: 0,
            pickup_delay: DEFAULT_PICKUP_DELAY,
            owner: NO_OWNER,
        }
    }

    /// Objet d'un bloc cassé, comme BDS 1.26.70.3 (152 objets relevés, suites `casse-*` et `blocs-masse`) : départ
    /// tiré au hasard dans le bloc, (x + 0,15 + 0,7 r ; y + 0,275 + 0,7 r ; z + 0,15 + 0,7 r), élan de
    /// [`Self::with_scatter`].
    pub fn from_block(item: ItemStack, pos: [i32; 3]) -> Self {
        let mut rng = rand::thread_rng();
        let position = [
            pos[0] as f32 + 0.15 + rng.gen::<f32>() * 0.7,
            pos[1] as f32 + 0.15 + rng.gen::<f32>() * 0.7,
            pos[2] as f32 + 0.15 + rng.gen::<f32>() * 0.7,
        ];
        Self::with_scatter(item, position)
    }

    /// Item thrown by a player from `position` (feet + `THROW_HEIGHT`) along the look, at the speed of BDS plus
    /// the horizontal spread of `THROW_SPREAD`.
    pub fn with_throw(item: ItemStack, position: [f32; 3], direction: [f32; 3]) -> Self {
        let mut rng = rand::thread_rng();
        let angle = rng.gen::<f32>() * std::f32::consts::TAU;
        let spread = rng.gen::<f32>() * THROW_SPREAD;
        Self {
            item,
            position,
            velocity: [
                direction[0] * THROW_SPEED + angle.cos() * spread,
                direction[1] * THROW_SPEED,
                direction[2] * THROW_SPEED + angle.sin() * spread,
            ],
            dimension: 0,
            pickup_delay: THROWN_PICKUP_DELAY,
            owner: NO_OWNER,
        }
    }
}

#[derive(Clone)]
pub struct ItemEntity {
    pub entity_unique_id: i64,
    pub entity_runtime_id: u64,
    pub item: ItemStack,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub age_ticks: u32,
    pub pickup_delay_ticks: u32,
    /// Dimension de l'item (0/1/2) — filtre diffusion + tick.
    pub dimension: i32,
    /// Joueur qui a jeté l'objet, ou `NO_OWNER`.
    pub owner: i64,
    /// Heat taken in fire and lava (`burning`).
    pub heat: u8,
    /// Position of the last movement sent (`motion`).
    sent_position: [f32; 3],
}

impl ItemEntity {
    /// Position envoyée au client (centre de la boîte).
    fn network_position(&self) -> [f32; 3] {
        [
            self.position[0],
            self.position[1] + NETWORK_Y_OFFSET,
            self.position[2],
        ]
    }

    pub fn add_actor_packet(&self) -> Vec<u8> {
        AddItemActor {
            entity_unique_id: self.entity_unique_id,
            entity_runtime_id: self.entity_runtime_id,
            // No stack network id, as BDS 1.26.70.3 (suite `sacs`).
            item: ItemStackWrapper::new(self.item.clone(), 0),
            position: self.network_position(),
            velocity: self.velocity,
            metadata: self.metadata(),
            is_from_fishing: false,
        }
        .encode()
    }

    pub fn debug_summary(&self) -> String {
        format!(
            "entity_uid={} entity_rid={} item_id={} count={} meta={} block_rid={} extra_len={} extra_hex={} pos=({:.3},{:.3},{:.3}) vel=({:.3},{:.3},{:.3}) metadata={}",
            self.entity_unique_id,
            self.entity_runtime_id,
            self.item.id,
            self.item.count,
            self.item.meta,
            self.item.block_runtime_id,
            self.item.extra_data.len(),
            hex_preview(&self.item.extra_data, 32),
            self.position[0],
            self.position[1],
            self.position[2],
            self.velocity[0],
            self.velocity[1],
            self.velocity[2],
            metadata_debug_summary(&entity::item_metadata(self.owner)),
        )
    }

    pub fn remove_packet(&self) -> Vec<u8> {
        RemoveEntity {
            entity_unique_id: self.entity_unique_id,
        }
        .encode()
    }

    pub fn move_absolute_packet(&self, on_ground: bool) -> Vec<u8> {
        let mut flags = 0;
        if on_ground {
            flags |= MoveActorAbsolute::FLAG_GROUND;
        }
        MoveActorAbsolute {
            runtime_entity_id: self.entity_runtime_id,
            position: self.network_position(),
            pitch: 0.0,
            yaw: 0.0,
            head_yaw: 0.0,
            flags,
        }
        .encode()
    }

    pub fn motion_packet(&self) -> Vec<u8> {
        SetActorMotion {
            runtime_entity_id: self.entity_runtime_id,
            motion: self.velocity,
            tick: 0,
        }
        .encode()
    }
}

/// PMMP `Player::checkNearEntities` : la boîte du joueur (yeux en `eye`) élargie de 1 bloc à l'horizontale et
/// de 0,5 à la verticale touche la boîte de l'objet (base en `item`).
fn within_pickup_reach(eye: [f32; 3], item: [f32; 3]) -> bool {
    let feet_y = eye[1] - PLAYER_EYE_HEIGHT;
    let [reach_xz, reach_y] = PICKUP_REACH;
    let horizontal = PLAYER_HALF_WIDTH + reach_xz + ITEM_HALF_WIDTH;
    (eye[0] - item[0]).abs() < horizontal
        && (eye[2] - item[2]).abs() < horizontal
        && item[1] + ITEM_HEIGHT > feet_y - reach_y
        && item[1] < feet_y + PLAYER_HEIGHT + reach_y
}

pub fn item_stack_debug_summary(item: &ItemStack) -> String {
    format!(
        "item_id={} count={} meta={} block_rid={} extra_len={} extra_hex={}",
        item.id,
        item.count,
        item.meta,
        item.block_runtime_id,
        item.extra_data.len(),
        hex_preview(&item.extra_data, 32),
    )
}

pub fn hex_preview(bytes: &[u8], limit: usize) -> String {
    let shown = bytes
        .iter()
        .take(limit)
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ");
    if bytes.len() > limit {
        format!("{shown} ... (+{} bytes)", bytes.len() - limit)
    } else {
        shown
    }
}

fn metadata_debug_summary(metadata: &[(u32, u32, MetadataValue)]) -> String {
    metadata
        .iter()
        .map(|(key, ty, value)| match value {
            MetadataValue::Byte(v) => format!("{key}:{ty}=byte({v})"),
            MetadataValue::Short(v) => format!("{key}:{ty}=short({v})"),
            MetadataValue::Int(v) => format!("{key}:{ty}=int({v})"),
            MetadataValue::Float(v) => format!("{key}:{ty}=float({v:.3})"),
            MetadataValue::String(v) => format!("{key}:{ty}=string({v:?})"),
            MetadataValue::Long(v) => format!("{key}:{ty}=long({v})"),
            MetadataValue::Vec3(v) => format!("{key}:{ty}=vec3({v:?})"),
            MetadataValue::Pos(p) => format!("{key}:{ty}=pos({p:?})"),
            MetadataValue::Compound(nbt) => format!("{key}:{ty}=nbt({} octets)", nbt.len()),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub struct PickupCandidate {
    pub player_addr: SocketAddr,
    pub entity_runtime_id: u64,
}

pub struct ItemMovementUpdate {
    pub entity_unique_id: i64,
    pub entity_position: [f32; 3],
    pub add_packet: Vec<u8>,
    pub move_packet: Vec<u8>,
    pub motion_packet: Vec<u8>,
}

#[derive(Default)]
pub struct TickResult {
    /// Items born in the tick (content of a burnt bundle).
    pub spawned: Vec<ItemEntity>,
    /// SetActorData of the items that start or stop burning: unique identifier, payload.
    pub fire_changes: Vec<(i64, Vec<u8>)>,
    pub despawned: Vec<ItemEntity>,
    pub pickup_candidates: Vec<PickupCandidate>,
    pub movement_updates: Vec<ItemMovementUpdate>,
}

pub struct ItemEntityManager {
    entities: HashMap<u64, ItemEntity>,
    /// Appels de `tick` (ticks serveur) par dimension, pour n'avancer qu'aux ticks de jeu : la boucle
    /// appelle `tick` une fois par dimension active à chaque tick serveur.
    server_ticks: HashMap<i32, u64>,
}

impl Default for ItemEntityManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ItemEntityManager {
    pub fn new() -> Self {
        Self {
            entities: HashMap::new(),
            server_ticks: HashMap::new(),
        }
    }

    pub fn spawn(&mut self, spawn: PendingItemEntitySpawn) -> ItemEntity {
        let entity_unique_id = player_registry::next_entity_id();
        let entity = ItemEntity {
            entity_unique_id,
            entity_runtime_id: entity_unique_id as u64,
            item: crate::bundle::into_ground_item(spawn.item),
            position: spawn.position,
            velocity: spawn.velocity,
            age_ticks: 0,
            pickup_delay_ticks: spawn.pickup_delay,
            dimension: spawn.dimension,
            owner: spawn.owner,
            heat: 0,
            sent_position: spawn.position,
        };
        self.entities
            .insert(entity.entity_runtime_id, entity.clone());
        entity
    }

    pub fn remove(&mut self, entity_runtime_id: u64) -> Option<ItemEntity> {
        self.entities.remove(&entity_runtime_id)
    }

    /// Un entonnoir prend `count` items de l'item au sol : l'entité disparaît, et le reste éventuel réapparaît
    /// au même endroit (le client n'a pas de paquet pour changer la taille d'une pile au sol).
    pub fn take(
        &mut self,
        entity_runtime_id: u64,
        count: u16,
    ) -> Option<(ItemEntity, Option<PendingItemEntitySpawn>)> {
        let removed = self.entities.remove(&entity_runtime_id)?;
        let left = removed.item.count.saturating_sub(count);
        let rest = (left > 0).then(|| PendingItemEntitySpawn {
            item: ItemStack {
                count: left,
                ..removed.item.clone()
            },
            position: removed.position,
            velocity: [0.0; 3],
            dimension: removed.dimension,
            pickup_delay: DEFAULT_PICKUP_DELAY,
            owner: NO_OWNER,
        });
        Some((removed, rest))
    }

    pub fn get_mut(&mut self, entity_runtime_id: u64) -> Option<&mut ItemEntity> {
        self.entities.get_mut(&entity_runtime_id)
    }

    pub fn all(&self) -> impl Iterator<Item = &ItemEntity> {
        self.entities.values()
    }

    pub fn tick(&mut self, registry: &PlayerRegistry, chunk_cache: &mut ChunkCache) -> TickResult {
        let mut despawned = Vec::new();
        let mut spawned = Vec::new();
        let mut fire_changes = Vec::new();
        let mut pickup_candidates = Vec::new();
        let mut movement_updates: Vec<ItemMovementUpdate> = Vec::new();
        let mut to_despawn = Vec::new();

        let server_ticks = self
            .server_ticks
            .entry(chunk_cache.dimension())
            .or_default();
        let game_tick = server_ticks.is_multiple_of(SERVER_TICKS_PER_GAME_TICK);
        *server_ticks += 1;
        if !game_tick {
            return TickResult::default();
        }

        let mut ids: VecDeque<u64> = self.entities.keys().copied().collect();
        while let Some(entity_runtime_id) = ids.pop_front() {
            let Some(entity) = self.entities.get_mut(&entity_runtime_id) else {
                continue;
            };

            // Ne ticke que les items de la dimension de ce cache.
            if entity.dimension != chunk_cache.dimension() {
                continue;
            }

            if entity.is_burnt() {
                let content = entity.burnt_content();
                to_despawn.push(entity_runtime_id);
                // The content lives its first tick at once, as in BDS.
                for stack in content {
                    let entity = self.spawn(stack);
                    ids.push_back(entity.entity_runtime_id);
                    spawned.push(entity);
                }
                continue;
            }

            entity.age_ticks = entity.age_ticks.saturating_add(1);
            if entity.pickup_delay_ticks > 0 {
                entity.pickup_delay_ticks -= 1;
            }

            if entity.age_ticks >= DESPAWN_AFTER_TICKS {
                to_despawn.push(entity_runtime_id);
                continue;
            }

            let (on_ground, moved) = entity.step(chunk_cache);
            if moved {
                movement_updates.push(ItemMovementUpdate {
                    entity_unique_id: entity.entity_unique_id,
                    entity_position: entity.position,
                    add_packet: entity.add_actor_packet(),
                    move_packet: entity
                        .move_absolute_packet(on_ground && entity.velocity[1] == 0.0),
                    motion_packet: entity.motion_packet(),
                });
            }

            if let Some(packet) = entity.tick_fire(chunk_cache) {
                fire_changes.push((entity.entity_unique_id, packet));
            }

            // Pickup detection — only once the pickup delay has elapsed.
            if entity.pickup_delay_ticks > 0 {
                continue;
            }

            let picked_by = registry
                .players
                .values()
                .find(|player| {
                    player.dimension == entity.dimension
                        && within_pickup_reach(player.position, entity.position)
                })
                .map(|player| player.addr);

            if let Some(player_addr) = picked_by {
                pickup_candidates.push(PickupCandidate {
                    player_addr,
                    entity_runtime_id,
                });
            }
        }

        for entity_runtime_id in to_despawn {
            if let Some(entity) = self.entities.remove(&entity_runtime_id) {
                despawned.push(entity);
            }
        }

        TickResult {
            spawned,
            fire_changes,
            despawned,
            pickup_candidates,
            movement_updates,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ItemEntityManager, PendingItemEntitySpawn};
    use crate::item_registry;
    use crate::player_registry::PlayerRegistry;
    use crate::world::block_registry::BLOCKS;
    use crate::world::chunk_cache::ChunkCache;

    /// BDS 1.26.70.3, `sacs/bruler`: on fire at once, gone three ticks later; netherite stays.
    #[test]
    fn fire_burns_an_item_in_three_ticks() {
        let (test_dir, mut cache) = fresh_cache("fire");
        cache.set_block(0, 63, 0, BLOCKS.stone);
        cache.set_block(0, 64, 0, BLOCKS.get("minecraft:fire"));
        let mut items = ItemEntityManager::new();
        items.spawn(PendingItemEntitySpawn::stationary(
            test_item(),
            [0.5, 64.0, 0.5],
        ));
        let netherite = item_registry::required_item_id("minecraft:netherite_ingot");
        items.spawn(PendingItemEntitySpawn::stationary(
            mc_rs_proto::packets::player::ItemStack::new(netherite, 1, 0),
            [0.5, 64.0, 0.5],
        ));
        let registry = PlayerRegistry::new();
        let ticks: Vec<_> = (0..4 * super::SERVER_TICKS_PER_GAME_TICK)
            .map(|_| items.tick(&registry, &mut cache))
            .filter(|tick| !tick.fire_changes.is_empty() || !tick.despawned.is_empty())
            .collect();
        assert_eq!(ticks.len(), 2);
        assert_eq!(ticks[0].fire_changes.len(), 1);
        assert_eq!(ticks[1].despawned.len(), 1);
        assert_eq!(items.all().count(), 1);
        drop(cache);
        let _ = std::fs::remove_dir_all(&test_dir);
    }

    /// BDS 1.26.70.3, `objets-brules/lave` and `sans-degat`: lava burns in two ticks, magma does not.
    #[test]
    fn lava_burns_an_item_and_magma_does_not() {
        let (test_dir, mut cache) = fresh_cache("lava");
        for (x, block) in [(0, "minecraft:lava"), (4, "minecraft:magma")] {
            cache.set_block(x, 63, 0, BLOCKS.stone);
            cache.set_block(x, 64, 0, BLOCKS.get(block));
        }
        let mut items = ItemEntityManager::new();
        for (x, y) in [(0.5, 64.2), (4.5, 65.0)] {
            items.spawn(PendingItemEntitySpawn::stationary(test_item(), [x, y, 0.5]));
        }
        let registry = PlayerRegistry::new();
        for _ in 0..3 * super::SERVER_TICKS_PER_GAME_TICK {
            items.tick(&registry, &mut cache);
        }
        let left: Vec<f32> = items.all().map(|item| item.position[0]).collect();
        assert_eq!(left, [4.5]);
        drop(cache);
        let _ = std::fs::remove_dir_all(&test_dir);
    }

    fn fresh_cache(name: &str) -> (std::path::PathBuf, ChunkCache) {
        let test_dir = std::env::temp_dir().join(format!(
            "mc-rs-item-{name}-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&test_dir);
        let cache = ChunkCache::new(&test_dir, 42, "normal");
        (test_dir, cache)
    }

    fn test_item() -> mc_rs_proto::packets::player::ItemStack {
        let item_id = item_registry::required_item_id("minecraft:dirt");
        mc_rs_proto::packets::player::ItemStack::new(item_id, 1, 9853)
    }

    #[test]
    fn dropped_items_fall_under_gravity_and_settle_on_the_ground() {
        let (test_dir, mut cache) = fresh_cache("gravity");
        cache.set_block(0, 64, 0, BLOCKS.stone);

        let mut items = ItemEntityManager::new();
        let entity = items.spawn(PendingItemEntitySpawn::stationary(
            test_item(),
            [0.5, 70.0, 0.5],
        ));
        let id = entity.entity_runtime_id;

        let registry = PlayerRegistry::new();
        let mut saw_movement = false;
        for _ in 0..500 {
            let tick = items.tick(&registry, &mut cache);
            if !tick.movement_updates.is_empty() {
                saw_movement = true;
            }
        }

        let settled = items
            .all()
            .find(|e| e.entity_runtime_id == id)
            .expect("item exists");
        assert!(
            saw_movement,
            "expected at least one movement update during the fall"
        );
        assert!(
            settled.position[1] < 70.0,
            "expected item to fall, got y={}",
            settled.position[1]
        );
        assert_eq!(
            settled.velocity[1], 0.0,
            "item should come to rest vertically"
        );
        let support_y = (settled.position[1] - 0.01).floor() as i32;
        assert!(
            crate::mob_entities::is_supporting_block(cache.get_block(0, support_y, 0)),
            "expected item to rest on a supporting block (y={}, support_y={})",
            settled.position[1],
            support_y
        );

        let _ = std::fs::remove_dir_all(&test_dir);
    }

    #[test]
    fn resting_items_stop_broadcasting_movement_updates() {
        let (test_dir, mut cache) = fresh_cache("rest");
        cache.set_block(0, 64, 0, BLOCKS.stone);

        let mut items = ItemEntityManager::new();
        let _ = items.spawn(PendingItemEntitySpawn::stationary(
            test_item(),
            [0.5, 65.0, 0.5],
        ));

        let registry = PlayerRegistry::new();
        // Run long enough for any residual velocity to decay.
        for _ in 0..400 {
            let _ = items.tick(&registry, &mut cache);
        }
        // After settling, subsequent ticks should produce no movement packets.
        let quiet = items.tick(&registry, &mut cache);
        assert!(
            quiet.movement_updates.is_empty(),
            "expected no movement updates once the item has settled"
        );

        let _ = std::fs::remove_dir_all(&test_dir);
    }

    #[test]
    fn pickup_reach_follows_the_expanded_player_box() {
        // Joueur aux pieds en (0,5 ; 200 ; 0,5) : boîte élargie de x -0,8 à 1,8.
        let eye = [0.5, 200.0 + super::PLAYER_EYE_HEIGHT, 0.5];
        assert!(super::within_pickup_reach(eye, [1.66, 200.0, 0.35]));
        assert!(super::within_pickup_reach(eye, [0.5, 199.4, 0.5]));
        assert!(!super::within_pickup_reach(eye, [0.5, 200.0, 2.0]));
        assert!(!super::within_pickup_reach(eye, [0.5, 202.4, 0.5]));
    }

    #[test]
    fn thrown_item_moves_like_bds() {
        // Relevé BDS 1.26.66.1 : regard horizontal vers +z, 0,3 bloc par tick ; position réseau 0,125
        // au-dessus de la base de l'objet.
        let (test_dir, mut cache) = fresh_cache("throw");
        cache.get_block(0, 0, 0);
        let mut items = ItemEntityManager::new();
        let entity = items.spawn(PendingItemEntitySpawn::with_throw(
            test_item(),
            [0.5, 101.12, 0.5],
            [0.0, 0.0, 1.0],
        ));
        let gap = (entity.velocity[0].powi(2) + (entity.velocity[2] - 0.3).powi(2)).sqrt();
        assert!(gap <= super::THROW_SPREAD + 1e-6, "{:?}", entity.velocity);
        assert_eq!(entity.velocity[1], 0.0);
        assert_eq!(entity.network_position(), [0.5, 101.245, 0.5]);
        assert_eq!(entity.pickup_delay_ticks, 40);

        // Un tick de jeu tous les cinq appels : le premier avance, les quatre suivants non.
        let registry = PlayerRegistry::new();
        let first = items.tick(&registry, &mut cache);
        assert_eq!(first.movement_updates.len(), 1);
        for _ in 0..4 {
            assert!(items
                .tick(&registry, &mut cache)
                .movement_updates
                .is_empty());
        }
        let thrown_z = entity.velocity[2];
        let moved = items.all().next().expect("objet présent");
        // Gravity, move, then drag (BDS 1.26.70.3, first tick of the items of `objets-brules`).
        assert!((moved.position[2] - (0.5 + thrown_z)).abs() < 1e-5);
        assert!((moved.velocity[1] + 0.04 * 0.98).abs() < 1e-6);

        let _ = std::fs::remove_dir_all(&test_dir);
    }

    #[test]
    fn scatter_spawn_sends_an_initial_motion_packet() {
        let (test_dir, mut cache) = fresh_cache("scatter");
        cache.set_block(0, 64, 0, BLOCKS.stone);

        let mut items = ItemEntityManager::new();
        let _ = items.spawn(PendingItemEntitySpawn::with_scatter(
            test_item(),
            [0.5, 68.0, 0.5],
        ));

        let registry = PlayerRegistry::new();
        let tick = items.tick(&registry, &mut cache);
        assert!(
            !tick.movement_updates.is_empty(),
            "scattered spawn should produce a movement update immediately"
        );

        let _ = std::fs::remove_dir_all(&test_dir);
    }
}

//! Hameçon de la canne à pêche. PMMP et dragonfly n'en ont pas : port d'Allay
//! (`EntityFishingHookBaseComponentImpl`, `EntityFishingHookPhysicsComponentImpl`, `ItemFishingRodBaseComponentImpl`,
//! `FishingLootTable`, `FishingLootRegistryLoader`).
//!
//! L'hameçon vole comme un projectile, flotte dans l'eau, puis passe par l'attente, l'approche d'un poisson
//! (sillage) et la touche (10 ticks pour ferrer). Ferré pendant la touche, il ramène une prise et de l'expérience.
//! Accroché à une entité, il la suit et la tire vers le joueur au moulinet.

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{entity_flags, ItemStack, MetadataValue};
use mc_rs_proto::packets::world::{LevelEvent, LevelSoundEvent};
use rand::Rng;

use super::ray::{self, Aabb, Vec3};
use super::{meta, to_f32, Target};
use crate::combat_packets::{self, actor_event};
use crate::enchantments::EnchantmentKind;
use crate::entity::EntityBase;
use crate::player::world::World;
use crate::world::chunk_cache::ChunkCache;

/// `ItemFishingRodBaseComponentImpl::THROW_FORCE`.
pub const THROW_FORCE: f64 = 0.8;
/// Usure de la canne : au lancer, et au moulinet d'une entité accrochée.
pub const DURABILITY_COST_CAST: u32 = 1;
pub const DURABILITY_COST_ENTITY: u32 = 3;
/// Attente avant l'approche sur BDS 1.26.66.1, en secondes de jeu.
const WAIT_SECONDS: std::ops::Range<i32> = 5..30;
const LURE_SECONDS_PER_LEVEL: i32 = 5;
const TICKS_PER_SECOND: i32 = 20;
const MAX_DISTANCE_FROM_OWNER_SQUARED: f64 = 32.0 * 32.0;
/// `EntityAgeComponentImpl(1200)` : un hameçon dure une minute.
const MAX_AGE: u32 = 1200;
/// Le lanceur est ignoré par les collisions pendant les 10 premiers ticks.
const OWNER_GRACE_TICKS: u32 = 10;
/// Taille de l'hameçon (`getBaseAABB`).
const SIZE: f64 = 0.25;
/// Physique d'un projectile Allay hors de l'eau.
const GRAVITY: f64 = 0.03;
const DRAG: f64 = 0.01;
/// `ParticleIds` (BUBBLE), envoyé en `LevelEvent` avec `ADD_PARTICLE_MASK`.
const PARTICLE_BUBBLE: i32 = 1;
const ADD_PARTICLE_MASK: i32 = 0x4000;
/// `EntityDataTypes.FISH_X`, `FISH_Z`, `FISH_ANGLE` dans Bedrock_v291 (Cloudburst).
const FISH_X: u32 = 33;
const FISH_Z: u32 = 34;
const FISH_ANGLE: u32 = 35;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Flying,
    Waiting,
    Attracting,
    Caught,
}

/// Le lanceur, vu par l'hameçon à ce tick.
#[derive(Debug, Clone, Copy)]
pub struct Owner {
    pub feet: Vec3,
    pub dimension: i32,
}

/// Ce que le moulinet produit, appliqué au monde par le gestionnaire.
#[derive(Debug, Default)]
pub struct Reel {
    /// Prise, lancée de l'hameçon vers le joueur.
    pub catch: Option<(ItemStack, [f32; 3], [f32; 3])>,
    /// Expérience déposée aux pieds du joueur.
    pub experience: Option<([f32; 3], u32)>,
    /// Entité accrochée tirée vers le joueur : runtime ID, joueur ou non, mouvement.
    pub pull: Option<(u64, bool, [f32; 3])>,
    /// Une entité était accrochée : la canne s'use de 3.
    pub caught_entity: bool,
}

/// Un hameçon lancé.
#[derive(Debug, Clone)]
pub struct FishingHook {
    unique_id: i64,
    position: Vec3,
    motion: Vec3,
    yaw: f64,
    pitch: f64,
    pub dimension: i32,
    pub owner: u64,
    luck: u8,
    lure: u8,
    hooked: Option<(u64, bool)>,
    state: State,
    in_open_water: bool,
    fishing_timer: i32,
    attract_timer: i32,
    attract_angle: f64,
    open_water_check_counter: u32,
    age: u32,
    pub despawn: bool,
    pending: Vec<(u32, Vec<u8>)>,
    /// AddActor déjà envoyé : les sons du lancer partent juste après, au premier passage de `sync`.
    announced: bool,
    metadata_dirty: bool,
}

fn length_squared(v: Vec3) -> f64 {
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2]
}

fn is_water(runtime_id: u32) -> bool {
    crate::liquids::water_height_percent(runtime_id).is_some()
}

/// Bloc ou liquide de la seconde couche (bloc submergé) en `pos`, sans charger le tronçon.
fn water_at(cache: &ChunkCache, pos: [i32; 3]) -> bool {
    cache
        .peek_block(pos[0], pos[1], pos[2])
        .is_some_and(is_water)
        || cache
            .peek_liquid(pos[0], pos[1], pos[2])
            .is_some_and(is_water)
}

impl FishingHook {
    /// `ItemFishingRodBaseComponentImpl::cast` : hameçon 0,3 bloc sous les yeux, lancé dans le regard. Sons de
    /// l'hameçon après son AddActor, relevés sur BDS 1.26.70.3 (`objets/dans-le-vide-fishing_rod`) : `disappeared`
    /// 0,52 bloc au-dessus des yeux, puis `throw` 0,3 bloc sous les yeux, l'un et l'autre 0,15 bloc devant.
    pub fn new(rod: &ItemStack, eye: Vec3, direction: Vec3, dimension: i32, owner: u64) -> Self {
        let enchantment = |kind| crate::item_extra_data::enchantment_level(rod, kind);
        let unique_id = crate::player_registry::next_entity_id();
        let horizontal = (direction[0] * direction[0] + direction[2] * direction[2]).sqrt();
        let ahead = |dy: f64| {
            let (fx, fz) = if horizontal > 0.0 {
                (direction[0] / horizontal, direction[2] / horizontal)
            } else {
                (0.0, 0.0)
            };
            [eye[0] + fx * 0.15, eye[1] + dy, eye[2] + fz * 0.15]
        };
        let pending = [
            (LevelSoundEvent::DISAPPEARED, ahead(0.52)),
            (LevelSoundEvent::THROW, ahead(-0.3)),
        ]
        .into_iter()
        .map(|(sound, at)| {
            (
                packet_id::LEVEL_SOUND_EVENT,
                hook_sound(sound, at, unique_id),
            )
        })
        .collect();
        Self {
            unique_id,
            position: [eye[0], eye[1] - 0.3, eye[2]],
            motion: direction.map(|c| c * THROW_FORCE),
            yaw: 0.0,
            pitch: 0.0,
            dimension,
            owner,
            luck: enchantment(EnchantmentKind::LuckOfTheSea),
            lure: enchantment(EnchantmentKind::Lure),
            hooked: None,
            state: State::Flying,
            in_open_water: true,
            fishing_timer: 0,
            attract_timer: 0,
            attract_angle: 0.0,
            open_water_check_counter: 0,
            age: 0,
            despawn: false,
            pending,
            announced: false,
            metadata_dirty: false,
        }
    }

    pub fn unique_id(&self) -> i64 {
        self.unique_id
    }

    fn bbox(&self) -> Aabb {
        Aabb::of_entity(self.position, SIZE, SIZE)
    }

    /// `isTouchingWater` : un bloc d'eau touche la boîte de l'hameçon.
    fn touching_water(&self, cache: &ChunkCache) -> bool {
        let bbox = self.bbox();
        let (min, max) = (
            bbox.min.map(|c| c.floor() as i32),
            bbox.max.map(|c| c.floor() as i32),
        );
        (min[0]..=max[0]).any(|x| {
            (min[1]..=max[1]).any(|y| (min[2]..=max[2]).any(|z| water_at(cache, [x, y, z])))
        })
    }

    /// Un tick de jeu (Allay `tick`) : physique, pêche, distance au lanceur, entité suivie. `targets` : les
    /// êtres vivants de la dimension, `raining` : la pluie de l'Overworld.
    pub fn update(
        &mut self,
        cache: &mut ChunkCache,
        owner: Option<Owner>,
        targets: &[Target],
        raining: bool,
        rng: &mut impl Rng,
    ) -> Option<Target> {
        let in_water = self.touching_water(cache);
        self.motion = self.next_motion(cache, in_water);
        let hit = self.apply_motion(cache, targets);
        self.age += 1;
        if self.age == 1 {
            // Étiquette visible dès le premier tick (voir `metadata`).
            self.metadata_dirty = true;
        }
        // `reappeared` deux ticks après le lancer, là où est l'hameçon, comme une flèche (BDS 1.26.70.3).
        if self.age == super::ARROW_REAPPEARED_TICKS {
            let sound = hook_sound(LevelSoundEvent::REAPPEARED, self.position, self.unique_id);
            self.pending.push((packet_id::LEVEL_SOUND_EVENT, sound));
        }
        if self.age > MAX_AGE {
            self.despawn = true;
        }
        self.update_fishing_state(cache, targets, raining, rng);
        // `checkDistanceFromOwner`.
        match owner {
            Some(o)
                if o.dimension == self.dimension
                    && ray::distance_squared(self.position, o.feet)
                        <= MAX_DISTANCE_FROM_OWNER_SQUARED => {}
            _ => self.despawn = true,
        }
        // `updateHookedEntityPosition` : aux yeux de l'entité accrochée.
        if let Some((id, _)) = self.hooked {
            if let Some(target) = targets.iter().find(|t| t.runtime_id == id) {
                self.position = target.eye;
            }
        }
        hit
    }

    /// `EntityFishingHookPhysicsComponentImpl::updateMotion`.
    fn next_motion(&self, cache: &ChunkCache, in_water: bool) -> Vec3 {
        let m = self.motion;
        if self.hooked.is_some() {
            return [0.0; 3];
        }
        if in_water {
            if self.position[1] < self.water_surface_y(cache) - 0.1 {
                [m[0] * 0.3, 0.15, m[2] * 0.3]
            } else {
                [m[0] * 0.9, m[1] * 0.3, m[2] * 0.9]
            }
        } else {
            [
                m[0] * (1.0 - DRAG),
                (m[1] - GRAVITY) * (1.0 - DRAG),
                m[2] * (1.0 - DRAG),
            ]
        }
    }

    /// `getWaterSurfaceY` : le dessus de la colonne d'eau où flotte l'hameçon.
    fn water_surface_y(&self, cache: &ChunkCache) -> f64 {
        let [x, mut y, z] = self.position.map(|c| c.floor() as i32);
        let top = cache.highest_loaded_y(x, z);
        while y < top {
            if !water_at(cache, [x, y + 1, z]) {
                return f64::from(y + 1);
            }
            y += 1;
        }
        f64::from(y)
    }

    /// `EntityProjectilePhysicsComponentImpl::applyMotion` : le plus proche des blocs et des entités sur le
    /// trajet arrête l'hameçon au point touché. Renvoie l'entité touchée, que l'hameçon accroche.
    fn apply_motion(&mut self, cache: &mut ChunkCache, targets: &[Target]) -> Option<Target> {
        if length_squared(self.motion) == 0.0 {
            return None;
        }
        let start = self.position;
        let end = [
            start[0] + self.motion[0],
            start[1] + self.motion[1],
            start[2] + self.motion[2],
        ];
        let mut nearest = f64::MAX;
        let mut point = end;
        let mut entity = None;
        for block in ray::voxels_between(start, end) {
            if !cache.is_loaded(block[0], block[2]) {
                continue;
            }
            let runtime_id = cache.get_block(block[0], block[1], block[2]);
            if let Some(result) = ray::block_intercept(runtime_id, block, start, end) {
                let distance = ray::distance_squared(start, result.point);
                if distance < nearest {
                    nearest = distance;
                    point = result.point;
                }
            }
        }
        if self.hooked.is_none() {
            for target in targets {
                if target.runtime_id == self.owner && self.age <= OWNER_GRACE_TICKS {
                    continue;
                }
                let Some(result) = target.bbox.calculate_intercept(start, end) else {
                    continue;
                };
                let distance = ray::distance_squared(start, result.point);
                if distance < nearest {
                    nearest = distance;
                    point = result.point;
                    entity = Some(*target);
                }
            }
        }
        let moved = [
            point[0] - start[0],
            point[1] - start[1],
            point[2] - start[2],
        ];
        if length_squared(moved) > 0.0 {
            let horizontal = (moved[0] * moved[0] + moved[2] * moved[2]).sqrt();
            self.yaw = moved[0].atan2(moved[2]).to_degrees();
            self.pitch = moved[1].atan2(horizontal).to_degrees();
        }
        self.position = point;
        // `onHitEntity` : la première entité touchée reste accrochée.
        if let Some(target) = entity {
            self.hooked = Some((target.runtime_id, target.is_player));
            self.metadata_dirty = true;
        }
        entity
    }

    /// `updateFishingState`.
    fn update_fishing_state(
        &mut self,
        cache: &ChunkCache,
        targets: &[Target],
        raining: bool,
        rng: &mut impl Rng,
    ) {
        if let Some((id, _)) = self.hooked {
            if !targets.iter().any(|t| t.runtime_id == id) {
                self.hooked = None;
                self.metadata_dirty = true;
            }
            return;
        }
        if !self.touching_water(cache) {
            self.state = State::Flying;
            return;
        }
        // Eau libre (trésors possibles) revue toutes les 20 ticks dans l'eau.
        self.open_water_check_counter += 1;
        if self.open_water_check_counter >= 20 {
            self.open_water_check_counter = 0;
            self.in_open_water = self.check_open_water(cache);
        }
        match self.state {
            State::Flying => self.start_waiting(cache, raining, rng),
            State::Waiting => {
                self.fishing_timer -= 1;
                if self.fishing_timer <= 0 {
                    self.start_attracting(rng);
                }
            }
            State::Attracting => {
                self.attract_timer -= 1;
                if self.attract_timer <= 0 {
                    self.start_caught(rng);
                } else if self.fish_over_water(cache) {
                    self.actor_event(actor_event::FISH_HOOK_POSITION);
                    self.metadata_dirty = true;
                }
            }
            State::Caught => {
                self.fishing_timer -= 1;
                if self.fishing_timer <= 0 {
                    // Touche manquée : nouvelle attente, trois fois plus longue.
                    self.start_waiting(cache, raining, rng);
                    self.fishing_timer *= 3;
                }
            }
        }
    }

    fn start_waiting(&mut self, cache: &ChunkCache, raining: bool, rng: &mut impl Rng) {
        self.state = State::Waiting;
        let sky = self.sees_sky(cache);
        self.fishing_timer = wait_time(self.lure, sky, raining && self.dimension == 0, rng);
    }

    fn start_attracting(&mut self, rng: &mut impl Rng) {
        self.state = State::Attracting;
        self.attract_timer = rng.gen_range(20..80);
        // shortcut: angle constant pendant l'approche, relever la loi du changement d'angle de BDS
        self.attract_angle = rng.gen::<f64>() * std::f64::consts::TAU;
    }

    /// BDS envoie un décalage relatif à l'hameçon dont le rayon diminue de 0,1 bloc par tick.
    fn fish_offset(&self) -> [f64; 2] {
        let distance = f64::from(self.attract_timer) * 0.1;
        let (sin, cos) = self.attract_angle.sin_cos();
        [sin * distance, cos * distance]
    }

    fn fish_over_water(&self, cache: &ChunkCache) -> bool {
        let [dx, dz] = self.fish_offset();
        let [x, y, z] = self.position;
        water_at(cache, [x + dx, y, z + dz].map(|c| c.floor() as i32))
    }

    /// `startCaught` puis `fishBites` : 10 ticks pour ferrer, l'hameçon plonge, bulles.
    fn start_caught(&mut self, rng: &mut impl Rng) {
        self.state = State::Caught;
        self.fishing_timer = 10;
        self.motion = [0.0, -0.2, 0.0];
        self.actor_event(actor_event::FISH_HOOK_HOOK);
        for _ in 0..5 {
            let at = [
                self.position[0] + rng.gen::<f64>() * 0.5 - 0.25,
                self.position[1],
                self.position[2] + rng.gen::<f64>() * 0.5 - 0.25,
            ];
            self.particle(at, PARTICLE_BUBBLE);
        }
    }

    fn actor_event(&mut self, event: u32) {
        let payload = combat_packets::encode_actor_event(self.unique_id as u64, event, 0);
        self.pending.push((packet_id::ACTOR_EVENT, payload));
    }

    fn particle(&mut self, at: Vec3, particle: i32) {
        let payload = LevelEvent {
            event_id: ADD_PARTICLE_MASK | particle,
            position: to_f32(at),
            event_data: 0,
        }
        .encode();
        self.pending.push((packet_id::LEVEL_EVENT, payload));
    }

    /// `canPosSeeSky` (Allay : la hauteur de la colonne) : aucun bloc au-dessus de l'hameçon.
    fn sees_sky(&self, cache: &ChunkCache) -> bool {
        let air = crate::world::block_registry::BLOCKS.air;
        let [x, y, z] = self.position.map(|c| c.floor() as i32);
        (y + 1..=cache.highest_loaded_y(x, z))
            .all(|y| cache.peek_block(x, y, z).is_none_or(|b| b == air))
    }

    /// `checkOpenWater` : de l'eau ou des blocs sans collision dans le volume 5 × 4 × 5 autour de l'hameçon.
    fn check_open_water(&self, cache: &ChunkCache) -> bool {
        let [cx, cy, cz] = self.position.map(|c| c.floor() as i32);
        for x in cx - 2..=cx + 2 {
            for y in cy - 1..=cy + 2 {
                for z in cz - 2..=cz + 2 {
                    let Some(block) = cache.peek_block(x, y, z) else {
                        continue;
                    };
                    if !is_water(block) && !ray::collision_boxes(block).is_empty() {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// `reelLine` : entité accrochée tirée vers le joueur, ou prise si le poisson mord. L'hameçon disparaît.
    pub fn reel(&mut self, owner_feet: Vec3, rng: &mut impl Rng) -> Reel {
        self.despawn = true;
        let mut reel = Reel {
            caught_entity: self.hooked.is_some(),
            ..Reel::default()
        };
        let motion = self.reel_motion(owner_feet);
        if let Some((id, is_player)) = self.hooked {
            reel.pull = Some((id, is_player, to_f32(motion)));
            return reel;
        }
        if self.state == State::Caught {
            let item = fishing_loot(self.luck, self.in_open_water, rng);
            reel.catch = Some((item, to_f32(self.position), to_f32(motion)));
            reel.experience = Some((to_f32(owner_feet), rng.gen_range(1..7)));
        }
        reel
    }

    /// `calculateReelMotion`.
    fn reel_motion(&self, owner: Vec3) -> Vec3 {
        let hook = self.position;
        let extra = ray::distance_squared(hook, owner).sqrt().sqrt();
        [
            (owner[0] - hook[0]) * 0.1,
            (owner[1] - hook[1]) * 0.1 + extra * 0.08,
            (owner[2] - hook[2]) * 0.1,
        ]
    }

    /// Allay `PacketEncoder::addEntityMetadata` : propriétaire et entité accrochée (-1 si aucune).
    fn metadata(&self) -> Vec<(u32, u32, MetadataValue)> {
        // BDS 1.26.70.3 (`entites/source-fishing_hook`) : AddActor invisible et sans étiquette, puis l'étiquette
        // au tick suivant, comme les projectiles invoqués.
        // shortcut: drapeau MOVING (bit 34) du premier SetActorData de BDS non envoyé, à reprendre avec une suite qui compare les SetActorData de l'hameçon.
        let shown = if self.age == 0 {
            entity_flags::INVISIBLE
        } else {
            entity_flags::CAN_SHOW_NAMETAG
        };
        let flags = entity_flags::HAS_GRAVITY | shown | entity_flags::HAS_COLLISION;
        let mut metadata = vec![
            (meta::FLAGS, meta::TYPE_LONG, MetadataValue::Long(flags)),
            (
                meta::OWNER_EID,
                meta::TYPE_LONG,
                MetadataValue::Long(crate::player_registry::unique_id_of(self.owner)),
            ),
            (
                meta::TARGET_EID,
                meta::TYPE_LONG,
                MetadataValue::Long(
                    self.hooked
                        .map_or(-1, |(id, _)| crate::player_registry::unique_id_of(id)),
                ),
            ),
            (
                meta::BOUNDING_BOX_WIDTH,
                meta::TYPE_FLOAT,
                MetadataValue::Float(SIZE as f32),
            ),
            (
                meta::BOUNDING_BOX_HEIGHT,
                meta::TYPE_FLOAT,
                MetadataValue::Float(SIZE as f32),
            ),
        ];
        if self.state == State::Attracting {
            let [x, z] = self.fish_offset();
            metadata.extend([
                (FISH_X, meta::TYPE_FLOAT, MetadataValue::Float(x as f32)),
                (FISH_Z, meta::TYPE_FLOAT, MetadataValue::Float(z as f32)),
                (
                    FISH_ANGLE,
                    meta::TYPE_FLOAT,
                    MetadataValue::Float(self.attract_angle as f32),
                ),
            ]);
        }
        metadata
    }

    fn base(&self) -> EntityBase {
        let mut base = EntityBase::new(
            "minecraft:fishing_hook",
            "minecraft:fishing_hook",
            "",
            to_f32(self.position),
            Vec::new(),
            self.metadata(),
        );
        base.entity_unique_id = self.unique_id;
        base.entity_runtime_id = self.unique_id as u64;
        base.velocity = to_f32(self.motion);
        base.yaw = self.yaw as f32;
        base.pitch = self.pitch as f32;
        base.head_yaw = self.yaw as f32;
        base.body_yaw = self.yaw as f32;
        base.dimension = self.dimension;
        base
    }

    /// Diffusion : apparition, position et mouvement à chaque tick, événements de la touche.
    pub fn sync(&mut self, world: &mut World) {
        let base = self.base();
        let mut packets = std::mem::take(&mut self.pending);
        if !self.announced {
            // `sync_entity` n'envoie que l'AddActor à qui découvre l'hameçon : les sons du lancer (`disappeared`,
            // `throw`) suivent dans un second passage, comme chez BDS 1.26.70.3 (`objets/dans-le-vide-fishing_rod`).
            self.announced = true;
            let add = || base.add_actor_packet();
            let at = to_f32(self.position);
            super::sync_entity(world, self.unique_id, self.dimension, at, false, &[], add);
            super::sync_entity(
                world,
                self.unique_id,
                self.dimension,
                at,
                false,
                &packets,
                add,
            );
            return;
        }
        if !self.despawn {
            packets.push((
                packet_id::MOVE_ACTOR_ABSOLUTE,
                base.move_absolute_packet(false, false),
            ));
            packets.push((packet_id::SET_ACTOR_MOTION, base.motion_packet()));
        }
        if self.metadata_dirty {
            packets.push((packet_id::SET_ACTOR_DATA, base.actor_data_packet()));
            self.metadata_dirty = false;
        }
        super::sync_entity(
            world,
            self.unique_id,
            self.dimension,
            to_f32(self.position),
            self.despawn,
            &packets,
            || base.add_actor_packet(),
        );
    }
}

/// Son de l'hameçon, au type `minecraft:fishing_hook`.
fn hook_sound(sound: &'static str, at: Vec3, unique_id: i64) -> Vec<u8> {
    LevelSoundEvent::actor_sound(
        sound,
        to_f32(at),
        "minecraft:fishing_hook",
        unique_id,
        false,
    )
    .encode()
}

/// Le tirage en secondes précède la réduction d'Appât et le plancher d'une seconde.
/// Les coefficients de pluie et d'abri viennent d'Allay.
fn wait_time(lure: u8, sees_sky: bool, raining: bool, rng: &mut impl Rng) -> i32 {
    let reduction = i32::from(lure) * LURE_SECONDS_PER_LEVEL;
    let ticks = (rng.gen_range(WAIT_SECONDS) - reduction).max(1) * TICKS_PER_SECOND;
    match (sees_sky, raining) {
        (false, true) => (f64::from(ticks) * 1.333) as i32,
        (false, false) => ticks * 2,
        (true, true) => ticks * 4 / 5,
        (true, false) => ticks,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Category {
    Fish,
    Treasure,
    Junk,
}

/// Une entrée de la table (`FishingLootRegistryLoader`) : nom, catégorie, poids, quantité, usure (part de la
/// solidité maximale, bornes comprises).
struct Loot {
    name: &'static str,
    category: Category,
    weight: f32,
    count: u16,
    wear: Option<(f32, f32)>,
    /// Niveaux de la fonction `enchant_with_levels` (trésors).
    enchant: Option<i32>,
}

const fn loot(name: &'static str, category: Category, weight: f32) -> Loot {
    Loot {
        name,
        category,
        weight,
        count: 1,
        wear: None,
        enchant: None,
    }
}

/// Niveaux des trésors enchantés (BDS `loot_tables/gameplay/fishing/treasure.json` : `enchant_with_levels`,
/// 30 niveaux, enchantements de trésor permis).
const TREASURE_LEVELS: Option<i32> = Some(30);

/// Table d'Allay ; l'arc, la canne et le livre des trésors sont enchantés comme dans la table de BDS.
const LOOT: &[Loot] = &[
    loot("minecraft:cod", Category::Fish, 0.60),
    loot("minecraft:salmon", Category::Fish, 0.25),
    loot("minecraft:tropical_fish", Category::Fish, 0.02),
    loot("minecraft:pufferfish", Category::Fish, 0.13),
    Loot {
        wear: Some((0.0, 0.25)),
        enchant: TREASURE_LEVELS,
        ..loot("minecraft:bow", Category::Treasure, 5.0)
    },
    Loot {
        enchant: TREASURE_LEVELS,
        ..loot("minecraft:book", Category::Treasure, 6.0)
    },
    Loot {
        wear: Some((0.0, 0.25)),
        enchant: TREASURE_LEVELS,
        ..loot("minecraft:fishing_rod", Category::Treasure, 5.0)
    },
    loot("minecraft:name_tag", Category::Treasure, 5.0),
    loot("minecraft:nautilus_shell", Category::Treasure, 5.0),
    loot("minecraft:saddle", Category::Treasure, 5.0),
    loot("minecraft:waterlily", Category::Treasure, 5.0),
    loot("minecraft:bowl", Category::Junk, 10.0),
    Loot {
        wear: Some((0.1, 0.9)),
        ..loot("minecraft:fishing_rod", Category::Junk, 2.0)
    },
    loot("minecraft:leather", Category::Junk, 10.0),
    Loot {
        wear: Some((0.1, 0.9)),
        ..loot("minecraft:leather_boots", Category::Junk, 10.0)
    },
    loot("minecraft:rotten_flesh", Category::Junk, 10.0),
    loot("minecraft:stick", Category::Junk, 5.0),
    loot("minecraft:string", Category::Junk, 5.0),
    loot("minecraft:potion", Category::Junk, 10.0),
    loot("minecraft:bone", Category::Junk, 10.0),
    Loot {
        count: 10,
        ..loot("minecraft:ink_sac", Category::Junk, 1.0)
    },
    loot("minecraft:tripwire_hook", Category::Junk, 10.0),
];

/// Sur BDS, `loot_tables/gameplay/fishing.json` applique la Chance de la mer aux poids des catégories.
fn category_chances(luck: u8) -> (f32, f32) {
    let luck = f32::from(luck);
    let treasure = 0.05 + 0.021 * luck;
    let junk = (0.10 - 0.0195 * luck).max(0.0);
    (treasure, junk)
}

/// `FishingLootTable::selectLoot` : catégorie, puis entrée au poids. Hors de l'eau libre, un trésor devient
/// un déchet.
pub fn fishing_loot(luck: u8, open_water: bool, rng: &mut impl Rng) -> ItemStack {
    let (treasure, junk) = category_chances(luck);
    let fish = 1.0 - treasure - junk;
    let roll = rng.gen::<f32>();
    let category = if roll < fish {
        Category::Fish
    } else if roll < fish + treasure && open_water {
        Category::Treasure
    } else {
        Category::Junk
    };
    let entries: Vec<&Loot> = LOOT.iter().filter(|l| l.category == category).collect();
    let total: f32 = entries.iter().map(|l| l.weight).sum();
    let mut pick = rng.gen::<f32>() * total;
    let entry = entries
        .iter()
        .find(|l| {
            pick -= l.weight;
            pick < 0.0
        })
        .or(entries.last())
        .expect("chaque catégorie a des entrées");
    let Some(mut item) = crate::block::world::item_stack(entry.name, entry.count) else {
        return ItemStack::AIR;
    };
    if let Some((low, high)) = entry.wear {
        let max = crate::durability::max_durability(&item).unwrap_or(0) as f32;
        let damage = (max * (low + rng.gen::<f32>() * (high - low))) as u32;
        crate::durability::apply_damage(&mut item, damage);
    }
    if let Some(levels) = entry.enchant {
        item = crate::station::enchanting::enchant_with_levels(&item, levels, true, rng);
    }
    item
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::StdRng;
    use rand::SeedableRng;

    #[test]
    fn wait_time_follows_lure_sky_and_rain() {
        let mut rng = StdRng::seed_from_u64(1);
        for level in 0..=3 {
            let mut observed = std::collections::BTreeSet::new();
            for _ in 0..512 {
                observed.insert(wait_time(level, true, false, &mut rng));
            }
            let min = if level == 0 { 100 } else { 20 };
            let max = 580 - i32::from(level) * 100;
            assert_eq!(observed, (min..=max).step_by(20).collect());
        }
        let dry = wait_time(0, true, false, &mut rng.clone());
        assert_eq!(wait_time(0, false, false, &mut rng.clone()), dry * 2);
        assert_eq!(wait_time(0, true, true, &mut rng.clone()), dry * 4 / 5);
        assert_eq!(
            wait_time(0, false, true, &mut rng),
            (f64::from(dry) * 1.333) as i32
        );
    }

    #[test]
    fn luck_raises_treasure_and_lowers_junk() {
        let (treasure, junk) = category_chances(0);
        assert!((treasure - 0.05).abs() < 1e-6 && (junk - 0.10).abs() < 1e-6);
        let (treasure, junk) = category_chances(3);
        assert!((treasure - 0.113).abs() < 1e-6 && (junk - 0.0415).abs() < 1e-6);
    }

    #[test]
    fn loot_is_never_treasure_outside_open_water() {
        let mut rng = StdRng::seed_from_u64(7);
        let treasures: Vec<&str> = LOOT
            .iter()
            .filter(|l| l.category == Category::Treasure && l.name != "minecraft:fishing_rod")
            .map(|l| l.name)
            .collect();
        let mut fish = 0;
        for _ in 0..2000 {
            let item = fishing_loot(3, false, &mut rng);
            let name = crate::player::items::item_name(&item).unwrap();
            assert!(!treasures.contains(&name), "{name}");
            if matches!(name, "minecraft:cod" | "minecraft:salmon") {
                fish += 1;
            }
        }
        assert!(fish > 1000);
    }

    #[test]
    fn hook_floats_bites_and_is_reeled_for_a_catch() {
        let mut cache = crate::block::testing::flat_cache("fishing");
        let ground = crate::block::testing::ground(&mut cache);
        let water = crate::world::block_registry::BLOCKS.water;
        for x in -3..=3 {
            for z in -3..=3 {
                for y in ground - 2..ground {
                    cache.set_block(x, y, z, water);
                }
            }
        }
        let mut rng = StdRng::seed_from_u64(3);
        let owner = Owner {
            feet: [0.5, f64::from(ground) + 2.0, -4.5],
            dimension: 0,
        };
        let eye = [0.5, f64::from(ground) + 3.6, -4.5];
        let mut hook = FishingHook::new(
            &ItemStack::AIR,
            eye,
            super::super::direction(0.0, 30.0),
            0,
            42,
        );
        let mut bitten = false;
        for _ in 0..MAX_AGE {
            hook.update(&mut cache, Some(owner), &[], false, &mut rng);
            if hook.state == State::Caught {
                bitten = true;
                break;
            }
        }
        assert!(bitten, "pas de touche en une minute");
        let event = |kind| combat_packets::encode_actor_event(hook.unique_id as u64, kind, 0);
        let approach = event(actor_event::FISH_HOOK_POSITION);
        let bite = event(actor_event::FISH_HOOK_HOOK);
        let mut events = hook.pending.iter().filter_map(|(id, payload)| {
            (*id == packet_id::ACTOR_EVENT && (*payload == approach || *payload == bite))
                .then_some(payload)
        });
        assert_eq!(events.next(), Some(&approach));
        assert_eq!(events.next_back(), Some(&bite));
        let reel = hook.reel(owner.feet, &mut rng);
        assert!(hook.despawn);
        let (item, _, motion) = reel.catch.expect("une prise");
        assert!(!item.is_air());
        assert!(motion[2] < 0.0, "la prise part vers le joueur");
        assert!(reel.experience.is_some_and(|(_, xp)| (1..7).contains(&xp)));
    }

    #[test]
    fn hook_catches_an_entity_and_pulls_it() {
        let mut cache = crate::block::testing::flat_cache("fishing-entity");
        let ground = f64::from(crate::block::testing::ground(&mut cache));
        let mut rng = StdRng::seed_from_u64(5);
        let target = Target {
            runtime_id: 9,
            bbox: Aabb::of_entity([0.5, ground, 3.5], 0.6, 1.8),
            eye: [0.5, ground + 1.62, 3.5],
            is_player: false,
            actor_type: "minecraft:pig",
        };
        let owner = Owner {
            feet: [0.5, ground, 0.5],
            dimension: 0,
        };
        let mut hook = FishingHook::new(
            &ItemStack::AIR,
            [0.5, ground + 1.62, 0.5],
            [0.0, 0.0, 1.0],
            0,
            42,
        );
        let mut caught = None;
        for _ in 0..20 {
            if let Some(t) = hook.update(&mut cache, Some(owner), &[target], false, &mut rng) {
                caught = Some(t.runtime_id);
                break;
            }
        }
        assert_eq!(caught, Some(9));
        hook.update(&mut cache, Some(owner), &[target], false, &mut rng);
        assert_eq!(hook.position, target.eye);
        let reel = hook.reel(owner.feet, &mut rng);
        assert!(reel.caught_entity);
        let (id, is_player, motion) = reel.pull.unwrap();
        assert_eq!((id, is_player), (9, false));
        assert!(motion[2] < 0.0);
    }
}

//! Area effect cloud: the cloud of a lingering potion and the breath of the ender dragon's fireball.
//!
//! Measured on BDS 1.26.70.3 (suite `nuages`, lingering potions of regeneration and harming at the player's feet;
//! `dragon/vol` for the dragon breath):
//! - the cloud appears one tick after the impact, at the centre of the block hit (floor + 0.5 on each axis), with an
//!   AddActor then, in the same tick, a SetActorData of all its keys except six;
//! - it checks the entities every 5 ticks from its fifth tick, and touches an entity again only once the
//!   `reapplication_delay` of its source has passed (40 ticks for the lingering potion: regeneration at 5, 45, 85…);
//! - each use adds `radius_on_use` to its radius (-0.5 for the potion) and sends the radius alone (key 61); a use that
//!   would take it below 0.5 does not happen, and the cloud stays at 0.5 until it ends;
//! - the server radius does not change between uses (key 97 is sent but no SetActorData follows);
//! - the RemoveActor leaves 602 ticks after the AddActor, for a 600-tick cloud.

use std::collections::HashMap;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{entity_flags, MetadataValue};

use super::meta::{TYPE_FLOAT, TYPE_INT, TYPE_SHORT};
use super::ray::{Aabb, Vec3};
use super::{mix_effect_colors, to_f32, Target, DEFAULT_SPLASH_COLOR};
use crate::effects::EffectInstance;
use crate::entity::EntityBase;
use crate::player::world::World;

/// Ticks between two checks of the entities in the cloud.
const CHECK_PERIOD: i32 = 5;
/// Ticks between the end of the duration and the RemoveActor (BDS: 602 ticks for a 600-tick cloud).
const REMOVAL_DELAY: i32 = 2;
/// Smallest radius a use can leave.
const MIN_RADIUS: f64 = 0.5;
/// Height of the box that picks the entities, centred on the cloud: the height BDS sends for the cloud (key 54).
/// BDS 1.26.70.3 touches a pig whose top is 0.6 below the cloud (`nuages/persistant-degats-cochon`) but not one
/// whose top is 1.6 below it, 2.7 blocks from the cloud (same harness, potion fallen beside the pit), and a player
/// whose feet are 0.5 above a breath cloud (`dragon/vol`).
// shortcut: box bounds known only within those cases (bottom between 0.6 and 1.6 below the cloud, top more than 0.5
// above); revisit with a harness that lowers a mob under a cloud by half blocks.
const HEIGHT: f64 = 1.8;

/// Metadata keys of the cloud (`EntityMetadataProperties`).
const POTION_COLOR: u32 = 8;
const POTION_AUX_VALUE: u32 = 36;
const AREA_EFFECT_CLOUD_RADIUS: u32 = 61;
const AREA_EFFECT_CLOUD_PARTICLE_ID: u32 = 63;
const AREA_EFFECT_CLOUD_DURATION: u32 = 95;
const AREA_EFFECT_CLOUD_RADIUS_PER_TICK: u32 = 97;
const AREA_EFFECT_CLOUD_RADIUS_CHANGE_ON_PICKUP: u32 = 98;
const AREA_EFFECT_CLOUD_PICKUP_COUNT: u32 = 99;
/// Keys of the AddActor left out of the SetActorData that follows it (BDS 1.26.70.3).
const SPAWN_DATA_SKIPPED: [u32; 6] = [38, 53, 54, 56, 74, 139];

/// Settings of a cloud: `spawn_aoe_cloud` of its source in the vanilla behavior pack, and the values BDS 1.26.70.3
/// sends in its AddActor.
#[derive(Debug, Clone, Copy)]
pub struct CloudKind {
    /// Lifetime in ticks (`duration` × 20).
    duration: i32,
    radius: f64,
    radius_on_use: f64,
    reapplication_delay: i32,
    /// Particle shown by the client (key 63).
    particle: i32,
    /// Key 97 as BDS sends it.
    shown_radius_per_tick: f32,
    affect_owner: bool,
    /// An instant effect touches again at each check, without the reapplication delay: lingering potions of BDS
    /// 1.26.70.3 (`nuages/persistant-degats`, `nuages/persistant-degats-cochon`), not the dragon breath, whose
    /// harming hits a player every 20 ticks (`dragon/vol`).
    instant_every_check: bool,
    /// Colour sent in key 8 when it is not the colour of the effects.
    color: Option<i32>,
}

/// `lingering_potion.json`: 30 s, radius 3, -0.5 per use, 40 ticks between two uses on the same entity.
pub const LINGERING: CloudKind = CloudKind {
    duration: 600,
    radius: 3.0,
    radius_on_use: -0.5,
    reapplication_delay: 40,
    particle: 35,
    shown_radius_per_tick: 0.000_833_333_35,
    affect_owner: true,
    instant_every_check: true,
    color: None,
};

/// `dragon_fireball.json`: 120 s, radius 6, no change per use, 20 ticks between two uses, `affect_owner` false.
pub const DRAGON_BREATH: CloudKind = CloudKind {
    duration: 2400,
    radius: 6.0,
    radius_on_use: 0.0,
    reapplication_delay: 20,
    particle: 49,
    shown_radius_per_tick: -0.0,
    affect_owner: false,
    instant_every_check: false,
    color: None,
};

/// Flames of the perched dragon. BDS 1.26.70.3 (`dragon/flammes`) sends the keys of [`DRAGON_BREATH`] with a radius of 5,
/// a duration of 200 ticks and the colour 14418159 (Java's `SittingFlaming`: radius 5, 200 ticks, harming).
// shortcut: 20 ticks between two uses taken from the fireball cloud, no player stood in the flames of the harness;
// revisit with a harness where the player stands in front of the perched dragon.
pub const DRAGON_FLAME: CloudKind = CloudKind {
    duration: 200,
    radius: 5.0,
    color: Some(14_418_159),
    ..DRAGON_BREATH
};

/// Potion of the dragon breath (`potion: 23`, harming).
pub const DRAGON_BREATH_POTION: u16 = 23;

#[derive(Debug, Clone)]
pub struct EffectCloud {
    unique_id: i64,
    position: Vec3,
    pub dimension: i32,
    owner: Option<u64>,
    kind: CloudKind,
    potion: u16,
    effects: Vec<EffectInstance>,
    age: i32,
    radius: f64,
    /// Runtime ID → age from which the entity can be touched again.
    victims: HashMap<u64, i32>,
    /// Ticks left before the cloud appears (one after the impact).
    spawn_delay: i32,
    /// Sound sent right after the AddActor (`land` of the potion, `explode` of the dragon fireball).
    spawn_sound: Option<Vec<u8>>,
    pub despawn: bool,
    spawned: bool,
    radius_dirty: bool,
}

impl EffectCloud {
    pub fn new(
        position: Vec3,
        dimension: i32,
        owner: Option<u64>,
        kind: CloudKind,
        potion: u16,
        effects: Vec<EffectInstance>,
    ) -> Self {
        Self {
            unique_id: crate::player_registry::next_entity_id(),
            position,
            dimension,
            owner,
            kind,
            potion,
            effects,
            age: 0,
            radius: kind.radius,
            victims: HashMap::new(),
            spawn_delay: 1,
            spawn_sound: None,
            despawn: false,
            spawned: false,
            radius_dirty: false,
        }
    }

    /// Cloud at the centre of the block that holds `point`, as BDS places it.
    pub fn at_block(point: Vec3) -> Vec3 {
        point.map(|v| v.floor() + 0.5)
    }

    pub fn with_spawn_sound(mut self, payload: Vec<u8>) -> Self {
        self.spawn_sound = Some(payload);
        self
    }

    /// Radius the cloud acts in: the radius it sends (key 61, changed by each use) plus the growth of key 97 since
    /// its appearance. In `nuages/persistant-degats`, BDS leaves a player 1.12 blocks from a cloud of radius 1 alone
    /// until 145 ticks (1 + 145 × 0.000833 = 1.121) and touches him then.
    fn reach(&self) -> f64 {
        self.radius + f64::from(self.kind.shown_radius_per_tick) * f64::from(self.age)
    }

    /// Cloud box: a disc of the reach (width `reach × 2`), `HEIGHT` high, centred on the cloud.
    fn bbox(&self) -> Aabb {
        let [x, y, z] = self.position;
        Aabb::of_entity([x, y - HEIGHT / 2.0, z], self.reach() * 2.0, HEIGHT)
    }

    /// One game tick. Returns, for each entity touched, the effects to apply: duration divided by 4, instant effects
    /// at half potency (applied by the caller). The distance is measured in three dimensions from the cloud to the
    /// Bedrock position of the entity: the eyes of a player, the feet of a mob (BDS 1.26.70.3: a player 1.12 blocks
    /// above the cloud is touched again at 145 ticks in `nuages/persistant-degats`, a pig thrown up and down by
    /// the hits is touched while its feet are in reach in `nuages/persistant-degats-cochon`).
    pub fn update(&mut self, targets: &[Target]) -> Vec<(u64, Vec<EffectInstance>)> {
        if self.spawn_delay > 0 {
            self.spawn_delay -= 1;
            return Vec::new();
        }
        self.age += 1;
        if self.age >= self.kind.duration + REMOVAL_DELAY {
            self.despawn = true;
            return Vec::new();
        }
        // No check once the duration is over: in `nuages/persistant-degats-cochon`, the pig 1.5 blocks below the
        // cloud is not touched at 600 ticks, when the reach (1 + 600 × 0.000833) is 1.5.
        if self.age >= self.kind.duration || self.age % CHECK_PERIOD != 0 {
            return Vec::new();
        }
        let age = self.age;
        self.victims.retain(|_, expiration| age < *expiration);

        let bbox = self.bbox();
        let mut out = Vec::new();
        for target in targets {
            if !target.bbox.intersects(&bbox) || self.victims.contains_key(&target.runtime_id) {
                continue;
            }
            if !self.kind.affect_owner && self.owner == Some(target.runtime_id) {
                continue;
            }
            // `Actor::getPosition`: the eyes of a player, the feet of a mob.
            let at = if target.is_player {
                target.eye
            } else {
                [
                    (target.bbox.min[0] + target.bbox.max[0]) / 2.0,
                    target.bbox.min[1],
                    (target.bbox.min[2] + target.bbox.max[2]) / 2.0,
                ]
            };
            let (dx, dy, dz) = (
                at[0] - self.position[0],
                at[1] - self.position[1],
                at[2] - self.position[2],
            );
            let reach = self.reach();
            if dx * dx + dy * dy + dz * dz > reach * reach {
                continue;
            }
            if self.radius + self.kind.radius_on_use < MIN_RADIUS {
                break;
            }
            out.push((target.runtime_id, self.effects.clone()));
            let instant =
                !self.effects.is_empty() && self.effects.iter().all(|e| e.kind.is_instant());
            if self.kind.reapplication_delay != 0 && !(instant && self.kind.instant_every_check) {
                self.victims
                    .insert(target.runtime_id, age + self.kind.reapplication_delay);
            }
            if self.kind.radius_on_use != 0.0 {
                self.radius += self.kind.radius_on_use;
                self.radius_dirty = true;
            }
        }
        out
    }

    /// The AddActor keys of BDS 1.26.70.3: those of an actor without a mob body, then the cloud's own.
    fn metadata(&self) -> Vec<(u32, u32, MetadataValue)> {
        use MetadataValue::{Float, Int, Short};
        let color = self.kind.color.unwrap_or_else(|| {
            mix_effect_colors(&self.effects).unwrap_or(DEFAULT_SPLASH_COLOR) as i32
        });
        let mut metadata = crate::entity::plain_actor_metadata(
            entity_flags::HAS_GRAVITY | entity_flags::FIRE_IMMUNE,
            -1,
            [0.6, 1.8],
            i64::MIN,
        );
        metadata.extend([
            (POTION_COLOR, TYPE_INT, Int(color)),
            (POTION_AUX_VALUE, TYPE_SHORT, Short(self.potion as i16)),
            (
                AREA_EFFECT_CLOUD_RADIUS,
                TYPE_FLOAT,
                Float(self.radius as f32),
            ),
            (
                AREA_EFFECT_CLOUD_PARTICLE_ID,
                TYPE_INT,
                Int(self.kind.particle),
            ),
            (
                AREA_EFFECT_CLOUD_DURATION,
                TYPE_INT,
                Int(self.kind.duration),
            ),
            (
                AREA_EFFECT_CLOUD_RADIUS_PER_TICK,
                TYPE_FLOAT,
                Float(self.kind.shown_radius_per_tick),
            ),
            (
                AREA_EFFECT_CLOUD_RADIUS_CHANGE_ON_PICKUP,
                TYPE_FLOAT,
                Float(-0.5),
            ),
            (AREA_EFFECT_CLOUD_PICKUP_COUNT, TYPE_INT, Int(0)),
        ]);
        metadata
    }

    fn base(&self, metadata: Vec<(u32, u32, MetadataValue)>) -> EntityBase {
        let mut base = EntityBase::new(
            "minecraft:area_effect_cloud",
            "minecraft:area_effect_cloud",
            "",
            to_f32(self.position),
            Vec::new(),
            metadata,
        );
        base.entity_unique_id = self.unique_id;
        base.entity_runtime_id = self.unique_id as u64;
        base.dimension = self.dimension;
        base
    }

    /// Broadcast: appearance (AddActor, sound, SetActorData of the spawn, in BDS order), radius after a use,
    /// removal.
    pub fn sync(&mut self, world: &mut World) {
        if self.spawn_delay > 0 {
            return;
        }
        let mut packets = Vec::new();
        if self.radius_dirty && self.spawned {
            let radius = vec![(
                AREA_EFFECT_CLOUD_RADIUS,
                TYPE_FLOAT,
                MetadataValue::Float(self.radius as f32),
            )];
            packets.push((
                packet_id::SET_ACTOR_DATA,
                self.base(radius).actor_data_packet(),
            ));
        }
        self.radius_dirty = false;
        let base = self.base(self.metadata());
        super::sync_entity(
            world,
            self.unique_id,
            self.dimension,
            to_f32(self.position),
            self.despawn,
            &packets,
            || base.add_actor_packet(),
        );
        if self.spawned {
            return;
        }
        self.spawned = true;
        let position = to_f32(self.position);
        if let Some(sound) = self.spawn_sound.take() {
            super::broadcast_near(
                world,
                self.dimension,
                position,
                packet_id::LEVEL_SOUND_EVENT,
                &sound,
            );
        }
        let mut spawn_data = self.metadata();
        spawn_data.retain(|(key, _, _)| !SPAWN_DATA_SKIPPED.contains(key));
        super::broadcast_near(
            world,
            self.dimension,
            position,
            packet_id::SET_ACTOR_DATA,
            &self.base(spawn_data).actor_data_packet(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::EffectKind;

    fn player_at(runtime_id: u64, feet: Vec3) -> Target {
        Target {
            runtime_id,
            bbox: Aabb::of_entity(feet, 0.6, 1.8),
            eye: [feet[0], feet[1] + 1.62, feet[2]],
            is_player: true,
            actor_type: "minecraft:player",
        }
    }

    fn lingering() -> EffectCloud {
        EffectCloud::new(
            [0.5, 64.5, 0.5],
            0,
            None,
            LINGERING,
            28,
            vec![EffectInstance::new(EffectKind::Regeneration, 900, 0)],
        )
    }

    #[test]
    fn lingering_cloud_follows_bds() {
        // `nuages/persistant-regeneration`: uses 5, 45, 85, 125 and 165 ticks after the AddActor, radius 3 down to
        // 0.5, then none until the RemoveActor 602 ticks after the AddActor.
        let mut cloud = lingering();
        let targets = [player_at(7, [0.5, 64.0, 0.5])];
        // Tick after the impact: the cloud appears (AddActor) without acting.
        assert!(cloud.update(&targets).is_empty());
        let mut uses = Vec::new();
        for tick in 1..=700 {
            if !cloud.update(&targets).is_empty() {
                uses.push(tick);
            }
            if cloud.despawn {
                assert_eq!(tick, 602);
                break;
            }
        }
        assert_eq!(uses, [5, 45, 85, 125, 165]);
        assert_eq!(cloud.radius, 0.5);
        assert!(cloud.despawn);
    }

    #[test]
    fn instant_lingering_cloud_follows_bds() {
        // `nuages/persistant-degats`: a lingering potion of harming at the feet of the player who threw it touches
        // him at each check while his eyes, 1.12 above the cloud, are in reach, then again at 145 ticks when the
        // growth of the radius (key 97) brings the reach of 1 to 1.12.
        let mut cloud = EffectCloud::new(
            [0.5, 64.5, 0.5],
            0,
            Some(7),
            LINGERING,
            23,
            vec![EffectInstance::new(EffectKind::InstantDamage, 1, 0)],
        );
        let targets = [player_at(7, [0.5, 64.0, 0.5])];
        // Call 0 is the tick after the impact, when the cloud appears: call `n` is `n` ticks after the AddActor.
        let uses: Vec<i32> = (0..=700)
            .filter(|_| !cloud.update(&targets).is_empty())
            .collect();
        assert_eq!(uses, [5, 10, 15, 20, 145]);
        assert_eq!(cloud.radius, 0.5);
    }

    #[test]
    fn cloud_reaches_a_mob_below_it() {
        // `nuages/persistant-degats-cochon`: the pig whose feet are 1.5 below the cloud (its top 0.6 below) is
        // touched by the first check; one 2.5 below and 1 aside, 2.7 from the cloud, is not.
        let mob = |runtime_id, feet: Vec3| Target {
            runtime_id,
            bbox: Aabb::of_entity(feet, 0.9, 0.9),
            eye: [feet[0], feet[1] + 0.765, feet[2]],
            is_player: false,
            actor_type: "minecraft:pig",
        };
        let targets = [mob(1, [0.5, 63.0, 0.5]), mob(2, [1.5, 62.0, 0.5])];
        let mut cloud = lingering();
        let touched: Vec<u64> = (0..=5)
            .flat_map(|_| cloud.update(&targets))
            .map(|(id, _)| id)
            .collect();
        assert_eq!(touched, [1]);
    }

    #[test]
    fn dragon_breath_spares_its_owner() {
        let mut cloud =
            EffectCloud::new([0.5, 64.5, 0.5], 0, Some(9), DRAGON_BREATH, 23, Vec::new());
        let targets = [
            player_at(9, [0.5, 64.0, 0.5]),
            player_at(7, [3.0, 64.0, 0.5]),
        ];
        let mut touched = Vec::new();
        for _ in 0..=30 {
            touched.extend(cloud.update(&targets).into_iter().map(|(id, _)| id));
        }
        // Ticks 5 and 25 after the AddActor, never the dragon; the radius stays 6.
        assert_eq!(touched, [7, 7]);
        assert_eq!(cloud.radius, 6.0);
    }

    #[test]
    fn cloud_ignores_targets_outside_the_disc() {
        let mut cloud = lingering();
        let targets = [player_at(7, [4.0, 64.0, 0.5])];
        let hits: usize = (0..20).map(|_| cloud.update(&targets).len()).sum();
        assert_eq!(hits, 0);
    }
}

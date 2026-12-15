//! Nuage d'effet d'une potion persistante, port de PMMP `entity/object/AreaEffectCloud`.

use std::collections::HashMap;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{entity_flags, MetadataValue};

use super::ray::{Aabb, Vec3};
use super::{meta, mix_effect_colors, to_f32, Target, DEFAULT_SPLASH_COLOR};
use crate::effects::EffectInstance;
use crate::entity::EntityBase;
use crate::player::world::World;

/// `AreaEffectCloud::DEFAULT_*`.
const DEFAULT_DURATION: i32 = 600;
const UPDATE_DELAY: i32 = 10;
const REAPPLICATION_DELAY: i32 = 40;
const DEFAULT_RADIUS: f64 = 3.0;
const DEFAULT_RADIUS_CHANGE_ON_USE: f64 = -0.5;
const DEFAULT_RADIUS_CHANGE_PER_TICK: f64 = -(DEFAULT_RADIUS / DEFAULT_DURATION as f64);
/// Hauteur du nuage (`getInitialSizeInfo`).
const HEIGHT: f64 = 0.5;

/// Clés de métadonnées propres au nuage (`EntityMetadataProperties`).
const POTION_COLOR: u32 = 8;
const POTION_AMBIENT: u32 = 9;
const AREA_EFFECT_CLOUD_RADIUS: u32 = 61;
const AREA_EFFECT_CLOUD_WAITING: u32 = 62;
const AREA_EFFECT_CLOUD_DURATION: u32 = 95;
const AREA_EFFECT_CLOUD_SPAWN_TIME: u32 = 96;
const AREA_EFFECT_CLOUD_RADIUS_PER_TICK: u32 = 97;
const AREA_EFFECT_CLOUD_RADIUS_CHANGE_ON_PICKUP: u32 = 98;
const AREA_EFFECT_CLOUD_PICKUP_COUNT: u32 = 99;

#[derive(Debug, Clone)]
pub struct EffectCloud {
    unique_id: i64,
    position: Vec3,
    pub dimension: i32,
    owner: Option<u64>,
    effects: Vec<EffectInstance>,
    age: i32,
    max_age: i32,
    max_age_change_on_use: i32,
    reapplication_delay: i32,
    radius: f64,
    radius_change_on_use: f64,
    radius_change_per_tick: f64,
    /// Runtime ID → âge à partir duquel l'entité peut être touchée à nouveau.
    victims: HashMap<u64, i32>,
    pub despawn: bool,
    spawned: bool,
    metadata_dirty: bool,
}

impl EffectCloud {
    pub fn new(
        position: Vec3,
        dimension: i32,
        owner: Option<u64>,
        effects: Vec<EffectInstance>,
    ) -> Self {
        Self {
            unique_id: crate::player_registry::next_entity_id(),
            position,
            dimension,
            owner,
            effects,
            age: 0,
            max_age: DEFAULT_DURATION,
            max_age_change_on_use: 0,
            reapplication_delay: REAPPLICATION_DELAY,
            radius: DEFAULT_RADIUS,
            radius_change_on_use: DEFAULT_RADIUS_CHANGE_ON_USE,
            radius_change_per_tick: DEFAULT_RADIUS_CHANGE_PER_TICK,
            victims: HashMap::new(),
            despawn: false,
            spawned: false,
            metadata_dirty: false,
        }
    }

    /// Boîte du nuage : un disque de `radius` (largeur `radius × 2`), haut de 0,5.
    fn bbox(&self) -> Aabb {
        Aabb::of_entity(self.position, self.radius * 2.0, HEIGHT)
    }

    fn set_radius(&mut self, radius: f64) {
        self.radius = radius;
        self.metadata_dirty = true;
    }

    /// Un tick de jeu (`AreaEffectCloud::entityBaseTick`). Renvoie, pour chaque entité touchée,
    /// les effets à appliquer : durée divisée par 4, effets instantanés à mi-puissance (appliqués
    /// par l'appelant).
    pub fn update(&mut self, targets: &[Target]) -> Vec<(u64, Vec<EffectInstance>)> {
        self.age += 1;
        let radius = self.radius + self.radius_change_per_tick;
        if radius < 0.5 {
            self.despawn = true;
            return Vec::new();
        }
        self.set_radius(radius);
        if self.age < UPDATE_DELAY || self.age % UPDATE_DELAY != 0 {
            return Vec::new();
        }
        if self.age > self.max_age {
            self.despawn = true;
            return Vec::new();
        }
        let age = self.age;
        self.victims.retain(|_, expiration| age < *expiration);

        let bbox = self.bbox();
        let mut touched = Vec::new();
        let mut radius_change = 0.0;
        let mut max_age_change = 0;
        for target in targets {
            if !target.bbox.intersects(&bbox) || self.victims.contains_key(&target.runtime_id) {
                continue;
            }
            // `Entity::getPosition` : les pieds.
            let feet = [
                (target.bbox.min[0] + target.bbox.max[0]) / 2.0,
                (target.bbox.min[2] + target.bbox.max[2]) / 2.0,
            ];
            let dx = feet[0] - self.position[0];
            let dz = feet[1] - self.position[2];
            if dx * dx + dz * dz > self.radius * self.radius {
                continue;
            }
            touched.push(target.runtime_id);
            if self.radius_change_on_use != 0.0 {
                radius_change += self.radius_change_on_use;
                if self.radius + radius_change <= 0.0 {
                    break;
                }
            }
            if self.max_age_change_on_use != 0 {
                max_age_change += self.max_age_change_on_use;
                if self.max_age + max_age_change <= 0 {
                    break;
                }
            }
        }
        if touched.is_empty() {
            return Vec::new();
        }

        let mut out = Vec::new();
        for runtime_id in touched {
            out.push((runtime_id, self.effects.clone()));
            if self.reapplication_delay != 0 {
                self.victims
                    .insert(runtime_id, self.age + self.reapplication_delay);
            }
        }
        let radius = self.radius + radius_change;
        let max_age = self.max_age + max_age_change;
        if radius <= 0.0 || max_age <= 0 {
            self.despawn = true;
            return out;
        }
        self.set_radius(radius);
        self.max_age = max_age;
        out
    }

    /// `Entity::syncNetworkData` puis `AreaEffectCloud::syncNetworkData`.
    // shortcut: métadonnées de PMMP (20 clés) ; l'AddActor de BDS 1.26.70.3 en a 40, drapeaux et clé 63 compris (`entites/source-lingering_potion`), à reprendre avec un harnais qui compare le nuage.
    fn metadata(&self) -> Vec<(u32, u32, MetadataValue)> {
        let flags = entity_flags::HAS_GRAVITY
            | entity_flags::CAN_SHOW_NAMETAG
            | entity_flags::HAS_COLLISION;
        let color = mix_effect_colors(&self.effects).unwrap_or(DEFAULT_SPLASH_COLOR);
        vec![
            (meta::FLAGS, meta::TYPE_LONG, MetadataValue::Long(flags)),
            (meta::COLOR, meta::TYPE_BYTE, MetadataValue::Byte(0)),
            (
                meta::NAMETAG,
                meta::TYPE_STRING,
                MetadataValue::String(String::new()),
            ),
            (
                meta::OWNER_EID,
                meta::TYPE_LONG,
                MetadataValue::Long(self.owner.map_or(-1, crate::player_registry::unique_id_of)),
            ),
            (meta::TARGET_EID, meta::TYPE_LONG, MetadataValue::Long(0)),
            (
                meta::LEAD_HOLDER_EID,
                meta::TYPE_LONG,
                MetadataValue::Long(-1),
            ),
            (meta::SCALE, meta::TYPE_FLOAT, MetadataValue::Float(1.0)),
            (
                meta::BOUNDING_BOX_WIDTH,
                meta::TYPE_FLOAT,
                MetadataValue::Float((self.radius * 2.0) as f32),
            ),
            (
                meta::BOUNDING_BOX_HEIGHT,
                meta::TYPE_FLOAT,
                MetadataValue::Float(HEIGHT as f32),
            ),
            (
                meta::ALWAYS_SHOW_NAMETAG,
                meta::TYPE_BYTE,
                MetadataValue::Byte(0),
            ),
            (
                meta::SCORE_TAG,
                meta::TYPE_STRING,
                MetadataValue::String(String::new()),
            ),
            (
                AREA_EFFECT_CLOUD_RADIUS,
                meta::TYPE_FLOAT,
                MetadataValue::Float(self.radius as f32),
            ),
            (
                POTION_COLOR,
                meta::TYPE_INT,
                MetadataValue::Int(color as i32),
            ),
            // Valeurs qui coupent la logique du client (PMMP) : le serveur fait rétrécir le nuage.
            (POTION_AMBIENT, meta::TYPE_BYTE, MetadataValue::Byte(0)),
            (
                AREA_EFFECT_CLOUD_DURATION,
                meta::TYPE_INT,
                MetadataValue::Int(-1),
            ),
            (
                AREA_EFFECT_CLOUD_RADIUS_CHANGE_ON_PICKUP,
                meta::TYPE_FLOAT,
                MetadataValue::Float(0.0),
            ),
            (
                AREA_EFFECT_CLOUD_RADIUS_PER_TICK,
                meta::TYPE_FLOAT,
                MetadataValue::Float(0.0),
            ),
            (
                AREA_EFFECT_CLOUD_SPAWN_TIME,
                meta::TYPE_INT,
                MetadataValue::Int(0),
            ),
            // PMMP l'écrit en flottant ; la clé est un entier (BedrockProtocol, gophertunnel).
            (
                AREA_EFFECT_CLOUD_PICKUP_COUNT,
                meta::TYPE_INT,
                MetadataValue::Int(0),
            ),
            (
                AREA_EFFECT_CLOUD_WAITING,
                meta::TYPE_INT,
                MetadataValue::Int(0),
            ),
        ]
    }

    fn base(&self) -> EntityBase {
        let mut base = EntityBase::new(
            "minecraft:area_effect_cloud",
            "minecraft:area_effect_cloud",
            "",
            to_f32(self.position),
            Vec::new(),
            self.metadata(),
        );
        base.entity_unique_id = self.unique_id;
        base.entity_runtime_id = self.unique_id as u64;
        base.dimension = self.dimension;
        base
    }

    /// Diffusion : apparition, rayon changé, disparition.
    pub fn sync(&mut self, world: &mut World) {
        let base = self.base();
        let mut packets = Vec::new();
        if self.metadata_dirty && self.spawned {
            packets.push((packet_id::SET_ACTOR_DATA, base.actor_data_packet()));
        }
        self.metadata_dirty = false;
        self.spawned = true;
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

    #[test]
    fn cloud_applies_every_ten_ticks_then_waits() {
        let mut cloud = EffectCloud::new(
            [0.5, 64.5, 0.5],
            0,
            None,
            vec![EffectInstance::new(EffectKind::Poison, 900, 0)],
        );
        let targets = [player_at(7, [0.5, 64.0, 0.5])];
        let mut hits = 0;
        for _ in 0..60 {
            hits += cloud.update(&targets).len();
        }
        // Ticks 10 et 50 (délai de 40 entre deux applications).
        assert_eq!(hits, 2);
        // Le rayon a perdu 0,5 par application et 3/600 par tick.
        let expected = DEFAULT_RADIUS - 2.0 * 0.5 - 60.0 * DEFAULT_RADIUS / 600.0;
        assert!((cloud.radius - expected).abs() < 1e-9);
    }

    #[test]
    fn cloud_ignores_targets_outside_the_disc() {
        let mut cloud = EffectCloud::new([0.5, 64.5, 0.5], 0, None, Vec::new());
        let targets = [player_at(7, [4.0, 64.0, 0.5])];
        let hits: usize = (0..20).map(|_| cloud.update(&targets).len()).sum();
        assert_eq!(hits, 0);
    }
}

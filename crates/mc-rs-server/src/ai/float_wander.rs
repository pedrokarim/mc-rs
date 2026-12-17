//! Vol libre `minecraft:behavior.float_wander`, commun à la chauve-souris et au ghast : un point tiré au hasard autour
//! du mob, rejoint par une accélération constante, puis une traînée par axe.
//!
//! Relevés : chauve-souris sur BDS 1.26.66.1 (`cx-bat-room-bds`) ; ghast sur BDS 1.26.70.3
//! (`volants-restes/ghast-sans-cible`), dont le déplacement suit v = 0,91 × v + 0,03 vers le point, 0,03 étant son
//! attribut `movement` (vitesse établie de 0,33 bloc par tick, écarts sous 0,005 bloc par tick sur deux secondes).

use mc_rs_proto::packets::player::entity_flags;
use rand::Rng;
use serde::Deserialize;

use super::controller::{face_flight, flight_offset};
use super::ControlCtx;
use crate::mob_entities::MobKind;

/// Paramètres de `minecraft:behavior.float_wander`, avec les valeurs par défaut de la documentation de Mojang.
#[derive(Deserialize, Clone, Copy)]
pub(super) struct FloatWander {
    #[serde(default)]
    float_duration: [f32; 2],
    #[serde(default = "default_xz_dist")]
    xz_dist: f64,
    #[serde(default = "default_y_dist")]
    y_dist: f64,
    #[serde(default)]
    y_offset: f64,
}

fn default_xz_dist() -> f64 {
    10.0
}

fn default_y_dist() -> f64 {
    7.0
}

/// Vol d'un mob qui erre en l'air : point visé, accélération (`movement` du mob) et traînée par axe.
pub(super) struct FloatFlight {
    wander: FloatWander,
    acceleration: f32,
    /// Part de la vitesse gardée d'un tick à l'autre, par axe.
    retention: [f32; 3],
    ticks_left: u32,
}

impl FloatFlight {
    /// Vol de `kind`, paramètres lus dans sa définition vanilla.
    pub fn new(kind: MobKind, retention: [f32; 3]) -> Self {
        let definition = crate::mob_definitions::get(kind.actor_type())
            .expect("Définition d'un mob qui vole en errant");
        let wander = serde_json::from_value(definition.behaviors["float_wander"].clone())
            .expect("Paramètres de float_wander");
        Self {
            wander,
            acceleration: kind.movement_speed(),
            retention,
            ticks_left: 0,
        }
    }

    /// Le prochain tick tire un nouveau point.
    pub fn reset(&mut self) {
        self.ticks_left = 0;
    }

    /// Un tick de vol : point visé (tiré quand le précédent a duré son temps), accélération, déplacement avec les
    /// collisions, drapeau MOVING, traînée. Le mob regarde dans le sens de sa vitesse.
    pub fn fly(&mut self, ctx: &mut ControlCtx) {
        let base = &mut *ctx.base;
        let (width, height) = ctx.kind.size();
        let mut rng = rand::thread_rng();
        let target = if let Some(target) = ctx.memory.move_target.filter(|_| self.ticks_left > 0) {
            target
        } else {
            let FloatWander {
                float_duration,
                xz_dist,
                y_dist,
                y_offset,
            } = self.wander;
            // shortcut: durée tirée en ticks entiers, à ajuster si le tirage natif et ses ticks sans accélération sont identifiés.
            let [min, max] = float_duration.map(|seconds| (seconds * 20.0).round() as u32);
            self.ticks_left = rng.gen_range(min..=max).max(1);
            let [x, y, z] = base.position.map(f64::from);
            let target = [
                x + rng.gen_range(-xz_dist..xz_dist),
                y + rng.gen_range(-y_dist..y_dist) + y_offset,
                z + rng.gen_range(-xz_dist..xz_dist),
            ];
            ctx.memory.move_target = Some(target);
            target
        };
        self.ticks_left -= 1;
        let offset = flight_offset(base, target);
        let length = offset[0].hypot(offset[1]).hypot(offset[2]);
        if length > f64::EPSILON {
            let force = f64::from(self.acceleration) / length;
            for (velocity, delta) in base.velocity.iter_mut().zip(offset) {
                *velocity += (delta * force) as f32;
            }
        }
        if base.velocity[0] != 0.0 || base.velocity[2] != 0.0 {
            face_flight(
                base,
                f64::from(base.velocity[0]),
                f64::from(base.velocity[2]),
            );
        }

        let wanted = base.velocity.map(f64::from);
        let result = crate::mob_physics::fly_with_collisions(
            ctx.chunk_cache,
            base.position.map(f64::from),
            f64::from(width),
            f64::from(height),
            wanted,
        );
        base.position = result.position.map(|value| value as f32);
        base.on_ground = result.on_ground;
        base.set_entity_flag(entity_flags::MOVING, result.moved != [0.0; 3]);
        for (axis, retention) in self.retention.into_iter().enumerate() {
            base.velocity[axis] = if result.moved[axis] == wanted[axis] {
                base.velocity[axis] * retention
            } else {
                0.0
            };
        }
    }
}

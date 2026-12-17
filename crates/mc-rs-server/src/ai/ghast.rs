//! Ghast : vol libre (`float_wander`) et boules de feu tirées après une charge d'une seconde.
//!
//! Relevé sur BDS 1.26.70.3 (`volants-restes/ghast-tirs`, `ghast-sans-cible`) : il erre en l'air jusqu'à 30 blocs de
//! son point d'apparition, avec ou sans cible, regarde sa cible quand il en a une, et la perd au-delà de 28 blocs
//! (`max_dist` de `nearest_attackable_target`). Une charge commencée est abandonnée sans tir quand la cible est perdue.
//! Vol : [`super::float_wander`] ; tirs : [`super::charged_shot`].

use super::charged_shot::{ChargedShotExecutor, ShotSpec};
use super::controller::face_flight;
use super::float_wander::FloatFlight;

use super::{BehaviorGroup, ControlCtx, Controller, Sensor};
use crate::mob_entities::MobKind;

/// Hauteurs des sons du tir au-dessus des pieds : `disappeared` au départ de la boule, `undefined` et `shoot` au
/// milieu du ghast.
pub const SHOT_SOUND_HEIGHTS: (f32, f32) = (0.5, 2.0);

/// Tir du ghast (`ranged_attack` de `ghast.json`, `fireball.json`).
const SHOT: ShotSpec = ShotSpec {
    projectile: crate::projectile::GHAST_FIREBALL,
    power: 1.6,
    uncertainty: 0.0,
    muzzle: -1.5,
    damage: 6.0,
    first_charge: 19,
    charge: 21,
    burst: 1,
    burst_interval: 1,
    rest: 60,
    range: 64.0,
};

pub(super) fn behavior_group(sensors: Vec<Box<dyn Sensor>>) -> BehaviorGroup {
    BehaviorGroup::new(
        vec![],
        vec![super::species::combat_behavior(Box::new(
            ChargedShotExecutor::new(SHOT),
        ))],
        sensors,
        vec![Box::new(GhastFlight {
            // Traînée de 0,91 sur les trois axes (vitesse établie de 0,33 bloc par tick relevée).
            flight: FloatFlight::new(MobKind::Ghast, [0.91; 3]),
        })],
        false,
    )
}

struct GhastFlight {
    flight: FloatFlight,
}

impl Controller for GhastFlight {
    fn control(&mut self, ctx: &mut ControlCtx) {
        self.flight.fly(ctx);
        if let Some(target) = ctx.memory.look_target {
            let base = &mut *ctx.base;
            let (dx, dz) = (
                target[0] - f64::from(base.position[0]),
                target[2] - f64::from(base.position[2]),
            );
            if dx * dx + dz * dz > 1e-6 {
                face_flight(base, dx, dz);
            }
        }
    }
}

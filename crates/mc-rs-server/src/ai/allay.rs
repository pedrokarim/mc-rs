//! Vol de l'allay relevé sur BDS 1.26.70.3 (`allay.json` de BDS, scénarios `allay-fetch` et `allay-fetch2` de
//! 18-MOB-AI) : `movement.hover`, errance de `random_hover`, et la marche que pose `entity_interact::allay` dans
//! [`Memory::routine`](super::memory::Memory::routine) (objet à ramasser, joueur à qui le rendre, propriétaire à
//! rejoindre).
//!
//! Comme pour l'abeille, le contrôleur déplace lui-même la boîte avec les collisions ; il renvoie ses drapeaux par
//! [`Memory::flight`](super::memory::Memory::flight) (`FlightRequest::Sync`).

use mc_rs_proto::packets::player::entity_flags;

use super::bee::{hover_point, move_box, FlightRequest};
use super::{BehaviorGroup, ControlCtx, Controller};

/// Le pas d'un tick garde 0,91 du précédent sur les trois axes.
const DRAG: f64 = 0.91;
/// Poussée par tick pour un multiplicateur de vitesse de 1, vers le point visé : croisière à 0,0722 bloc par tick.
/// Relevé : errance à 0,0723 (vitesse 1), objet à ramasser à 0,433 (`pickup_items`, 6), joueur à rejoindre à 0,56
/// (`follow_owner`, 8).
const THRUST: f64 = 0.0065;
/// La poussée monte en 8 ticks jusqu'à son plein à chaque changement de marche (relevé : 0,0068, 0,016, 0,0245…
/// 0,0608 vers le joueur, 0,0245 à 0,0486 vers l'objet, un cran par tick).
const RAMP_TICKS: f64 = 8.0;
/// Point d'errance atteint.
const HOVER_REACHED: f64 = 1.0;
/// Pas d'un tick sous lequel MOVING tombe (comme l'abeille).
const MOVING_STEP: f64 = 0.02;

struct Allay {
    started: bool,
    velocity: [f64; 3],
    hover: Option<[f64; 3]>,
    /// Part de la poussée pleine, remise à zéro au changement de marche.
    power: f64,
    speed: f64,
}

pub(super) fn behavior_group() -> BehaviorGroup {
    BehaviorGroup::new(
        vec![],
        vec![],
        vec![],
        vec![Box::new(Allay {
            started: false,
            velocity: [0.0; 3],
            hover: None,
            power: 0.0,
            speed: 0.0,
        })],
        false,
    )
}

impl Controller for Allay {
    fn control(&mut self, ctx: &mut ControlCtx) {
        let flags = [entity_flags::MOVING, entity_flags::BREATHING];
        let flags_before = flags.map(|bit| ctx.base.has_entity_flag(bit));
        if !std::mem::replace(&mut self.started, true) {
            ctx.base.set_entity_flag(entity_flags::BREATHING, true);
        }
        ctx.memory.panic = None;
        let position = ctx.base.position.map(f64::from);

        // Marche posée par `entity_interact::allay`, sinon errance (`random_hover`, vitesse 1).
        let routine = ctx.memory.routine.filter(|r| r.target.is_some());
        let (target, speed, stop_sq) = match routine {
            Some(routine) => {
                self.hover = None;
                (routine.target, f64::from(routine.speed), routine.stop_sq)
            }
            None => {
                let reached = self.hover.is_some_and(|point| {
                    (0..3)
                        .map(|axis| (point[axis] - position[axis]).powi(2))
                        .sum::<f64>()
                        < HOVER_REACHED * HOVER_REACHED
                });
                if self.hover.is_none() || reached {
                    self.hover = Some(hover_point(ctx.chunk_cache, ctx.base));
                }
                (self.hover, 1.0, None)
            }
        };

        if speed != self.speed {
            self.speed = speed;
            self.power = 0.0;
        }
        let mut thrust = [0.0; 3];
        if let Some(target) = target {
            let offset: [f64; 3] = std::array::from_fn(|axis| target[axis] - position[axis]);
            let distance_sq: f64 = offset.iter().map(|v| v * v).sum();
            // `follow_owner` cesse de pousser sous `stop_distance` : l'allay glisse jusqu'au joueur (relevé : arrivé à
            // 0,4 bloc après l'arrêt de la poussée à 4 blocs).
            if distance_sq > 1e-6 && stop_sq.is_none_or(|stop| distance_sq > stop) {
                let distance = distance_sq.sqrt();
                self.power = (self.power + 1.0 / RAMP_TICKS).min(1.0);
                thrust = offset.map(|v| v / distance * THRUST * speed * self.power);
            }
        }
        let step: [f64; 3] = std::array::from_fn(|axis| self.velocity[axis] * DRAG + thrust[axis]);
        let moved = move_box(ctx.chunk_cache, ctx.base, ctx.kind, step);
        // Collisions : vitesse annulée sur l'axe bloqué (`move_box` l'a fait sur la vitesse de l'entité).
        self.velocity = ctx.base.velocity.map(f64::from);
        ctx.base
            .set_entity_flag(entity_flags::MOVING, moved > MOVING_STEP);
        if flags.map(|bit| ctx.base.has_entity_flag(bit)) != flags_before {
            ctx.memory.flight.push(FlightRequest::Sync {
                keys: vec![0],
                properties: false,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vitesses de croisière relevées sur BDS : 0,0723 (errance), 0,433 (objet, vitesse 6), 0,56 (joueur, vitesse 8).
    #[test]
    fn cruise_speeds_match_bds() {
        for (speed, expected) in [(1.0, 0.0723), (6.0, 0.433), (8.0, 0.56)] {
            let terminal = THRUST * speed / (1.0 - DRAG);
            assert!(
                (terminal - expected).abs() / expected < 0.04,
                "{terminal} contre {expected}"
            );
        }
    }
}

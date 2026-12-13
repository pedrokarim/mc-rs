//! Vex relevé sur BDS 1.26.70.3 (`vex.json` de bedrock-samples, scénarios `vex-glass`, `vex-wall` et `vex-low` de
//! 18-MOB-AI) : errance au hasard, charge vers le joueur à travers les blocs (`physics` sans collision).
//!
//! Le contrôleur reprend la commande de vol du vex de Java, que les paquets de BDS suivent au millième près :
//! chaque tick ajoute 0,05 × vitesse vers le point voulu, le vex avance de ce pas sans collision, puis garde 0,91
//! de sa vitesse.

use mc_rs_proto::packets::player::entity_flags;
use rand::Rng;

use super::bee::FlightRequest;
use super::controller::face_flight;
use super::{BehaviorGroup, ControlCtx, Controller, PlayerSnapshot, Sensor};

/// Poussée de la commande de vol par unité de vitesse. Relevé en charge : 0,050, 0,095, 0,137, 0,175… jusqu'à
/// 0,503 bloc par tick au contact.
const PUSH: f64 = 0.05;
const DRAG: f64 = 0.91;
/// Vitesse de l'errance (`VexRandomMoveGoal`) : 0,13 bloc par tick au plus, relevé dans la cage de verre.
const WANDER_SPEED: f64 = 0.25;
/// Errance : un point libre à ±7 blocs en x et z, ±5 en y, une chance sur sept par tick quand le vex n'a pas de
/// point voulu ; la charge part avec la même chance, à plus de 2 blocs de la cible.
const WANDER_XZ: i32 = 7;
const WANDER_Y: i32 = 5;
const START_CHANCE: u32 = 7;
const CHARGE_MIN_DISTANCE_SQ: f64 = 4.0;
/// À moins de 3 blocs, la charge vise de nouveau les yeux de la cible.
const RETARGET_DISTANCE_SQ: f64 = 9.0;
/// Point atteint à moins de la taille moyenne de la boîte ((0,4 + 0,8 + 0,4) / 3) : la vitesse est divisée par
/// deux (relevé 0,503 → 0,229 bloc par tick au tick qui suit le coup).
const REACHED_DISTANCE: f64 = (0.4 + 0.8 + 0.4) / 3.0;
const ARRIVAL_BRAKE: f64 = 0.5;
/// Boîte du joueur.
const PLAYER_HALF_WIDTH: f64 = 0.3;
const PLAYER_HEIGHT: f64 = 1.8;
const PLAYER_EYE: f64 = 1.62;
/// Pas d'un tick sous lequel MOVING tombe.
const MOVING_STEP: f64 = 0.02;

struct Vex {
    velocity: [f64; 3],
    /// Point voulu et multiplicateur de vitesse.
    wanted: Option<([f64; 3], f64)>,
    charging: bool,
}

pub(super) fn behavior_group(sensors: Vec<Box<dyn Sensor>>) -> BehaviorGroup {
    BehaviorGroup::new(
        vec![],
        vec![],
        sensors,
        vec![Box::new(Vex {
            velocity: [0.0; 3],
            wanted: None,
            charging: false,
        })],
        false,
    )
}

impl Controller for Vex {
    fn control(&mut self, ctx: &mut ControlCtx) {
        let flags = [entity_flags::MOVING, entity_flags::CHARGING];
        let flags_before = flags.map(|bit| ctx.base.has_entity_flag(bit));
        let position = ctx.base.position.map(f64::from);
        let (width, height) = ctx.kind.size();
        let mut rng = rand::thread_rng();
        let target = ctx
            .memory
            .target()
            .and_then(|id| ctx.players.iter().find(|p| p.runtime_id == id))
            .filter(|player| player.is_attackable());

        // `charge_attack` : coup dès que les boîtes se touchent, sinon nouvelle visée de près.
        if self.charging {
            match target {
                Some(player) if self.wanted.is_some() => {
                    if touches(position, f64::from(width), f64::from(height), player) {
                        ctx.memory.flight.push(FlightRequest::Strike {
                            target: player.runtime_id,
                            damage: ctx.kind.attack_damage(),
                        });
                        self.charging = false;
                    } else if distance_sq(position, eye(player)) < RETARGET_DISTANCE_SQ {
                        self.wanted = Some((eye(player), 1.0));
                    }
                }
                _ => self.charging = false,
            }
        } else if self.wanted.is_none() {
            if let Some(player) = target.filter(|player| {
                distance_sq(position, eye(player)) > CHARGE_MIN_DISTANCE_SQ
                    && rng.gen_range(0..START_CHANCE) == 0
            }) {
                self.charging = true;
                self.wanted = Some((eye(player), 1.0));
            } else if rng.gen_range(0..START_CHANCE) == 0 {
                self.wanted =
                    wander_point(ctx, position, &mut rng).map(|point| (point, WANDER_SPEED));
            }
        }
        ctx.base
            .set_entity_flag(entity_flags::CHARGING, self.charging);

        // Commande de vol.
        if let Some((point, speed)) = self.wanted {
            let offset: [f64; 3] = std::array::from_fn(|axis| point[axis] - position[axis]);
            let distance = offset.iter().map(|value| value * value).sum::<f64>().sqrt();
            if distance < REACHED_DISTANCE {
                self.wanted = None;
                self.velocity = self.velocity.map(|value| value * ARRIVAL_BRAKE);
            } else {
                for (velocity, offset) in self.velocity.iter_mut().zip(offset) {
                    *velocity += offset * speed * PUSH / distance;
                }
            }
        }
        let step = self.velocity;
        ctx.base.position = std::array::from_fn(|axis| (position[axis] + step[axis]) as f32);
        ctx.base.velocity = step.map(|value| value as f32);
        ctx.base.on_ground = false;
        match target {
            Some(player) => {
                let look = eye(player);
                face_flight(ctx.base, look[0] - position[0], look[2] - position[2]);
            }
            None if step[0] != 0.0 || step[2] != 0.0 => face_flight(ctx.base, step[0], step[2]),
            None => {}
        }
        self.velocity = step.map(|value| value * DRAG);

        let moved = step.iter().map(|value| value * value).sum::<f64>().sqrt();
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

fn eye(player: &PlayerSnapshot) -> [f64; 3] {
    let feet = player.position.map(f64::from);
    [feet[0], feet[1] + PLAYER_EYE, feet[2]]
}

fn distance_sq(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|axis| (a[axis] - b[axis]).powi(2)).sum()
}

/// Les boîtes du vex et du joueur se touchent-elles ?
fn touches(feet: [f64; 3], width: f64, height: f64, player: &PlayerSnapshot) -> bool {
    let other = player.position.map(f64::from);
    let half = width / 2.0;
    (feet[0] - other[0]).abs() < half + PLAYER_HALF_WIDTH
        && (feet[2] - other[2]).abs() < half + PLAYER_HALF_WIDTH
        && feet[1] < other[1] + PLAYER_HEIGHT
        && other[1] < feet[1] + height
}

/// Point d'errance : trois essais d'un bloc vide à ±7, ±5, ±7 blocs, visé en son centre.
fn wander_point(ctx: &ControlCtx, position: [f64; 3], rng: &mut impl Rng) -> Option<[f64; 3]> {
    let block = position.map(|value| value.floor() as i32);
    (0..3).find_map(|_| {
        let candidate = [
            block[0] + rng.gen_range(-WANDER_XZ..=WANDER_XZ),
            block[1] + rng.gen_range(-WANDER_Y..=WANDER_Y),
            block[2] + rng.gen_range(-WANDER_XZ..=WANDER_XZ),
        ];
        let empty = ctx
            .chunk_cache
            .peek_block(candidate[0], candidate[1], candidate[2])
            .is_some_and(|id| id == crate::world::block_registry::BLOCKS.air);
        empty.then(|| candidate.map(|value| f64::from(value) + 0.5))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Charge relevée sur BDS : 0,050, 0,095, 0,137, 0,175 bloc par tick, puis 0,503 au 25ᵉ tick.
    #[test]
    fn charge_speed_matches_bds() {
        let mut speed = 0.0;
        let mut steps = Vec::new();
        for _ in 0..25 {
            let step = speed + PUSH;
            steps.push(step);
            speed = step * DRAG;
        }
        for (step, expected) in steps.iter().zip([0.050, 0.095, 0.137, 0.175]) {
            assert!((step - expected).abs() < 0.002, "{step} contre {expected}");
        }
        assert!((steps[24] - 0.503).abs() < 0.01);
    }
}

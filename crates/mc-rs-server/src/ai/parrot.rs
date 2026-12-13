//! Perroquet sauvage relevé sur BDS 1.26.70.3 (`parrot.json` de bedrock-samples, scénarios `parrot-wander` et
//! `parrot-wander3` de 18-MOB-AI) : chute freinée par les ailes, repos au sol, vols courts de `random_fly`.
//!
//! Comme pour l'abeille, le contrôleur déplace lui-même la boîte avec les collisions ; il renvoie ses drapeaux par
//! [`Memory::flight`](super::memory::Memory::flight) (`FlightRequest::Sync`).

use mc_rs_proto::packets::player::entity_flags;
use rand::Rng;

use super::bee::{ground_below, move_box, FlightRequest};
use super::{BehaviorGroup, ControlCtx, Controller};

/// Chute, relevée tick par tick (0,0784, 0,0932, 0,1018… jusqu'à 0,1142 bloc) : gravité et traînée des mobs, puis
/// les ailes gardent 0,6 de la vitesse quand le perroquet tombait déjà au tick précédent.
const GRAVITY: f64 = 0.08;
const VERTICAL_DRAG: f64 = 0.98;
const FLAP: f64 = 0.6;
/// Traînée horizontale en l'air, et au sol (0,91 × 0,6 de l'herbe) : relevé 0,040, 0,037, 0,020, 0,011 après
/// l'atterrissage.
const AIR_DRAG: f64 = 0.91;
const GROUND_DRAG: f64 = 0.546;

/// Décollage : la vitesse verticale monte de 0,02 bloc par tick à partir de 0,04 jusqu'à un bloc au-dessus du sol
/// (relevé 0,04 à 0,18, puis 0,065 et 0,036).
const TAKEOFF_START: f64 = 0.04;
const TAKEOFF_STEP: f64 = 0.02;
const TAKEOFF_HEIGHT: f64 = 1.0;
const TAKEOFF_EASE: f64 = 0.55;
/// Croisière : le pas horizontal garde 0,91 du précédent et gagne 0,0185 bloc vers le point visé (0,205 bloc par
/// tick au plus, relevé 0,2051 et 0,2196) ; le vertical garde 0,91 et gagne 0,011 fois l'écart à l'altitude visée,
/// 2,1 blocs au-dessus du sol (ajusté sur les neuf premiers ticks des deux vols, à 0,002 bloc près).
const CRUISE_ACCEL: f64 = 0.0185;
const CLIMB_GAIN: f64 = 0.011;
const CRUISE_HEIGHT: f64 = 2.1;
/// Changement de point en vol : le pas horizontal tombe au quart (0,1685 → 0,0453 relevé).
const LEG_BRAKE: f64 = 0.27;
/// Point atteint.
const LEG_REACHED: f64 = 1.0;
/// Deux étapes par vol dans les deux relevés, de 1,9 à 8,5 blocs (`random_fly` : `xz_dist` 15, `y_dist` 1).
const LEGS: u32 = 2;
const LEG_RANGE: [f64; 2] = [2.0, 9.0];

// shortcut: BDS a fait deux vols en 405 s de perroquet au sol (scénarios `parrot-wander*`), les deux dans les 5 s
// après l'atterrissage ; le tirage de `random_fly` n'est pas connu, mc-rs tire une chance sur 4 000 par tick
// (même moyenne). À reprendre avec un relevé de plusieurs dizaines de vols, arbres compris (`can_land_on_trees`).
const FLIGHT_CHANCE: u32 = 4000;

/// Pas d'un tick sous lequel MOVING tombe (comme l'abeille).
const MOVING_STEP: f64 = 0.02;

enum State {
    /// Au sol ou en chute libre, ailes battantes.
    Perched,
    /// Montée d'un bloc vers `top`.
    TakeOff { top: f64 },
    /// Étape de vol vers `target` ; `legs` étapes restent après celle-ci.
    Cruise { target: [f64; 3], legs: u32 },
}

struct Parrot {
    started: bool,
    state: State,
    velocity: [f64; 3],
    falling: bool,
}

pub(super) fn behavior_group() -> BehaviorGroup {
    BehaviorGroup::new(
        vec![],
        vec![],
        vec![],
        vec![Box::new(Parrot {
            started: false,
            state: State::Perched,
            velocity: [0.0; 3],
            falling: false,
        })],
        false,
    )
}

impl Controller for Parrot {
    fn control(&mut self, ctx: &mut ControlCtx) {
        let flags = [
            entity_flags::MOVING,
            entity_flags::HAS_GRAVITY,
            entity_flags::BREATHING,
        ];
        let flags_before = flags.map(|bit| ctx.base.has_entity_flag(bit));
        if !std::mem::replace(&mut self.started, true) {
            ctx.base.set_entity_flag(entity_flags::BREATHING, true);
        }
        ctx.memory.panic = None;
        let position = ctx.base.position.map(f64::from);
        let mut rng = rand::thread_rng();

        match &mut self.state {
            State::Perched => {
                let on_ground = ctx.base.on_ground;
                if on_ground && rng.gen_range(0..FLIGHT_CHANCE) == 0 {
                    self.state = State::TakeOff {
                        top: position[1] + TAKEOFF_HEIGHT,
                    };
                    self.velocity = [0.0, TAKEOFF_START - TAKEOFF_STEP, 0.0];
                } else {
                    let previous = self.velocity[1];
                    let mut vy = (previous - GRAVITY) * VERTICAL_DRAG;
                    if self.falling && previous < 0.0 {
                        vy *= FLAP;
                    }
                    let drag = if on_ground { GROUND_DRAG } else { AIR_DRAG };
                    self.velocity = [self.velocity[0] * drag, vy, self.velocity[2] * drag];
                }
            }
            State::TakeOff { top } => {
                let left = *top - position[1];
                let vy = (self.velocity[1] + TAKEOFF_STEP).min(left * TAKEOFF_EASE);
                if left < 0.05 {
                    let target = leg_target(ctx, position, &mut rng);
                    self.state = State::Cruise {
                        target,
                        legs: LEGS - 1,
                    };
                }
                self.velocity = [0.0, vy, 0.0];
            }
            State::Cruise { target, legs } => {
                let [dx, dz] = [target[0] - position[0], target[2] - position[2]];
                let distance = dx.hypot(dz);
                if distance < LEG_REACHED {
                    if *legs == 0 {
                        self.state = State::Perched;
                    } else {
                        *legs -= 1;
                        *target = leg_target(ctx, position, &mut rng);
                        self.velocity[0] *= LEG_BRAKE;
                        self.velocity[2] *= LEG_BRAKE;
                    }
                } else {
                    self.velocity[0] = self.velocity[0] * AIR_DRAG + CRUISE_ACCEL * dx / distance;
                    self.velocity[2] = self.velocity[2] * AIR_DRAG + CRUISE_ACCEL * dz / distance;
                    self.velocity[1] =
                        self.velocity[1] * AIR_DRAG + CLIMB_GAIN * (target[1] - position[1]);
                }
            }
        }

        let flying = !matches!(self.state, State::Perched);
        ctx.base.set_entity_flag(entity_flags::HAS_GRAVITY, !flying);
        let step = self.velocity;
        let moved = move_box(ctx.chunk_cache, ctx.base, ctx.kind, step);
        // Collisions : vitesse annulée sur l'axe bloqué (`move_box` l'a fait sur la vitesse de l'entité).
        self.velocity = ctx.base.velocity.map(f64::from);
        self.falling = !flying && !ctx.base.on_ground && self.velocity[1] < 0.0;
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

/// Point d'une étape de vol : 2 à 9 blocs dans une direction au hasard, 2,1 blocs au-dessus du sol.
fn leg_target(ctx: &ControlCtx, position: [f64; 3], rng: &mut impl Rng) -> [f64; 3] {
    let angle = rng.gen_range(0.0..std::f64::consts::TAU);
    let reach = rng.gen_range(LEG_RANGE[0]..LEG_RANGE[1]);
    let [x, z] = [
        position[0] + angle.cos() * reach,
        position[2] + angle.sin() * reach,
    ];
    let ground =
        ground_below(ctx.chunk_cache, x, position[1] + 4.0, z).unwrap_or(position[1] - 1.0);
    [x, ground + CRUISE_HEIGHT, z]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chute relevée sur BDS : 0,0784, 0,0932, 0,1018, 0,1069 puis 0,1142 bloc par tick.
    #[test]
    fn flapping_fall_matches_bds() {
        let mut vy: f64 = 0.0;
        let mut falling = false;
        let mut steps = Vec::new();
        for _ in 0..30 {
            let previous = vy;
            vy = (previous - GRAVITY) * VERTICAL_DRAG;
            if falling && previous < 0.0 {
                vy *= FLAP;
            }
            falling = vy < 0.0;
            steps.push(-vy);
        }
        for (step, expected) in steps.iter().zip([0.0784, 0.0932, 0.1018, 0.1069]) {
            assert!((step - expected).abs() < 0.0005, "{step} contre {expected}");
        }
        assert!((steps[29] - 0.1142).abs() < 0.0005);
    }

    /// Croisière : 0,205 bloc par tick au plus, comme BDS.
    #[test]
    fn cruise_speed_matches_bds() {
        let terminal = CRUISE_ACCEL / (1.0 - AIR_DRAG);
        assert!((terminal - 0.2055).abs() < 0.002);
    }
}

//! Perroquet relevé sur BDS 1.26.70.3 (`parrot.json` de bedrock-samples, scénarios `parrot-wander`,
//! `parrot-wander3` et `ptame` de 18-MOB-AI) : chute freinée par les ailes, repos au sol, vols courts de
//! `random_fly` ; apprivoisé, il suit son propriétaire et se pose sur son épaule.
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

/// Apprivoisé (`parrot_tame`) : `follow_owner` part à plus de 5 blocs et s'arrête à 1 ; `find_mount` attend
/// 100 ticks puis monte sur l'épaule à moins de 2 blocs. Relevé `ptame` : à 2,0 blocs des yeux du joueur, pendant
/// 12 s, le perroquet reste au sol ; le joueur téléporté à 6 blocs, il vole jusqu'à lui et monte sur son épaule
/// 7,04 s plus tard.
const FOLLOW_START: f64 = 5.0;
const FOLLOW_STOP: f64 = 1.0;
const MOUNT_DELAY: u32 = 100;
const MOUNT_DISTANCE: f64 = 2.0;
/// Yeux du joueur au-dessus de ses pieds : sur l'épaule, BDS envoie le perroquet à la position réseau du joueur.
const PLAYER_EYE: f64 = 1.62;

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
    /// Ticks depuis l'apprivoisement (délai de `find_mount`).
    tamed_ticks: u32,
    /// Vol vers le propriétaire (`follow_owner`) en cours.
    following: bool,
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
            tamed_ticks: 0,
            following: false,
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

        let tamed = ctx.base.has_entity_flag(entity_flags::TAMED);
        let owner = tamed.then(|| owner_runtime(ctx)).flatten();
        if let Some(player) = ctx.memory.shoulder {
            if self.ride(ctx, player) {
                self.sync(ctx, flags, flags_before);
                return;
            }
        }
        let sitting = ctx.base.has_entity_flag(entity_flags::SITTING);
        if tamed {
            self.tamed_ticks = self.tamed_ticks.saturating_add(1);
        }
        if let (Some((runtime_id, feet)), false) = (owner, sitting) {
            let eye = [feet[0], feet[1] + PLAYER_EYE, feet[2]];
            let distance = distance(position, eye);
            if self.tamed_ticks >= MOUNT_DELAY && distance < MOUNT_DISTANCE {
                ctx.memory
                    .flight
                    .push(FlightRequest::Mount { player: runtime_id });
            }
            if !self.following && distance > FOLLOW_START {
                self.following = true;
                if matches!(self.state, State::Perched) {
                    self.state = State::TakeOff {
                        top: position[1] + TAKEOFF_HEIGHT,
                    };
                    self.velocity = [0.0, TAKEOFF_START - TAKEOFF_STEP, 0.0];
                }
            }
        } else {
            self.following = false;
        }
        let follow_target = owner
            .filter(|_| self.following)
            .map(|(_, feet)| [feet[0], feet[1] + CRUISE_HEIGHT, feet[2]]);
        if let (State::Cruise { target, legs }, Some(point)) = (&mut self.state, follow_target) {
            *target = point;
            *legs = 0;
        }

        match &mut self.state {
            State::Perched => {
                let on_ground = ctx.base.on_ground;
                // Apprivoisé, il perd `random_fly` (groupe `parrot_wild`).
                if !tamed && on_ground && rng.gen_range(0..FLIGHT_CHANCE) == 0 {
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
                    let target =
                        follow_target.unwrap_or_else(|| leg_target(ctx, position, &mut rng));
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
                let reached = if self.following {
                    FOLLOW_STOP
                } else {
                    LEG_REACHED
                };
                if distance < reached {
                    if *legs == 0 {
                        self.following = false;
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
        self.sync(ctx, flags, flags_before);
    }
}

impl Parrot {
    /// Sur l'épaule de `player` : le perroquet suit sa position réseau. `false` s'il en descend (joueur parti ou
    /// mort).
    fn ride(&mut self, ctx: &mut ControlCtx, player: u64) -> bool {
        let Some(feet) = ctx
            .players
            .iter()
            .find(|p| p.runtime_id == player && p.alive)
            .map(|p| p.position)
        else {
            ctx.memory.shoulder = None;
            ctx.memory.flight.push(FlightRequest::Dismount { player });
            self.state = State::Perched;
            self.following = false;
            return false;
        };
        ctx.base.position = [feet[0], feet[1] + PLAYER_EYE as f32, feet[2]];
        ctx.base.velocity = [0.0; 3];
        self.velocity = [0.0; 3];
        self.following = false;
        self.state = State::Perched;
        ctx.base.set_entity_flag(entity_flags::MOVING, false);
        true
    }

    fn sync(&self, ctx: &mut ControlCtx, flags: [i64; 3], before: [bool; 3]) {
        if flags.map(|bit| ctx.base.has_entity_flag(bit)) != before {
            ctx.memory.flight.push(FlightRequest::Sync {
                keys: vec![0],
                properties: false,
            });
        }
    }
}

/// Propriétaire (clé 5) parmi les joueurs de la dimension : identifiant d'exécution et pieds.
fn owner_runtime(ctx: &ControlCtx) -> Option<(u64, [f64; 3])> {
    let owner = ctx
        .base
        .metadata
        .iter()
        .find_map(|(key, _, value)| match value {
            mc_rs_proto::packets::player::MetadataValue::Long(id) if *key == OWNER_KEY => Some(*id),
            _ => None,
        })?;
    ctx.players
        .iter()
        .find(|p| p.alive && crate::player_registry::unique_id_of(p.runtime_id) == owner)
        .map(|p| (p.runtime_id, p.position.map(f64::from)))
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3)
        .map(|axis| (a[axis] - b[axis]).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// Clé du propriétaire.
const OWNER_KEY: u32 = 5;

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

//! Boat driven by its rider, moved by the server as BDS 1.26.70.3 does (bench records of 18 December 2026,
//! dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »).
//!
//! Each input of the rider is one step. The move vector sets how far each paddle rows (`ROW_TIME_LEFT` and
//! `ROW_TIME_RIGHT` that BDS sends grow by these amounts), the difference between the paddles turns the boat and
//! their sum pushes it along its axis, then water drags speed and turn by 0.81. Below a speed of about 0.111, a
//! turning boat turns 1.6 times faster and is pushed 0.9 times less.
//!
//! The client predicts the boat and gives its position in each input. The server takes each axis of it that is
//! within 0.0775 of its own, and corrects the client (`CorrectPlayerMovePrediction` of type 1) when it is farther
//! than √0.5, at most once every 6 inputs.

use crate::mob_physics;
use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;

use super::state::BOAT_NETWORK_Y;

/// Row step of a paddle pulling fully, on the first input it rows and every tenth after.
const ROW_STEP: f32 = 0.04125;
/// Taken from the row step on the other inputs (0.039875 left of a full pull).
const ROW_LAG: f32 = 0.001375;
/// Inputs between two full row steps of a paddle.
const ROW_CYCLE: u32 = 10;
/// Pull of each paddle rowing backward, whatever the turn.
const BACK_ROW: f32 = -0.15;
/// Speed and turn kept from one input to the next on water.
const WATER_DRAG: f32 = 0.81;
/// Push along the boat's axis per unit of row step of both paddles.
const PUSH_PER_ROW: f32 = 0.9;
/// Turn in degrees per unit of row step between the paddles.
const TURN_PER_ROW: f32 = 27.0;
/// Speed below which a turning boat turns faster and is pushed less: between 0.1105 and 0.112 on BDS.
const SLOW_SPEED: f32 = 0.111;
const SLOW_PUSH: f32 = 0.9;
const SLOW_TURN: f32 = 1.6;
/// Distance on one axis within which the server takes the client's position: 0.075 taken, 0.08 not.
const TAKE_CLIENT_AXIS: f32 = 0.0775;
/// Square of the distance beyond which the client is corrected at once: (0.7, 0) and (0.45, 0, 0.45) are not,
/// (0.75, 0) and (0.55, 0, 0.55) are.
const CORRECT_DISTANCE_SQ: f32 = 0.5;
/// Inputs between two corrections.
const CORRECTION_INTERVAL: u64 = 6;
const BOAT_WIDTH: f64 = 1.4;
const BOAT_HEIGHT: f64 = 0.455;

/// `PlayerAuthInputFlags` bits of the movement keys (gophertunnel `InputFlagUp` to `InputFlagRight`).
const UP: u32 = 10;
const DOWN: u32 = 11;
const LEFT: u32 = 12;
const RIGHT: u32 = 13;

/// One input of the rider, as the boat reads it.
pub struct BoatInput {
    pub tick: u64,
    /// Network position of the boat that the client predicts.
    pub position: [f32; 3],
    /// Move vector: x positive to the left, z forward.
    pub move_vector: [f32; 2],
    pub input_flags: u128,
}

/// Correction sent to the rider: the boat as the server has it.
pub struct BoatCorrection {
    pub position: [f32; 3],
    pub delta: [f32; 3],
    pub yaw: f32,
    pub angular_velocity: f32,
    pub tick: u64,
}

/// The boat as the server moves it.
pub struct BoatBody {
    /// Network position (feet + `BOAT_NETWORK_Y`).
    pub position: [f32; 3],
    velocity: [f32; 2],
    pub yaw: f32,
    /// Turn in degrees per input.
    angular_velocity: f32,
    /// Inputs each paddle (left, right) has been rowing for, 0 when it rests.
    rowing: [u32; 2],
    last_correction: Option<u64>,
}

impl BoatBody {
    pub fn new(position: [f32; 3], yaw: f32) -> Self {
        Self {
            position,
            velocity: [0.0; 2],
            yaw,
            angular_velocity: 0.0,
            rowing: [0; 2],
            last_correction: None,
        }
    }

    /// One input: moves the boat, takes the client's position where it is close, and returns the correction to send,
    /// if any.
    pub fn step(&mut self, cache: &mut ChunkCache, input: &BoatInput) -> Option<BoatCorrection> {
        let [left, right] = self.row(keys(input));
        let slow = right != left && self.velocity[0].hypot(self.velocity[1]) < SLOW_SPEED;
        let (push_factor, turn_factor) = if slow {
            (SLOW_PUSH, SLOW_TURN)
        } else {
            (1.0, 1.0)
        };
        self.angular_velocity =
            self.angular_velocity * WATER_DRAG - TURN_PER_ROW * (right - left) * turn_factor;
        self.yaw += self.angular_velocity;
        let push = PUSH_PER_ROW * (left + right) * push_factor;
        let (sin, cos) = self.yaw.to_radians().sin_cos();
        self.velocity = [
            self.velocity[0] * WATER_DRAG + cos * push,
            self.velocity[1] * WATER_DRAG + sin * push,
        ];

        let feet = [
            self.position[0] as f64,
            (self.position[1] - BOAT_NETWORK_Y) as f64,
            self.position[2] as f64,
        ];
        let wanted = [self.velocity[0] as f64, 0.0, self.velocity[1] as f64];
        let moved = mob_physics::fly_with_collisions(cache, feet, BOAT_WIDTH, BOAT_HEIGHT, wanted);
        // A blocked axis loses its speed (BDS, boat driven against the shore).
        for (axis, v) in [(0, 0), (2, 1)] {
            if (moved.moved[axis] - wanted[axis]).abs() > 1e-6 {
                self.velocity[v] = 0.0;
            }
        }
        self.position[0] = moved.position[0] as f32;
        self.position[2] = moved.position[2] as f32;
        // shortcut: le bateau se tient à la surface de l'eau, sans les vagues du composant buoyant (BDS oscille entre
        // 0,08 sous la surface et la surface) ; le banc compare la hauteur à 0,1 près, à reprendre avec un relevé des
        // vagues (doc 44, « Montures »).
        if let Some(surface) = water_surface(cache, self.position) {
            self.position[1] = surface;
        }

        // shortcut: le seuil de reprise de BDS dépend du mouvement (0,096 repris au début d'un virage, en marche arrière
        // un tick sur deux), seuil fixe relevé sur un bateau immobile ; harnais `reculer` et `tourner` en écart connu,
        // à reprendre avec un relevé du seuil pendant la conduite (doc 44, « Montures »).
        for axis in 0..3 {
            if (input.position[axis] - self.position[axis]).abs() < TAKE_CLIENT_AXIS {
                self.position[axis] = input.position[axis];
            }
        }
        let distance_sq: f32 = (0..3)
            .map(|axis| (input.position[axis] - self.position[axis]).powi(2))
            .sum();
        if distance_sq <= CORRECT_DISTANCE_SQ {
            // shortcut: entre 0,0775 et √0,5, BDS tire son bateau vers le client (0,004 de vitesse par entrée) et le
            // corrige 10 entrées plus tard puis toutes les 16 ; le serveur prend ici la position du client, à reprendre
            // avec un relevé de cette traction (doc 44, « Montures »).
            self.position = input.position;
            return None;
        }
        let since = self
            .last_correction
            .map_or(u64::MAX, |t| input.tick.saturating_sub(t));
        if since < CORRECTION_INTERVAL {
            return None;
        }
        self.last_correction = Some(input.tick);
        Some(BoatCorrection {
            position: self.position,
            delta: [self.velocity[0], 0.0, self.velocity[1]],
            yaw: self.yaw,
            angular_velocity: self.angular_velocity,
            tick: input.tick,
        })
    }

    /// Row step of each paddle (left, right) for this move vector, counting the inputs each paddle rows for.
    fn row(&mut self, [x, z]: [f32; 2]) -> [f32; 2] {
        let length = x.hypot(z);
        let (x, z) = if length > 1.0 {
            (x / length, z / length)
        } else {
            (x, z)
        };
        // The outer paddle pulls hardest; the inner one by what the turn leaves. Turning left forward rows harder on
        // the right, turning left backward on the left.
        let outer = if z > 0.0 {
            (1.0 + x * x).sqrt()
        } else if z < 0.0 {
            BACK_ROW
        } else {
            x.abs()
        };
        let inner = outer * (1.0 - x.abs());
        let pulls = if (x >= 0.0) == (z >= 0.0) {
            [inner, outer]
        } else {
            [outer, inner]
        };
        let mut steps = [0.0; 2];
        for side in 0..2 {
            let pull = pulls[side];
            if pull == 0.0 {
                self.rowing[side] = 0;
                continue;
            }
            let lag = if self.rowing[side].is_multiple_of(ROW_CYCLE) {
                0.0
            } else {
                ROW_LAG.copysign(pull)
            };
            self.rowing[side] += 1;
            steps[side] = pull * ROW_STEP - lag;
        }
        steps
    }
}

/// Top of the water the boat floats in, below its centre: the highest water block within a block of its feet that has
/// no water above it.
fn water_surface(cache: &mut ChunkCache, position: [f32; 3]) -> Option<f32> {
    let (x, z) = (position[0].floor() as i32, position[2].floor() as i32);
    let feet = (position[1] - BOAT_NETWORK_Y).floor() as i32;
    let water = |cache: &mut ChunkCache, y: i32| {
        BLOCKS
            .name_for(cache.get_block(x, y, z))
            .is_some_and(|name| name.ends_with("water"))
    };
    (feet - 1..=feet + 1)
        .rev()
        .find(|&y| water(cache, y) && !water(cache, y + 1))
        .map(|y| (y + 1) as f32)
}

/// Move vector of the input, or the one its movement keys give when it is zero (BDS drives the same way from the keys
/// alone).
fn keys(input: &BoatInput) -> [f32; 2] {
    if input.move_vector != [0.0, 0.0] {
        return input.move_vector;
    }
    let held = |bit: u32| (input.input_flags >> bit) & 1 == 1;
    let axis = |positive: bool, negative: bool| match (positive, negative) {
        (true, false) => 1.0,
        (false, true) => -1.0,
        _ => 0.0,
    };
    [axis(held(LEFT), held(RIGHT)), axis(held(UP), held(DOWN))]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_1_SQRT_2;

    fn rows(body: &mut BoatBody, x: f32, z: f32, inputs: usize) -> Vec<[f32; 2]> {
        (0..inputs).map(|_| body.row([x, z])).collect()
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-6
    }

    /// `ROW_TIME_RIGHT` steps of BDS 1.26.70.3 for the left key alone: 0.04125, then 0.039875 nine times.
    #[test]
    fn a_paddle_rows_fully_once_every_ten_inputs() {
        let mut body = BoatBody::new([0.0; 3], 0.0);
        let steps = rows(&mut body, 1.0, 0.0, 11);
        assert!(close(steps[0][1], 0.04125) && close(steps[10][1], 0.04125));
        assert!(steps[1..10]
            .iter()
            .all(|s| close(s[1], 0.039875) && s[0] == 0.0));
    }

    /// Row steps of BDS for forward and left (0.01342218, 0.04914573), backward (-0.0048125) and backward and left
    /// (-0.0048125, -0.00043728), after the first input.
    #[test]
    fn row_steps_follow_the_move_vector() {
        for ([x, z], [left, right]) in [
            ([1.0, 1.0], [0.013_422_2, 0.049_145_7]),
            ([FRAC_1_SQRT_2, FRAC_1_SQRT_2], [0.013_422_2, 0.049_145_7]),
            ([0.0, -1.0], [-0.004_812_5, -0.004_812_5]),
            ([1.0, -1.0], [-0.004_812_5, -0.000_437_3]),
            ([0.5, 0.0], [0.008_937_5, 0.019_25]),
        ] {
            let mut body = BoatBody::new([0.0; 3], 0.0);
            let step = rows(&mut body, x, z, 2)[1];
            assert!(
                (step[0] - left).abs() < 2e-6 && (step[1] - right).abs() < 2e-6,
                "{x},{z}: {step:?}"
            );
        }
    }

    /// Movement keys without a move vector drive like the vector (BDS, `drapeaux` record).
    #[test]
    fn keys_stand_for_a_zero_move_vector() {
        let input = BoatInput {
            tick: 0,
            position: [0.0; 3],
            move_vector: [0.0; 2],
            input_flags: (1 << UP) | (1 << LEFT),
        };
        assert_eq!(keys(&input), [1.0, 1.0]);
    }
}

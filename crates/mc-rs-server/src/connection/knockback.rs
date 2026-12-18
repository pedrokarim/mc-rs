//! Knockback followed by the server, as BDS 1.26.70.3 does (suite `reculs` of the parity bench, survey in
//! dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md).
//!
//! From the input that follows a `SetActorMotion` sent to the player, BDS moves its own copy of the player's body
//! with the knockback velocity and the vanilla physics (collisions, ground friction at the start of the tick, 0.91
//! in the air, gravity after the move), one step per `PlayerAuthInput`, and compares it with the position the client
//! reports:
//!
//! - farther than the acceptance threshold on the horizontal, or still in the air when the body has landed, the
//!   client is corrected to the body (position, velocity, ground state, input tick), at most once every 6 inputs;
//! - a correction sent in the air is followed by another 16 inputs later if the client still differs;
//! - otherwise, outside the 6 inputs after a correction, the body is drawn toward the client by 0.005 block of
//!   velocity at most per input.

use mc_rs_proto::packets::packet_id;

use super::Connection;
use crate::effects::EffectKind;
use crate::mob_physics::{self, MotionState};
use crate::world::block_registry::BLOCKS;

use super::spawn::PLAYER_EYE_HEIGHT;

const PLAYER_WIDTH: f32 = 0.6;
const PLAYER_HEIGHT: f32 = 1.8;
/// Inputs between two corrections.
const CORRECTION_INTERVAL: u64 = 6;
/// Inputs between a correction sent in the air and the one that checks the landing.
const AIRBORNE_FOLLOW_UP: u64 = 16;
/// Velocity added at most per input to bring the body toward the client.
const PULL_TOWARD_CLIENT: f32 = 0.005;
/// Height of the client above a landed body from which the client is taken as still in the air.
const LANDING_MARGIN: f32 = 0.01;

/// `PlayerAuthInputFlags` bits that end the simulation: jump held or pressed (gophertunnel `InputFlagJumpDown`,
/// `InputFlagJumping`).
const JUMP_DOWN: u32 = 3;
const JUMPING: u32 = 6;

/// The player's body as the server moves it after a knockback.
pub(crate) struct KnockbackBody {
    /// Knockback velocity waiting for the next input.
    pending: Option<[f32; 3]>,
    feet: [f32; 3],
    velocity: [f32; 3],
    on_ground: bool,
    motion: MotionState,
    /// Client position (feet) at the previous input, or the body's after a correction.
    client_feet: [f32; 3],
    /// Input tick of the last correction.
    last_correction: Option<u64>,
    /// The last correction was sent in the air.
    airborne_correction: bool,
    /// Inputs simulated since the last knockback.
    steps: u64,
}

/// Client input as the simulation reads it.
pub(super) struct KnockbackInput {
    pub tick: u64,
    pub position: [f32; 3],
    pub move_vector: [f32; 2],
    pub input_flags: u128,
    pub riding: bool,
}

impl Connection {
    /// Knockback sent to the player itself (`SetActorMotion`): the body starts from the player's position, with
    /// this velocity from the next input. Off when `[movement] correct_knockback` is off, or out of survival and
    /// adventure.
    pub(crate) fn follow_knockback(&mut self, motion: [f32; 3]) {
        if !self.config.movement.correct_knockback || !matches!(self.gamemode, 0 | 2) {
            return;
        }
        let feet = feet_of(self.position);
        let body = self.knockback.get_or_insert(KnockbackBody {
            pending: None,
            feet,
            velocity: [0.0; 3],
            on_ground: self.on_ground,
            motion: MotionState::default(),
            client_feet: feet,
            last_correction: None,
            airborne_correction: false,
            steps: 0,
        });
        body.pending = Some(motion);
    }

    /// One input during a knockback: the eye position and ground state the server keeps and the correction to send,
    /// if any. `None` keeps the client's position.
    pub(super) fn knockback_input(
        &mut self,
        input: &KnockbackInput,
    ) -> Option<([f32; 3], bool, Vec<u8>)> {
        self.knockback.as_ref()?;
        // shortcut: un recul pendant lequel le joueur marche ou saute n'est pas relevé sur BDS ; le suivi s'arrête et
        // le client fait foi (avec `[movement] simulate_players`, la marche reprend dans `player_motion.rs`), de même
        // dans l'eau, en monture et en vol ; à relever avec un recul reçu touches tenues (doc 44, « Joueur à pied »).
        let flags = input.input_flags;
        let steering = input.move_vector != [0.0, 0.0]
            || (flags >> JUMP_DOWN) & 1 == 1
            || (flags >> JUMPING) & 1 == 1;
        if steering
            || input.riding
            || self.player.flying
            || self.player.gliding
            || self.is_swimming
            || !self.is_alive()
            || !matches!(self.gamemode, 0 | 2)
            || self.player.effects.has(EffectKind::Levitation)
        {
            self.knockback = None;
            return None;
        }
        let slow_falling = self.player.effects.has(EffectKind::SlowFalling);
        let threshold = self.config.movement.acceptance_threshold;
        let client_feet = feet_of(input.position);
        let cache = self.chunk_cache.clone();
        let mut cache = cache.lock().ok()?;
        let body = self.knockback.as_mut()?;

        let since_correction = body
            .last_correction
            .map_or(u64::MAX, |t| input.tick.saturating_sub(t));
        if let Some(motion) = body.pending.take() {
            body.velocity = motion;
            body.steps = 0;
        } else if since_correction > CORRECTION_INTERVAL {
            pull_toward(&mut body.velocity, body.feet, body.client_feet);
        }
        if in_liquid(&mut cache, body.feet) {
            self.knockback = None;
            return None;
        }
        let mut feet = body.feet;
        mob_physics::travel(
            &mut cache,
            &mut feet,
            &mut body.velocity,
            &mut body.on_ground,
            &mut body.motion,
            PLAYER_WIDTH,
            PLAYER_HEIGHT,
            None,
            false,
            slow_falling,
        );
        drop(cache);
        body.feet = feet;
        body.steps += 1;

        let horizontal = (client_feet[0] - feet[0]).hypot(client_feet[2] - feet[2]);
        let landed_alone = body.on_ground && client_feet[1] - feet[1] > LANDING_MARGIN;
        let differs = client_feet != feet;
        let correct = ((horizontal > threshold || landed_alone)
            && since_correction >= CORRECTION_INTERVAL)
            || (body.airborne_correction && since_correction == AIRBORNE_FOLLOW_UP && differs);
        if correct {
            body.last_correction = Some(input.tick);
            body.airborne_correction = !body.on_ground;
            body.client_feet = feet;
            let eyes = [feet[0], feet[1] + PLAYER_EYE_HEIGHT, feet[2]];
            let (velocity, on_ground) = (body.velocity, body.on_ground);
            let packet = self.encode_compressed_packet(
                packet_id::CORRECT_PLAYER_MOVE_PREDICTION,
                &super::corrections::correction_payload(eyes, velocity, on_ground, input.tick),
            );
            return Some((eyes, on_ground, packet));
        }
        body.client_feet = client_feet;
        // The body has settled and nothing is left to check: the client is trusted again.
        let follow_up_pending = body.airborne_correction && since_correction < AIRBORNE_FOLLOW_UP;
        let quiet = since_correction.min(body.steps) > AIRBORNE_FOLLOW_UP;
        if body.on_ground && !follow_up_pending && quiet && horizontal <= threshold {
            self.knockback = None;
        }
        None
    }
}

fn feet_of(eyes: [f32; 3]) -> [f32; 3] {
    [eyes[0], eyes[1] - PLAYER_EYE_HEIGHT, eyes[2]]
}

/// Adds to `velocity` the step from `body` toward `client`, at most [`PULL_TOWARD_CLIENT`] long.
fn pull_toward(velocity: &mut [f32; 3], body: [f32; 3], client: [f32; 3]) {
    let d = [
        client[0] - body[0],
        client[1] - body[1],
        client[2] - body[2],
    ];
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if length <= f32::EPSILON {
        return;
    }
    let scale = length.min(PULL_TOWARD_CLIENT) / length;
    for i in 0..3 {
        velocity[i] += d[i] * scale;
    }
}

/// Water or lava at the feet or at the head: other physics, that the simulation does not follow.
fn in_liquid(cache: &mut crate::world::chunk_cache::ChunkCache, feet: [f32; 3]) -> bool {
    [0.0, 1.0].iter().any(|dy| {
        let id = cache.get_block(
            feet[0].floor() as i32,
            (feet[1] + dy).floor() as i32,
            feet[2].floor() as i32,
        );
        let name = BLOCKS.name_for(id).unwrap_or("");
        name.ends_with("water") || name.ends_with("lava")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// BDS 1.26.70.3, suite `reculs`, `coup-ignore`: on the ground, 0.39 block from the client, the body keeps a
    /// velocity of 0.006 toward it (0.005 added, then the ground friction of 0.546).
    #[test]
    fn pull_on_the_ground_settles_at_bds_velocity() {
        let mut velocity = [0.0f32; 3];
        for _ in 0..40 {
            pull_toward(&mut velocity, [-1.4, 200.0, 0.5], [-1.0, 200.0, 0.5]);
            velocity[0] *= 0.546;
        }
        assert!((velocity[0] - 0.006).abs() < 0.0002, "{}", velocity[0]);
    }

    #[test]
    fn pull_never_overshoots_the_client() {
        let mut velocity = [0.0f32; 3];
        pull_toward(&mut velocity, [0.0; 3], [0.001, 0.0, 0.0]);
        assert_eq!(velocity, [0.001, 0.0, 0.0]);
    }
}

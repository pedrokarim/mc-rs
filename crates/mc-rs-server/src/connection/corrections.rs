//! Server-authoritative movement corrections (`CorrectPlayerMovePrediction`), as BDS 1.26.70.3 sends them.
//! Each case can be switched off in `[movement]` of `server.toml`. Survey and measurements:
//! dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md.

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::CorrectPlayerMovePrediction;

use super::Connection;

/// Vertical velocity after one simulated tick from rest, on the ground or not: (0 - 0.08) × 0.98. BDS sends it in
/// the correction that follows an arrival in a dimension.
const REST_VELOCITY_Y: f32 = -0.0784;

/// Eye height of a player lying in a bed, above the base of the bed block (BDS 1.26.70.3).
const BED_EYE_HEIGHT: f32 = 0.90625;

/// Player correction payload: position (eyes), velocity, ground state, input tick.
pub(super) fn correction_payload(
    position: [f32; 3],
    delta: [f32; 3],
    on_ground: bool,
    tick: u64,
) -> Vec<u8> {
    CorrectPlayerMovePrediction {
        prediction_type: CorrectPlayerMovePrediction::TYPE_PLAYER,
        position,
        delta,
        rotation: [0.0; 2],
        vehicle_angular_velocity: None,
        on_ground,
        tick,
    }
    .encode()
}

/// Change of dimension under way. BDS 1.26.70.3 ignores the player's inputs until the client has finished loading
/// (`PlayerAction` 14, DimensionChangeDone) and the player has arrived (at once for a command, once the arrival
/// portal is built for a portal), then corrects the first input that does not start from the arrival point.
pub(crate) struct DimensionTransit {
    /// DimensionChangeDone received from the client.
    pub(super) loaded: bool,
    /// Player placed at the arrival point by the server.
    pub(super) arrived: bool,
}

impl Connection {
    /// Input tick for the `MovePlayer` of a server teleport, and the correction that follows it.
    ///
    /// BDS consumes each `PlayerAuthInput` one server tick after it arrives. When a teleport runs, the last
    /// input received is still waiting: the `MovePlayer` carries the tick of the input before it, and that
    /// waiting input, sent from the old position, gets corrected back to the destination with its own tick
    /// (correction tick = `MovePlayer` tick + 1). In the bench records (57 suites), 295 of the 305 teleports
    /// that moved the player by more than the acceptance threshold were corrected, none of the 138 others;
    /// smallest distance corrected 1.0, largest left alone 0.44. mc-rs processes each input as it arrives, so
    /// the last input received plays the waiting one.
    pub(super) fn teleport_correction(
        &mut self,
        destination: [f32; 3],
        on_ground: bool,
    ) -> (u64, Option<Vec<u8>>) {
        // The teleport puts the player elsewhere: a knockback under way is no longer followed.
        self.knockback = None;
        let recent_correction = self.recent_body_correction();
        self.place_player_body(destination, on_ground, recent_correction);
        // A teleport after the client has loaded the new dimension replaces the arrival decision: the waiting
        // input is corrected to the teleport destination below.
        if self
            .dimension_transit
            .as_ref()
            .is_some_and(|t| t.loaded && t.arrived)
        {
            self.dimension_transit = None;
        }
        if !self.config.movement.correct_teleports {
            return (self.tick, None);
        }
        let move_tick = self.last_input_tick.saturating_sub(1);
        // Within the inputs that follow a correction of the simulated body, BDS sends no other correction, the
        // teleport's included.
        if recent_correction.is_some() {
            return (move_tick, None);
        }
        // shortcut: BDS also waits two inputs in about one teleport out of six (network jitter) and then
        // corrects the older one; mc-rs always corrects the last, which changes only the tick. To revisit if a
        // harness compares the ticks.
        let correction = self.waiting_input_correction(
            destination,
            self.teleport_velocity(destination),
            on_ground,
        );
        if correction.is_some() {
            self.place_player_body(destination, on_ground, Some(self.last_input_tick));
        }
        (move_tick, correction)
    }

    /// Correction of the last input received when it is farther than the acceptance threshold from
    /// `position` (eyes), with its tick.
    fn waiting_input_correction(
        &self,
        position: [f32; 3],
        delta: [f32; 3],
        on_ground: bool,
    ) -> Option<Vec<u8>> {
        let reported = self.last_input_position?;
        if !self.beyond_acceptance(reported, position) {
            return None;
        }
        Some(self.correction_packet(position, delta, on_ground, self.last_input_tick))
    }

    fn beyond_acceptance(&self, reported: [f32; 3], position: [f32; 3]) -> bool {
        let distance_sq: f32 = (0..3).map(|i| (reported[i] - position[i]).powi(2)).sum();
        distance_sq > self.config.movement.acceptance_threshold.powi(2)
    }

    fn correction_packet(
        &self,
        position: [f32; 3],
        delta: [f32; 3],
        on_ground: bool,
        tick: u64,
    ) -> Vec<u8> {
        self.encode_compressed_packet(
            packet_id::CORRECT_PLAYER_MOVE_PREDICTION,
            &correction_payload(position, delta, on_ground, tick),
        )
    }

    /// Lying down in a bed (BDS 1.26.70.3, suite `survie-blocs`, `lit-et-nuit`): after the spawn point, the input
    /// still sent from beside the bed is corrected to the bed, eyes at the centre of the head block and 0.90625
    /// above its base, without velocity. False when `[movement] correct_beds` is off.
    pub(super) fn lie_down_correction(&mut self, head: [i32; 3]) -> Option<Vec<u8>> {
        if !self.config.movement.correct_beds {
            return None;
        }
        let eyes = [
            head[0] as f32 + 0.5,
            head[1] as f32 + BED_EYE_HEIGHT,
            head[2] as f32 + 0.5,
        ];
        let correction = self.waiting_input_correction(eyes, [0.0; 3], true);
        self.position = eyes;
        self.player.teleport_pending = Some(eyes);
        correction
    }

    /// Standing up beside the bed (same harness): the server places the player by correcting the input sent from
    /// the bed, with the velocity of one tick from rest and on the ground, without `MovePlayer`. `None` when
    /// `[movement] correct_beds` is off (the caller sends a `MovePlayer`); otherwise the packets to send the
    /// player, none when its last input is already within the acceptance threshold.
    pub(super) fn stand_up_correction(&self, eyes: [f32; 3]) -> Option<Vec<(u32, Vec<u8>)>> {
        if !self.config.movement.correct_beds {
            return None;
        }
        let corrected = self
            .last_input_position
            .is_some_and(|reported| self.beyond_acceptance(reported, eyes));
        let packets = corrected.then(|| {
            (
                packet_id::CORRECT_PLAYER_MOVE_PREDICTION,
                correction_payload(
                    eyes,
                    [0.0, REST_VELOCITY_Y, 0.0],
                    true,
                    self.last_input_tick,
                ),
            )
        });
        Some(packets.into_iter().collect())
    }

    /// Start of a change of dimension; `arrived`: the player is already at the arrival point (command).
    /// False when `[movement] correct_dimension_changes` is off: the arrival keeps its `MovePlayer`.
    pub(super) fn begin_dimension_transit(&mut self, arrived: bool) -> bool {
        self.knockback = None;
        if !self.config.movement.correct_dimension_changes {
            self.dimension_transit = None;
            return false;
        }
        self.dimension_transit = Some(DimensionTransit {
            loaded: false,
            arrived,
        });
        true
    }

    /// DimensionChangeDone from the client.
    pub(super) fn on_dimension_loaded(&mut self) {
        if let Some(transit) = &mut self.dimension_transit {
            transit.loaded = true;
        }
    }

    /// Arrival portal built: the player is placed. When the client has already finished loading, the input it
    /// sent before receiving the arrival is corrected (`dimensions/portail-vers-le-nether` on BDS: `MovePlayer`
    /// reset, then the correction of the input sent from the departure point 45 ms later); otherwise the first
    /// input after DimensionChangeDone decides.
    pub(super) fn on_dimension_arrived(&mut self) -> Option<Vec<u8>> {
        let transit = self.dimension_transit.as_mut()?;
        transit.arrived = true;
        if !transit.loaded {
            return None;
        }
        self.dimension_transit = None;
        let (delta, on_ground) = self.rest_correction_state();
        self.waiting_input_correction(self.position, delta, on_ground)
    }

    /// Input received during a change of dimension: `Some` when it is used up here (ignored, or corrected).
    pub(super) fn dimension_transit_input(
        &mut self,
        tick: u64,
        reported: [f32; 3],
    ) -> Option<Vec<Vec<u8>>> {
        let transit = self.dimension_transit.as_ref()?;
        if !(transit.loaded && transit.arrived) {
            return Some(Vec::new());
        }
        self.dimension_transit = None;
        if !self.beyond_acceptance(reported, self.position) {
            return None;
        }
        self.tick = tick;
        let (delta, on_ground) = self.rest_correction_state();
        Some(vec![self.correction_packet(
            self.position,
            delta,
            on_ground,
            tick,
        )])
    }

    /// Velocity and ground state BDS sends after one simulated tick from rest at the player's position.
    fn rest_correction_state(&self) -> ([f32; 3], bool) {
        // shortcut: a player arriving in the air would fall in the BDS simulation; the correction keeps the
        // arrival point. To revisit with the player simulation (dev-docs/44, travail 1).
        ([0.0, REST_VELOCITY_Y, 0.0], self.standing_on_block())
    }
}

//! Movement corrections and MovePlayer.

use super::*;

// ── CorrectPlayerMovePrediction (S→C, 161) ──

/// Server correction of the movement the client predicted for one input tick
/// (`CorrectPlayerMovePredictionPacketPayload`, Mojang schema tag `v1.26.70`). Field order from the
/// schema ordinals and gophertunnel `correct_player_move_prediction.go`: the rotation is always
/// written, the vehicle angular velocity is an optional (presence boolean).
#[derive(Debug, Clone, PartialEq)]
pub struct CorrectPlayerMovePrediction {
    /// `RewindType`: 0 player, 1 vehicle.
    pub prediction_type: u8,
    /// Corrected position (eye position for a player).
    pub position: [f32; 3],
    /// Corrected velocity.
    pub delta: [f32; 3],
    /// Corrected rotation, meaningful for a vehicle only.
    pub rotation: [f32; 2],
    /// Vehicle angular velocity, sent for a vehicle only.
    pub vehicle_angular_velocity: Option<f32>,
    pub on_ground: bool,
    /// The `PlayerAuthInput` tick being corrected.
    pub tick: u64,
}

impl CorrectPlayerMovePrediction {
    pub const TYPE_PLAYER: u8 = 0;
    pub const TYPE_VEHICLE: u8 = 1;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(48);
        w.write_u8(self.prediction_type);
        for v in self.position.iter().chain(self.delta.iter()) {
            w.write_f32_le(*v);
        }
        w.write_f32_le(self.rotation[0]);
        w.write_f32_le(self.rotation[1]);
        match self.vehicle_angular_velocity {
            Some(v) => {
                w.write_bool(true);
                w.write_f32_le(v);
            }
            None => w.write_bool(false),
        }
        w.write_bool(self.on_ground);
        w.write_var_u64(self.tick);
        w.into_bytes()
    }

    pub fn decode(reader: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let prediction_type = reader.read_u8()?;
        let position = read_vec3(reader)?;
        let delta = read_vec3(reader)?;
        let rotation = [reader.read_f32_le()?, reader.read_f32_le()?];
        let vehicle_angular_velocity = if reader.read_bool()? {
            Some(reader.read_f32_le()?)
        } else {
            None
        };
        Ok(Self {
            prediction_type,
            position,
            delta,
            rotation,
            vehicle_angular_velocity,
            on_ground: reader.read_bool()?,
            tick: reader.read_var_u64()?,
        })
    }
}

// ── MovePlayer (S→C, 0x13) ──

pub struct MovePlayer {
    pub runtime_entity_id: u64,
    pub position: [f32; 3],
    pub pitch: f32,
    pub yaw: f32,
    pub head_yaw: f32,
    pub mode: u8, // 0=normal, 1=reset, 2=teleport, 3=rotation
    pub on_ground: bool,
    pub riding_runtime_id: u64,
    /// Cause de la téléportation (gophertunnel `TeleportCause*` : 3 = commande), lue si `mode == 2`.
    pub teleport_cause: i32,
    /// Type d'acteur à l'origine de la téléportation (BDS 1.26.66.1 envoie 1 pour `/tp`), lu si `mode == 2`.
    pub teleport_source_actor_type: i32,
    pub tick: u64,
}

impl MovePlayer {
    pub const MODE_NORMAL: u8 = 0;
    pub const MODE_RESET: u8 = 1;
    pub const MODE_TELEPORT: u8 = 2;
    pub const TELEPORT_CAUSE_UNKNOWN: i32 = 0;
    pub const TELEPORT_CAUSE_COMMAND: i32 = 3;
}

impl MovePlayer {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(64);
        w.write_var_u64(self.runtime_entity_id);
        w.write_f32_le(self.position[0]);
        w.write_f32_le(self.position[1]);
        w.write_f32_le(self.position[2]);
        w.write_f32_le(self.pitch);
        w.write_f32_le(self.yaw);
        w.write_f32_le(self.head_yaw);
        w.write_u8(self.mode);
        w.write_bool(self.on_ground);
        w.write_var_u64(self.riding_runtime_id);
        // Protocole 2168 : données de téléportation optionnelles (booléen de
        // présence), présentes ssi mode == TELEPORT (gophertunnel
        // `move_player.go` `OptionalMarshaler(TeleportData)`, CloudburstProtocol
        // `MovePlayerSerializer_v2168`).
        if self.mode == Self::MODE_TELEPORT {
            w.write_bool(true);
            w.write_i32_le(self.teleport_cause);
            w.write_i32_le(self.teleport_source_actor_type);
        } else {
            w.write_bool(false);
        }
        w.write_var_u64(self.tick);
        w.into_bytes()
    }
}

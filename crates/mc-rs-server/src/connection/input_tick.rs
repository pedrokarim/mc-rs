//! `PlayerInputTick` of the packets about the player that the player receives.
//!
//! BDS 1.26.70.3 puts the tick of the player's last processed `PlayerAuthInput` in the SetActorData,
//! UpdateAttributes and SetActorMotion about the player that it sends to that player (kept bench records: 4,909,
//! 3,751 and 29 packets), 0 before the first input, and 0 in the same packets about any other entity. mc-rs builds
//! these packets in many places, often as one payload shared with the viewers; the tick goes in here, where
//! [`super::Connection::encode_compressed_packet`] encodes a payload for one player.
//!
//! In a MobEffect about the player, BDS puts the input tick only for the effects that change the movement the
//! client predicts ([`effect_tick`]).

use mc_rs_proto::codec;
use mc_rs_proto::io::{ProtoReader, ProtoWriter};
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::PlayerAuthInput;

use crate::effects::EffectKind;

/// Packets whose last field is a `PlayerInputTick` and whose first one is the runtime ID of the entity they are
/// about.
const STAMPED: [u32; 3] = [
    packet_id::SET_ACTOR_DATA,
    packet_id::UPDATE_ATTRIBUTES,
    packet_id::SET_ACTOR_MOTION,
];

/// Tick to put in a packet about the entity `subject` sent to the player whose entity is `recipient` and whose last
/// input is `input_tick`: that tick for the player's own entity, 0 for any other.
fn input_tick_for(subject: u64, recipient: u64, input_tick: u64) -> u64 {
    if subject == recipient {
        input_tick
    } else {
        0
    }
}

/// Tick of a MobEffect about the player: its input tick for speed, slowness, jump boost, levitation, slow falling and
/// weaving, 0 for the other effects, whatever their source (command, beacon, shulker bullet, potion). Kept BDS
/// 1.26.70.3 records: 66 MobEffect of the first five effects, all with the tick except the ones sent at login before
/// the first input; 1,100 of the others, all with 0. Weaving: suite `commandes-effect`.
pub(super) fn effect_tick(kind: EffectKind, input_tick: u64) -> u64 {
    match kind {
        EffectKind::Speed
        | EffectKind::Slowness
        | EffectKind::JumpBoost
        | EffectKind::Levitation
        | EffectKind::SlowFalling
        | EffectKind::Weaving => input_tick,
        _ => 0,
    }
}

/// The payload with its trailing tick set by [`input_tick_for`], or `None` to send it unchanged. Only a payload
/// built with tick 0 is changed: it then ends with a single 0 byte, which no other VarUInt64 ends with.
pub(super) fn stamp(id: u32, payload: &[u8], recipient: u64, input_tick: u64) -> Option<Vec<u8>> {
    if input_tick == 0 || !STAMPED.contains(&id) || payload.last() != Some(&0) {
        return None;
    }
    let subject = ProtoReader::new(payload).read_var_u64().ok()?;
    let tick = input_tick_for(subject, recipient, input_tick);
    if tick == 0 {
        return None;
    }
    let mut w = ProtoWriter::with_capacity(payload.len() + 9);
    w.write_raw(&payload[..payload.len() - 1]);
    w.write_var_u64(tick);
    Some(w.into_bytes())
}

impl super::Connection {
    /// Notes as received the inputs of a batch that come before its last command, before the batch is reordered
    /// (`commands_before_inputs`). BDS 1.26.70.3 has read them when it runs the command, though it moves the player
    /// only at its next tick: after a `/tp` sent in the same batch as an input, its correction carries that input's
    /// tick and its MovePlayer the one before (`mouvement/tp-un-bloc`).
    pub(super) fn receive_inputs_before_command(&mut self, packets: &[Vec<u8>]) {
        let id = |data: &[u8]| {
            codec::decode_packet_header(&mut ProtoReader::new(data))
                .ok()
                .map(|(id, _, _)| id)
        };
        let Some(command) = packets
            .iter()
            .rposition(|p| id(p) == Some(packet_id::COMMAND_REQUEST))
        else {
            return;
        };
        for data in &packets[..command] {
            let mut reader = ProtoReader::new(data);
            if !matches!(
                codec::decode_packet_header(&mut reader),
                Ok((packet_id::PLAYER_AUTH_INPUT, _, _))
            ) {
                continue;
            }
            if let Ok(input) = PlayerAuthInput::decode(&mut reader) {
                if input.position.iter().all(|v| v.is_finite()) {
                    self.last_input_tick = input.tick;
                    self.last_input_position = Some(input.position);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_rs_proto::packets::player::SetActorMotion;

    fn motion(runtime_entity_id: u64, tick: u64) -> Vec<u8> {
        SetActorMotion {
            runtime_entity_id,
            motion: [0.0, 0.4, 0.0],
            tick,
        }
        .encode()
    }

    #[test]
    fn the_players_own_packets_get_its_input_tick() {
        let stamped = stamp(packet_id::SET_ACTOR_MOTION, &motion(7, 0), 7, 1388);
        assert_eq!(stamped, Some(motion(7, 1388)));
    }

    #[test]
    fn only_movement_effects_carry_the_input_tick() {
        assert_eq!(effect_tick(EffectKind::Speed, 748), 748);
        assert_eq!(effect_tick(EffectKind::Levitation, 4993), 4993);
        assert_eq!(effect_tick(EffectKind::Resistance, 748), 0);
        assert_eq!(effect_tick(EffectKind::Haste, 748), 0);
    }

    #[test]
    fn other_entities_and_set_ticks_stay_as_built() {
        // Another entity, a tick already set, no input yet, a packet without a PlayerInputTick.
        assert_eq!(
            stamp(packet_id::SET_ACTOR_MOTION, &motion(8, 0), 7, 1388),
            None
        );
        assert_eq!(
            stamp(packet_id::SET_ACTOR_MOTION, &motion(7, 256), 7, 1388),
            None
        );
        assert_eq!(
            stamp(packet_id::SET_ACTOR_MOTION, &motion(7, 0), 7, 0),
            None
        );
        assert_eq!(stamp(packet_id::MOVE_PLAYER, &motion(7, 0), 7, 1388), None);
    }
}

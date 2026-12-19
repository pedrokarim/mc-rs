//! Order of the packets of a received batch (`commands_before_inputs`).

use super::commands_before_inputs;
use mc_rs_proto::codec::encode_packet;
use mc_rs_proto::packets::packet_id;

#[test]
fn command_runs_before_the_inputs_just_before_it() {
    let input = encode_packet(packet_id::PLAYER_AUTH_INPUT, &[1]);
    let command = encode_packet(packet_id::COMMAND_REQUEST, &[2]);
    let other = encode_packet(packet_id::INVENTORY_TRANSACTION, &[3]);
    assert_eq!(
        commands_before_inputs(vec![input.clone(), command.clone()]),
        vec![command.clone(), input.clone()]
    );
    // Un autre paquet entre les deux garde l'entrée devant lui.
    assert_eq!(
        commands_before_inputs(vec![input.clone(), other.clone(), command.clone()]),
        vec![input.clone(), other.clone(), command.clone()]
    );
    assert_eq!(
        commands_before_inputs(vec![command.clone(), input.clone()]),
        vec![command, input]
    );
}

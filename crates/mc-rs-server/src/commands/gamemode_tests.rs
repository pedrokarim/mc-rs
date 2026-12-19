//! `/gamemode` and the tick of the UpdatePlayerGameType it sends.

use mc_rs_proto::io::ProtoReader;
use mc_rs_proto::packets::packet_id;

use super::test_runtime::TestRuntime;
use super::*;

/// The UpdatePlayerGameType carries the target's input tick, as BDS 1.26.70.3 (`commandes/gamemode-creative`: tick
/// of the last processed PlayerAuthInput). The real client 1.26.70 stays in its former mode when it gets the
/// server's own tick counter, minutes ahead of its inputs.
#[test]
fn gamemode_sends_the_targets_input_tick() {
    let system = build_command_system();
    let mut rt = TestRuntime::new(&system);
    rt.game_tick = 5_800;
    rt.command_state.game_tick = 5_800;
    rt.player_mut("Steve").input_tick = 322;
    let steve = rt.player("Steve").unique_id;

    let out = rt.run(&system, "gamemode creative Steve");
    assert_eq!(out.success_count, 1, "{out:?}");

    let (_, _, payload) = rt
        .packets
        .iter()
        .find(|(_, id, _)| *id == packet_id::UPDATE_PLAYER_GAME_TYPE)
        .expect("UpdatePlayerGameType sent");
    let mut r = ProtoReader::new(payload);
    assert_eq!(r.read_var_i32().unwrap(), 1);
    // The unique ID StartGame announced, not the runtime ID: the real client ignores a packet about someone else.
    assert_eq!(r.read_var_i64().unwrap(), steve);
    assert_eq!(r.read_var_u64().unwrap(), 322);
}

/// BDS 1.26.70.3 (suite `commandes-gamemode`): spectator by name only, `6` is invalid; `default` sends its type 5
/// each time, another mode only when it changes.
#[test]
fn gamemode_numbers_and_default_follow_bds() {
    let system = build_command_system();
    let mut rt = TestRuntime::new(&system);
    let out = rt.run(&system, "gamemode 6 Steve");
    assert_eq!(out.lines[0].message, "commands.gamemode.fail.invalid");
    assert_eq!(out.lines[0].params, ["6"]);
    let sent = |rt: &TestRuntime| {
        rt.packets
            .iter()
            .filter(|(_, id, _)| *id == packet_id::UPDATE_PLAYER_GAME_TYPE)
            .count()
    };
    for (line, total) in [
        ("gamemode survival Steve", 0),
        ("gamemode default Steve", 1),
        ("gamemode default Steve", 2),
        ("gamemode survival Steve", 2),
        ("gamemode creative Steve", 3),
        ("gamemode creative Steve", 3),
    ] {
        rt.run(&system, line);
        assert_eq!(sent(&rt), total, "{line}");
    }
}

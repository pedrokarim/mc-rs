//! Commands of the quick pass: answers measured on BDS 1.26.70.3 (suite `commandes-rapide`).

use mc_rs_proto::packets::packet_id;

use super::context::{CommandOutputBuffer, OutputLine};
use super::test_runtime::TestRuntime;
use super::*;
use crate::world::block_registry::BLOCKS;

fn setup() -> (ServerCommandSystem, TestRuntime) {
    let system = build_command_system();
    let runtime = TestRuntime::new(&system);
    (system, runtime)
}

fn first(out: &CommandOutputBuffer) -> &OutputLine {
    out.lines.first().expect("no answer")
}

#[test]
fn default_camera_takes_no_aim_assist_nor_control_scheme() {
    let (system, mut rt) = setup();
    let out = rt.run_by(&system, "Steve", "aimassist @s set");
    assert_eq!(
        first(&out).message,
        "commands.aimassist.unsupportedCameraType"
    );
    assert_eq!(out.success_count, 1);
    assert!(rt.sent(packet_id::CAMERA_AIM_ASSIST).is_empty());
    let out = rt.run_by(&system, "Steve", "controlscheme @s clear");
    assert_eq!(first(&out).message, "commands.controlscheme.failed");
    assert_eq!(out.success_count, 0);

    rt.run_by(&system, "Steve", "camera @s set minecraft:free");
    let out = rt.run_by(&system, "Steve", "aimassist @s set");
    assert_eq!(first(&out).message, "commands.aimassist.success");
    assert_eq!(rt.sent(packet_id::CAMERA_AIM_ASSIST).len(), 1);
    let out = rt.run_by(&system, "Steve", "controlscheme @s clear");
    assert_eq!(first(&out).message, "commands.controlscheme.success");
}

#[test]
fn empty_tag_list_is_a_success() {
    let (system, mut rt) = setup();
    let out = rt.run_by(&system, "Steve", "tag @s list");
    assert_eq!(first(&out).message, "commands.tag.list.single.empty");
    assert!(first(&out).success);
    assert_eq!(out.success_count, 1);
}

#[test]
fn particle_and_playsound_aim_at_the_middle_of_the_block() {
    let (system, mut rt) = setup();
    rt.run_by(
        &system,
        "Steve",
        "particle minecraft:basic_flame_particle 2 201 2",
    );
    let sent = rt.sent(packet_id::SPAWN_PARTICLE_EFFECT);
    let mut expected = vec![0, 1]; // Dimension, then no entity (-1).
    for v in [2.5f32, 201.0, 2.5] {
        expected.extend(v.to_le_bytes());
    }
    assert!(sent[0].starts_with(&expected), "{:?}", sent[0]);
}

#[test]
fn scheduled_function_tells_operators() {
    let (system, mut rt) = setup();
    rt.command_state.functions.insert(
        "quick/one".into(),
        state::McFunction {
            lines: vec!["setblock 0 64 0 stone".into()],
            source: Default::default(),
        },
    );
    rt.run(&system, "op Steve");
    let before = rt.sent(packet_id::TEXT).len();
    rt.run(&system, "schedule delay add quick/one 1t");
    rt.command_state.game_tick += 1;
    vanilla::run_tick_functions(&system, &mut rt);
    // Steve alone: Alex is not an operator.
    let texts = rt.sent(packet_id::TEXT);
    assert_eq!(texts.len(), before + 1);
    let text = String::from_utf8_lossy(texts[before]);
    assert!(text.contains("commands.schedule.functionRan"), "{text}");
}

/// On a loaded area BDS runs the function at once, as the sender and without a reply; elsewhere it queues it.
#[test]
fn schedule_on_a_loaded_area_runs_at_once() {
    let (system, mut rt) = setup();
    rt.command_state.functions.insert(
        "quick/one".into(),
        state::McFunction {
            lines: vec!["setblock 0 64 0 stone".into()],
            source: Default::default(),
        },
    );
    let line = "schedule on_area_loaded add 0 64 0 1 65 1 quick/one";
    let out = rt.run_by(&system, "Steve", line);
    assert!(out.lines.is_empty(), "{out:?}");
    assert_ne!(rt.world_block_at(0, 64, 0), BLOCKS.air);
    assert!(rt.command_state.scheduled.is_empty());

    let line = "schedule on_area_loaded add 9000 64 0 9001 65 1 quick/one";
    let out = rt.run_by(&system, "Steve", line);
    assert_eq!(out.lines[0].message, "commands.schedule.functionQueued");
    assert_eq!(rt.command_state.scheduled.len(), 1);
}

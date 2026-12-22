//! Commands of the quick pass: answers measured on BDS 1.26.70.3 (suite `commandes-rapide`).

use mc_rs_proto::packets::packet_id;

use super::context::{CommandOutputBuffer, OutputLine};
use super::test_runtime::TestRuntime;
use super::*;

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

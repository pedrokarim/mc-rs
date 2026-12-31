use super::{test_runtime::TestRuntime, *};

#[test]
fn command_blocks_do_not_inherit_the_console() {
    let system = build_command_system();
    let mut rt = TestRuntime::new(&system);
    let mut origin = ExecOrigin::console(OriginKind::Block, [0.5, 70.5, 0.5]);
    origin.permission_level = 1;
    for line in [
        "stop",
        "serveridentity delete",
        "execute run stop",
        "reloadpacketlimitconfig",
        "op Steve",
    ] {
        let out = rt.run_as(&system, origin.clone(), line);
        assert!(out.has_error(), "{line}");
    }
    assert_eq!(
        rt.run_as(&system, origin, "setblock ~ ~ ~ stone")
            .success_count,
        1
    );
}

#[test]
fn place_validates_depth_and_loaded_chunks_before_writing() {
    let system = build_command_system();
    let mut rt = TestRuntime::new(&system);
    for (line, key) in [
        (
            "place structure fake 0 100 0",
            "commands.place.invalidstructure.error",
        ),
        (
            "place jigsaw fake foo 0 0 100 0",
            "commands.place.maxdepth.error",
        ),
        (
            "place structure minecraft:trail_ruins 1024 150 1024 true",
            "commands.place.chunknotloaded.error",
        ),
    ] {
        let out = rt.run(&system, line);
        assert_eq!(out.lines[0].message, key, "{line}");
    }
    let out = rt.run(
        &system,
        "place structure minecraft:trail_ruins 0 150 0 true",
    );
    assert_eq!(out.success_count, 1, "{out:?}");
    assert!(rt.blocks.len() > 100);
}

#[test]
fn empty_registry_and_script_event_accounting() {
    let system = build_command_system();
    let mut rt = TestRuntime::new(&system);
    let out = rt.run(&system, "gametest run example");
    assert_eq!(out.lines[0].message, "gameTest.error.testMissing");
    assert_eq!(out.lines[0].params, ["example"]);
    assert_eq!(
        rt.run(&system, "script diagnostics startcapture")
            .success_count,
        1
    );
    assert_eq!(
        rt.run(&system, "scriptevent test:sample data")
            .success_count,
        1
    );
    assert!(rt.command_state().diagnostics.is_some());
}

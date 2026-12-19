//! `/time` and `/daylock` in the forms the client suggests, as BDS 1.26.70.3 answers them (suite
//! `commandes-time`, written by `scripts/dev/command_sweep_suite.py`).

use super::test_runtime::TestRuntime;
use super::*;

/// Each line, then the key and parameters of the first answer line, separated by spaces.
const LINES: &[(&str, &str)] = &[
    (
        "time set 1001",
        "commands.time.clock.set minecraft:overworld 1001",
    ),
    // The suggestion Karim took on 19/12/2026, refused before.
    (
        "time set minecraft:day next",
        "commands.time.clock.set minecraft:overworld 25000",
    ),
    (
        "time set day",
        "commands.time.clock.set minecraft:overworld 25000",
    ),
    (
        "time set MINECRAFT:DAY",
        "commands.time.clock.timemarker.failed MINECRAFT:DAY minecraft:overworld",
    ),
    (
        "time of overworld set minecraft:night",
        "commands.time.clock.set minecraft:overworld 37000",
    ),
    (
        "time of nether query time",
        "commands.time.clock.failed nether",
    ),
    (
        "time set 2147483648",
        "commands.generic.num.invalid 2147483648",
    ),
    ("time add -40000", "commands.time.clock.num.tooSmall -37000"),
    (
        "time set 2147483647",
        "commands.time.clock.set minecraft:overworld 2147483647",
    ),
    (
        "time add 1",
        "commands.time.clock.added 1 minecraft:overworld 11649",
    ),
];

#[test]
fn time_accepts_the_names_the_client_suggests() {
    let system = build_command_system();
    let mut rt = TestRuntime::new(&system);
    for (line, expected) in LINES {
        let out = rt.run(&system, line);
        let first = out
            .lines
            .first()
            .unwrap_or_else(|| panic!("{line}: no answer"));
        let got = std::iter::once(first.message.clone())
            .chain(first.params.iter().cloned())
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(&got, expected, "{line}");
    }
}

/// `/daylock true` moves the clock to the next noon, even with the cycle already stopped (6 066 gives 30 000).
#[test]
fn daylock_moves_the_clock_to_noon() {
    let system = build_command_system();
    let mut rt = TestRuntime::new(&system);
    for (start, expected) in [(1_000, 6_000), (6_066, 30_000), (6_000, 6_000)] {
        rt.run(&system, &format!("time set {start}"));
        rt.run_by(&system, "Steve", "daylock true");
        assert_eq!(rt.world_state.time, expected, "{start}");
    }
}

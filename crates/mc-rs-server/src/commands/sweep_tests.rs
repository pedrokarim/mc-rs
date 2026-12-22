//! Commands of the catalogue sweep: answers measured on BDS 1.26.70.3 (suites `commandes-enchant`,
//! `commandes-weather`, `commandes-gamerule`, `commandes-kill`, `commandes-summon`, `commandes-blocks` and
//! `commandes-execute`).

use super::context::{CommandOutputBuffer, OutputLine};
use super::test_runtime::TestRuntime;
use super::*;
use crate::enchantments::{enchantments_of, EnchantmentInstance, EnchantmentKind};

fn setup() -> (ServerCommandSystem, TestRuntime) {
    let system = build_command_system();
    let runtime = TestRuntime::new(&system);
    (system, runtime)
}

fn first(out: &CommandOutputBuffer) -> &OutputLine {
    out.lines.first().expect("no answer")
}

fn keys(out: &CommandOutputBuffer) -> Vec<&str> {
    out.lines.iter().map(|l| l.message.as_str()).collect()
}

#[test]
fn enchant_follows_bds_levels_and_conflicts() {
    let (system, mut rt) = setup();
    rt.run(
        &system,
        "replaceitem entity Steve slot.weapon.mainhand 0 diamond_sword",
    );
    let mut answers = Vec::new();
    for line in [
        "enchant Steve sharpness 2",
        "enchant Steve sharpness 2",
        "enchant Steve sharpness 3",
        "enchant Steve sharpness 1",
        "enchant Steve smite 1",
        "enchant Steve power 1",
    ] {
        answers.push(first(&rt.run(&system, line)).message.clone());
    }
    // Relevé BDS (suite names3, harnais levels) : un niveau égal ou plus bas est refusé.
    assert_eq!(
        answers,
        [
            "commands.enchant.success",
            "commands.enchant.cantEnchant",
            "commands.enchant.success",
            "commands.enchant.cantEnchant",
            "commands.enchant.cantEnchant",
            "commands.enchant.cantEnchant",
        ]
    );
    let held = rt.player("Steve").inventory[rt.player("Steve").held_slot].clone();
    assert_eq!(
        enchantments_of(&held),
        [EnchantmentInstance::new(EnchantmentKind::Sharpness, 3)]
    );
    let out = rt.run(&system, "enchant Steve sharpness 6");
    assert_eq!(
        keys(&out),
        [
            "commands.generic.num.tooBig",
            "commands.enchant.invalidLevel"
        ]
    );
    assert_eq!(out.lines[1].params, ["%enchantment.damage.all", "6"]);
}

#[test]
fn enchant_checks_the_enchantment_and_the_level_before_the_targets() {
    let (system, mut rt) = setup();
    let out = rt.run(&system, "enchant Nobody 99");
    assert_eq!(keys(&out), ["commands.enchant.notFound"]);
    let out = rt.run(&system, "enchant Nobody sharpness 9");
    assert_eq!(first(&out).message, "commands.generic.num.tooBig");
    let out = rt.run(&system, "enchant Steve -1");
    assert_eq!(first(&out).params, ["255"]);
}

#[test]
fn enchant_turns_a_stack_of_books_into_one_enchanted_book() {
    let (system, mut rt) = setup();
    rt.run(
        &system,
        "replaceitem entity Steve slot.weapon.mainhand 0 book 5",
    );
    for name in ["mending", "sharpness"] {
        let out = rt.run(&system, &format!("enchant Steve {name}"));
        assert_eq!(keys(&out), ["commands.enchant.success"]);
    }
    let held = &rt.player("Steve").inventory[rt.player("Steve").held_slot];
    assert_eq!(
        Some(held.id),
        crate::item_registry::network_id("minecraft:enchanted_book")
    );
    assert_eq!(held.count, 1);
    assert_eq!(enchantments_of(held).len(), 2);
}

#[test]
fn enchant_reaches_the_main_hand_of_a_mob() {
    let (system, mut rt) = setup();
    rt.run(&system, "summon zombie 4 64 4");
    let line = "enchant @e[type=zombie] sharpness";
    assert_eq!(keys(&rt.run(&system, line)), ["commands.enchant.noItem"]);
    rt.run(
        &system,
        "replaceitem entity @e[type=zombie] slot.weapon.mainhand 0 iron_sword",
    );
    assert_eq!(keys(&rt.run(&system, line)), ["commands.enchant.success"]);
    assert_eq!(
        keys(&rt.run(&system, line)),
        ["commands.enchant.cantEnchant"]
    );
}

#[test]
fn weather_bounds_its_duration_and_reads_the_current_intensity() {
    let (system, mut rt) = setup();
    for (line, key) in [
        ("weather rain 0", "commands.weather.rain"),
        ("weather rain -1", "commands.generic.num.tooSmall"),
        ("weather rain 1000001", "commands.generic.num.tooBig"),
        ("weather rain 1000000", "commands.weather.rain"),
    ] {
        assert_eq!(first(&rt.run(&system, line)).message, key, "{line}");
    }
    rt.world_state().rain_level = 0.1;
    rt.world_state().lightning_level = 0.1;
    let out = rt.run(&system, "weather query");
    assert_eq!(first(&out).params, ["%commands.weather.query.thunder"]);
    rt.world_state().lightning_level = 0.0;
    let out = rt.run(&system, "weather query");
    assert_eq!(first(&out).params, ["%commands.weather.query.rain"]);
}

#[test]
fn gamerule_refuses_negative_numbers_for_three_rules() {
    let (system, mut rt) = setup();
    for rule in ["randomTickSpeed", "functionCommandLimit", "spawnRadius"] {
        let out = rt.run(&system, &format!("gamerule {rule} -1"));
        assert_eq!(first(&out).message, "commands.generic.num.tooSmall");
        assert_eq!(first(&out).params, ["-1", "0"]);
    }
    let out = rt.run(&system, "gamerule maxCommandChainLength -1");
    assert_eq!(first(&out).message, "commands.gamerule.success");
}

#[test]
fn kill_spares_a_creative_player() {
    let (system, mut rt) = setup();
    rt.run(&system, "gamemode creative Steve");
    let out = rt.run(&system, "kill Steve");
    assert_eq!(
        keys(&out),
        [
            "commands.kill.attemptKillPlayerCreative",
            "commands.generic.noTargetMatch"
        ]
    );
    assert!(first(&out).success);
    assert_eq!(out.success_count, 0);
}

#[test]
fn summon_ignores_an_unknown_event_and_a_missing_look_target() {
    let (system, mut rt) = setup();
    let out = rt.run(&system, "summon armor_stand 4 64 4 0 0 minecraft:unknown");
    assert_eq!(keys(&out), ["commands.summon.success"]);
    let out = rt.run(&system, "summon armor_stand 4 64 4 facing Nobody");
    assert_eq!(
        keys(&out),
        ["commands.generic.noTargetMatch", "commands.summon.success"]
    );
    let out = rt.run(&system, "summon armor_stand 100000 64 4");
    assert_eq!(keys(&out), ["commands.summon.failed"]);
}

#[test]
fn block_commands_stop_at_the_loaded_chunks() {
    let (system, mut rt) = setup();
    for (line, key) in [
        ("setblock 1000 64 0 stone", "commands.setblock.outOfWorld"),
        ("fill 1000 64 0 1001 64 1 stone", "commands.fill.outOfWorld"),
        (
            "clone 1000 64 0 1001 64 1 2 64 2",
            "commands.generic.outOfWorld",
        ),
        ("clone 0 64 0 1 64 1 0 319 0", "commands.clone.success"),
        (
            "clone 1000 64 0 1100 164 100 0 64 0",
            "commands.generic.outOfWorld",
        ),
        ("clone 0 64 0 1 65 1 0 319 0", "commands.generic.outOfWorld"),
        (
            "clone 0 64 0 100 164 100 0 64 0",
            "commands.clone.noOverlap",
        ),
    ] {
        assert_eq!(first(&rt.run(&system, line)).message, key, "{line}");
    }
}

#[test]
fn block_filters_check_their_states_and_know_old_names() {
    let (system, mut rt) = setup();
    rt.run(&system, "setblock 0 64 0 lava_cauldron");
    let out = rt.run(
        &system,
        "fill 0 64 0 0 64 0 stone replace stone [\"unknown\"=1]",
    );
    assert_eq!(keys(&out), ["commands.blockstate.stateError"]);
    let out = rt.run(&system, "fill 0 64 0 0 64 0 stone replace lava_cauldron");
    assert!(first(&out).success, "{out:?}");
    let out = rt.run(&system, "setblock 3 64 3 oak_log [");
    assert_eq!(first(&out).params, [" oak_log [", "", ""]);
}

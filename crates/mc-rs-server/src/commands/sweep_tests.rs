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

#[test]
fn execute_condition_errors_come_before_the_false_condition() {
    let (system, mut rt) = setup();
    rt.run(&system, "scoreboard objectives add s dummy");
    rt.run_by(&system, "Steve", "scoreboard players set @s s 3");
    for (line, key) in [
        (
            "execute if score @a s matches 3",
            "commands.selector.error.moreThanOne",
        ),
        (
            "execute if score Nobody s matches 3",
            "commands.execute.ifUnlessScore.targets.empty",
        ),
        (
            "execute if score @s unknown matches 3",
            "commands.execute.ifUnlessScore.objectiveNotFound",
        ),
        (
            "execute if block 0 400 0 stone",
            "commands.execute.outRangedDetectPosition",
        ),
        (
            "execute if block 0 64 0 stone [\"unknown\"=1]",
            "commands.blockstate.stateError",
        ),
        (
            "execute if blocks 0 64 0 100 264 100 0 64 0 all",
            "commands.execute.ifUnlessBLocks.tooManyBlocks",
        ),
    ] {
        let out = rt.run_by(&system, "Steve", line);
        assert_eq!(
            keys(&out),
            [key, "commands.execute.falseCondition"],
            "{line}"
        );
    }
}

#[test]
fn execute_refuses_a_bad_axis_and_an_unknown_command() {
    let (system, mut rt) = setup();
    for axes in ["xx", "ww", "XZ"] {
        let out = rt.run(&system, &format!("execute align {axes} run say x"));
        assert_eq!(keys(&out), ["commands.execute.align.invalidInput"]);
    }
    let out = rt.run_by(&system, "Steve", "execute as @s run unknown");
    assert_eq!(keys(&out), ["commands.generic.syntax"]);
    assert_eq!(first(&out).params, ["as @s run ", "unknown", ""]);
    for (line, params) in [
        ("execute as @s run kill @x", [" run kill ", "@x", ""]),
        ("execute as @s run help 1 2 3", ["un help 1 ", "2", " 3"]),
    ] {
        let out = rt.run_by(&system, "Steve", line);
        assert_eq!(keys(&out), ["commands.generic.syntax"], "{line}");
        assert_eq!(first(&out).params, params, "{line}");
    }
    let out = rt.run_by(&system, "Steve", "execute as @s run tp @s foo");
    assert_eq!(out.lines.last().unwrap().params, ["teleport", "Steve"]);
}

#[test]
fn execute_score_errors_count_as_false() {
    let (system, mut rt) = setup();
    rt.run(&system, "scoreboard objectives add s dummy");
    let out = rt.run_by(&system, "Steve", "execute unless score Nobody s matches 3");
    assert_eq!(
        keys(&out),
        [
            "commands.execute.ifUnlessScore.targets.empty",
            "commands.execute.trueCondition"
        ]
    );
    let out = rt.run_by(&system, "Steve", "execute unless score @a s matches 3");
    assert_eq!(
        keys(&out),
        [
            "commands.selector.error.moreThanOne",
            "commands.execute.falseCondition"
        ]
    );
    // 33 × 32 × 33 blocks: BDS compares the product of the distances with 32,768.
    let out = rt.run(&system, "execute if blocks 0 64 0 32 95 32 0 64 0 all");
    assert_eq!(keys(&out), ["commands.execute.trueConditionWithCount"]);
    let out = rt.run(&system, "execute if blocks 1000 64 0 1001 64 1 0 64 0 all");
    assert_eq!(first(&out).message, "commands.generic.sourceNotLoaded");
}

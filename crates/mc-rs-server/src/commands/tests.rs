//! Tests fonctionnels des commandes : chaque ligne passe par le moteur (`engine::run_line`), comme
//! une commande de joueur ou de console, sur un serveur simulé (`test_runtime`). Les réponses
//! attendues sont celles relevées sur BDS 1.26.66.1.

use mc_rs_proto::packets::packet_id;

use super::context::{CommandOutputBuffer, OutputLine};
use super::test_runtime::TestRuntime;
use super::*;

fn setup() -> (ServerCommandSystem, TestRuntime) {
    let system = build_command_system();
    let runtime = TestRuntime::new(&system);
    (system, runtime)
}

/// Première ligne de la réponse (clé et paramètres).
fn first(out: &CommandOutputBuffer) -> &OutputLine {
    out.lines.first().unwrap_or_else(|| panic!("réponse vide"))
}

fn keys(out: &CommandOutputBuffer) -> Vec<&str> {
    out.lines.iter().map(|l| l.message.as_str()).collect()
}

fn has(out: &CommandOutputBuffer, key: &str) -> bool {
    out.lines.iter().any(|l| l.message == key)
}

fn block(name: &str) -> u32 {
    crate::world::block_registry::BLOCKS.get(name)
}

// --- Moteur ---

#[test]
fn unknown_command_is_a_syntax_error() {
    let (system, mut rt) = setup();
    let out = rt.run_by(&system, "Steve", "nocommand 1");
    assert_eq!(out.success_count, 0);
    assert!(out.has_error(), "{out:?}");
}

#[test]
fn level_four_commands_are_refused_to_operators() {
    // BDS : `/setmaxplayers 15` en opérateur → `commands.generic.error.permissions`.
    let (system, mut rt) = setup();
    let out = rt.run_by(&system, "Steve", "setmaxplayers 15");
    assert_eq!(first(&out).message, "commands.generic.error.permissions");
    assert_eq!(first(&out).params, vec!["setmaxplayers"]);
    let out = rt.run(&system, "setmaxplayers 15");
    assert_eq!(first(&out).message, "commands.setmaxplayers.success");
    assert_eq!(rt.max_players, 15);
}

#[test]
fn help_lists_vanilla_and_server_commands() {
    let (system, mut rt) = setup();
    let out = rt.run(&system, "help status");
    assert!(out.success_count > 0, "{out:?}");
    let out = rt.run(&system, "help 1");
    assert_eq!(first(&out).message, "§2%commands.help.header");
}

#[test]
fn server_commands_keep_their_free_arguments() {
    let (system, mut rt) = setup();
    let out = rt.run(&system, "dimension nether Steve");
    assert_eq!(out.success_count, 1, "{out:?}");
    assert_eq!(rt.player("Steve").dimension, 1);
    let out = rt.run(&system, "dimension moon Steve");
    assert!(out.has_error());
}

// --- Joueurs ---

#[test]
fn gamemode_and_give_reach_selected_players() {
    let (system, mut rt) = setup();
    let out = rt.run(&system, "gamemode creative @a");
    assert_eq!(out.success_count, 2, "{out:?}");
    assert!(rt.players.iter().all(|p| p.gamemode == 1));

    let out = rt.run(&system, "give Steve stone 70");
    assert_eq!(out.success_count, 1, "{out:?}");
    let counts: Vec<u16> = rt
        .player("Steve")
        .inventory
        .iter()
        .filter(|i| i.id != 0)
        .map(|i| i.count)
        .collect();
    assert_eq!(counts, vec![64, 6]);
}

#[test]
fn clear_counts_then_removes() {
    let (system, mut rt) = setup();
    rt.run(&system, "give Steve dirt 10");
    let out = rt.run(&system, "clear Steve dirt 0 0");
    assert_eq!(first(&out).message, "commands.clear.testing");
    let out = rt.run(&system, "clear Steve dirt");
    assert_eq!(first(&out).message, "commands.clear.success");
    let out = rt.run(&system, "clear Steve");
    assert_eq!(first(&out).message, "commands.clear.failure.no.items");
}

#[test]
fn give_stops_at_thirty_six_full_stacks() {
    // Relevés BDS (suite probe) : 32767 diamants en donnent 2304, 100 épées en donnent 36 ; la
    // réponse garde le nombre demandé, le message au joueur le nombre donné.
    let (system, mut rt) = setup();
    let out = rt.run(&system, "give Steve diamond 32767");
    assert_eq!(first(&out).params, vec!["Diamond", "32767", "Steve"]);
    let out = rt.run(&system, "clear Steve diamond -1 0");
    assert_eq!(first(&out).params, vec!["Steve", "2304"], "{out:?}");
    let text = rt.sent(packet_id::TEXT);
    let last = String::from_utf8_lossy(text[text.len() - 1]).to_string();
    assert!(last.contains(r#"{"text":"2304"}"#), "{last}");
    rt.run(&system, "clear Steve");
    rt.run(&system, "give Steve diamond_sword 100");
    let out = rt.run(&system, "clear Steve");
    assert_eq!(first(&out).params, vec!["Steve", "36"]);
    // Une case prise : 35 piles de perles, le reste est perdu (aucun AddItemActor chez BDS).
    rt.run(&system, "give Steve apple 3");
    rt.run(&system, "give Steve ender_pearl 1000");
    let out = rt.run(&system, "clear Steve ender_pearl -1 0");
    assert_eq!(first(&out).params, vec!["Steve", "560"]);
    assert!(rt.dropped.is_empty(), "{:?}", rt.dropped);
}

#[test]
fn give_data_follows_bds() {
    // Relevés BDS (suite probe3) : usure dans la NBT `Damage` (meta 0, sans borne), variante d'un
    // objet aplati, meta gardée pour une potion.
    let (system, mut rt) = setup();
    let item = |name: &str| crate::item_registry::network_id(name).unwrap();
    for (line, expected) in [
        (
            "give Steve wooden_sword 1 100",
            ("Wooden Sword", item("minecraft:wooden_sword"), 0, Some(100)),
        ),
        (
            "give Steve white_wool 1 3",
            (
                "Light Blue Wool",
                item("minecraft:light_blue_wool"),
                0,
                None,
            ),
        ),
        (
            "give Steve dye 1 4",
            ("Lapis Lazuli", item("minecraft:lapis_lazuli"), 0, None),
        ),
        (
            "give Steve potion 1 5",
            ("Water Bottle", item("minecraft:potion"), 5, None),
        ),
    ] {
        rt.run(&system, "clear Steve");
        let out = rt.run(&system, line);
        assert_eq!(first(&out).params[0], expected.0, "{line}");
        let stack = rt
            .player("Steve")
            .inventory
            .iter()
            .find(|s| s.id != 0)
            .cloned()
            .unwrap();
        assert_eq!((stack.id, stack.meta), (expected.1, expected.2), "{line}");
        let damage = crate::item_extra_data::nbt_int(&stack, "Damage");
        assert_eq!(damage, expected.3, "{line}");
    }
}

#[test]
fn empty_messages_follow_bds() {
    let (system, mut rt) = setup();
    for line in ["say", "me", "tell @s", "say   "] {
        let out = rt.run_by(&system, "Steve", line);
        assert_eq!(
            first(&out).message,
            "commands.generic.invalidMessage",
            "{line}"
        );
    }
    // `/kick` sans raison est accepté : la cible est vérifiée.
    rt.run(&system, "summon cow 0 64 0");
    let out = rt.run_by(&system, "Steve", "kick @e[type=cow]");
    assert_eq!(first(&out).message, "commands.generic.targetNotPlayer");
}

#[test]
fn chat_texts_carry_the_xuid_of_the_player_who_ran_the_command() {
    // Relevé sur BDS (suite probe) : XUID du joueur à l'origine, même quand une vache parle,
    // tellraw compris ; vide depuis la console.
    let (system, mut rt) = setup();
    rt.run(&system, "summon cow 0 64 0");
    for line in [
        "execute as @e[type=cow] run me moos",
        r#"execute as @e[type=cow] run tellraw @a {"rawtext":[{"text":"x"}]}"#,
    ] {
        rt.run_by(&system, "Steve", line);
        let text = rt.sent(packet_id::TEXT);
        let last = String::from_utf8_lossy(text[text.len() - 1]).to_string();
        assert!(last.contains("xuid-Steve"), "{line}: {last}");
    }
    rt.run(&system, "say hi");
    let text = rt.sent(packet_id::TEXT);
    let last = String::from_utf8_lossy(text[text.len() - 1]).to_string();
    assert!(!last.contains("xuid-"), "{last}");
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
    let extra = crate::item_extra_data::ItemExtraData::parse(&held.extra_data).unwrap();
    assert_eq!(extra.enchantments(), vec![(9, 3)]);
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
fn effect_adds_and_clears_through_the_player_effects() {
    let (system, mut rt) = setup();
    let out = rt.run(&system, "effect Steve speed 10 1");
    assert_eq!(first(&out).message, "commands.effect.success");
    assert_eq!(
        first(&out).params,
        ["%potion.moveSpeed", "1", "Steve", "10"]
    );
    // Identifiant 38, absent de PMMP, relevé sur BDS.
    let out = rt.run(&system, "effect Steve freezing infinite");
    assert_eq!(first(&out).message, "commands.effect.success.infinite");
    let kinds: Vec<u8> = rt
        .player("Steve")
        .effects
        .all()
        .iter()
        .map(|e| e.kind.id())
        .collect();
    assert_eq!(kinds, [1, 38]);
    // Effet instantané : un tick, annoncé 0 s comme chez BDS.
    let out = rt.run(&system, "effect Steve instant_health 1 4");
    assert_eq!(first(&out).params, ["%potion.heal", "4", "Steve", "0"]);
    let out = rt.run(&system, "effect Steve speed 0");
    assert_eq!(first(&out).message, "commands.effect.success.removed");
    let out = rt.run(&system, "effect Steve clear");
    assert_eq!(first(&out).message, "commands.effect.success.removed.all");
    let out = rt.run(&system, "effect Steve clear");
    assert_eq!(first(&out).message, "commands.effect.failure.notActive.all");
}

#[test]
fn console_ops_a_player_who_is_not_online() {
    let (system, mut rt) = setup();
    let out = rt.run(&system, "op \"Absent Player\"");
    assert_eq!(first(&out).message, "commands.op.success", "{out:?}");
    assert!(rt
        .ops
        .iter()
        .any(|o| o.eq_ignore_ascii_case("Absent Player")));
    let out = rt.run(&system, "op \"Absent Player\"");
    assert_eq!(first(&out).message, "commands.op.failed");
    let out = rt.run(&system, "deop \"Absent Player\"");
    assert_eq!(first(&out).message, "commands.deop.success");
}

#[test]
fn replaceitem_fills_a_container_slot() {
    let (system, mut rt) = setup();
    // Relevés BDS (suites cb et blocknames) : `noContainer` avec la position écrite `Pos(x,y,z)`.
    let out = rt.run(&system, "replaceitem block 2 70 2 slot.container 0 diamond");
    assert_eq!(first(&out).message, "commands.replaceitem.noContainer");
    assert_eq!(first(&out).params, ["Pos(2,70,2)"]);
    rt.blocks.insert([2, 70, 2], block("minecraft:chest"));
    let out = rt.run(
        &system,
        "replaceitem block 2 70 2 slot.container 4 diamond 3",
    );
    assert_eq!(
        first(&out).message,
        "commands.replaceitem.success",
        "{out:?}"
    );
    assert_eq!(rt.containers[&[2, 70, 2]][4].count, 3);
    let out = rt.run(
        &system,
        "replaceitem block 2 70 2 slot.container 4 keep stone",
    );
    assert_eq!(first(&out).message, "commands.replaceitem.failed");
    assert_eq!(first(&out).params, ["none", "4", "1", "Stone"]);
    let out = rt.run(&system, "replaceitem block 2 70 2 slot.container 27 stone");
    assert_eq!(first(&out).message, "commands.replaceitem.badSlotNumber");
    assert_eq!(first(&out).params, ["27", "0", "26"]);
}

#[test]
fn replaceitem_equips_a_mob() {
    let (system, mut rt) = setup();
    rt.run(&system, "summon zombie 4 64 4");
    // Relevé BDS 1.26.66.1 (harnais `equipement-des-mobs`), dans l'ordre de ces lignes.
    let lines = [
        "replaceitem entity @e[type=zombie] slot.armor.head 0 iron_helmet",
        "replaceitem entity @e[type=zombie] slot.weapon.mainhand 0 iron_sword",
        "replaceitem entity @e[type=zombie] slot.armor.head 0 keep diamond_helmet",
        "replaceitem entity @e[type=zombie] slot.armor.head 3 iron_helmet",
        "replaceitem entity @e[type=zombie] slot.hotbar 0 stone",
        "replaceitem entity @e[type=zombie] slot.armor.body 0 iron_horse_armor",
        "replaceitem entity @e[type=zombie] slot.weapon.mainhand 0 air",
    ];
    let answers: Vec<String> = lines
        .iter()
        .map(|line| first(&rt.run(&system, line)).message.clone())
        .collect();
    assert_eq!(
        answers,
        [
            "commands.replaceitem.success.entity",
            "commands.replaceitem.success.entity",
            "commands.replaceitem.failed",
            "commands.replaceitem.success.entity",
            "commands.generic.exception",
            "commands.replaceitem.success.entity",
            "commands.replaceitem.success.entity",
        ]
    );
    let out = rt.run(
        &system,
        "replaceitem entity @e[type=zombie] slot.weapon.offhand 0 shield",
    );
    assert_eq!(
        first(&out).params,
        ["slot.weapon.offhand", "0", "Zombie", "1", "Shield"]
    );
    let equipment = &rt.mobs[0].equipment;
    let name = |item: &Option<ItemStack>| {
        item.as_ref()
            .and_then(|s| crate::item_registry::item_name_by_id(s.id))
            .map(str::to_string)
    };
    assert_eq!(
        name(&equipment.armor[0]).as_deref(),
        Some("minecraft:iron_helmet")
    );
    assert_eq!(
        name(&equipment.body).as_deref(),
        Some("minecraft:iron_horse_armor")
    );
    assert_eq!(
        name(&equipment.offhand).as_deref(),
        Some("minecraft:shield")
    );
    assert!(equipment.mainhand.is_none());
}

#[test]
fn replaceitem_uses_vanilla_slots() {
    let (system, mut rt) = setup();
    // BDS : `commands.replaceitem.success.entity` [emplacement, indice, joueur, nombre, nom].
    let out = rt.run(
        &system,
        "replaceitem entity Steve slot.armor.head 0 diamond_helmet",
    );
    assert_eq!(
        first(&out).message,
        "commands.replaceitem.success.entity",
        "{out:?}"
    );
    assert_eq!(first(&out).params[0], "slot.armor.head");
    let out = rt.run(&system, "replaceitem entity Steve slot.hotbar 3 stone 5");
    assert_eq!(
        first(&out).message,
        "commands.replaceitem.success.entity",
        "{out:?}"
    );
    assert_eq!(rt.player("Steve").inventory[3].count, 5);
    // Emplacement hors de l'énumération vanilla, objet inconnu : erreurs de syntaxe, comme BDS.
    let out = rt.run(
        &system,
        "replaceitem entity Steve armor.head 0 diamond_helmet",
    );
    assert_eq!(first(&out).message, "commands.generic.syntax");
    let out = rt.run(&system, "replaceitem entity Steve slot.hotbar 0 notanitem");
    assert_eq!(first(&out).message, "commands.generic.syntax");
    assert!(rt.player("Steve").inventory[0].is_air());
}

#[test]
fn tag_add_list_remove_on_players_and_mobs() {
    let (system, mut rt) = setup();
    rt.run(&system, "summon pig 5 64 5");
    // BDS : une réussite pour toute la commande, `success.multiple` [tag, nombre].
    let out = rt.run(&system, "tag @e add hero");
    assert_eq!(first(&out).message, "commands.tag.add.success.multiple");
    assert_eq!(first(&out).params, vec!["hero", "3"]);
    assert!(rt.player("Steve").tags.contains("hero"));
    assert_eq!(rt.mobs[0].tags, vec!["hero"]);
    rt.run(&system, "tag Steve remove hero");
    assert!(!rt.player("Steve").tags.contains("hero"));
    let out = rt.run(&system, "tag @e[tag=hero] list");
    assert!(has(&out, "commands.tag.list.multiple.success"), "{out:?}");
    // `tag=!hero` : les joueurs sans le tag (Steve seul, Alex le garde).
    let out = rt.run(&system, "testfor @a[tag=!hero]");
    assert_eq!(out.success_count, 1, "{out:?}");
    assert_eq!(first(&out).params, vec!["Steve"]);
}

#[test]
fn teleport_centres_integer_coordinates() {
    // BDS : `/tp 10 64 -3` → `commands.tp.success.coordinates` [nom, 10.50, 64.00, -2.50].
    let (system, mut rt) = setup();
    let out = rt.run_by(&system, "Steve", "tp 10 64 -3");
    assert_eq!(first(&out).message, "commands.tp.success.coordinates");
    assert_eq!(first(&out).params, vec!["Steve", "10.50", "64.00", "-2.50"]);
    assert_eq!(rt.player("Steve").position, [10.5, 64.0, -2.5]);
    // Coordonnées relatives et locales depuis l'exécutant.
    rt.run_by(&system, "Steve", "tp ~1 ~ ~");
    assert_eq!(rt.player("Steve").position, [11.5, 64.0, -2.5]);
}

#[test]
fn summon_answers_like_bds_and_names_the_entity() {
    let (system, mut rt) = setup();
    let out = rt.run(
        &system,
        "summon cow 1 64 1 0 0 minecraft:entity_born Bessie",
    );
    assert_eq!(first(&out).message, "commands.summon.success", "{out:?}");
    assert!(first(&out).params.is_empty());
    assert_eq!(rt.mobs[0].name.as_deref(), Some("Bessie"));
    let out = rt.run(&system, "testfor @e[name=Bessie]");
    assert_eq!(out.success_count, 1);
}

// --- Monde ---

#[test]
fn selector_types_include_non_summonable_entities() {
    // BDS accepte `type=player` et `type=item` (absents de l'énumération `EntityType`, réservée à
    // `/summon`) et refuse un type inconnu.
    for line in [
        "kill @e[type=!player]",
        "testfor @e[c=2,type=!player]",
        "testfor @e[type=item]",
        "testfor @e[type=minecraft:xp_orb]",
    ] {
        assert!(super::engine::parse_vanilla(line).is_ok(), "{line}");
    }
    assert!(super::engine::parse_vanilla("testfor @e[type=notamob]").is_err());
}

#[test]
fn has_property_refuses_unknown_names_like_bds() {
    // Relevés BDS (suite probe2) : le morceau fautif est le nom inconnu, ou `}` pour `{}`.
    let (system, mut rt) = setup();
    for (line, expected) in [
        (
            "testfor @a[has_property={property=foo}]",
            ["{property=", "foo", "}]"],
        ),
        (
            "testfor @a[has_property={property=!minecraft:foo}]",
            ["property=!", "minecraft:foo", "}]"],
        ),
        (
            "testfor @a[has_property={minecraft:foo=1}]",
            ["property={", "minecraft:foo", "=1}]"],
        ),
        ("testfor @a[has_property={}]", ["property={", "}", "]"]),
    ] {
        let out = rt.run_by(&system, "Steve", line);
        assert_eq!(first(&out).message, "commands.generic.syntax", "{line}");
        assert_eq!(first(&out).params, expected, "{line}");
    }
    let out = rt.run_by(
        &system,
        "Steve",
        "testfor @a[has_property={property=minecraft:climate_variant}]",
    );
    assert_eq!(first(&out).message, "commands.generic.noTargetMatch");
}

#[test]
fn player_arguments_refuse_selectors_that_exclude_players() {
    // Relevé sur BDS : `targetNotPlayer` même quand aucune entité ne correspond.
    let (system, mut rt) = setup();
    for line in [
        "give @e[type=wolf] stone",
        "playsound random.orb @e[type=wolf]",
        "tell @e[type=wolf] hi",
        "kick @e[type=wolf]",
        "give @e[c=1,type=!player] stone",
    ] {
        let out = rt.run_by(&system, "Steve", line);
        assert_eq!(
            first(&out).message,
            "commands.generic.targetNotPlayer",
            "{line}"
        );
    }
    let out = rt.run_by(&system, "Steve", "title @s title");
    assert_eq!(first(&out).message, "commands.generic.invalidMessage");
}

#[test]
fn setblock_places_what_bds_places() {
    use crate::world::block_state_lookup::resolve;
    let (system, mut rt) = setup();
    // Relevés BDS (suite blocknames) : état par défaut de BDS, anciens noms.
    for (written, placed) in [
        ("chest", "chest[minecraft:cardinal_direction=north]"),
        (
            "small_amethyst_bud",
            "small_amethyst_bud[minecraft:block_face=up]",
        ),
        ("shulker_box", "white_shulker_box"),
        (
            "stone_block_slab",
            "smooth_stone_slab[minecraft:vertical_half=bottom]",
        ),
        ("log", "oak_log[pillar_axis=y]"),
    ] {
        let out = rt.run(&system, &format!("setblock 5 70 5 {written}"));
        assert_eq!(
            first(&out).message,
            "commands.setblock.success",
            "{written}"
        );
        assert_eq!(
            rt.blocks[&[5, 70, 5]],
            resolve(placed).unwrap(),
            "{written}"
        );
        rt.run(&system, "setblock 5 70 5 air");
    }
    // Un état écrit l'emporte sur l'état par défaut.
    let out = rt.run(
        &system,
        "setblock 5 70 5 chest [\"minecraft:cardinal_direction\"=\"east\"]",
    );
    assert_eq!(first(&out).message, "commands.setblock.success", "{out:?}");
    assert_eq!(
        rt.blocks[&[5, 70, 5]],
        resolve("chest[minecraft:cardinal_direction=east]").unwrap()
    );
}

/// Lit relevé sur BDS 1.26.66.1 (`bds_bedcmd` 1 à 5) : tête au bloc visé, pied derrière ; refusé sur un lit,
/// sauf en `destroy` ; `/fill` compte les cibles et s'arrête à la première qui porte déjà un lit.
#[test]
fn bed_commands_place_both_halves_like_bds() {
    use crate::world::block_state_lookup::resolve;
    let bed = |direction: i32, head: bool| {
        resolve(&format!(
            "bed[direction={direction},head_piece_bit={head},occupied_bit=false]"
        ))
        .unwrap()
    };
    let (system, mut rt) = setup();
    let out = rt.run(
        &system,
        r#"setblock 12 70 6 bed ["direction"=3,"head_piece_bit"=false]"#,
    );
    assert_eq!(first(&out).message, "commands.setblock.success", "{out:?}");
    assert_eq!(rt.world_block_at(12, 70, 6), bed(3, true));
    assert_eq!(rt.world_block_at(11, 70, 6), bed(3, false));
    // Sur la tête, le pied ou en `keep` : refusé, avec deux messages différents.
    let out = rt.run(&system, r#"setblock 11 70 6 bed ["direction"=1]"#);
    assert_eq!(first(&out).message, "commands.setblock.failed");
    let out = rt.run(&system, "setblock 12 70 6 bed [] keep");
    assert_eq!(first(&out).message, "commands.setblock.noChange");
    // `destroy` casse le lit (les deux moitiés) puis pose le nouveau.
    let out = rt.run(&system, r#"setblock 12 70 6 bed ["direction"=0] destroy"#);
    assert_eq!(first(&out).message, "commands.setblock.success");
    assert_eq!(rt.world_block_at(12, 70, 6), bed(0, true));
    assert_eq!(rt.world_block_at(12, 70, 5), bed(0, false));
    assert_eq!(rt.world_block_at(11, 70, 6), block("minecraft:air"));
    // Pierre sur la tête : le pied part aussi.
    rt.run(&system, "setblock 12 70 6 stone");
    assert_eq!(rt.world_block_at(12, 70, 5), block("minecraft:air"));

    let out = rt.run(&system, r#"fill 44 70 6 46 70 6 bed ["direction"=0]"#);
    assert_eq!(first(&out).params, vec!["3"], "{out:?}");
    assert_eq!(rt.world_block_at(45, 70, 5), bed(0, false));
    // Vers l'ouest, le premier pied tombe sur la deuxième cible : BDS s'arrête là et garde le premier lit.
    let out = rt.run(&system, r#"fill 0 70 10 2 70 10 bed ["direction"=1]"#);
    assert_eq!(first(&out).message, "commands.fill.unfillable", "{out:?}");
    assert_eq!(first(&out).params[1], "1, 70, 10");
    assert_eq!(rt.world_block_at(0, 70, 10), bed(1, true));
    assert_eq!(rt.world_block_at(1, 70, 10), bed(1, false));
    assert_eq!(rt.world_block_at(2, 70, 10), block("minecraft:air"));
}

#[test]
fn setblock_reports_no_change_like_bds() {
    let (system, mut rt) = setup();
    let out = rt.run(&system, "setblock 0 64 0 stone");
    assert_eq!(first(&out).message, "commands.setblock.success");
    assert_eq!(rt.world_block_at(0, 64, 0), block("minecraft:stone"));
    let out = rt.run(&system, "setblock 0 64 0 stone");
    assert_eq!(first(&out).message, "commands.setblock.noChange");
    let out = rt.run(&system, "setblock 0 64 0 dirt keep");
    assert_eq!(first(&out).message, "commands.setblock.noChange");
    // Hors du monde : `noChange` chez BDS aussi.
    let out = rt.run(&system, "setblock 0 400 0 stone");
    assert_eq!(first(&out).message, "commands.setblock.noChange");
}

#[test]
fn setblock_reports_state_errors_like_bds() {
    let (system, mut rt) = setup();
    let out = rt.run(&system, r#"setblock 0 64 0 wheat ["growth"=99]"#);
    assert_eq!(
        first(&out).message,
        "commands.blockstate.valueError",
        "{out:?}"
    );
    let out = rt.run(&system, r#"setblock 0 64 0 wheat ["nope"=1]"#);
    assert_eq!(
        first(&out).message,
        "commands.blockstate.stateError",
        "{out:?}"
    );
}

#[test]
fn fill_counts_blocks_and_limits_volume() {
    let (system, mut rt) = setup();
    // BDS compte les blocs changés : 26 pour une coque 3×3×3 autour d'un intérieur déjà vide.
    let out = rt.run(&system, "fill 0 64 0 2 66 2 stone hollow");
    assert_eq!(first(&out).message, "commands.fill.success");
    assert_eq!(first(&out).params, vec!["26"]);
    assert_eq!(rt.world_block_at(1, 65, 1), block("minecraft:air"));
    assert_eq!(rt.world_block_at(0, 64, 0), block("minecraft:stone"));
    // Rien ne change : BDS répond `commands.fill.success` [0] en erreur.
    let out = rt.run(&system, "fill 0 64 0 0 64 0 stone");
    assert_eq!(first(&out).message, "commands.fill.success");
    assert!(!first(&out).success);
    let out = rt.run(&system, "fill 0 0 0 100 10 100 stone");
    assert_eq!(first(&out).message, "commands.fill.tooManyBlocks");
    assert_eq!(first(&out).params[1], "32768");
    // `destroy` (relevés BDS, suite probe2) : chaque bloc posé qui n'est pas de l'air compte,
    // changé ou non ; `/setblock … destroy` réussit toujours.
    for (line, count) in [
        ("fill 3 64 3 4 65 4 stone destroy", "8"),
        ("fill 3 64 3 4 65 4 stone destroy", "8"),
        ("fill 3 64 3 4 65 4 air destroy", "0"),
    ] {
        let out = rt.run(&system, line);
        assert_eq!(first(&out).params, vec![count], "{line}");
    }
    for line in ["setblock 3 64 3 air destroy", "setblock 3 64 3 air destroy"] {
        let out = rt.run(&system, line);
        assert_eq!(first(&out).message, "commands.setblock.success", "{line}");
    }
}

#[test]
fn clone_copies_and_refuses_overlap() {
    let (system, mut rt) = setup();
    rt.run(&system, "setblock 0 64 0 gold_block");
    let out = rt.run(&system, "clone 0 64 0 1 64 1 10 64 10");
    assert_eq!(first(&out).message, "commands.clone.success", "{out:?}");
    assert_eq!(rt.world_block_at(10, 64, 10), block("minecraft:gold_block"));
    let out = rt.run(&system, "clone 0 64 0 1 64 1 1 64 1");
    assert_eq!(first(&out).message, "commands.clone.noOverlap");
    let out = rt.run(&system, "clone 0 64 0 1 64 1 1 64 1 replace force");
    assert!(!out.has_error(), "{out:?}");
}

#[test]
fn testforblock_and_testforblocks() {
    let (system, mut rt) = setup();
    rt.run(&system, "setblock 0 64 0 glass");
    let out = rt.run(&system, "testforblock 0 64 0 glass");
    assert_eq!(out.success_count, 1, "{out:?}");
    let out = rt.run(&system, "testforblock 0 64 0 stone");
    assert_eq!(first(&out).message, "commands.testforblock.failed.tile");
    rt.run(&system, "setblock 5 64 0 glass");
    let out = rt.run(&system, "testforblocks 0 64 0 0 64 0 5 64 0");
    assert_eq!(first(&out).message, "commands.compare.success");
    rt.run(&system, "setblock 6 64 0 stone");
    let out = rt.run(&system, "testforblocks 0 64 0 1 64 0 5 64 0");
    assert_eq!(first(&out).message, "commands.compare.failed");
}

#[test]
fn time_and_daylock_follow_bds() {
    let (system, mut rt) = setup();
    let out = rt.run(&system, "time set 1000");
    assert_eq!(out.success_count, 1, "{out:?}");
    assert_eq!(rt.world_state.day_time(), 1000);
    // Relevés BDS (suite probe) : sans occurrence, prochain repère à partir de l'heure actuelle.
    for (start, marker, expected) in [
        ("1000", "day", "1000"),
        ("1001", "day", "25000"),
        ("25001", "day", "49000"),
        ("30000", "night", "37000"),
        ("30000", "sunset", "36000"),
        ("100000", "day", "121000"),
    ] {
        rt.run(&system, &format!("time set {start}"));
        let out = rt.run(&system, &format!("time set {marker}"));
        assert_eq!(first(&out).params[1], expected, "{start} {marker}");
    }
    rt.run(&system, "time set 1000");
    // BDS : aucune ligne de réponse, une notification au joueur et la règle doDayLightCycle.
    let out = rt.run_by(&system, "Steve", "daylock true");
    assert!(out.lines.is_empty(), "{out:?}");
    assert_eq!(out.success_count, 1);
    assert_eq!(rt.sent(packet_id::TEXT).len(), 1);
    assert_eq!(
        rt.gamerule_get("doDayLightCycle"),
        Some(crate::game_rules::GameRuleValue::Bool(false))
    );
}

#[test]
fn gamerule_set_and_query() {
    let (system, mut rt) = setup();
    let out = rt.run(&system, "gamerule keepinventory true");
    assert_eq!(first(&out).message, "commands.gamerule.success", "{out:?}");
    let out = rt.run(&system, "gamerule keepinventory");
    assert_eq!(first(&out).message, "keepinventory = true");
    // Relevés BDS (suite ca) : le nom revient tel qu'il est écrit, `playerWaypoints` par son nom.
    let out = rt.run(&system, "gamerule keepInventory false");
    assert_eq!(first(&out).params, vec!["keepInventory", "false"]);
    let out = rt.run(&system, "gamerule");
    assert!(
        first(&out).message.contains("playerWaypoints = everyone"),
        "{out:?}"
    );
}

#[test]
fn structure_round_trip_in_memory() {
    let (system, mut rt) = setup();
    rt.run(&system, "setblock 0 64 0 diamond_block");
    let out = rt.run(&system, "structure save s1 0 64 0 1 65 1 memory");
    assert_eq!(
        first(&out).message,
        "commands.structure.save.success",
        "{out:?}"
    );
    assert_eq!(first(&out).params, vec!["mystructure:s1"]);
    let out = rt.run(&system, "structure load s1 20 64 20");
    assert_eq!(
        first(&out).message,
        "commands.structure.load.success",
        "{out:?}"
    );
    assert_eq!(first(&out).params, vec!["s1"]);
    assert_eq!(
        rt.world_block_at(20, 64, 20),
        block("minecraft:diamond_block")
    );
    let out = rt.run(&system, "structure load nope 0 64 0");
    assert_eq!(first(&out).message, "commands.structure.notFound");
    assert_eq!(first(&out).params, vec!["mystructure:nope"]);
    let out = rt.run(&system, "structure delete s1");
    assert_eq!(first(&out).message, "commands.structure.delete.success");
}

// --- Scores ---

#[test]
fn scoreboard_players_and_selectors() {
    let (system, mut rt) = setup();
    rt.run(&system, "scoreboard objectives add kills dummy");
    let out = rt.run(&system, "scoreboard players set Steve kills 5");
    assert_eq!(out.success_count, 1, "{out:?}");
    rt.run(&system, "scoreboard players add @a kills 1");
    let out = rt.run(&system, "testfor @a[scores={kills=6}]");
    assert_eq!(out.success_count, 1, "{out:?}");
    let out = rt.run(&system, "testfor @a[scores={kills=1..}]");
    assert_eq!(out.success_count, 2, "{out:?}");
}

// --- /execute ---

#[test]
fn execute_as_at_runs_per_entity() {
    let (system, mut rt) = setup();
    rt.run(&system, "summon pig 0 64 5");
    rt.run(&system, "summon pig 0 64 9");
    let out = rt.run(
        &system,
        "execute as @e[type=pig] at @s run setblock ~ ~-1 ~ stone",
    );
    assert_eq!(out.success_count, 2, "{out:?}");
    assert_eq!(rt.world_block_at(0, 63, 5), block("minecraft:stone"));
    assert_eq!(rt.world_block_at(0, 63, 9), block("minecraft:stone"));
}

#[test]
fn execute_if_score_compares_with_a_fake_player() {
    // Relevé sur BDS (suite cd) : `two` n'est pas connecté, c'est un faux joueur.
    let (system, mut rt) = setup();
    rt.run(&system, "scoreboard objectives add s dummy");
    rt.run_by(&system, "Steve", "scoreboard players set @s s 5");
    rt.run(&system, "scoreboard players set two s 2");
    let out = rt.run_by(&system, "Steve", "execute if score @s s > two s");
    assert_eq!(
        first(&out).message,
        "commands.execute.trueCondition",
        "{out:?}"
    );
    let out = rt.run_by(&system, "Steve", "execute if score two s = @s s");
    assert_eq!(first(&out).message, "commands.execute.falseCondition");
}

#[test]
fn initiator_matches_nobody_outside_a_dialogue() {
    let (system, mut rt) = setup();
    let out = rt.run_by(&system, "Steve", "testfor @initiator");
    assert_eq!(first(&out).message, "commands.generic.noTargetMatch");
}

#[test]
fn execute_facing_centres_integer_coordinates() {
    // Relevé BDS (suite probe2) : `facing 10 200 0` vise le centre du bloc.
    let (system, mut rt) = setup();
    rt.run_by(&system, "Steve", "tp @s 0.5 64 0.5 0 0");
    let out = rt.run_by(&system, "Steve", "execute facing 10 64 0 run tp @s ^ ^ ^1");
    assert_eq!(
        first(&out).params,
        vec!["Steve", "1.50", "64.00", "0.50"],
        "{out:?}"
    );
}

#[test]
fn execute_conditions_answer_like_bds() {
    let (system, mut rt) = setup();
    rt.run(&system, "setblock 0 64 0 stone");
    let out = rt.run(&system, "execute if block 0 64 0 stone");
    assert_eq!(first(&out).message, "commands.execute.trueCondition");
    let out = rt.run(&system, "execute unless block 0 64 0 stone");
    assert_eq!(first(&out).message, "commands.execute.falseCondition");
    assert_eq!(first(&out).params, vec!["unless", "block"]);
    let out = rt.run(&system, "execute if blocks 0 64 0 0 64 0 0 64 0 all");
    assert_eq!(
        first(&out).message,
        "commands.execute.trueConditionWithCount"
    );
    assert_eq!(first(&out).params, vec!["1"]);
    let out = rt.run(&system, "execute if entity @a[name=Steve] run say hi");
    assert_eq!(out.success_count, 1, "{out:?}");
    let out = rt.run(&system, "execute as @e[type=wolf] run say hi");
    assert_eq!(first(&out).message, "commands.generic.noTargetMatch");
}

#[test]
fn execute_reports_failed_subcommands() {
    // BDS : une sous-commande en échec ajoute `commands.execute.failed` [commande, exécutant].
    let (system, mut rt) = setup();
    let out = rt.run(&system, "execute as Steve run testforblock 0 64 0 stone");
    assert!(has(&out, "commands.execute.failed"), "{out:?}");
    let failed = out
        .lines
        .iter()
        .find(|l| l.message == "commands.execute.failed")
        .unwrap();
    assert_eq!(failed.params, vec!["testforblock", "Steve"]);
}

#[test]
fn execute_positioned_align_and_facing() {
    let (system, mut rt) = setup();
    let out = rt.run(
        &system,
        "execute positioned 3.7 64.2 -1.5 align xyz run setblock ~ ~ ~ stone",
    );
    assert_eq!(out.success_count, 1, "{out:?}");
    assert_eq!(rt.world_block_at(3, 64, -2), block("minecraft:stone"));
    let out = rt.run(
        &system,
        "execute as Steve facing 0 64 10 run tp @s ~ ~ ~ ~ ~",
    );
    assert_eq!(out.success_count, 1, "{out:?}");
    assert!(
        rt.player("Steve").rotation[0].abs() < 0.01,
        "lacet vers +z : 0°"
    );
}

// --- Fonctions ---

#[test]
fn function_schedule_and_tick() {
    let (system, mut rt) = setup();
    rt.command_state.functions.insert(
        "build/floor".into(),
        state::McFunction {
            lines: vec![
                "setblock 0 64 0 stone".into(),
                "setblock 1 64 0 stone".into(),
            ],
            source: Default::default(),
        },
    );
    let out = rt.run(&system, "function build/floor");
    assert_eq!(first(&out).message, "commands.function.success");
    assert_eq!(first(&out).params, vec!["2"]);
    let out = rt.run(&system, "function nofunction");
    assert_eq!(
        first(&out).message,
        "commands.function.functionNameNotFound"
    );

    rt.run(&system, "fill 0 64 0 1 64 0 air");
    let out = rt.run(&system, "schedule delay add build/floor 2t");
    assert_eq!(
        first(&out).message,
        "commands.schedule.delay.functionQueued",
        "{out:?}"
    );
    for _ in 0..2 {
        rt.command_state.game_tick += 1;
        vanilla::run_tick_functions(&system, &mut rt);
    }
    assert_eq!(rt.world_block_at(1, 64, 0), block("minecraft:stone"));
    assert!(rt.command_state.scheduled.is_empty());
}

#[test]
fn tickingarea_add_list_remove() {
    let (system, mut rt) = setup();
    let out = rt.run(&system, "tickingarea add 0 0 0 16 0 16 ta1");
    assert_eq!(
        keys(&out),
        vec![
            "commands.tickingarea-add-bounds.success",
            "commands.tickingarea.inuse"
        ]
    );
    assert_eq!(out.lines[0].params, vec!["0, 0, 0", "31, 0, 31"]);
    assert_eq!(out.lines[1].params, vec!["1", "10"]);
    let out = rt.run(&system, "tickingarea remove ta1");
    assert_eq!(first(&out).message, "commands.tickingarea-remove.success");
    let out = rt.run(&system, "tickingarea remove_all");
    assert_eq!(
        first(&out).message,
        "commands.tickingarea.noneExist.currentDimension"
    );
}

#[test]
fn scriptevent_checks_the_namespace() {
    let (system, mut rt) = setup();
    let out = rt.run(&system, "scriptevent my:event hello");
    assert_eq!(first(&out).message, "Script event %%s has been sent");
    let out = rt.run(&system, "scriptevent bad hello");
    assert_eq!(first(&out).message, "commands.scriptevent.invalidNamespace");
}

// --- Présentation ---

#[test]
fn camera_and_shake_send_their_packets() {
    let (system, mut rt) = setup();
    // BDS 1.26.70.3 sends the spline name whatever the camera (`camera/erreurs` case of the bench).
    let out = rt.run_by(&system, "Steve", "camera @s play_spline nope");
    assert_eq!(first(&out).message, "commands.camera.success");
    assert_eq!(rt.sent(packet_id::CAMERA_INSTRUCTION).len(), 1);
    let out = rt.run_by(
        &system,
        "Steve",
        "camera @s set minecraft:free pos ~ ~5 ~ rot 10 20",
    );
    assert_eq!(first(&out).message, "commands.camera.success", "{out:?}");
    assert_eq!(rt.sent(packet_id::CAMERA_INSTRUCTION).len(), 2);
    let out = rt.run_by(&system, "Steve", "camera @s fade time 20 0 0");
    assert_eq!(first(&out).message, "commands.camera.invalid.time");
    let out = rt.run_by(&system, "Steve", "camerashake add @s 0.5 2 rotational");
    assert_eq!(first(&out).message, "commands.screenshake.success");
    // Mêmes octets que le paquet de BDS : intensité 0,5, 2 s, rotationnel, ajout.
    let shake = rt.sent(packet_id::CAMERA_SHAKE)[0].to_vec();
    assert_eq!(
        shake,
        mc_rs_proto::packets::presentation::encode_camera_shake(0.5, 2.0, 1, 0)
    );
}

#[test]
fn packstack_lists_packs_like_bds() {
    let (system, mut rt) = setup();
    // BDS : « No packs found » quand la pile est vide, une réussite.
    let out = rt.run_by(&system, "Steve", "packstack client");
    assert_eq!(first(&out).message, "No packs found");
    assert_eq!(out.success_count, 1);
    rt.command_state.resource_packs = vec![
        state::PackSummary {
            name: "Pack A".into(),
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            version: "1.0.0".into(),
        },
        state::PackSummary {
            name: "Pack B".into(),
            uuid: "66666666-2222-3333-4444-555555555555".into(),
            version: "0.0.1".into(),
        },
    ];
    let out = rt.run_by(&system, "Steve", "packstack client");
    assert_eq!(keys(&out), vec!["Pack A (1.0.0)\n", "Pack B (0.0.1)\n"]);
    assert_eq!(out.success_count, 2);
    let out = rt.run_by(&system, "Steve", "packstack client verbose");
    assert!(first(&out)
        .message
        .starts_with("Pack Name: Pack A\n  UUID: 11111111-2222-3333-4444-555555555555\n"));
}

#[test]
fn fog_push_pop_remove() {
    let (system, mut rt) = setup();
    let out = rt.run_by(&system, "Steve", "fog @s push minecraft:fog_hell myfog");
    assert_eq!(first(&out).message, "commands.fog.success.push");
    assert_eq!(first(&out).params, vec!["Steve", "myfog"]);
    let out = rt.run_by(&system, "Steve", "fog @s pop myfog");
    assert_eq!(first(&out).message, "commands.fog.success.pop");
    let out = rt.run_by(&system, "Steve", "fog @s remove nofog");
    assert_eq!(first(&out).message, "commands.fog.invalidUserId");
    let out = rt.run_by(&system, "Steve", "fog @s push minecraft:nope x");
    assert_eq!(first(&out).message, "commands.fog.invalidFogId");
}

#[test]
fn playsound_stopsound_music() {
    let (system, mut rt) = setup();
    let out = rt.run_by(&system, "Steve", "playsound random.orb @s");
    assert_eq!(first(&out).message, "commands.playsound.success.single");
    assert_eq!(first(&out).params, vec!["random.orb", "Steve"]);
    let out = rt.run_by(&system, "Steve", "playsound random.orb @e[type=pig]");
    assert!(out.has_error());
    let out = rt.run_by(&system, "Steve", "stopsound @s random.orb");
    assert_eq!(first(&out).message, "commands.stopsound.success");
    let out = rt.run(&system, "music volume 0.5");
    assert_eq!(first(&out).message, "commands.music.success.volumeAction");
    assert_eq!(first(&out).params, vec!["0.50"]);
    assert_eq!(rt.sent(packet_id::LEVEL_EVENT_GENERIC).len(), 1);
}

#[test]
fn hud_hide_sends_all_elements_in_bds_order() {
    let (system, mut rt) = setup();
    let out = rt.run_by(&system, "Steve", "hud @s hide");
    assert_eq!(first(&out).message, "commands.hud.success");
    let packet = rt.sent(packet_id::SET_HUD)[0].to_vec();
    assert_eq!(
        packet,
        mc_rs_proto::packets::presentation::encode_set_hud(
            &[1, 4, 5, 0, 2, 3, 6, 7, 8, 9, 10, 11, 12],
            0
        )
    );
}

// --- Serveur ---

#[test]
fn allowlist_and_permission_from_the_console() {
    let (system, mut rt) = setup();
    let out = rt.run(&system, "allowlist add Steve");
    assert_eq!(first(&out).message, "commands.allowlist.add.success");
    let out = rt.run(&system, "whitelist add Steve");
    assert_eq!(first(&out).message, "commands.allowlist.add.failed");
    // Le nom est retrouvé sans tenir compte de la casse, comme le garde le serveur.
    let out = rt.run(&system, "allowlist remove STEVE");
    assert_eq!(first(&out).message, "commands.allowlist.remove.success");
    let out = rt.run(&system, "permission set Alex operator");
    assert_eq!(first(&out).message, "commands.permissions.set.success");
    assert!(rt.ops.contains("alex"));
    let out = rt.run(&system, "stop");
    assert_eq!(first(&out).message, "commands.stop.start");
    assert!(rt.should_stop);
}

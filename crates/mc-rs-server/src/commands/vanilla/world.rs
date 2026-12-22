//! Monde : heure, météo, cycle du jour, difficulté, règles de jeu, point d'apparition, `/locate`,
//! événements de mobs.

use mc_rs_command::{ArgValue, ParsedCommand};
use mc_rs_proto::packets::packet_id;

use super::give::count_in_range;
use super::{notify, Env};
use crate::commands::context::CommandCx;
use crate::game_rules::GameRuleValue;
use crate::world::tick::{encode_level_event, LEVEL_EVENT_STOP_THUNDER};
use crate::world_clock::{qualified_name, OVERWORLD_CLOCK};

const DAY_TICKS: i32 = 24_000;

/// What BDS 1.26.70.3 takes off a clock time that `/time add` pushes past `i32::MAX` (89 478 days minus one
/// tick): 2 147 483 647 + 1 gives 11 649, 2 147 400 000 + 2 147 483 647 gives 2 147 411 648 (suite
/// `commandes-time`).
const ADD_WRAP: i64 = 2_147_471_999;

/// Clock time after `/time add`, or `None` when it would fall below 0 (BDS refuses the command).
pub fn added_time(now: i32, amount: i32) -> Option<i32> {
    let sum = i64::from(now) + i64::from(amount);
    if sum < 0 {
        return None;
    }
    let sum = if sum > i64::from(i32::MAX) {
        sum - ADD_WRAP
    } else {
        sum
    };
    Some(sum.min(i64::from(i32::MAX)) as i32)
}

/// Heure absolue d'un repère, relevée sur BDS (suite probe2) : `stay` le place dans le jour courant,
/// `next` (et l'absence d'occurrence) au premier passage à partir de l'heure actuelle, `previous`
/// au dernier passage jusqu'à l'heure actuelle ; l'heure actuelle compte dans les deux cas
/// (1000 puis `day next` donne 1000, 1001 puis `day next` donne 25000).
pub fn marker_time(now: i32, marker: i32, occurrence: &str) -> i32 {
    let day_start = now.div_euclid(DAY_TICKS) * DAY_TICKS;
    let same_day = day_start + marker;
    match occurrence {
        "stay" => same_day,
        "previous" if same_day > now => same_day - DAY_TICKS,
        "previous" => same_day,
        _ if same_day < now => same_day + DAY_TICKS,
        _ => same_day,
    }
}

fn set_time(env: &mut Env<'_>, time: i32) {
    let paused = env.rt.world_state().time_paused;
    env.rt.set_clock(time, paused);
}

fn set_paused(env: &mut Env<'_>, paused: bool) {
    let now = env.rt.current_time();
    env.rt.set_clock(now, paused);
}

/// `/time add|set|query|pause|resume`, `/time of <horloge> …`.
pub fn time(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let clock = match parsed.text("clockName") {
        Some(typed) if qualified_name(typed) != OVERWORLD_CLOCK => {
            cx.out
                .error("commands.time.clock.failed", vec![typed.to_string()]);
            return;
        }
        _ => OVERWORLD_CLOCK.to_string(),
    };
    let now = env.rt.current_time();
    match parsed.text("mode").unwrap_or_default() {
        "add" => {
            let amount = parsed.int("amount").unwrap_or(0);
            let Some(new) = added_time(now, amount) else {
                cx.out.error(
                    "commands.time.clock.num.tooSmall",
                    vec![now.saturating_neg().to_string()],
                );
                return;
            };
            set_time(env, new);
            cx.out.success(
                "commands.time.clock.added",
                vec![amount.to_string(), clock, new.to_string()],
            );
        }
        "set" => {
            let new = if let Some(amount) = parsed.int("amount") {
                if amount < 0 {
                    cx.out
                        .error("commands.time.clock.num.tooSmall", vec!["0".to_string()]);
                    return;
                }
                amount
            } else {
                let name = parsed
                    .text("timeMarkerName")
                    .unwrap_or_default()
                    .to_string();
                let Some(marker) = crate::world_clock::marker_time(&name) else {
                    cx.out
                        .error("commands.time.clock.timemarker.failed", vec![name, clock]);
                    return;
                };
                let occurrence = parsed.enum_value("timeMarkerOccurrence").unwrap_or("");
                let new = marker_time(now, marker, occurrence);
                if new < 0 {
                    cx.out.error(
                        "commands.time.clock.timemarker.previous.failed",
                        vec![name, clock],
                    );
                    return;
                }
                new
            };
            set_time(env, new);
            cx.out
                .success("commands.time.clock.set", vec![clock, new.to_string()]);
        }
        "query" => {
            let what = parsed
                .text("time")
                .or_else(|| parsed.text("clockQuery"))
                .unwrap_or("time");
            match what {
                "daytime" => cx.out.success(
                    "commands.time.query.daytime",
                    vec![now.rem_euclid(DAY_TICKS).to_string()],
                ),
                "gametime" => cx.out.success(
                    "commands.time.query.gametime",
                    vec![env.rt.game_tick().to_string()],
                ),
                "day" => cx.out.success(
                    "commands.time.query.day",
                    vec![now.div_euclid(DAY_TICKS).to_string()],
                ),
                _ => cx.out.success(
                    "commands.time.clock.query.time",
                    vec![clock, now.to_string()],
                ),
            }
        }
        "pause" => {
            set_paused(env, true);
            cx.out
                .success("commands.time.clock.paused", vec![clock, now.to_string()]);
        }
        "resume" => {
            set_paused(env, false);
            cx.out
                .success("commands.time.clock.resumed", vec![clock, now.to_string()]);
        }
        _ => return,
    }
    cx.out.count(1);
}

// --- Météo ---

/// Passe à la météo voulue ; `set_weather` diffuse les LevelEvent de début et de fin de pluie et
/// d'orage relevés sur BDS (`WorldState::set_weather`).
fn apply_weather(env: &mut Env<'_>, rain: bool, thunder: bool, duration_ticks: Option<i32>) {
    env.rt.set_weather(rain, thunder);
    if let Some(ticks) = duration_ticks.filter(|t| *t > 0) {
        // `weather_duration` est compté en ticks du serveur (5 par tick de jeu).
        env.rt.world_state().weather_duration = ticks.saturating_mul(5);
    }
}

/// Longest duration `/weather` takes, in ticks (BDS 1.26.70.3, suite `commandes-weather`).
const MAX_WEATHER_TICKS: i32 = 1_000_000;

/// `/weather clear|rain|thunder [durée]`, `/weather query`.
pub fn weather(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    if parsed.has("query") {
        let state = env.rt.world_state();
        // BDS reads the current intensity: a storm that fades still answers `thunder`.
        let current = if state.lightning_level > 0.0 {
            "thunder"
        } else if state.rain_level > 0.0 {
            "rain"
        } else {
            "clear"
        };
        cx.out.success(
            "commands.weather.query",
            vec![format!("%commands.weather.query.{current}")],
        );
        cx.out.count(1);
        return;
    }
    let kind = parsed.text("type").unwrap_or_default().to_string();
    // BDS takes 0 as no duration, though its error for a negative number gives 1 as the minimum.
    let duration = parsed.int("duration").filter(|ticks| *ticks != 0);
    if duration.is_some_and(|ticks| !count_in_range(cx, ticks, 1, MAX_WEATHER_TICKS)) {
        return;
    }
    match kind.as_str() {
        "clear" => apply_weather(env, false, false, duration),
        "rain" => apply_weather(env, true, false, duration),
        "thunder" => apply_weather(env, true, true, duration),
        _ => return,
    }
    cx.out
        .success(format!("commands.weather.{kind}"), Vec::new());
    cx.out.count(1);
}

/// `/toggledownfall` : pluie (ou fin de pluie et d'orage, si de la pluie tombe encore).
pub fn toggledownfall(env: &mut Env<'_>, cx: &mut CommandCx, _parsed: &ParsedCommand) {
    let raining = {
        let state = env.rt.world_state();
        state.is_raining || state.rain_level > 0.0
    };
    let storm = env.rt.world_state().lightning_level > 0.0;
    env.rt.set_weather(!raining, false);
    if raining && !storm {
        // Unlike `/weather clear`, BDS 1.26.70.3 also stops the thunder of a plain rain.
        let payload = encode_level_event(LEVEL_EVENT_STOP_THUNDER, [0.0; 3], 0);
        env.rt.broadcast_packet(packet_id::LEVEL_EVENT, &payload);
    }
    cx.out.success("commands.downfall.success", Vec::new());
    cx.out.count(1);
}

/// `/daylock [true|false]` (`/alwaysday`) : règle `doDayLightCycle` ; BDS ne répond qu'au joueur, par
/// un message traduit.
pub fn daylock(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let lock = parsed.bool_enum("lock").unwrap_or(true);
    let cycle = !lock;
    if lock {
        // BDS 1.26.70.3 moves the clock to the next noon before stopping it (suite commandes-time: 6 066,
        // then `/daylock true`, gives 30 000).
        let now = env.rt.current_time();
        set_time(env, marker_time(now, 6_000, "next"));
    }
    if env.rt.gamerule_get("doDayLightCycle") != Some(GameRuleValue::Bool(cycle)) {
        let _ = env
            .rt
            .gamerule_set("doDayLightCycle", GameRuleValue::Bool(cycle));
    }
    let key = if lock {
        "commands.always.day.locked"
    } else {
        "commands.always.day.unlocked"
    };
    match cx.origin.executor_addr {
        Some(addr) => notify(env, addr, key, &[]),
        None => cx.out.success(key, Vec::new()),
    }
    cx.out.count(1);
}

// --- Difficulté, règles ---

/// Niveau de difficulté d'un argument (nom, initiale ou nombre) ; -1 s'il est inconnu.
pub fn difficulty_level(parsed: &ParsedCommand, name: &str) -> i32 {
    match parsed.get(name) {
        Some(ArgValue::Int(n)) => *n,
        _ => match parsed.text(name).unwrap_or_default() {
            "peaceful" | "p" => 0,
            "easy" | "e" => 1,
            "normal" | "n" => 2,
            "hard" | "h" => 3,
            _ => -1,
        },
    }
}

/// `/difficulty <nom|lettre|nombre>`.
pub fn difficulty(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let level = difficulty_level(parsed, "difficulty");
    let name = match level {
        0 => "PEACEFUL",
        1 => "EASY",
        2 => "NORMAL",
        3 => "HARD",
        _ => {
            cx.out.error("commands.difficulty.usage", Vec::new());
            return;
        }
    };
    if env.rt.current_difficulty() != level {
        env.rt.set_difficulty(level);
    }
    cx.out
        .success("commands.difficulty.success", vec![name.to_string()]);
    cx.out.count(1);
}

fn rule_text(rule: &str, value: &GameRuleValue) -> String {
    match value {
        // `playerWaypoints` est rangée en entier (StartGame de BDS) et s'affiche par son nom.
        GameRuleValue::Int(1) if rule.eq_ignore_ascii_case("playerwaypoints") => {
            "everyone".to_string()
        }
        GameRuleValue::Int(0) if rule.eq_ignore_ascii_case("playerwaypoints") => "off".to_string(),
        GameRuleValue::Bool(b) => b.to_string(),
        GameRuleValue::Int(i) => i.to_string(),
        GameRuleValue::Float(f) => f.to_string(),
    }
}

/// `/gamerule`, `/gamerule <règle>`, `/gamerule <règle> <valeur>`.
pub fn gamerule(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(rule) = parsed.text("rule").map(str::to_string) else {
        let listed = env
            .rt
            .gamerule_list()
            .iter()
            .map(|(name, value)| format!("{name} = {}", rule_text(name, value)))
            .collect::<Vec<_>>()
            .join(", ");
        cx.out.success(listed, Vec::new());
        cx.out.count(1);
        return;
    };
    // Le nom de la règle revient tel qu'il a été écrit (`keepInventory`), comme chez BDS.
    let written = parsed.written("rule").unwrap_or(&rule).to_string();
    let current = env.rt.gamerule_get(&rule);
    let value = match parsed.get("value") {
        None => {
            match current {
                Some(value) => {
                    cx.out.success(
                        format!("{written} = {}", rule_text(&rule, &value)),
                        Vec::new(),
                    );
                    cx.out.count(1);
                }
                None => cx.out.error("commands.gamerule.norule", vec![rule]),
            }
            return;
        }
        Some(ArgValue::Int(n)) => {
            // BDS 1.26.70.3 takes a negative number for the two other rules (suite `commandes-gamerule`).
            let floor = matches!(
                rule.to_ascii_lowercase().as_str(),
                "randomtickspeed" | "functioncommandlimit" | "spawnradius"
            );
            if floor && !count_in_range(cx, *n, 0, i32::MAX) {
                return;
            }
            GameRuleValue::Int(*n)
        }
        Some(_) => match parsed.text("value").unwrap_or_default() {
            "true" => GameRuleValue::Bool(true),
            "false" => GameRuleValue::Bool(false),
            // `playerwaypoints` : valeurs nommées, rangées en entier comme dans le StartGame de BDS.
            "everyone" => GameRuleValue::Int(1),
            "off" => GameRuleValue::Int(0),
            _ => {
                cx.out.error("commands.gamerule.type.invalid", vec![rule]);
                return;
            }
        },
    };
    let shown = match parsed.text("value") {
        Some(text) => text.to_string(),
        None => rule_text(&rule, &value),
    };
    // A rule set to the value it has sends no GameRulesChanged on BDS.
    let set = if current.as_ref() == Some(&value) {
        Ok(())
    } else {
        env.rt.gamerule_set(&rule, value)
    };
    match set {
        Ok(()) => {
            cx.out
                .success("commands.gamerule.success", vec![written, shown]);
            cx.out.count(1);
        }
        Err(_) => cx.out.error("commands.gamerule.type.invalid", vec![rule]),
    }
}

// --- Point d'apparition du monde, /locate ---

/// `/setworldspawn [position]`.
pub fn setworldspawn(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    if cx.origin.dimension != 0 {
        cx.out
            .error("commands.setworldspawn.wrongDimension", Vec::new());
        return;
    }
    let block = super::block_position(cx, parsed, "spawnPoint").unwrap_or([
        cx.origin.position[0].floor() as i32,
        cx.origin.position[1].floor() as i32,
        cx.origin.position[2].floor() as i32,
    ]);
    env.rt
        .set_world_spawn([block[0] as f32, block[1] as f32, block[2] as f32]);
    cx.out.success(
        "commands.setworldspawn.success",
        block.iter().map(i32::to_string).collect(),
    );
    cx.out.count(1);
}

/// `/locate structure <structure> [nouveaux chunks seulement]`, `/locate biome <biome>`.
pub fn locate(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let origin = cx.origin.position;
    let (ox, oy, oz) = (
        origin[0].floor() as i32,
        origin[1].floor() as i32,
        origin[2].floor() as i32,
    );
    let distance = |x: i32, z: i32| {
        let (dx, dz) = (f64::from(x - ox), f64::from(z - oz));
        ((dx * dx + dz * dz).sqrt() as i32).to_string()
    };
    if let Some(name) = parsed.text("structure") {
        use crate::world::worldgen::structures::{
            locate_where, mineshaft, placement::GridStructure, stronghold,
        };
        let seed = env.rt.world_seed();
        // Dimension de la structure : BDS 1.26.70.3 ne trouve ni bastion, ni forteresse, ni cité de l'End depuis
        // l'Overworld (suite `cartes`, harnais `locate`) ; les portails en ruine sont dans l'Overworld et le Nether
        // (suite `structures`, harnais `locate-nether-grille`).
        let dimension = match name {
            "fortress" | "bastion_remnant" => 1,
            "end_city" => 2,
            "ruined_portal" if cx.origin.dimension == 1 => 1,
            _ => 0,
        };
        if dimension != cx.origin.dimension {
            cx.out.error(
                "commands.locate.structure.fail.nostructurefound",
                Vec::new(),
            );
            return;
        }
        // `useNewChunksOnly` : chunks de structure pas encore générés, comme la carte d'exploration de BDS (suite
        // `cartes`, harnais `deja-generees`).
        // shortcut: sans effet pour le fort, les structures du Nether et les cités de l'End, non relevé ; à
        // reprendre avec un relevé de `/locate … true` dans ces dimensions.
        let new_only = parsed.bool_enum("useNewChunksOnly").unwrap_or(false);
        let accept = |cx: i32, cz: i32| !new_only || !crate::map::exploration::chunk_known(cx, cz);
        // Mines, forteresses et cités de l'End ont leur propre placement ; les autres suivent la grille de BDS.
        let found = match name {
            "mineshaft" => mineshaft::locate_where(seed, ox, oz, &accept).map(|p| ("mineshaft", p)),
            "stronghold" => stronghold::locate(seed, ox, oz).map(|p| ("stronghold", p)),
            "fortress" => {
                crate::world::nether_fortress::locate(seed, ox, oz).map(|p| ("fortress", p))
            }
            "end_city" => crate::world::end_city::locate(seed, ox, oz).map(|p| ("end_city", p)),
            "bastion_remnant" => crate::world::worldgen::structures::bastion::locate(seed, ox, oz)
                .map(|p| ("bastion_remnant", p)),
            "ruined_portal" if dimension == 1 => {
                crate::world::worldgen::structures::ruined_portal::locate_nether(seed, ox, oz)
                    .map(|p| ("ruined_portal", p))
            }
            _ => GridStructure::from_locate_name(name).and_then(|kind| {
                locate_where(seed, kind, ox, oz, &accept)
                    .map(|(x, _, z)| (kind.locate_name(), (x, z)))
            }),
        };
        // shortcut: camps (`abandoned_camp_*`) located for the exploration maps only (`structures::abandoned_camp`),
        // not answered here; revisit by recording `/locate structure abandoned_camp_*` on BDS (name and point given).
        match found {
            Some((structure, (x, z))) => {
                cx.out.success(
                    "commands.locate.structure.success",
                    vec![
                        format!("minecraft:{structure}"),
                        x.to_string(),
                        z.to_string(),
                        distance(x, z),
                    ],
                );
                cx.out.count(1);
            }
            None => cx.out.error(
                "commands.locate.structure.fail.nostructurefound",
                Vec::new(),
            ),
        }
        return;
    }
    let biome = parsed.text("biome").unwrap_or_default().to_string();
    let seed = env.rt.world_seed();
    // Recherche dans la dimension de l'origine (`/execute in nether run locate biome …`).
    let found = match cx.origin.dimension {
        1 => crate::biomes_vanilla::for_biome(&biome)
            .and_then(|data| crate::world::nether_generator::locate_biome(seed, ox, oz, data.id)),
        2 => (biome == "minecraft:the_end").then_some((ox, oz)),
        _ => crate::world::worldgen::noise_chunk::locate_biome(seed, ox, oz, oy, &biome),
    };
    match found {
        Some((x, z)) => {
            cx.out.success(
                "commands.locate.biome.success",
                vec![
                    biome.clone(),
                    x.to_string(),
                    oy.to_string(),
                    z.to_string(),
                    distance(x, z),
                ],
            );
            cx.out.count(1);
        }
        None => cx.out.error("commands.locate.biome.fail", vec![biome]),
    }
}

// --- /mobevent ---

fn mob_event_name(event: &str) -> &'static str {
    match event {
        "minecraft:pillager_patrols_event" => "%entity.pillager.name",
        "minecraft:wandering_trader_event" => "%entity.wandering_trader.name",
        "minecraft:ender_dragon_event" => "%entity.ender_dragon.name",
        _ => "",
    }
}

/// `/mobevent <événement> [valeur]`, `/mobevent events_enabled [valeur]`.
pub fn mobevent(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let event = parsed.text("event").unwrap_or_default().to_string();
    let value = parsed.bool_enum("value");
    let state = &mut env.rt.command_state().mob_events;
    if event == "events_enabled" {
        let key = match value {
            Some(enabled) => {
                state.enabled = enabled;
                if enabled {
                    "commands.mobevent.eventsEnabledSetToTrue"
                } else {
                    "commands.mobevent.eventsEnabledSetToFalse"
                }
            }
            None if state.enabled => "commands.mobevent.eventsEnabledIsTrue",
            None => "commands.mobevent.eventsEnabledIsFalse",
        };
        if value.is_some() {
            env.rt.command_state().save_mob_events();
        }
        cx.out.success(key, Vec::new());
        cx.out.count(1);
        return;
    }
    if let Some(enabled) = value {
        state.events.insert(event.clone(), enabled);
    }
    let enabled = state.is_enabled(&event);
    let all_enabled = state.enabled;
    let key = match (value.is_some(), enabled, all_enabled) {
        (true, true, true) => "commands.mobevent.eventSetToTrue",
        (true, true, false) => "commands.mobevent.eventSetToTrueButEventsDisabled",
        (true, false, _) => "commands.mobevent.eventSetToFalse",
        (false, true, true) => "commands.mobevent.eventIsTrue",
        (false, true, false) => "commands.mobevent.eventIsTrueButEventsDisabled",
        (false, false, _) => "commands.mobevent.eventIsFalse",
    };
    if value.is_some() {
        env.rt.command_state().save_mob_events();
    }
    cx.out
        .success(key, vec![mob_event_name(&event).to_string(), event.clone()]);
    cx.out.count(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_follow_occurrence() {
        // Relevés BDS (suite probe2).
        for (now, occurrence, expected) in [
            (1_000, "next", 1_000),
            (1_000, "previous", 1_000),
            (1_000, "stay", 1_000),
            (1_001, "next", 25_000),
            (1_001, "previous", 1_000),
            (1_001, "stay", 1_000),
            (30_000, "next", 49_000),
            (30_000, "previous", 25_000),
            (30_000, "stay", 25_000),
            (1_000, "", 1_000),
            (1_001, "", 25_000),
        ] {
            assert_eq!(
                marker_time(now, 1_000, occurrence),
                expected,
                "{now} {occurrence}"
            );
        }
    }
}

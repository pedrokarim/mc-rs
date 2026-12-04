//! Monde : heure, météo, cycle du jour, difficulté, règles de jeu, point d'apparition, `/locate`,
//! événements de mobs.

use mc_rs_command::{ArgValue, ParsedCommand};
use mc_rs_proto::packets::packet_id;

use super::{notify, Env};
use crate::commands::context::CommandCx;
use crate::game_rules::GameRuleValue;

/// Horloge du monde principal (seule horloge de BDS 1.26.66.1 dans l'Overworld).
const OVERWORLD_CLOCK: &str = "minecraft:overworld";
const DAY_TICKS: i32 = 24_000;

/// Repères de l'horloge (`/time set day`…), en ticks dans la journée.
fn time_marker(name: &str) -> Option<i32> {
    Some(match name {
        "day" => 1_000,
        "noon" => 6_000,
        "sunset" => 12_000,
        "night" => 13_000,
        "midnight" => 18_000,
        "sunrise" => 23_000,
        _ => return None,
    })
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
    env.rt.set_time(time);
}

/// `/time add|set|query|pause|resume`, `/time of <horloge> …`.
pub fn time(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let clock = parsed
        .text("clockName")
        .unwrap_or(OVERWORLD_CLOCK)
        .to_string();
    if clock != OVERWORLD_CLOCK {
        cx.out.error("commands.time.clock.failed", vec![clock]);
        return;
    }
    let now = env.rt.current_time();
    match parsed.text("mode").unwrap_or_default() {
        "add" => {
            let amount = parsed.int("amount").unwrap_or(0);
            let new = now.wrapping_add(amount).max(0);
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
                let Some(marker) = time_marker(&name) else {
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
            env.rt.world_state().time_paused = true;
            cx.out
                .success("commands.time.clock.paused", vec![clock, now.to_string()]);
        }
        "resume" => {
            env.rt.world_state().time_paused = false;
            cx.out
                .success("commands.time.clock.resumed", vec![clock, now.to_string()]);
        }
        _ => return,
    }
    cx.out.count(1);
}

// --- Météo ---

/// LevelEvent (gophertunnel `LevelEventStartRaining` 3001… `StopThunderstorm` 3004).
mod weather_event {
    pub const START_RAIN: i32 = 3001;
    pub const START_THUNDER: i32 = 3002;
    pub const STOP_RAIN: i32 = 3003;
    pub const STOP_THUNDER: i32 = 3004;
    /// Intensité envoyée par BDS au début d'une pluie.
    pub const FULL: i32 = 65_535;
}

fn level_event(env: &mut Env<'_>, event: i32, data: i32) {
    let payload = crate::world::tick::encode_level_event(event, [0.0; 3], data);
    env.rt.broadcast_packet(packet_id::LEVEL_EVENT, &payload);
}

/// Passe à la météo voulue et envoie les LevelEvent qui changent : début de pluie et d'orage, ou fin
/// de ce qui tombait.
fn apply_weather(env: &mut Env<'_>, rain: bool, thunder: bool, duration_ticks: Option<i32>) {
    let (was_raining, was_thundering) = {
        let state = env.rt.world_state();
        (state.is_raining, state.is_thundering)
    };
    env.rt.set_weather(rain, thunder);
    if let Some(ticks) = duration_ticks.filter(|t| *t > 0) {
        // `weather_duration` est compté en ticks du serveur (5 par tick de jeu).
        env.rt.world_state().weather_duration = ticks.saturating_mul(5);
    }
    if rain {
        level_event(env, weather_event::START_RAIN, weather_event::FULL);
    } else if was_raining {
        level_event(env, weather_event::STOP_RAIN, 0);
    }
    if thunder {
        level_event(env, weather_event::START_THUNDER, weather_event::FULL);
    } else if was_thundering {
        level_event(env, weather_event::STOP_THUNDER, 0);
    }
}

/// `/weather clear|rain|thunder [durée]`, `/weather query`.
pub fn weather(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    if parsed.has("query") {
        let state = env.rt.world_state();
        let current = if state.is_thundering {
            "thunder"
        } else if state.is_raining {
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
    let duration = parsed.int("duration");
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
    if raining {
        env.rt.set_weather(false, false);
        level_event(env, weather_event::STOP_RAIN, 0);
        level_event(env, weather_event::STOP_THUNDER, 0);
    } else {
        env.rt.set_weather(true, false);
        level_event(env, weather_event::START_RAIN, weather_event::FULL);
    }
    cx.out.success("commands.downfall.success", Vec::new());
    cx.out.count(1);
}

/// `/daylock [true|false]` (`/alwaysday`) : règle `doDayLightCycle` ; BDS ne répond qu'au joueur, par
/// un message traduit.
pub fn daylock(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let lock = parsed.bool_enum("lock").unwrap_or(true);
    let cycle = !lock;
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
        Some(ArgValue::Int(n)) => GameRuleValue::Int(*n),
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
    match env.rt.gamerule_set(&rule, value) {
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
        use crate::world::worldgen::structures::{locate, placement::GridStructure};
        let found = GridStructure::from_locate_name(name)
            .and_then(|kind| locate(env.rt.world_seed(), kind, ox, oz).map(|p| (kind, p)));
        // shortcut: seules les huit structures placées sur la grille de BDS sont trouvées, à étendre avec la génération des autres.
        match found {
            Some((kind, (x, z))) => {
                cx.out.success(
                    "commands.locate.structure.success",
                    vec![
                        format!("minecraft:{}", kind.locate_name()),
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
    match crate::world::worldgen::noise_chunk::locate_biome(env.rt.world_seed(), ox, oz, oy, &biome)
    {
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

//! `/function`, `/schedule`, `/tickingarea`, `/scriptevent`.

use mc_rs_command::{ArgValue, ParsedCommand};

use super::Env;
use crate::commands::context::{CommandCx, ExecOrigin};
use crate::commands::state::{ScheduleTrigger, ScheduledFunction, TickingArea};

/// Zones chargées par dimension (BDS).
const MAX_TICKING_AREAS: usize = 10;
/// Tronçons d'une zone rectangulaire, rayon d'une zone circulaire (BDS).
const MAX_AREA_CHUNKS: usize = 100;
const MAX_AREA_RADIUS: i32 = 4;
/// Longueur maximale du message de `/scriptevent` (BDS).
const MAX_SCRIPT_MESSAGE: usize = 2048;

/// Exécute les lignes d'une fonction dans le contexte donné ; nombre de lignes exécutées, `None` si la
/// fonction n'existe pas.
pub fn run_function(env: &mut Env<'_>, cx: &mut CommandCx, name: &str) -> Option<u32> {
    let lines = env.rt.command_state().function(name)?.lines.clone();
    let limit = env
        .rt
        .gamerule_get("functionCommandLimit")
        .and_then(|v| match v {
            crate::game_rules::GameRuleValue::Int(n) => usize::try_from(n).ok(),
            _ => None,
        })
        .unwrap_or(10_000);
    let mut ran = 0;
    for line in lines.iter().take(limit) {
        let mut child = cx.child(cx.origin.clone());
        env.run_line(&mut child, line);
        // Les réponses des lignes ne remontent pas au lanceur, comme chez BDS (seul le total compte).
        ran += 1;
    }
    Some(ran)
}

/// `/function <nom>`.
pub fn function(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let name = parsed.text("name").unwrap_or_default().to_string();
    match run_function(env, cx, &name) {
        Some(ran) => {
            cx.out
                .success("commands.function.success", vec![ran.to_string()]);
            cx.out.count(1);
        }
        None => cx
            .out
            .error("commands.function.functionNameNotFound", vec![name]),
    }
}

/// Délai en ticks d'un argument `time` : entier (ticks) ou suffixé `t`, `s`, `d`.
fn delay_ticks(parsed: &ParsedCommand) -> Option<i64> {
    match parsed.get("time")? {
        ArgValue::Int(n) => Some(i64::from(*n)),
        ArgValue::Postfix(n, unit) => Some(match unit.as_str() {
            "s" => i64::from(*n) * 20,
            "d" => i64::from(*n) * 24_000,
            _ => i64::from(*n),
        }),
        _ => None,
    }
}

/// `/schedule delay add|clear …`, `/schedule clear …`, `/schedule on_area_loaded add|clear …`.
pub fn schedule(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let function = parsed.text("function").map(str::to_string);
    if let Some(name) = &function {
        if env.rt.command_state().function(name).is_none() {
            cx.out
                .error("commands.function.functionNameNotFound", vec![name.clone()]);
            return;
        }
    }
    let mode = parsed.text("mode").unwrap_or_default().to_string();
    let condition = parsed.text("condition").unwrap_or_default().to_string();
    let dimension = cx.origin.dimension;
    let tick = env.rt.game_tick();
    let state = env.rt.command_state();
    match (mode.as_str(), condition.as_str()) {
        ("delay", "add") => {
            let Some(ticks) = delay_ticks(parsed) else {
                return;
            };
            if ticks < 0 {
                cx.out
                    .error("commands.schedule.delay.negativeTime", Vec::new());
                return;
            }
            let name = function.unwrap_or_default();
            if parsed.text("DelayMode") != Some("append") {
                state.scheduled.retain(|s| {
                    !(s.function == name && matches!(s.trigger, ScheduleTrigger::At(_)))
                });
            }
            let at = tick + ticks as u64;
            state.scheduled.push(ScheduledFunction {
                function: name.clone(),
                trigger: ScheduleTrigger::At(at),
                dimension,
            });
            cx.out.success(
                "commands.schedule.delay.functionQueued",
                vec![name, ticks.to_string(), at.to_string()],
            );
            cx.out.count(1);
        }
        ("delay", "clear") | ("clear", _) => {
            let name = function.unwrap_or_default();
            let before = state.scheduled.len();
            state
                .scheduled
                .retain(|s| !(s.function == name && matches!(s.trigger, ScheduleTrigger::At(_))));
            let removed = before - state.scheduled.len();
            if removed == 0 {
                cx.out.error("commands.schedule.clear.failure", vec![name]);
            } else {
                cx.out.success(
                    "commands.schedule.clear.success",
                    vec![removed.to_string(), name],
                );
                cx.out.count(1);
            }
        }
        ("on_area_loaded", "add") => {
            schedule_on_area(env, cx, parsed, function.unwrap_or_default());
        }
        ("on_area_loaded", "clear") => {
            let area_name = parsed.text("name").unwrap_or_default().to_string();
            if parsed.text("cleartype") == Some("tickingarea") && area_name.is_empty() {
                cx.out.error("commands.schedule.name.empty", Vec::new());
                return;
            }
            let bounds: Vec<([i32; 3], [i32; 3])> = state
                .ticking_areas
                .iter()
                .filter(|a| a.name == area_name)
                .map(area_bounds)
                .collect();
            let before = state.scheduled.len();
            let by_area = parsed.text("cleartype") == Some("tickingarea");
            state.scheduled.retain(|s| {
                let ScheduleTrigger::AreaLoaded { from, to, .. } = s.trigger else {
                    return true;
                };
                let area_ok = !by_area || bounds.contains(&(from, to));
                let function_ok = function.as_ref().is_none_or(|f| *f == s.function);
                !(area_ok && function_ok)
            });
            let removed = before - state.scheduled.len();
            let name = function.clone().unwrap_or_default();
            let (key, params) = match (by_area, function.is_some(), removed > 0) {
                (true, true, true) => (
                    "commands.schedule.tickingarea.func.clear.success",
                    vec![removed.to_string(), area_name, name],
                ),
                (true, true, false) => (
                    "commands.schedule.tickingarea.func.clear.failure",
                    vec![area_name, name],
                ),
                (true, false, true) => (
                    "commands.schedule.tickingarea.clear.success",
                    vec![removed.to_string(), area_name],
                ),
                (true, false, false) => (
                    "commands.schedule.tickingarea.clear.failure",
                    vec![area_name],
                ),
                (false, _, true) => (
                    "commands.schedule.clear.success",
                    vec![removed.to_string(), name],
                ),
                (false, _, false) => ("commands.schedule.clear.failure", vec![name]),
            };
            if removed > 0 {
                cx.out.success(key, params);
                cx.out.count(1);
            } else {
                cx.out.error(key, params);
            }
        }
        _ => {}
    }
}

/// `/schedule on_area_loaded add …`.
fn schedule_on_area(
    env: &mut Env<'_>,
    cx: &mut CommandCx,
    parsed: &ParsedCommand,
    function: String,
) {
    let dimension = cx.origin.dimension;
    let state = env.rt.command_state();
    let (from, to) = if let Some(area_name) = parsed.text("name") {
        let matching: Vec<&TickingArea> = state
            .ticking_areas
            .iter()
            .filter(|a| a.name == area_name && a.dimension == dimension)
            .collect();
        if matching.len() > 1 {
            cx.out.error(
                "commands.schedule.too.many.areas",
                vec![area_name.to_string()],
            );
            return;
        }
        let Some(area) = matching.first() else {
            cx.out.error(
                "commands.tickingarea-remove.byname.failure",
                vec![area_name.to_string()],
            );
            return;
        };
        area_bounds(area)
    } else if let Some(center) = super::block_position(cx, parsed, "center") {
        let radius = parsed.int("radius").unwrap_or(0).max(0);
        (
            [center[0] - radius * 16, center[1], center[2] - radius * 16],
            [center[0] + radius * 16, center[1], center[2] + radius * 16],
        )
    } else {
        let (Some(from), Some(to)) = (
            super::block_position(cx, parsed, "from"),
            super::block_position(cx, parsed, "to"),
        ) else {
            return;
        };
        (from, to)
    };
    let low = std::array::from_fn(|i| from[i].min(to[i]));
    let high = std::array::from_fn(|i| from[i].max(to[i]));
    if super::blocks::chunks_loaded(env, low, high) {
        // BDS 1.26.70.3 runs the function on the spot, as the sender and without a reply
        // (commandes-rapide/schedule-area).
        if let Some(ran) = run_function(env, cx, &function) {
            notify_ran(env, &function, ran);
            cx.out.count(1);
        }
        return;
    }
    env.rt.command_state().scheduled.push(ScheduledFunction {
        function,
        trigger: ScheduleTrigger::AreaLoaded {
            dimension,
            from,
            to,
        },
        dimension,
    });
    cx.out
        .success("commands.schedule.functionQueued", Vec::new());
    cx.out.count(1);
}

/// Coins (blocs) d'une zone chargée.
fn area_bounds(area: &TickingArea) -> ([i32; 3], [i32; 3]) {
    let chunks = area.chunks();
    let min_x = chunks.iter().map(|c| c.0).min().unwrap_or(0) * 16;
    let max_x = chunks.iter().map(|c| c.0).max().unwrap_or(0) * 16 + 15;
    let min_z = chunks.iter().map(|c| c.1).min().unwrap_or(0) * 16;
    let max_z = chunks.iter().map(|c| c.1).max().unwrap_or(0) * 16 + 15;
    ([min_x, area.from[1], min_z], [max_x, area.to[1], max_z])
}

/// Programmations arrivées à échéance : lancées au point d'apparition du monde, comme BDS les lance sans
/// exécutant. Appelée à chaque tick de jeu par la boucle du serveur.
pub fn run_due(env: &mut Env<'_>, spawn: [f64; 3]) {
    let tick = env.rt.game_tick();
    let due: Vec<ScheduledFunction> = {
        let state = env.rt.command_state();
        let (due, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut state.scheduled)
            .into_iter()
            .partition(|s| match &s.trigger {
                ScheduleTrigger::At(at) => *at <= tick,
                // shortcut: une zone est tenue pour chargée dès la programmation (le cache charge les tronçons à la demande), à revoir si les zones chargées gardent leurs tronçons actifs.
                ScheduleTrigger::AreaLoaded { .. } => true,
            });
        state.scheduled = kept;
        due
    };
    for scheduled in due {
        let mut origin = ExecOrigin::console(crate::commands::OriginKind::Console, spawn);
        origin.dimension = scheduled.dimension;
        let mut cx = CommandCx::new(origin);
        match run_function(env, &mut cx, &scheduled.function) {
            Some(ran) => notify_ran(env, &scheduled.function, ran),
            None => tracing::warn!("/schedule : fonction {} introuvable", scheduled.function),
        }
    }
}

/// Grey line BDS 1.26.70.3 sends to operators once a scheduled function has run (commandes-rapide/schedule):
/// `[Server: Successfully executed 2 function entries in function sweep/hello.]`.
fn notify_ran(env: &mut Env<'_>, function: &str, ran: u32) {
    if matches!(
        env.rt.gamerule_get("sendCommandFeedback"),
        Some(crate::game_rules::GameRuleValue::Bool(false))
    ) {
        return;
    }
    let value = serde_json::json!({"rawtext": [
        {"text": "§7§o["},
        {"translate": "commands.origin.server"},
        {"text": ": "},
        {"translate": "commands.schedule.functionRan",
         "with": {"rawtext": [{"text": ran.to_string()}, {"text": function}]}},
        {"text": "]"},
    ]});
    let payload = super::encode_text(super::text_type::OBJECT, "", &format!("{value}\n"), "");
    let operators: Vec<_> = env
        .rt
        .selector_entities()
        .iter()
        .filter_map(|e| super::addr_of(env, e))
        .filter(|addr| env.rt.player_is_op(*addr))
        .collect();
    for addr in operators {
        env.rt
            .send_packet(addr, mc_rs_proto::packets::packet_id::TEXT, &payload);
    }
}

// --- /tickingarea ---

fn coords_text(pos: [i32; 3]) -> String {
    format!("{}, {}, {}", pos[0], pos[1], pos[2])
}

/// Ligne d'une zone dans `list`, `remove` et `preload`.
fn area_line(area: &TickingArea) -> String {
    let (min, max) = area_bounds(area);
    let mut line = match area.circle_radius {
        Some(radius) => format!(
            "- {} (%commands.tickingarea-list.type.circle): {} {} {} %commands.tickingarea-list.circle.radius: {radius} %commands.tickingarea-list.chunks",
            area.name, area.from[0], area.from[1], area.from[2]
        ),
        None => format!(
            "- {}: {} {} {} %commands.tickingarea-list.to {} {} {}",
            area.name, min[0], min[1], min[2], max[0], max[1], max[2]
        ),
    };
    if area.preload {
        line.push_str(" %commands.tickingarea-list.preload");
    }
    line
}

fn in_use(cx: &mut CommandCx, count: usize) {
    cx.out.success(
        "commands.tickingarea.inuse",
        vec![count.to_string(), MAX_TICKING_AREAS.to_string()],
    );
}

/// `/tickingarea add|remove|remove_all|list|preload …`.
pub fn tickingarea(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let dimension = cx.origin.dimension;
    let mode = parsed.text("mode").unwrap_or_default().to_string();
    let state = env.rt.command_state();
    let count_here =
        |areas: &[TickingArea]| areas.iter().filter(|a| a.dimension == dimension).count();
    match mode.as_str() {
        "add" => {
            if count_here(&state.ticking_areas) >= MAX_TICKING_AREAS {
                cx.out.error(
                    "commands.tickingarea-add.failure",
                    vec![MAX_TICKING_AREAS.to_string()],
                );
                return;
            }
            let preload = parsed.bool_enum("preload").unwrap_or(false);
            let name = parsed
                .text("name")
                .map(str::to_string)
                // shortcut: nom par défaut d'une zone sans nom non relevé sur BDS, à vérifier au prochain relevé de /tickingarea.
                .unwrap_or_else(|| format!("Area{}", state.ticking_areas.len()));
            if state
                .ticking_areas
                .iter()
                .any(|a| a.name == name && a.dimension == dimension)
            {
                cx.out
                    .error("commands.tickingarea-add.conflictingname", vec![name]);
                return;
            }
            let area = if parsed.has("circle") {
                let Some(center) = super::block_position(cx, parsed, "center") else {
                    return;
                };
                let radius = parsed.int("radius").unwrap_or(0);
                if radius > MAX_AREA_RADIUS {
                    cx.out.error(
                        "commands.tickingarea-add.radiusfailure",
                        vec![MAX_AREA_RADIUS.to_string()],
                    );
                    return;
                }
                // Centre ramené au milieu de son tronçon, comme BDS.
                let snapped = [
                    center[0].div_euclid(16) * 16 + 8,
                    center[1],
                    center[2].div_euclid(16) * 16 + 8,
                ];
                TickingArea {
                    name,
                    dimension,
                    from: snapped,
                    to: snapped,
                    circle_radius: Some(radius.max(0)),
                    preload,
                }
            } else {
                let (Some(from), Some(to)) = (
                    super::block_position(cx, parsed, "from"),
                    super::block_position(cx, parsed, "to"),
                ) else {
                    return;
                };
                TickingArea {
                    name,
                    dimension,
                    from,
                    to,
                    circle_radius: None,
                    preload,
                }
            };
            if area.circle_radius.is_none() && area.chunks().len() > MAX_AREA_CHUNKS {
                cx.out.error(
                    "commands.tickingarea-add.chunkfailure",
                    vec![MAX_AREA_CHUNKS.to_string()],
                );
                return;
            }
            let suffix = if preload {
                ".preload.success"
            } else {
                ".success"
            };
            match area.circle_radius {
                Some(radius) => cx.out.success(
                    format!("commands.tickingarea-add-circle{suffix}"),
                    vec![coords_text(area.from), radius.to_string()],
                ),
                None => {
                    let (min, max) = area_bounds(&area);
                    cx.out.success(
                        format!("commands.tickingarea-add-bounds{suffix}"),
                        vec![coords_text(min), coords_text(max)],
                    );
                }
            }
            state.ticking_areas.push(area);
            state.save_ticking_areas();
            let count = count_here(&state.ticking_areas);
            in_use(cx, count);
            cx.out.count(1);
        }
        "remove" | "preload" => {
            let by_name = parsed.text("name").map(str::to_string);
            let position = super::block_position(cx, parsed, "position");
            let matches = |a: &TickingArea| {
                a.dimension == dimension
                    && match (&by_name, position) {
                        (Some(name), _) => a.name == *name,
                        (None, Some(pos)) => a.contains_block(pos),
                        _ => false,
                    }
            };
            if !state.ticking_areas.iter().any(matches) {
                let (key, params) = match (&by_name, position, mode.as_str()) {
                    (Some(name), _, "remove") => (
                        "commands.tickingarea-remove.byname.failure",
                        vec![name.clone()],
                    ),
                    (Some(name), _, _) => (
                        "commands.tickingarea-preload.byname.failure",
                        vec![name.clone()],
                    ),
                    (None, Some(pos), "remove") => (
                        "commands.tickingarea-remove.failure",
                        vec![coords_text(pos)],
                    ),
                    (None, Some(pos), _) => (
                        "commands.tickingarea-preload.byposition.failure",
                        vec![coords_text(pos)],
                    ),
                    _ => return,
                };
                cx.out.error(key, params);
                return;
            }
            if mode == "remove" {
                let (removed, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut state.ticking_areas)
                    .into_iter()
                    .partition(|a| matches(a));
                state.ticking_areas = kept;
                state.save_ticking_areas();
                cx.out
                    .success("commands.tickingarea-remove.success", Vec::new());
                let lines: String = removed
                    .iter()
                    .map(|a| format!("{}\n", area_line(a)))
                    .collect();
                cx.out.success(lines, Vec::new());
                let count = count_here(&state.ticking_areas);
                in_use(cx, count);
            } else {
                let preload = parsed.bool_enum("preload");
                let mut lines = String::new();
                let mut updated = 0;
                for area in state.ticking_areas.iter_mut().filter(|a| matches(a)) {
                    if let Some(preload) = preload {
                        area.preload = preload;
                    }
                    lines.push_str(&format!("{}\n", area_line(area)));
                    updated += 1;
                }
                state.save_ticking_areas();
                cx.out
                    .success("commands.tickingarea-preload.success", Vec::new());
                cx.out.success(lines, Vec::new());
                cx.out.success(
                    "commands.tickingarea-preload.count",
                    vec![updated.to_string()],
                );
            }
            cx.out.count(1);
        }
        "remove_all" => {
            let (removed, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut state.ticking_areas)
                .into_iter()
                .partition(|a| a.dimension == dimension);
            state.ticking_areas = kept;
            if removed.is_empty() {
                cx.out.error(
                    "commands.tickingarea.noneExist.currentDimension",
                    Vec::new(),
                );
                return;
            }
            state.save_ticking_areas();
            cx.out
                .success("commands.tickingarea-remove_all.success", Vec::new());
            let lines: String = removed
                .iter()
                .map(|a| format!("{}\n", area_line(a)))
                .collect();
            cx.out.success(lines, Vec::new());
            in_use(cx, 0);
            cx.out.count(1);
        }
        "list" => {
            let all = parsed.has("all-dimensions");
            let areas: Vec<TickingArea> = state
                .ticking_areas
                .iter()
                .filter(|a| all || a.dimension == dimension)
                .cloned()
                .collect();
            if areas.is_empty() {
                let key = if all {
                    "commands.tickingarea-list.failure.allDimensions"
                } else {
                    "commands.tickingarea.noneExist.currentDimension"
                };
                cx.out.error(key, Vec::new());
                return;
            }
            if all {
                cx.out.success(
                    "§a%commands.tickingarea-list.success.allDimensions",
                    Vec::new(),
                );
                let mut text = String::new();
                for dim in 0..3 {
                    let here: Vec<String> = areas
                        .iter()
                        .filter(|a| a.dimension == dim)
                        .map(area_line)
                        .collect();
                    if !here.is_empty() {
                        if !text.is_empty() {
                            text.push('\n');
                        }
                        text.push_str(&format!(
                            "%dimension.dimensionName{dim}: \n{}",
                            here.join("\n")
                        ));
                    }
                }
                cx.out.success(text, Vec::new());
            } else {
                cx.out.success(
                    "§a%commands.tickingarea-list.success.currentDimension",
                    Vec::new(),
                );
                let lines: Vec<String> = areas.iter().map(area_line).collect();
                cx.out.success(lines.join("\n"), Vec::new());
            }
            let count = count_here(&state.ticking_areas);
            in_use(cx, count);
            cx.out.count(1);
        }
        _ => {}
    }
}

/// `/scriptevent <espace:identifiant> <message>` : accepté et journalisé (mc-rs n'exécute pas de
/// scripts).
pub fn scriptevent(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let id = parsed.text("messageId").unwrap_or_default().to_string();
    let message = parsed.text("message").unwrap_or_default().to_string();
    let valid = id
        .split_once(':')
        .is_some_and(|(ns, rest)| !ns.is_empty() && ns != "minecraft" && !rest.is_empty());
    if !valid {
        cx.out
            .error("commands.scriptevent.invalidNamespace", Vec::new());
        return;
    }
    if message.len() > MAX_SCRIPT_MESSAGE {
        cx.out.error(
            "commands.scriptevent.messageSizeExceed",
            vec![MAX_SCRIPT_MESSAGE.to_string()],
        );
        return;
    }
    let state = env.rt.command_state();
    for capture in [&mut state.profiler, &mut state.diagnostics]
        .into_iter()
        .flatten()
    {
        capture.event(message.len());
    }
    tracing::info!("[scriptevent] {id} : {message}");
    // Texte brut de BDS (pas une clé de traduction) : le `%%s` est littéral.
    cx.out.success("Script event %%s has been sent", vec![id]);
    cx.out.count(1);
}

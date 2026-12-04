//! `/execute` : syntaxe de Bedrock (`as`, `at`, `in`, `positioned`, `rotated`, `facing`, `align`,
//! `anchored`, `if`/`unless` block|blocks|entity|score, `run`).
//!
//! Chaque sous-commande transforme la liste des contextes (origines) : `as`, `at`, `positioned as`…
//! en créent un par entité, les conditions filtrent. `run` exécute la commande une fois par contexte ;
//! les réponses s'ajoutent et les réussites se cumulent, comme chez BDS, qui ajoute
//! `commands.execute.failed` après une sous-commande en échec. Sans `run`, une condition finale répond
//! `trueCondition` (ou `trueConditionWithCount` pour `blocks`) ou `falseCondition`.

use mc_rs_command::{ArgValue, ParsedCommand, SelectorEntity, TargetArg};

use super::blocks::{block_arg, written_states, MAX_VOLUME};
use super::teleport::look_at;
use super::{origin_of, targets, Env};
use crate::commands::context::{CommandCx, ExecOrigin, PLAYER_EYE_HEIGHT};
use crate::commands::scores::participant_of;
use crate::commands::targets::resolve_targets;
use crate::world::block_registry::BLOCKS;
use crate::world::block_state_lookup::matches_block;

/// `/execute …`.
pub fn execute(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let origins = vec![cx.origin.clone()];
    step(env, cx, parsed, origins);
}

/// Entités d'un argument, sans réponse d'erreur (conditions).
fn quiet_targets(env: &Env<'_>, origin: &ExecOrigin, target: &TargetArg) -> Vec<SelectorEntity> {
    resolve_targets(&*env.rt, origin, target).unwrap_or_default()
}

fn eye_height(entity: &SelectorEntity) -> f64 {
    if entity.is_player {
        PLAYER_EYE_HEIGHT
    } else {
        f64::from(entity.size[1]) * 0.85
    }
}

/// Une sous-commande appliquée à tous les contextes, puis la suite de la chaîne.
fn step(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand, origins: Vec<ExecOrigin>) {
    let sub = parsed.text("subcommand").unwrap_or_default().to_string();
    let secondary = parsed.text("secondary subcommand").map(str::to_string);
    let next = match parsed.get("chainedCommand") {
        Some(ArgValue::Chain(chain)) => Some(chain.as_ref().clone()),
        _ => None,
    };

    if sub == "run" {
        let command = parsed.text("command").unwrap_or_default().to_string();
        run(env, cx, &command, origins);
        return;
    }
    if sub == "if" || sub == "unless" {
        condition(
            env,
            cx,
            parsed,
            &sub,
            secondary.as_deref().unwrap_or_default(),
            origins,
            next,
        );
        return;
    }

    let mut forked = Vec::new();
    for origin in &origins {
        match (sub.as_str(), secondary.as_deref()) {
            ("as", _) | ("at", _) | ("positioned", Some("as")) | ("rotated", Some("as")) => {
                let Some(target) = parsed.target("origin") else {
                    return;
                };
                let mut probe = cx.child(origin.clone());
                let Some(found) = targets(env, &mut probe, target) else {
                    cx.out.append(probe.out);
                    return;
                };
                for entity in &found {
                    let entity_origin = origin_of(env, origin, entity);
                    let mut derived = origin.clone();
                    match sub.as_str() {
                        "as" => {
                            derived.executor = entity_origin.executor;
                            derived.executor_addr = entity_origin.executor_addr;
                            derived.executor_is_player = entity_origin.executor_is_player;
                            derived.name = entity_origin.name;
                        }
                        "at" => {
                            derived.position = entity_origin.position;
                            derived.rotation = entity_origin.rotation;
                            derived.dimension = entity_origin.dimension;
                        }
                        "positioned" => derived.position = entity_origin.position,
                        _ => derived.rotation = entity_origin.rotation,
                    }
                    forked.push(derived);
                }
            }
            ("in", _) => {
                let mut derived = origin.clone();
                derived.dimension = match parsed.text("dimension") {
                    Some("nether") => 1,
                    Some("the_end") => 2,
                    _ => 0,
                };
                forked.push(derived);
            }
            ("positioned", _) => {
                let Some(coords) = parsed.coords("position") else {
                    return;
                };
                let mut derived = origin.clone();
                derived.position = coords.resolve(origin.anchor_position(), origin.rotation);
                // `positioned` remet l'ancrage aux pieds, comme le jeu.
                derived.anchor_eyes = false;
                forked.push(derived);
            }
            ("rotated", _) => {
                let mut derived = origin.clone();
                let angle = |name: &str, base: f32| match parsed.get(name) {
                    Some(ArgValue::Value { value, relative }) => {
                        if *relative {
                            base + value
                        } else {
                            *value
                        }
                    }
                    _ => parsed.float(name).unwrap_or(base),
                };
                derived.rotation = [
                    angle("yaw", origin.rotation[0]),
                    angle("pitch", origin.rotation[1]).clamp(-90.0, 90.0),
                ];
                forked.push(derived);
            }
            ("facing", Some("entity")) => {
                let Some(target) = parsed.target("origin") else {
                    return;
                };
                let mut probe = cx.child(origin.clone());
                let Some(found) = targets(env, &mut probe, target) else {
                    cx.out.append(probe.out);
                    return;
                };
                let eyes = parsed.text("anchor") == Some("eyes");
                for entity in &found {
                    let mut point = entity.position.map(f64::from);
                    if eyes {
                        point[1] += eye_height(entity);
                    }
                    let mut derived = origin.clone();
                    derived.rotation = look_at(origin.anchor_position(), point);
                    forked.push(derived);
                }
            }
            ("facing", _) => {
                let Some(coords) = parsed.coords("position") else {
                    return;
                };
                // Des x et z entiers visent le centre du bloc, comme `/tp` (relevé sur BDS :
                // `facing 10 200 0` regarde comme `facing 10.5 200 0.5`).
                let point = coords.resolve_centered(origin.anchor_position(), origin.rotation);
                let mut derived = origin.clone();
                derived.rotation = look_at(origin.anchor_position(), point);
                forked.push(derived);
            }
            ("align", _) => {
                let axes = parsed.text("axes").unwrap_or_default().to_ascii_lowercase();
                let mut derived = origin.clone();
                for (i, axis) in ['x', 'y', 'z'].into_iter().enumerate() {
                    if axes.contains(axis) {
                        derived.position[i] = derived.position[i].floor();
                    }
                }
                forked.push(derived);
            }
            ("anchored", _) => {
                let mut derived = origin.clone();
                derived.anchor_eyes = parsed.text("anchored") == Some("eyes");
                forked.push(derived);
            }
            _ => return,
        }
    }
    // Le catalogue exige une suite après ces sous-commandes : l'analyse l'a déjà vérifié.
    if let Some(chain) = next {
        step(env, cx, &chain, forked);
    }
}

/// `run <commande>` : une exécution par contexte.
fn run(env: &mut Env<'_>, cx: &mut CommandCx, command: &str, origins: Vec<ExecOrigin>) {
    let label = command
        .trim_start_matches('/')
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    for origin in origins {
        let name = origin.name.clone();
        let mut child = cx.child(origin);
        env.run_line(&mut child, command);
        let failed = child.out.success_count == 0 && child.out.has_error();
        cx.out.append(child.out);
        if failed {
            cx.out
                .error("commands.execute.failed", vec![label.clone(), name]);
        }
    }
}

/// Résultat d'une condition dans un contexte : vraie ou non, et nombre de blocs comparés (`blocks`).
fn test(env: &mut Env<'_>, parsed: &ParsedCommand, kind: &str, origin: &ExecOrigin) -> (bool, u32) {
    match kind {
        "block" => {
            let Some(coords) = parsed.coords("position") else {
                return (false, 0);
            };
            let pos = coords.resolve_block(origin.anchor_position(), origin.rotation);
            let name = parsed.text("block").unwrap_or_default();
            let current = env.rt.world_block_at(pos[0], pos[1], pos[2]);
            (
                matches_block(current, name, &written_states(parsed, "blockStates")),
                0,
            )
        }
        "blocks" => {
            let resolve = |name: &str| {
                parsed
                    .coords(name)
                    .map(|c| c.resolve_block(origin.anchor_position(), origin.rotation))
            };
            let (Some(begin), Some(end), Some(dest)) =
                (resolve("begin"), resolve("end"), resolve("destination"))
            else {
                return (false, 0);
            };
            let masked = parsed.text("scan mode") == Some("masked");
            let min = [
                begin[0].min(end[0]),
                begin[1].min(end[1]),
                begin[2].min(end[2]),
            ];
            let max = [
                begin[0].max(end[0]),
                begin[1].max(end[1]),
                begin[2].max(end[2]),
            ];
            let volume: i64 = (0..3)
                .map(|i| i64::from(max[i]) - i64::from(min[i]) + 1)
                .product();
            if volume > MAX_VOLUME {
                return (false, 0);
            }
            let mut compared = 0;
            for x in min[0]..=max[0] {
                for y in min[1]..=max[1] {
                    for z in min[2]..=max[2] {
                        let source = env.rt.world_block_at(x, y, z);
                        if masked && source == BLOCKS.air {
                            continue;
                        }
                        let other = env.rt.world_block_at(
                            dest[0] + x - min[0],
                            dest[1] + y - min[1],
                            dest[2] + z - min[2],
                        );
                        if other != source {
                            return (false, compared);
                        }
                        compared += 1;
                    }
                }
            }
            (true, compared)
        }
        "entity" => {
            let found = parsed
                .target("target")
                .map(|t| quiet_targets(env, origin, t))
                .unwrap_or_default();
            (!found.is_empty(), 0)
        }
        "score" => {
            let score_of =
                |env: &Env<'_>, target: Option<&ArgValue>, objective: Option<&ArgValue>| {
                    let target = match target? {
                        ArgValue::Target(t) => t,
                        _ => return None,
                    };
                    let objective = match objective? {
                        ArgValue::SoftEnum(o) | ArgValue::String(o) | ArgValue::Enum(o) => o,
                        _ => return None,
                    };
                    // Un nom qui n'est pas un joueur connecté désigne un faux joueur, comme dans
                    // `/scoreboard players` (relevé sur BDS : `if score @s s > two s`).
                    let participant = match target {
                        TargetArg::Name(name) => super::scoreboard::participant_by_name(env, name),
                        _ => {
                            let found = quiet_targets(env, origin, target);
                            if found.len() != 1 {
                                return None;
                            }
                            participant_of(&found[0])
                        }
                    };
                    env.rt.scoreboard_view().score(objective, &participant)
                };
            let Some(left) = score_of(
                env,
                parsed.get_nth("target", 0),
                parsed.get_nth("objective", 0),
            ) else {
                return (false, 0);
            };
            if let Some(ArgValue::Range(range)) = parsed.get("range") {
                return (range.contains(left), 0);
            }
            let Some(right) = score_of(env, parsed.get("source"), parsed.get_nth("objective", 1))
            else {
                return (false, 0);
            };
            let holds = match parsed.text("operation").unwrap_or_default() {
                "<" => left < right,
                "<=" => left <= right,
                "=" => left == right,
                ">=" => left >= right,
                ">" => left > right,
                _ => false,
            };
            (holds, 0)
        }
        _ => (false, 0),
    }
}

/// `if|unless block|blocks|entity|score …` : filtre les contextes, puis continue ou conclut.
fn condition(
    env: &mut Env<'_>,
    cx: &mut CommandCx,
    parsed: &ParsedCommand,
    mode: &str,
    kind: &str,
    origins: Vec<ExecOrigin>,
    next: Option<ParsedCommand>,
) {
    // Un bloc inconnu ou des états invalides : erreur de BDS, avant tout test.
    if kind == "block" {
        let mut probe = cx.child(cx.origin.clone());
        if block_arg(&mut probe, parsed, "block", "blockStates").is_none() {
            cx.out.append(probe.out);
            return;
        }
    }
    let mut kept = Vec::new();
    let mut compared = 0;
    for origin in origins {
        let (holds, count) = test(env, parsed, kind, &origin);
        if holds == (mode == "if") {
            compared += count;
            kept.push(origin);
        }
    }
    if kept.is_empty() {
        cx.out.error(
            "commands.execute.falseCondition",
            vec![mode.to_string(), kind.to_string()],
        );
        return;
    }
    match next {
        Some(chain) => step(env, cx, &chain, kept),
        None => {
            if kind == "blocks" && mode == "if" {
                cx.out.success(
                    "commands.execute.trueConditionWithCount",
                    vec![compared.to_string()],
                );
            } else {
                cx.out.success("commands.execute.trueCondition", Vec::new());
            }
            cx.out.count(kept.len() as u32);
        }
    }
}

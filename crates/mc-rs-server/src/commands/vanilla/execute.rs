//! `/execute` : syntaxe de Bedrock (`as`, `at`, `in`, `positioned`, `rotated`, `facing`, `align`,
//! `anchored`, `if`/`unless` block|blocks|entity|score, `run`).
//!
//! Chaque sous-commande transforme la liste des contextes (origines) : `as`, `at`, `positioned as`…
//! en créent un par entité, les conditions filtrent. `run` exécute la commande une fois par contexte ;
//! les réponses s'ajoutent et les réussites se cumulent, comme chez BDS, qui ajoute
//! `commands.execute.failed` après une sous-commande en échec. Sans `run`, une condition finale répond
//! `trueCondition` (ou `trueConditionWithCount` pour `blocks`) ou `falseCondition`.

use mc_rs_command::{ArgValue, ParsedCommand, SelectorEntity, SelectorKind, TargetArg};

use super::blocks::{chunks_loaded, filter_arg, in_world, MAX_VOLUME};
use super::teleport::look_at;
use super::{mob_eye_height, name_of, origin_of, targets, Env};
use crate::commands::catalog;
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
        mob_eye_height(entity)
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
                            derived.eyes_anchor = entity_origin.eyes_anchor;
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
                let axes = parsed.text("axes").unwrap_or_default();
                let Some(derived) = aligned(origin, axes) else {
                    cx.out
                        .error("commands.execute.align.invalidInput", Vec::new());
                    return;
                };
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
    // BDS names the command, not the alias typed (`teleport` for `tp`).
    let label = catalog::vanilla()
        .command(&label)
        .map_or(label.clone(), |command| command.name.clone());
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

/// The origin with its position floored on `axes`: `x`, `y` and `z`, each once at most (BDS 1.26.70.3 refuses `xx`
/// like `ww` and `XZ`).
fn aligned(origin: &ExecOrigin, axes: &str) -> Option<ExecOrigin> {
    let valid = axes
        .char_indices()
        .all(|(i, axis)| "xyz".contains(axis) && !axes[..i].contains(axis));
    let mut derived = origin.clone();
    for (i, axis) in ['x', 'y', 'z'].into_iter().enumerate() {
        if axes.contains(axis) {
            derived.position[i] = derived.position[i].floor();
        }
    }
    valid.then_some(derived)
}

/// The selector stands for one entity at most, which a score condition requires.
fn is_single(target: &TargetArg) -> bool {
    match target {
        TargetArg::Name(_) => true,
        TargetArg::Selector(selector) => match selector.kind {
            SelectorKind::AllPlayers | SelectorKind::AllEntities => {
                selector.count.is_some_and(|count| count.abs() == 1)
            }
            _ => true,
        },
    }
}

/// Score of one side of `if score`; the error of BDS joins the answer.
fn score_of(
    env: &Env<'_>,
    cx: &mut CommandCx,
    origin: &ExecOrigin,
    target: Option<&ArgValue>,
    objective: Option<&ArgValue>,
) -> Option<i32> {
    let ArgValue::Target(target) = target? else {
        return None;
    };
    let (ArgValue::SoftEnum(objective) | ArgValue::String(objective) | ArgValue::Enum(objective)) =
        objective?
    else {
        return None;
    };
    let mut probe = cx.child(origin.clone());
    let found = match target {
        TargetArg::Name(_) => None,
        TargetArg::Selector(_) => targets(env, &mut probe, target),
    };
    cx.out.append(probe.out);
    if !is_single(target) {
        cx.out
            .error("commands.selector.error.moreThanOne", Vec::new());
        return None;
    }
    let (name, participant) = match target {
        // Un nom qui n'est pas un joueur connecté désigne un faux joueur, comme dans
        // `/scoreboard players` (relevé sur BDS : `if score @s s > two s`).
        TargetArg::Name(name) => (
            name.clone(),
            super::scoreboard::participant_by_name(env, name),
        ),
        TargetArg::Selector(_) => {
            let entity = found?.into_iter().next()?;
            (name_of(&entity), participant_of(&entity))
        }
    };
    let board = env.rt.scoreboard_view();
    if board.participant_id(&participant).is_none() {
        cx.out
            .error("commands.execute.ifUnlessScore.targets.empty", vec![name]);
        return None;
    }
    if !board.has_objective(objective) {
        cx.out.error(
            "commands.execute.ifUnlessScore.objectiveNotFound",
            vec![objective.clone()],
        );
        return None;
    }
    let score = board.score(objective, &participant);
    if score.is_none() {
        cx.out.error(
            "commands.execute.ifUnlessScore.score.notFound",
            vec![objective.clone(), name],
        );
    }
    score
}

/// `if score <target> <objective> matches <range>` or `<operation> <source> <objective>`.
fn test_score(
    env: &Env<'_>,
    cx: &mut CommandCx,
    parsed: &ParsedCommand,
    origin: &ExecOrigin,
) -> Option<bool> {
    let left = score_of(
        env,
        cx,
        origin,
        parsed.get_nth("target", 0),
        parsed.get_nth("objective", 0),
    )?;
    if let Some(ArgValue::Range(range)) = parsed.get("range") {
        return Some(range.contains(left));
    }
    let right = score_of(
        env,
        cx,
        origin,
        parsed.get("source"),
        parsed.get_nth("objective", 1),
    )?;
    Some(match parsed.text("operation").unwrap_or_default() {
        "<" => left < right,
        "<=" => left <= right,
        "=" => left == right,
        ">=" => left >= right,
        ">" => left > right,
        _ => false,
    })
}

/// `if block <position> <block> [states]`.
fn test_block(
    env: &Env<'_>,
    cx: &mut CommandCx,
    parsed: &ParsedCommand,
    origin: &ExecOrigin,
) -> Option<bool> {
    let pos = parsed
        .coords("position")?
        .resolve_block(origin.anchor_position(), origin.rotation);
    let (name, states) = filter_arg(cx, parsed, "block", "blockStates")?;
    if !in_world(pos) || !env.rt.is_chunk_loaded(pos[0], pos[2]) {
        cx.out.error(
            "commands.execute.outRangedDetectPosition",
            pos.iter().map(i32::to_string).collect(),
        );
        return None;
    }
    let current = env.rt.world_block_at(pos[0], pos[1], pos[2]);
    Some(matches_block(current, &name, &states))
}

/// `if blocks <begin> <end> <destination> all|masked`: the regions match, and how many blocks were compared.
fn test_blocks(
    env: &Env<'_>,
    cx: &mut CommandCx,
    parsed: &ParsedCommand,
    origin: &ExecOrigin,
) -> Option<(bool, u32)> {
    let resolve = |name: &str| {
        parsed
            .coords(name)
            .map(|c| c.resolve_block(origin.anchor_position(), origin.rotation))
    };
    let (begin, end, dest) = (resolve("begin")?, resolve("end")?, resolve("destination")?);
    let masked = parsed.text("scan mode") == Some("masked");
    let min: [i32; 3] = std::array::from_fn(|i| begin[i].min(end[i]));
    let max: [i32; 3] = std::array::from_fn(|i| begin[i].max(end[i]));
    // BDS compares, and shows, the product of the distances between the corners: 33 × 32 × 33 blocks pass.
    let volume: i64 = (0..3)
        .map(|i| i64::from(max[i]) - i64::from(min[i]))
        .product();
    if volume > MAX_VOLUME {
        cx.out.error(
            "commands.execute.ifUnlessBLocks.tooManyBlocks",
            vec![MAX_VOLUME.to_string(), volume.to_string()],
        );
        return None;
    }
    let dest_max: [i32; 3] = std::array::from_fn(|i| dest[i] + max[i] - min[i]);
    if ![min, max, dest, dest_max].into_iter().all(in_world) {
        cx.out.error("commands.generic.outOfWorld", Vec::new());
        return None;
    }
    if !chunks_loaded(env, min, max) {
        cx.out.error("commands.generic.sourceNotLoaded", Vec::new());
        return None;
    }
    if !chunks_loaded(env, dest, dest_max) {
        cx.out
            .error("commands.generic.destinationNotLoaded", Vec::new());
        return None;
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
                    return Some((false, compared));
                }
                compared += 1;
            }
        }
    }
    Some((true, compared))
}

/// A condition in one context: true or not, and the number of blocks compared (`blocks`). `None` after an error,
/// which fails `if` and `unless` alike.
fn test(
    env: &Env<'_>,
    cx: &mut CommandCx,
    parsed: &ParsedCommand,
    kind: &str,
    origin: &ExecOrigin,
) -> Option<(bool, u32)> {
    match kind {
        "block" => test_block(env, cx, parsed, origin).map(|holds| (holds, 0)),
        "blocks" => test_blocks(env, cx, parsed, origin),
        "score" => {
            // An error on a score is a false condition, which `unless` turns into a true one. A selector of several
            // entities fails both.
            let holds = test_score(env, cx, parsed, origin).unwrap_or(false);
            ["target", "source"]
                .into_iter()
                .filter_map(|name| parsed.target(name))
                .all(is_single)
                .then_some((holds, 0))
        }
        "entity" => {
            let found = parsed
                .target("target")
                .map(|t| quiet_targets(env, origin, t))
                .unwrap_or_default();
            Some((!found.is_empty(), 0))
        }
        _ => Some((false, 0)),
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
    let mut kept = Vec::new();
    let mut compared = 0;
    for origin in origins {
        let Some((holds, count)) = test(env, cx, parsed, kind, &origin) else {
            continue;
        };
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

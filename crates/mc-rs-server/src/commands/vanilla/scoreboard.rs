//! `/scoreboard`, `/tag`, `/testfor`.

use mc_rs_command::{ArgValue, ParsedCommand, SelectorEntity, TargetArg};
use mc_rs_proto::packets::commands::UpdateSoftEnum;
use mc_rs_proto::packets::packet_id;

use super::{name_of, names_of, targets, Env};
use crate::commands::context::CommandCx;
use crate::commands::scores::participant_of;
use crate::scoreboard::{Participant, ScoreboardError};

fn soft_enum(env: &mut Env<'_>, name: &str, value: &str, action: u8) {
    let packet = UpdateSoftEnum {
        name: name.to_string(),
        values: vec![value.to_string()],
        action,
    };
    env.rt
        .broadcast_packet(packet_id::UPDATE_SOFT_ENUM, &packet.encode());
}

fn fail(cx: &mut CommandCx, error: ScoreboardError) {
    cx.out.error(error.key, error.params);
}

/// Participant désigné par un nom : joueur connecté de ce nom, sinon faux joueur.
pub fn participant_by_name(env: &Env<'_>, name: &str) -> Participant {
    let online = env.rt.selector_entities().into_iter().find(|e| {
        e.is_player
            && e.name
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
    });
    match online {
        Some(entity) => participant_of(&entity),
        None => Participant::Fake {
            name: name.to_string(),
        },
    }
}

/// Participants d'un argument `wildcard target` : `*` (tous les suivis), sélecteur ou nom.
fn participants(
    env: &Env<'_>,
    cx: &mut CommandCx,
    value: Option<&ArgValue>,
) -> Option<Vec<Participant>> {
    match value {
        Some(ArgValue::WildcardTarget(None)) => Some(
            env.rt
                .scoreboard_view()
                .tracked()
                .into_iter()
                .map(|(_, p)| p)
                .collect(),
        ),
        Some(ArgValue::WildcardTarget(Some(TargetArg::Name(name))))
        | Some(ArgValue::Target(TargetArg::Name(name))) => {
            Some(vec![participant_by_name(env, name)])
        }
        Some(ArgValue::WildcardTarget(Some(target))) | Some(ArgValue::Target(target)) => {
            let found = targets(env, cx, target)?;
            Some(found.iter().map(participant_of).collect())
        }
        _ => None,
    }
}

/// `/scoreboard objectives …`, `/scoreboard players …`.
pub fn scoreboard(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let category = parsed.text("category").unwrap_or_default().to_string();
    let action = parsed.text("action").unwrap_or_default().to_string();
    match (category.as_str(), action.as_str()) {
        ("objectives", "add") => {
            let name = parsed.text("objective").unwrap_or_default().to_string();
            let criteria = parsed.text("criteria").unwrap_or("dummy").to_string();
            let display = parsed.text("displayName").map(str::to_string);
            match env
                .rt
                .scoreboard()
                .add_objective(&name, &criteria, display.as_deref())
            {
                Ok(()) => {
                    soft_enum(env, "ScoreboardObjectives", &name, UpdateSoftEnum::ADD);
                    cx.out
                        .success("commands.scoreboard.objectives.add.success", vec![name]);
                    cx.out.count(1);
                }
                Err(error) => fail(cx, error),
            }
        }
        ("objectives", "remove") => {
            let name = parsed.text("objective").unwrap_or_default().to_string();
            match env.rt.scoreboard().remove_objective(&name) {
                Ok(()) => {
                    soft_enum(env, "ScoreboardObjectives", &name, UpdateSoftEnum::REMOVE);
                    cx.out
                        .success("commands.scoreboard.objectives.remove.success", vec![name]);
                    cx.out.count(1);
                }
                Err(error) => fail(cx, error),
            }
        }
        ("objectives", "list") => {
            let objectives: Vec<(String, String, String)> = env
                .rt
                .scoreboard_view()
                .objectives
                .values()
                .map(|o| (o.name.clone(), o.display_name.clone(), o.criteria.clone()))
                .collect();
            if objectives.is_empty() {
                cx.out
                    .error("commands.scoreboard.objectives.list.empty", Vec::new());
                return;
            }
            cx.out.success(
                "§a%commands.scoreboard.objectives.list.count",
                vec![objectives.len().to_string()],
            );
            for (name, display, criteria) in &objectives {
                cx.out.success(
                    "commands.scoreboard.objectives.list.entry",
                    vec![name.clone(), display.clone(), criteria.clone()],
                );
            }
            cx.out.count(objectives.len() as u32);
        }
        ("objectives", "setdisplay") => {
            let slot = parsed.text("displaySlot").unwrap_or_default().to_string();
            let objective = parsed.text("objective").map(str::to_string);
            let ascending = parsed.enum_value("sortOrder") == Some("ascending");
            match env
                .rt
                .scoreboard()
                .set_display(&slot, objective.as_deref(), ascending)
            {
                Ok(()) => {
                    match objective {
                        Some(name) => cx.out.success(
                            "commands.scoreboard.objectives.setdisplay.successSet",
                            vec![slot, name],
                        ),
                        None => cx.out.success(
                            "commands.scoreboard.objectives.setdisplay.successCleared",
                            vec![slot],
                        ),
                    }
                    cx.out.count(1);
                }
                Err(error) => fail(cx, error),
            }
        }
        ("players", "list") => players_list(env, cx, parsed),
        ("players", "reset") => {
            let Some(list) = participants(env, cx, parsed.get("player")) else {
                return;
            };
            let objective = parsed.text("objective").map(str::to_string);
            if let Some(name) = &objective {
                if !env.rt.scoreboard_view().has_objective(name) {
                    cx.out
                        .error("commands.scoreboard.objectiveNotFound", vec![name.clone()]);
                    return;
                }
            }
            for participant in &list {
                env.rt.scoreboard().reset(participant, objective.as_deref());
                match &objective {
                    Some(name) => cx.out.success(
                        "commands.scoreboard.players.resetscore.success",
                        vec![name.clone(), participant.label()],
                    ),
                    None => cx.out.success(
                        "commands.scoreboard.players.reset.success",
                        vec![participant.label()],
                    ),
                }
            }
            cx.out.count(list.len() as u32);
        }
        ("players", "test") => {
            let Some(list) = participants(env, cx, parsed.get("player")) else {
                return;
            };
            let objective = parsed.text("objective").unwrap_or_default().to_string();
            if !env.rt.scoreboard_view().has_objective(&objective) {
                cx.out
                    .error("commands.scoreboard.objectiveNotFound", vec![objective]);
                return;
            }
            let min = parsed.int("min").unwrap_or(i32::MIN);
            let max = parsed.int("max").unwrap_or(i32::MAX);
            let mut passed = 0;
            for participant in &list {
                let Some(score) = env.rt.scoreboard_view().score(&objective, participant) else {
                    cx.out.error(
                        "commands.scoreboard.players.score.notFound",
                        vec![objective.clone(), participant.label()],
                    );
                    continue;
                };
                let params = vec![score.to_string(), min.to_string(), max.to_string()];
                if (min..=max).contains(&score) {
                    cx.out
                        .success("commands.scoreboard.players.test.success", params);
                    passed += 1;
                } else {
                    cx.out
                        .error("commands.scoreboard.players.test.failed", params);
                }
            }
            cx.out.count(passed);
        }
        ("players", "random") => {
            let min = parsed.int("min").unwrap_or(0);
            let max = parsed.int("max").unwrap_or(0);
            if min >= max {
                cx.out.error(
                    "commands.scoreboard.players.random.invalidRange",
                    vec![min.to_string(), max.to_string()],
                );
                return;
            }
            let span = (i64::from(max) - i64::from(min) + 1) as usize;
            set_each(env, cx, parsed, |env, _| {
                (i64::from(min) + env.rt.random_index(span) as i64) as i32
            });
        }
        ("players", "set") => {
            let count = parsed.int("count").unwrap_or(0);
            set_each(env, cx, parsed, |_, _| count);
        }
        ("players", "add") | ("players", "remove") => add_each(env, cx, parsed, &action),
        ("players", "operation") => operation(env, cx, parsed),
        _ => {}
    }
}

/// Fixe un score pour chaque participant ; réponse `players.set.success` (aussi pour `random`).
fn set_each(
    env: &mut Env<'_>,
    cx: &mut CommandCx,
    parsed: &ParsedCommand,
    value: impl Fn(&mut Env<'_>, &Participant) -> i32,
) {
    let Some(list) = participants(env, cx, parsed.get("player")) else {
        return;
    };
    let objective = parsed.text("objective").unwrap_or_default().to_string();
    let mut done = 0;
    for participant in &list {
        let score = value(env, participant);
        match env
            .rt
            .scoreboard()
            .set_score(&objective, participant, score)
        {
            Ok(score) => {
                cx.out.success(
                    "commands.scoreboard.players.set.success",
                    vec![objective.clone(), participant.label(), score.to_string()],
                );
                done += 1;
            }
            Err(error) => {
                fail(cx, error);
                return;
            }
        }
    }
    cx.out.count(done);
}

fn add_each(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand, action: &str) {
    let Some(list) = participants(env, cx, parsed.get("player")) else {
        return;
    };
    let objective = parsed.text("objective").unwrap_or_default().to_string();
    let count = parsed.int("count").unwrap_or(0);
    let delta = if action == "remove" {
        count.wrapping_neg()
    } else {
        count
    };
    let key = if action == "remove" {
        "commands.scoreboard.players.remove.success"
    } else {
        "commands.scoreboard.players.add.success"
    };
    let mut done = 0;
    for participant in &list {
        match env
            .rt
            .scoreboard()
            .add_score(&objective, participant, delta)
        {
            Ok(score) => {
                cx.out.success(
                    key,
                    vec![
                        count.to_string(),
                        objective.clone(),
                        participant.label(),
                        score.to_string(),
                    ],
                );
                done += 1;
            }
            Err(error) => {
                fail(cx, error);
                return;
            }
        }
    }
    cx.out.count(done);
}

/// `/scoreboard players operation <cible> <objectif> <opération> <source> <objectif>`.
fn operation(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(targets_list) = participants(env, cx, parsed.get("targetName")) else {
        return;
    };
    let Some(sources) = participants(env, cx, parsed.get("selector")) else {
        return;
    };
    let target_objective = parsed
        .text("targetObjective")
        .unwrap_or_default()
        .to_string();
    let source_objective = parsed.text("objective").unwrap_or_default().to_string();
    let op = parsed.text("operation").unwrap_or_default().to_string();
    for name in [&target_objective, &source_objective] {
        if !env.rt.scoreboard_view().has_objective(name) {
            cx.out
                .error("commands.scoreboard.objectiveNotFound", vec![name.clone()]);
            return;
        }
    }
    let mut done = 0;
    for target in &targets_list {
        for source in &sources {
            let Some(b) = env.rt.scoreboard_view().score(&source_objective, source) else {
                cx.out.error(
                    "commands.scoreboard.players.operation.notFound",
                    vec![source_objective.clone(), source.label()],
                );
                continue;
            };
            let a = env.rt.scoreboard_view().score(&target_objective, target);
            let a_value = a.unwrap_or(0);
            let result = match op.as_str() {
                "=" => b,
                "+=" => a_value.wrapping_add(b),
                "-=" => a_value.wrapping_sub(b),
                "*=" => a_value.wrapping_mul(b),
                "/=" => {
                    if b == 0 {
                        a_value
                    } else {
                        a_value.wrapping_div(b)
                    }
                }
                "%=" => {
                    if b == 0 {
                        a_value
                    } else {
                        a_value.wrapping_rem(b)
                    }
                }
                "<" => a_value.min(b),
                ">" => a_value.max(b),
                "><" => {
                    if a.is_none() {
                        cx.out.error(
                            "commands.scoreboard.players.operation.notFound",
                            vec![target_objective.clone(), target.label()],
                        );
                        continue;
                    }
                    let _ = env
                        .rt
                        .scoreboard()
                        .set_score(&source_objective, source, a_value);
                    b
                }
                other => {
                    cx.out.error(
                        "commands.scoreboard.players.operation.invalidOperation",
                        vec![other.to_string()],
                    );
                    return;
                }
            };
            if let Ok(score) = env
                .rt
                .scoreboard()
                .set_score(&target_objective, target, result)
            {
                cx.out.success(
                    "commands.scoreboard.players.set.success",
                    vec![target_objective.clone(), target.label(), score.to_string()],
                );
                done += 1;
            }
        }
    }
    cx.out.count(done);
}

/// `/scoreboard players list [joueur|*]`.
fn players_list(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(value) = parsed.get("playername") else {
        let tracked = env.rt.scoreboard_view().tracked();
        if tracked.is_empty() {
            cx.out
                .error("commands.scoreboard.players.list.empty", Vec::new());
            return;
        }
        let names: Vec<String> = tracked.iter().map(|(_, p)| p.label()).collect();
        cx.out.success(
            "§a%commands.scoreboard.players.list.count",
            vec![names.len().to_string()],
        );
        // BDS écrit un gabarit à autant de `%%s` que de noms.
        let template = vec!["%%s"; names.len()].join(", ");
        cx.out.success(template, names);
        cx.out.count(1);
        return;
    };
    let Some(list) = participants(env, cx, Some(value)) else {
        return;
    };
    let mut done = 0;
    for participant in &list {
        let scores = env.rt.scoreboard_view().scores_of(participant);
        if scores.is_empty() {
            cx.out.error(
                "commands.scoreboard.players.list.player.empty",
                vec![participant.label()],
            );
            continue;
        }
        cx.out.success(
            "§a%commands.scoreboard.players.list.player.count",
            vec![scores.len().to_string(), participant.label()],
        );
        for (objective, display, score) in scores {
            cx.out.success(
                "commands.scoreboard.players.list.player.entry",
                vec![score.to_string(), objective, display],
            );
        }
        done += 1;
    }
    cx.out.count(done);
}

// --- /tag ---

/// Tous les tags portés par les entités du monde.
fn all_tags(env: &Env<'_>) -> std::collections::BTreeSet<String> {
    env.rt
        .selector_entities()
        .into_iter()
        .flat_map(|e| e.tags)
        .collect()
}

fn tag_targets(
    env: &Env<'_>,
    cx: &mut CommandCx,
    parsed: &ParsedCommand,
) -> Option<Vec<SelectorEntity>> {
    match parsed.get("entity") {
        Some(ArgValue::WildcardTarget(None)) => Some(env.rt.selector_entities()),
        Some(ArgValue::WildcardTarget(Some(target))) | Some(ArgValue::Target(target)) => {
            targets(env, cx, target)
        }
        _ => None,
    }
}

/// `/tag <entités> add|remove <nom>`, `/tag <entités> list`.
pub fn tag(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = tag_targets(env, cx, parsed) else {
        return;
    };
    let action = parsed.text("action").unwrap_or_default().to_string();
    if action == "list" {
        let mut tags: Vec<String> = found.iter().flat_map(|e| e.tags.clone()).collect();
        tags.sort();
        tags.dedup();
        let listed = tags
            .iter()
            .map(|t| format!("§a{t}§r"))
            .collect::<Vec<_>>()
            .join(", ");
        match (found.len(), tags.is_empty()) {
            // An empty list counts as a success on BDS 1.26.70.3 (commandes-rapide/tag).
            (1, true) => cx
                .out
                .success("commands.tag.list.single.empty", vec![name_of(&found[0])]),
            (n, true) => cx
                .out
                .success("commands.tag.list.multiple.empty", vec![n.to_string()]),
            (1, false) => cx.out.success(
                "commands.tag.list.single.success",
                vec![name_of(&found[0]), tags.len().to_string(), listed],
            ),
            (n, false) => cx.out.success(
                "commands.tag.list.multiple.success",
                vec![n.to_string(), tags.len().to_string(), listed],
            ),
        }
        cx.out.count(1);
        return;
    }
    let tag = parsed.text("name").unwrap_or_default().to_string();
    let add = action == "add";
    let before = all_tags(env);
    let changed: Vec<&SelectorEntity> = found
        .iter()
        .filter(|e| env.rt.entity_tag(e.id, &tag, add))
        .collect();
    if changed.is_empty() {
        let key = if add {
            "commands.tag.add.failed"
        } else {
            "commands.tag.remove.failed"
        };
        cx.out.error(key, Vec::new());
        return;
    }
    let after = all_tags(env);
    if add && !before.contains(&tag) {
        soft_enum(env, "TagValues", &tag, UpdateSoftEnum::ADD);
    }
    if !add && before.contains(&tag) && !after.contains(&tag) {
        soft_enum(env, "TagValues", &tag, UpdateSoftEnum::REMOVE);
    }
    let (single, multiple) = if add {
        (
            "commands.tag.add.success.single",
            "commands.tag.add.success.multiple",
        )
    } else {
        (
            "commands.tag.remove.success.single",
            "commands.tag.remove.success.multiple",
        )
    };
    if changed.len() == 1 {
        cx.out.success(single, vec![tag, name_of(changed[0])]);
    } else {
        cx.out
            .success(multiple, vec![tag, changed.len().to_string()]);
    }
    cx.out.count(1);
}

/// `/testfor <cible>` : noms trouvés, une réussite par entité.
pub fn testfor(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = parsed.target("victim").and_then(|t| targets(env, cx, t)) else {
        return;
    };
    cx.out
        .success("commands.testfor.success", vec![names_of(&found)]);
    cx.out.count(found.len() as u32);
}

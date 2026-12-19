//! Objets du joueur : `/give` et `/clear`.

use mc_rs_command::ParsedCommand;
use mc_rs_proto::packets::player::ItemStack;

use super::player::{item_identifier, item_stack};
use super::{addr_of, name_of, notify, players, Env};
use crate::commands::context::CommandCx;
use crate::commands::names;

/// The item components `/give` and `/replaceitem` know, by their name without the namespace (BDS 1.26.70.3 takes
/// `can_destroy` as `minecraft:can_destroy`).
const COMPONENTS: [&str; 4] = ["can_destroy", "can_place_on", "item_lock", "keep_on_death"];

/// A component by its name, with or without its namespace.
fn component<'a>(
    map: &'a serde_json::Map<String, serde_json::Value>,
    name: &str,
) -> Option<&'a serde_json::Value> {
    map.get(&format!("minecraft:{name}"))
        .or_else(|| map.get(name))
}

/// The message BDS 1.26.70.3 answers for item components it refuses (suite `commandes-give`), `None` when it
/// takes them. The components are checked in the order of their names and the first one refused is named.
pub(super) fn components_error(json: &str) -> Option<String> {
    let serde_json::Value::Object(map) = serde_json::from_str(json).ok()? else {
        return None;
    };
    if map.is_empty() {
        return Some("No data was provided.".to_string());
    }
    let mut names: Vec<&String> = map.keys().collect();
    names.sort();
    for name in names {
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        if !COMPONENTS.contains(&short) {
            return Some(format!("Component '{name}' is not a supported component."));
        }
        let Some(fields) = map[name].as_object() else {
            return Some(format!("Component '{name}' was not an object."));
        };
        let valid = match short {
            "item_lock" => fields
                .get("mode")
                .and_then(|mode| mode.as_str())
                .is_some_and(|mode| matches!(mode, "lock_in_slot" | "lock_in_inventory")),
            "keep_on_death" => fields.is_empty(),
            _ => fields
                .get("blocks")
                .and_then(|blocks| blocks.as_array())
                .is_some_and(|blocks| {
                    !blocks.is_empty()
                        && blocks.iter().all(|block| {
                            block.as_str().is_some_and(|block| {
                                crate::block::state::default_state(&item_identifier(block))
                                    .is_some()
                            })
                        })
                }),
        };
        if !valid {
            return Some(format!("Component '{name}' could not be updated."));
        }
    }
    None
}

/// Nom de l'objet donné, variante comprise (`white_wool 1 3` : « Light Blue Wool », `stone 1 1` : « Granite »),
/// dans les réponses de `/give` et de `/replaceitem`.
// shortcut: le nom d'une potion ne suit pas sa meta (BDS : « Potion of Night Vision » pour 5), à reprendre avec la table des types de potions.
pub(super) fn stack_name(stack: &ItemStack, identifier: &str) -> String {
    let registered = crate::item_registry::item_name_by_id(stack.id);
    // Carte d'exploration (`filled_map 1 5`) : son nom propre, « Treasure Map » chez BDS 1.26.70.3 (suite `cartes`).
    let exploration = (registered == Some(crate::map::FILLED_MAP))
        .then(|| crate::map::exploration::name_of(stack.meta))
        .flatten();
    match exploration {
        Some(name) => name.to_string(),
        None => registered
            .map(names::item_name)
            .unwrap_or_else(|| names::item_name(identifier)),
    }
}

/// `false` after answering `commands.generic.num.tooSmall` or `tooBig` for a number out of `min..=max`.
pub(super) fn count_in_range(cx: &mut CommandCx, value: i32, min: i32, max: i32) -> bool {
    let (key, bound) = match value {
        v if v < min => ("commands.generic.num.tooSmall", min),
        v if v > max => ("commands.generic.num.tooBig", max),
        _ => return true,
    };
    cx.out
        .error(key, vec![value.to_string(), bound.to_string()]);
    false
}

/// Composants `minecraft:can_place_on` et `minecraft:can_destroy` (seuls lus par mc-rs).
pub(super) fn apply_components(stack: &mut ItemStack, json: &str) {
    let Ok(serde_json::Value::Object(value)) = serde_json::from_str::<serde_json::Value>(json)
    else {
        return;
    };
    let blocks = |key: &str| -> Vec<String> {
        component(&value, key)
            .and_then(|v| v.get("blocks"))
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|b| b.as_str())
                    .map(item_identifier)
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut extra =
        crate::item_extra_data::ItemExtraData::parse(&stack.extra_data).unwrap_or_default();
    extra.can_place_on = blocks("can_place_on");
    extra.can_destroy = blocks("can_destroy");
    // shortcut: item_lock et keep_on_death ne sont pas écrits, à faire quand l'inventaire les lit.
    stack.extra_data = extra.encode(crate::item_extra_data::is_shield(stack.id));
}

/// `/give <joueur> <item> [quantité] [données] [composants]`.
pub fn give(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(targets) = players(env, cx, parsed, "player") else {
        return;
    };
    let identifier = item_identifier(parsed.text("itemName").unwrap_or_default());
    let amount = parsed.int("amount").unwrap_or(1);
    let data = parsed.int("data").unwrap_or(0);
    // BDS 1.26.70.3 checks the count, then the data value (suite `commandes-give`).
    if !count_in_range(cx, amount, 1, 32767) || !count_in_range(cx, data, 0, 32767) {
        return;
    }
    let Some(mut stack) = item_stack(&identifier, 1, data) else {
        cx.out
            .error("commands.give.item.notFound", vec![identifier]);
        return;
    };
    if let Some(json) = parsed.text("components") {
        if let Some(message) = components_error(json) {
            cx.out.error(message, Vec::new());
            return;
        }
        apply_components(&mut stack, json);
    }
    let item_name = stack_name(&stack, &identifier);
    // BDS ne donne pas plus que 36 piles pleines : 32767 diamants en donnent 2304, 100 épées 36.
    // La réponse garde le nombre demandé, le message au joueur le nombre donné.
    let max_stack = crate::item_registry::item_name_by_id(stack.id)
        .map(crate::stack_sizes::max_stack_size)
        .unwrap_or(64)
        .max(1) as i32;
    let given = amount.min(36 * max_stack);
    for target in &targets {
        let Some(addr) = addr_of(env, target) else {
            continue;
        };
        if env
            .rt
            .give_items(addr, stack.clone(), given as u32)
            .is_err()
        {
            continue;
        }
        notify(
            env,
            addr,
            "commands.give.successRecipient",
            &[item_name.clone(), given.to_string()],
        );
        cx.out.success(
            "commands.give.success",
            vec![item_name.clone(), amount.to_string(), name_of(target)],
        );
    }
    cx.out.count(targets.len() as u32);
}

/// `/clear [joueur] [item] [données] [nombre max]`.
pub fn clear(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(targets) = players(env, cx, parsed, "player") else {
        return;
    };
    // BDS 1.26.70.3 takes -1 (any) and up for the data value and the count (suite `commandes-give`).
    let (data, count) = (parsed.int("data"), parsed.int("maxCount"));
    if !count_in_range(cx, data.unwrap_or(0), -1, i32::MAX)
        || !count_in_range(cx, count.unwrap_or(0), -1, i32::MAX)
    {
        return;
    }
    let filter = match parsed.text("itemName") {
        Some(name) => {
            let identifier = item_identifier(name);
            let Some(id) = crate::item_registry::network_id(&identifier) else {
                cx.out
                    .error("commands.give.item.notFound", vec![identifier]);
                return;
            };
            Some((id, parsed.int("data").filter(|d| *d >= 0)))
        }
        None => None,
    };
    let max = parsed.int("maxCount").filter(|m| *m >= 0);
    let mut done = 0;
    for target in &targets {
        let Some(addr) = addr_of(env, target) else {
            continue;
        };
        let name = name_of(target);
        let removed = env.rt.clear_items(addr, filter, max);
        if removed == 0 {
            cx.out.error("commands.clear.failure.no.items", vec![name]);
            continue;
        }
        if max == Some(0) {
            cx.out
                .success("commands.clear.testing", vec![name, removed.to_string()]);
        } else {
            cx.out
                .success("commands.clear.success", vec![name, removed.to_string()]);
        }
        done += 1;
    }
    cx.out.count(done);
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected values: the answers of BDS 1.26.70.3 (suite `commandes-give`, harness `give-1`).
    #[test]
    fn components_are_refused_as_bds_refuses_them() {
        let error = |json: &str| components_error(json);
        assert_eq!(error("{}").as_deref(), Some("No data was provided."));
        assert_eq!(
            error(r#"{"minecraft:can_destroy":{"blocks":["stone"]}}"#),
            None
        );
        assert_eq!(error(r#"{"can_destroy":{"blocks":["stone"]}}"#), None);
        assert_eq!(
            error(r#"{"minecraft:item_lock":{"mode":"lock_in_slot","x":1}}"#),
            None
        );
        assert_eq!(
            error(r#"{"minecraft:unknown":{},"minecraft:other":{}}"#).as_deref(),
            Some("Component 'minecraft:other' is not a supported component.")
        );
        assert_eq!(
            error(r#"{"minecraft:keep_on_death":1}"#).as_deref(),
            Some("Component 'minecraft:keep_on_death' was not an object.")
        );
        for json in [
            r#"{"minecraft:can_destroy":{"blocks":[]}}"#,
            r#"{"minecraft:can_destroy":{"blocks":["notablock"]}}"#,
            r#"{"minecraft:item_lock":{"mode":"bad"}}"#,
            r#"{"minecraft:keep_on_death":{"x":1}}"#,
        ] {
            let name = json.split('"').nth(1).unwrap();
            let expected = format!("Component '{name}' could not be updated.");
            assert_eq!(error(json), Some(expected), "{json}");
        }
    }

    #[test]
    fn data_values_pick_what_bds_gives() {
        let name = |id: &str, data: i32| {
            let stack = item_stack(&item_identifier(id), 1, data).unwrap();
            (
                crate::item_registry::item_name_by_id(stack.id).unwrap(),
                stack.meta,
            )
        };
        assert_eq!(name("red_flower", 0), ("minecraft:poppy", 0));
        assert_eq!(name("red_flower", 1), ("minecraft:blue_orchid", 0));
        assert_eq!(name("cyan_terracotta", 1), ("minecraft:cyan_terracotta", 0));
        assert_eq!(name("potion", 5), ("minecraft:potion", 5));
    }
}

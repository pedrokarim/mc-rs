//! Every field of the rules is known: a release of Mojang that adds one fails here, before the spawner ignores it.

use std::collections::BTreeSet;

use serde_json::Value;

use super::{all, block_list, for_entity, Condition, SPAWN_RULES_JSON};
use crate::world::block_registry::BLOCKS;

/// Fields read by `parse_condition` and applied by the spawner. `[]` stands for the entries of a list.
const APPLIED: &[&str] = &[
    "biome_filter.has_biome_tag",
    "brightness_filter.adjust_for_weather",
    "brightness_filter.max",
    "brightness_filter.min",
    "delay_filter.identifier",
    "delay_filter.max",
    "delay_filter.min",
    "delay_filter.spawn_chance",
    "density_limit.surface",
    "density_limit.underground",
    "difficulty_filter.max",
    "difficulty_filter.min",
    "disallow_spawns_in_bubble",
    "distance_filter.max",
    "distance_filter.min",
    "height_filter.max",
    "height_filter.min",
    "herd.event",
    "herd.event_skip_count",
    "herd.initial_event",
    "herd.initial_event_count",
    "herd.max_size",
    "herd.min_size",
    "herd[].event",
    "herd[].max_size",
    "herd[].min_size",
    "mob_event_filter.event",
    "permute_type[].entity_type",
    "permute_type[].weight",
    "player_in_village_filter.distance",
    "player_in_village_filter.village_border_tolerance",
    "spawn_event.event",
    "spawns_lava",
    "spawns_on_block_filter",
    "spawns_on_block_filter[]",
    "spawns_on_block_filter[].name",
    "spawns_on_block_prevented_filter[]",
    "spawns_on_surface",
    "spawns_underground",
    "spawns_underwater",
    "weight.default",
    "world_age_filter.min",
];

/// Fields known but not applied, with the reason.
const IGNORED: &[(&str, &str)] = &[
    (
        "biome_filter.is_snow_covered",
        "always false (rabbit): what BDS calls snow cover is to be measured",
    ),
    (
        "weight.rarity",
        "armadillo and wolf of the badlands: Mojang does not document it, its effect is to be measured",
    ),
];

/// Events that a group gives and that mc-rs does not play yet.
const IGNORED_EVENTS: &[(&str, &str)] = &[
    (
        "minecraft:as_rider",
        "drowned on a zombie nautilus: adult only, the mount is missing",
    ),
    (
        "minecraft:spawn_with_rider",
        "camel husk ridden by a husk and a parched: riders missing",
    ),
];

fn paths(value: &Value, path: &str, out: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) if !map.is_empty() => {
            for (key, child) in map {
                paths(child, &format!("{path}.{key}"), out);
            }
        }
        Value::Array(list) => list
            .iter()
            .for_each(|child| paths(child, &format!("{path}[]"), out)),
        _ => {
            out.insert(path.to_owned());
        }
    }
}

/// Tests of a biome filter, as `(test, operator, value)`; panics on a node that `eval_biome_node` would misread.
fn biome_tests<'a>(node: &'a Value, out: &mut Vec<(&'a str, &'a str, &'a str)>) {
    if let Some(list) = node.as_array() {
        list.iter().for_each(|n| biome_tests(n, out));
        return;
    }
    let map = node.as_object().expect("filter node");
    if let Some(test) = map.get("test").and_then(Value::as_str) {
        assert!(map
            .keys()
            .all(|k| matches!(k.as_str(), "test" | "operator" | "value")));
        let text = |key: &str, default| map.get(key).map_or(default, |v| v.as_str().unwrap_or("?"));
        out.push((test, text("operator", "=="), text("value", "")));
        return;
    }
    assert_eq!(map.len(), 1, "a node with several groups: {node}");
    for (key, child) in map {
        assert!(
            matches!(key.as_str(), "all_of" | "any_of" | "none_of"),
            "{key}"
        );
        biome_tests(child, out);
    }
}

fn raw_conditions() -> Vec<(String, serde_json::Map<String, Value>)> {
    let rules: serde_json::Map<String, Value> =
        serde_json::from_str(SPAWN_RULES_JSON).expect("spawn_rules.json");
    rules
        .iter()
        .flat_map(|(id, rule)| {
            let conditions = rule["conditions"].as_array().expect("conditions");
            conditions
                .iter()
                .map(|c| (id.clone(), c.as_object().expect("condition").clone()))
        })
        .collect()
}

#[test]
fn every_rule_field_is_known() {
    let mut found = BTreeSet::new();
    for (_, condition) in raw_conditions() {
        for (component, value) in &condition {
            let name = component.strip_prefix("minecraft:").expect("component");
            if name == "biome_filter" {
                let mut tests = Vec::new();
                biome_tests(value, &mut tests);
                for (test, operator, _) in tests {
                    assert!(matches!(operator, "==" | "!=" | "not"), "{operator}");
                    found.insert(format!("{name}.{test}"));
                }
            } else {
                paths(value, name, &mut found);
            }
        }
    }
    let known: BTreeSet<String> = APPLIED
        .iter()
        .chain(IGNORED.iter().map(|(field, _)| field))
        .map(|field| field.to_string())
        .collect();
    let new: Vec<_> = found.difference(&known).collect();
    let gone: Vec<_> = known.difference(&found).collect();
    assert!(
        new.is_empty(),
        "fields to read or to list with a reason: {new:?}"
    );
    assert!(gone.is_empty(), "fields gone from the rules: {gone:?}");
}

#[test]
fn every_group_event_is_known() {
    let played = |event: &str| {
        event.starts_with("minecraft:make_")
            || event.starts_with("minecraft:become_")
            || matches!(
                event,
                "minecraft:entity_born"
                    | "minecraft:spawn_adult_with_rider"
                    | "minecraft:promote_to_patrol_captain"
                    | "minecraft:spawn_as_patrol_follower"
            )
    };
    let herds = all().flat_map(|(_, rule)| rule.conditions.iter().flat_map(|c| &c.herds));
    for herd in herds {
        let initial = herd.initial_event.as_ref().map(|(event, _)| event);
        for event in herd.event.iter().chain(initial) {
            assert!(
                played(event) || IGNORED_EVENTS.iter().any(|(known, _)| known == event),
                "{event}"
            );
        }
    }
}

/// Every tag exists on a biome, every block in the palette: a renamed one would close the rule without a word.
#[test]
fn rules_name_real_tags_and_blocks() {
    let mut unknown_tags = BTreeSet::new();
    for (id, condition) in &raw_conditions() {
        if let Some(filter) = condition.get("minecraft:biome_filter") {
            let mut tests = Vec::new();
            biome_tests(filter, &mut tests);
            for (_, _, tag) in tests.iter().filter(|(test, ..)| *test == "has_biome_tag") {
                if crate::biomes_vanilla::biomes_with_tag(tag).is_empty() {
                    unknown_tags.insert(tag.to_string());
                }
            }
        }
        for key in ["spawns_on_block_filter", "spawns_on_block_prevented_filter"] {
            let Some(value) = condition.get(&format!("minecraft:{key}")) else {
                continue;
            };
            let blocks = block_list(value);
            assert_eq!(blocks.len(), value.as_array().map_or(1, Vec::len), "{id}");
            for block in blocks {
                assert!(
                    crate::block::state::default_state(&block)
                        .is_some_and(|state| BLOCKS.name_for(state) == Some(block.as_str())),
                    "{id}: {block}"
                );
            }
        }
    }
    // Mojang's rules name this tag, none of its biomes carries it.
    assert_eq!(
        unknown_tags,
        BTreeSet::from(["sunflower_plains".to_owned()])
    );
}

#[test]
fn blocks_written_as_objects_are_read() {
    let condition = |id: &str, index: usize| -> &'static Condition {
        &for_entity(id).expect("rule").conditions[index]
    };
    assert!(condition("minecraft:armadillo", 0).block_allows("minecraft:red_sand"));
    assert!(!condition("minecraft:armadillo", 0).block_allows("minecraft:stone"));
    assert!(condition("minecraft:wolf", 2).block_allows("minecraft:podzol"));
    assert!(condition("minecraft:rabbit", 0).block_allows("minecraft:grass_block"));
}

//! Loot tables vanilla — chargées depuis `data/loot_tables/entities.json`
//! (généré à partir de `.reference/bedrock-samples/behavior_pack/loot_tables/entities/`,
//! Mojang officiel 1.26.10.4).
//!
//! Format source (Mojang) :
//! ```json
//! {
//!   "pools": [{
//!     "rolls": 1 | { "min": 0, "max": 2 },
//!     "conditions": [{ "condition": "killed_by_player_or_pets" }, ...],
//!     "entries": [{
//!       "type": "item" | "empty" | "loot_table",
//!       "name": "minecraft:rotten_flesh",
//!       "weight": 1,
//!       "functions": [{ "function": "set_count", "count": { "min": 0, "max": 2 } }]
//!     }]
//!   }]
//! }
//! ```

use std::collections::HashMap;
use std::sync::LazyLock;

use rand::Rng;
use serde::Deserialize;

const ENTITIES_JSON: &str = include_str!("../data/loot_tables/entities.json");
const CHESTS_JSON: &str = include_str!("../data/loot_tables/chests.json");
const EQUIPMENT_JSON: &str = include_str!("../data/loot_tables/equipment.json");
const GAMEPLAY_JSON: &str = include_str!("../data/loot_tables/gameplay.json");
const DISPENSERS_JSON: &str = include_str!("../data/loot_tables/dispensers.json");
const POTS_JSON: &str = include_str!("../data/loot_tables/pots.json");
const SPAWNERS_JSON: &str = include_str!("../data/loot_tables/spawners.json");

#[derive(Deserialize, Debug, Clone)]
#[serde(untagged)]
enum IntOrRange {
    Int(i32),
    Float(f32),
    Range { min: f32, max: f32 },
}

impl IntOrRange {
    fn roll<R: Rng>(&self, rng: &mut R) -> i32 {
        self.roll_with(rng, f32::round)
    }

    fn roll_with<R: Rng>(&self, rng: &mut R, to_integer: fn(f32) -> f32) -> i32 {
        match self {
            IntOrRange::Int(v) => *v,
            IntOrRange::Float(v) => to_integer(*v) as i32,
            IntOrRange::Range { min, max } => {
                let min_i = to_integer(*min) as i32;
                let max_i = to_integer(*max) as i32;
                if max_i >= min_i {
                    rng.gen_range(min_i..=max_i)
                } else {
                    min_i
                }
            }
        }
    }

    /// Butin arrondit après multiplication par le niveau. Un tirage entier suivi d'une multiplication
    /// produirait seulement des multiples du niveau pour une plage de 0 à 1.
    fn roll_looting_bonus<R: Rng>(&self, level: u32, rng: &mut R) -> i32 {
        let value = match *self {
            IntOrRange::Int(value) => value as f32,
            IntOrRange::Float(value) => value,
            IntOrRange::Range { min, max } if max > min => rng.gen_range(min..max),
            IntOrRange::Range { min, .. } => min,
        };
        (value * level as f32).round() as i32
    }
}

#[derive(Deserialize, Debug, Clone)]
#[allow(dead_code)]
struct RawFunction {
    function: String,
    #[serde(default)]
    count: Option<IntOrRange>,
    #[serde(default)]
    limit: Option<u32>,
    #[serde(default)]
    levels: Option<IntOrRange>,
    #[serde(default)]
    damage: Option<IntOrRange>,
    #[serde(default)]
    data: Option<IntOrRange>,
    #[serde(default)]
    values: Option<serde_json::Value>,
    /// `enchant_with_levels`, `enchant_randomly` : enchantements de trésor permis.
    #[serde(default)]
    treasure: Option<bool>,
}

#[derive(Deserialize, Debug, Clone)]
#[allow(dead_code)]
struct RawCondition {
    condition: String,
    #[serde(default)]
    chance: Option<f32>,
    #[serde(default)]
    looting_multiplier: Option<f32>,
    #[serde(default)]
    entity_type: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
struct RawEntry {
    #[serde(rename = "type", default)]
    entry_type: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    weight: Option<i32>,
    #[serde(default)]
    count: Option<IntOrRange>,
    #[serde(default)]
    functions: Vec<RawFunction>,
}

#[derive(Deserialize, Debug, Clone)]
struct RawPool {
    #[serde(default)]
    rolls: Option<IntOrRange>,
    #[serde(default)]
    conditions: Vec<RawCondition>,
    #[serde(default)]
    entries: Vec<RawEntry>,
}

#[derive(Deserialize, Debug, Clone)]
struct RawLootTable {
    #[serde(default)]
    pools: Vec<RawPool>,
}

/// Contexte d'évaluation — booleans passés par l'appelant pour les conditions.
#[derive(Debug, Clone, Copy, Default)]
pub struct LootContext {
    pub killed_by_player: bool,
    pub killed_by_pet: bool,
    pub is_baby: bool,
    pub on_fire: bool,
    pub looting_level: u32,
}

/// Résultat d'un roll — liste d'(item_name, count).
pub type LootDrops = Vec<(String, u32)>;

static ENTITY_LOOT: LazyLock<HashMap<String, RawLootTable>> =
    LazyLock::new(|| serde_json::from_str(ENTITIES_JSON).expect("valid entities.json loot data"));

static CHEST_LOOT: LazyLock<HashMap<String, RawLootTable>> =
    LazyLock::new(|| serde_json::from_str(CHESTS_JSON).expect("valid chests.json loot data"));

static EQUIPMENT_LOOT: LazyLock<HashMap<String, RawLootTable>> =
    LazyLock::new(|| serde_json::from_str(EQUIPMENT_JSON).expect("valid equipment.json loot data"));

static GAMEPLAY_LOOT: LazyLock<HashMap<String, RawLootTable>> =
    LazyLock::new(|| serde_json::from_str(GAMEPLAY_JSON).expect("valid gameplay.json loot data"));

static DISPENSERS_LOOT: LazyLock<HashMap<String, RawLootTable>> = LazyLock::new(|| {
    serde_json::from_str(DISPENSERS_JSON).expect("valid dispensers.json loot data")
});

static POTS_LOOT: LazyLock<HashMap<String, RawLootTable>> =
    LazyLock::new(|| serde_json::from_str(POTS_JSON).expect("valid pots.json loot data"));

static SPAWNERS_LOOT: LazyLock<HashMap<String, RawLootTable>> =
    LazyLock::new(|| serde_json::from_str(SPAWNERS_JSON).expect("valid spawners.json loot data"));

fn check_condition<R: Rng>(cond: &RawCondition, ctx: &LootContext, rng: &mut R) -> bool {
    match cond.condition.as_str() {
        "killed_by_player" => ctx.killed_by_player,
        "killed_by_player_or_pets" => ctx.killed_by_player || ctx.killed_by_pet,
        "is_baby" => ctx.is_baby,
        "on_fire" | "entity_on_fire" => ctx.on_fire,
        "random_chance" => {
            let chance = cond.chance.unwrap_or(0.0);
            rng.gen::<f32>() < chance
        }
        "random_chance_with_looting" => {
            let chance = cond.chance.unwrap_or(0.0);
            let mult = cond.looting_multiplier.unwrap_or(0.0);
            let effective = chance + mult * ctx.looting_level as f32;
            rng.gen::<f32>() < effective
        }
        "random_difficulty_chance" | "random_regional_difficulty_chance" => {
            // Approx : chance de 0.1 (normal difficulty).
            let chance = cond.chance.unwrap_or(0.1);
            rng.gen::<f32>() < chance
        }
        // Conditions non-supportées (passenger_of_entity, damaged_by_entity,
        // killed_by_entity, entity_killed, bool_property, has_variant) → false
        // (le pool ne rolle pas, ce qui est sûr par défaut).
        _ => false,
    }
}

fn apply_functions<R: Rng>(
    funcs: &[RawFunction],
    item_name: &str,
    base_count: u32,
    ctx: &LootContext,
    rng: &mut R,
) -> u32 {
    let mut count = base_count;
    for f in funcs {
        match f.function.as_str() {
            "set_count" => {
                if let Some(c) = &f.count {
                    // BDS tronque aussi les bornes avant le tirage entier.
                    let v = c.roll_with(rng, f32::trunc);
                    count = v.max(0) as u32;
                }
            }
            "looting_enchant" if count > 0 && ctx.looting_level > 0 => {
                if let Some(c) = &f.count {
                    let bonus = c.roll_looting_bonus(ctx.looting_level, rng);
                    count = count.saturating_add_signed(bonus);
                    if let Some(limit) = f.limit {
                        count = count.min(limit);
                    }
                }
            }
            // Enchantements : `apply_item_function` (butin en objets complets). Non-supportées :
            // furnace_smelt, enchant_random_gear, specific_enchants, random_aux_value,
            // set_data, set_damage, set_banner_details, set_potion,
            // set_ominous_bottle_amplifier, set_data_from_color_index,
            // minecraft:set_*. On garde l'item + count tels quels.
            _ => {
                let _ = item_name; // silence
            }
        }
    }
    count
}

fn pick_weighted_entry<'a, R: Rng>(entries: &'a [RawEntry], rng: &mut R) -> Option<&'a RawEntry> {
    let total: i32 = entries.iter().map(|e| e.weight.unwrap_or(1).max(0)).sum();
    if total <= 0 {
        return None;
    }
    let mut roll = rng.gen_range(0..total);
    for entry in entries {
        let w = entry.weight.unwrap_or(1).max(0);
        if roll < w {
            return Some(entry);
        }
        roll -= w;
    }
    entries.last()
}

/// Rolle la loot table pour une entité (format `minecraft:zombie`).
/// Retourne la liste de drops.
pub fn roll_entity_loot(entity_name: &str, ctx: LootContext) -> LootDrops {
    let mut rng = rand::thread_rng();
    let Some(table) = ENTITY_LOOT.get(entity_name) else {
        return Vec::new();
    };

    let mut drops: LootDrops = Vec::new();
    for pool in &table.pools {
        // Check conditions du pool.
        let mut pool_ok = true;
        for c in &pool.conditions {
            if !check_condition(c, &ctx, &mut rng) {
                pool_ok = false;
                break;
            }
        }
        if !pool_ok {
            continue;
        }

        // Nombre de rolls.
        let rolls = pool.rolls.as_ref().map(|r| r.roll(&mut rng)).unwrap_or(1);
        for _ in 0..rolls.max(0) {
            let Some(entry) = pick_weighted_entry(&pool.entries, &mut rng) else {
                continue;
            };
            if entry.entry_type != "item" {
                continue;
            }
            let Some(name) = entry.name.as_deref() else {
                continue;
            };
            let base_count = entry
                .count
                .as_ref()
                .map(|c| c.roll(&mut rng).max(0) as u32)
                .unwrap_or(1);
            let final_count = apply_functions(&entry.functions, name, base_count, &ctx, &mut rng);
            if final_count == 0 {
                continue;
            }
            drops.push((name.to_string(), final_count));
        }
    }

    drops
}

static ENTITY_LOOT_JSON: LazyLock<HashMap<String, serde_json::Value>> =
    LazyLock::new(|| serde_json::from_str(ENTITIES_JSON).expect("valid entities.json loot data"));

/// Table d'entité brute (`minecraft:skeleton_gear`), pour les lecteurs qui ont besoin de tout son
/// contenu (paliers, pools imbriquées dans une entrée) : l'équipement des mobs.
pub fn entity_table_json(name: &str) -> Option<&'static serde_json::Value> {
    ENTITY_LOOT_JSON.get(name)
}

pub fn has_loot_table(entity_name: &str) -> bool {
    ENTITY_LOOT.contains_key(entity_name)
}

pub fn entity_count() -> usize {
    ENTITY_LOOT.len()
}

/// Rolle la loot table d'un coffre vanilla (ex. `minecraft:simple_dungeon`).
pub fn roll_chest_loot(chest_name: &str) -> LootDrops {
    roll_chest_loot_with(chest_name, &mut rand::thread_rng())
}

/// Comme [`roll_chest_loot`] mais avec un RNG fourni → permet un tirage **déterministe**
/// (ex. butin de structure seedé par la position + la graine du monde).
pub fn roll_chest_loot_with<R: Rng>(chest_name: &str, rng: &mut R) -> LootDrops {
    roll_container_entries(CHEST_LOOT.get(chest_name), rng)
        .into_iter()
        .filter_map(|(entry, count)| Some((entry.name.clone()?, count)))
        .collect()
}

/// Butin d'un coffre en objets complets : les fonctions qui changent l'objet lui-même (`enchant_with_levels`,
/// `enchant_randomly`) sont appliquées, ce que la liste (nom, nombre) de [`roll_chest_loot_with`] ne garde pas.
pub fn roll_chest_items_with<R: Rng>(
    chest_name: &str,
    rng: &mut R,
) -> Vec<mc_rs_proto::packets::player::ItemStack> {
    roll_container_items_with("chests", chest_name, rng)
}

/// Chemin de BDS d'une table de conteneur (`loot_tables/chests/shipwreck.json`), depuis ce chemin, le nom de Java
/// (`minecraft:chests/shipwreck`) ou le nom court de mc-rs (`minecraft:shipwreck`, catégorie `chests`).
pub fn container_table_path(table: &str) -> String {
    let path = table
        .trim_start_matches("loot_tables/")
        .trim_start_matches("minecraft:")
        .trim_end_matches(".json");
    if ["chests/", "dispensers/", "pots/"]
        .iter()
        .any(|c| path.starts_with(c))
    {
        format!("loot_tables/{path}.json")
    } else {
        format!("loot_tables/chests/{path}.json")
    }
}

/// Remplit les cases `items` avec la table `table`, tirée avec la graine `seed` : chaque objet va dans une case
/// vide tirée au hasard (huit essais).
///
/// shortcut: tirage de mc-rs (générateur `StdRng` de la graine), pas celui de BDS ; à reprendre avec le port des
/// tables de butin de BDS.
pub fn fill_container(
    items: &mut [mc_rs_proto::packets::player::ItemStack],
    table: &str,
    seed: u32,
) {
    use rand::{RngCore, SeedableRng};
    let path = container_table_path(table);
    let path = path
        .trim_start_matches("loot_tables/")
        .trim_end_matches(".json");
    let (category, name) = path.split_once('/').unwrap_or(("chests", path));
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed as u64);
    // Objets complets : enchant_with_levels et enchant_randomly de la table appliqués (livres, armes, armures).
    let drops = roll_container_items_with(category, &format!("minecraft:{name}"), &mut rng);
    if items.is_empty() {
        return;
    }
    for item in drops {
        for _ in 0..8 {
            let s = (rng.next_u32() as usize) % items.len();
            if items[s].is_air() {
                items[s] = item;
                break;
            }
        }
    }
}

/// Comme [`roll_chest_items_with`], pour une table de conteneur de la catégorie `chests`, `dispensers` ou `pots`
/// (`loot_tables/<catégorie>/...` de BDS) : distributeurs et pots décorés des chambres d'épreuves.
pub fn roll_container_items_with<R: Rng>(
    category: &str,
    name: &str,
    rng: &mut R,
) -> Vec<mc_rs_proto::packets::player::ItemStack> {
    let table = match category {
        "chests" => CHEST_LOOT.get(name),
        "dispensers" => DISPENSERS_LOOT.get(name),
        "pots" => POTS_LOOT.get(name),
        _ => None,
    };
    let mut items = Vec::new();
    for (entry, count) in roll_container_entries(table, rng) {
        let Some(name) = entry.name.as_deref() else {
            continue;
        };
        let Some(mut item) =
            crate::block::world::item_stack(name, count.min(u16::MAX as u32) as u16)
        else {
            continue;
        };
        for f in &entry.functions {
            item = apply_item_function(f, item, rng);
        }
        items.push(item);
    }
    items
}

/// Fonction de butin qui modifie l'objet (enchantements, algorithme de la table d'enchantement,
/// `station::enchanting`). Les autres fonctions laissent l'objet tel quel.
fn apply_item_function<R: Rng>(
    f: &RawFunction,
    item: mc_rs_proto::packets::player::ItemStack,
    rng: &mut R,
) -> mc_rs_proto::packets::player::ItemStack {
    let treasure = f.treasure.unwrap_or(false);
    match f.function.trim_start_matches("minecraft:") {
        "enchant_with_levels" => {
            let levels = f.levels.as_ref().map_or(0, |l| l.roll(rng));
            crate::station::enchanting::enchant_with_levels(&item, levels, treasure, rng)
        }
        "enchant_randomly" => crate::station::enchanting::enchant_randomly(&item, treasure, rng),
        _ => item,
    }
}

/// Tirage des entrées d'une table de conteneur, avec leur nombre.
fn roll_container_entries<R: Rng>(
    table: Option<&'static RawLootTable>,
    rng: &mut R,
) -> Vec<(&'static RawEntry, u32)> {
    let Some(table) = table else {
        return Vec::new();
    };

    let ctx = LootContext {
        killed_by_player: true, // coffres : conditions joueur toujours true
        ..Default::default()
    };
    let mut drops = Vec::new();
    for pool in &table.pools {
        let mut pool_ok = true;
        for c in &pool.conditions {
            if !check_condition(c, &ctx, rng) {
                pool_ok = false;
                break;
            }
        }
        if !pool_ok {
            continue;
        }
        let rolls = pool.rolls.as_ref().map_or(1, |r| r.roll(rng));
        for _ in 0..rolls.max(0) {
            let Some(entry) = pick_weighted_entry(&pool.entries, rng) else {
                continue;
            };
            if entry.entry_type != "item" {
                continue;
            }
            let Some(name) = entry.name.as_deref() else {
                continue;
            };
            let base_count = entry
                .count
                .as_ref()
                .map(|c| c.roll(rng).max(0) as u32)
                .unwrap_or(1);
            let final_count = apply_functions(&entry.functions, name, base_count, &ctx, rng);
            if final_count == 0 {
                continue;
            }
            drops.push((entry, final_count));
        }
    }
    drops
}

pub fn chest_count() -> usize {
    CHEST_LOOT.len()
}

/// Une table de ce nom existe, dans une catégorie ou une autre.
pub fn table_exists(table_name: &str) -> bool {
    [
        &*ENTITY_LOOT,
        &*CHEST_LOOT,
        &*EQUIPMENT_LOOT,
        &*GAMEPLAY_LOOT,
        &*DISPENSERS_LOOT,
        &*POTS_LOOT,
        &*SPAWNERS_LOOT,
    ]
    .iter()
    .any(|dict| dict.contains_key(table_name))
}

/// Roll générique — cherche la table dans toutes les catégories.
pub fn roll_any(table_name: &str) -> LootDrops {
    for dict in [
        &*ENTITY_LOOT,
        &*CHEST_LOOT,
        &*EQUIPMENT_LOOT,
        &*GAMEPLAY_LOOT,
        &*DISPENSERS_LOOT,
        &*POTS_LOOT,
        &*SPAWNERS_LOOT,
    ] {
        if dict.contains_key(table_name) {
            return roll_table_generic(dict, table_name);
        }
    }
    Vec::new()
}

fn roll_table_generic(dict: &HashMap<String, RawLootTable>, table_name: &str) -> LootDrops {
    let mut rng = rand::thread_rng();
    let Some(table) = dict.get(table_name) else {
        return Vec::new();
    };
    let ctx = LootContext {
        killed_by_player: true,
        ..Default::default()
    };
    let mut drops: LootDrops = Vec::new();
    for pool in &table.pools {
        let mut pool_ok = true;
        for c in &pool.conditions {
            if !check_condition(c, &ctx, &mut rng) {
                pool_ok = false;
                break;
            }
        }
        if !pool_ok {
            continue;
        }
        let rolls = pool.rolls.as_ref().map(|r| r.roll(&mut rng)).unwrap_or(1);
        for _ in 0..rolls.max(0) {
            let Some(entry) = pick_weighted_entry(&pool.entries, &mut rng) else {
                continue;
            };
            if entry.entry_type != "item" {
                continue;
            }
            let Some(name) = entry.name.as_deref() else {
                continue;
            };
            let base_count = entry
                .count
                .as_ref()
                .map(|c| c.roll(&mut rng).max(0) as u32)
                .unwrap_or(1);
            let final_count = apply_functions(&entry.functions, name, base_count, &ctx, &mut rng);
            if final_count == 0 {
                continue;
            }
            drops.push((name.to_string(), final_count));
        }
    }
    drops
}

pub fn total_table_count() -> usize {
    ENTITY_LOOT.len()
        + CHEST_LOOT.len()
        + EQUIPMENT_LOOT.len()
        + GAMEPLAY_LOOT.len()
        + DISPENSERS_LOOT.len()
        + POTS_LOOT.len()
        + SPAWNERS_LOOT.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looting_enchant_increases_existing_stack_and_respects_limit() {
        use rand::SeedableRng;

        let ctx = LootContext {
            killed_by_player: true,
            looting_level: 3,
            ..Default::default()
        };
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        let mut function: RawFunction =
            serde_json::from_str(r#"{"function":"looting_enchant","count":{"min":0,"max":1}}"#)
                .unwrap();
        let item = "minecraft:arrow";
        let rolls: std::collections::BTreeSet<_> = (0..100)
            .map(|_| apply_functions(std::slice::from_ref(&function), item, 1, &ctx, &mut rng))
            .collect();
        assert_eq!(rolls.into_iter().collect::<Vec<_>>(), vec![1, 2, 3, 4]);
        assert_eq!(
            apply_functions(std::slice::from_ref(&function), item, 0, &ctx, &mut rng),
            0
        );
        function.limit = Some(1);
        assert_eq!(apply_functions(&[function], item, 1, &ctx, &mut rng), 1);
    }

    #[test]
    fn set_count_truncates_fractional_bounds_before_looting_rounds() {
        use rand::SeedableRng;

        let ctx = LootContext {
            looting_level: 3,
            ..Default::default()
        };
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        let item = "minecraft:redstone";
        let functions: Vec<RawFunction> = serde_json::from_str(
            r#"[{"function":"set_count","count":{"min":1.9,"max":3.1}},
                {"function":"looting_enchant","count":{"min":0.5,"max":0.5}}]"#,
        )
        .unwrap();
        let counts: std::collections::BTreeSet<_> = (0..100)
            .map(|_| apply_functions(&functions, item, 1, &ctx, &mut rng))
            .collect();
        assert_eq!(counts, [3, 4, 5].into());

        let functions: Vec<RawFunction> = serde_json::from_str(
            r#"[{"function":"set_count","count":0.5},
                {"function":"looting_enchant","count":0.5}]"#,
        )
        .unwrap();
        assert_eq!(apply_functions(&functions, item, 1, &ctx, &mut rng), 0);
    }

    #[test]
    fn rare_loot_chance_increases_with_looting_level() {
        let condition: RawCondition = serde_json::from_str(
            r#"{"condition":"random_chance_with_looting","chance":0.025,"looting_multiplier":0.01}"#,
        )
        .unwrap();
        let mut rng = rand::rngs::mock::StepRng::new(0x0a3d_70a4, 0);
        for (looting_level, expected) in [(0, false), (1, false), (3, true)] {
            let ctx = LootContext {
                killed_by_player: true,
                looting_level,
                ..Default::default()
            };
            assert_eq!(check_condition(&condition, &ctx, &mut rng), expected);
        }
    }

    #[test]
    fn chest_books_get_enchanted() {
        // Butin d'une mine abandonnée : le livre (`enchant_randomly`) sort enchanté.
        use rand::SeedableRng;
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let mut books = 0;
        for _ in 0..300 {
            for item in roll_chest_items_with("minecraft:abandoned_mineshaft", &mut rng) {
                let name = crate::item_registry::item_name_by_id(item.id).unwrap_or("");
                if name == "minecraft:enchanted_book" || name == "minecraft:book" {
                    assert_eq!(name, "minecraft:enchanted_book");
                    assert!(crate::enchantments::has_enchantments(&item));
                    books += 1;
                }
            }
        }
        assert!(books > 0);
    }

    #[test]
    fn zombie_has_loot_table() {
        assert!(has_loot_table("minecraft:zombie"));
    }

    #[test]
    fn zombie_drops_rotten_flesh_eventually() {
        let ctx = LootContext {
            killed_by_player: true,
            ..Default::default()
        };
        let mut found = false;
        for _ in 0..200 {
            let drops = roll_entity_loot("minecraft:zombie", ctx);
            if drops.iter().any(|(n, _)| n == "minecraft:rotten_flesh") {
                found = true;
                break;
            }
        }
        assert!(found);
    }

    #[test]
    fn skeleton_loot_table_exists() {
        assert!(has_loot_table("minecraft:skeleton"));
    }

    #[test]
    fn nonexistent_entity_empty_drops() {
        let drops = roll_entity_loot("minecraft:foobar", LootContext::default());
        assert!(drops.is_empty());
    }

    #[test]
    fn chest_loot_tables_load() {
        assert!(chest_count() > 20);
    }

    #[test]
    fn all_categories_loaded() {
        assert!(total_table_count() > 150);
    }

    #[test]
    fn simple_dungeon_chest_drops_something() {
        let mut found = false;
        for _ in 0..50 {
            let drops = roll_chest_loot("minecraft:simple_dungeon");
            if !drops.is_empty() {
                found = true;
                break;
            }
        }
        assert!(found);
    }
}

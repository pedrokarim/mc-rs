//! Tables de butin de BDS (hors blocs) : `data/loot_tables/<catégorie>.json`, recopiées du pack vanilla de BDS
//! 1.26.70.3 par `scripts/dev/build_loot_tables.py`. Une table s'adresse par son chemin dans le pack
//! (`loot_tables/chests/village/village_armorer.json`, ou `chests/village/village_armorer`), comme dans `/loot` et
//! les entrées `loot_table` des tables elles-mêmes.
//!
//! Format (Mojang) :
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
//!
//! Tirage mesuré contre BDS par la suite `butin` du banc de parité (`scripts/dev/loot_suite.py`) : chaque table
//! tirée quelques centaines de fois par `/loot spawn` sur les deux serveurs, objets et enchantements comparés en
//! fréquence.

use std::collections::HashMap;
use std::sync::LazyLock;

use mc_rs_proto::packets::player::ItemStack;
use rand::Rng;
use serde::Deserialize;

/// Catégories de tables, dossiers de `loot_tables/` ; `root` porte les tables à la racine (`empty`).
const CATEGORIES: [(&str, &str); 9] = [
    (
        "entities",
        include_str!("../data/loot_tables/entities.json"),
    ),
    ("chests", include_str!("../data/loot_tables/chests.json")),
    ("barrels", include_str!("../data/loot_tables/barrels.json")),
    (
        "equipment",
        include_str!("../data/loot_tables/equipment.json"),
    ),
    (
        "gameplay",
        include_str!("../data/loot_tables/gameplay.json"),
    ),
    (
        "dispensers",
        include_str!("../data/loot_tables/dispensers.json"),
    ),
    ("pots", include_str!("../data/loot_tables/pots.json")),
    (
        "spawners",
        include_str!("../data/loot_tables/spawners.json"),
    ),
    ("root", include_str!("../data/loot_tables/root.json")),
];

/// Profondeur maximale des tables imbriquées (entrées `loot_table`).
const MAX_DEPTH: u8 = 8;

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

impl IntOrRange {
    /// Tirage réel : plage uniforme, `set_damage` (fraction de durabilité restante).
    fn roll_f32<R: Rng>(&self, rng: &mut R) -> f32 {
        match *self {
            IntOrRange::Int(v) => v as f32,
            IntOrRange::Float(v) => v,
            IntOrRange::Range { min, max } if max > min => rng.gen_range(min..=max),
            IntOrRange::Range { min, .. } => min,
        }
    }
}

#[derive(Deserialize, Debug, Clone)]
struct RawFunction {
    function: String,
    /// `enchant_random_gear` : chance d'enchanter, avant le facteur de difficulté locale.
    #[serde(default)]
    chance: Option<f32>,
    #[serde(default)]
    count: Option<IntOrRange>,
    /// `set_count`, `set_damage` : ajoute au lieu de remplacer.
    #[serde(default)]
    add: bool,
    #[serde(default)]
    limit: Option<u32>,
    #[serde(default)]
    levels: Option<IntOrRange>,
    /// `enchant_with_levels`, `enchant_randomly` : enchantements de trésor permis.
    #[serde(default)]
    treasure: Option<bool>,
    #[serde(default)]
    damage: Option<IntOrRange>,
    #[serde(default)]
    data: Option<IntOrRange>,
    /// `random_aux_value`.
    #[serde(default)]
    values: Option<IntOrRange>,
    /// `set_ominous_bottle_amplifier`.
    #[serde(default)]
    amplifier: Option<IntOrRange>,
    /// `set_potion` : nom de la potion.
    #[serde(default)]
    id: Option<String>,
    /// `specific_enchants` : noms, ou `{id, level}` (niveau fixe ou plage `[min, max]`).
    #[serde(default)]
    enchants: Vec<serde_json::Value>,
    /// `enchant_book_for_trading`.
    #[serde(default)]
    enchantments: Vec<BookEnchantment>,
    /// `set_stew_effect`.
    #[serde(default)]
    effects: Vec<StewEffect>,
    /// `furnace_smelt` : conditions de la cuisson.
    #[serde(default)]
    conditions: Vec<RawCondition>,
    /// `set_armor_trim`.
    #[serde(default)]
    material: Option<String>,
    #[serde(default)]
    pattern: Option<String>,
    /// `set_banner_details` : type de bannière (1 : bannière sinistre).
    #[serde(default, rename = "type")]
    banner_type: Option<i32>,
    /// `exploration_map`.
    #[serde(default)]
    destination: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
struct BookEnchantment {
    name: String,
    min: u8,
    max: u8,
}

#[derive(Deserialize, Debug, Clone)]
struct StewEffect {
    id: i32,
}

#[derive(Deserialize, Debug, Clone)]
struct RawCondition {
    condition: String,
    #[serde(default)]
    chance: Option<f32>,
    #[serde(default)]
    looting_multiplier: Option<f32>,
    /// `random_difficulty_chance` : chance par difficulté, `default_chance` pour celles qui manquent.
    #[serde(default)]
    default_chance: Option<f32>,
    #[serde(default)]
    peaceful: Option<f32>,
    #[serde(default)]
    easy: Option<f32>,
    #[serde(default)]
    normal: Option<f32>,
    #[serde(default)]
    hard: Option<f32>,
    /// `random_regional_difficulty_chance`.
    #[serde(default)]
    max_chance: Option<f32>,
    /// `entity_properties` : `{"on_fire": true}`.
    #[serde(default)]
    properties: Option<serde_json::Value>,
    /// `biome_has_tag` : tag cherché, et `!=` pour l'exclure.
    #[serde(default)]
    tag: Option<String>,
    #[serde(default)]
    operator: Option<String>,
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
    #[serde(default)]
    conditions: Vec<RawCondition>,
    /// Pools tirées en plus quand l'entrée sort (ensembles d'armure des mobs).
    #[serde(default)]
    pools: Vec<RawPool>,
}

#[derive(Deserialize, Debug, Clone)]
struct RawTiers {
    initial_range: i32,
    #[serde(default)]
    bonus_rolls: i32,
    #[serde(default)]
    bonus_chance: f32,
}

#[derive(Deserialize, Debug, Clone)]
struct RawPool {
    #[serde(default)]
    rolls: Option<IntOrRange>,
    #[serde(default)]
    conditions: Vec<RawCondition>,
    #[serde(default)]
    entries: Vec<RawEntry>,
    /// Pool à paliers (équipement des mobs) : une entrée choisie par son rang.
    #[serde(default)]
    tiers: Option<RawTiers>,
}

#[derive(Deserialize, Debug, Clone)]
struct RawLootTable {
    #[serde(default)]
    pools: Vec<RawPool>,
}

/// Contexte du tirage, pour les conditions et les fonctions qui dépendent de la victime ou du monde.
#[derive(Debug, Clone, Copy, Default)]
pub struct LootContext {
    pub killed_by_player: bool,
    pub killed_by_pet: bool,
    pub is_baby: bool,
    pub on_fire: bool,
    pub looting_level: u32,
    /// Difficulté du monde (0 paisible à 3 difficile) ; `None` : normale.
    pub difficulty: Option<u8>,
    /// Tags du biome du lieu du tirage (`biome_has_tag`), vides sans lieu.
    pub biome_tags: &'static [String],
    /// Lieu du tirage (x, z), d'où une carte d'exploration cherche sa structure ; `None` sans lieu.
    pub origin: Option<[i32; 2]>,
}

/// Résultat d'un roll — liste d'(item_name, count).
pub type LootDrops = Vec<(String, u32)>;

static TABLES: LazyLock<HashMap<&'static str, HashMap<String, RawLootTable>>> =
    LazyLock::new(|| {
        CATEGORIES
            .iter()
            .map(|(category, json)| {
                let tables = serde_json::from_str(json)
                    .unwrap_or_else(|e| panic!("data/loot_tables/{category}.json : {e}"));
                (*category, tables)
            })
            .collect()
    });

fn category(name: &str) -> &'static HashMap<String, RawLootTable> {
    static EMPTY: LazyLock<HashMap<String, RawLootTable>> = LazyLock::new(HashMap::new);
    TABLES.get(name).unwrap_or(&EMPTY)
}

/// Chemin d'une table dans le pack (`chests/village/village_armorer`), depuis ce chemin, sa forme complète
/// (`loot_tables/chests/….json`) ou le nom de Java (`minecraft:chests/…`) ; `None` si aucune table ne porte ce
/// chemin.
pub fn table_path(name: &str) -> Option<String> {
    let rel = name
        .trim_start_matches("minecraft:")
        .trim_start_matches("loot_tables/")
        .trim_end_matches(".json");
    locate(rel).map(|_| rel.to_string())
}

fn locate(rel: &str) -> Option<&'static RawLootTable> {
    if let Some((cat, rest)) = rel.split_once('/') {
        if let Some(table) = TABLES
            .get(cat)
            .and_then(|tables| tables.get(&format!("minecraft:{rest}")))
        {
            return Some(table);
        }
    }
    category("root").get(&format!("minecraft:{rel}"))
}

fn locate_path(path: &str) -> Option<&'static RawLootTable> {
    locate(
        path.trim_start_matches("minecraft:")
            .trim_start_matches("loot_tables/")
            .trim_end_matches(".json"),
    )
}

fn difficulty_chance(cond: &RawCondition, ctx: &LootContext) -> f32 {
    let specific = match ctx.difficulty.unwrap_or(2) {
        0 => cond.peaceful,
        1 => cond.easy,
        2 => cond.normal,
        _ => cond.hard,
    };
    specific
        .or(cond.default_chance)
        .or(cond.chance)
        .unwrap_or(0.0)
}

fn check_condition<R: Rng>(cond: &RawCondition, ctx: &LootContext, rng: &mut R) -> bool {
    match cond.condition.as_str() {
        "killed_by_player" => ctx.killed_by_player,
        "killed_by_player_or_pets" => ctx.killed_by_player || ctx.killed_by_pet,
        "is_baby" => ctx.is_baby,
        "on_fire" | "entity_on_fire" => ctx.on_fire,
        "entity_properties" => cond
            .properties
            .as_ref()
            .and_then(|p| p.get("on_fire"))
            .and_then(serde_json::Value::as_bool)
            .is_some_and(|want| want == ctx.on_fire),
        "random_chance" => rng.gen::<f32>() < cond.chance.unwrap_or(0.0),
        "random_chance_with_looting" => {
            let chance = cond.chance.unwrap_or(0.0)
                + cond.looting_multiplier.unwrap_or(0.0) * ctx.looting_level as f32;
            rng.gen::<f32>() < chance
        }
        "random_difficulty_chance" => rng.gen::<f32>() < difficulty_chance(cond, ctx),
        // Facteur de difficulté locale relevé sur BDS pour l'équipement des mobs (`mob_equipment`).
        "random_regional_difficulty_chance" => {
            let factor =
                crate::mob_equipment::regional_factor(i32::from(ctx.difficulty.unwrap_or(2)));
            rng.gen::<f32>() < cond.max_chance.unwrap_or(0.0) * factor
        }
        // Coffre commun du camp abandonné : pas de carte du camp de son propre biome (`operator` `!=`).
        "biome_has_tag" => {
            let has = cond
                .tag
                .as_deref()
                .is_some_and(|tag| ctx.biome_tags.iter().any(|t| t == tag));
            match cond.operator.as_deref() {
                Some("!=" | "not") => !has,
                _ => has,
            }
        }
        // Conditions sur l'entité (killed_by_entity, has_variant, has_mark_variant,
        // passenger_of_entity, bool_property…) : sans victime ni lieu dans le contexte, la condition échoue.
        _ => false,
    }
}

fn pick_weighted_entry<'a, R: Rng>(entries: &[&'a RawEntry], rng: &mut R) -> Option<&'a RawEntry> {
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
    entries.last().copied()
}

fn roll_table<R: Rng>(
    table: &RawLootTable,
    ctx: &LootContext,
    rng: &mut R,
    out: &mut Vec<ItemStack>,
    depth: u8,
) {
    for pool in &table.pools {
        roll_pool(pool, ctx, rng, out, depth);
    }
}

fn roll_pool<R: Rng>(
    pool: &RawPool,
    ctx: &LootContext,
    rng: &mut R,
    out: &mut Vec<ItemStack>,
    depth: u8,
) {
    if !pool.conditions.iter().all(|c| check_condition(c, ctx, rng)) {
        return;
    }
    if let Some(tiers) = &pool.tiers {
        let mut tier = rng.gen_range(1..=tiers.initial_range.max(1));
        for _ in 0..tiers.bonus_rolls.max(0) {
            if rng.gen::<f32>() < tiers.bonus_chance {
                tier += 1;
            }
        }
        if let Some(entry) = pool.entries.get(tier as usize - 1) {
            roll_entry(entry, ctx, rng, out, depth);
        }
        return;
    }
    let rolls = pool.rolls.as_ref().map_or(1, |r| r.roll(rng));
    for _ in 0..rolls.max(0) {
        let candidates: Vec<&RawEntry> = pool
            .entries
            .iter()
            .filter(|e| e.conditions.iter().all(|c| check_condition(c, ctx, rng)))
            .collect();
        if let Some(entry) = pick_weighted_entry(&candidates, rng) {
            roll_entry(entry, ctx, rng, out, depth);
        }
    }
}

fn roll_entry<R: Rng>(
    entry: &RawEntry,
    ctx: &LootContext,
    rng: &mut R,
    out: &mut Vec<ItemStack>,
    depth: u8,
) {
    match entry.entry_type.as_str() {
        "loot_table" => {
            if depth < MAX_DEPTH {
                if let Some(table) = entry.name.as_deref().and_then(locate_path) {
                    roll_table(table, ctx, rng, out, depth + 1);
                }
            }
        }
        "item" => {
            if let Some(stack) = make_item(entry, ctx, rng) {
                push_split(out, stack);
            }
            for pool in &entry.pools {
                roll_pool(pool, ctx, rng, out, depth);
            }
        }
        _ => {}
    }
}

/// Objet d'une table : l'identifiant est mis à jour comme ceux des anciennes sauvegardes (`horsearmoriron`,
/// `appleEnchanted`, `dye` avec sa valeur de données).
fn resolve_stack(name: &str, meta: i32) -> Option<ItemStack> {
    let (name, meta) = crate::item_upgrade::upgrade_since(name, meta, 0);
    let id = crate::item_registry::network_id(&name)?;
    let block = crate::inventory::item_to_block(id).map_or(0, |b| b as i32);
    let mut stack = ItemStack::new(id, 1, block);
    stack.meta = meta.max(0) as u32;
    Some(stack)
}

fn make_item<R: Rng>(entry: &RawEntry, ctx: &LootContext, rng: &mut R) -> Option<ItemStack> {
    let name = entry.name.as_deref()?;
    let mut meta = 0;
    let mut count = entry.count.as_ref().map_or(1, |c| c.roll(rng));
    let mut stack: Option<ItemStack> = None;
    for f in &entry.functions {
        let kind = f.function.trim_start_matches("minecraft:");
        let new_meta = match kind {
            "set_count" => {
                if let Some(c) = &f.count {
                    // BDS tronque aussi les bornes avant le tirage entier.
                    let v = c.roll_with(rng, f32::trunc);
                    count = if f.add { count + v } else { v };
                }
                None
            }
            "looting_enchant" => {
                if count > 0 && ctx.looting_level > 0 {
                    if let Some(c) = &f.count {
                        count += c.roll_looting_bonus(ctx.looting_level, rng);
                        if let Some(limit) = f.limit {
                            count = count.min(limit as i32);
                        }
                    }
                }
                None
            }
            "set_data" => f.data.as_ref().map(|d| d.roll_with(rng, f32::trunc)),
            "random_aux_value" => f.values.as_ref().map(|d| d.roll_with(rng, f32::trunc)),
            "set_ominous_bottle_amplifier" => {
                f.amplifier.as_ref().map(|d| d.roll_with(rng, f32::trunc))
            }
            // La flèche à effet porte l'identifiant de la potion plus un (0 est la flèche simple) : relevé sur BDS
            // 1.26.70.3, `spawners/trial_chamber/items_to_drop_when_ominous`.
            "set_potion" => f.id.as_deref().and_then(|potion| potion_aux(name, potion)),
            "set_stew_effect" if !f.effects.is_empty() => {
                Some(f.effects[rng.gen_range(0..f.effects.len())].id)
            }
            _ => {
                if stack.is_none() {
                    stack = Some(resolve_stack(name, meta)?);
                }
                let current = stack.take()?;
                stack = Some(apply_item_function(f, current, ctx, rng));
                None
            }
        };
        if let Some(m) = new_meta {
            meta = m;
            if let Some(s) = stack.as_mut() {
                s.meta = m.max(0) as u32;
            }
        }
    }
    if count <= 0 {
        return None;
    }
    let mut stack = match stack {
        Some(s) => s,
        None => resolve_stack(name, meta)?,
    };
    stack.count = count.min(i32::from(u16::MAX)) as u16;
    Some(stack)
}

/// Range une pile tirée en piles de la taille maximale de l'objet. BDS 1.26.70.3 (suites `butin-*`) sort une potion
/// par pile pour `set_count` 2 à 5 (`dispensers/trial_chambers/chamber`), mais garde les gâteaux de
/// `chests/trial_chambers/intersection` en une pile de 1 à 4.
// shortcut: exception du gâteau seule, la règle de BDS reste inconnue (potions et gâteau sont les seuls objets qui
// ne s'empilent pas tirés à plus d'un dans les 212 tables) ; à revoir si une table en ajoute un autre.
fn push_split(out: &mut Vec<ItemStack>, stack: ItemStack) {
    if crate::item_registry::item_name_by_id(stack.id) == Some("minecraft:cake") {
        out.push(stack);
        return;
    }
    let max = crate::player::items::max_stack(&stack).max(1);
    let mut left = stack.count;
    while left > 0 {
        let mut part = stack.clone();
        part.count = left.min(max);
        left -= part.count;
        out.push(part);
    }
}

/// Identifiant de potion de `set_potion` (`PotionTypeIds` de PMMP, suivis des potions de 1.21).
/// Valeur auxiliaire de `item` pour la potion `potion` (fonction `set_potion` des tables de butin et d'échange) :
/// l'identifiant de la potion, plus un pour une flèche (BDS 1.26.70.3 : flèche de lenteur 18, de dégâts 24 chez le
/// flécheur, suite `echanges`).
pub fn potion_aux(item: &str, potion: &str) -> Option<i32> {
    let id = potion_id(potion)?;
    Some(if item.trim_start_matches("minecraft:") == "arrow" {
        id + 1
    } else {
        id
    })
}

fn potion_id(name: &str) -> Option<i32> {
    const NAMES: [&str; 47] = [
        "water",
        "mundane",
        "long_mundane",
        "thick",
        "awkward",
        "nightvision",
        "long_nightvision",
        "invisibility",
        "long_invisibility",
        "leaping",
        "long_leaping",
        "strong_leaping",
        "fire_resistance",
        "long_fire_resistance",
        "swiftness",
        "long_swiftness",
        "strong_swiftness",
        "slowness",
        "long_slowness",
        "water_breathing",
        "long_water_breathing",
        "healing",
        "strong_healing",
        "harming",
        "strong_harming",
        "poison",
        "long_poison",
        "strong_poison",
        "regeneration",
        "long_regeneration",
        "strong_regeneration",
        "strength",
        "long_strength",
        "strong_strength",
        "weakness",
        "long_weakness",
        "wither",
        "turtle_master",
        "long_turtle_master",
        "strong_turtle_master",
        "slow_falling",
        "long_slow_falling",
        "strong_slowness",
        "wind_charged",
        "weaving",
        "oozing",
        "infested",
    ];
    let name = name
        .trim_start_matches("minecraft:")
        .replace("night_vision", "nightvision");
    NAMES.iter().position(|n| *n == name).map(|i| i as i32)
}

/// Fonction de butin qui modifie l'objet lui-même : enchantements (algorithme de la table d'enchantement,
/// `station::enchanting`), usure, garniture, bannière, cuisson.
fn apply_item_function<R: Rng>(
    f: &RawFunction,
    item: ItemStack,
    ctx: &LootContext,
    rng: &mut R,
) -> ItemStack {
    use crate::enchantments::{EnchantmentInstance, EnchantmentKind};
    let treasure = f.treasure.unwrap_or(false);
    match f.function.trim_start_matches("minecraft:") {
        "enchant_with_levels" => {
            let levels = f.levels.as_ref().map_or(0, |l| l.roll(rng));
            crate::station::enchanting::enchant_with_levels(&item, levels, treasure, rng)
        }
        "enchant_randomly" => crate::station::enchanting::enchant_randomly(&item, treasure, rng),
        "specific_enchants" => {
            let chosen: Vec<EnchantmentInstance> = f
                .enchants
                .iter()
                .filter_map(|e| {
                    let (id, level) = match e {
                        serde_json::Value::String(id) => (id.as_str(), 1),
                        serde_json::Value::Object(o) => {
                            let id = o.get("id")?.as_str()?;
                            let level = match o.get("level") {
                                Some(serde_json::Value::Array(range)) => {
                                    let lo = range.first()?.as_i64()? as u8;
                                    let hi = range.get(1)?.as_i64()? as u8;
                                    rng.gen_range(lo..=hi.max(lo))
                                }
                                Some(v) => v.as_i64()? as u8,
                                None => 1,
                            };
                            (id, level)
                        }
                        _ => return None,
                    };
                    Some(EnchantmentInstance {
                        kind: EnchantmentKind::from_name_or_id(id)?,
                        level,
                    })
                })
                .collect();
            crate::station::enchanting::enchant_item(&item, &chosen)
        }
        "enchant_book_for_trading" if !f.enchantments.is_empty() => {
            let pick = &f.enchantments[rng.gen_range(0..f.enchantments.len())];
            match EnchantmentKind::from_name_or_id(&pick.name) {
                Some(kind) => crate::station::enchanting::enchant_item(
                    &item,
                    &[EnchantmentInstance {
                        kind,
                        level: rng.gen_range(pick.min..=pick.max.max(pick.min)),
                    }],
                ),
                None => item,
            }
        }
        "set_damage" => {
            let mut item = item;
            if let (Some(max), Some(range)) =
                (crate::durability::max_durability(&item), f.damage.as_ref())
            {
                // Fraction de durabilité restante.
                let left = range.roll_f32(rng).clamp(0.0, 1.0);
                let damage = (max as f32 * (1.0 - left)).floor() as u32;
                crate::durability::set_damage(&mut item, damage.min(max));
            }
            item
        }
        "set_armor_trim" => {
            let mut item = item;
            if let (Some(material), Some(pattern)) = (&f.material, &f.pattern) {
                crate::item_extra_data::edit_nbt(&mut item, |nbt| {
                    let mut trim = mc_rs_nbt::NbtCompound::new();
                    trim.insert(
                        "Material".to_string(),
                        mc_rs_nbt::NbtTag::String(material.clone()),
                    );
                    trim.insert(
                        "Pattern".to_string(),
                        mc_rs_nbt::NbtTag::String(pattern.clone()),
                    );
                    nbt.insert("Trim".to_string(), mc_rs_nbt::NbtTag::Compound(trim));
                });
            }
            item
        }
        "set_banner_details" => {
            let mut item = item;
            if let Some(kind) = f.banner_type {
                crate::item_extra_data::edit_nbt(&mut item, |nbt| {
                    nbt.insert("Type".to_string(), mc_rs_nbt::NbtTag::Int(kind));
                });
            }
            item
        }
        "furnace_smelt" if f.conditions.iter().all(|c| check_condition(c, ctx, rng)) => {
            match crate::station::furnace::smelt_result(
                crate::block_entities::BlockEntityKind::Furnace,
                &item,
            ) {
                Some(mut cooked) => {
                    cooked.count = item.count;
                    cooked
                }
                None => item,
            }
        }
        // BDS 1.26.70.3 (suites `butin-*`) enchante dans `chance` × facteur de difficulté locale des cas : hache du
        // vindicateur 60 sur 300 pour 0,25, arc du squelette 22 sur 300 pour 0,1, en Normale (facteur 0,75). Niveaux
        // de Java (`Mob.enchantSpawnedWeapon`) : 5 + facteur × un tirage dans [0 ; 18[.
        "enchant_random_gear" => {
            let factor =
                crate::mob_equipment::regional_factor(i32::from(ctx.difficulty.unwrap_or(2)));
            if rng.gen::<f32>() < f.chance.unwrap_or(0.0) * factor {
                let levels = 5 + (factor * rng.gen_range(0..18) as f32) as i32;
                crate::station::enchanting::enchant_with_levels(&item, levels, false, rng)
            } else {
                item
            }
        }
        "exploration_map" => {
            let mut item = item;
            crate::map::make_exploration_map(
                &mut item,
                f.destination.as_deref().unwrap_or(""),
                ctx.origin,
            );
            item
        }
        // shortcut: set_data_from_color_index (mouton, mooshroom, bogged) laisse l'objet tel quel, faute de
        // couleur de l'entité dans `LootContext` ; à reprendre quand une table sera tirée avec son entité.
        _ => item,
    }
}

/// Tire une table et renvoie ses objets complets. `path` : chemin dans le pack (voir [`table_path`]).
pub fn roll_items<R: Rng>(path: &str, ctx: &LootContext, rng: &mut R) -> Vec<ItemStack> {
    let mut out = Vec::new();
    if let Some(table) = locate_path(path) {
        roll_table(table, ctx, rng, &mut out, 0);
    }
    out
}

/// Objets d'une table d'entité (`minecraft:zombie`, `entities/zombie`).
pub fn roll_entity_items<R: Rng>(entity: &str, ctx: &LootContext, rng: &mut R) -> Vec<ItemStack> {
    roll_items(&entity_path(entity), ctx, rng)
}

fn entity_path(entity: &str) -> String {
    let name = entity.trim_start_matches("minecraft:");
    if name.starts_with("entities/") {
        name.to_string()
    } else {
        format!("entities/{name}")
    }
}

/// Butin d'une entité en (nom, nombre) : objets de [`roll_entity_items`] sans leurs données.
pub fn roll_entity_loot(entity_name: &str, ctx: LootContext) -> LootDrops {
    roll_entity_items(entity_name, &ctx, &mut rand::thread_rng())
        .into_iter()
        .filter_map(|s| {
            let name = crate::item_registry::item_name_by_id(s.id)?;
            Some((name.to_string(), u32::from(s.count)))
        })
        .collect()
}

pub fn has_loot_table(entity_name: &str) -> bool {
    locate(&entity_path(entity_name)).is_some()
}

pub fn entity_count() -> usize {
    category("entities").len()
}

/// Rolle la loot table d'un coffre vanilla (ex. `minecraft:simple_dungeon`).
pub fn roll_chest_loot(chest_name: &str) -> LootDrops {
    roll_chest_loot_with(chest_name, &mut rand::thread_rng())
}

/// Comme [`roll_chest_loot`] mais avec un RNG fourni → permet un tirage **déterministe**
/// (ex. butin de structure seedé par la position + la graine du monde).
pub fn roll_chest_loot_with<R: Rng>(chest_name: &str, rng: &mut R) -> LootDrops {
    roll_chest_items_with(chest_name, rng)
        .into_iter()
        .filter_map(|s| {
            let name = crate::item_registry::item_name_by_id(s.id)?;
            Some((name.to_string(), u32::from(s.count)))
        })
        .collect()
}

/// Butin d'un coffre en objets complets (`minecraft:shipwreck` ou `chests/shipwreck`).
pub fn roll_chest_items_with<R: Rng>(chest_name: &str, rng: &mut R) -> Vec<ItemStack> {
    let path = container_table_path(chest_name);
    roll_items(&path, &container_context(), rng)
}

/// Contexte d'un conteneur : pas de victime ; les conditions « tué par un joueur » passent.
// shortcut: conteneur tiré sans les tags de son biome (`biome_has_tag` du coffre commun du camp abandonné le traite
// comme des plaines) ; à reprendre quand le monde générera les camps abandonnés.
fn container_context() -> LootContext {
    LootContext {
        killed_by_player: true,
        ..Default::default()
    }
}

/// Chemin de BDS d'une table de conteneur (`loot_tables/chests/shipwreck.json`), depuis ce chemin, le nom de Java
/// (`minecraft:chests/shipwreck`) ou le nom court de mc-rs (`minecraft:shipwreck`, catégorie `chests`).
pub fn container_table_path(table: &str) -> String {
    let path = table
        .trim_start_matches("loot_tables/")
        .trim_start_matches("minecraft:")
        .trim_end_matches(".json");
    if ["chests/", "dispensers/", "pots/", "barrels/"]
        .iter()
        .any(|c| path.starts_with(c))
    {
        format!("loot_tables/{path}.json")
    } else {
        format!("loot_tables/chests/{path}.json")
    }
}

/// Remplit les cases `items` avec la table `table`, tirée avec la graine `seed` : chaque objet va dans une case
/// vide tirée au hasard (huit essais).
///
/// shortcut: tirage de mc-rs (générateur `StdRng` de la graine), pas celui de BDS ; à reprendre avec le générateur
/// de BDS si un harnais compare le contenu d'un même coffre au tirage près.
pub fn fill_container(items: &mut [ItemStack], table: &str, seed: u32, origin: Option<[i32; 2]>) {
    use rand::{RngCore, SeedableRng};
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed as u64);
    let ctx = LootContext {
        origin,
        ..container_context()
    };
    let drops = roll_items(&container_table_path(table), &ctx, &mut rng);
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

/// Comme [`roll_chest_items_with`], pour une table de conteneur d'une catégorie donnée (`chests`, `dispensers`,
/// `pots`, `barrels`) : distributeurs et pots décorés des chambres d'épreuves.
pub fn roll_container_items_with<R: Rng>(
    category: &str,
    name: &str,
    rng: &mut R,
) -> Vec<ItemStack> {
    let name = name.trim_start_matches("minecraft:");
    roll_items(&format!("{category}/{name}"), &container_context(), rng)
}

pub fn chest_count() -> usize {
    category("chests").len()
}

/// Une table de ce nom existe (`minecraft:<nom>` dans une catégorie, ou chemin du pack).
pub fn table_exists(table_name: &str) -> bool {
    table_path(table_name).is_some()
        || TABLES
            .values()
            .any(|tables| tables.contains_key(table_name))
}

pub fn total_table_count() -> usize {
    TABLES.values().map(HashMap::len).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Objet d'une entrée de table, tiré avec ses fonctions.
    fn entry(json: &str) -> RawEntry {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn looting_enchant_increases_existing_stack_and_respects_limit() {
        use rand::SeedableRng;

        let ctx = LootContext {
            killed_by_player: true,
            looting_level: 3,
            ..Default::default()
        };
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        let looting = entry(
            r#"{"type":"item","name":"minecraft:arrow","functions":[{"function":"looting_enchant","count":{"min":0,"max":1}}]}"#,
        );
        let rolls: std::collections::BTreeSet<_> = (0..100)
            .map(|_| make_item(&looting, &ctx, &mut rng).unwrap().count)
            .collect();
        assert_eq!(rolls.into_iter().collect::<Vec<_>>(), vec![1, 2, 3, 4]);
        let none = entry(
            r#"{"type":"item","name":"minecraft:arrow","functions":[{"function":"set_count","count":0},{"function":"looting_enchant","count":{"min":0,"max":1}}]}"#,
        );
        assert!(make_item(&none, &ctx, &mut rng).is_none());
        let limited = entry(
            r#"{"type":"item","name":"minecraft:arrow","functions":[{"function":"looting_enchant","count":{"min":0,"max":1},"limit":1}]}"#,
        );
        assert_eq!(make_item(&limited, &ctx, &mut rng).unwrap().count, 1);
    }

    #[test]
    fn set_count_truncates_fractional_bounds_before_looting_rounds() {
        use rand::SeedableRng;

        let ctx = LootContext {
            looting_level: 3,
            ..Default::default()
        };
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        let fractional = entry(
            r#"{"type":"item","name":"minecraft:redstone","functions":[{"function":"set_count","count":{"min":1.9,"max":3.1}},
                {"function":"looting_enchant","count":{"min":0.5,"max":0.5}}]}"#,
        );
        let counts: std::collections::BTreeSet<_> = (0..100)
            .map(|_| make_item(&fractional, &ctx, &mut rng).unwrap().count)
            .collect();
        assert_eq!(counts, [3, 4, 5].into());

        let zero = entry(
            r#"{"type":"item","name":"minecraft:redstone","functions":[{"function":"set_count","count":0.5},
                {"function":"looting_enchant","count":0.5}]}"#,
        );
        assert!(make_item(&zero, &ctx, &mut rng).is_none());
    }

    #[test]
    fn legacy_names_and_data_resolve_like_bds() {
        let mut rng = rand::thread_rng();
        let ctx = LootContext::default();
        let armor = entry(r#"{"type":"item","name":"minecraft:horsearmoriron"}"#);
        let stack = make_item(&armor, &ctx, &mut rng).unwrap();
        assert_eq!(
            crate::item_registry::item_name_by_id(stack.id),
            Some("minecraft:iron_horse_armor")
        );
        let lapis = entry(
            r#"{"type":"item","name":"minecraft:dye","functions":[{"function":"set_data","data":4}]}"#,
        );
        let stack = make_item(&lapis, &ctx, &mut rng).unwrap();
        assert_eq!(
            crate::item_registry::item_name_by_id(stack.id),
            Some("minecraft:lapis_lazuli")
        );
    }

    #[test]
    fn nested_tables_and_paths_resolve() {
        assert_eq!(
            table_path("chests/village/village_armorer").as_deref(),
            Some("chests/village/village_armorer")
        );
        assert_eq!(
            table_path("loot_tables/chests/trial_chambers/reward.json").as_deref(),
            Some("chests/trial_chambers/reward")
        );
        assert_eq!(table_path("empty").as_deref(), Some("empty"));
        assert!(table_path("chests/nothing_here").is_none());
        // La récompense des épreuves ne contient que des renvois à d'autres tables.
        let mut rng = rand::thread_rng();
        let got: usize = (0..50)
            .map(|_| {
                roll_items(
                    "chests/trial_chambers/reward",
                    &container_context(),
                    &mut rng,
                )
                .len()
            })
            .sum();
        assert!(got > 0);
        assert!(roll_items("empty", &container_context(), &mut rng).is_empty());
    }

    #[test]
    fn exploration_maps_carry_the_bds_aux_value() {
        // BDS 1.26.70.3 (suites `butin-1` et `butin-2`) : une carte au trésor 5 par coffre de navire, sept
        // destinations dans le coffre secret du camp abandonné.
        let mut rng = rand::thread_rng();
        let maps = |table: &str, rng: &mut rand::rngs::ThreadRng| -> Vec<u32> {
            roll_items(table, &container_context(), rng)
                .iter()
                .filter(|s| {
                    crate::item_registry::item_name_by_id(s.id) == Some("minecraft:filled_map")
                })
                .map(|s| s.meta)
                .collect()
        };
        for _ in 0..50 {
            // La carte vide de la table (`map`) devient aussi `filled_map` 0, comme chez BDS (21 sur 300).
            let got = maps("chests/shipwreck", &mut rng);
            assert_eq!(got.iter().filter(|&&m| m == 5).count(), 1, "{got:?}");
        }
        let mut secret = std::collections::BTreeSet::new();
        for _ in 0..300 {
            secret.extend(maps("chests/abandoned_camp_secret_chest", &mut rng));
        }
        assert_eq!(
            secret.into_iter().collect::<Vec<_>>(),
            [4, 12, 14, 23, 24, 25, 26]
        );
    }

    #[test]
    fn camp_maps_skip_the_biome_of_the_camp() {
        // BDS 1.26.70.3 (`butin-2`, plaines) : les huit cartes de camp, 15 à 22, dans le coffre commun.
        static BAMBOO: LazyLock<Vec<String>> = LazyLock::new(|| vec!["bamboo".to_string()]);
        let mut rng = rand::thread_rng();
        let camp_maps = |ctx: &LootContext, rng: &mut rand::rngs::ThreadRng| {
            let mut seen = std::collections::BTreeSet::new();
            for _ in 0..400 {
                for s in roll_items("chests/abandoned_camp_common_chest", ctx, rng) {
                    if crate::item_registry::item_name_by_id(s.id) == Some("minecraft:filled_map") {
                        seen.insert(s.meta);
                    }
                }
            }
            seen.into_iter().collect::<Vec<_>>()
        };
        assert_eq!(
            camp_maps(&container_context(), &mut rng),
            (15..=22).collect::<Vec<_>>()
        );
        let bamboo = LootContext {
            biome_tags: &BAMBOO,
            ..container_context()
        };
        // Bamboo camp map: value 15, named "Bamboo Camp Map" by `/give` on BDS (suite `cartes`).
        assert!(!camp_maps(&bamboo, &mut rng).contains(&15));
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

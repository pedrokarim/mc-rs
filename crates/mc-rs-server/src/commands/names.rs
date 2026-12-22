//! Noms et identifiants relevés sur BDS 1.26.66.1, noms d'items complétés sur 1.26.70.3 par les harnais `pile-*`
//! de la suite `objets` (`data/command_names.json`, produit par
//! `scripts/dev/bds_command_names.py`) : nom anglais des items (`/give`), clé des blocs
//! (`/testforblock`), effets et enchantements (identifiant, clé, niveau maximal, items acceptés,
//! enchantements incompatibles).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct EffectInfo {
    pub id: i32,
    /// Clé de traduction sans `%` (`potion.moveSpeed`).
    pub key: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EnchantInfo {
    pub id: i32,
    pub key: String,
    pub max: i32,
    /// Catégories d'items qui acceptent l'enchantement (`sword`, `bow`, `book`…).
    #[serde(default)]
    pub items: Vec<String>,
    /// Enchantements incompatibles.
    #[serde(default)]
    pub conflicts: Vec<String>,
}

/// Ancien nom de bloc que BDS accepte encore (`shulker_box`) : le bloc qu'il pose à la place.
#[derive(Debug, Clone, Deserialize)]
pub struct BlockAlias {
    pub name: String,
    /// États du bloc posé, écrits comme dans une commande.
    #[serde(default)]
    pub states: BTreeMap<String, String>,
}

#[derive(Debug, Default, Deserialize)]
struct NamesData {
    #[serde(default)]
    items: BTreeMap<String, String>,
    #[serde(default)]
    blocks: BTreeMap<String, String>,
    #[serde(default)]
    effects: BTreeMap<String, EffectInfo>,
    #[serde(default)]
    enchants: BTreeMap<String, EnchantInfo>,
    #[serde(default)]
    block_aliases: BTreeMap<String, BlockAlias>,
    /// États par défaut de BDS, pour les blocs où ce n'est pas le premier état de la palette.
    #[serde(default)]
    block_defaults: BTreeMap<String, BTreeMap<String, String>>,
}

fn data() -> &'static NamesData {
    static DATA: OnceLock<NamesData> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/command_names.json")).unwrap_or_else(
            |error| {
                tracing::warn!("command_names.json illisible : {error}");
                NamesData::default()
            },
        )
    })
}

fn full_id(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.contains(':') {
        lower
    } else {
        format!("minecraft:{lower}")
    }
}

/// États par défaut de `/setblock` relevés sur BDS 1.26.70.3 hors du relevé de `command_names.json`, dont le
/// script ne teste que les blocs où le dump d'Allay donne un autre état que le premier de la palette (suite
/// `appui`, harnais `cadre` : `/setblock … frame` pose un cadre tourné vers l'est).
const MEASURED_DEFAULTS: &[(&str, &str, &str)] = &[("minecraft:frame", "facing_direction", "5")];

/// Bloc que `/setblock` et `/fill` posent pour `name` écrit avec les états `written` : un ancien nom
/// devient le bloc actuel relevé sur BDS, et les états non écrits prennent la valeur de l'état par
/// défaut de BDS (qui n'est pas toujours le premier de la palette : un coffre regarde le nord).
// shortcut: les états écrits sur un ancien nom sont lus comme ceux du bloc actuel (`stone_slab_type` est
// refusé), à reprendre avec les règles de conversion de BedrockBlockUpgradeSchema.
// shortcut: onze anciens noms (`grass`, `fence`, dalles doubles…) restent refusés, BDS n'ayant pas
// envoyé d'UpdateBlock pour eux ; à relever en enregistrant tous les paquets de blocs de la suite.
pub fn placed_block(name: &str, written: &[(String, String)]) -> (String, Vec<(String, String)>) {
    let id = full_id(name);
    let (name, base) = match data().block_aliases.get(&id) {
        Some(alias) => (alias.name.clone(), alias.states.clone()),
        None => {
            let defaults = data().block_defaults.get(&id).cloned().unwrap_or_else(|| {
                MEASURED_DEFAULTS
                    .iter()
                    .filter(|(name, _, _)| *name == id)
                    .map(|(_, key, value)| (key.to_string(), value.to_string()))
                    .collect()
            });
            (id, defaults)
        }
    };
    let mut states = written.to_vec();
    for (key, value) in base {
        if !states.iter().any(|(k, _)| *k == key) {
            states.push((key, value));
        }
    }
    (name, states)
}

/// Block a filter written `name` looks for: an old name stands for the block BDS places for it, with the states that
/// tell it apart (`lava_cauldron` is a cauldron of lava, suite `commandes-blocks`).
pub fn filtered_block(name: &str, written: &[(String, String)]) -> (String, Vec<(String, String)>) {
    if data().block_aliases.contains_key(&full_id(name)) {
        placed_block(name, written)
    } else {
        (full_id(name), written.to_vec())
    }
}

/// Nom anglais d'un item (`Diamond Sword`), comme dans les réponses de BDS ; à défaut l'identifiant.
pub fn item_name(identifier: &str) -> String {
    let id = full_id(identifier);
    data()
        .items
        .get(&id)
        .cloned()
        .unwrap_or_else(|| id.trim_start_matches("minecraft:").to_string())
}

/// Clé de traduction d'un bloc, avec `%` (`%tile.stone.stone.name`).
pub fn block_key(identifier: &str) -> String {
    let id = full_id(identifier);
    match data().blocks.get(&id) {
        Some(key) => format!("%{key}"),
        None => format!("%tile.{}.name", id.trim_start_matches("minecraft:")),
    }
}

pub fn effect(name: &str) -> Option<&'static EffectInfo> {
    let name = name.to_ascii_lowercase();
    data().effects.get(name.trim_start_matches("minecraft:"))
}

/// Nom d'effet d'un identifiant réseau.
pub fn effect_by_id(id: i32) -> Option<(&'static str, &'static EffectInfo)> {
    data()
        .effects
        .iter()
        .find(|(_, e)| e.id == id)
        .map(|(n, e)| (n.as_str(), e))
}

pub fn enchant(name: &str) -> Option<(&'static str, &'static EnchantInfo)> {
    let name = name.to_ascii_lowercase();
    data()
        .enchants
        .get_key_value(name.trim_start_matches("minecraft:"))
        .map(|(n, e)| (n.as_str(), e))
}

pub fn enchant_by_id(id: i32) -> Option<(&'static str, &'static EnchantInfo)> {
    data()
        .enchants
        .iter()
        .find(|(_, e)| e.id == id)
        .map(|(n, e)| (n.as_str(), e))
}

/// Catégorie d'enchantement d'un item, d'après son identifiant (`diamond_sword` → `sword`).
pub fn enchant_category(identifier: &str) -> Option<&'static str> {
    let id = full_id(identifier);
    let short = id.trim_start_matches("minecraft:");
    const EXACT: &[(&str, &str)] = &[
        ("bow", "bow"),
        ("crossbow", "crossbow"),
        ("trident", "trident"),
        ("fishing_rod", "fishing_rod"),
        ("shears", "shears"),
        ("flint_and_steel", "flint_and_steel"),
        ("shield", "shield"),
        ("elytra", "elytra"),
        ("carrot_on_a_stick", "carrot_on_a_stick"),
        ("warped_fungus_on_a_stick", "carrot_on_a_stick"),
        ("mace", "mace"),
        ("brush", "brush"),
        ("book", "book"),
        ("enchanted_book", "book"),
        ("compass", "compass"),
        ("recovery_compass", "compass"),
        ("lodestone_compass", "compass"),
        ("carved_pumpkin", "carved_pumpkin"),
        ("turtle_helmet", "helmet"),
        ("wolf_armor", "wolf_armor"),
    ];
    if let Some((_, category)) = EXACT.iter().find(|(name, _)| *name == short) {
        return Some(category);
    }
    if short.ends_with("_head") || short.ends_with("_skull") {
        return Some("carved_pumpkin");
    }
    const SUFFIXES: &[(&str, &str)] = &[
        ("_sword", "sword"),
        ("_axe", "axe"),
        ("_pickaxe", "pickaxe"),
        ("_shovel", "shovel"),
        ("_hoe", "hoe"),
        ("_spear", "spear"),
        ("_helmet", "helmet"),
        ("_chestplate", "chestplate"),
        ("_leggings", "leggings"),
        ("_boots", "boots"),
        ("_horse_armor", "horse_armor"),
    ];
    SUFFIXES
        .iter()
        .find(|(suffix, _)| short.ends_with(suffix))
        .map(|(_, category)| *category)
}

/// Nom anglais d'un type d'entité (`Pig`), d'après la langue de BDS.
pub fn entity_name(entity_type: &str) -> Option<&'static str> {
    let short = entity_type.trim_start_matches("minecraft:");
    super::lang::lookup(&format!("entity.{short}.name"))
}

/// Événements de la définition d'une entité (bedrock-samples, `data/entity_events.json`, produit par
/// `scripts/extract_command_data.py`).
pub fn entity_events(entity_type: &str) -> Option<&'static [String]> {
    static EVENTS: OnceLock<BTreeMap<String, Vec<String>>> = OnceLock::new();
    EVENTS
        .get_or_init(|| {
            serde_json::from_str(include_str!("../../data/entity_events.json")).unwrap_or_default()
        })
        .get(&full_id(entity_type))
        .map(Vec::as_slice)
}

/// Brouillard vanilla connu (bedrock-samples, `data/fog_ids.json`, produit par
/// `scripts/extract_command_data.py`).
pub fn fog_exists(id: &str) -> bool {
    static FOGS: OnceLock<Vec<String>> = OnceLock::new();
    FOGS.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/fog_ids.json")).unwrap_or_default()
    })
    .iter()
    .any(|fog| *fog == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_from_identifiers() {
        assert_eq!(enchant_category("minecraft:diamond_sword"), Some("sword"));
        assert_eq!(enchant_category("netherite_pickaxe"), Some("pickaxe"));
        assert_eq!(enchant_category("turtle_helmet"), Some("helmet"));
        assert_eq!(enchant_category("stick"), None);
    }

    #[test]
    fn entity_events_come_from_samples() {
        let events = entity_events("sheep").expect("mouton connu");
        assert!(events.iter().any(|e| e == "minecraft:entity_born"));
        assert!(entity_events("minecraft:not_an_entity").is_none());
    }
}

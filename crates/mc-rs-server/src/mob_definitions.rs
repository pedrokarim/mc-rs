//! Définitions vanilla des mobs, lues dans `data/mob_definitions.json` (extrait des fichiers d'entités de
//! `bedrock-samples` par `scripts/dev/build_mob_definitions.py`).
//!
//! Seules les valeurs que la physique, l'IA et l'AddActor lisent y sont : vitesses (`minecraft:movement`,
//! `minecraft:underwater_movement`, `minecraft:lava_movement`), paramètres de chaque comportement,
//! résistance au recul, portée de suivi, disparition (`minecraft:despawn`).

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

const DEFINITIONS_JSON: &str = include_str!("../data/mob_definitions.json");

#[derive(Debug, Deserialize)]
struct RawFile {
    entities: HashMap<String, Definition>,
    #[serde(default)]
    properties: HashMap<String, PropertySet>,
}

/// Propriétés d'entité envoyées au client (`client_sync`), triées par nom, et valeurs que leur donne
/// `minecraft:entity_spawned` (adulte, bébé). Lues par `entity_properties.rs`.
#[derive(Debug, Deserialize)]
pub struct PropertySet {
    pub list: Vec<PropertyDefinition>,
    #[serde(default)]
    pub adult: Vec<PropertyStep>,
    #[serde(default)]
    pub baby: Vec<PropertyStep>,
    /// Petit né de la reproduction (`minecraft:entity_born`).
    #[serde(default)]
    pub born: Vec<PropertyStep>,
    /// Propriétés prises à un parent (`property_inheritance` de `minecraft:offspring`).
    #[serde(default)]
    pub inherited: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct PropertyDefinition {
    pub name: String,
    /// `enum`, `bool` ou `int`.
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub values: Vec<String>,
    pub range: Option<[i32; 2]>,
    /// Valeur de départ, déjà en entier (indice pour une énumération, 0 ou 1 pour un booléen).
    pub default: i32,
}

/// Une étape de `minecraft:entity_spawned` qui pose des propriétés.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PropertyStep {
    Set(HashMap<String, serde_json::Value>),
    /// Première branche dont tous les tags de biome valent ce qui est attendu (`[tag, présent]`).
    FirstValid(Vec<BiomeBranch>),
    Random(Vec<WeightedSet>),
}

#[derive(Debug, Deserialize)]
pub struct BiomeBranch {
    pub biome_tags: Vec<(String, bool)>,
    pub set: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Deserialize)]
pub struct WeightedSet {
    pub weight: u32,
    pub set: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Deserialize)]
pub struct BabyDefinition {
    pub movement: Option<f32>,
    pub scale: Option<f32>,
    /// Boîte déclarée par un groupe du petit (`minecraft:collision_box`), envoyée telle quelle dans l'AddActor
    /// par BDS 1.26.70.3 (cheval squelette : 1,96 × 2,24).
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub height: Option<f32>,
    /// The young has a loot table (`minecraft:loot` among the groups it gets): false for the young animals, whose
    /// adult group carries the loot. BDS 1.26.70.3 drops nothing for a chick killed by `/kill`.
    #[serde(default = "young_has_loot")]
    pub loot: bool,
    /// `minecraft:entity_born` gives a young: breeding, and `/summon … minecraft:entity_born`.
    #[serde(default)]
    pub born: bool,
}

fn young_has_loot() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub struct Definition {
    pub movement: Option<f32>,
    pub underwater_movement: Option<f32>,
    pub lava_movement: Option<f32>,
    pub knockback_resistance: Option<f32>,
    pub follow_range: Option<f32>,
    /// Boîte de collision de l'adulte (`minecraft:collision_box`).
    pub width: Option<f32>,
    pub height: Option<f32>,
    /// Composant `minecraft:despawn` présent chez l'adulte apparu naturellement.
    #[serde(default)]
    pub despawn: bool,
    /// Chance que `minecraft:entity_spawned` ajoute `minecraft:annotation.break_door` (zombies, frostbite : 0,1).
    #[serde(default)]
    pub door_breaker_chance: Option<f64>,
    /// Table de l'équipement tiré à l'apparition (`minecraft:skeleton_gear`), dans
    /// `data/loot_tables/entities.json`.
    pub equipment: Option<String>,
    /// Chance de lâcher l'objet d'un emplacement à la mort (`slot_drop_chance`) :
    /// `[slot.weapon.mainhand, 1.0]`.
    #[serde(default)]
    pub equipment_drops: Vec<(String, f32)>,
    #[serde(default)]
    pub behaviors: HashMap<String, serde_json::Value>,
    pub baby: Option<BabyDefinition>,
    /// Composants `minecraft:navigation.*` déclarés (`walk`, `climb`…) et leurs réglages.
    #[serde(default)]
    pub navigation: HashMap<String, serde_json::Value>,
    /// Comportements ajoutés à la prise de cible (`minecraft:on_target_acquired` : `melee_box_attack` et
    /// `leap_at_target` de l'araignée).
    #[serde(default)]
    pub target_behaviors: HashMap<String, serde_json::Value>,
    /// Luminosité (`is_brightness`) sous laquelle le mob cherche une cible, au-dessus de laquelle il reste
    /// neutre (araignées : 0,49).
    pub hostile_below_brightness: Option<f32>,
    /// Respiration (`minecraft:breathable`), absente pour les mobs qui ne respirent pas.
    pub breathable: Option<Breathable>,
    /// Familles (`minecraft:type_family`).
    #[serde(default)]
    pub families: Vec<String>,
    /// Effet porté par le coup (`minecraft:attack`), par difficulté (`easy`, `normal`, `hard`) : nom de
    /// l'effet et durée en secondes (araignée des cavernes : poison 0, 7 et 15 s).
    #[serde(default)]
    pub attack_effect: Option<HashMap<String, (String, f32)>>,
    /// Tailles des slimes et cubes de magma (groupes à `minecraft:variant`), par taille (`"1"`, `"2"`, `"4"`).
    #[serde(default)]
    pub sizes: Option<HashMap<String, SizeDefinition>>,
}

/// Une taille de slime ou de cube de magma (`minecraft:slime_small`, `_medium`, `_large`).
#[derive(Debug, Clone, Deserialize)]
pub struct SizeDefinition {
    pub attack: Option<f32>,
    pub width: f32,
    pub height: f32,
    pub health: Option<f32>,
    pub movement: Option<f32>,
    /// Table de butin de cette taille : seul le petit slime lâche des boules de slime.
    pub loot: Option<String>,
}

/// Composant `minecraft:breathable`.
#[derive(Debug, Deserialize)]
pub struct Breathable {
    /// Réserve d'air, en secondes (15 par défaut).
    #[serde(default = "default_air_supply")]
    pub total_supply: f32,
    #[serde(default)]
    pub breathes_water: bool,
}

fn default_air_supply() -> f32 {
    15.0
}

impl Definition {
    /// Réglages du comportement `name`, déclaré d'emblée ou ajouté à la prise de cible.
    pub fn behavior(&self, name: &str) -> Option<&serde_json::Value> {
        self.behaviors
            .get(name)
            .or_else(|| self.target_behaviors.get(name))
    }

    /// `speed_multiplier` du comportement `name` (`random_stroll`, `panic`…), s'il est déclaré.
    pub fn speed_multiplier(&self, name: &str) -> Option<f32> {
        self.behaviors
            .get(name)?
            .get("speed_multiplier")?
            .as_f64()
            .map(|v| v as f32)
    }
}

static FILE: LazyLock<RawFile> = LazyLock::new(|| {
    serde_json::from_str::<RawFile>(DEFINITIONS_JSON).expect("mob_definitions.json valide")
});

/// Définition de l'entité `identifier` (`minecraft:cow`).
pub fn get(identifier: &str) -> Option<&'static Definition> {
    FILE.entities.get(identifier)
}

/// Propriétés d'entité de `identifier`, si son type en envoie au client.
pub fn properties(identifier: &str) -> Option<&'static PropertySet> {
    FILE.properties.get(identifier)
}

/// Tous les types qui ont des propriétés envoyées au client.
pub fn all_properties() -> impl Iterator<Item = (&'static String, &'static PropertySet)> {
    FILE.properties.iter()
}

/// `speed_multiplier` du premier comportement déclaré parmi `names`, 1 sinon (valeur par défaut des
/// comportements de Bedrock).
pub fn speed_multiplier(identifier: &str, names: &[&str]) -> f32 {
    get(identifier)
        .and_then(|d| names.iter().find_map(|n| d.speed_multiplier(n)))
        .unwrap_or(1.0)
}

/// Identifiant numérique (`rid`) de chaque entité dans `data/entity_identifiers.nbt`
/// (AvailableActorIdentifiers) : 32 pour le zombie, 34 pour le squelette.
static NUMERIC_IDS: LazyLock<HashMap<String, i32>> = LazyLock::new(|| {
    let mut bytes: &[u8] = include_bytes!("../data/entity_identifiers.nbt");
    let root = mc_rs_nbt::read_nbt_network(&mut bytes).expect("entity_identifiers.nbt valide");
    root.compound
        .get("idlist")
        .and_then(|list| list.as_list())
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| {
            let entry = entry.as_compound()?;
            let id = entry.get("id")?.as_string()?.to_owned();
            match entry.get("rid")? {
                mc_rs_nbt::NbtTag::Int(rid) => Some((id, *rid)),
                _ => None,
            }
        })
        .collect()
});

pub fn numeric_id(identifier: &str) -> Option<i32> {
    NUMERIC_IDS.get(identifier).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_vanilla_speeds() {
        let cow = get("minecraft:cow").expect("vache");
        assert_eq!(cow.movement, Some(0.25));
        assert_eq!(cow.speed_multiplier("random_stroll"), Some(0.8));
        assert_eq!(cow.speed_multiplier("panic"), Some(1.25));
        assert_eq!(get("minecraft:zombie").and_then(|z| z.movement), Some(0.23));
        assert_eq!(
            speed_multiplier("minecraft:creeper", &["melee_attack"]),
            1.25
        );
        assert_eq!(speed_multiplier("minecraft:zombie", &["melee_attack"]), 1.0);
    }
}

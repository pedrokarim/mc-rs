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
}

#[derive(Debug, Deserialize)]
pub struct BabyDefinition {
    pub movement: Option<f32>,
    pub scale: Option<f32>,
}

#[derive(Debug, Deserialize)]
pub struct Definition {
    pub movement: Option<f32>,
    pub underwater_movement: Option<f32>,
    pub lava_movement: Option<f32>,
    pub knockback_resistance: Option<f32>,
    pub follow_range: Option<f32>,
    /// Composant `minecraft:despawn` présent chez l'adulte apparu naturellement.
    #[serde(default)]
    pub despawn: bool,
    #[serde(default)]
    pub behaviors: HashMap<String, serde_json::Value>,
    pub baby: Option<BabyDefinition>,
}

impl Definition {
    /// `speed_multiplier` du comportement `name` (`random_stroll`, `panic`…), s'il est déclaré.
    pub fn speed_multiplier(&self, name: &str) -> Option<f32> {
        self.behaviors
            .get(name)?
            .get("speed_multiplier")?
            .as_f64()
            .map(|v| v as f32)
    }
}

static DEFINITIONS: LazyLock<HashMap<String, Definition>> = LazyLock::new(|| {
    serde_json::from_str::<RawFile>(DEFINITIONS_JSON)
        .expect("mob_definitions.json valide")
        .entities
});

/// Définition de l'entité `identifier` (`minecraft:cow`).
pub fn get(identifier: &str) -> Option<&'static Definition> {
    DEFINITIONS.get(identifier)
}

/// `speed_multiplier` du premier comportement déclaré parmi `names`, 1 sinon (valeur par défaut des
/// comportements de Bedrock).
pub fn speed_multiplier(identifier: &str, names: &[&str]) -> f32 {
    get(identifier)
        .and_then(|d| names.iter().find_map(|n| d.speed_multiplier(n)))
        .unwrap_or(1.0)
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

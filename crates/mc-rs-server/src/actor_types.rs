//! Valeur de `ActorType` (schéma Mojang) de chaque entité, depuis `data/actor_types.json`
//! (`scripts/dev/build_actor_types.py`) : octet bas = ancien identifiant numérique, au-dessus les drapeaux de
//! famille. BDS 1.26.66.1 la met dans la statistique `PlayerDied` pour désigner l'instigateur d'une mort.

use std::collections::HashMap;
use std::sync::LazyLock;

const ACTOR_TYPES_JSON: &str = include_str!("../data/actor_types.json");

static ACTOR_TYPES: LazyLock<HashMap<String, i32>> =
    LazyLock::new(|| serde_json::from_str(ACTOR_TYPES_JSON).unwrap_or_default());

/// `ActorType::Undefined` : mort sans instigateur.
pub const UNDEFINED: i32 = 1;

/// Valeur de `ActorType` de l'entité `identifier` (`minecraft:zombie`), `None` si elle est inconnue.
pub fn value(identifier: &str) -> Option<i32> {
    ACTOR_TYPES.get(identifier).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Valeurs du schéma Mojang 1.26.66 (`x-enum-binary-value`).
    #[test]
    fn values_follow_the_mojang_schema() {
        assert_eq!(value("minecraft:zombie"), Some(0x30b20));
        assert_eq!(value("minecraft:player"), Some(0x13f));
        assert_eq!(value("minecraft:ender_dragon"), Some(0xb35));
        assert_eq!(value("minecraft:nope"), None);
    }
}

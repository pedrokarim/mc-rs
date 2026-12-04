//! Données d'items des postes : enchantabilité, durée de combustion, expérience de cuisson.
//!
//! `data/item_station.json`, produit par `scripts/import_item_station_data.py` depuis `items.json` d'Allay (valeurs
//! extraites de BDS) : `{"minecraft:nom": [enchantabilité, combustion en ticks, xp de cuisson]}`.

use std::collections::HashMap;
use std::sync::OnceLock;

const JSON: &str = include_str!("../../data/item_station.json");

#[derive(Debug, Clone, Copy, Default)]
struct Entry {
    enchantability: u32,
    fuel_ticks: u32,
    smelt_xp: f32,
}

fn table() -> &'static HashMap<String, Entry> {
    static TABLE: OnceLock<HashMap<String, Entry>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let raw: HashMap<String, (u32, u32, f32)> =
            serde_json::from_str(JSON).expect("item_station.json valide");
        raw.into_iter()
            .map(|(name, (enchantability, fuel_ticks, smelt_xp))| {
                (
                    name,
                    Entry {
                        enchantability,
                        fuel_ticks,
                        smelt_xp,
                    },
                )
            })
            .collect()
    })
}

fn entry(name: &str) -> Entry {
    table().get(name).copied().unwrap_or_default()
}

/// Enchantabilité (PMMP `Item::getEnchantability`), 0 pour un objet qu'on n'enchante pas à la table.
pub fn enchantability(name: &str) -> u32 {
    entry(name).enchantability
}

/// Durée de combustion dans un four, en ticks (PMMP `Item::getFuelTime`), 0 si l'objet ne brûle pas.
pub fn fuel_ticks(name: &str) -> u32 {
    entry(name).fuel_ticks
}

/// Expérience gagnée par objet sorti du four (Allay `furnaceXPMultiplier`).
pub fn smelt_xp(name: &str) -> f32 {
    entry(name).smelt_xp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_from_bds() {
        assert_eq!(enchantability("minecraft:golden_pickaxe"), 22);
        assert_eq!(enchantability("minecraft:book"), 1);
        assert_eq!(fuel_ticks("minecraft:coal"), 1600);
        assert_eq!(fuel_ticks("minecraft:lava_bucket"), 20000);
        assert_eq!(fuel_ticks("minecraft:dirt"), 0);
        assert!((smelt_xp("minecraft:iron_ingot") - 0.7).abs() < 1e-6);
    }
}

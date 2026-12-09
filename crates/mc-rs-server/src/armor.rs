//! Pièces d'armure, port de `.reference/PocketMine-MP/src/item/ArmorTypeInfo.php` et des
//! déclarations de `VanillaItemsInputs.php` (défense, durabilité, robustesse, emplacement,
//! résistance au feu). Les noms sont ceux de Bedrock (`leather_helmet`, pas `leather_cap`).

/// Emplacements d'armure, PMMP `ArmorInventory::SLOT_*` (ordre de `PlayerInventory::armor`).
pub const SLOT_HEAD: usize = 0;
pub const SLOT_CHEST: usize = 1;
pub const SLOT_LEGS: usize = 2;
pub const SLOT_FEET: usize = 3;

/// Données d'une pièce d'armure (PMMP `ArmorTypeInfo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArmorInfo {
    pub defense_points: u32,
    pub max_durability: u32,
    pub slot: usize,
    pub toughness: u32,
    pub fire_proof: bool,
}

const fn info(defense_points: u32, max_durability: u32, slot: usize) -> ArmorInfo {
    ArmorInfo {
        defense_points,
        max_durability,
        slot,
        toughness: 0,
        fire_proof: false,
    }
}

const fn tough(defense_points: u32, max_durability: u32, slot: usize, toughness: u32) -> ArmorInfo {
    ArmorInfo {
        defense_points,
        max_durability,
        slot,
        toughness,
        fire_proof: toughness == 3,
    }
}

/// Table PMMP, dans l'ordre de `VanillaItemsInputs.php`.
const ARMOR: &[(&str, ArmorInfo)] = &[
    ("minecraft:chainmail_boots", info(1, 196, SLOT_FEET)),
    ("minecraft:copper_boots", info(1, 144, SLOT_FEET)),
    ("minecraft:diamond_boots", tough(3, 430, SLOT_FEET, 2)),
    ("minecraft:golden_boots", info(1, 92, SLOT_FEET)),
    ("minecraft:iron_boots", info(2, 196, SLOT_FEET)),
    ("minecraft:leather_boots", info(1, 66, SLOT_FEET)),
    ("minecraft:netherite_boots", tough(3, 482, SLOT_FEET, 3)),
    ("minecraft:chainmail_chestplate", info(5, 241, SLOT_CHEST)),
    ("minecraft:copper_chestplate", info(4, 177, SLOT_CHEST)),
    ("minecraft:diamond_chestplate", tough(8, 529, SLOT_CHEST, 2)),
    ("minecraft:golden_chestplate", info(5, 113, SLOT_CHEST)),
    ("minecraft:iron_chestplate", info(6, 241, SLOT_CHEST)),
    ("minecraft:leather_chestplate", info(3, 81, SLOT_CHEST)),
    (
        "minecraft:netherite_chestplate",
        tough(8, 593, SLOT_CHEST, 3),
    ),
    ("minecraft:chainmail_helmet", info(2, 166, SLOT_HEAD)),
    ("minecraft:copper_helmet", info(2, 122, SLOT_HEAD)),
    ("minecraft:diamond_helmet", tough(3, 364, SLOT_HEAD, 2)),
    ("minecraft:golden_helmet", info(2, 78, SLOT_HEAD)),
    ("minecraft:iron_helmet", info(2, 166, SLOT_HEAD)),
    ("minecraft:leather_helmet", info(1, 56, SLOT_HEAD)),
    ("minecraft:netherite_helmet", tough(3, 408, SLOT_HEAD, 3)),
    ("minecraft:turtle_helmet", info(2, 276, SLOT_HEAD)),
    ("minecraft:chainmail_leggings", info(4, 226, SLOT_LEGS)),
    ("minecraft:copper_leggings", info(3, 166, SLOT_LEGS)),
    ("minecraft:diamond_leggings", tough(6, 496, SLOT_LEGS, 2)),
    ("minecraft:golden_leggings", info(3, 106, SLOT_LEGS)),
    ("minecraft:iron_leggings", info(5, 226, SLOT_LEGS)),
    ("minecraft:leather_leggings", info(2, 76, SLOT_LEGS)),
    ("minecraft:netherite_leggings", tough(6, 556, SLOT_LEGS, 3)),
];

/// Pièce d'armure d'après son nom.
pub fn armor_info_by_name(name: &str) -> Option<ArmorInfo> {
    ARMOR.iter().find(|(n, _)| *n == name).map(|(_, i)| *i)
}

/// Pièce d'armure d'après l'identifiant réseau.
pub fn armor_info(item_network_id: i32) -> Option<ArmorInfo> {
    armor_info_by_name(crate::item_registry::item_name_by_id(item_network_id)?)
}

/// Emplacement où un objet se porte : armure, ou élytres et citrouille sculptée et têtes (PMMP :
/// `Elytra`, `CarvedPumpkin`, `Skull` portables), `None` sinon.
pub fn wear_slot(item_network_id: i32) -> Option<usize> {
    if let Some(armor) = armor_info(item_network_id) {
        return Some(armor.slot);
    }
    let name = crate::item_registry::item_name_by_id(item_network_id)?;
    match name {
        "minecraft:elytra" => Some(SLOT_CHEST),
        "minecraft:carved_pumpkin" => Some(SLOT_HEAD),
        n if n.ends_with("_skull") || n.ends_with("_head") => Some(SLOT_HEAD),
        _ => None,
    }
}

/// Dégâts après l'armure, pour un joueur comme pour un mob. Relevé sur BDS 1.26.66.1 (suite
/// survie-combat) : épée de fer (7) sur un zombie nu (armure naturelle 2) : 6,888 PV ; sur un zombie
/// en casque, plastron et jambières de mailles (13 points) : 4,34 ; coup de zombie (3) sur un joueur
/// en plastron de fer (6 points) : 2,46. Tous suivent la formule de Java,
/// `d × (1 − min(20, max(a / 5, a − d / (2 + t / 4))) / 25)`, et pas les 4 % par point de PMMP.
pub fn armor_reduction(damage: f32, armor: f32, toughness: f32) -> f32 {
    armor_reduction_with_breach(damage, armor, toughness, 0.0)
}

/// [`armor_reduction`] quand l'arme porte Brèche : `breach` est retiré de la part retenue par l'armure
/// (voir `mace::breach`).
///
/// BDS plafonne l'armure à 20 points : un zombie en diamant (20 points, plus ses 2 points naturels) perd
/// 1,56 point sur un coup de 6, comme avec 20 points (22 en laisseraient 1,2) ; `cx-mace-enchant-v8`.
pub fn armor_reduction_with_breach(damage: f32, armor: f32, toughness: f32, breach: f32) -> f32 {
    if armor <= 0.0 {
        return damage;
    }
    let armor = armor.min(20.0);
    let effective = (armor / 5.0)
        .max(armor - damage / (2.0 + toughness / 4.0))
        .min(20.0);
    damage * (1.0 - (effective / 25.0 - breach).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn armor_reduction_matches_bds() {
        // Épée de fer (7) sur un zombie nu, puis en mailles (casque, plastron, jambières).
        assert!((armor_reduction(7.0, 2.0, 0.0) - 6.888).abs() < 1e-3);
        assert!((armor_reduction(7.0, 13.0, 0.0) - 4.34).abs() < 1e-3);
        // Coup de zombie (3) sur un joueur en plastron de fer.
        assert!((armor_reduction(3.0, 6.0, 0.0) - 2.46).abs() < 1e-3);
        assert_eq!(armor_reduction(7.0, 0.0, 0.0), 7.0);
        // Coup de masse (6) sur un zombie en diamant : 22 points, plafonnés à 20.
        assert!((armor_reduction(6.0, 22.0, 8.0) - 1.56).abs() < 1e-3);
    }

    #[test]
    fn full_diamond_is_20_points() {
        let total: u32 = [
            "minecraft:diamond_helmet",
            "minecraft:diamond_chestplate",
            "minecraft:diamond_leggings",
            "minecraft:diamond_boots",
        ]
        .iter()
        .map(|n| armor_info_by_name(n).unwrap().defense_points)
        .sum();
        assert_eq!(total, 20);
    }

    #[test]
    fn netherite_is_fire_proof_and_slots_match_names() {
        assert!(
            armor_info_by_name("minecraft:netherite_boots")
                .unwrap()
                .fire_proof
        );
        assert!(
            !armor_info_by_name("minecraft:diamond_boots")
                .unwrap()
                .fire_proof
        );
        for (name, armor) in ARMOR {
            let expected = if name.ends_with("_helmet") {
                SLOT_HEAD
            } else if name.ends_with("_chestplate") {
                SLOT_CHEST
            } else if name.ends_with("_leggings") {
                SLOT_LEGS
            } else {
                SLOT_FEET
            };
            assert_eq!(armor.slot, expected, "{name}");
            assert!(
                crate::item_registry::network_id(name).is_some(),
                "{name} absent du registre"
            );
        }
    }
}

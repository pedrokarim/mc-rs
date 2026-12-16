use std::collections::HashMap;
use std::sync::LazyLock;

use mc_rs_nbt::tag::{NbtRoot, NbtTag};

use crate::item_migration_data::LEGACY_ITEM_TABLES;

/// Table d'items Bedrock 1.26.70 : `ItemRegistry` envoyé par BDS 1.26.70.3, au format de dragonfly
/// `server/world/vanilla_items.nbt` (la même conversion de BDS 1.26.66.1 redonne octet pour octet le
/// fichier de dragonfly v0.11.6). NBT réseau
/// `{nom: {runtime_id: Int, component_based: Byte, version: Int, data?: Compound}}`.
/// PMMP/BedrockData s'arrête à 1.26.30 (fin de support de PocketMine-MP).
const VANILLA_ITEMS_NBT: &[u8] = include_bytes!("../data/vanilla_items.nbt");

// Composants, version et drapeau ne servent qu'à vérifier le registre envoyé (`ItemRegistry` de BDS, tests).
#[cfg_attr(not(test), allow(dead_code))]
struct ItemTypeEntry {
    string_id: String,
    runtime_id: i32,
    component_based: bool,
    version: i32,
    component_nbt: NbtRoot,
}

pub struct ItemRegistryData {
    entries: Vec<ItemTypeEntry>,
    by_name: HashMap<String, i32>,
    by_runtime_id: HashMap<i32, String>,
}

fn int_field(entry: &HashMap<String, NbtTag>, key: &str, name: &str) -> i32 {
    entry
        .get(key)
        .and_then(NbtTag::as_int)
        .unwrap_or_else(|| panic!("vanilla_items.nbt: {name} sans champ {key}"))
}

impl ItemRegistryData {
    fn load() -> Self {
        let mut cursor = VANILLA_ITEMS_NBT;
        let root = mc_rs_nbt::read_nbt_network(&mut cursor).expect("vanilla_items.nbt valide");

        let entries: Vec<ItemTypeEntry> = root
            .compound
            .into_iter()
            .map(|(string_id, tag)| {
                let NbtTag::Compound(entry) = tag else {
                    panic!("vanilla_items.nbt: entrée {string_id} n'est pas un compound");
                };
                let runtime_id = int_field(&entry, "runtime_id", &string_id);
                let version = int_field(&entry, "version", &string_id);
                let component_based = entry
                    .get("component_based")
                    .and_then(NbtTag::as_byte)
                    .is_some_and(|b| b != 0);
                let data = match entry.get("data") {
                    Some(NbtTag::Compound(data)) => data.clone(),
                    _ => HashMap::new(),
                };
                ItemTypeEntry {
                    string_id,
                    runtime_id,
                    component_based,
                    version,
                    component_nbt: NbtRoot::new("", data),
                }
            })
            .collect();

        let by_name: std::collections::HashMap<_, _> = entries
            .iter()
            .map(|entry| (entry.string_id.clone(), entry.runtime_id))
            .collect();
        // Les données d'un bouclier portent un horodatage de blocage en plus (voir mc-rs-proto).
        if let Some(&shield) = by_name.get("minecraft:shield") {
            mc_rs_proto::packets::player::set_shield_network_id(shield);
        }
        let by_runtime_id = entries
            .iter()
            .map(|entry| (entry.runtime_id, entry.string_id.clone()))
            .collect();

        Self {
            entries,
            by_name,
            by_runtime_id,
        }
    }
}

pub static ITEM_REGISTRY: LazyLock<ItemRegistryData> = LazyLock::new(ItemRegistryData::load);

/// Charge utile d'ItemRegistry : celle de BDS 1.26.70.3 telle quelle (`bds_packets`), dans son ordre. Ses noms,
/// identifiants et composants sont ceux de `vanilla_items.nbt` (test `bds_payload_matches_the_item_table`).
pub fn payload() -> &'static [u8] {
    crate::bds_packets::ITEM_REGISTRY
}

pub fn item_name_by_id(id: i32) -> Option<&'static str> {
    ITEM_REGISTRY.by_runtime_id.get(&id).map(String::as_str)
}

#[cfg(test)]
pub fn entry_count() -> usize {
    ITEM_REGISTRY.entries.len()
}

pub fn network_id(name: &str) -> Option<i32> {
    ITEM_REGISTRY.by_name.get(name).copied()
}

pub fn is_known_network_id(id: i32) -> bool {
    ITEM_REGISTRY.by_runtime_id.contains_key(&id)
}

/// Retourne tous les (name, runtime_id) connus. Utilisé pour populer
/// l'inventaire créatif ou la soft-enum commands.
pub fn all_entries() -> Vec<(&'static str, i32)> {
    ITEM_REGISTRY
        .entries
        .iter()
        .map(|e| (e.string_id.as_str(), e.runtime_id))
        .collect()
}

pub fn required_item_id(name: &str) -> i32 {
    network_id(name).unwrap_or_else(|| panic!("missing required item registry entry for {name}"))
}

/// Table d'items d'une version de sauvegarde joueur antérieure (générée dans
/// `item_migration_data.rs` par `generate_data_migrations`).
pub struct LegacyItemTable {
    /// Version de sauvegarde (`player_data::CURRENT_PLAYER_DATA_VERSION`) qui
    /// utilisait cette table.
    pub data_version: u32,
    /// Premier schéma d'upgrade d'items (`item_id_upgrade_schema.json`) que la
    /// table ne reflète pas encore.
    pub first_upgrade_schema: u32,
    /// `(runtime_id, nom)`, triés par runtime ID.
    pub ids: &'static [(i32, &'static str)],
}

/// Convertit un item sauvegardé avec la table d'items de `data_version` en
/// `(ID courant, meta)` : nom dans l'ancienne table, puis schémas d'upgrade
/// postérieurs à cette table (PMMP `ItemIdMetaUpgrader`), puis ID dans la
/// table courante. Retourne `(0, 0)` (air) si l'item n'existe plus ou si la
/// version n'a pas de table.
pub fn migrate_saved_item(data_version: u32, legacy_id: i32, meta: u32) -> (i32, u32) {
    if legacy_id == 0 {
        return (0, 0);
    }
    let Some(table) = LEGACY_ITEM_TABLES
        .iter()
        .find(|table| table.data_version == data_version)
    else {
        return (0, 0);
    };
    let Ok(index) = table.ids.binary_search_by_key(&legacy_id, |&(id, _)| id) else {
        return (0, 0);
    };
    let (name, meta) = crate::item_upgrade::upgrade_since(
        table.ids[index].1,
        meta as i32,
        table.first_upgrade_schema,
    );
    match network_id(&name) {
        Some(id) => (id, meta as u32),
        None => (0, 0),
    }
}

pub fn legacy_item_name(id: i32) -> Option<&'static str> {
    match id {
        1 => Some("minecraft:stone"),
        2 => Some("minecraft:grass_block"),
        3 => Some("minecraft:dirt"),
        4 => Some("minecraft:cobblestone"),
        7 => Some("minecraft:bedrock"),
        12 => Some("minecraft:sand"),
        13 => Some("minecraft:gravel"),
        14 => Some("minecraft:gold_ore"),
        15 => Some("minecraft:iron_ore"),
        16 => Some("minecraft:coal_ore"),
        17 => Some("minecraft:oak_log"),
        18 => Some("minecraft:oak_leaves"),
        21 => Some("minecraft:lapis_ore"),
        24 => Some("minecraft:sandstone"),
        31 => Some("minecraft:short_grass"),
        32 => Some("minecraft:deadbush"),
        39 => Some("minecraft:brown_mushroom"),
        40 => Some("minecraft:red_mushroom"),
        56 => Some("minecraft:diamond_ore"),
        73 => Some("minecraft:redstone_ore"),
        78 => Some("minecraft:snow_layer"),
        80 => Some("minecraft:snow"),
        81 => Some("minecraft:cactus"),
        82 => Some("minecraft:clay"),
        86 => Some("minecraft:pumpkin"),
        110 => Some("minecraft:mycelium"),
        111 => Some("minecraft:waterlily"),
        172 => Some("minecraft:hardened_clay"),
        179 => Some("minecraft:red_sandstone"),
        243 => Some("minecraft:podzol"),
        345 => Some("minecraft:compass"),
        _ => None,
    }
}

pub fn network_id_from_legacy(id: i32) -> Option<i32> {
    legacy_item_name(id).and_then(network_id)
}

pub fn migrate_legacy_item_id(id: i32) -> i32 {
    network_id_from_legacy(id).unwrap_or(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_rs_proto::io::ProtoReader;

    #[test]
    fn required_item_registry_contains_core_entries() {
        assert_eq!(network_id("minecraft:dirt"), Some(3));
        assert!(network_id("minecraft:compass").is_some());
        // Contenu 1.26.40 : famille poplar et cushions.
        assert!(network_id("minecraft:poplar_planks").is_some());
        assert!(network_id("minecraft:white_cushion").is_some());
        assert!(entry_count() > 1900);
        assert!(!payload().is_empty());
    }

    #[test]
    fn legacy_item_ids_normalize_to_bedrock_network_ids() {
        assert_eq!(
            migrate_legacy_item_id(345),
            network_id("minecraft:compass").unwrap()
        );
        assert_eq!(migrate_legacy_item_id(3), 3);
    }

    #[test]
    fn saved_item_ids_migrate_by_name() {
        // 423 = minecraft:compass dans la table 1.26.0 (sauvegardes v0).
        assert_eq!(
            migrate_saved_item(0, 423, 0),
            (network_id("minecraft:compass").unwrap(), 0)
        );
        assert_eq!(migrate_saved_item(0, 0, 0), (0, 0));
        // Version sans table : air.
        assert_eq!(migrate_saved_item(99, 423, 0), (0, 0));
    }

    #[test]
    fn saved_item_ids_follow_upgrade_schemas() {
        // Table 1.26.0 (sauvegardes v0, schémas 0261 et suivants) : le bateau
        // à coffre meta 10 devient `minecraft:poplar_chest_boat` (schéma 0271),
        // meta remise à 0.
        let v0 = LEGACY_ITEM_TABLES
            .iter()
            .find(|t| t.data_version == 0)
            .unwrap();
        let &(chest_boat, _) = v0
            .ids
            .iter()
            .find(|&&(_, name)| name == "minecraft:chest_boat")
            .unwrap();
        assert_eq!(
            migrate_saved_item(0, chest_boat, 10),
            (network_id("minecraft:poplar_chest_boat").unwrap(), 0)
        );
        // Table 1.26.40 (sauvegardes v1, schémas 0281 et suivants) : 0271 est
        // déjà reflété, la meta est conservée.
        let table = LEGACY_ITEM_TABLES
            .iter()
            .find(|t| t.data_version == 1)
            .unwrap();
        let &(chest_boat, _) = table
            .ids
            .iter()
            .find(|&&(_, name)| name == "minecraft:chest_boat")
            .unwrap();
        assert_eq!(
            migrate_saved_item(1, chest_boat, 10),
            (network_id("minecraft:chest_boat").unwrap(), 10)
        );
        let &(apple, _) = table
            .ids
            .iter()
            .find(|&&(_, name)| name == "minecraft:apple")
            .unwrap();
        assert_eq!(
            migrate_saved_item(1, apple, 0),
            (network_id("minecraft:apple").unwrap(), 0)
        );
    }

    #[test]
    fn item_registry_payload_header_is_var_u32_count() {
        // Format (gophertunnel ItemEntry) : count en VarU32 + { String, I16LE,
        // Bool, VarI32, NBT réseau } × count.
        let mut reader = ProtoReader::new(payload());
        let count = reader.read_var_u32().unwrap() as usize;
        assert_eq!(count, ITEM_REGISTRY.entries.len());
    }

    #[test]
    fn bds_payload_matches_the_item_table() {
        let mut reader = ProtoReader::new(payload());
        let count = reader.read_var_u32().unwrap() as usize;
        for _ in 0..count {
            let name = reader.read_string().unwrap();
            let runtime_id = i32::from(reader.read_i16_le().unwrap());
            let component_based = reader.read_bool().unwrap();
            let version = reader.read_var_i32().unwrap();
            let mut cursor = reader.remaining_bytes();
            let before = cursor.len();
            let nbt = mc_rs_nbt::read_nbt_network(&mut cursor).unwrap();
            reader.read_raw(before - cursor.len()).unwrap();
            let entry = ITEM_REGISTRY
                .entries
                .iter()
                .find(|entry| entry.string_id == name)
                .unwrap_or_else(|| panic!("{name} absent de vanilla_items.nbt"));
            assert_eq!(entry.runtime_id, runtime_id, "{name}");
            assert_eq!(entry.component_based, component_based, "{name}");
            assert_eq!(entry.version, version, "{name}");
            assert_eq!(entry.component_nbt.compound, nbt.compound, "{name}");
        }
        assert_eq!(reader.remaining(), 0);
    }
}

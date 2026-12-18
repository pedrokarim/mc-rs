//! États des blocs de la palette (`data/canonical_block_states.nbt`, indice = runtime ID).
//!
//! Accès en temps constant au nom et aux propriétés d'un état, et passage d'un état à son voisin qui ne diffère
//! que d'une propriété (`with_int`, `with_bool`, `with_str`) : c'est ce que fait PMMP en (dé)sérialisant ses
//! objets `Block` (`BlockStateReader` / `BlockStateWriter`). Aucun runtime ID n'est écrit en dur : tout passe
//! par les noms et les propriétés de la palette.

use std::collections::HashMap;
use std::sync::LazyLock;

use mc_rs_nbt::NbtTag;

/// Valeur d'une propriété d'état.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StateValue {
    Byte(i8),
    Int(i32),
    Str(&'static str),
}

impl StateValue {
    /// Valeur entière (octet ou entier).
    pub fn as_int(self) -> Option<i32> {
        match self {
            StateValue::Byte(v) => Some(v as i32),
            StateValue::Int(v) => Some(v),
            StateValue::Str(_) => None,
        }
    }
}

/// Un nom de bloc et ses propriétés.
struct BlockType {
    name: &'static str,
    /// Clés triées.
    keys: Vec<&'static str>,
    /// Valeurs connues de chaque clé (même ordre que `keys`).
    values: Vec<Vec<StateValue>>,
    /// Indices de valeurs → runtime ID.
    ids: HashMap<Box<[u16]>, u32>,
    /// Premier runtime ID du nom (état par défaut de `BLOCKS.get`).
    first: u32,
}

struct Palette {
    types: Vec<BlockType>,
    by_name: HashMap<&'static str, usize>,
    /// Runtime ID → type.
    type_of: Vec<u16>,
    /// Runtime ID → indices de valeurs (ordre des clés du type).
    values_of: Vec<Box<[u16]>>,
    /// Version des états de la palette (champ `version`), écrite avec un état dans un block entity.
    version: i32,
}

fn leak(s: &str) -> &'static str {
    Box::leak(s.to_string().into_boxed_str())
}

static PALETTE: LazyLock<Palette> = LazyLock::new(|| {
    let bytes = include_bytes!("../../data/canonical_block_states.nbt");
    let mut buf = &bytes[..];
    let mut raw: Vec<(String, Vec<(String, StateValue)>)> = Vec::new();
    let mut strings: HashMap<String, &'static str> = HashMap::new();
    let mut version = 0;
    while !buf.is_empty() {
        let root =
            mc_rs_nbt::read_nbt_network(&mut buf).expect("canonical_block_states.nbt valide");
        let runtime_id = raw.len();
        if let Some(NbtTag::Int(v)) = root.compound.get("version") {
            version = version.max(*v);
        }
        let name = match root.compound.get("name") {
            Some(NbtTag::String(name)) => name.clone(),
            _ => panic!("état {runtime_id} sans nom"),
        };
        let mut props = Vec::new();
        if let Some(NbtTag::Compound(states)) = root.compound.get("states") {
            for (key, value) in states {
                let value = match value {
                    NbtTag::Byte(v) => StateValue::Byte(*v),
                    NbtTag::Int(v) => StateValue::Int(*v),
                    NbtTag::String(v) => {
                        StateValue::Str(strings.entry(v.clone()).or_insert_with(|| leak(v)))
                    }
                    other => panic!(
                        "{name} : état {key} de type {} non géré",
                        other.tag_type_id()
                    ),
                };
                props.push((key.clone(), value));
            }
        }
        props.sort_by(|a, b| a.0.cmp(&b.0));
        raw.push((name, props));
    }

    let mut types: Vec<BlockType> = Vec::new();
    let mut by_name: HashMap<&'static str, usize> = HashMap::new();
    for (id, (name, props)) in raw.iter().enumerate() {
        let index = match by_name.get(name.as_str()) {
            Some(&i) => i,
            None => {
                let name = leak(name);
                types.push(BlockType {
                    name,
                    keys: props.iter().map(|(k, _)| leak(k)).collect(),
                    values: vec![Vec::new(); props.len()],
                    ids: HashMap::new(),
                    first: id as u32,
                });
                by_name.insert(name, types.len() - 1);
                types.len() - 1
            }
        };
        let block = &mut types[index];
        assert_eq!(
            block.keys.len(),
            props.len(),
            "{name} : états aux clés différentes"
        );
        for (slot, (_, value)) in props.iter().enumerate() {
            if !block.values[slot].contains(value) {
                block.values[slot].push(*value);
            }
        }
    }
    for block in &mut types {
        for values in &mut block.values {
            values.sort_by_key(|v| match v {
                StateValue::Byte(b) => (0, *b as i64, ""),
                StateValue::Int(i) => (1, *i as i64, ""),
                StateValue::Str(s) => (2, 0, *s),
            });
        }
    }
    let mut type_of = Vec::with_capacity(raw.len());
    let mut values_of = Vec::with_capacity(raw.len());
    for (id, (name, props)) in raw.iter().enumerate() {
        let index = by_name[name.as_str()];
        let block = &mut types[index];
        let key: Box<[u16]> = props
            .iter()
            .enumerate()
            .map(|(slot, (_, v))| block.values[slot].iter().position(|x| x == v).unwrap() as u16)
            .collect();
        block.ids.insert(key.clone(), id as u32);
        type_of.push(index as u16);
        values_of.push(key);
    }
    Palette {
        types,
        by_name,
        type_of,
        values_of,
        version,
    }
});

fn block_type(id: u32) -> Option<&'static BlockType> {
    let palette = &*PALETTE;
    palette
        .type_of
        .get(id as usize)
        .map(|&t| &palette.types[t as usize])
}

/// Nombre d'états de la palette.
pub fn state_count() -> u32 {
    PALETTE.type_of.len() as u32
}

/// Nom complet (`minecraft:wheat`) d'un état ; chaîne vide hors palette.
pub fn name(id: u32) -> &'static str {
    block_type(id).map_or("", |t| t.name)
}

/// Numeric block IDs from before block names (`data/legacy_block_ids.json`, CloudburstData, up to 1.21.50 blocks).
static LEGACY_IDS: LazyLock<HashMap<String, i32>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../data/legacy_block_ids.json")).unwrap_or_default()
});

/// Numeric ID of the block of a state (595 for `minecraft:copper_block`), `None` for a block added after 1.21.50.
/// BDS 1.26.70.3 still puts it in the copper waxing statistic.
pub fn legacy_id(id: u32) -> Option<i32> {
    LEGACY_IDS.get(name(id)).copied()
}

/// Nom sans l'espace de noms (`wheat`).
pub fn short_name(id: u32) -> &'static str {
    let name = name(id);
    name.strip_prefix("minecraft:").unwrap_or(name)
}

/// Premier état (état par défaut) d'un nom de bloc, avec ou sans `minecraft:`.
pub fn default_state(name: &str) -> Option<u32> {
    let palette = &*PALETTE;
    let found = palette.by_name.get(name).or_else(|| {
        if name.contains(':') {
            None
        } else {
            palette.by_name.get(format!("minecraft:{name}").as_str())
        }
    })?;
    Some(palette.types[*found].first)
}

/// Tous les états d'un nom de bloc.
pub fn states_of(name: &str) -> Vec<u32> {
    let Some(first) = default_state(name) else {
        return Vec::new();
    };
    let block = block_type(first).unwrap();
    let mut ids: Vec<u32> = block.ids.values().copied().collect();
    ids.sort_unstable();
    ids
}

/// Même nom de bloc (PMMP `hasSameTypeId`).
pub fn same_type(a: u32, b: u32) -> bool {
    let palette = &*PALETTE;
    match (
        palette.type_of.get(a as usize),
        palette.type_of.get(b as usize),
    ) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// Valeur d'une propriété.
pub fn get(id: u32, key: &str) -> Option<StateValue> {
    let block = block_type(id)?;
    let slot = block.keys.iter().position(|k| *k == key)?;
    let value_index = PALETTE.values_of[id as usize][slot];
    Some(block.values[slot][value_index as usize])
}

/// Vrai si l'état a cette propriété.
pub fn has(id: u32, key: &str) -> bool {
    block_type(id).is_some_and(|b| b.keys.contains(&key))
}

pub fn get_int(id: u32, key: &str) -> Option<i32> {
    get(id, key)?.as_int()
}

pub fn get_bool(id: u32, key: &str) -> Option<bool> {
    get_int(id, key).map(|v| v != 0)
}

pub fn get_str(id: u32, key: &str) -> Option<&'static str> {
    match get(id, key)? {
        StateValue::Str(s) => Some(s),
        _ => None,
    }
}

/// État identique sauf la propriété `key`, qui prend `value` ; `None` si la propriété ou la valeur n'existe pas.
pub fn with(id: u32, key: &str, value: StateValue) -> Option<u32> {
    let block = block_type(id)?;
    let slot = block.keys.iter().position(|k| *k == key)?;
    let value_index = block.values[slot].iter().position(|v| *v == value)? as u16;
    let mut indices = PALETTE.values_of[id as usize].clone();
    indices[slot] = value_index;
    block.ids.get(&indices).copied()
}

/// `with` pour une propriété entière (octet ou entier, selon la palette).
pub fn with_int(id: u32, key: &str, value: i32) -> Option<u32> {
    match get(id, key)? {
        StateValue::Byte(_) => with(id, key, StateValue::Byte(i8::try_from(value).ok()?)),
        StateValue::Int(_) => with(id, key, StateValue::Int(value)),
        StateValue::Str(_) => None,
    }
}

pub fn with_bool(id: u32, key: &str, value: bool) -> Option<u32> {
    with_int(id, key, value as i32)
}

pub fn with_str(id: u32, key: &str, value: &str) -> Option<u32> {
    let block = block_type(id)?;
    let slot = block.keys.iter().position(|k| *k == key)?;
    let found = block.values[slot]
        .iter()
        .find(|v| matches!(v, StateValue::Str(s) if *s == value))?;
    with(id, key, *found)
}

/// Même état sous un autre nom de bloc (ex. `oak_log` → `stripped_oak_log`), les propriétés communes recopiées et
/// les autres laissées à leur valeur par défaut. `None` si le nom n'existe pas.
pub fn convert(id: u32, new_name: &str) -> Option<u32> {
    let mut target = default_state(new_name)?;
    let Some(source) = block_type(id) else {
        return Some(target);
    };
    for (slot, key) in source.keys.iter().enumerate() {
        let value = source.values[slot][PALETTE.values_of[id as usize][slot] as usize];
        if let Some(next) = with(target, key, value) {
            target = next;
        }
    }
    Some(target)
}

/// Clés et valeurs d'un état, dans l'ordre des clés.
pub fn properties(id: u32) -> Vec<(&'static str, StateValue)> {
    let Some(block) = block_type(id) else {
        return Vec::new();
    };
    block
        .keys
        .iter()
        .enumerate()
        .map(|(slot, key)| {
            (
                *key,
                block.values[slot][PALETTE.values_of[id as usize][slot] as usize],
            )
        })
        .collect()
}

/// Compound d'un état tel que le jeu l'écrit dans un block entity (`movingBlock` d'un bloc poussé par un
/// piston) : `name`, `states`, `version`.
pub fn to_nbt(id: u32) -> mc_rs_nbt::NbtCompound {
    let mut states = mc_rs_nbt::NbtCompound::new();
    for (key, value) in properties(id) {
        let tag = match value {
            StateValue::Byte(v) => NbtTag::Byte(v),
            StateValue::Int(v) => NbtTag::Int(v),
            StateValue::Str(v) => NbtTag::String(v.to_string()),
        };
        states.insert(key.to_string(), tag);
    }
    let mut c = mc_rs_nbt::NbtCompound::new();
    c.insert("name".into(), NbtTag::String(name(id).to_string()));
    c.insert("states".into(), NbtTag::Compound(states));
    c.insert("version".into(), NbtTag::Int(PALETTE.version));
    c
}

/// Inverse de `to_nbt` : l'état d'un compound `name` + `states`, `None` s'il n'est pas dans la palette.
pub fn from_nbt(c: &mc_rs_nbt::NbtCompound) -> Option<u32> {
    let Some(NbtTag::String(block_name)) = c.get("name") else {
        return None;
    };
    let mut id = default_state(block_name)?;
    if let Some(NbtTag::Compound(states)) = c.get("states") {
        for (key, tag) in states {
            let value = match tag {
                NbtTag::Byte(v) => StateValue::Byte(*v),
                NbtTag::Int(v) => StateValue::Int(*v),
                NbtTag::String(v) => {
                    id = with_str(id, key, v)?;
                    continue;
                }
                _ => return None,
            };
            id = with(id, key, value)?;
        }
    }
    Some(id)
}

/// Valeurs connues d'une propriété d'un bloc.
pub fn values(id: u32, key: &str) -> Vec<StateValue> {
    let Some(block) = block_type(id) else {
        return Vec::new();
    };
    block
        .keys
        .iter()
        .position(|k| *k == key)
        .map(|slot| block.values[slot].clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_registry::BLOCKS;

    /// Numeric IDs BDS 1.26.70.3 puts in the copper waxing statistic (`succes/cire-*`, `succes/decire-hache`), and
    /// the trial key's network ID in its ItemUsed statistic (`succes/cle-coffre-fort`).
    #[test]
    fn legacy_ids_match_bds() {
        assert_eq!(legacy_id(BLOCKS.get("minecraft:copper_block")), Some(595));
        assert_eq!(legacy_id(BLOCKS.get("minecraft:waxed_copper")), Some(599));
        let bulb = default_state("minecraft:copper_bulb").unwrap();
        assert_eq!(legacy_id(bulb), Some(1031));
        assert_eq!(
            crate::item_registry::network_id("minecraft:trial_key"),
            Some(885)
        );
    }

    #[test]
    fn names_are_known_for_every_state() {
        assert_eq!(
            state_count(),
            crate::world::block_registry_data::PALETTE_STATE_COUNT
        );
        let wheat = BLOCKS.get("minecraft:wheat");
        for id in states_of("minecraft:wheat") {
            assert_eq!(name(id), "minecraft:wheat");
            assert!(same_type(id, wheat));
        }
        assert_eq!(states_of("minecraft:wheat").len(), 8);
        assert_eq!(short_name(BLOCKS.stone), "stone");
    }

    #[test]
    fn with_changes_a_single_property() {
        let wheat = default_state("wheat").unwrap();
        let ripe = with_int(wheat, "growth", 7).unwrap();
        assert_eq!(get_int(ripe, "growth"), Some(7));
        assert_eq!(with_int(ripe, "growth", 0), Some(wheat));
        assert_eq!(with_int(wheat, "growth", 8), None);
        assert_eq!(with_int(wheat, "age", 1), None);

        let door = default_state("wooden_door").unwrap();
        let open = with_bool(door, "open_bit", true).unwrap();
        assert_eq!(get_bool(open, "open_bit"), Some(true));
        let west = with_str(open, "minecraft:cardinal_direction", "west").unwrap();
        assert_eq!(get_str(west, "minecraft:cardinal_direction"), Some("west"));
        assert_eq!(get_bool(west, "open_bit"), Some(true));
    }

    #[test]
    fn convert_copies_shared_properties() {
        let log = with_str(default_state("oak_log").unwrap(), "pillar_axis", "x").unwrap();
        let stripped = convert(log, "stripped_oak_log").unwrap();
        assert_eq!(name(stripped), "minecraft:stripped_oak_log");
        assert_eq!(get_str(stripped, "pillar_axis"), Some("x"));
    }
}

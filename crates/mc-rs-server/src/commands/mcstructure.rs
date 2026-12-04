//! Fichiers `.mcstructure` (NBT little-endian, non compressé), format des structures de Bedrock
//! (`/structure`, blocs de structure, packs) :
//!
//! ```text
//! format_version: Int 1
//! size: [Int ×3]
//! structure_world_origin: [Int ×3]
//! structure:
//!   block_indices: [[Int …] couche principale, [Int …] seconde couche]   (-1 = rien)
//!   entities: [Compound …]
//!   palette: { default: { block_palette: [{name, states, version}], block_position_data: {} } }
//! ```
//!
//! Les indices parcourent la boîte avec z le plus rapide, puis y, puis x.

use mc_rs_nbt::{NbtCompound, NbtRoot, NbtTag};

use crate::world::block_registry::BLOCKS;
use crate::world::block_state_lookup;

/// Structure en mémoire : taille, blocs par couche (runtime IDs, `None` = laisser tel quel).
#[derive(Debug, Clone, PartialEq)]
pub struct McStructure {
    pub size: [i32; 3],
    pub origin: [i32; 3],
    pub blocks: Vec<Option<u32>>,
    /// Seconde couche (eau des blocs immergés), même ordre.
    pub extra: Vec<Option<u32>>,
}

impl McStructure {
    pub fn volume(size: [i32; 3]) -> usize {
        size.iter().map(|s| (*s).max(0) as usize).product()
    }

    /// Indice d'une position locale.
    pub fn index(&self, x: i32, y: i32, z: i32) -> usize {
        ((x * self.size[1] + y) * self.size[2] + z) as usize
    }

    /// Position locale d'un indice.
    pub fn local(&self, index: usize) -> [i32; 3] {
        let index = index as i32;
        let z = index % self.size[2];
        let y = (index / self.size[2]) % self.size[1];
        let x = index / (self.size[2] * self.size[1]);
        [x, y, z]
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut palette: Vec<u32> = Vec::new();
        let mut layer = |blocks: &[Option<u32>]| -> NbtTag {
            NbtTag::List(
                blocks
                    .iter()
                    .map(|block| {
                        NbtTag::Int(match block {
                            Some(id) => match palette.iter().position(|p| p == id) {
                                Some(i) => i as i32,
                                None => {
                                    palette.push(*id);
                                    palette.len() as i32 - 1
                                }
                            },
                            None => -1,
                        })
                    })
                    .collect(),
            )
        };
        let indices = NbtTag::List(vec![layer(&self.blocks), layer(&self.extra)]);
        let block_palette = palette
            .iter()
            .map(|&id| {
                let mut entry = NbtCompound::new();
                entry.insert(
                    "name".into(),
                    NbtTag::String(BLOCKS.name_for(id).unwrap_or("minecraft:air").to_string()),
                );
                entry.insert(
                    "states".into(),
                    NbtTag::Compound(block_state_lookup::states_nbt(id)),
                );
                entry.insert(
                    "version".into(),
                    NbtTag::Int(block_state_lookup::block_version()),
                );
                NbtTag::Compound(entry)
            })
            .collect();
        let mut default = NbtCompound::new();
        default.insert("block_palette".into(), NbtTag::List(block_palette));
        default.insert(
            "block_position_data".into(),
            NbtTag::Compound(NbtCompound::new()),
        );
        let mut palettes = NbtCompound::new();
        palettes.insert("default".into(), NbtTag::Compound(default));
        let mut structure = NbtCompound::new();
        structure.insert("block_indices".into(), indices);
        structure.insert("entities".into(), NbtTag::List(Vec::new()));
        structure.insert("palette".into(), NbtTag::Compound(palettes));
        let mut root = NbtCompound::new();
        root.insert("format_version".into(), NbtTag::Int(1));
        root.insert("size".into(), int_list(self.size));
        root.insert("structure_world_origin".into(), int_list(self.origin));
        root.insert("structure".into(), NbtTag::Compound(structure));
        let mut buf = bytes::BytesMut::new();
        mc_rs_nbt::write_nbt_le(&mut buf, &NbtRoot::new("", root));
        buf.to_vec()
    }

    /// Lit un `.mcstructure` ; `None` si le fichier n'en est pas un. Les blocs que la palette du serveur
    /// ne connaît pas deviennent de l'air.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let mut buf = bytes;
        let root = mc_rs_nbt::read_nbt_le(&mut buf).ok()?.compound;
        let size = read_int3(root.get("size")?)?;
        let origin = root
            .get("structure_world_origin")
            .and_then(read_int3)
            .unwrap_or_default();
        let NbtTag::Compound(structure) = root.get("structure")? else {
            return None;
        };
        let palette: Vec<u32> = match structure
            .get("palette")
            .and_then(|p| compound(p)?.get("default"))
            .and_then(|d| compound(d)?.get("block_palette"))
        {
            Some(NbtTag::List(entries)) => entries.iter().map(palette_entry).collect(),
            _ => Vec::new(),
        };
        let Some(NbtTag::List(layers)) = structure.get("block_indices") else {
            return None;
        };
        let volume = Self::volume(size);
        let read_layer = |tag: Option<&NbtTag>| -> Vec<Option<u32>> {
            let mut out = vec![None; volume];
            if let Some(NbtTag::List(values)) = tag {
                for (slot, value) in out.iter_mut().zip(values) {
                    if let NbtTag::Int(i) = value {
                        *slot = usize::try_from(*i)
                            .ok()
                            .and_then(|i| palette.get(i).copied());
                    }
                }
            }
            out
        };
        Some(Self {
            size,
            origin,
            blocks: read_layer(layers.first()),
            extra: read_layer(layers.get(1)),
        })
    }
}

fn int_list(values: [i32; 3]) -> NbtTag {
    NbtTag::List(values.iter().map(|v| NbtTag::Int(*v)).collect())
}

fn read_int3(tag: &NbtTag) -> Option<[i32; 3]> {
    let NbtTag::List(values) = tag else {
        return None;
    };
    let mut out = [0; 3];
    for (slot, value) in out.iter_mut().zip(values) {
        let NbtTag::Int(v) = value else {
            return None;
        };
        *slot = *v;
    }
    (values.len() == 3).then_some(out)
}

fn compound(tag: &NbtTag) -> Option<&NbtCompound> {
    match tag {
        NbtTag::Compound(c) => Some(c),
        _ => None,
    }
}

/// Runtime ID d'une entrée de palette `{name, states}`.
fn palette_entry(tag: &NbtTag) -> u32 {
    let Some(entry) = compound(tag) else {
        return BLOCKS.air;
    };
    let Some(NbtTag::String(name)) = entry.get("name") else {
        return BLOCKS.air;
    };
    let states: Vec<(String, String)> = match entry.get("states") {
        Some(NbtTag::Compound(states)) => states
            .iter()
            .filter_map(|(key, value)| {
                let text = match value {
                    NbtTag::Byte(v) => v.to_string(),
                    NbtTag::Int(v) => v.to_string(),
                    NbtTag::String(v) => v.clone(),
                    _ => return None,
                };
                Some((key.clone(), text))
            })
            .collect(),
        _ => Vec::new(),
    };
    block_state_lookup::resolve_states(name, &states).unwrap_or(BLOCKS.air)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_blocks_and_order() {
        let stone = BLOCKS.get("minecraft:stone");
        let wheat =
            block_state_lookup::resolve_states("wheat", &[("growth".into(), "7".into())]).unwrap();
        let size = [2, 3, 4];
        let mut structure = McStructure {
            size,
            origin: [10, 64, -5],
            blocks: vec![Some(BLOCKS.air); McStructure::volume(size)],
            extra: vec![None; McStructure::volume(size)],
        };
        let i = structure.index(1, 2, 3);
        assert_eq!(structure.local(i), [1, 2, 3]);
        structure.blocks[i] = Some(wheat);
        structure.blocks[0] = Some(stone);
        let decoded = McStructure::decode(&structure.encode()).unwrap();
        assert_eq!(decoded, structure);
    }
}

//! Couleurs des blocs sur une carte et teintes des biomes : `data/map_colors.json`, produit par
//! `scripts/dev/build_map_colors.py` depuis le relevé de BDS (`mapColor`, `tintMethod`).

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

/// Teinte qu'un bloc reçoit sur la carte (`tintMethod` de BDS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Tint {
    None,
    RedStoneWire,
    Stem,
    DefaultFoliage,
    DryFoliage,
    Water,
    Grass,
    BirchFoliage,
    EvergreenFoliage,
}

/// Teintes d'un biome, en ARGB.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct BiomeTints {
    pub grass: u32,
    pub foliage: u32,
    pub dry_foliage: u32,
    pub water: u32,
}

#[derive(Deserialize)]
struct Raw {
    state_count: usize,
    colors: Vec<(u32, Tint)>,
    state_colors: Vec<(u32, u32, usize)>,
    birch_foliage: u32,
    evergreen_foliage: u32,
    biomes: HashMap<String, BiomeTints>,
}

pub struct Table {
    /// Indice dans `colors` de chaque runtime ID.
    states: Vec<u16>,
    colors: Vec<(u32, Tint)>,
    pub birch_foliage: u32,
    pub evergreen_foliage: u32,
    biomes: HashMap<String, BiomeTints>,
}

pub static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let raw: Raw = serde_json::from_str(include_str!("../../data/map_colors.json"))
        .expect("data/map_colors.json illisible");
    let mut states = vec![0u16; raw.state_count];
    for (first, last, color) in raw.state_colors {
        for state in &mut states[first as usize..=last as usize] {
            *state = color as u16;
        }
    }
    Table {
        states,
        colors: raw.colors,
        birch_foliage: raw.birch_foliage,
        evergreen_foliage: raw.evergreen_foliage,
        biomes: raw.biomes,
    }
});

impl Table {
    /// Couleur ARGB et teinte de l'état `runtime_id` ; transparent hors de la palette.
    pub fn state(&self, runtime_id: u32) -> (u32, Tint) {
        let index = self.states.get(runtime_id as usize).copied().unwrap_or(0);
        self.colors[usize::from(index)]
    }

    /// Teintes du biome `name` ; celles des plaines pour un biome inconnu.
    pub fn biome(&self, name: &str) -> BiomeTints {
        self.biomes
            .get(name)
            .or_else(|| self.biomes.get("minecraft:plains"))
            .copied()
            .unwrap_or(BiomeTints {
                grass: 0xFF91_BD59,
                foliage: 0xFF77_AB2F,
                dry_foliage: 0xFF77_AB2F,
                water: 0xFF44_AFF5,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn every_palette_state_has_an_entry() {
        assert_eq!(
            TABLE.states.len(),
            crate::block::state::state_count() as usize
        );
    }

    #[test]
    fn stone_is_grey_air_is_transparent_water_is_tinted() {
        assert_eq!(
            TABLE.state(BLOCKS.get("minecraft:stone")),
            (0xFF70_7070, Tint::None)
        );
        assert_eq!(TABLE.state(BLOCKS.air).0 >> 24, 0);
        assert_eq!(TABLE.state(BLOCKS.get("minecraft:water")).1, Tint::Water);
    }
}

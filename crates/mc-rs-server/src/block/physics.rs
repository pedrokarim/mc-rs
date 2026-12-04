//! Propriétés physiques des états relevées sur BDS (dump d'Allay, `data/block_physics.json`, produit par
//! `scripts/dev/build_block_physics.py`) : appui de chaque face (PMMP `SupportType`), inflammabilité (PMMP
//! `getFlammability` / `getFlameEncouragement`), lumière filtrée et émise, instrument du bloc de notes posé dessus.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

use super::facing::Facing;

const DATA_JSON: &str = include_str!("../../data/block_physics.json");

#[derive(Deserialize)]
struct RawData {
    state_count: u32,
    support: HashMap<String, Vec<[u32; 2]>>,
    fire: HashMap<String, Vec<[u32; 2]>>,
    light_dampening: HashMap<String, Vec<[u32; 2]>>,
    light_emission: HashMap<String, Vec<[u32; 2]>>,
    collision: Vec<[u32; 2]>,
    solid: Vec<[u32; 2]>,
    instruments: HashMap<String, Vec<String>>,
}

struct Data {
    /// Par état, six codes (bits 1 centre, 2 bord, 4 pleine), dans l'ordre des faces.
    support: Vec<[u8; 6]>,
    /// Par état, (`burnOdds`, `flameOdds`).
    fire: Vec<(u8, u8)>,
    dampening: Vec<u8>,
    emission: Vec<u8>,
    /// Par état, une boîte de collision au moins.
    collision: Vec<bool>,
    /// Par état, solide pour BDS (`isSolid`, matériau).
    solid: Vec<bool>,
    /// Par nom de bloc, instrument du bloc de notes posé dessus (absent : piano, 0).
    instruments: HashMap<String, u8>,
}

static DATA: LazyLock<Data> = LazyLock::new(|| {
    let raw: RawData = serde_json::from_str(DATA_JSON).expect("block_physics.json valide");
    let count = crate::world::block_registry_data::PALETTE_STATE_COUNT;
    assert_eq!(
        raw.state_count, count,
        "block_physics.json ne correspond pas à la palette : relancer scripts/dev/build_block_physics.py"
    );
    let n = count as usize;
    let mut data = Data {
        support: vec![[0; 6]; n],
        fire: vec![(0, 0); n],
        dampening: vec![0; n],
        emission: vec![0; n],
        collision: vec![false; n],
        solid: vec![false; n],
        instruments: HashMap::new(),
    };
    for (instrument, names) in raw.instruments {
        let instrument: u8 = instrument.parse().expect("instrument invalide");
        for name in names {
            data.instruments.insert(name, instrument);
        }
    }
    for [first, last] in raw.collision {
        data.collision[first as usize..=last as usize].fill(true);
    }
    for [first, last] in raw.solid {
        data.solid[first as usize..=last as usize].fill(true);
    }
    for (code, ranges) in raw.support {
        let bytes = code.as_bytes();
        assert_eq!(bytes.len(), 6, "code d'appui invalide : {code}");
        let mut faces = [0u8; 6];
        for (i, b) in bytes.iter().enumerate() {
            faces[i] = b - b'0';
        }
        for [first, last] in ranges {
            data.support[first as usize..=last as usize].fill(faces);
        }
    }
    for (pair, ranges) in raw.fire {
        let (burn, flame) = pair.split_once(',').expect("couple feu invalide");
        let value = (burn.parse().unwrap(), flame.parse().unwrap());
        for [first, last] in ranges {
            data.fire[first as usize..=last as usize].fill(value);
        }
    }
    for (value, ranges) in raw.light_dampening {
        let value: u8 = value.parse().unwrap();
        for [first, last] in ranges {
            data.dampening[first as usize..=last as usize].fill(value);
        }
    }
    for (value, ranges) in raw.light_emission {
        let value: u8 = value.parse().unwrap();
        for [first, last] in ranges {
            data.emission[first as usize..=last as usize].fill(value);
        }
    }
    data
});

/// Appui offert par une face d'un bloc (PMMP `SupportType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Support(u8);

impl Support {
    /// PMMP `SupportType::NONE`.
    pub const NONE: Support = Support(0);

    /// PMMP `SupportType::FULL`.
    pub fn is_full(self) -> bool {
        self.0 & 4 != 0
    }

    /// PMMP `hasCenterSupport` (pleine ou centre).
    pub fn has_center_support(self) -> bool {
        self.0 & 1 != 0
    }

    /// PMMP `hasEdgeSupport` (pleine ou bord).
    pub fn has_edge_support(self) -> bool {
        self.0 & 2 != 0
    }
}

/// PMMP `Block::getSupportType($facing)`.
pub fn support(id: u32, face: Facing) -> Support {
    Support(
        DATA.support
            .get(id as usize)
            .map_or(0, |faces| faces[face as usize]),
    )
}

/// PMMP `isFullCube` : les six faces pleines.
pub fn is_full_cube(id: u32) -> bool {
    DATA.support
        .get(id as usize)
        .is_some_and(|faces| faces.iter().all(|f| f & 4 != 0))
}

/// PMMP `isSolid`, rendu par « a une boîte de collision » et pas un liquide : PMMP le code classe par classe
/// (faux pour `Flowable`, l'air et les liquides). Écart connu : tapis et couches de neige, `Flowable` chez PMMP,
/// ont une collision chez BDS et comptent ici comme solides.
pub fn is_solid(id: u32) -> bool {
    DATA.collision.get(id as usize).copied().unwrap_or(false)
}

/// Bloc solide pour BDS (`isSolid` du dump d'Allay : matériau solide). Base des conducteurs de redstone
/// (`block::redstone::is_conductor`) ; à ne pas confondre avec [`is_solid`] (boîte de collision, PMMP).
pub fn is_material_solid(id: u32) -> bool {
    DATA.solid.get(id as usize).copied().unwrap_or(false)
}

/// Instrument d'un bloc de notes posé sur ce bloc (indice de `NoteSound` : 0 piano, 4 basse, 6 cloche…).
pub fn note_instrument(id: u32) -> u8 {
    DATA.instruments
        .get(super::state::name(id))
        .copied()
        .unwrap_or(0)
}

/// PMMP `getFlammability` (BDS `burnOdds`).
pub fn flammability(id: u32) -> u8 {
    DATA.fire.get(id as usize).map_or(0, |f| f.0)
}

/// PMMP `getFlameEncouragement` (BDS `flameOdds`).
pub fn flame_encouragement(id: u32) -> u8 {
    DATA.fire.get(id as usize).map_or(0, |f| f.1)
}

/// PMMP `isFlammable`.
pub fn is_flammable(id: u32) -> bool {
    flammability(id) > 0
}

/// Lumière filtrée (0 à 15).
pub fn light_dampening(id: u32) -> u8 {
    DATA.dampening.get(id as usize).copied().unwrap_or(0)
}

/// Lumière émise (0 à 15).
pub fn light_emission(id: u32) -> u8 {
    DATA.emission.get(id as usize).copied().unwrap_or(0)
}

/// PMMP `isTransparent` : laisse passer la lumière (filtre < 15).
pub fn is_transparent(id: u32) -> bool {
    light_dampening(id) < 15
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn supports_follow_collision_shapes() {
        assert!(is_full_cube(BLOCKS.stone));
        assert!(!is_full_cube(BLOCKS.air));
        assert!(is_solid(BLOCKS.stone) && is_solid(BLOCKS.get("minecraft:glass")));
        assert!(!is_solid(BLOCKS.air) && !is_solid(BLOCKS.get("minecraft:torch")));
        assert!(!is_solid(BLOCKS.water));
        let fence = BLOCKS.get("minecraft:oak_fence");
        assert!(support(fence, Facing::Up).has_center_support());
        assert!(!support(fence, Facing::Up).has_edge_support());
        let slab = BLOCKS.get("minecraft:oak_slab");
        assert!(support(slab, Facing::Down).is_full());
        assert!(!support(slab, Facing::Up).has_center_support());
        let cauldron = BLOCKS.get("minecraft:cauldron");
        assert!(support(cauldron, Facing::Up).has_edge_support());
        assert!(!support(cauldron, Facing::Up).is_full());
    }

    #[test]
    fn fire_and_light_values() {
        assert_eq!(flammability(BLOCKS.get("minecraft:short_grass")), 100);
        assert_eq!(flame_encouragement(BLOCKS.oak_leaves), 30);
        assert_eq!(flammability(BLOCKS.stone), 0);
        assert_eq!(light_emission(BLOCKS.get("minecraft:torch")), 14);
        assert_eq!(light_dampening(BLOCKS.stone), 15);
        assert!(is_transparent(BLOCKS.get("minecraft:glass")));
    }
}

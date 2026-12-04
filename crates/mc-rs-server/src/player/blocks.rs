//! Ce que le joueur lit des blocs : nom d'un état quelconque (pas seulement le premier état ; les
//! états d'un même bloc sont contigus dans la palette, le nom est celui du bloc dont le premier
//! état est le plus proche en dessous) et blocs qui étouffent (`data/block_suffocates.json`,
//! exporté de PMMP par `scripts/pmmp/export_suffocation_data.php`).

use std::sync::LazyLock;

use crate::world::block_registry_data::{BLOCK_NAME_TO_FIRST_RUNTIME_ID, PALETTE_STATE_COUNT};

static BY_FIRST_ID: LazyLock<Vec<(u32, &'static str)>> = LazyLock::new(|| {
    let mut v: Vec<(u32, &'static str)> = BLOCK_NAME_TO_FIRST_RUNTIME_ID
        .iter()
        .map(|&(name, id)| (id, name))
        .collect();
    v.sort_unstable_by_key(|&(id, _)| id);
    v
});

/// Nom (`minecraft:…`) du bloc auquel appartient l'état `runtime_id`.
pub fn state_name(runtime_id: u32) -> Option<&'static str> {
    if runtime_id >= PALETTE_STATE_COUNT {
        return None;
    }
    let table = &*BY_FIRST_ID;
    let i = table.partition_point(|&(id, _)| id <= runtime_id);
    i.checked_sub(1).map(|i| table[i].1)
}

const SUFFOCATES_JSON: &str = include_str!("../../data/block_suffocates.json");

#[derive(serde::Deserialize)]
struct SuffocationData {
    palette_states: u32,
    suffocating_ranges: Vec<[u32; 2]>,
}

static SUFFOCATES: LazyLock<Vec<bool>> = LazyLock::new(|| {
    let raw: SuffocationData =
        serde_json::from_str(SUFFOCATES_JSON).expect("block_suffocates.json valide");
    assert_eq!(
        raw.palette_states, PALETTE_STATE_COUNT,
        "block_suffocates.json ne correspond pas à la palette : relancer scripts/pmmp/export_suffocation_data.php"
    );
    let mut table = vec![false; PALETTE_STATE_COUNT as usize];
    for [first, last] in raw.suffocating_ranges {
        table[first as usize..=last as usize].fill(true);
    }
    table
});

/// PMMP `Entity::isInsideOfSolid` pour le bloc des yeux : solide, pas transparent, avec une
/// boîte de collision.
pub fn suffocates(runtime_id: u32) -> bool {
    SUFFOCATES
        .get(runtime_id as usize)
        .copied()
        .unwrap_or(false)
}

/// Vrai si l'état appartient au bloc `name`.
pub fn is(runtime_id: u32, name: &str) -> bool {
    state_name(runtime_id) == Some(name)
}

/// PMMP `instanceof Liquid` : eau ou lave, immobile ou qui coule.
pub fn is_liquid(runtime_id: u32) -> bool {
    matches!(
        state_name(runtime_id),
        Some(
            "minecraft:water"
                | "minecraft:flowing_water"
                | "minecraft:lava"
                | "minecraft:flowing_lava"
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn every_state_of_lava_is_lava() {
        let first = BLOCKS.get("minecraft:lava");
        for depth in 0..16 {
            assert_eq!(state_name(first + depth), Some("minecraft:lava"));
        }
        assert_eq!(
            state_name(BLOCKS.get("minecraft:stone")),
            Some("minecraft:stone")
        );
        assert_eq!(state_name(u32::MAX), None);
    }

    #[test]
    fn stone_suffocates_glass_and_air_do_not() {
        assert!(suffocates(BLOCKS.get("minecraft:stone")));
        assert!(!suffocates(BLOCKS.get("minecraft:glass")));
        assert!(!suffocates(BLOCKS.air));
        assert!(!suffocates(BLOCKS.get("minecraft:oak_slab")));
    }
}

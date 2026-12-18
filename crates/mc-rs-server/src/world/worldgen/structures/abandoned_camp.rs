//! Abandoned camps (`vanilla_1.26.50` pack of BDS 1.26.70.3): `structure_set` `minecraft:abandoned_camp`, a
//! `random_spread` grid ([`GridStructure::AbandonedCamp`]) shared by 18 puzzle structures, one per biome group, each
//! with its tent pool and its `has_biome_tag` filters (`structures/abandoned_camp_*.json` of the `worldgen`
//! archive). The tents are in `data/structures/abandoned_camp/`, the pools in `pools/abandoned_camp.json`
//! (`scripts/dev/build_jigsaw_pools.py`).
//!
//! Only located, for the exploration maps of the camp chests: the structure of a candidate chunk is chosen as Java's
//! `ChunkGenerator.createStructures` does for a set of several structures (weighted draw in
//! `setLargeFeatureSeed(seed, cx, cz)`, an entry whose biome filters refuse the biome at its generation point is
//! removed and the draw starts again). The eight camps aimed at by `/give filled_map 1 <15..22>` on BDS
//! (suite `cartes`) are found at the generation point of the tent, height included.
//!
// shortcut: camps neither placed in the chunks nor answered by `/locate structure`; revisit with their generation
// (camp pieces, tree features, `beard_thin`).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use super::jigsaw::JigsawData;
use super::jigsaw_structure::{Adaptation, JigsawStructure, StartHeight};
use super::placement::GridStructure;
use super::template;
use crate::world::worldgen::noise_chunk::BiomeProbe;
use crate::world::worldgen::rng::JavaRandom;

static DATA: LazyLock<JigsawData> = LazyLock::new(|| {
    JigsawData::parse(template::data_file("pools/abandoned_camp.json").expect("camp pools"))
});

/// The 18 structures of the set, in its order (all of weight 1): identifier without `minecraft:`, tent pool, biome
/// tags all required.
const CAMPS: [(&str, &str, &[&str]); 18] = [
    (
        "abandoned_camp_bamboo_jungle",
        "bamboo_jungle",
        &["bamboo", "jungle"],
    ),
    (
        "abandoned_camp_birch_forest",
        "birch_forest",
        &["birch", "forest"],
    ),
    (
        "abandoned_camp_cherry_grove",
        "cherry_grove",
        &["cherry_grove"],
    ),
    (
        "abandoned_camp_dappled_forest",
        "dappled_forest",
        &["dappled_forest"],
    ),
    (
        "abandoned_camp_flower_forest",
        "flower_forest",
        &["flower_forest"],
    ),
    ("abandoned_camp_forest", "forest", &["forest", "oak_forest"]),
    ("abandoned_camp_meadow", "meadow", &["meadow"]),
    (
        "abandoned_camp_birch_forest_mutated",
        "old_growth_birch_forest",
        &["birch", "forest", "mutated"],
    ),
    (
        "abandoned_camp_mega_taiga",
        "old_growth_pine_taiga",
        &["taiga", "mega"],
    ),
    (
        "abandoned_camp_redwood_taiga_mutated",
        "old_growth_spruce_taiga",
        &["forest", "mega", "mutated", "taiga"],
    ),
    (
        "abandoned_camp_pale_garden",
        "pale_garden",
        &["pale_garden"],
    ),
    ("abandoned_camp_savanna", "savanna", &["savanna"]),
    (
        "abandoned_camp_cold_taiga",
        "snowy_taiga",
        &["cold", "taiga"],
    ),
    (
        "abandoned_camp_jungle_edge",
        "sparse_jungle",
        &["jungle", "edge"],
    ),
    ("abandoned_camp_swampland", "swamp", &["swamp"]),
    ("abandoned_camp_taiga", "taiga", &["taiga"]),
    (
        "abandoned_camp_extreme_hills_plus_trees",
        "windswept_forest",
        &["extreme_hills", "forest"],
    ),
    (
        "abandoned_camp_mesa_plateau_stone",
        "wooded_badlands",
        &["mesa", "plateau"],
    ),
];

/// Tag every camp biome carries, on top of those of its structure.
const CAMP_TAG: &str = "has_structure_abandoned_camp";

struct Camp {
    id: &'static str,
    tags: &'static [&'static str],
    structure: JigsawStructure,
}

static STRUCTURES: LazyLock<Vec<Camp>> = LazyLock::new(|| {
    CAMPS
        .iter()
        .map(|&(id, tent, tags)| Camp {
            id,
            tags,
            // Settings shared by the 18 structures: depth 3, distance 116, height 0 above the surface, margin 10.
            structure: JigsawStructure {
                kind: GridStructure::AbandonedCamp,
                data: &DATA,
                start_pool: Box::leak(
                    format!("minecraft:abandoned_camp/tent/{tent}").into_boxed_str(),
                ),
                max_depth: 3,
                max_distance: (116, 116),
                start_height: StartHeight::Constant(0),
                project_to_surface: true,
                padding: (10, 10),
                // `beard_thin` is not ported: the camps are never assembled (see the shortcut above).
                adaptation: Adaptation::Bury,
                reach: 8,
            },
        })
        .collect()
});

/// Camp of the candidate chunk `(cx, cz)`: its structure and its generation point, `None` when no structure of
/// the set accepts the biome.
fn choose(probe: &BiomeProbe, cx: i32, cz: i32) -> Option<(&'static str, (i32, i32, i32))> {
    let seed = probe.seed();
    let mut rng = JavaRandom::new(0);
    rng.set_large_feature_seed(seed, cx, cz);
    let mut left: Vec<&Camp> = STRUCTURES.iter().collect();
    while !left.is_empty() {
        // `nextInt(total weight)`, then the entry where the running weight goes below zero: all weights are 1.
        let k = rng.next_int(left.len() as i32) as usize;
        let camp = left[k];
        if let Some((x, y, z)) = camp.structure.generation_point(seed, cx, cz) {
            let tags = probe.bedrock_tags(x, y, z);
            let has = |t: &str| tags.iter().any(|b| b == t);
            if has(CAMP_TAG) && camp.tags.iter().all(|t| has(t)) {
                return Some((camp.id, (x, y, z)));
            }
        }
        left.remove(k);
    }
    None
}

type Chosen = Option<(&'static str, (i32, i32, i32))>;
type ChosenCache = HashMap<(u64, i32, i32), Chosen>;
static CHOSEN: LazyLock<Mutex<ChosenCache>> = LazyLock::new(Default::default);

/// [`choose`], kept: the same candidates come back at each map drawn near the same place.
pub(super) fn camp_at(probe: &BiomeProbe, cx: i32, cz: i32) -> Chosen {
    let key = (probe.seed(), cx, cz);
    if let Some(c) = CHOSEN.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return *c;
    }
    let chosen = choose(probe, cx, cz);
    let mut cache = CHOSEN.lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() >= 16_384 {
        cache.clear();
    }
    cache.insert(key, chosen);
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Camps aimed at by the maps of `/give filled_map 1 <value>` on BDS 1.26.70.3 (suite `cartes`, seed
    /// 4817747595384169343): candidate chunk, structure, point followed by the map.
    /// Candidate chunk, structure and generation point of a camp.
    type CampCase = ((i32, i32), &'static str, (i32, i32, i32));

    #[test]
    fn camps_match_bds() {
        let probe = BiomeProbe::new(4_817_747_595_384_169_343);
        let cases: [CampCase; 8] = [
            (
                (304, 393),
                "abandoned_camp_bamboo_jungle",
                (4867, 102, 6292),
            ),
            ((14, 80), "abandoned_camp_birch_forest", (228, 68, 1277)),
            ((232, 358), "abandoned_camp_cherry_grove", (3709, 104, 5732)),
            (
                (-220, -122),
                "abandoned_camp_dappled_forest",
                (-3523, 64, -1948),
            ),
            (
                (281, 130),
                "abandoned_camp_extreme_hills_plus_trees",
                (4493, 77, 2084),
            ),
            (
                (-272, 124),
                "abandoned_camp_flower_forest",
                (-4348, 102, 1981),
            ),
            ((47, 466), "abandoned_camp_pale_garden", (756, 116, 7454)),
            ((-232, -214), "abandoned_camp_swampland", (-3715, 64, -3420)),
        ];
        for ((cx, cz), id, point) in cases {
            assert_eq!(choose(&probe, cx, cz), Some((id, point)), "{id}");
        }
    }
}

//! Plaques de sculk du deep dark : règle `minecraft:sculk_patch_feature` de la passe `after_surface_pass` des
//! packs vanilla de BDS (pack 1.19.10, jamais remplacée depuis), feature `minecraft:sculk_patch_feature` (pack
//! 1.19.30 : 10 curseurs de 32, 64 essais, un tour, catalyseur une fois sur deux, aucune pousse rare).
//!
//! Distribution de la règle : 256 itérations, x et z uniformes dans le chunk, y uniforme de -63 à 255, ordre
//! x, y, z, filtre de biome `deep_dark`. Graine et tirages comme la passe souterraine (`ore_features`) : un
//! générateur tire les positions, un second de même graine sert à toutes les plaques du chunk.
//!
//! La passe vient après les structures (`OverworldGenerator::postProcess` de BDS : structures, lac, donjons,
//! puis `feature_rules`) : les plaques recouvrent aussi les cités antiques. Une plaque s'étend jusqu'à 15 blocs
//! de son départ, donc dans les chunks voisins ; chaque chunk rejoue les plaques des 3 × 3 chunks autour de lui,
//! sur le terrain de leurs voisins avec leurs structures.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use super::bedrock_random::{BedrockRandom, ChunkSeeds};
use super::noise_chunk::{grid_index, terrain_grid, MAX_Y, MIN_Y};
use super::ore_features::{fnv1_64, rule_seed, ChunkBiomes};
use super::sculk::{self, SculkWorld};
use crate::world::block_registry::BLOCKS;

/// Identifiant de la règle, dont le hash sème ses tirages.
const RULE: &str = "minecraft:sculk_patch_feature";
const ITERATIONS: i32 = 256;
/// `y` : `-63 + nextInt(319)` (étendue `[-63, 256]`).
const Y_MIN: i32 = -63;
const Y_RANGE: i32 = 319;

/// Vein rule of the `after_underground_pass` (vanilla pack 1.19.20): `Math.Random(204, 250)` iterations, x and
/// z uniform in the chunk, y uniform from -64 to 255, deep dark biome only.
const VEIN_RULE: &str = "minecraft:sculk_vein_feature";
const VEIN_Y_MIN: i32 = -64;
const VEIN_Y_RANGE: i32 = 320;

/// Plaque du deep dark : celle des cités sans pousse rare.
const DEEP_DARK: sculk::PatchConfig = sculk::PatchConfig {
    extra_growth: (0, 0),
    ..sculk::ANCIENT_CITY
};

/// Changements d'un chunk d'origine : position, bloc avant, bloc après.
type Edits = Arc<Vec<((i32, i32, i32), u32, u32)>>;

/// Clé d'un cache par chunk : graine du monde, chunk.
type ChunkKey = (u64, i32, i32);

/// Plaques déjà simulées, par chunk d'origine : chacune sert aux 3 × 3 chunks autour.
static EDITS: LazyLock<Mutex<HashMap<ChunkKey, Edits>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
const EDITS_CAPACITY: usize = 256;

/// Veins already simulated, per chunk: they stay inside it.
static VEIN_EDITS: LazyLock<Mutex<HashMap<ChunkKey, Edits>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Terrain avant features d'un chunk, avec ses structures : le monde que lisent les plaques.
static VIEWS: LazyLock<Mutex<HashMap<ChunkKey, Arc<[u32]>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
const VIEWS_CAPACITY: usize = 64;

fn view(seed: u64, cx: i32, cz: i32) -> Arc<[u32]> {
    if let Some(v) = VIEWS.lock().unwrap().get(&(seed, cx, cz)) {
        return v.clone();
    }
    let mut grid = terrain_grid(seed, cx, cz);
    super::structures::generate::place_structures(&mut grid, seed, cx, cz);
    let grid: Arc<[u32]> = grid.into();
    let mut cache = VIEWS.lock().unwrap();
    if cache.len() >= VIEWS_CAPACITY {
        cache.clear();
    }
    cache.insert((seed, cx, cz), grid.clone());
    grid
}

/// Biomes of any chunk, by chunk coordinates.
type BiomesOf<'a> = dyn Fn(i32, i32) -> Arc<ChunkBiomes> + 'a;

/// Monde des plaques d'un chunk d'origine : terrain et structures, plus les blocs déjà changés. With
/// `veins`, each chunk also carries the veins of its own `sculk_vein_feature`, laid before the patches.
struct PatchWorld<'a> {
    seed: u64,
    veins: Option<(u16, &'a BiomesOf<'a>)>,
    chunks: HashMap<(i32, i32), Arc<[u32]>>,
    edits: HashMap<(i32, i32, i32), u32>,
}

impl PatchWorld<'_> {
    fn base(&mut self, x: i32, y: i32, z: i32) -> u32 {
        let (seed, cx, cz) = (self.seed, x >> 4, z >> 4);
        let veins = self.veins;
        let chunk = self.chunks.entry((cx, cz)).or_insert_with(|| {
            let terrain = view(seed, cx, cz);
            let Some((deep_dark, biomes_of)) = veins else {
                return terrain;
            };
            let biomes = biomes_of(cx, cz);
            if !biomes.iter().flatten().flatten().any(|&b| b == deep_dark) {
                return terrain;
            }
            let mut grid = terrain.to_vec();
            for &((x, y, z), _, after) in vein_edits_of(seed, cx, cz, &biomes, deep_dark).iter() {
                grid[grid_index((x & 15) as usize, y, (z & 15) as usize)] = after;
            }
            grid.into()
        });
        chunk[grid_index((x & 15) as usize, y, (z & 15) as usize)]
    }
}

impl SculkWorld for PatchWorld<'_> {
    fn get(&mut self, x: i32, y: i32, z: i32) -> u32 {
        if !(MIN_Y..MAX_Y).contains(&y) {
            return BLOCKS.air;
        }
        if let Some(&b) = self.edits.get(&(x, y, z)) {
            return b;
        }
        self.base(x, y, z)
    }

    fn set(&mut self, x: i32, y: i32, z: i32, block: u32) {
        if (MIN_Y..MAX_Y).contains(&y) {
            self.edits.insert((x, y, z), block);
        }
    }
}

/// Positions of a rule of the chunk `(ox, oz)`, kept in the deep dark. Neither rule sets `coordinate_eval_order`:
/// BDS then draws x, z, y, as in the Nether (`nether_biome_features`). Measured on the veins of the ancient city of
/// chunk (105, -41): 37 % of the supported origins drawn x, z, y carry a BDS vein, 10 % drawn x, y, z.
fn positions(
    scatter: &mut BedrockRandom,
    iterations: i32,
    (y_min, y_range): (i32, i32),
    (ox, oz): (i32, i32),
    biomes: &ChunkBiomes,
    deep_dark: u16,
) -> Vec<(i32, i32, i32)> {
    let single = biomes.iter().flatten().flatten().all(|&b| b == deep_dark);
    let mut positions = Vec::with_capacity(iterations.max(0) as usize);
    for _ in 0..iterations {
        let x = scatter.next_int(16);
        let z = scatter.next_int(16);
        let y = y_min + scatter.next_int(y_range);
        if !single {
            if !(MIN_Y..MAX_Y).contains(&y) {
                continue;
            }
            let sub = ((y - MIN_Y) >> 4) as usize;
            if biomes[sub][(x >> 2) as usize][(z >> 2) as usize] != deep_dark {
                continue;
            }
        }
        positions.push((ox * 16 + x, y, oz * 16 + z));
    }
    positions
}

/// Veins of the chunk `(cx, cz)` (`sculk_vein_feature`), kept inside the chunk.
///
/// The iteration count `Math.Random(204, 250)` is evaluated by Molang with the chunk generator, rounded, as in
/// the Nether (`nether_biome_features`).
///
/// shortcut: a vein that spreads past the chunk edge is dropped, while BDS keeps it when the neighbouring chunk
/// is loaded; revisit if vein gaps line up on chunk edges.
fn simulate_veins(seed: u64, cx: i32, cz: i32, biomes: &ChunkBiomes, deep_dark: u16) -> Edits {
    let chunk_seed = ChunkSeeds::new(seed).at(cx, cz);
    let rule_seed = rule_seed(chunk_seed, fnv1_64(VEIN_RULE) as u32);
    let iterations = (204.0 + 46.0 * BedrockRandom::new(chunk_seed).next_float()).round() as i32;
    let mut scatter = BedrockRandom::new(rule_seed);
    let positions = positions(
        &mut scatter,
        iterations,
        (VEIN_Y_MIN, VEIN_Y_RANGE),
        (cx, cz),
        biomes,
        deep_dark,
    );
    let mut world = PatchWorld {
        seed,
        veins: None,
        chunks: HashMap::new(),
        edits: HashMap::new(),
    };
    let mut rng = BedrockRandom::new(rule_seed);
    for pos in positions {
        sculk::place_vein_feature(&mut world, &mut rng, pos);
    }
    let mut edits: Vec<_> = std::mem::take(&mut world.edits)
        .into_iter()
        .filter(|&((x, _, z), _)| x >> 4 == cx && z >> 4 == cz)
        .map(|(p, after)| (p, world.base(p.0, p.1, p.2), after))
        .filter(|&(_, before, after)| before != after)
        .collect();
    edits.sort_unstable_by_key(|&(p, _, _)| p);
    Arc::new(edits)
}

fn vein_edits_of(seed: u64, cx: i32, cz: i32, biomes: &ChunkBiomes, deep_dark: u16) -> Edits {
    if let Some(e) = VEIN_EDITS.lock().unwrap().get(&(seed, cx, cz)) {
        return e.clone();
    }
    let edits = simulate_veins(seed, cx, cz, biomes, deep_dark);
    let mut cache = VEIN_EDITS.lock().unwrap();
    if cache.len() >= EDITS_CAPACITY {
        cache.clear();
    }
    cache.insert((seed, cx, cz), edits.clone());
    edits
}

/// Plaques du chunk d'origine `(ox, oz)`, dont les biomes sont `biomes` et contiennent `deep_dark`.
fn simulate(
    seed: u64,
    ox: i32,
    oz: i32,
    biomes: &ChunkBiomes,
    deep_dark: u16,
    biomes_of: &dyn Fn(i32, i32) -> Arc<ChunkBiomes>,
) -> Edits {
    let rule_seed = rule_seed(ChunkSeeds::new(seed).at(ox, oz), fnv1_64(RULE) as u32);
    let mut scatter = BedrockRandom::new(rule_seed);
    let positions = positions(
        &mut scatter,
        ITERATIONS,
        (Y_MIN, Y_RANGE),
        (ox, oz),
        biomes,
        deep_dark,
    );
    let mut world = PatchWorld {
        seed,
        veins: Some((deep_dark, biomes_of)),
        chunks: HashMap::new(),
        edits: HashMap::new(),
    };
    let mut rng = BedrockRandom::new(rule_seed);
    for pos in positions {
        sculk::place_patch(&mut world, &mut rng, pos, &DEEP_DARK);
    }
    let mut edits: Vec<_> = std::mem::take(&mut world.edits)
        .into_iter()
        .map(|(p, after)| (p, world.base(p.0, p.1, p.2), after))
        .filter(|&(_, before, after)| before != after)
        .collect();
    edits.sort_unstable_by_key(|&(p, _, _)| p);
    Arc::new(edits)
}

fn edits_of(
    seed: u64,
    ox: i32,
    oz: i32,
    biomes: &ChunkBiomes,
    deep_dark: u16,
    biomes_of: &dyn Fn(i32, i32) -> Arc<ChunkBiomes>,
) -> Edits {
    if let Some(e) = EDITS.lock().unwrap().get(&(seed, ox, oz)) {
        return e.clone();
    }
    let edits = simulate(seed, ox, oz, biomes, deep_dark, biomes_of);
    let mut cache = EDITS.lock().unwrap();
    if cache.len() >= EDITS_CAPACITY {
        cache.clear();
    }
    cache.insert((seed, ox, oz), edits.clone());
    edits
}

/// Pose dans `grid` (chunk `(cx, cz)`) les plaques des 3 × 3 chunks d'origine autour de lui. Un bloc n'est changé
/// que s'il est encore celui que la plaque a lu (un minerai posé depuis garde sa place). `deep_dark` est l'index
/// du biome, `biomes_of` donne les biomes de n'importe quel chunk.
///
/// shortcut: les plaques d'un chunk d'origine sont simulées sans celles des chunks voisins, et rejouées du
/// nord-ouest au sud-est ; chez BDS elles lisent les plaques des voisins déjà décorés, dans l'ordre de chargement.
/// À reprendre si un ordre de décoration de BDS se laisse reproduire.
pub(super) fn place(
    grid: &mut [u32],
    seed: u64,
    cx: i32,
    cz: i32,
    deep_dark: u16,
    biomes_of: &dyn Fn(i32, i32) -> Arc<ChunkBiomes>,
) {
    let own = biomes_of(cx, cz);
    if own.iter().flatten().flatten().any(|&b| b == deep_dark) {
        for &((x, y, z), before, after) in vein_edits_of(seed, cx, cz, &own, deep_dark).iter() {
            let i = grid_index((x & 15) as usize, y, (z & 15) as usize);
            if grid[i] == before {
                grid[i] = after;
            }
        }
    }
    for oz in cz - 1..=cz + 1 {
        for ox in cx - 1..=cx + 1 {
            let biomes = biomes_of(ox, oz);
            if !biomes.iter().flatten().flatten().any(|&b| b == deep_dark) {
                continue;
            }
            let edits = edits_of(seed, ox, oz, &biomes, deep_dark, biomes_of);
            for &((x, y, z), before, after) in edits.iter() {
                if x >> 4 != cx || z >> 4 != cz {
                    continue;
                }
                let i = grid_index((x & 15) as usize, y, (z & 15) as usize);
                if grid[i] == before {
                    grid[i] = after;
                }
            }
        }
    }
}

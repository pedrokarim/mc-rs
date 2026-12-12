//! Lacs de lave de surface de Bedrock, posés comme BDS 1.26 (`LakeFeature`).
//!
//! Fonctions de BDS portées (Linux 1.26.52.3, adresses ELF) :
//!
//! - `OverworldGenerator::postProcess` (0x517cd10), avant les donjons et les `feature_rules` : générateur du
//!   chunk de la passe des structures ([`ChunkSeeds`]). Un lac d'eau n'est tiré que si un test sur la version
//!   du monde passe ; sur un monde neuf, il ne l'est pas : les deux lacs de lave relevés près du point
//!   d'apparition de la graine 4817747595384169343 ne tombent juste qu'en sautant ce tirage. Lac de lave une
//!   fois sur 8, en `(16 cx + 3 + nextInt(9), nextInt(nextInt(120) + 8), 16 cz + 3 + nextInt(9))`, gardé si
//!   `y ≥ 60` et (`y ≤ 63` ou une fois sur 10) ;
//! - `LakeFeature` (constructeur 0x51ce620 : fluide lave, bordure pierre ; pose 0x51ce810) : le `LakeFeature`
//!   de Java 1.17, en flottants 32 bits. Descente sur la colonne du coin `(x − 8, z − 8)` tant qu'elle est de
//!   l'air, boîte de 16 × 8 × 16 sous le bloc atteint moins 4, 4 à 7 ellipsoïdes. Refus si une case du bord
//!   est liquide au niveau 4 ou au-dessus, ou ni solide ni lave en dessous. Lave sous le niveau 4, air
//!   au-dessus, herbe sur la terre et la terre stérile que le ciel voit, pierre sur les cases solides du bord
//!   (toujours sous le niveau 4, une fois sur deux au-dessus).
//!
//! Un lac déborde sur les chunks voisins : chaque chunk rejoue les lacs des 3 × 3 chunks qui l'entourent et ne
//! garde que ses propres blocs. Le lac est décidé sur le terrain avant features des chunks que touche sa boîte
//! (`noise_chunk::terrain_grid`), le même quel que soit le chunk qui le demande.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use super::bedrock_random::{BedrockRandom, ChunkSeeds};
use super::fifo_cache::FifoCache;
use super::noise_chunk::{grid_index, terrain_grid, COLS, MAX_Y, MIN_Y, SEA_LEVEL};
use crate::block::physics;
use crate::world::block_registry::BLOCKS;

/// Côté de la boîte d'un lac.
const SIDE: usize = 16;
/// Hauteur de la boîte d'un lac ; les cases sous `LEVEL` sont de la lave.
const DEPTH: usize = 8;
const LEVEL: usize = 4;
const CELLS: usize = SIDE * SIDE * DEPTH;

fn cell(x: usize, z: usize, y: usize) -> usize {
    (x * SIDE + z) * DEPTH + y
}

/// Lac décidé : coin bas nord-ouest de sa boîte et cases.
struct Lake {
    origin: (i32, i32, i32),
    cells: [bool; CELLS],
    /// Cases du bord au niveau 4 ou au-dessus qui ont tiré la pierre (`nextInt(2) != 0`).
    stone_draws: [bool; CELLS],
}

impl Lake {
    /// Case hors du lac qui touche une case du lac sur l'une de ses six faces.
    fn is_border(&self, x: usize, z: usize, y: usize) -> bool {
        is_border(&self.cells, x, z, y)
    }
}

fn is_border(cells: &[bool; CELLS], x: usize, z: usize, y: usize) -> bool {
    !cells[cell(x, z, y)]
        && (x < SIDE - 1 && cells[cell(x + 1, z, y)]
            || x > 0 && cells[cell(x - 1, z, y)]
            || z < SIDE - 1 && cells[cell(x, z + 1, y)]
            || z > 0 && cells[cell(x, z - 1, y)]
            || y < DEPTH - 1 && cells[cell(x, z, y + 1)]
            || y > 0 && cells[cell(x, z, y - 1)])
}

/// Tirages de `postProcess` pour le chunk source `(ox, oz)` : position du lac de lave et générateur, ou rien.
fn lake_start(seeds: &ChunkSeeds, ox: i32, oz: i32) -> Option<((i32, i32, i32), BedrockRandom)> {
    let seed = seeds.at(ox, oz);
    if !BedrockRandom::first_outputs::<1>(seed)[0].is_multiple_of(8) {
        return None;
    }
    let (start, rng) = lake_draws(seed, ox, oz);
    start.map(|pos| (pos, rng))
}

/// Tirages du lac de lave dans le générateur du chunk source `(ox, oz)` (graine `seed`) : position du lac s'il
/// est tiré, et le générateur après ces tirages, lac tiré ou non.
fn lake_draws(seed: u32, ox: i32, oz: i32) -> (Option<(i32, i32, i32)>, BedrockRandom) {
    let mut rng = BedrockRandom::new(seed);
    if rng.next_int(8) != 0 {
        return (None, rng);
    }
    let x = rng.next_int(9);
    let bound = rng.next_int(120) + 8;
    let y = rng.next_int(bound);
    let z = rng.next_int(9);
    if y < SEA_LEVEL - 3 || (y > SEA_LEVEL && rng.next_int(10) != 0) {
        return (None, rng);
    }
    (Some((ox * 16 + x + 3, y, oz * 16 + z + 3)), rng)
}

/// Générateur de `postProcess` du chunk source `(ox, oz)` après le lac de lave (0x517cd10), que les donjons
/// continuent : `nextInt(8)`, puis, si le lac est tiré, sa position et sa forme, et s'il est posé un tirage par
/// case de sa bordure au niveau 4 ou au-dessus.
pub(super) fn random_after_lake(seed: u64, ox: i32, oz: i32) -> BedrockRandom {
    let (start, mut rng) = lake_draws(ChunkSeeds::new(seed).at(ox, oz), ox, oz);
    if start.is_none() {
        return rng;
    }
    let cells = shape(&mut rng);
    if decided(seed, ox, oz, None).is_some() {
        for x in 0..SIDE {
            for z in 0..SIDE {
                for k in LEVEL..DEPTH {
                    if is_border(&cells, x, z, k) {
                        rng.next_int(2);
                    }
                }
            }
        }
    }
    rng
}

/// Lac du chunk source `(ox, oz)`, gardé en cache (voir [`plan`]).
fn decided(seed: u64, ox: i32, oz: i32, own: Option<(i32, i32, &[u32])>) -> Option<Arc<Lake>> {
    if let Some(lake) = LAKES.lock().unwrap().get(&(seed, ox, oz)) {
        return lake.clone();
    }
    let lake = plan(seed, ox, oz, own).map(Arc::new);
    LAKES.lock().unwrap().insert((seed, ox, oz), lake.clone());
    lake
}

/// Cases du lac : 4 à 7 ellipsoïdes tirés en flottants 32 bits, dans l'ordre des opérations de BDS.
fn shape(rng: &mut BedrockRandom) -> [bool; CELLS] {
    let mut cells = [false; CELLS];
    for _ in 0..rng.next_int(4) + 4 {
        let size_x = rng.next_float() * 6.0 + 3.0;
        let size_y = rng.next_float() * 4.0 + 2.0;
        let size_z = rng.next_float() * 6.0 + 3.0;
        let (half_x, half_y, half_z) = (size_x * 0.5, size_y * 0.5, size_z * 0.5);
        let center_x = (16.0 - size_x + -2.0) * rng.next_float() + 1.0 + half_x;
        let center_y = (8.0 - size_y + -4.0) * rng.next_float() + 2.0 + half_y;
        let center_z = (16.0 - size_z + -2.0) * rng.next_float() + 1.0 + half_z;
        for x in 1..SIDE - 1 {
            let dx = (x as f32 - center_x) / half_x;
            let dx = dx * dx;
            for z in 1..SIDE - 1 {
                let dz = (z as f32 - center_z) / half_z;
                let dz = dz * dz;
                for y in 1..DEPTH - 1 {
                    let dy = (y as f32 - center_y) / half_y;
                    if dz + dx + dy * dy < 1.0 {
                        cells[cell(x, z, y)] = true;
                    }
                }
            }
        }
    }
    cells
}

fn is_liquid(block: u32) -> bool {
    matches!(
        BLOCKS.name_for(block),
        Some(
            "minecraft:water"
                | "minecraft:flowing_water"
                | "minecraft:lava"
                | "minecraft:flowing_lava"
        )
    )
}

/// Lac du chunk source `(ox, oz)`, décidé sur le terrain avant features ; `own` est la grille du chunk en
/// cours, au même stade, pour ne pas la recalculer.
fn plan(seed: u64, ox: i32, oz: i32, own: Option<(i32, i32, &[u32])>) -> Option<Lake> {
    let ((px, py, pz), mut rng) = lake_start(&ChunkSeeds::new(seed), ox, oz)?;
    let mut grids: HashMap<(i32, i32), Box<[u32]>> = HashMap::new();
    let mut block = |x: i32, y: i32, z: i32| -> u32 {
        if !(MIN_Y..MAX_Y).contains(&y) {
            return BLOCKS.air;
        }
        let key = (x >> 4, z >> 4);
        let i = grid_index((x & 15) as usize, y, (z & 15) as usize);
        if let Some((_, _, grid)) = own.filter(|o| (o.0, o.1) == key) {
            return grid[i];
        }
        grids
            .entry(key)
            .or_insert_with(|| terrain_grid(seed, key.0, key.1))[i]
    };
    let (x0, z0) = (px - 8, pz - 8);
    let mut y = py;
    if MIN_Y + 4 >= y {
        return None;
    }
    while MIN_Y < y {
        if block(x0, y, z0) != BLOCKS.air || y < 1 {
            break;
        }
        y -= 1;
    }
    let y0 = y - 4;
    let cells = shape(&mut rng);
    for x in 0..SIDE {
        for z in 0..SIDE {
            for k in 0..DEPTH {
                if !is_border(&cells, x, z, k) {
                    continue;
                }
                let b = block(x0 + x as i32, y0 + k as i32, z0 + z as i32);
                if k >= LEVEL && is_liquid(b) {
                    return None;
                }
                if k < LEVEL
                    && !physics::is_material_solid(b)
                    && BLOCKS.name_for(b) != Some("minecraft:lava")
                {
                    return None;
                }
            }
        }
    }
    // Pierre de la bordure : un tirage par case du bord au niveau 4 ou au-dessus, quel que soit le bloc.
    let mut stone_draws = [false; CELLS];
    for x in 0..SIDE {
        for z in 0..SIDE {
            for k in LEVEL..DEPTH {
                if is_border(&cells, x, z, k) {
                    stone_draws[cell(x, z, k)] = rng.next_int(2) != 0;
                }
            }
        }
    }
    Some(Lake {
        origin: (x0, y0, z0),
        cells,
        stone_draws,
    })
}

type LakeCache = FifoCache<(u64, i32, i32), Option<Arc<Lake>>>;
static LAKES: LazyLock<Mutex<LakeCache>> =
    LazyLock::new(|| Mutex::new(FifoCache::new(LAKE_CAPACITY)));
/// Lacs décidés gardés : relus par les neuf chunks autour de leur source (voir `fifo_cache`).
const LAKE_CAPACITY: usize = 1024;

/// Pose dans `grid` (chunk `(chunk_x, chunk_z)`, terrain avant features) les lacs qui le touchent.
pub(super) fn place(grid: &mut [u32], seed: u64, chunk_x: i32, chunk_z: i32) {
    let seeds = ChunkSeeds::new(seed);
    let (cx0, cz0) = (chunk_x * 16, chunk_z * 16);
    let mut lakes = Vec::new();
    let mut snapshot: Option<Box<[u32]>> = None;
    for ox in chunk_x - 1..=chunk_x + 1 {
        for oz in chunk_z - 1..=chunk_z + 1 {
            let Some(((px, _, pz), _)) = lake_start(&seeds, ox, oz) else {
                continue;
            };
            let (x0, z0) = (px - 8, pz - 8);
            if x0 > cx0 + 15 || x0 + 15 < cx0 || z0 > cz0 + 15 || z0 + 15 < cz0 {
                continue;
            }
            let cached = LAKES.lock().unwrap().get(&(seed, ox, oz)).cloned();
            let lake = match cached {
                Some(lake) => lake,
                // Tous les lacs du chunk sont décidés sur son terrain avant le premier lac posé.
                None => {
                    let own = snapshot.get_or_insert_with(|| grid.into());
                    decided(seed, ox, oz, Some((chunk_x, chunk_z, own)))
                }
            };
            if let Some(lake) = lake {
                lakes.push(lake);
            }
        }
    }
    // shortcut: deux lacs qui se recouvrent sont décidés chacun sur le terrain sans l'autre (BDS décide le second
    // après avoir posé le premier) ; à reprendre si un lac relevé sur BDS en chevauche un autre.
    for lake in &lakes {
        put(grid, chunk_x, chunk_z, lake);
    }
}

/// Blocs d'un lac qui tombent dans le chunk : lave et air, puis herbe, puis pierre de la bordure.
fn put(grid: &mut [u32], chunk_x: i32, chunk_z: i32, lake: &Lake) {
    let (x0, y0, z0) = lake.origin;
    let lava = BLOCKS.get("minecraft:lava");
    let grass = BLOCKS.get("minecraft:grass_block");
    let index = |x: usize, k: usize, z: usize| -> Option<usize> {
        let (wx, wy, wz) = (x0 + x as i32, y0 + k as i32, z0 + z as i32);
        (wx >> 4 == chunk_x && wz >> 4 == chunk_z && (MIN_Y..MAX_Y).contains(&wy))
            .then(|| grid_index((wx & 15) as usize, wy, (wz & 15) as usize))
    };
    let boxed =
        (0..SIDE).flat_map(|x| (0..SIDE).flat_map(move |z| (0..DEPTH).map(move |k| (x, z, k))));
    for (x, z, k) in boxed.clone() {
        if let (true, Some(i)) = (lake.cells[cell(x, z, k)], index(x, k, z)) {
            grid[i] = if k < LEVEL { lava } else { BLOCKS.air };
        }
    }
    for (x, z, k) in boxed.clone() {
        if k < LEVEL || !lake.cells[cell(x, z, k)] {
            continue;
        }
        let (Some(below), Some(at)) = (index(x, k - 1, z), index(x, k, z)) else {
            continue;
        };
        let dirt = matches!(
            BLOCKS.name_for(grid[below]),
            Some("minecraft:dirt" | "minecraft:coarse_dirt")
        );
        if dirt && sees_sky(grid, at) {
            grid[below] = grass;
        }
    }
    for (x, z, k) in boxed {
        if !lake.is_border(x, z, k) || (k >= LEVEL && !lake.stone_draws[cell(x, z, k)]) {
            continue;
        }
        if let Some(i) = index(x, k, z) {
            if physics::is_material_solid(grid[i]) {
                grid[i] = BLOCKS.stone;
            }
        }
    }
}

/// `canSeeSky` de BDS, lu sur la colonne de la grille.
///
/// shortcut: le ciel est vu si la colonne n'a que de l'air au-dessus de la case ; BDS lit sa carte des hauteurs,
/// qui laisse passer d'autres blocs (feuilles, eau). À reprendre si un lac relevé garde de la terre là où BDS
/// pose de l'herbe.
fn sees_sky(grid: &[u32], index: usize) -> bool {
    (index + COLS..grid.len())
        .step_by(COLS)
        .all(|i| grid[i] == BLOCKS.air)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: u64 = 4_817_747_595_384_169_343;

    /// Les deux lacs de lave relevés sur BDS près du point d'apparition (graine 4817747595384169343) : chunk
    /// source, coin de la boîte, nombre de cases de lave (98 et 101 blocs de lave chez BDS, aux mêmes places).
    #[test]
    fn spawn_lava_lakes_match_bds() {
        let seeds = ChunkSeeds::new(SEED);
        let mut found = Vec::new();
        for ox in -5..5 {
            for oz in -5..5 {
                if let Some((pos, mut rng)) = lake_start(&seeds, ox, oz) {
                    let cells = shape(&mut rng);
                    let lava = (0..CELLS)
                        .filter(|&i| cells[i] && i % DEPTH < LEVEL)
                        .count();
                    found.push(((ox, oz), pos, lava));
                }
            }
        }
        assert_eq!(
            found,
            vec![((-3, -1), (-42, 92, -6), 98), ((1, -1), (19, 63, -8), 101)]
        );
    }

    /// Lac de `(1, -1)` décidé sur le terrain de mc-rs : boîte posée au même endroit que chez BDS (coin
    /// 11, 59, -16 : lave de y = 60 à 62).
    #[test]
    fn spawn_lake_is_placed_like_bds() {
        let own = terrain_grid(SEED, 1, -1);
        let lake = plan(SEED, 1, -1, Some((1, -1, &own))).expect("lac du chunk 1, -1");
        assert_eq!(lake.origin, (11, 59, -16));
    }
}

//! Cités antiques (`AncientCityFeature`, `AncientCityStart` et `AncientCityPiece` de BDS 1.26.52.3, Linux,
//! adresses de l'image : création du départ 0x4f3e5b0 puis 0xd3aad50, pièce 0xd3ac670..0xd3be8e0).
//!
//! Départ, tiré dans le générateur du test de la grille : rotation `r(4)`, puis un des trois centres de
//! `ancient_city/city_center` par `r(3)`. Les pièces sont assemblées par [`super::jigsaw_placement`] depuis
//! `(16 cx, 0, 16 cz)`, ancrées par le bloc puzzle `minecraft:city_anchor`, jusqu'à une profondeur de 7 et
//! dans 128 blocs autour du centre. La hauteur d'une pièce vaut toujours -27 (vtable + 0x70) : le centre est
//! posé pour que son ancre soit à y = -28.
//!
//! Pose d'une pièce (`postProcess` commun aux pièces de pool, 0xd3bd7e0) : une pièce de cité est toujours
//! posée (vtable + 0x90 vrai), sans fondations (drapeaux 0 des éléments). Les blocs passent dans la liste de
//! processeurs de l'élément (`ancient_city_start_degradation`, `_generic_degradation`,
//! `_walls_degradation`, 0x5157d70) : briques et tuiles de deepslate fissurées, lanternes des âmes ôtées, et
//! pour les deux dernières un bloc de deepslate sur vingt ôté ; jamais sur un bloc protégé du monde (bedrock,
//! deepslate renforcée, générateur de monstres, capteur sculk, redstone).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use super::canvas::Canvas;
use super::jigsaw::{self, BoundingBox, ElementKind, JigsawData, Piece};
use super::jigsaw_placement;
use super::placement::GridStructure;
use super::template::{self, Rotation};
use crate::world::block_registry::BLOCKS;
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};
use crate::world::worldgen::noise_chunk::{grid_index, terrain_grid, MAX_Y, MIN_Y};
use crate::world::worldgen::sculk;

/// Pool des pièces de départ.
const START_POOL: &str = "minecraft:ancient_city/city_center";
/// Bloc puzzle d'ancrage de la pièce de départ.
const ANCHOR: &str = "minecraft:city_anchor";
/// Profondeur maximale de l'assemblage (0xd3aad50).
const MAX_DEPTH: i32 = 7;
/// Distance au centre de la pièce de départ (0xd3aad50).
const MAX_DISTANCE: i32 = 128;
/// Hauteur d'une pièce de cité (0xd3ac670).
const PIECE_HEIGHT: i32 = -27;
/// Chunks au plus entre le chunk de départ et une pièce : 128 blocs autour du centre de la pièce de départ,
/// qui est à 41 blocs au plus du coin du chunk.
pub(super) const REACH: i32 = 11;

/// Pools des cités (`data/structures/pools/ancient_city.json`).
static DATA: LazyLock<JigsawData> = LazyLock::new(|| {
    JigsawData::parse(
        template::data_file("pools/ancient_city.json").expect("pools des cités antiques"),
    )
});

/// Pièces d'une cité et leur emprise totale.
pub(super) struct City {
    pub pieces: Vec<Piece>,
    pub bounds: BoundingBox,
}

/// Générateur du départ de la cité du chunk `(cx, cz)` : celui du test de sa région.
fn start_random(seed: u64, cx: i32, cz: i32) -> BedrockRandom {
    let spread = GridStructure::AncientCity.spread();
    spread
        .bedrock_candidate_random(seed, spread.region_of(cx), spread.region_of(cz))
        .1
}

/// Assemble la cité du chunk de départ `(cx, cz)`.
fn assemble(seed: u64, cx: i32, cz: i32) -> Option<City> {
    let mut rng = start_random(seed, cx, cz);
    let rot = Rotation::from_quarters(rng.next_int(4) as usize);
    let data = &*DATA;
    let pool = data.pool(START_POOL)?;
    let start = pool.elements[rng.next_int(pool.elements.len() as i32) as usize].clone();
    let pieces = jigsaw_placement::assemble(
        data,
        start,
        (cx * 16, 0, cz * 16),
        rot,
        &jigsaw_placement::Limits {
            anchor: ANCHOR,
            max_depth: MAX_DEPTH,
            distance: MAX_DISTANCE,
        },
        &mut rng,
        |_, _| PIECE_HEIGHT,
    );
    let mut bounds = pieces[0].bb;
    for p in &pieces[1..] {
        bounds.x0 = bounds.x0.min(p.bb.x0);
        bounds.y0 = bounds.y0.min(p.bb.y0);
        bounds.z0 = bounds.z0.min(p.bb.z0);
        bounds.x1 = bounds.x1.max(p.bb.x1);
        bounds.y1 = bounds.y1.max(p.bb.y1);
        bounds.z1 = bounds.z1.max(p.bb.z1);
    }
    Some(City { pieces, bounds })
}

type LayoutCache = HashMap<(u64, i32, i32), Option<Arc<City>>>;
/// Cités déjà assemblées : chaque chunk d'une cité rejoue sa pose, l'assemblage ne se fait qu'une fois.
static LAYOUTS: LazyLock<Mutex<LayoutCache>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Cités gardées au plus en mémoire.
const LAYOUT_CAPACITY: usize = 64;

/// Cité du chunk de départ `(cx, cz)`, assemblée au premier appel.
pub(super) fn layout(seed: u64, cx: i32, cz: i32) -> Option<Arc<City>> {
    if let Some(c) = LAYOUTS.lock().unwrap().get(&(seed, cx, cz)) {
        return c.clone();
    }
    let city = assemble(seed, cx, cz).map(Arc::new);
    let mut cache = LAYOUTS.lock().unwrap();
    if cache.len() >= LAYOUT_CAPACITY {
        cache.clear();
    }
    cache.insert((seed, cx, cz), city.clone());
    city
}

/// Pose dans le `canvas` la part des cités `starts` (chunks de départ acceptés par la grille et le biome) qui
/// tombe dans son chunk.
pub(super) fn build(canvas: &mut Canvas, seeds: &ChunkSeeds, starts: &[(i32, i32)]) {
    let (cx, cz) = (canvas.chunk_x, canvas.chunk_z);
    let chunk_seed = seeds.at(cx, cz);
    for &(sx, sz) in starts {
        let Some(city) = layout(canvas.seed, sx, sz) else {
            continue;
        };
        if !city.bounds.touches_chunk(cx, cz) {
            continue;
        }
        let mut rng = BedrockRandom::new(chunk_seed);
        for piece in &city.pieces {
            if !piece.bb.touches_chunk(cx, cz) {
                continue;
            }
            if let ElementKind::Feature(feature) = &piece.element.kind {
                if feature == SCULK_FEATURE && !SKIP_PATCHES.with(|s| s.get()) {
                    let origin = (piece.bb.x0, piece.bb.y0, piece.bb.z0);
                    let mut world = CityWorld {
                        canvas: &mut *canvas,
                        neighbours: HashMap::new(),
                        outside: HashMap::new(),
                    };
                    sculk::place_patch(&mut world, &mut rng, origin, &sculk::ANCIENT_CITY);
                }
                continue;
            }
            jigsaw::place_element(canvas, &DATA, piece, chunk_seed, &mut rng);
        }
    }
}

/// Feature des éléments `sculk_catalyst_with_patches_city`.
const SCULK_FEATURE: &str = "minecraft:sculk_catalyst_with_patches_city";

thread_local! {
    /// Vrai pendant la pose des structures d'un chunk voisin lu par une plaque : ses propres plaques ne sont pas
    /// posées.
    static SKIP_PATCHES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Monde vu par une plaque de sculk : le chunk en cours dans le `canvas`, ses voisins avec leurs structures, et
/// les blocs posés par la plaque hors du chunk, qui ne sont pas gardés.
struct CityWorld<'c, 'g> {
    canvas: &'c mut Canvas<'g>,
    neighbours: HashMap<(i32, i32), Box<[u32]>>,
    outside: HashMap<(i32, i32, i32), u32>,
}

impl CityWorld<'_, '_> {
    fn neighbour(&mut self, cx: i32, cz: i32) -> &[u32] {
        let seed = self.canvas.seed;
        self.neighbours.entry((cx, cz)).or_insert_with(|| {
            let mut grid = terrain_grid(seed, cx, cz);
            SKIP_PATCHES.with(|s| s.set(true));
            super::generate::place_structures(&mut grid, seed, cx, cz);
            SKIP_PATCHES.with(|s| s.set(false));
            grid
        })
    }
}

impl sculk::SculkWorld for CityWorld<'_, '_> {
    fn get(&mut self, x: i32, y: i32, z: i32) -> u32 {
        if !(MIN_Y..MAX_Y).contains(&y) {
            return BLOCKS.air;
        }
        if let Some(b) = self.canvas.get(x, y, z) {
            return b;
        }
        if let Some(&b) = self.outside.get(&(x, y, z)) {
            return b;
        }
        self.neighbour(x >> 4, z >> 4)[grid_index((x & 15) as usize, y, (z & 15) as usize)]
    }

    fn set(&mut self, x: i32, y: i32, z: i32, block: u32) {
        if !(MIN_Y..MAX_Y).contains(&y) {
            return;
        }
        if self.canvas.contains(x, z) {
            self.canvas.set(x, y, z, block);
        } else {
            self.outside.insert((x, y, z), block);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ancient_city_pools_load() {
        let data = &*DATA;
        assert_eq!(data.pool(START_POOL).unwrap().elements.len(), 3);
        // Poids en doublons : 7 pour l'élément vide, 4 pour les six grands bâtiments, 1 ou 2 pour les ruines.
        assert_eq!(
            data.pool("minecraft:ancient_city/structures")
                .unwrap()
                .elements
                .len(),
            48
        );
        let missing: Vec<&str> = data
            .pools
            .values()
            .flat_map(|p| &p.elements)
            .filter(|e| matches!(e.kind, ElementKind::Missing))
            .map(|e| e.name.as_str())
            .collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    /// Cité du chunk 105, -41 de la graine 4817747595384169343, relevée sur BDS 1.26.66.1 : pièce de départ, deux
    /// bâtiments repérés dans le relevé (boîte et rotation), nombre de pièces de mc-rs, toutes retrouvées à leur
    /// place dans le relevé.
    #[test]
    fn ancient_city_layout_matches_bds() {
        let city = layout(4817747595384169343, 105, -41).unwrap();
        assert_eq!(city.pieces.len(), 84);
        let find = |name: &str, x0: i32, z0: i32| {
            city.pieces
                .iter()
                .find(|p| p.element.name == name && p.bb.x0 == x0 && p.bb.z0 == z0)
                .map(|p| (p.rot, p.bb.y0, p.bb.x1, p.bb.z1))
        };
        assert_eq!(
            find(
                "minecraft:ancient_city_city_center_city_center_1",
                1667,
                -676
            ),
            Some((Rotation::None, -52, 1684, -636))
        );
        assert_eq!(
            find("minecraft:ancient_city_structures_small_statue", 1656, -739),
            Some((Rotation::Clockwise180, -51, 1665, -732))
        );
        assert_eq!(
            find("minecraft:ancient_city_structures_barracks", 1645, -728),
            Some((Rotation::Clockwise180, -51, 1665, -712))
        );
    }

    /// Pièces des cités d'une graine, pour les comparer à un relevé de BDS : `MCRS_DUMP_SEED=<seed>
    /// MCRS_CITIES=cx,cz;cx,cz cargo test --release -p mc-rs-server --bin mc-rs-server list_city_pieces --
    /// --ignored --nocapture`.
    #[test]
    #[ignore]
    fn list_city_pieces() {
        let seed: u64 = std::env::var("MCRS_DUMP_SEED").unwrap().parse().unwrap();
        for c in std::env::var("MCRS_CITIES").unwrap().split(';') {
            let (cx, cz) = c.split_once(',').unwrap();
            let (cx, cz) = (cx.parse().unwrap(), cz.parse().unwrap());
            let city = layout(seed, cx, cz).unwrap();
            println!(
                "cité {cx},{cz} : {} pièces, {:?}",
                city.pieces.len(),
                city.bounds
            );
            for p in &city.pieces {
                println!(
                    "  {} {:?} {:?} profondeur {}",
                    p.element.name, p.rot, p.bb, p.depth
                );
            }
        }
    }
}

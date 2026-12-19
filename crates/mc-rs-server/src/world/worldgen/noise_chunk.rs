//! Phase A4 — Échantillonnage NoiseChunk + remplissage terrain.
//!
//! Porte la sémantique vanilla `NoiseChunk` : les arguments des nœuds `interpolated` de
//! `final_density` sont échantillonnés aux COINS des cellules (4×4 horizontal, 8 vertical) puis
//! interpolés trilinéairement à l'intérieur de chaque cellule ; le reste de l'arbre (squeeze, min
//! avec les grottes en nouilles) est calculé à chaque bloc.
//!
//! Simplifications assumées à ce stade (levées dans les phases suivantes) :
//! - Biomes : Plains partout (Phase B = placement multi-noise 6D).
//! - Blocs : `stone` si densité > 0, sinon `water` au niveau de la mer ou en
//!   dessous, sinon air. Les surface rules (grass/dirt/sand/gravel…) = Phase C ;
//!   les aquifères + grottes par bruit = Phase D.
//!
//! Le router de bruit (équivalent du `RandomState` vanilla) est instancié une
//! seule fois par seed et réutilisé pour tous les chunks, garantissant la
//! continuité du bruit aux frontières.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use super::super::block_registry::BLOCKS;
use super::super::chunk_serializer;
use super::density::{self, NoiseRouter};
use super::fifo_cache::FifoCache;
use super::surface_decor::CarvedColumn;

/// Plancher du monde (overworld 1.18+).
pub(super) const MIN_Y: i32 = -64;
/// Hauteur totale colonne (overworld). `noise.height` de `noise_settings`.
pub(super) const HEIGHT: i32 = 384;
/// Plafond (exclusif) = MIN_Y + HEIGHT.
pub(super) const MAX_Y: i32 = MIN_Y + HEIGHT;
/// Niveau de la mer (`sea_level` de `noise_settings/overworld.json`).
pub(super) const SEA_LEVEL: i32 = 63;
/// Espacement minimal (Chebyshev) entre troncs d'arbres d'un même chunk
/// d'origine — approxime la collision vanilla (les biomes denses comme la jungle
/// ne posent pas réellement tous leurs ~50 arbres). Réglable : ↑ = plus clairsemé.
/// 4 = jungle dense mais praticable (Bedrock-like), vs les ~22 arbres de Java.
const TREE_MIN_SPACING: i32 = 4;
/// Colonnes par chunk (16×16).
pub(super) const COLS: usize = 256;
/// Taille de la grille de blocs d'un chunk (toute la hauteur).
pub(super) const GRID_LEN: usize = HEIGHT as usize * COLS;

/// Index dans la grille de blocs pleine hauteur, ordre `[y][x][z]`.
#[inline]
pub(super) fn grid_index(lx: usize, wy: i32, lz: usize) -> usize {
    ((wy - MIN_Y) as usize) * COLS + lx * 16 + lz
}

/// Largeur d'une cellule horizontale = `size_horizontal(1) * 4`.
const CELL_W: i32 = 4;
/// Hauteur d'une cellule = `size_vertical(2) * 4`.
const CELL_H: i32 = 8;

/// Nombre de cellules horizontales par chunk (16 / 4).
const CELLS_XZ: usize = 16 / CELL_W as usize;
/// Nombre de cellules verticales (384 / 8).
const CELLS_Y: usize = HEIGHT as usize / CELL_H as usize;
/// Nombre de sub-chunks émis (384 / 16).
const SUB_CHUNK_COUNT: usize = HEIGHT as usize / 16;

/// Nombre de coins de cellule par axe horizontal (CELLS_XZ + 1).
const NX: usize = CELLS_XZ + 1;
/// Nombre de coins de cellule sur l'axe vertical (CELLS_Y + 1).
const NY: usize = CELLS_Y + 1;

/// Router caché par seed — instancié une fois (équiv. `RandomState` vanilla).
static ROUTER: LazyLock<Mutex<(u64, Option<NoiseRouter>)>> =
    LazyLock::new(|| Mutex::new((0, None)));

/// Column of the world spawn of a new world (`spawn_finder`).
pub(crate) fn spawn_column(seed: u64) -> (i32, i32) {
    with_router(seed, super::spawn_finder::find_spawn_column)
}

fn with_router<R>(seed: u64, f: impl FnOnce(&NoiseRouter) -> R) -> R {
    let mut guard = ROUTER.lock().unwrap();
    if guard.1.is_none() || guard.0 != seed {
        *guard = (seed, Some(density::build_overworld(seed)));
    }
    f(guard.1.as_ref().unwrap())
}

/// Cache global des hauteurs de surface par chunk (clé `(cx, cz)`), indispensable
/// à la population CROSS-CHUNK des arbres : pour placer les arbres d'un chunk
/// voisin (dont la canopée déborde dans le chunk courant), il faut sa surface —
/// calculée de façon DÉTERMINISTE (mêmes coins interpolés que son propre
/// terrain) et mise en cache pour ne la calculer qu'une fois par chunk.
type SurfaceGrid = Box<[[i32; 16]; 16]>;
/// `(seed courant, surfaces par chunk)`.
type SurfaceCache = (u64, HashMap<(i32, i32), SurfaceGrid>);
static SURF_CACHE: LazyLock<Mutex<SurfaceCache>> =
    LazyLock::new(|| Mutex::new((0, HashMap::new())));

/// Insère/écrase les surfaces d'un chunk déjà calculées (depuis le flux
/// principal) pour éviter de les recalculer dans la passe d'arbres.
fn put_surfaces(seed: u64, cx: i32, cz: i32, s: &[[i32; 16]; 16]) {
    let mut g = SURF_CACHE.lock().unwrap();
    if g.0 != seed {
        g.0 = seed;
        g.1.clear();
    }
    // Borne mémoire : vide si trop d'entrées (régénération bursty, sans impact
    // visuel — c'est un cache de perf, pas une source de vérité).
    if g.1.len() > 8192 {
        g.1.clear();
    }
    g.1.insert((cx, cz), Box::new(*s));
}

/// Surfaces d'un chunk (cache ou calcul). Le calcul échantillonne les coins du
/// chunk puis prend le plus haut bloc de densité > 0 par colonne — identique à
/// ce que fait le flux principal pour le chunk courant.
fn chunk_surfaces(seed: u64, router: &NoiseRouter, cx: i32, cz: i32) -> SurfaceGrid {
    {
        let g = SURF_CACHE.lock().unwrap();
        if g.0 == seed {
            if let Some(s) = g.1.get(&(cx, cz)) {
                return s.clone();
            }
        }
    }
    let corners = sample_corners(cx * 16, cz * 16, router);
    let s: SurfaceGrid = Box::new(top_solid(&corners));
    put_surfaces(seed, cx, cz, &s);
    CORNERS.lock().unwrap().insert((seed, cx, cz), corners);
    s
}

/// Coins calculés pour les surfaces d'un chunk voisin ([`chunk_surfaces`], arbres et structures) et repris par
/// le terrain de ce chunk ([`base_terrain`]), qui les aurait sinon échantillonnés une seconde fois.
type CornerCache = FifoCache<(u64, i32, i32), Corners>;

/// Coins gardés au plus : environ 10 Ko par nœud `interpolated` de chacun.
const CORNER_CAPACITY: usize = 512;

static CORNERS: LazyLock<Mutex<CornerCache>> =
    LazyLock::new(|| Mutex::new(FifoCache::new(CORNER_CAPACITY)));

/// Densité moyenne d'arbres par chunk d'origine (clé `(cx, cz)`), rejouée par ses neuf chunks.
type DensityCache = (u64, HashMap<(i32, i32), f64>);
static TREE_DENSITY: LazyLock<Mutex<DensityCache>> =
    LazyLock::new(|| Mutex::new((0, HashMap::new())));

/// Densité d'arbres du chunk d'origine `(cx, cz)` : lue dans le cache, sinon calculée par `compute` et gardée.
fn tree_density(seed: u64, cx: i32, cz: i32, compute: impl FnOnce() -> f64) -> f64 {
    {
        let g = TREE_DENSITY.lock().unwrap();
        if g.0 == seed {
            if let Some(&mean) = g.1.get(&(cx, cz)) {
                return mean;
            }
        }
    }
    let mean = compute();
    let mut g = TREE_DENSITY.lock().unwrap();
    if g.0 != seed {
        g.0 = seed;
        g.1.clear();
    }
    // Borne mémoire, comme `SURF_CACHE` : un cache de calcul, pas une source de vérité.
    if g.1.len() > 8192 {
        g.1.clear();
    }
    g.1.insert((cx, cz), mean);
    mean
}

/// Carved columns of each chunk ([`carved_columns`]), for the decoration of the chunks around it. Most chunks have
/// none, the others a few hundred bytes.
type CarvedCache = FifoCache<(u64, i32, i32), Arc<[CarvedColumn]>>;
static CARVED: LazyLock<Mutex<CarvedCache>> = LazyLock::new(|| Mutex::new(FifoCache::new(16_384)));

/// Columns of the terrain `grid` whose top block of the noise (`surfaces`) a carver or the adaptation to the puzzle
/// structures emptied: the highest block left under it, air skipped, a fluid kept. This is the ground the heightmap of
/// BDS sees when it decorates the chunk.
fn carved_columns(grid: &[u32], surfaces: &[[i32; 16]; 16]) -> Arc<[CarvedColumn]> {
    let mut out = Vec::new();
    for (lx, col) in surfaces.iter().enumerate() {
        for (lz, &top) in col.iter().enumerate() {
            let block = grid[grid_index(lx, top, lz)];
            if block != BLOCKS.air && block != BLOCKS.water && block != BLOCKS.lava {
                continue;
            }
            let mut y = top;
            while y > MIN_Y && grid[grid_index(lx, y, lz)] == BLOCKS.air {
                y -= 1;
            }
            out.push(CarvedColumn {
                column: (lx * 16 + lz) as u8,
                top: y,
                block: grid[grid_index(lx, y, lz)],
            });
        }
    }
    out.into()
}

/// Carved columns of the chunk `(cx, cz)`, from its terrain before features (computed for it if needed, and kept for
/// its own generation).
// shortcut: the lava lakes, laid after the carvers, are left out: a lake of a neighbour reads the terrain of the chunks
// around it, and taking them in made the full view arrive 12 to 13 s after entering the game, 3 to 6 s without
// them (`bds-capture genbench`); a mega spruce over a lava lake still floats on a BDS 1.26.70.3 mega taiga of 64 chunks,
// to revisit if the lakes of a chunk can be known without the terrain of its neighbours.
fn carved_columns_of(seed: u64, cx: i32, cz: i32) -> Arc<[CarvedColumn]> {
    let key = (seed, cx, cz);
    let hit = CARVED.lock().unwrap().get(&key).cloned();
    if let Some(columns) = hit {
        return columns;
    }
    let grid = terrain_grid(seed, cx, cz);
    let hit = CARVED.lock().unwrap().get(&key).cloned();
    if let Some(columns) = hit {
        return columns;
    }
    let columns = carved_columns(&grid, &surfaces_of(seed, cx, cz));
    CARVED.lock().unwrap().insert(key, columns.clone());
    columns
}

/// Plus haut bloc de densité positive de chaque colonne du chunk `(cx, cz)` (`[x][z]`), sans générer le
/// chunk : pour les structures qui lisent le terrain au-delà du chunk en cours.
pub(super) fn surfaces_of(seed: u64, cx: i32, cz: i32) -> Box<[[i32; 16]; 16]> {
    let router = with_router(seed, |r| r.clone());
    chunk_surfaces(seed, &router, cx, cz)
}

/// Biomes overworld (param list multi-noise + noms + IDs Bedrock), chargé une
/// fois. Partagé par la génération et la commande `/locate biome`.
static BIOMES: LazyLock<super::climate::OverworldBiomes> =
    LazyLock::new(super::climate::load_overworld);

/// Localise l'occurrence la plus proche d'un `biome` depuis `(origin_x,
/// origin_z)` à l'altitude `y`, par anneaux carrés croissants (pas `STEP`)
/// échantillonnant le climat — comme `/locate biome` vanilla (qui interroge la
/// `BiomeSource`, pas le terrain). Retourne `(x, z)` ou `None` si rien dans le
/// rayon max. Le biome est un nom Bedrock (`minecraft:mesa`), avec ou sans préfixe : il est comparé par son
/// numéro aux biomes Java de la liste de paramètres (`badlands` donne `mesa`).
pub fn locate_biome(
    seed: u64,
    origin_x: i32,
    origin_z: i32,
    y: i32,
    biome: &str,
) -> Option<(i32, i32)> {
    let want = biome.strip_prefix("minecraft:").unwrap_or(biome);
    let target = crate::biomes_vanilla::for_biome(&format!("minecraft:{want}"))?.id;
    if !BIOMES.bedrock_ids.contains(&target) {
        return None;
    }

    let router = with_router(seed, |r| r.clone());
    let climate = super::climate::ClimateSampler::from_router(&router);
    let qy = y >> 2;
    let matches = |x: i32, z: i32| {
        BIOMES.bedrock_ids[BIOMES.params.find(&climate.sample(x >> 2, qy, z >> 2)) as usize]
            == target
    };

    nearest_on_rings(origin_x, origin_z, matches)
}

/// Recherche de `/locate biome` : l'origine, puis des anneaux carrés croissants de 16 blocs autour d'elle,
/// jusqu'à 6 400 blocs ; premier point où `matches` est vrai.
pub(crate) fn nearest_on_rings(
    origin_x: i32,
    origin_z: i32,
    matches: impl Fn(i32, i32) -> bool,
) -> Option<(i32, i32)> {
    const STEP: i32 = 16;
    const MAX_RADIUS: i32 = 6400;
    if matches(origin_x, origin_z) {
        return Some((origin_x, origin_z));
    }
    let mut r = STEP;
    while r <= MAX_RADIUS {
        let mut i = -r;
        while i <= r {
            for (x, z) in [
                (origin_x + i, origin_z - r),
                (origin_x + i, origin_z + r),
                (origin_x - r, origin_z + i),
                (origin_x + r, origin_z + i),
            ] {
                if matches(x, z) {
                    return Some((x, z));
                }
            }
            i += STEP;
        }
        r += STEP;
    }
    None
}

/// Biome du générateur en un point, sans générer de chunk : pour le placement des structures et
/// `/locate`. Le climat est lu par cellule de 4 × 4 × 4 blocs, comme pour la carte des biomes.
pub(crate) struct BiomeProbe {
    seed: u64,
    climate: super::climate::ClimateSampler,
    preliminary_surface: std::sync::Arc<super::density::Df>,
}

impl BiomeProbe {
    pub(crate) fn seed(&self) -> u64 {
        self.seed
    }

    pub(crate) fn new(seed: u64) -> Self {
        let router = with_router(seed, |r| r.clone());
        Self {
            seed,
            climate: super::climate::ClimateSampler::from_router(&router),
            preliminary_surface: router.preliminary_surface_level.clone(),
        }
    }

    /// Plus haut bloc de densité positive de la colonne `(x, z)`, calculé sur le terrain du chunk (plus
    /// coûteux que [`Self::surface_y`], qui n'est qu'une estimation et peut tomber dans une grotte).
    pub(crate) fn terrain_y(&self, x: i32, z: i32) -> i32 {
        surfaces_of(self.seed, x >> 4, z >> 4)[(x & 15) as usize][(z & 15) as usize]
    }

    /// Surface préliminaire du terrain en `(x, z)` (fonction `preliminary_surface_level` du router,
    /// comme l'aquifère) : altitude où lire le biome d'une structure posée en surface.
    pub(crate) fn surface_y(&self, x: i32, z: i32) -> i32 {
        self.preliminary_surface.compute(x, 0, z).floor() as i32
    }

    /// Tags of the Bedrock biome at block `(x, y, z)` (`biomes_vanilla`), read by the `has_biome_tag` filters of
    /// the data-driven structures.
    pub(crate) fn bedrock_tags(&self, x: i32, y: i32, z: i32) -> &'static [String] {
        let idx = BIOMES
            .params
            .find(&self.climate.sample(x >> 2, y >> 2, z >> 2));
        crate::biomes_vanilla::identifier_for_id(BIOMES.bedrock_ids[idx as usize])
            .and_then(crate::biomes_vanilla::for_biome)
            .map_or(&[], |b| b.tags.as_slice())
    }

    /// Nom Java du biome (sans préfixe `minecraft:`) au bloc `(x, y, z)`.
    pub(crate) fn name(&self, x: i32, y: i32, z: i32) -> &'static str {
        let idx = BIOMES
            .params
            .find(&self.climate.sample(x >> 2, y >> 2, z >> 2));
        let name: &'static str = &BIOMES.names[idx as usize];
        name.strip_prefix("minecraft:").unwrap_or(name)
    }
}

/// Seed déterministe d'un chunk pour la passe d'arbres — ne dépend QUE du chunk
/// d'origine (pas du chunk en cours de génération), pour que le même arbre soit
/// calculé à l'identique qu'on le voie depuis son chunk ou depuis un voisin.
fn tree_chunk_seed(cx: i32, cz: i32, seed: u64) -> i64 {
    (cx as i64).wrapping_mul(0x9e37_79b9_7f4a_7c15u64 as i64)
        ^ (cz as i64).wrapping_mul(0x6a09_e667_f3bc_c909u64 as i64)
        ^ seed as i64
}

#[inline]
fn lerp(t: f64, a: f64, b: f64) -> f64 {
    a + t * (b - a)
}

#[inline]
fn palette_index(palette: &mut Vec<u32>, id: u32) -> u32 {
    if let Some(p) = palette.iter().position(|&b| b == id) {
        p as u32
    } else {
        palette.push(id);
        (palette.len() - 1) as u32
    }
}

/// Biomes 3D d'un chunk : climat échantillonné au centre de chaque cellule 4×4 de chaque sous-chunk.
fn chunk_biomes(
    climate: &super::climate::ClimateSampler,
    base_x: i32,
    base_z: i32,
) -> super::ore_features::ChunkBiomes {
    let mut biomes = [[[0u16; 4]; 4]; SUB_CHUNK_COUNT];
    // Colonne par colonne, pour que les caches 2D du climat servent à toutes les hauteurs.
    for cx in 0..4 {
        let wx = base_x + cx as i32 * 4 + 2;
        for cz in 0..4 {
            let wz = base_z + cz as i32 * 4 + 2;
            for (sub_idx, sec) in biomes.iter_mut().enumerate() {
                let cy = MIN_Y + sub_idx as i32 * 16 + 8;
                sec[cx][cz] = BIOMES
                    .params
                    .find(&climate.sample(wx >> 2, cy >> 2, wz >> 2));
            }
        }
    }
    biomes
}

/// Valeurs d'un nœud `interpolated` aux coins des cellules du chunk, `[cell_x][cell_y][cell_z]`.
type CornerValues = [[[f64; NX]; NY]; NX];

/// Densité d'un chunk : arguments des nœuds `interpolated` de `final_density` échantillonnés aux coins des
/// cellules, interpolés au bloc, puis le reste de l'arbre calculé au bloc (`NoiseChunk` de vanilla). Les
/// grottes en nouilles, dont le seuil est pris au bloc, ont ainsi leur largeur de 1 à 3 blocs.
struct Corners {
    base_x: i32,
    base_z: i32,
    final_density: std::sync::Arc<density::Df>,
    /// Un tableau de coins par nœud `interpolated`.
    slots: Vec<Box<CornerValues>>,
}

/// Échantillonne les nœuds `interpolated` aux coins des cellules du chunk.
fn sample_corners(base_x: i32, base_z: i32, router: &NoiseRouter) -> Corners {
    assert!(router.interpolated.len() <= MAX_INTERPOLATED);
    let mut slots: Vec<Box<CornerValues>> = (0..router.interpolated.len())
        .map(|_| Box::new([[[0.0f64; NX]; NY]; NX]))
        .collect();
    // Colonne par colonne, pour que les caches 2D (`density.rs`) servent aux 49 hauteurs.
    for cx in 0..NX {
        let wx = base_x + cx as i32 * CELL_W;
        for cz in 0..NX {
            let wz = base_z + cz as i32 * CELL_W;
            for cy in 0..NY {
                let wy = MIN_Y + cy as i32 * CELL_H;
                for (input, corners) in router.interpolated.iter().zip(slots.iter_mut()) {
                    corners[cx][cy][cz] = input.compute(wx, wy, wz);
                }
            }
        }
    }
    Corners {
        base_x,
        base_z,
        final_density: router.final_density.clone(),
        slots,
    }
}

/// Plus grand nombre de nœuds `interpolated` d'une densité (5 dans l'overworld).
const MAX_INTERPOLATED: usize = 8;

/// Densité en un bloc : chaque nœud `interpolated` interpolé entre les coins de sa cellule, en y, puis x,
/// puis z, comme `NoiseInterpolator` de vanilla (`updateForY`, `updateForX`, `updateForZ`).
#[inline]
fn density_at(corners: &Corners, lx: usize, wy: i32, lz: usize) -> f64 {
    let cx = lx / CELL_W as usize;
    let cz = lz / CELL_W as usize;
    let cy = ((wy - MIN_Y) / CELL_H) as usize;
    let dx = (lx % CELL_W as usize) as f64 / CELL_W as f64;
    let dz = (lz % CELL_W as usize) as f64 / CELL_W as f64;
    let dy = ((wy - MIN_Y) % CELL_H) as f64 / CELL_H as f64;

    let mut values = [0.0f64; MAX_INTERPOLATED];
    for (value, c) in values.iter_mut().zip(&corners.slots) {
        let v00 = lerp(dy, c[cx][cy][cz], c[cx][cy + 1][cz]);
        let v10 = lerp(dy, c[cx + 1][cy][cz], c[cx + 1][cy + 1][cz]);
        let v01 = lerp(dy, c[cx][cy][cz + 1], c[cx][cy + 1][cz + 1]);
        let v11 = lerp(dy, c[cx + 1][cy][cz + 1], c[cx + 1][cy + 1][cz + 1]);
        let v0 = lerp(dx, v00, v10);
        let v1 = lerp(dx, v01, v11);
        *value = lerp(dz, v0, v1);
    }
    corners.final_density.compute_in_cell(
        corners.base_x + lx as i32,
        wy,
        corners.base_z + lz as i32,
        &values[..corners.slots.len()],
    )
}

/// Bornes de chaque nœud `interpolated` dans la cellule `(cx, cy, cz)` : l'interpolation reste entre le
/// minimum et le maximum des huit coins.
fn cell_ranges(
    corners: &Corners,
    cx: usize,
    cy: usize,
    cz: usize,
) -> [(f64, f64); MAX_INTERPOLATED] {
    let mut ranges = [(0.0, 0.0); MAX_INTERPOLATED];
    for (range, c) in ranges.iter_mut().zip(&corners.slots) {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for (x, y, z) in [
            (cx, cy, cz),
            (cx + 1, cy, cz),
            (cx, cy + 1, cz),
            (cx + 1, cy + 1, cz),
            (cx, cy, cz + 1),
            (cx + 1, cy, cz + 1),
            (cx, cy + 1, cz + 1),
            (cx + 1, cy + 1, cz + 1),
        ] {
            lo = lo.min(c[x][y][z]);
            hi = hi.max(c[x][y][z]);
        }
        *range = (lo, hi);
    }
    ranges
}

/// Plus haut bloc de densité positive de chaque colonne (`[x][z]`), `MIN_Y` s'il n'y en a pas. Une cellule
/// dont la densité ne peut pas dépasser 0 (bornes de [`density::Df::bounds_in_cell`]) est sautée d'un coup.
fn top_solid(corners: &Corners) -> [[i32; 16]; 16] {
    let mut top = [[MIN_Y; 16]; 16];
    let n = corners.slots.len();
    for cx in 0..CELLS_XZ {
        for cz in 0..CELLS_XZ {
            let mut left = CELL_W * CELL_W;
            for cy in (0..CELLS_Y).rev() {
                let ranges = cell_ranges(corners, cx, cy, cz);
                if corners.final_density.bounds_in_cell(&ranges[..n]).1 <= 0.0 {
                    continue;
                }
                let y0 = MIN_Y + cy as i32 * CELL_H;
                let (x0, z0) = (cx * CELL_W as usize, cz * CELL_W as usize);
                for (lx, row) in top.iter_mut().enumerate().skip(x0).take(CELL_W as usize) {
                    for (lz, cell) in row.iter_mut().enumerate().skip(z0).take(CELL_W as usize) {
                        if *cell != MIN_Y {
                            continue;
                        }
                        if let Some(wy) = (y0..y0 + CELL_H)
                            .rev()
                            .find(|&wy| density_at(corners, lx, wy, lz) > 0.0)
                        {
                            *cell = wy;
                            left -= 1;
                        }
                    }
                }
                if left == 0 {
                    break;
                }
            }
        }
    }
    top
}

/// Densité de chaque bloc du chunk, indexée comme la grille de blocs ([`grid_index`]). Au-dessus de `exact_from`,
/// seul le signe sert : une cellule dont les bornes ([`density::Df::bounds_in_cell`]) ne contiennent pas 0 y
/// reçoit sa borne au lieu d'un calcul par bloc. Plus bas, l'aquifère lit la valeur des vides, mais un bloc de
/// densité positive reste de la pierre : sauf `exact_solid`, une cellule entièrement solide reçoit aussi sa borne.
fn density_values(corners: &Corners, exact_from: i32, exact_solid: bool) -> Vec<f64> {
    let mut values = vec![0.0; GRID_LEN];
    let n = corners.slots.len();
    for cy in 0..CELLS_Y {
        let y0 = MIN_Y + cy as i32 * CELL_H;
        for cx in 0..CELLS_XZ {
            for cz in 0..CELLS_XZ {
                let above = y0 > exact_from;
                let sign = if above || !exact_solid {
                    let (lo, hi) = corners
                        .final_density
                        .bounds_in_cell(&cell_ranges(corners, cx, cy, cz)[..n]);
                    if above && hi <= 0.0 {
                        Some(hi)
                    } else if lo > 0.0 {
                        Some(lo)
                    } else {
                        None
                    }
                } else {
                    None
                };
                for wy in y0..y0 + CELL_H {
                    for lx in cx * CELL_W as usize..(cx + 1) * CELL_W as usize {
                        for lz in cz * CELL_W as usize..(cz + 1) * CELL_W as usize {
                            values[grid_index(lx, wy, lz)] =
                                sign.unwrap_or_else(|| density_at(corners, lx, wy, lz));
                        }
                    }
                }
            }
        }
    }
    values
}

/// Génère un chunk via le générateur de bruit moderne.
/// Retourne `(sub_chunk_count, payload réseau)` — même contrat que
/// `terrain_generator::generate_terrain_chunk`.
pub fn generate_noise_chunk(
    chunk_x: i32,
    chunk_z: i32,
    seed: u64,
) -> (u32, Vec<u8>, Vec<crate::block_entities::BlockEntity>) {
    let (count, payload, block_entities, _) =
        generate_noise_chunk_with_mobs(chunk_x, chunk_z, seed);
    (count, payload, block_entities)
}

/// [`generate_noise_chunk`], plus les créatures posées par les structures du chunk.
pub fn generate_noise_chunk_with_mobs(
    chunk_x: i32,
    chunk_z: i32,
    seed: u64,
) -> (
    u32,
    Vec<u8>,
    Vec<crate::block_entities::BlockEntity>,
    Vec<super::structures::StructureMob>,
) {
    let (grid, biome3d, waterlogged, block_entities, mobs) =
        generate_chunk_grid(chunk_x, chunk_z, seed);
    let (count, payload) = serialize_chunk(&grid, &biome3d, &waterlogged);
    (count, payload, block_entities, mobs)
}

/// Grille de blocs d'un chunk (`grid_index`), biomes 3D par sous-chunk, blocs gorgés d'eau, block entities et
/// créatures des structures.
pub(crate) type ChunkGrid = (
    Box<[u32]>,
    Vec<[[u16; 4]; 4]>,
    Box<[bool]>,
    Vec<crate::block_entities::BlockEntity>,
    Vec<super::structures::StructureMob>,
);

/// Construit la grille de blocs pleine hauteur d'un chunk (terrain + aquifères +
/// biomes + surface rules + minerais + arbres cross-chunk + décoration) et la
/// carte de biomes 3D, et les blocs gorgés d'eau (même index que la grille : bloc posé dans de l'eau par la
/// décoration et capable de la garder, comme l'herbe marine ; l'eau va dans la seconde couche du
/// sous-chunk). Séparé de la sérialisation pour pouvoir l'inspecter (tests / diagnostics).
/// Terrain d'un chunk avant les features : forme, aquifères, surface rules, bedrock du fond, canyons et grottes.
#[derive(Clone)]
struct BaseTerrain {
    grid: Box<[u32]>,
    /// Plus haut bloc de densité positive du bruit seul, par colonne `[x][z]`.
    surfaces: [[i32; 16]; 16],
    /// Même chose sur le terrain adapté aux structures puzzle.
    ground: [[i32; 16]; 16],
    /// Biome de surface de chaque colonne.
    biome_idx: [[u16; 16]; 16],
    /// Biomes 3D du chunk (`ore_features::ChunkBiomes`).
    own_biomes: std::sync::Arc<super::ore_features::ChunkBiomes>,
    /// Cases d'eau juste après le remplissage (eau gardée par les blocs posés ensuite).
    water_before: Box<[bool]>,
}

/// Blocs du chunk `(cx, cz)` avant les features (voir [`BaseTerrain`]), pour les features de BDS qui lisent le
/// terrain des chunks voisins (`lakes`, `dungeons`). Le terrain calculé est gardé pour la génération du chunk
/// lui-même ([`take_base_terrain`]), qui ne le recalcule pas.
pub(super) fn terrain_grid(seed: u64, cx: i32, cz: i32) -> Box<[u32]> {
    let key = (seed, cx, cz);
    let claim = match read_or_claim_base(key, |cache| cache.get(&key).map(|base| base.grid.clone()))
    {
        Ok(grid) => return grid,
        Err(claim) => claim,
    };
    let router = with_router(seed, |r| r.clone());
    let climate = super::climate::ClimateSampler::from_router(&router);
    let base = base_terrain(seed, cx, cz, &router, &climate);
    let grid = base.grid.clone();
    BASES.lock().unwrap().cache.insert(key, base);
    drop(claim);
    grid
}

/// Terrains avant features calculés pour les chunks voisins, dont ceux que relisent les champignons géants.
type BaseCache = FifoCache<(u64, i32, i32), BaseTerrain>;

/// Terrains gardés au plus, environ 500 Ko chacun : un terrain calculé pour un voisin (donjons, lacs) attend
/// le tour de ce voisin, un anneau de la spirale plus loin (une centaine de chunks à la distance de vue 16).
/// À 64, le terrain de chaque chunk était calculé deux fois.
const BASE_CAPACITY: usize = 256;

/// Terrains gardés et terrains en cours de calcul.
struct Bases {
    cache: BaseCache,
    /// Terrains qu'un worker calcule, avec le nombre de workers qui l'attendent. Deux chunks voisins générés en
    /// même temps lisent souvent le même voisin : le second attend le premier au lieu de refaire le calcul (sur
    /// 14 workers, un terrain sur quatre était calculé deux fois).
    computing: HashMap<(u64, i32, i32), usize>,
}

impl Bases {
    /// Réserve le calcul du terrain `key`, `None` si un autre worker le calcule déjà (le compter parmi ceux qui
    /// l'attendent).
    fn claim(&mut self, key: (u64, i32, i32)) -> Option<BaseClaim> {
        if let Some(waiting) = self.computing.get_mut(&key) {
            *waiting += 1;
            return None;
        }
        self.computing.insert(key, 0);
        Some(BaseClaim(key))
    }
}

/// Calcul d'un terrain réservé ; le libère, même si le calcul panique, et réveille les workers qui l'attendent.
struct BaseClaim((u64, i32, i32));

impl Drop for BaseClaim {
    fn drop(&mut self) {
        if let Ok(mut bases) = BASES.lock() {
            bases.computing.remove(&self.0);
        }
        BASES_READY.notify_all();
    }
}

static BASES: LazyLock<Mutex<Bases>> = LazyLock::new(|| {
    Mutex::new(Bases {
        cache: FifoCache::new(BASE_CAPACITY),
        computing: HashMap::new(),
    })
});
static BASES_READY: std::sync::Condvar = std::sync::Condvar::new();

/// Lit le terrain `key` dans le cache avec `read`, sinon en réserve le calcul. Si un autre worker le calcule
/// déjà, attend qu'il ait fini et relit. Un worker n'attend jamais en tenant une réservation : pas d'interblocage.
fn read_or_claim_base<T>(
    key: (u64, i32, i32),
    mut read: impl FnMut(&mut BaseCache) -> Option<T>,
) -> Result<T, BaseClaim> {
    let mut bases = BASES.lock().unwrap();
    loop {
        if let Some(found) = read(&mut bases.cache) {
            return Ok(found);
        }
        if let Some(claim) = bases.claim(key) {
            return Err(claim);
        }
        bases = BASES_READY.wait(bases).unwrap();
    }
}

/// Terrain avant features du chunk `(cx, cz)`, repris du cache s'il a déjà été calculé pour un voisin.
fn take_base_terrain(
    seed: u64,
    cx: i32,
    cz: i32,
    router: &NoiseRouter,
    climate: &super::climate::ClimateSampler,
) -> BaseTerrain {
    let key = (seed, cx, cz);
    let (base, claim) = match read_or_claim_base(key, |cache| cache.take(&key)) {
        Ok(base) => (base, None),
        Err(claim) => (base_terrain(seed, cx, cz, router, climate), Some(claim)),
    };
    let mut bases = BASES.lock().unwrap();
    // Les chapeaux peuvent relire ce terrain depuis chacun des chunks adjacents ; un voisin qui attend ce calcul
    // le lit aussi dans le cache.
    let waited = claim.is_some()
        && bases
            .computing
            .get(&key)
            .is_some_and(|&waiting| waiting > 0);
    if waited || super::mushrooms::has_mushroom_fields(&base.biome_idx, &BIOMES.names) {
        bases.cache.insert(key, base.clone());
    }
    drop(bases);
    drop(claim);
    base
}

fn base_terrain(
    seed: u64,
    chunk_x: i32,
    chunk_z: i32,
    router: &NoiseRouter,
    climate: &super::climate::ClimateSampler,
) -> BaseTerrain {
    let base_x = chunk_x * 16;
    let base_z = chunk_z * 16;
    let cached = CORNERS.lock().unwrap().take(&(seed, chunk_x, chunk_z));
    let corners = cached.unwrap_or_else(|| sample_corners(base_x, base_z, router));

    // Surfaces (plus haut bloc solide = densité > 0), calculées AVANT le
    // remplissage : nécessaires à l'aquifère et au placement des biomes.
    let surfaces = top_solid(&corners);

    use crate::world::worldgen::aquifer::Fluid;
    let lava = BLOCKS.get("minecraft:lava");
    let mut aquifer = crate::world::worldgen::aquifer::Aquifer::new(router, seed);
    // Au-dessus de `dry`, un vide est forcément de l'air (raccourci exact, `Aquifer::dry_above`).
    let dry = aquifer.dry_above(base_x, base_z, base_x + 15, base_z + 15);

    // Gardées pour les arbres et les structures des chunks voisins (`chunk_surfaces`).
    put_surfaces(seed, chunk_x, chunk_z, &surfaces);

    // Adaptation du terrain aux pièces des structures puzzle, ajoutée à la densité (`terrain_adjustment`).
    // `surfaces` reste la surface du bruit seul (hauteurs de pose des pièces, biomes) ; `ground` est celle
    // du terrain adapté, pour le remplissage, les surface rules et la décoration.
    let adjust =
        super::structures::terrain_adjustment::TerrainAdjustment::for_chunk(seed, chunk_x, chunk_z);
    // L'adaptation ajoute sa valeur à la densité : elle doit alors être exacte partout.
    let values = if adjust.is_empty() {
        density_values(&corners, dry, false)
    } else {
        density_values(&corners, MAX_Y, true)
    };
    let density = |lx: usize, wy: i32, lz: usize| {
        let d = values[grid_index(lx, wy, lz)];
        if adjust.is_empty() {
            return d;
        }
        d + adjust.at(base_x + lx as i32, wy, base_z + lz as i32)
    };
    let mut ground = surfaces;
    if !adjust.is_empty() {
        for (lx, col) in ground.iter_mut().enumerate() {
            for (lz, sy) in col.iter_mut().enumerate() {
                *sy = (MIN_Y..MAX_Y)
                    .rev()
                    .find(|&wy| density(lx, wy, lz) > 0.0)
                    .unwrap_or(MIN_Y);
            }
        }
    }

    // 1) Forme du terrain + aquifères : stone / eau / lave / air. Dans les vides (densité ≤ 0),
    // l'aquifère décide eau, lave, air, ou barrière de pierre entre deux aquifères de niveaux
    // différents ; à toutes les hauteurs, comme vanilla (aquifères perchés compris).
    let mut grid = vec![BLOCKS.air; GRID_LEN].into_boxed_slice();
    for lx in 0..16usize {
        for lz in 0..16usize {
            let wx = base_x + lx as i32;
            let wz = base_z + lz as i32;
            for wy in MIN_Y..MAX_Y {
                let d = density(lx, wy, lz);
                if wy > dry {
                    grid[grid_index(lx, wy, lz)] = if d > 0.0 { BLOCKS.stone } else { BLOCKS.air };
                    continue;
                }
                grid[grid_index(lx, wy, lz)] = match aquifer.compute(wx, wy, wz, d) {
                    None => BLOCKS.stone,
                    Some(Fluid::Water) => BLOCKS.water,
                    Some(Fluid::Lava) => lava,
                    Some(Fluid::Air) => BLOCKS.air,
                };
            }
        }
    }

    // 2a) Biome de SURFACE (2D) : échantillonné à la surface de chaque colonne.
    // Utilisé par les surface rules et la déco de surface. (`BIOMES` = static
    // module-level, partagé avec `locate_biome`.)
    let mut biome_idx = [[0u16; 16]; 16];
    for lx in 0..16usize {
        for lz in 0..16usize {
            let wx = base_x + lx as i32;
            let wz = base_z + lz as i32;
            let sy = surfaces[lx][lz];
            let target = climate.sample(wx >> 2, sy >> 2, wz >> 2);
            biome_idx[lx][lz] = BIOMES.params.find(&target);
        }
    }

    // 2b) Biomes 3D : échantillonnés au centre de chaque sub-chunk (cellule
    // 4×4×4). En profondeur, `depth` est élevé → biomes de grottes (lush_caves,
    // dripstone_caves, deep_dark). `biome3d[sub_idx][cx][cz]` = index Java.
    let own_biomes = super::ore_features::cached_biomes(seed, chunk_x, chunk_z, || {
        chunk_biomes(climate, base_x, base_z)
    });

    // 3) Surface rules vanilla (par biome) : grass/dirt/sable/grès/gravier/
    // terracotta + bedrock/deepslate.
    // Preliminary surface level at the four corners of the chunk, interpolated by the surface rules.
    let preliminary = [
        aquifer.prelim(base_x, base_z),
        aquifer.prelim(base_x + 16, base_z),
        aquifer.prelim(base_x, base_z + 16),
        aquifer.prelim(base_x + 16, base_z + 16),
    ];
    super::surface::build(
        &mut grid,
        seed,
        (base_x, base_z),
        &biome_idx,
        &BIOMES.names,
        &ground,
        preliminary,
    );
    // 3a) Bedrock du fond, propre à Bedrock (2 à 5 blocs par colonne).
    super::surface::place_bedrock_floor(&mut grid, chunk_x, chunk_z);

    // 3b) Canyons, puis grottes en tunnels (carvers de la passe `pregeneration_pass` de Bedrock), après
    // la surface : l'herbe creusée se reporte sur la terre du dessous.
    super::canyon::carve_canyons(&mut grid, &mut aquifer, seed, chunk_x, chunk_z);
    super::carver::carve_caves(&mut grid, &mut aquifer, seed, chunk_x, chunk_z);
    CARVED
        .lock()
        .unwrap()
        .insert((seed, chunk_x, chunk_z), carved_columns(&grid, &surfaces));

    // Eau du terrain de base, carvers compris (ils remplissent d'eau les canyons et les grottes sous l'océan) :
    // un bloc posé ensuite à sa place la garde s'il le peut (waterlogging). Pris avant les carvers, le
    // varech posé au fond d'un canyon sous-marin restait sans eau et se cassait.
    let water_before: Box<[bool]> = grid.iter().map(|&b| b == BLOCKS.water).collect();

    BaseTerrain {
        grid,
        surfaces,
        ground,
        biome_idx,
        own_biomes,
        water_before,
    }
}

pub(crate) fn generate_chunk_grid(chunk_x: i32, chunk_z: i32, seed: u64) -> ChunkGrid {
    let base_x = chunk_x * 16;
    let base_z = chunk_z * 16;

    // Router cloné hors du Mutex (partage d'`Arc<Df>`, peu coûteux).
    let router = with_router(seed, |r| r.clone());
    let climate = super::climate::ClimateSampler::from_router(&router);
    let BaseTerrain {
        mut grid,
        surfaces,
        ground,
        biome_idx,
        own_biomes,
        water_before,
    } = take_base_terrain(seed, chunk_x, chunk_z, &router, &climate);
    let biome3d: Vec<[[u16; 4]; 4]> = own_biomes.to_vec();

    // 3c) Lacs de lave de surface, avant la passe souterraine comme chez BDS (`lakes`). Le terrain est gardé pour
    // les donjons, posés après les structures (`dungeons`).
    super::dungeons::remember_terrain(seed, chunk_x, chunk_z, &grid);
    super::lakes::place(&mut grid, seed, chunk_x, chunk_z);

    // 4) Passe souterraine de Bedrock : minerais, granite, diorite, andésite, tuf, gravier et argile,
    // venus de ce chunk et des voisins dont les filons débordent ici (`ore_features`).
    static UNDERGROUND: LazyLock<super::ore_features::UndergroundPass> =
        LazyLock::new(|| super::ore_features::UndergroundPass::load(&BIOMES.names));
    let biomes_of = |ox, oz| {
        if (ox, oz) == (chunk_x, chunk_z) {
            return own_biomes.clone();
        }
        super::ore_features::cached_biomes(seed, ox, oz, || {
            chunk_biomes(&climate, ox * 16, oz * 16)
        })
    };
    UNDERGROUND.place(&mut grid, seed, chunk_x, chunk_z, &biomes_of);

    // Surface rules of BDS (step 6c); the old steps leave out what they cover.
    static SURFACE_DECOR: LazyLock<super::surface_decor::SurfaceDecor> =
        LazyLock::new(|| super::surface_decor::SurfaceDecor::load(&BIOMES.names));

    // 4b) Arbres — population CROSS-CHUNK. On parcourt le voisinage 3×3 et, pour
    // CHAQUE chunk d'origine (le courant + ses 8 voisins), on rejoue son placement
    // d'arbres déterministe et on écrit dans CE chunk uniquement les blocs qui y
    // tombent (le reste est clippé par `idx_ok`). Un arbre dont le tronc est dans
    // un voisin mais dont la canopée déborde ici est ainsi posé de façon
    // identique des deux côtés → plus de coupures aux frontières de chunk.
    put_surfaces(seed, chunk_x, chunk_z, &surfaces); // évite de recalculer le centre
    {
        // Surface du monde à des coords LOCALES au chunk courant (base_x/base_z),
        // pour la décay des feuilles (un log sous le terrain est mangé). Cache
        // local par chunk pour éviter de recloner les surfaces.
        let surf_cache: std::cell::RefCell<HashMap<(i32, i32), SurfaceGrid>> =
            std::cell::RefCell::new(HashMap::new());
        let surface_at = |gx: i32, gz: i32| -> i32 {
            let (wx, wz) = (base_x + gx, base_z + gz);
            let (ccx, ccz) = (wx >> 4, wz >> 4);
            let mut cache = surf_cache.borrow_mut();
            let s = cache
                .entry((ccx, ccz))
                .or_insert_with(|| chunk_surfaces(seed, &router, ccx, ccz));
            s[(wx & 15) as usize][(wz & 15) as usize]
        };
        let mut mushrooms = super::mushrooms::MushroomPass::new(seed, chunk_x, chunk_z);
        for dcz in -1..=1i32 {
            for dcx in -1..=1i32 {
                let ocx = chunk_x + dcx;
                let ocz = chunk_z + dcz;
                let osurf = chunk_surfaces(seed, &router, ocx, ocz);
                mushrooms.populate((ocx, ocz), &osurf, &biomes_of(ocx, ocz), &BIOMES.names);
                let ob_x = ocx * 16;
                let ob_z = ocz * 16;
                let mut trng = super::super::random::Random::new(tree_chunk_seed(ocx, ocz, seed));

                // Densité moyenne d'arbres du chunk d'origine (échantillon 4×4,
                // déterministe : ne consomme pas le RNG d'arbres), gardée pour les
                // huit voisins qui rejouent ce chunk d'origine.
                let mean = tree_density(seed, ocx, ocz, || {
                    let mut sum = 0.0f64;
                    for sx in 0..4i32 {
                        for sz in 0..4i32 {
                            let lx = sx * 4 + 2;
                            let lz = sz * 4 + 2;
                            let sy = osurf[lx as usize][lz as usize];
                            let target =
                                climate.sample((ob_x + lx) >> 2, sy >> 2, (ob_z + lz) >> 2);
                            let name = &BIOMES.names[BIOMES.params.find(&target) as usize];
                            sum += super::features::tree_plan(name).density;
                        }
                    }
                    sum / 16.0
                });
                let attempts = mean.floor() as i32 + i32::from(trng.next_float() < mean.fract());

                // Centres de troncs déjà posés CE chunk d'origine → espacement
                // déterministe. Approxime la collision vanilla : le `count` d'un
                // biome est un nombre de TENTATIVES, et les arbres denses se
                // gênent (la jungle ne pose pas réellement ses ~50 arbres). Comme
                // c'est calculé sur le seul RNG d'origine, ça reste cohérent
                // cross-chunk.
                let mut centers: Vec<(i32, i32)> = Vec::new();
                for _ in 0..attempts {
                    let lx = trng.next_bounded_int(16);
                    let lz = trng.next_bounded_int(16);
                    let wx = ob_x + lx;
                    let wz = ob_z + lz;
                    let ground = osurf[lx as usize][lz as usize];
                    if ground <= SEA_LEVEL {
                        continue;
                    }
                    let target = climate.sample(wx >> 2, ground >> 2, wz >> 2);
                    let name = &BIOMES.names[BIOMES.params.find(&target) as usize];
                    // The trees of the biomes the surface rules cover are placed in step 6c.
                    if SURFACE_DECOR.covers(name, super::surface_decor::DecorKind::Trees) {
                        continue;
                    }
                    // Composition data-driven (vraies données vanilla, cf. `features`).
                    let plan = super::features::tree_plan(name);
                    if plan.density <= 0.0 {
                        continue;
                    }
                    // Rejette si trop proche d'un tronc déjà posé (Chebyshev).
                    if centers.iter().any(|&(px, pz)| {
                        (px - wx).abs() < TREE_MIN_SPACING && (pz - wz).abs() < TREE_MIN_SPACING
                    }) {
                        continue;
                    }
                    if let Some(species) = plan.pick(&mut trng) {
                        centers.push((wx, wz));
                        // Coords locales au chunk CIBLE (hors 0..16 → clippé) ;
                        // formes Bedrock fidèles (port Allay) dans `trees`.
                        super::trees::place(
                            &mut grid,
                            &mut trng,
                            species,
                            wx - base_x,
                            ground,
                            wz - base_z,
                            &surface_at,
                        );
                    }
                }
            }
        }
        mushrooms.apply(&mut grid);
    }

    // 5) Décoration riche par biome (lianes, herbe/fleurs, aquatique :
    // kelp/seagrass/coraux). Pilotée par les noms de biome Java, opère
    // directement sur la grille. (Les arbres sont posés en 4b ci-dessus.)
    // The plants that the surface rules of BDS place (step 6c) are left out in the biomes they cover.
    super::decoration::decorate(
        &mut grid,
        seed,
        chunk_x,
        chunk_z,
        &biome_idx,
        &BIOMES.names,
        &ground,
        &biome3d,
        &|biome, kind| SURFACE_DECOR.covers(biome, kind),
    );

    // 6) Structures (épaves…), après la décoration, puis les donjons, que BDS pose après les structures : une
    // block entity de structure sur une case que le donjon a changée disparaît.
    let (structures, mobs) =
        super::structures::generate::place_structures(&mut grid, seed, chunk_x, chunk_z);
    let (dungeon_entities, carved) = super::dungeons::place(&mut grid, seed, chunk_x, chunk_z);
    // 6b) Plaques de sculk du deep dark (`after_surface_pass` de BDS), après les structures (`deep_dark`).
    static DEEP_DARK: LazyLock<Option<u16>> = LazyLock::new(|| {
        BIOMES
            .names
            .iter()
            .position(|n| n == "minecraft:deep_dark")
            .map(|i| i as u16)
    });
    if let Some(deep_dark) = *DEEP_DARK {
        super::deep_dark::place(&mut grid, seed, chunk_x, chunk_z, deep_dark, &biomes_of);
    }
    // 6c) Grass, tall grass, flowers and bushes of the surface rules of BDS, which run after the structures, from this
    // chunk and from its neighbours. Their draws read the heightmap of the noise (`chunk_surfaces`), the same from
    // every chunk, except where a carver emptied the top of a column of the origin chunk (`carved_columns_of`).
    let decor_entities = {
        let surfaces: std::cell::RefCell<HashMap<(i32, i32), SurfaceGrid>> =
            std::cell::RefCell::new(HashMap::new());
        let top_of = |x: i32, z: i32| -> i32 {
            let mut cache = surfaces.borrow_mut();
            let s = cache
                .entry((x >> 4, z >> 4))
                .or_insert_with(|| chunk_surfaces(seed, &router, x >> 4, z >> 4));
            s[(x & 15) as usize][(z & 15) as usize]
        };
        let carved_of = |x: i32, z: i32| carved_columns_of(seed, x, z);
        SURFACE_DECOR.place(
            &mut grid, seed, chunk_x, chunk_z, &biomes_of, &top_of, &carved_of,
        )
    };
    // 6d) Snow and ice of the cold biomes, which BDS lays after the structures.
    super::decoration::freeze_top_layer(&mut grid, &biome_idx, &BIOMES.names);
    let mut block_entities: Vec<_> = structures
        .into_iter()
        .filter(|b| !carved.contains(&b.position))
        .collect();
    block_entities.extend(dungeon_entities);
    block_entities.extend(decor_entities);

    let waterlogged: Box<[bool]> = grid
        .iter()
        .zip(water_before.iter())
        .map(|(&b, &was_water)| {
            was_water && b != BLOCKS.water && crate::block_liquid::can_contain_liquid(b)
        })
        .collect();

    (grid, biome3d, waterlogged, block_entities, mobs)
}

/// Sérialise une grille + biomes 3D au format réseau sub-chunk de Bedrock.
fn serialize_chunk(
    grid: &[u32],
    biome3d: &[[[u16; 4]; 4]],
    waterlogged: &[bool],
) -> (u32, Vec<u8>) {
    // 5) Sérialisation sub-chunk par sub-chunk.
    let mut payload = Vec::with_capacity(16384);
    for sub_idx in 0..SUB_CHUNK_COUNT {
        let sub_y_start = MIN_Y + sub_idx as i32 * 16;

        // Sous-chunk avec des blocs gorgés d'eau : seconde couche (eau) en plus des blocs.
        let wet = |lx: usize, ly: usize, lz: usize| {
            waterlogged[grid_index(lx, sub_y_start + ly as i32, lz)]
        };
        if (0..16).any(|lx| (0..16).any(|lz| (0..16).any(|ly| wet(lx, ly, lz)))) {
            let mut sub = chunk_serializer::SubChunk::new_air(BLOCKS.air);
            for lx in 0..16usize {
                for lz in 0..16usize {
                    for ly in 0..16usize {
                        let wy = sub_y_start + ly as i32;
                        sub.set_block(lx, ly, lz, grid[grid_index(lx, wy, lz)]);
                        if wet(lx, ly, lz) {
                            sub.set_liquid(lx, ly, lz, BLOCKS.water);
                        }
                    }
                }
            }
            payload.extend_from_slice(&sub.serialize());
            continue;
        }

        let mut blocks = [0u32; 4096];
        let mut palette = vec![BLOCKS.air];

        for lx in 0..16usize {
            for lz in 0..16usize {
                for ly in 0..16usize {
                    let wy = sub_y_start + ly as i32;
                    let block = grid[grid_index(lx, wy, lz)];
                    if block == BLOCKS.air {
                        continue;
                    }
                    let pidx = palette_index(&mut palette, block);
                    blocks[(lx << 8) | (lz << 4) | ly] = pidx;
                }
            }
        }

        if palette.len() == 1 {
            // Sub-chunk entièrement air → forme compacte (version + 0 couche).
            payload.push(8);
            payload.push(0);
        } else {
            payload.extend_from_slice(&chunk_serializer::serialize_sub_chunk(&blocks, &palette));
        }
    }

    // 6) Biomes sérialisés en 3D (une section 4×4×4 par sub-chunk).
    for sec in biome3d {
        let mut cells = [0u32; 64];
        #[allow(clippy::needless_range_loop)]
        for cx in 0..4usize {
            for cz in 0..4usize {
                let id = BIOMES.bedrock_ids[sec[cx][cz] as usize];
                for cy in 0..4usize {
                    cells[(cx << 4) | (cz << 2) | cy] = id;
                }
            }
        }
        payload.extend_from_slice(&chunk_serializer::serialize_biome_section(&cells));
    }

    // Border blocks count.
    payload.push(0);

    (SUB_CHUNK_COUNT as u32, payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Trees over a column a carver emptied, seed 4817747595384169343. On BDS 1.26.70.3 the acacia of column (-22, 7)
    /// stands on the ground a cave left at y 66, four blocks under the top of the noise, and the grove spruce of column
    /// (-3063, -2669) is not placed, the column being carved down to water. mc-rs grew both at the top of the noise,
    /// their trunks in the air. The cave of mc-rs leaves stone at y 66 where BDS leaves dirt, so the acacia is not
    /// placed at all.
    #[test]
    fn no_trunk_over_a_carved_column() {
        let seed = 4817747595384169343;
        let name = |b: u32| crate::block::state::short_name(b);
        for (x, z, log) in [(-22, 7, "acacia_log"), (-3063, -2669, "spruce_log")] {
            let (grid, ..) = generate_chunk_grid(x >> 4, z >> 4, seed);
            let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
            for y in (MIN_Y + 1)..MAX_Y {
                if name(grid[grid_index(lx, y, lz)]) == log {
                    let below = name(grid[grid_index(lx, y - 1, lz)]);
                    assert!(below != "air", "{log} over air at ({x}, {y}, {z})");
                }
            }
        }
    }

    #[test]

    /// Le varech repose sur du varech ou sur un bloc à face pleine (`Kelp::supported`), même là où un canyon
    /// a creusé le fond de l'océan après le calcul de la surface : relevé sur la graine du banc de charge, où
    /// des colonnes posées sur l'ancien fond flottaient et se cassaient à la première mise à jour voisine
    /// (40-PERFORMANCE.md). (31, -6) : canyon sous un océan à 61 ; (20, -6) : fond creusé sous 36.
    #[test]
    fn kelp_rests_on_the_carved_ocean_floor() {
        let seed = 4817747595384169343;
        let is_kelp = |b: u32| crate::block::state::short_name(b) == "kelp";
        let mut kelp = 0;
        for (cx, cz) in [(31, -6), (20, -6)] {
            let (grid, _, waterlogged, ..) = generate_chunk_grid(cx, cz, seed);
            for lx in 0..16usize {
                for lz in 0..16usize {
                    for y in (MIN_Y + 1)..MAX_Y {
                        let idx = grid_index(lx, y, lz);
                        if !is_kelp(grid[idx]) {
                            continue;
                        }
                        kelp += 1;
                        assert!(
                            waterlogged[idx],
                            "varech sans eau en ({cx},{cz}) {lx},{y},{lz}"
                        );
                        let below = grid[grid_index(lx, y - 1, lz)];
                        assert!(
                            is_kelp(below)
                                || crate::block::physics::support(
                                    below,
                                    crate::block::facing::Facing::Up
                                )
                                .is_full(),
                            "varech sans support en ({cx},{cz}) {lx},{y},{lz}, dessous {}",
                            crate::block::state::short_name(below)
                        );
                    }
                }
            }
        }
        assert!(kelp > 0, "aucun varech généré dans ces chunks");
    }

    /// Outil de comparaison avec BDS, lancé à la demande :
    /// `MCRS_DUMP_SEED=<seed> MCRS_DUMP_CHUNKS="cx,cz cx,cz…" MCRS_DUMP_OUT=<fichier.json>
    /// cargo test --release -p mc-rs-server --bin mc-rs-server dump_chunk_classes -- --ignored`.
    /// Écrit `{"cx,cz": [256 colonnes (x puis z) de 144 caractères, y = -64 à 79]}` : `#` solide, `~` eau,
    /// `L` lave, `.` air ; même format que les extractions du monde de BDS (dev-docs/14, « Parité avec BDS »).
    #[test]
    #[ignore]
    fn dump_chunk_classes() {
        let seed: u64 = std::env::var("MCRS_DUMP_SEED")
            .expect("MCRS_DUMP_SEED")
            .parse()
            .unwrap();
        let chunks = std::env::var("MCRS_DUMP_CHUNKS").expect("MCRS_DUMP_CHUNKS");
        let out = std::env::var("MCRS_DUMP_OUT").expect("MCRS_DUMP_OUT");
        let lava = BLOCKS.get("minecraft:lava");
        let mut result = serde_json::Map::new();
        for key in chunks.split_whitespace() {
            let (cx, cz) = key.split_once(',').unwrap();
            let (cx, cz): (i32, i32) = (cx.parse().unwrap(), cz.parse().unwrap());
            let (grid, ..) = generate_chunk_grid(cx, cz, seed);
            let columns: Vec<serde_json::Value> = (0..256usize)
                .map(|i| {
                    let column: String = (MIN_Y..80)
                        .map(|y| match grid[grid_index(i / 16, y, i % 16)] {
                            b if b == BLOCKS.air => '.',
                            b if b == BLOCKS.water => '~',
                            b if b == lava => 'L',
                            _ => '#',
                        })
                        .collect();
                    column.into()
                })
                .collect();
            result.insert(key.to_string(), columns.into());
        }
        std::fs::write(out, serde_json::Value::Object(result).to_string()).unwrap();
    }

    /// Même outil, avec les noms de blocs : `dump_chunk_blocks` (mêmes variables d'environnement). Écrit
    /// `{"cx,cz": {"y,x,z": [bloc, liquide]}}` pour y = 32 à 79, hors pierre et air sans liquide ; le liquide
    /// est la seconde couche (eau des blocs gorgés d'eau). Format de l'extraction BDS correspondante.
    #[test]
    #[ignore]
    fn dump_chunk_blocks() {
        let seed: u64 = std::env::var("MCRS_DUMP_SEED")
            .expect("MCRS_DUMP_SEED")
            .parse()
            .unwrap();
        let chunks = std::env::var("MCRS_DUMP_CHUNKS").expect("MCRS_DUMP_CHUNKS");
        let out = std::env::var("MCRS_DUMP_OUT").expect("MCRS_DUMP_OUT");
        let name = |b: u32| BLOCKS.name_for(b).unwrap_or("?").to_string();
        let mut result = serde_json::Map::new();
        for key in chunks.split_whitespace() {
            let (cx, cz) = key.split_once(',').unwrap();
            let (cx, cz): (i32, i32) = (cx.parse().unwrap(), cz.parse().unwrap());
            let (grid, _, waterlogged, ..) = generate_chunk_grid(cx, cz, seed);
            let mut cells = serde_json::Map::new();
            for y in 32..80 {
                for x in 0..16usize {
                    for z in 0..16usize {
                        let i = grid_index(x, y, z);
                        let liquid = if waterlogged[i] {
                            BLOCKS.water
                        } else {
                            BLOCKS.air
                        };
                        if (grid[i] == BLOCKS.air || grid[i] == BLOCKS.stone)
                            && liquid == BLOCKS.air
                        {
                            continue;
                        }
                        cells.insert(
                            format!("{y},{x},{z}"),
                            serde_json::json!([name(grid[i]), name(liquid)]),
                        );
                    }
                }
            }
            result.insert(key.to_string(), cells.into());
        }
        std::fs::write(out, serde_json::Value::Object(result).to_string()).unwrap();
    }

    /// Blocs complets (nom et états, écrits comme l'extraction BDS) des chunks demandés, 128 couches à partir
    /// de `MCRS_DUMP_Y0` (0 par défaut), pour comparer les structures : `dump_chunk_states` (mêmes variables
    /// d'environnement). Écrit `{"cx,cz": {"palette": [...], "ids": [...], "block_entities": [...], "mobs": [...]}}`,
    /// indices dans l'ordre y, x, z, créatures et entités des structures en `[identifiant, position]`.
    #[test]
    #[ignore]
    fn dump_chunk_states() {
        let seed: u64 = std::env::var("MCRS_DUMP_SEED")
            .expect("MCRS_DUMP_SEED")
            .parse()
            .unwrap();
        let chunks = std::env::var("MCRS_DUMP_CHUNKS").expect("MCRS_DUMP_CHUNKS");
        let out = std::env::var("MCRS_DUMP_OUT").expect("MCRS_DUMP_OUT");
        let describe = |b: u32| {
            let name = BLOCKS.name_for(b).unwrap_or("?").to_string();
            let mut states: Vec<String> = crate::world::block_state_lookup::states_nbt(b)
                .iter()
                .map(|(k, v)| match v {
                    mc_rs_nbt::NbtTag::Byte(v) => format!("{k}={v}"),
                    mc_rs_nbt::NbtTag::Int(v) => format!("{k}={v}"),
                    mc_rs_nbt::NbtTag::String(v) => format!("{k}={v}"),
                    _ => format!("{k}=?"),
                })
                .collect();
            states.sort();
            if states.is_empty() {
                name
            } else {
                format!("{name}[{}]", states.join(","))
            }
        };
        let mut result = serde_json::Map::new();
        for key in chunks.split_whitespace() {
            let (cx, cz) = key.split_once(',').unwrap();
            let (cx, cz): (i32, i32) = (cx.parse().unwrap(), cz.parse().unwrap());
            let (grid, _, _, bes, mobs) = generate_chunk_grid(cx, cz, seed);
            let mut palette: Vec<u32> = Vec::new();
            let mut ids = Vec::with_capacity(128 * 256);
            let y0: i32 = std::env::var("MCRS_DUMP_Y0").map_or(0, |v| v.parse().unwrap());
            for y in y0..y0 + 128 {
                for x in 0..16usize {
                    for z in 0..16usize {
                        let b = grid[grid_index(x, y, z)];
                        let i = palette.iter().position(|&p| p == b).unwrap_or_else(|| {
                            palette.push(b);
                            palette.len() - 1
                        });
                        ids.push(i);
                    }
                }
            }
            // NBT réseau de chaque block entity (celui de `BlockActorData` et des sous-chunks), en hexadécimal.
            let chests: Vec<String> = bes
                .iter()
                .map(|b| b.network_nbt().iter().map(|v| format!("{v:02x}")).collect())
                .collect();
            let names: Vec<String> = palette.iter().map(|&b| describe(b)).collect();
            result.insert(
                key.to_string(),
                serde_json::json!({
                    "palette": names,
                    "ids": ids,
                    "block_entities": chests,
                    "mobs": mobs
                        .iter()
                        .map(|m| serde_json::json!([m.identifier, m.position]))
                        .collect::<Vec<_>>(),
                }),
            );
        }
        std::fs::write(out, serde_json::Value::Object(result).to_string()).unwrap();
    }

    /// Temps de génération d'un chunk et coût des grottes en tunnels, lancé à la demande :
    /// `cargo test --release -p mc-rs-server --bin mc-rs-server time_chunk_generation -- --ignored
    /// --nocapture`. Le carver est mesuré à part sur une grille entièrement en pierre (chaque case
    /// creusée interroge l'aquifère) : borne haute de sa part dans la génération.
    #[test]
    #[ignore]
    fn time_chunk_generation() {
        let seed = 4_817_747_595_384_169_343u64;
        let chunks: Vec<(i32, i32)> = (-4..4).flat_map(|x| (-4..4).map(move |z| (x, z))).collect();
        let _ = generate_chunk_grid(100, 100, seed);
        let start = std::time::Instant::now();
        for &(cx, cz) in &chunks {
            std::hint::black_box(generate_chunk_grid(cx, cz, seed));
        }
        let total = start.elapsed().as_secs_f64() * 1000.0 / chunks.len() as f64;
        let router = with_router(seed, |r| r.clone());
        let start = std::time::Instant::now();
        for &(cx, cz) in &chunks {
            let mut grid = vec![BLOCKS.stone; GRID_LEN];
            let mut aquifer = super::super::aquifer::Aquifer::new(&router, seed);
            super::super::carver::carve_caves(&mut grid, &mut aquifer, seed, cx, cz);
            std::hint::black_box(grid);
        }
        let carve = start.elapsed().as_secs_f64() * 1000.0 / chunks.len() as f64;
        let start = std::time::Instant::now();
        for &(cx, cz) in &chunks {
            let mut grid = vec![BLOCKS.stone; GRID_LEN];
            let bes = super::super::structures::generate::place_structures(&mut grid, seed, cx, cz);
            std::hint::black_box((grid, bes));
        }
        let structures = start.elapsed().as_secs_f64() * 1000.0 / chunks.len() as f64;
        println!(
            "chunk complet : {total:.2} ms ; grottes en tunnels (grille de pierre) : {carve:.2} ms ; structures : {structures:.2} ms"
        );
    }

    /// Empreinte de 64 chunks générés (blocs, biomes, cases inondées, place et type des block entities, créatures des
    /// structures), pour vérifier qu'une optimisation du générateur ne change aucun bloc : relever l'empreinte
    /// avant, puis après. Le 6 décembre 2026 : `2d3ea8622fde4642`.
    /// `cargo test --release -p mc-rs-server --bin mc-rs-server generation_fingerprint -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn generation_fingerprint() {
        use std::hash::{Hash, Hasher};
        let seed = 4_230_451_894_214_757_421u64;
        let mut all = std::collections::hash_map::DefaultHasher::new();
        for cx in -4..4 {
            for cz in -4..4 {
                let (grid, biomes, waterlogged, block_entities, mobs) =
                    generate_chunk_grid(cx, cz, seed);
                let mut h = std::collections::hash_map::DefaultHasher::new();
                grid.hash(&mut h);
                biomes.hash(&mut h);
                waterlogged.hash(&mut h);
                for be in &block_entities {
                    (be.position, format!("{:?}", be.kind), be.items.len()).hash(&mut h);
                }
                format!("{mobs:?}").hash(&mut h);
                let chunk = h.finish();
                println!("{cx} {cz} {chunk:016x}");
                chunk.hash(&mut all);
            }
        }
        println!("empreinte : {:016x}", all.finish());
    }

    #[test]
    fn generates_nonempty_chunk() {
        let (count, payload, _) = generate_noise_chunk(0, 0, 42);
        assert_eq!(count, SUB_CHUNK_COUNT as u32);
        assert!(!payload.is_empty());
    }

    #[test]
    fn deterministic_same_seed() {
        let a = generate_noise_chunk(3, -7, 123);
        let b = generate_noise_chunk(3, -7, 123);
        assert_eq!((a.0, a.1), (b.0, b.1));
    }

    #[test]
    #[ignore]
    fn diag_floating_leaves() {
        use std::collections::HashSet;
        let seed = 10619927421199041390u64;
        let species = [
            "oak", "birch", "spruce", "jungle", "acacia", "dark_oak", "cherry", "mangrove",
        ];
        let leaf_ids: HashSet<u32> = species
            .iter()
            .map(|s| BLOCKS.get(&format!("minecraft:{s}_leaves")))
            .collect();
        let log_ids: HashSet<u32> = species
            .iter()
            .map(|s| BLOCKS.get(&format!("minecraft:{s}_log")))
            .collect();
        // Centre la région sur une jungle (sinon : pas d'arbres).
        let (jx, jz) = locate_biome(seed, 0, 0, 70, "jungle").expect("pas de jungle");
        let (ccx, ccz) = (jx >> 4, jz >> 4);
        println!("jungle trouvée en ({jx},{jz}) → chunk ({ccx},{ccz})");
        let mut logs: HashSet<(i32, i32, i32)> = HashSet::new();
        let mut leaves: Vec<(i32, i32, i32)> = Vec::new();
        let (x0, z0) = (ccx - 2, ccz - 2);
        for cx in x0..x0 + 5 {
            for cz in z0..z0 + 5 {
                let (grid, ..) = generate_chunk_grid(cx, cz, seed);
                for lx in 0..16usize {
                    for lz in 0..16usize {
                        for wy in SEA_LEVEL..MAX_Y {
                            let b = grid[grid_index(lx, wy, lz)];
                            let wp = (cx * 16 + lx as i32, wy, cz * 16 + lz as i32);
                            if log_ids.contains(&b) {
                                logs.insert(wp);
                            } else if leaf_ids.contains(&b) {
                                leaves.push(wp);
                            }
                        }
                    }
                }
            }
        }
        let near_log = |p: (i32, i32, i32)| {
            for dx in -6..=6i32 {
                for dy in -6..=6i32 {
                    for dz in -6..=6i32 {
                        if dx.abs() + dy.abs() + dz.abs() <= 6
                            && logs.contains(&(p.0 + dx, p.1 + dy, p.2 + dz))
                        {
                            return true;
                        }
                    }
                }
            }
            false
        };
        // Indexe les blocs pour pouvoir interroger le terrain sous un floater.
        let mut blocks: std::collections::HashMap<(i32, i32, i32), u32> =
            std::collections::HashMap::new();
        for cx in x0..x0 + 5 {
            for cz in z0..z0 + 5 {
                let (grid, ..) = generate_chunk_grid(cx, cz, seed);
                for lx in 0..16usize {
                    for lz in 0..16usize {
                        for wy in SEA_LEVEL..MAX_Y {
                            let b = grid[grid_index(lx, wy, lz)];
                            if b != BLOCKS.air {
                                blocks.insert((cx * 16 + lx as i32, wy, cz * 16 + lz as i32), b);
                            }
                        }
                    }
                }
            }
        }
        let stone = BLOCKS.stone;
        let dirt = BLOCKS.get("minecraft:dirt");
        let grass_block = BLOCKS.grass_block;
        let is_terrain = |b: u32| b == stone || b == dirt || b == grass_block;

        let (xlo, xhi) = ((x0 + 1) * 16, (x0 + 4) * 16);
        let (zlo, zhi) = ((z0 + 1) * 16, (z0 + 4) * 16);
        let mut floaters = 0;
        let mut on_boundary = 0; // floater dont x%16 ou z%16 ∈ {0,15}
        let mut terrain_below = 0; // floater avec terrain à ≤3 en dessous
        let mut samples = Vec::new();
        let mut by_species: std::collections::HashMap<u32, i32> = std::collections::HashMap::new();
        for &p in &leaves {
            if !(xlo..xhi).contains(&p.0) || !(zlo..zhi).contains(&p.2) {
                continue;
            }
            if !near_log(p) {
                floaters += 1;
                let bx = p.0 & 15;
                let bz = p.2 & 15;
                if bx == 0 || bx == 15 || bz == 0 || bz == 15 {
                    on_boundary += 1;
                }
                if (1..=3).any(|d| {
                    blocks
                        .get(&(p.0, p.1 - d, p.2))
                        .is_some_and(|&b| is_terrain(b))
                }) {
                    terrain_below += 1;
                }
                if samples.len() < 6 {
                    samples.push(p);
                }
                let id = blocks.get(&p).copied().unwrap_or(0);
                *by_species.entry(id).or_insert(0) += 1;
            }
        }
        println!("floaters: total={floaters}  sur bord {{0,15}}={on_boundary}  terrain≤3 dessous={terrain_below}");
        for s in &species {
            let id = BLOCKS.get(&format!("minecraft:{s}_leaves"));
            let n = by_species.get(&id).copied().unwrap_or(0);
            if n > 0 {
                println!("  espèce {s}: {n} floaters");
            }
        }
        // Distance au tronc le plus proche (rayon large) pour les samples.
        let nearest = |p: (i32, i32, i32)| -> i32 {
            let mut best = 999;
            for dx in -24..=24i32 {
                for dy in -24..=24i32 {
                    for dz in -24..=24i32 {
                        if logs.contains(&(p.0 + dx, p.1 + dy, p.2 + dz)) {
                            best = best.min(dx.abs() + dy.abs() + dz.abs());
                        }
                    }
                }
            }
            best
        };
        println!(
            "=== leaves={} logs={} floaters_interieur={floaters}",
            leaves.len(),
            logs.len()
        );
        for &p in &samples {
            println!(
                "  floater {p:?}  x%16={} z%16={}  tronc_le_plus_proche={}",
                p.0 & 15,
                p.2 & 15,
                nearest(p)
            );
        }
        // Dump : colonnes verticales (blocs) autour du 1er floater, pour voir où
        // le tronc s'arrête. L = log, F = feuille, # = terrain, . = air.
        let jungle_log = BLOCKS.get("minecraft:jungle_log");
        let jungle_leaves = BLOCKS.get("minecraft:jungle_leaves");
        let sym = |b: u32| -> char {
            if b == jungle_log {
                'L'
            } else if b == jungle_leaves {
                'F'
            } else if is_terrain(b) {
                '#'
            } else if b == BLOCKS.air {
                '.'
            } else {
                '?'
            }
        };
        if let Some(&f) = samples.first() {
            println!(
                "--- colonnes autour du floater {f:?} (y {} bas -> {} haut) ---",
                f.1 - 14,
                f.1 + 4
            );
            for dx in -3..=3i32 {
                for dz in -3..=3i32 {
                    let (cx, cz) = (f.0 + dx, f.2 + dz);
                    let col: String = (f.1 - 14..=f.1 + 4)
                        .map(|wy| sym(*blocks.get(&(cx, wy, cz)).unwrap_or(&BLOCKS.air)))
                        .collect();
                    if col.contains('L') || col.contains('F') {
                        println!("  ({cx},*,{cz}) x%16={} z%16={}: {col}", cx & 15, cz & 15);
                    }
                }
            }
        }
    }

    #[test]
    fn locate_biome_finds_origin_biome_and_rejects_unknown() {
        let seed = 42u64;
        // Le biome présent à l'origine est trouvé immédiatement (distance 0).
        let here = BIOMES.params.find(&{
            let r = with_router(seed, |r| r.clone());
            crate::world::worldgen::climate::ClimateSampler::from_router(&r).sample(0, 63 >> 2, 0)
        });
        let name = crate::world::biome::biome_identifier(BIOMES.bedrock_ids[here as usize])
            .expect("nom Bedrock du biome");
        assert_eq!(locate_biome(seed, 0, 0, 63, name), Some((0, 0)));
        // Nom de biome inconnu → None (pas de boucle infinie).
        assert_eq!(locate_biome(seed, 0, 0, 63, "minecraft:not_a_biome"), None);
        // Biome Bedrock que la liste de paramètres ne produit pas → None sans chercher.
        assert_eq!(locate_biome(seed, 0, 0, 63, "minecraft:desert_hills"), None);
        // Nom Bedrock d'un biome au nom Java différent (badlands).
        let (x, z) = locate_biome(seed, 0, 0, 63, "minecraft:mesa").expect("mesa trouvé");
        let r = with_router(seed, |r| r.clone());
        let climate = crate::world::worldgen::climate::ClimateSampler::from_router(&r);
        let found = BIOMES.params.find(&climate.sample(x >> 2, 63 >> 2, z >> 2));
        assert_eq!(BIOMES.names[found as usize], "minecraft:badlands");
    }

    #[test]
    fn neighbor_generation_does_not_change_chunk() {
        // La passe d'arbres cross-chunk lit/écrit un cache global de surfaces
        // partagé entre chunks. Générer les voisins (qui mutent ce cache) ne doit
        // PAS changer la sortie d'un chunk donné → population déterministe.
        let a = generate_noise_chunk(5, 5, 777);
        let _ = generate_noise_chunk(6, 5, 777);
        let _ = generate_noise_chunk(5, 6, 777);
        let _ = generate_noise_chunk(4, 5, 777);
        let a2 = generate_noise_chunk(5, 5, 777);
        assert_eq!(
            (a.0, a.1),
            (a2.0, a2.1),
            "la génération d'un chunk dépend de ses voisins"
        );
    }

    #[test]
    fn chunk_surfaces_consistent_with_main_flow() {
        // La surface qu'un voisin calcule pour un chunk doit être identique à
        // celle que ce chunk calcule pour lui-même (sinon canopées décalées).
        let router = with_router(42, |r| r.clone());
        let s = chunk_surfaces(42, &router, 2, -3);
        // Recalcul direct (sans cache) via les coins, comme le flux principal.
        let corners = sample_corners(2 * 16, -3 * 16, &router);
        for (lx, row) in s.iter().enumerate() {
            for (lz, &surface) in row.iter().enumerate() {
                let mut expect = MIN_Y;
                for wy in (MIN_Y..MAX_Y).rev() {
                    if density_at(&corners, lx, wy, lz) > 0.0 {
                        expect = wy;
                        break;
                    }
                }
                assert_eq!(surface, expect, "surface incohérente en ({lx},{lz})");
            }
        }
    }

    /// Les bornes par cellule ne changent ni le signe de la densité ni la surface : comparées au calcul bloc
    /// par bloc sur des chunks de relief varié (océan, plaine, montagne, grottes).
    #[test]
    fn cell_bounds_keep_density_sign() {
        let seed = 4_817_747_595_384_169_343u64;
        let router = with_router(seed, |r| r.clone());
        for (cx, cz) in [(0, 0), (-195, -93), (105, -41), (-204, 19)] {
            let corners = sample_corners(cx * 16, cz * 16, &router);
            let fast = density_values(&corners, MIN_Y - 1, true);
            // Sous `exact_from`, les vides gardent leur valeur exacte (lue par l'aquifère).
            let exact_voids = density_values(&corners, MAX_Y, false);
            let top = top_solid(&corners);
            for lx in 0..16usize {
                for lz in 0..16usize {
                    let mut expected_top = MIN_Y;
                    for wy in (MIN_Y..MAX_Y).rev() {
                        let d = density_at(&corners, lx, wy, lz);
                        assert_eq!(
                            fast[grid_index(lx, wy, lz)] > 0.0,
                            d > 0.0,
                            "({cx}, {cz}) bloc ({lx}, {wy}, {lz})"
                        );
                        let kept = exact_voids[grid_index(lx, wy, lz)];
                        if d > 0.0 {
                            assert!(kept > 0.0, "({cx}, {cz}) bloc ({lx}, {wy}, {lz})");
                        } else {
                            assert_eq!(kept, d, "({cx}, {cz}) bloc ({lx}, {wy}, {lz})");
                        }
                        if d > 0.0 && expected_top == MIN_Y {
                            expected_top = wy;
                        }
                    }
                    assert_eq!(
                        top[lx][lz], expected_top,
                        "({cx}, {cz}) colonne ({lx}, {lz})"
                    );
                }
            }
        }
    }

    #[test]
    fn has_ground_and_air() {
        // Sur une colonne, il doit exister du solide en profondeur et de l'air
        // tout en haut (terrain plausible, pas une colonne pleine ou vide).
        let corners = with_router(42, |r| sample_corners(0, 0, r));
        let solid_deep = density_at(&corners, 0, -60, 0) > 0.0;
        let air_high = density_at(&corners, 0, 300, 0) <= 0.0;
        assert!(solid_deep, "le sous-sol profond devrait être solide");
        assert!(air_high, "le ciel devrait être de l'air");
    }

    #[test]
    fn surface_in_plausible_range() {
        let corners = with_router(42, |r| sample_corners(0, 0, r));
        let mut surface = None;
        for wy in (MIN_Y..(MIN_Y + HEIGHT)).rev() {
            if density_at(&corners, 8, wy, 8) > 0.0 {
                surface = Some(wy);
                break;
            }
        }
        let s = surface.expect("une surface solide doit exister");
        assert!(
            (-64..=200).contains(&s),
            "surface hors plage plausible: y={s}"
        );
    }
}

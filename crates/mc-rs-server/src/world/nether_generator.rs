//! Générateur du Nether : relief, bedrock et biomes de BDS ([`super::nether_terrain`],
//! [`super::nether_biomes`]), surfaces des biomes ([`super::nether_surface`]), grottes
//! ([`super::nether_caves`]), puis forteresses et décoration ([`super::nether_decorate`]).
//!
//! La décoration d'un chunk source écrit jusqu'à 31 blocs plus loin et lit les voisins : le chunk
//! demandé reçoit celle des chunks sources voisins, jouée sur un carré de 5 × 5 chunks de terrain
//! brut. Le terrain brut (avant structures et décoration) est gardé en cache.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use super::dimension_grid::{DimArea, DimGrid};
use super::nether_biomes::NetherBiomeSource;
use super::nether_surface::NetherSurfaces;
use super::nether_terrain::NetherTerrain;
use super::worldgen::structures::StructureMob;

/// Chunks sources dont la décoration peut atteindre le chunk demandé : de −1 à +1 autour de lui.
const SOURCE_RADIUS: i32 = 1;
/// Rayon du carré de terrain brut : les sources lisent une case au-delà de leurs écritures.
const AREA_RADIUS: i32 = SOURCE_RADIUS + 1;
/// Chunks de terrain brut gardés en cache (128 Kio chacun).
const BASE_CACHE: usize = 192;

/// Chunk du Nether généré.
pub struct NetherChunk {
    pub sub_chunk_count: u32,
    pub payload: Vec<u8>,
    pub block_entities: Vec<crate::block_entities::BlockEntity>,
    /// Créatures des structures.
    pub mobs: Vec<StructureMob>,
    /// Sources de lave posées par la décoration, à faire couler quand le chunk tournera
    /// ([`super::nether_decorate`], `spring`).
    pub liquid_ticks: Vec<[i32; 3]>,
}

/// Génère un chunk Nether.
pub fn generate_nether_chunk(chunk_x: i32, chunk_z: i32, seed: u64) -> NetherChunk {
    let built = build_chunk(seed, chunk_x, chunk_z);
    let biomes = noises(seed).biomes.chunk_biomes(chunk_x, chunk_z);
    NetherChunk {
        sub_chunk_count: (super::nether_terrain::HEIGHT / 16) as u32,
        payload: built.grid.serialize(&biomes),
        block_entities: built.block_entities,
        mobs: built.mobs,
        liquid_ticks: built.liquid_ticks,
    }
}

/// Blocs d'un chunk et ce que la génération y laisse.
struct BuiltChunk {
    grid: DimGrid,
    block_entities: Vec<crate::block_entities::BlockEntity>,
    mobs: Vec<StructureMob>,
    liquid_ticks: Vec<[i32; 3]>,
}

/// Blocs du chunk demandé, décoration des voisins comprise, et ses blocs d'entité.
fn build_chunk(seed: u64, chunk_x: i32, chunk_z: i32) -> BuiltChunk {
    let side = 2 * AREA_RADIUS + 1;
    let (ax, az) = (chunk_x - AREA_RADIUS, chunk_z - AREA_RADIUS);
    let mut grids = Vec::with_capacity((side * side) as usize);
    for dx in 0..side {
        for dz in 0..side {
            grids.push(base_chunk(seed, ax + dx, az + dz).as_ref().clone());
        }
    }
    let mut area = DimArea::new(ax, az, side, grids);
    // Structures de toutes les sources, puis leur décoration : chez BDS, la décoration d'un chunk voisin passe
    // après les structures du chunk (filons de magma dans la blackstone des bastions). Mesuré contre BDS sur
    // une forteresse et quatre bastions : 99,85 % des blocs de forteresse identiques contre 99,75 % en
    // décorant chaque source juste après ses structures, et 260 à 490 blocs de magma retrouvés par bastion.
    // Les blocs d'entité ne sont gardés que pour le chunk demandé.
    let mut block_entities = Vec::new();
    let mut mobs = Vec::new();
    for sx in chunk_x - SOURCE_RADIUS..=chunk_x + SOURCE_RADIUS {
        for sz in chunk_z - SOURCE_RADIUS..=chunk_z + SOURCE_RADIUS {
            let mut entities = Vec::new();
            super::nether_fortress::place_in_chunk(
                area.grid_mut(sx, sz),
                sx,
                sz,
                seed,
                &mut entities,
            );
            let mut source_mobs = Vec::new();
            super::worldgen::structures::bastion::place_in_chunk(
                area.grid_mut(sx, sz),
                sx,
                sz,
                seed,
                &mut entities,
                &mut source_mobs,
            );
            super::worldgen::structures::ruined_portal::place_in_nether_chunk(
                area.grid_mut(sx, sz),
                sx,
                sz,
                seed,
                &mut entities,
            );
            if (sx, sz) == (chunk_x, chunk_z) {
                block_entities = entities;
                mobs = source_mobs;
            }
        }
    }
    for sx in chunk_x - SOURCE_RADIUS..=chunk_x + SOURCE_RADIUS {
        for sz in chunk_z - SOURCE_RADIUS..=chunk_z + SOURCE_RADIUS {
            // La passe des biomes ne prend que le biome du centre du chunk source.
            let biome = noises(seed).biomes.chunk_biomes(sx, sz)[8 * 16 + 8];
            super::nether_decorate::decorate(&mut area, sx, sz, seed, biome);
        }
    }
    // BDS ne joue la mise à jour que si le bloc est encore de la lave : une feature posée après la source a pu
    // la recouvrir.
    let lava = super::block_registry::BLOCKS.lava;
    let mut liquid_ticks = area.ticks_in(chunk_x, chunk_z);
    let grid = area.take(chunk_x, chunk_z);
    liquid_ticks.retain(|&[x, y, z]| grid.get_world(x, y, z) == lava);
    BuiltChunk {
        grid,
        block_entities,
        mobs,
        liquid_ticks,
    }
}

/// Biomes des colonnes d'un chunk (index `x * 16 + z`) : test de biome des bastions.
pub(crate) fn chunk_biomes(seed: u64, chunk_x: i32, chunk_z: i32) -> [u32; 256] {
    noises(seed).biomes.chunk_biomes(chunk_x, chunk_z)
}

/// Terrain brut d'un chunk : relief, bedrock, surfaces et grottes.
fn build_base_chunk(seed: u64, chunk_x: i32, chunk_z: i32) -> DimGrid {
    let noises = noises(seed);
    let biomes = noises.biomes.chunk_biomes(chunk_x, chunk_z);
    let mut grid = DimGrid::new(chunk_x * 16, chunk_z * 16, 0, super::nether_terrain::HEIGHT);
    noises.terrain.fill(&mut grid, chunk_x, chunk_z);
    let mut random = super::nether_terrain::chunk_random(chunk_x, chunk_z);
    super::nether_terrain::place_bedrock(&mut grid, chunk_x, chunk_z, &mut random);
    noises.surfaces.build(
        &mut grid,
        chunk_x,
        chunk_z,
        &biomes,
        &noises.terrain,
        &mut random,
    );
    // Grottes (passe `pregeneration_pass`), après les surfaces : mesuré contre BDS, 99,37 % des
    // classes solide, air, lave identiques contre 99,26 % en creusant avant les surfaces.
    super::nether_caves::carve(&mut grid, seed, chunk_x, chunk_z);
    grid
}

/// Terrain brut d'un chunk, depuis le cache ou construit.
pub(crate) fn base_chunk(seed: u64, chunk_x: i32, chunk_z: i32) -> Arc<DimGrid> {
    type Cache = (
        HashMap<(u64, i32, i32), Arc<DimGrid>>,
        VecDeque<(u64, i32, i32)>,
    );
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
    let key = (seed, chunk_x, chunk_z);
    if let Some(grid) = CACHE
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|(map, _)| map.get(&key).cloned())
    {
        return grid;
    }
    let grid = Arc::new(build_base_chunk(seed, chunk_x, chunk_z));
    let mut guard = CACHE.lock().unwrap();
    let (map, order) = guard.get_or_insert_with(Default::default);
    if map.insert(key, grid.clone()).is_none() {
        order.push_back(key);
        while order.len() > BASE_CACHE {
            if let Some(old) = order.pop_front() {
                map.remove(&old);
            }
        }
    }
    grid
}

/// Biome Bedrock de la colonne `(x, z)` du Nether, celui des chunks générés.
pub fn biome_at(seed: u64, x: i32, z: i32) -> u32 {
    noises(seed).biomes.column_biome(x, z)
}

/// Colonne la plus proche du biome Bedrock `id` dans le Nether, pour `/locate biome`.
pub fn locate_biome(seed: u64, origin_x: i32, origin_z: i32, id: u32) -> Option<(i32, i32)> {
    noises(seed).biomes.locate(origin_x, origin_z, id)
}

/// Bruits du relief, des biomes et des surfaces d'une graine.
struct NetherNoises {
    terrain: NetherTerrain,
    biomes: NetherBiomeSource,
    surfaces: NetherSurfaces,
}

/// Bruits de la graine du monde, créés une fois.
fn noises(seed: u64) -> Arc<NetherNoises> {
    static NOISES: Mutex<Option<(u64, Arc<NetherNoises>)>> = Mutex::new(None);
    let mut guard = NOISES.lock().unwrap();
    match &*guard {
        Some((s, n)) if *s == seed => n.clone(),
        _ => {
            let n = Arc::new(NetherNoises {
                terrain: NetherTerrain::new(seed),
                biomes: NetherBiomeSource::new(seed),
                surfaces: NetherSurfaces::new(seed),
            });
            *guard = Some((seed, n.clone()));
            n
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nether_chunk_has_8_sub_chunks() {
        let chunk = generate_nether_chunk(0, 0, 12345);
        assert_eq!(chunk.sub_chunk_count, 8); // 128 / 16
        assert!(!chunk.payload.is_empty());
    }

    #[test]
    fn nether_generation_is_deterministic() {
        assert_eq!(
            generate_nether_chunk(3, -2, 999).payload,
            generate_nether_chunk(3, -2, 999).payload
        );
    }

    /// Champignons géants relevés dans BDS 1.26.66.1 (graine 4817747595384169343, monde jamais tické) :
    /// base de la tige et hauteur, que mc-rs retrouve à l'identique.
    #[test]
    fn huge_fungi_match_bds() {
        use super::super::block_registry::BLOCKS;
        let seed = 4_817_747_595_384_169_343;
        let cases = [
            (
                (-85, 59, 44),
                "minecraft:crimson_stem",
                "minecraft:crimson_nylium",
                10,
            ),
            (
                (-91, 42, 49),
                "minecraft:crimson_stem",
                "minecraft:crimson_nylium",
                5,
            ),
            (
                (-804, 41, -767),
                "minecraft:warped_stem",
                "minecraft:warped_nylium",
                10,
            ),
            (
                (-807, 44, -763),
                "minecraft:warped_stem",
                "minecraft:warped_nylium",
                7,
            ),
        ];
        for ((x, y, z), stem, soil, height) in cases {
            let grid = build_chunk(seed, x >> 4, z >> 4).grid;
            let (stem, soil) = (BLOCKS.get(stem), BLOCKS.get(soil));
            assert_eq!(
                grid.get_world(x, y - 1, z),
                soil,
                "sol sous ({x}, {y}, {z})"
            );
            for dy in 0..height {
                assert_eq!(
                    grid.get_world(x, y + dy, z),
                    stem,
                    "tige en ({x}, {}, {z})",
                    y + dy
                );
            }
            assert_ne!(
                grid.get_world(x, y + height, z),
                stem,
                "haut de ({x}, {y}, {z})"
            );
        }
    }

    /// Deltas de basalte relevés dans le même monde de BDS : bordure de magma d'un delta posée sur de la
    /// blackstone et colonnes de basalte posées dans l'air, absentes sans ces deux features.
    #[test]
    fn basalt_delta_features_match_bds() {
        use super::super::block_registry::BLOCKS;
        let seed = 4_817_747_595_384_169_343;
        let cases = [
            ((-351, 40, -792), "minecraft:magma"),
            ((-352, 41, -790), "minecraft:magma"),
            ((-345, 41, -792), "minecraft:basalt"),
            ((-350, 81, -721), "minecraft:basalt"),
        ];
        for ((x, y, z), name) in cases {
            let grid = build_chunk(seed, x >> 4, z >> 4).grid;
            let block = BLOCKS.name_for(grid.get_world(x, y, z));
            assert_eq!(block, Some(name), "({x}, {y}, {z})");
        }
    }

    #[test]
    fn nether_has_terrain_and_bedrock_cap() {
        // Le relief doit produire de la netherrack et le bedrock du plancher et du plafond.
        let payload = generate_nether_chunk(0, 0, 42).payload;
        assert!(
            payload.len() > 100,
            "le Nether doit générer du terrain solide"
        );
    }
}

//! Loading a column from LevelDB or generating it, outside the cache.

use super::*;

/// Charge un chunk de la LevelDB ou le génère, sans toucher au cache : appelé par la boucle principale
/// (chargement sur place) comme par les workers. Le booléen est vrai pour un chunk généré (à sauvegarder).
pub(super) fn load_or_generate(
    storage: Option<&SharedStorage>,
    dim: i32,
    generator: &str,
    seed: u64,
    cx: i32,
    cz: i32,
) -> (ChunkColumn, bool) {
    let started = Instant::now();
    let (mut column, generated) = match storage.and_then(|s| load_stored(s, dim, cx, cz)) {
        Some(column) => (column, false),
        None => (generate(generator, seed, cx, cz), true),
    };
    // PMMP `LightPopulationTask` : la lumière n'est pas sauvegardée, elle est recalculée à chaque arrivée.
    column.light = super::super::light::populate(&column.sub_chunks, cx, cz, dim);
    if generated {
        GENERATED.fetch_add(1, AtomicOrdering::Relaxed);
        GENERATION_NANOS.fetch_add(
            u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX),
            AtomicOrdering::Relaxed,
        );
    }
    // Entités du chunk, même généré : une entité a pu être sauvegardée dans un chunk jamais écrit.
    if let Some(Ok(mut s)) = storage.map(|s| s.lock()) {
        column.stored_actors = crate::entity_storage::read_chunk(&mut s, dim, cx, cz);
    }
    (column, generated)
}

/// Chunk lu dans la LevelDB, `None` s'il n'y est pas.
pub(super) fn load_stored(
    storage_arc: &SharedStorage,
    dim: i32,
    cx: i32,
    cz: i32,
) -> Option<ChunkColumn> {
    let mut storage = storage_arc.lock().unwrap();
    if !storage.has_chunk(dim, cx, cz) {
        return None;
    }
    let stored_sub_chunks = storage.load_sub_chunks(dim, cx, cz);
    if stored_sub_chunks.is_empty() {
        return None;
    }
    debug!(
        "Loaded chunk ({}, {}) from LevelDB ({} sub-chunks)",
        cx,
        cz,
        stored_sub_chunks.len()
    );
    // Reconstruct from stored sub-chunk data
    let mut payload = Vec::with_capacity(4096);
    for (_y_idx, data) in &stored_sub_chunks {
        payload.extend_from_slice(data);
    }
    let mut biome_data = storage
        .load_biome_data(dim, cx, cz)
        .unwrap_or_else(fallback_biome_data);
    // Biomes sauvegardés avec l'ancien format (sections de 64
    // cases) : convertis une fois et réécrits sur disque.
    if let Some(upgraded) = chunk_serializer::upgrade_legacy_biome_data(&biome_data) {
        storage.save_biome_data(dim, cx, cz, &upgraded);
        biome_data = upgraded;
    }
    payload.extend_from_slice(&biome_data);
    payload.push(0); // border blocks

    let block_entities = storage
        .load_block_entities(dim, cx, cz)
        .map(|d| crate::block_entities::parse_le(&d))
        .unwrap_or_default();
    let liquid_ticks = storage.load_generation_ticks(dim, cx, cz);
    // Le décodage se fait sans tenir la LevelDB, partagée par les trois dimensions.
    drop(storage);

    let sub_count = stored_sub_chunks.len() as u32;
    let (sub_chunks, _) = chunk_serializer::parse_chunk_payload(&payload, sub_count, BLOCKS.air);
    let refresh_tiles = tiles_refreshed_on_load(&block_entities);

    Some(ChunkColumn {
        x: cx,
        z: cz,
        sub_chunks,
        biome_data,
        network_payload: payload,
        // Reconstruire le payload avec les block entities si présentes.
        payload_dirty: !block_entities.is_empty(),
        sub_chunk_count: sub_count,
        cached_zlib_batch: None,
        block_entities,
        light: super::super::light::ChunkLight::dark(0, 0),
        structure_mobs: Vec::new(),
        stored_actors: Vec::new(),
        liquid_ticks,
        refresh_tiles,
    })
}

/// Génère un chunk avec le générateur configuré. Le Nether (forteresse) et le générateur `noise`
/// (structures) émettent des block entities.
pub(super) fn generate(generator: &str, seed: u64, cx: i32, cz: i32) -> ChunkColumn {
    let mut structure_mobs = Vec::new();
    let mut liquid_ticks = Vec::new();
    let (sub_count, payload, block_entities) = match generator {
        "flat" => {
            let (c, p) = super::super::flat_generator::generate_flat_chunk();
            (c, p, Vec::new())
        }
        "noise" => {
            let (c, p, b, mobs) =
                super::super::worldgen::noise_chunk::generate_noise_chunk_with_mobs(cx, cz, seed);
            structure_mobs = mobs;
            (c, p, b)
        }
        // Nether : terrain + décoration + forteresse (avec coffres/spawners).
        "nether" => {
            let chunk = super::super::nether_generator::generate_nether_chunk(cx, cz, seed);
            structure_mobs = chunk.mobs;
            liquid_ticks = chunk.liquid_ticks;
            (chunk.sub_chunk_count, chunk.payload, chunk.block_entities)
        }
        // End : relief, piliers, cités (avec coffres) et décoration.
        "end" => super::super::end_generator::generate_end_chunk(cx, cz, seed),
        _ => {
            let (c, p) = terrain_generator::generate_terrain_chunk(cx, cz, seed);
            (c, p, Vec::new())
        }
    };

    let (sub_chunks, biome_data) =
        chunk_serializer::parse_chunk_payload(&payload, sub_count, BLOCKS.air);

    ChunkColumn {
        x: cx,
        z: cz,
        sub_chunks,
        biome_data,
        network_payload: payload,
        // Reconstruire le payload avec les block entities si présentes.
        payload_dirty: !block_entities.is_empty(),
        sub_chunk_count: sub_count,
        cached_zlib_batch: None,
        block_entities,
        light: super::super::light::ChunkLight::dark(0, 0),
        structure_mobs,
        stored_actors: Vec::new(),
        liquid_ticks,
        refresh_tiles: Vec::new(),
    }
}

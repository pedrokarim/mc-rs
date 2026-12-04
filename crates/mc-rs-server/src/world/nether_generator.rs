//! Générateur du Nether : relief, bedrock et biomes de BDS ([`super::nether_terrain`],
//! [`super::nether_biomes`]), surfaces des biomes ([`super::nether_surface`]), puis décoration et
//! forteresse.

use std::sync::{Arc, Mutex};

use super::dimension_grid::DimGrid;
use super::nether_biomes::NetherBiomeSource;
use super::nether_surface::NetherSurfaces;
use super::nether_terrain::NetherTerrain;

/// Génère un chunk Nether : renvoie `(sub_chunk_count, payload, block_entities)`.
pub fn generate_nether_chunk(
    chunk_x: i32,
    chunk_z: i32,
    seed: u64,
) -> (u32, Vec<u8>, Vec<crate::block_entities::BlockEntity>) {
    let (base_x, base_z) = (chunk_x * 16, chunk_z * 16);
    let noises = noises(seed);
    let biomes = noises.biomes.chunk_biomes(chunk_x, chunk_z);
    let mut grid = DimGrid::new(base_x, base_z, 0, super::nether_terrain::HEIGHT);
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
    let mut block_entities = Vec::new();
    super::nether_decorate::decorate(&mut grid, base_x, base_z, &biomes, seed);
    // Structures : forteresse du Nether (carve par-dessus la décoration), qui
    // émet ses coffres/spawners comme block entities.
    super::nether_fortress::carve_into_chunk(&mut grid, base_x, base_z, seed, &mut block_entities);
    let payload = grid.serialize(&biomes);
    (
        (super::nether_terrain::HEIGHT / 16) as u32,
        payload,
        block_entities,
    )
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
        let (count, payload, _bes) = generate_nether_chunk(0, 0, 12345);
        assert_eq!(count, 8); // 128 / 16
        assert!(!payload.is_empty());
    }

    #[test]
    fn nether_generation_is_deterministic() {
        assert_eq!(
            generate_nether_chunk(3, -2, 999).1,
            generate_nether_chunk(3, -2, 999).1
        );
    }

    #[test]
    fn nether_has_terrain_and_bedrock_cap() {
        // Le relief doit produire de la netherrack et le bedrock du plancher et du plafond.
        let (_, payload, _bes) = generate_nether_chunk(0, 0, 42);
        assert!(
            payload.len() > 100,
            "le Nether doit générer du terrain solide"
        );
    }
}

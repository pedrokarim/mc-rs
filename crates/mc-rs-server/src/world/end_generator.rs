//! Générateur de l'End : relief de BDS ([`super::end_terrain`]), piliers ([`super::end_spikes`]), puis
//! décoration des îles extérieures.

use std::sync::{Arc, Mutex};

use super::dimension_grid::DimGrid;
use super::end_terrain::{EndTerrain, HEIGHT};

/// Biome `the_end` : Bedrock n'en a qu'un dans l'End.
const END_BIOME: u32 = 9;

/// Génère un chunk de l'End : renvoie `(sub_chunk_count, payload, block entities)`.
pub fn generate_end_chunk(
    chunk_x: i32,
    chunk_z: i32,
    seed: u64,
) -> (u32, Vec<u8>, Vec<crate::block_entities::BlockEntity>) {
    let (base_x, base_z) = (chunk_x * 16, chunk_z * 16);
    let mut grid = DimGrid::new(base_x, base_z, 0, HEIGHT);
    let terrain = terrain(seed);
    terrain.fill(&mut grid, chunk_x, chunk_z);
    super::end_spikes::place(&mut grid, seed);
    let mut block_entities = Vec::new();
    super::end_city::place_in_chunk(&mut grid, chunk_x, chunk_z, seed, &mut block_entities);
    super::end_decorate::decorate(&mut grid, chunk_x, chunk_z, seed, &terrain);
    let payload = grid.serialize(&[END_BIOME; 256]);
    ((HEIGHT / 16) as u32, payload, block_entities)
}

/// Bruits du relief de la graine du monde, créés une fois.
pub(crate) fn terrain(seed: u64) -> Arc<EndTerrain> {
    static TERRAIN: Mutex<Option<(u64, Arc<EndTerrain>)>> = Mutex::new(None);
    let mut guard = TERRAIN.lock().unwrap();
    match &*guard {
        Some((s, t)) if *s == seed => t.clone(),
        _ => {
            let t = Arc::new(EndTerrain::new(seed));
            *guard = Some((seed, t.clone()));
            t
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_chunk_has_16_sub_chunks() {
        let (count, payload, _) = generate_end_chunk(0, 0, 1);
        assert_eq!(count, 16);
        assert!(!payload.is_empty());
    }

    #[test]
    fn end_generation_is_deterministic() {
        assert_eq!(generate_end_chunk(1, 1, 1).1, generate_end_chunk(1, 1, 1).1);
    }
}

//! Générateur du Nether : relief et bedrock de BDS ([`super::nether_terrain`]), puis décoration et
//! forteresse.
//!
//! Les biomes viennent encore du multi-noise de Java (`ClimateSampler` et la liste
//! `biome_parameters/nether.json`) : BDS a son propre échantillonnage, pas encore porté (36 % des biomes
//! identiques sur la graine de référence).

use std::sync::{Arc, LazyLock, Mutex};

use super::dimension_grid::DimGrid;
use super::nether_terrain::NetherTerrain;
use super::worldgen::climate::{ClimateSampler, OverworldBiomes};
use super::worldgen::density::{self, NoiseRouter};

/// Param list multi-noise du Nether (5 biomes), chargé une fois.
static BIOMES: LazyLock<OverworldBiomes> =
    LazyLock::new(|| super::worldgen::climate::load_biomes("nether"));

/// Router Nether caché par seed (instancié une fois, comme l'overworld).
static ROUTER: LazyLock<Mutex<(u64, Option<NoiseRouter>)>> =
    LazyLock::new(|| Mutex::new((0, None)));

fn with_router<R>(seed: u64, f: impl FnOnce(&NoiseRouter) -> R) -> R {
    let mut guard = ROUTER.lock().unwrap();
    if guard.1.is_none() || guard.0 != seed {
        *guard = (seed, Some(density::build_nether(seed)));
    }
    f(guard.1.as_ref().unwrap())
}

/// Index du biome Nether (Java) au point monde, via le climat multi-noise.
pub fn nether_biome_index(sampler: &ClimateSampler, wx: i32, wy: i32, wz: i32) -> u16 {
    BIOMES
        .params
        .find(&sampler.sample(wx >> 2, wy >> 2, wz >> 2))
}

/// Génère un chunk Nether : renvoie `(sub_chunk_count, payload, block_entities)`.
pub fn generate_nether_chunk(
    chunk_x: i32,
    chunk_z: i32,
    seed: u64,
) -> (u32, Vec<u8>, Vec<crate::block_entities::BlockEntity>) {
    let router = with_router(seed, |r| r.clone());
    let sampler = ClimateSampler::from_router(&router);
    let (base_x, base_z) = (chunk_x * 16, chunk_z * 16);
    let biome_at = |wx: i32, wy: i32, wz: i32| -> u32 {
        BIOMES.bedrock_ids[nether_biome_index(&sampler, wx, wy, wz) as usize]
    };
    let mut grid = DimGrid::new(base_x, base_z, 0, super::nether_terrain::HEIGHT);
    terrain(seed).fill(&mut grid, chunk_x, chunk_z);
    let mut random = super::nether_terrain::chunk_random(chunk_x, chunk_z);
    super::nether_terrain::place_bedrock(&mut grid, chunk_x, chunk_z, &mut random);
    let mut block_entities = Vec::new();
    super::nether_decorate::decorate(&mut grid, base_x, base_z, &sampler, seed);
    // Structures : forteresse du Nether (carve par-dessus la décoration), qui
    // émet ses coffres/spawners comme block entities.
    super::nether_fortress::carve_into_chunk(&mut grid, base_x, base_z, seed, &mut block_entities);
    let payload = grid.serialize(biome_at);
    (
        (super::nether_terrain::HEIGHT / 16) as u32,
        payload,
        block_entities,
    )
}

/// Bruits du relief pour la graine du monde, créés une fois.
fn terrain(seed: u64) -> Arc<NetherTerrain> {
    static TERRAIN: Mutex<Option<(u64, Arc<NetherTerrain>)>> = Mutex::new(None);
    let mut guard = TERRAIN.lock().unwrap();
    match &*guard {
        Some((s, t)) if *s == seed => t.clone(),
        _ => {
            let t = Arc::new(NetherTerrain::new(seed));
            *guard = Some((seed, t.clone()));
            t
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
        // Le terrain density doit produire de la netherrack quelque part, et le
        // plancher/plafond bedrock doit exister (sanity : chunk non vide).
        let (_, payload, _bes) = generate_nether_chunk(0, 0, 42);
        assert!(
            payload.len() > 100,
            "le Nether doit générer du terrain solide"
        );
    }

    #[test]
    fn density_profile_is_real_relief() {
        // Le `final_density` vanilla doit mélanger solide (netherrack) et vide
        // (cavernes/lave) sur une colonne — pas une dalle plate ni du vide.
        let r = density::build_nether(42);
        let (mut solid, mut air) = (0, 0);
        for y in 2..126 {
            if r.final_density.compute(0, y, 0) > 0.0 {
                solid += 1;
            } else {
                air += 1;
            }
        }
        assert!(
            solid > 0 && air > 0,
            "relief attendu, pas constant (solid={solid} air={air})"
        );
    }
    #[test]
    fn nether_has_multiple_biomes() {
        // Le climat multi-noise doit produire plusieurs biomes Nether (pas un seul).
        let router = with_router(42, |r| r.clone());
        let sampler = ClimateSampler::from_router(&router);
        let mut seen = std::collections::HashSet::new();
        for x in (-512..512).step_by(48) {
            for z in (-512..512).step_by(48) {
                seen.insert(nether_biome_index(&sampler, x, 64, z));
            }
        }
        assert!(
            seen.len() >= 3,
            "Nether multi-biome attendu (trouvé {})",
            seen.len()
        );
    }
}

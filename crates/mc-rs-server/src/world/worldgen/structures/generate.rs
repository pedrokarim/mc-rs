//! Passe des structures d'un chunk : chaque structure dont l'emprise peut toucher le chunk est rejouée
//! depuis le chunk qui la construit chez BDS, et seule la part du chunk est écrite.

use super::canvas::Canvas;
use super::placement::GridStructure;
use super::{biome_ok, shipwreck};
use crate::block_entities::BlockEntity;
use crate::world::worldgen::bedrock_random::ChunkSeeds;
use crate::world::worldgen::noise_chunk::BiomeProbe;

/// Chunks candidats de `kind` à `reach` chunks au plus du chunk `(cx, cz)`, acceptés par le test de biome.
fn starts_near(
    probe: &BiomeProbe,
    seed: u64,
    kind: GridStructure,
    cx: i32,
    cz: i32,
    reach: i32,
) -> Vec<(i32, i32)> {
    let spread = kind.spread();
    let mut out = Vec::new();
    for rx in spread.region_of(cx - reach)..=spread.region_of(cx + reach) {
        for rz in spread.region_of(cz - reach)..=spread.region_of(cz + reach) {
            let (sx, sz) = spread.candidate(seed, rx, rz);
            if (sx - cx).abs() <= reach && (sz - cz).abs() <= reach && biome_ok(probe, kind, sx, sz)
            {
                out.push((sx, sz));
            }
        }
    }
    out
}

/// Pose dans `grid` (grille pleine hauteur du chunk `(cx, cz)`) les structures qui le touchent ; rend
/// leurs block entities.
pub(crate) fn place_structures(grid: &mut [u32], seed: u64, cx: i32, cz: i32) -> Vec<BlockEntity> {
    let probe = BiomeProbe::new(seed);
    let seeds = ChunkSeeds::new(seed);
    let mut canvas = Canvas::new(grid, seed, cx, cz);
    for (sx, sz) in starts_near(
        &probe,
        seed,
        GridStructure::Shipwreck,
        cx,
        cz,
        shipwreck::REACH,
    ) {
        shipwreck::build(&mut canvas, &probe, &seeds, sx, sz);
    }
    canvas.finish_shapes();
    canvas.block_entities
}

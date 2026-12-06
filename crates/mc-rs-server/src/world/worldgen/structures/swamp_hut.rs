//! Cabane de sorcière (`SwamplandHut::postProcess` de BDS 1.26.52.3, Linux, 0x4e98530).
//!
//! Boîte de 7 × 7 × 9 au coin nord-ouest du chunk candidat, entièrement dans ce chunk : seul son
//! `postProcess` la pose. Hauteur : moyenne du sol de la boîte plus 1 (`updateAverageGroundHeight`).

use super::canvas::Canvas;
use super::piece::{block, stairs, Piece};
use crate::world::block_registry::BLOCKS;
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};

/// Chunks au plus entre le chunk d'origine et un bloc de la cabane.
pub(super) const REACH: i32 = 0;

/// Pose la part de la cabane dont l'origine est le chunk `(cx, cz)` qui tombe dans le chunk du `canvas`.
pub(super) fn build(canvas: &mut Canvas, seeds: &ChunkSeeds, cx: i32, cz: i32) {
    let mut p = Piece::new(cx, cz, 7, 7, 9);
    let (ccx, ccz) = (canvas.chunk_x, canvas.chunk_z);
    if !p.touches(ccx, ccz) || !p.settle_average(canvas, ccx, ccz, 1) {
        return;
    }
    let mut rng = BedrockRandom::new(seeds.at(ccx, ccz));
    let air = BLOCKS.air;
    let planks = BLOCKS.get("minecraft:spruce_planks");
    let log = BLOCKS.get("minecraft:oak_log");
    let fence = BLOCKS.get("minecraft:oak_fence");

    p.fill(canvas, (0, 2, 0), (6, 3, 8), air, air, true);
    for (a, b) in [
        ((1, 1, 1), (5, 1, 7)),
        ((1, 5, 2), (5, 5, 7)),
        ((2, 1, 0), (4, 1, 0)),
        ((2, 2, 2), (3, 4, 2)),
        ((1, 2, 3), (1, 4, 6)),
        ((5, 2, 3), (5, 4, 6)),
        ((2, 2, 7), (4, 4, 7)),
    ] {
        p.fill(canvas, a, b, planks, planks, false);
    }
    for (x, z) in [(1, 2), (5, 2), (1, 7), (5, 7)] {
        p.fill(canvas, (x, 0, z), (x, 4, z), log, log, false);
    }
    p.place(canvas, fence, 2, 3, 2);
    p.place(canvas, fence, 3, 3, 7);
    p.place(canvas, air, 1, 3, 4);
    p.place(canvas, air, 5, 3, 4);
    p.place(canvas, air, 5, 3, 5);
    // shortcut: le champignon rouge du pot (block entity `FlowerPot` de BDS) n'est pas posé, mc-rs n'ayant
    // pas de contenu de pot dans ses block entities, à reprendre quand `BlockEntity` portera la plante.
    p.place(canvas, BLOCKS.get("minecraft:flower_pot"), 1, 3, 5);
    p.place(canvas, planks, 4, 4, 2);
    p.place(canvas, BLOCKS.get("minecraft:crafting_table"), 3, 2, 6);

    let cauldron = BLOCKS.get("minecraft:cauldron");
    if p.in_chunk(canvas, 4, 2, 6) && p.get(canvas, 4, 2, 6) != cauldron {
        let level = rng.next_int(3) * 2 + 2;
        p.place(
            canvas,
            block(&format!("cauldron[fill_level={level}]")),
            4,
            2,
            6,
        );
        // shortcut: la potion tirée pour le chaudron (`nextInt(100)`, sept potions) n'est pas gardée, mc-rs
        // n'ayant pas de block entity de chaudron qui la porte ; le tirage est fait pour garder la suite du
        // générateur, à reprendre avec les potions de chaudron.
        rng.next_int(100);
    }
    p.place(canvas, fence, 1, 2, 1);
    p.place(canvas, fence, 5, 2, 1);

    let spruce = "minecraft:spruce_stairs";
    for (a, b, data) in [
        ((0, 5, 1), (6, 5, 1), 3),
        ((0, 5, 2), (0, 5, 7), 0),
        ((6, 5, 2), (6, 5, 7), 1),
        ((0, 5, 8), (6, 5, 8), 2),
    ] {
        let s = stairs(spruce, data);
        p.fill(canvas, a, b, s, s, false);
    }
    for (x, z) in [(1, 2), (5, 2), (1, 7), (5, 7)] {
        p.fill_column_down(canvas, log, x, -1, z);
    }
    // Sorcière puis chat noir (`postProcessMobsAt`, 0x4f99650) au centre de la case (2, 2, 5) de la cabane.
    let (x, y, z) = p.world(2, 2, 5);
    let at = [x as f32 + 0.5, y as f32, z as f32 + 0.5];
    canvas.add_mob("minecraft:witch", None, at);
    canvas.add_mob("minecraft:cat", Some("minecraft:spawn_midnight_cat"), at);
}

#[cfg(test)]
mod tests {
    use crate::world::block_state_lookup;

    #[test]
    fn hut_blocks_exist() {
        for level in [2, 4, 6] {
            assert!(
                block_state_lookup::resolve(&format!("cauldron[fill_level={level}]")).is_some()
            );
        }
        for name in [
            "minecraft:spruce_planks",
            "minecraft:oak_log",
            "minecraft:oak_fence",
            "minecraft:flower_pot",
            "minecraft:crafting_table",
            "minecraft:cauldron",
        ] {
            assert!(block_state_lookup::resolve(name).is_some(), "{name}");
        }
        for data in 0..4 {
            assert!(block_state_lookup::resolve(&format!(
                "minecraft:spruce_stairs[weirdo_direction={data}]"
            ))
            .is_some());
        }
    }
}

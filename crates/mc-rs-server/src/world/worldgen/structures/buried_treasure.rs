//! Trésors enfouis (`BuriedTreasurePiece::postProcess` de BDS 1.26.52.3, Linux, 0x4e3fa50).
//!
//! Un coffre au centre du chunk candidat (`x = 16·cx + 8`, `z = 16·cz + 8`), posé par le `postProcess` de ce
//! chunk : hauteur du fond de la colonne (au-dessus du plus haut bloc plein) moins `4 + nextInt(2)`, puis
//! descente jusqu'à la première case dont le dessus et les quatre côtés sont pleins (au plus bas y = 5), puis
//! jusqu'à la case posée sur un bloc plein. Le coffre reçoit la table `buriedtreasure` avec une graine `nextInt()`.

use super::canvas::Canvas;
use super::place::fill_loot;
use crate::block::physics;
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::block_registry::BLOCKS;
use crate::world::block_state_lookup;
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};

/// Plus bas niveau testé (la descente s'arrête dès que `y < 6`).
const MIN_LEVEL: i32 = 6;

/// Bloc plein pour la descente : ni air ni liquide, avec une boîte de collision (sable et gravier compris).
/// shortcut: le test de BDS (matériau non liquide, solide, drapeau `0x40000` du bloc) est rendu par « a une
/// collision », à reprendre si un trésor relevé sur BDS s'arrête contre un bloc sans collision.
fn solid(canvas: &Canvas, x: i32, y: i32, z: i32) -> bool {
    canvas
        .get(x, y, z)
        .is_some_and(|id| id != BLOCKS.water && id != BLOCKS.lava && physics::is_solid(id))
}

/// Hauteur rendue par la `BlockSource` (vtable + 0x168) : la case au-dessus du plus haut bloc plein, donc le
/// fond sous la mer (14 trésors de BDS sur 14 retrouvés avec cette définition).
fn floor_height(canvas: &Canvas, x: i32, z: i32) -> i32 {
    let mut y = super::super::noise_chunk::MAX_Y - 1;
    while y >= super::super::noise_chunk::MIN_Y {
        if solid(canvas, x, y, z) {
            return y + 1;
        }
        y -= 1;
    }
    super::super::noise_chunk::MIN_Y
}

/// Pose le trésor du chunk candidat `(cx, cz)` s'il est dans le chunk du `canvas`.
pub(super) fn build(canvas: &mut Canvas, seeds: &ChunkSeeds, cx: i32, cz: i32) {
    let (x, z) = (cx * 16 + 8, cz * 16 + 8);
    if !canvas.contains(x, z) {
        return;
    }
    let mut rng = BedrockRandom::new(seeds.at(cx, cz));
    let mut y = floor_height(canvas, x, z) - 4 - rng.next_int(2);
    loop {
        let buried = solid(canvas, x, y + 1, z)
            && solid(canvas, x, y, z - 1)
            && solid(canvas, x + 1, y, z)
            && solid(canvas, x, y, z + 1)
            && solid(canvas, x - 1, y, z);
        if buried || y < MIN_LEVEL {
            break;
        }
        y -= 1;
    }
    while !solid(canvas, x, y - 1, z) && y >= MIN_LEVEL {
        y -= 1;
    }
    let chest = BLOCKS.get("minecraft:chest");
    let chest =
        block_state_lookup::with_states(chest, &[("minecraft:cardinal_direction", "north")])
            .unwrap_or(chest);
    canvas.set(x, y, z, chest);
    let seed = rng.next_int_unbounded() as u32;
    let mut be = BlockEntity::new(BlockEntityKind::Chest, [x, y, z]);
    fill_loot(&mut be, "minecraft:buriedtreasure", seed);
    canvas.add_block_entity(be);
}

#[cfg(test)]
mod tests {
    use super::super::placement::GridStructure;
    use crate::world::chunk_cache::ChunkCache;

    /// Le coffre d'un trésor généré est un conteneur du jeu : `container::open` lit son butin dans la block
    /// entity enregistrée avec le chunk.
    #[test]
    fn generated_chest_is_a_container() {
        let seed = 4_817_747_595_384_169_343u64;
        let (x, z) =
            super::super::locate(seed, GridStructure::BuriedTreasure, 0, 0).expect("trésor");
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("mc-rs-treasure-{unique}"));
        let mut cache = ChunkCache::new(&dir, seed, "noise");
        let y = (-64..320)
            .find(|&y| crate::block::state::name(cache.get_block(x, y, z)) == "minecraft:chest")
            .expect("coffre au centre du chunk");
        let mut w = crate::block::world::BlockWorld::new(&mut cache);
        let items = crate::block::container::inventory_mut(&mut w, [x, y, z])
            .expect("conteneur")
            .to_vec();
        assert!(items.iter().any(|i| !i.is_air()), "coffre vide");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

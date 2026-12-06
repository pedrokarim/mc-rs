//! Igloos (`Igloo::postProcess` de BDS 1.26.52.3, Linux, 0x4e9a2c0).
//!
//! Le temple d'un chunk candidat est un igloo dans les biomes enneigés. L'igloo est posé en entier pendant le
//! `postProcess` de son chunk d'origine, avec le générateur de ce chunk : rotation `r(4)` autour du coin
//! nord-ouest du chunk, au niveau du plus haut bloc solide de ce coin. Un tirage `nextDouble() >= 0,5` donne
//! le sous-sol : dôme à trappe, `r(8) + 4` tronçons d'échelle de 3 blocs, puis la salle du bas, raccordés par
//! `calculateConnectedPosition` (position tournée de la jonction dans le gabarit posé, moins celle de la
//! jonction dans le gabarit suivant). Le coffre de la salle reçoit la table `igloo_chest`.

use super::canvas::Canvas;
use super::place::{fill_loot, place_template, Placement};
use super::template::{self, Rotation};
use crate::world::block_registry::BLOCKS;
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};

/// Chunks au plus entre le chunk d'origine et un bloc de l'igloo (dôme de 8 blocs tourné autour du coin).
pub(super) const REACH: i32 = 1;

/// `T(a) - T(b)` : décalage entre deux gabarits raccordés (`calculateConnectedPosition`).
fn connected(rot: Rotation, a: (i32, i32, i32), b: (i32, i32, i32)) -> (i32, i32, i32) {
    let (ax, az) = rot.apply(a.0, a.2);
    let (bx, bz) = rot.apply(b.0, b.2);
    (ax - bx, a.1 - b.1, az - bz)
}

/// Pose dans le `canvas` la part de l'igloo dont l'origine est le chunk `(cx, cz)`.
pub(super) fn build(canvas: &mut Canvas, seeds: &ChunkSeeds, cx: i32, cz: i32) {
    let (x0, z0) = (cx * 16, cz * 16);
    let pos = (x0, canvas.above_top_solid(x0, z0) - 1, z0);
    let mut rng = BedrockRandom::new(seeds.at(cx, cz));
    let rot = Rotation::from_quarters(rng.next_int(4) as usize);
    let placement = Placement {
        rotation: rot,
        ignore_air: false,
        wood: None,
    };
    if rng.next_double() < 0.5 {
        if let Some(top) = template::get("igloo/igloo_top_no_trapdoor") {
            place_template(canvas, &top, pos, &placement, &mut rng);
        }
        return;
    }
    let (Some(top), Some(middle), Some(bottom)) = (
        template::get("igloo/igloo_top_trapdoor"),
        template::get("igloo/igloo_middle"),
        template::get("igloo/igloo_bottom"),
    ) else {
        return;
    };
    place_template(canvas, &top, pos, &placement, &mut rng);
    let shafts = rng.next_int(8) + 4;
    for i in 0..shafts {
        let d = connected(rot, (3, -1 - 3 * i, 5), (1, 2, 1));
        let at = (pos.0 + d.0, pos.1 + d.1, pos.2 + d.2);
        place_template(canvas, &middle, at, &placement, &mut rng);
    }
    let d = connected(rot, (3, -3 * shafts - 1, 5), (3, 5, 7));
    let at = (pos.0 + d.0, pos.1 + d.1, pos.2 + d.2);
    let markers = place_template(canvas, &bottom, at, &placement, &mut rng);
    // Villageois et zombie-villageois des blocs de données : BDS garde leur position (0x4f9a2c0) et les fait
    // apparaître au centre de la case (`postProcessMobsAt`, 0x4f99b90).
    for m in markers {
        let (mx, my, mz) = m.pos;
        match m.metadata.as_str() {
            "chest" => {
                canvas.set(mx, my, mz, BLOCKS.air);
                let seed = rng.next_int_unbounded() as u32;
                if let Some(be) = canvas
                    .block_entities
                    .iter_mut()
                    .find(|b| b.position == [mx, my - 1, mz])
                {
                    fill_loot(be, "minecraft:igloo_chest", seed);
                }
            }
            "Villager" | "Zombie Villager" => {
                canvas.set(mx, my, mz, BLOCKS.air);
                // Types 0x100030f et 0x30b2c de BDS : l'ancien villageois et l'ancien zombie-villageois, que
                // mc-rs crée sous leur forme `_v2` (`MobKind::parse`).
                let identifier = if m.metadata == "Villager" {
                    "minecraft:villager"
                } else {
                    "minecraft:zombie_villager"
                };
                let at = [mx as f32 + 0.5, my as f32, mz as f32 + 0.5];
                canvas.add_mob(identifier, None, at);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_exist() {
        for name in ["top_trapdoor", "top_no_trapdoor", "middle", "bottom"] {
            assert!(
                template::get(&format!("igloo/igloo_{name}")).is_some(),
                "{name}"
            );
        }
    }

    #[test]
    fn connected_position_follows_rotation() {
        assert_eq!(connected(Rotation::None, (3, -1, 5), (1, 2, 1)), (2, -3, 4));
        assert_eq!(
            connected(Rotation::Clockwise90, (3, -1, 5), (1, 2, 1)),
            (-4, -3, 2)
        );
    }
}

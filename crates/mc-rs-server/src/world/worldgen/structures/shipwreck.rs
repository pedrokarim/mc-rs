//! Épaves (`ShipwreckFeature`, `ShipwreckStart`, `ShipwreckPiece` de BDS 1.26.52.3, Linux, fonctions
//! 0x4e9d4a0 et 0x4e9d850).
//!
//! L'épave est posée en entier pendant le `postProcess` du chunk qui contient son origine (coin nord-ouest
//! du chunk candidat), avec le générateur de ce chunk ([`ChunkSeeds`]) : rotation `r(4)`, gabarit `r(20)`
//! (puis `r(14)` parmi les épaves sans coque retournée si elle est échouée), paire d'essences `r(9)`. Le
//! gabarit est tourné autour de son origine, décalée de 15 blocs selon la rotation, et posé à la hauteur
//! moyenne du sol sous la moitié centrale de son emprise, moins 2 (moins 4 pour une coque retournée) ; une
//! épave échouée ne descend pas sous le niveau de la mer. Les blocs de données deviennent de l'eau (ou de
//! l'air) ; un coffre au trésor ou de ravitaillement disparaît une fois sur deux.

use super::canvas::{Canvas, BDS_SEA_LEVEL};
use super::place::{fill_loot, place_template, Placement};
use super::template::{self, Rotation};
use crate::world::block_registry::BLOCKS;
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};
use crate::world::worldgen::noise_chunk::BiomeProbe;

/// Gabarits, dans l'ordre de la table de BDS ; les 14 premiers servent aussi aux épaves échouées.
const TEMPLATES: [&str; 20] = [
    "swwithmast",
    "swwithmastdegraded",
    "swsidewaysfull",
    "swsidewaysfronthalf",
    "swsidewaysbackhalf",
    "swsidewaysfulldegraded",
    "swsidewaysfronthalfdegraded",
    "swsidewaysbackhalfdegraded",
    "swrightsideupfull",
    "swrightsideupfronthalf",
    "swrightsideupbackhalf",
    "swrightsideupfulldegraded",
    "swrightsideupfronthalfdegraded",
    "swrightsideupbackhalfdegraded",
    "swupsidedownfull",
    "swupsidedownfronthalf",
    "swupsidedownbackhalf",
    "swupsidedownfulldegraded",
    "swupsidedownfronthalfdegraded",
    "swupsidedownbackhalfdegraded",
];

/// Essences qui remplacent le chêne puis le chêne noir des gabarits (table de BDS, numéros de
/// `place::WOODS`).
const WOOD_PAIRS: [(usize, usize); 9] = [
    (0, 1),
    (3, 1),
    (5, 3),
    (5, 1),
    (1, 0),
    (1, 3),
    (1, 5),
    (0, 2),
    (1, 4),
];

/// Biomes où l'épave est échouée (plages de Bedrock 16 et 26 ; la rive de champignons, 15, n'existe plus).
const BEACHES: [&str; 2] = ["beach", "snowy_beach"];

/// Décalage de l'origine du gabarit selon la rotation.
const ROTATION_OFFSET: [(i32, i32); 4] = [(0, 0), (15, 0), (15, 15), (0, 15)];

/// Chunks au plus entre le chunk d'origine et une case de l'épave.
pub(super) const REACH: i32 = 3;

/// Pose dans le `canvas` la part de l'épave dont l'origine est le chunk `(cx, cz)`.
pub(super) fn build(canvas: &mut Canvas, probe: &BiomeProbe, seeds: &ChunkSeeds, cx: i32, cz: i32) {
    let (x0, z0) = (cx * 16, cz * 16);
    // Le départ lit le biome au centre du chunk, au niveau de la mer ; la pièce le relit à son coin, en
    // bas de sa boîte (niveau de la mer - 32 en pleine mer).
    let beached_start = BEACHES.contains(&probe.name(x0 + 8, BDS_SEA_LEVEL, z0 + 8));
    let piece_y = if beached_start {
        BDS_SEA_LEVEL
    } else {
        BDS_SEA_LEVEL - 32
    };
    let beached = BEACHES.contains(&probe.name(x0, piece_y, z0));

    let mut rng = BedrockRandom::new(seeds.at(cx, cz));
    let rot = rng.next_int(4) as usize;
    let mut index = rng.next_int(20) as usize;
    if beached {
        index = rng.next_int(14) as usize;
    }
    let wood = WOOD_PAIRS[rng.next_int(9) as usize];
    let Some(tpl) = template::get(&format!("shipwreck/{}", TEMPLATES[index])) else {
        return;
    };

    let (dx, dz) = ROTATION_OFFSET[rot];
    let (bx, bz) = (x0 + dx, z0 + dz);
    let (x_lo, x_hi, z_lo, z_hi) = central_footprint(tpl.size.0, tpl.size.2, rot);
    let (mut sum, mut count) = (0i64, 0i64);
    for x in bx + x_lo..=bx + x_hi {
        for z in bz + z_lo..=bz + z_hi {
            sum += canvas.above_top_solid(x, z) as i64;
            count += 1;
        }
    }
    let mut y = (sum / count.max(1)) as i32 + if index < 14 { -2 } else { -4 };
    if beached && y < BDS_SEA_LEVEL {
        y = BDS_SEA_LEVEL;
    }

    let placement = Placement {
        rotation: Rotation::from_quarters(rot),
        ignore_air: true,
        wood: Some(wood),
    };
    let markers = place_template(canvas, &tpl, (bx, y, bz), &placement, &mut rng);
    // Blocs de données dans l'ordre du gabarit : c'est l'ordre qui redonne, avec les tirages des coffres
    // posés, les coffres gardés et retirés des six épaves relevées sur BDS.
    for m in markers {
        let (mx, my, mz) = m.pos;
        let filler = if my < BDS_SEA_LEVEL {
            BLOCKS.water
        } else {
            BLOCKS.air
        };
        canvas.set(mx, my, mz, filler);
        let table = match m.metadata.as_str() {
            "mapChest" => "minecraft:shipwreck",
            "supplyChest" => "minecraft:shipwrecksupply",
            "treasureChest" => "minecraft:shipwrecktreasure",
            _ => continue,
        };
        if m.metadata != "mapChest" && rng.next_int(10) < 5 {
            canvas.set(mx, my - 1, mz, Canvas::air_or_water(my));
            continue;
        }
        let loot_seed = rng.next_int_unbounded() as u32;
        if let Some(be) = canvas
            .block_entities
            .iter_mut()
            .find(|b| b.position == [mx, my - 1, mz])
        {
            fill_loot(be, table, loot_seed);
        }
    }
}

/// Moitié centrale de l'emprise du gabarit une fois tourné (bornes relatives à son origine, incluses) :
/// cases où BDS lit la hauteur du sol. Divisions tronquées vers zéro, comme en C.
fn central_footprint(sx: i32, sz: i32, rot: usize) -> (i32, i32, i32, i32) {
    let (xa, xb, za, zb) = match rot {
        0 => (sx / 4, (3 * sx) / 4, sz / 4, (3 * sz) / 4),
        1 => ((-3 * sz) / 4, -(sz / 4), sx / 4, (3 * sx) / 4),
        2 => ((-3 * sx) / 4, -(sx / 4), (-3 * sz) / 4, -(sz / 4)),
        _ => (sz / 4, (3 * sz) / 4, (-3 * sx) / 4, -(sx / 4)),
    };
    (xa.min(xb), xa.max(xb), za.min(zb), za.max(zb))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_exists() {
        for name in TEMPLATES {
            assert!(
                template::get(&format!("shipwreck/{name}")).is_some(),
                "{name}"
            );
        }
    }

    #[test]
    fn central_footprint_follows_rotation() {
        assert_eq!(central_footprint(9, 28, 0), (2, 6, 7, 21));
        assert_eq!(central_footprint(9, 28, 1), (-21, -7, 2, 6));
        assert_eq!(central_footprint(9, 28, 2), (-6, -2, -21, -7));
        assert_eq!(central_footprint(9, 28, 3), (7, 21, -6, -2));
    }
}

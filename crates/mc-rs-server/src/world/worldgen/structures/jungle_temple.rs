//! Temple de la jungle (`JunglePyramidPiece::postProcess` de BDS 1.26.52.3, Linux, 0x4e905b0).
//!
//! Boîte de 12 × 10 × 15 au coin nord-ouest du chunk candidat, entièrement dans ce chunk : seul son
//! `postProcess` la pose. Hauteur : moyenne du sol de la boîte (`updateAverageGroundHeight`, décalage 0).
//! Les murs tirent pierre ou pierre moussue bloc par bloc (`nextFloat() < 0,4` : pierre) ; le sous-sol porte
//! deux pièges à fil (distributeurs de flèches) et le mécanisme à leviers et pistons du coffre caché.

use super::canvas::Canvas;
use super::piece::{block, stairs, Piece};
use crate::world::block_registry::BLOCKS;
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};

/// Chunks au plus entre le chunk d'origine et un bloc du temple.
pub(super) const REACH: i32 = 0;

const CHEST_TABLE: &str = "loot_tables/chests/jungle_temple.json";
const DISPENSER_TABLE: &str = "loot_tables/chests/dispenser_trap.json";

type Pos = (i32, i32, i32);

/// Pose la part du temple dont l'origine est le chunk `(cx, cz)` qui tombe dans le chunk du `canvas`.
pub(super) fn build(canvas: &mut Canvas, seeds: &ChunkSeeds, cx: i32, cz: i32) {
    let mut p = Piece::new(cx, cz, 12, 10, 15);
    let (ccx, ccz) = (canvas.chunk_x, canvas.chunk_z);
    if !p.touches(ccx, ccz) || !p.settle_average(canvas, ccx, ccz, 0) {
        return;
    }
    let mut rng = BedrockRandom::new(seeds.at(ccx, ccz));
    walls(canvas, &p, &mut rng);
    traps(canvas, &p, &mut rng);
}

/// Boîte de pierres tirées au hasard, sans `skip_air`.
fn mossy(canvas: &mut Canvas, p: &Piece, rng: &mut BedrockRandom, a: Pos, b: Pos) {
    p.fill_mossy(canvas, rng, a, b, false);
}

/// Vide l'air de la boîte `a`–`b` bloc par bloc.
fn clear(canvas: &mut Canvas, p: &Piece, (x0, y0, z0): Pos, (x1, y1, z1): Pos) {
    for y in y0..=y1 {
        for x in x0..=x1 {
            for z in z0..=z1 {
                p.place(canvas, BLOCKS.air, x, y, z);
            }
        }
    }
}

/// Corps du temple : socle, murs, étages, toit, escaliers et galerie du sous-sol.
fn walls(canvas: &mut Canvas, p: &Piece, rng: &mut BedrockRandom) {
    let air = BLOCKS.air;
    let st = |data| stairs("minecraft:stone_stairs", data);

    mossy(canvas, p, rng, (0, -4, 0), (11, 0, 14));
    for (a, b) in [
        ((2, 1, 2), (9, 2, 2)),
        ((2, 1, 12), (9, 2, 12)),
        ((2, 1, 3), (2, 2, 11)),
        ((9, 1, 3), (9, 2, 11)),
        ((1, 3, 1), (10, 6, 1)),
        ((1, 3, 13), (10, 6, 13)),
        ((1, 3, 2), (1, 6, 12)),
        ((10, 3, 2), (10, 6, 12)),
        ((2, 3, 2), (9, 3, 12)),
        ((2, 6, 2), (9, 6, 12)),
        ((3, 7, 3), (8, 7, 11)),
        ((4, 8, 4), (7, 8, 10)),
    ] {
        mossy(canvas, p, rng, a, b);
    }
    clear(canvas, p, (3, 1, 3), (8, 2, 11));
    clear(canvas, p, (4, 3, 6), (7, 3, 9));
    clear(canvas, p, (2, 4, 2), (9, 5, 12));
    clear(canvas, p, (4, 6, 5), (7, 6, 9));
    clear(canvas, p, (5, 7, 6), (6, 7, 8));
    for (x, y, z) in [
        (5, 1, 2),
        (6, 1, 2),
        (5, 2, 2),
        (6, 2, 2),
        (5, 2, 12),
        (6, 2, 12),
        (5, 5, 1),
        (6, 5, 1),
        (5, 5, 13),
        (6, 5, 13),
        (1, 5, 5),
        (10, 5, 5),
        (1, 5, 9),
        (10, 5, 9),
    ] {
        p.place(canvas, air, x, y, z);
    }
    for z in [0, 14] {
        for x in [2, 4, 7, 9] {
            mossy(canvas, p, rng, (x, 4, z), (x, 5, z));
        }
    }
    mossy(canvas, p, rng, (5, 6, 0), (6, 6, 0));
    for x in [0, 11] {
        for z in (2..=12).step_by(2) {
            mossy(canvas, p, rng, (x, 4, z), (x, 5, z));
        }
        mossy(canvas, p, rng, (x, 6, 5), (x, 6, 5));
        mossy(canvas, p, rng, (x, 6, 9), (x, 6, 9));
    }
    for (a, b) in [
        ((2, 7, 2), (2, 9, 2)),
        ((9, 7, 2), (9, 9, 2)),
        ((2, 7, 12), (2, 9, 12)),
        ((9, 7, 12), (9, 9, 12)),
        ((4, 9, 4), (4, 9, 4)),
        ((7, 9, 4), (7, 9, 4)),
        ((4, 9, 10), (4, 9, 10)),
        ((7, 9, 10), (7, 9, 10)),
        ((5, 9, 7), (6, 9, 7)),
    ] {
        mossy(canvas, p, rng, a, b);
    }
    for (x, y, z, data) in [
        (5, 9, 6, 3),
        (6, 9, 6, 3),
        (5, 9, 8, 2),
        (6, 9, 8, 2),
        (4, 0, 0, 3),
        (5, 0, 0, 3),
        (6, 0, 0, 3),
        (7, 0, 0, 3),
        (4, 1, 8, 3),
        (4, 2, 9, 3),
        (4, 3, 10, 3),
        (7, 1, 8, 3),
        (7, 2, 9, 3),
        (7, 3, 10, 3),
    ] {
        p.place(canvas, st(data), x, y, z);
    }
    for (a, b) in [
        ((4, 1, 9), (4, 1, 9)),
        ((7, 1, 9), (7, 1, 9)),
        ((4, 1, 10), (7, 2, 10)),
        ((5, 4, 5), (6, 4, 5)),
    ] {
        mossy(canvas, p, rng, a, b);
    }
    p.place(canvas, st(0), 4, 4, 5);
    p.place(canvas, st(1), 7, 4, 5);

    // Escalier vers le sous-sol.
    for k in 0..4 {
        p.place(canvas, st(2), 5, -k, 6 + k);
        p.place(canvas, st(2), 6, -k, 6 + k);
        for x in [5, 6] {
            for dz in 7..=9 {
                p.place(canvas, air, x, -k, dz + k);
            }
        }
    }
    clear(canvas, p, (1, -3, 12), (10, -1, 13));
    clear(canvas, p, (1, -3, 1), (3, -1, 13));
    clear(canvas, p, (1, -3, 1), (9, -1, 5));
    for z in (1..=13).step_by(2) {
        mossy(canvas, p, rng, (1, -3, z), (1, -2, z));
    }
    for z in (2..=12).step_by(2) {
        mossy(canvas, p, rng, (1, -1, z), (3, -1, z));
    }
    mossy(canvas, p, rng, (2, -2, 1), (5, -2, 1));
    mossy(canvas, p, rng, (7, -2, 1), (9, -2, 1));
    mossy(canvas, p, rng, (6, -3, 1), (6, -3, 1));
    mossy(canvas, p, rng, (6, -1, 1), (6, -1, 1));
}

/// Pièges à fil, distributeurs, coffres et mécanisme du coffre caché.
fn traps(canvas: &mut Canvas, p: &Piece, rng: &mut BedrockRandom) {
    let mossy_block = BLOCKS.get("minecraft:mossy_cobblestone");
    // Raccords des fils de redstone et des fils de déclenchement : BDS les déduit des voisins ; les valeurs
    // ci-dessous sont celles relevées sur les trois temples de BDS (identiques d'un temple à l'autre). Ordre
    // des raccords de redstone : nord, est, sud, ouest.
    let wire = |[n, e, s, w]: [&str; 4]| {
        block(&format!(
            "redstone_wire[redstone_north={n},redstone_east={e},redstone_south={s},redstone_west={w}]"
        ))
    };
    let ns = wire(["side", "none", "side", "none"]);
    let ew = wire(["none", "side", "none", "side"]);
    // Crochets : la table d'orientation de BDS laisse leur direction telle quelle ; ceux du premier piège
    // sont posés accrochés, ceux du second non (`attached_bit` relevé sur BDS).
    let hook = |dir: u8, attached: bool| {
        block(&format!(
            "tripwire_hook[direction={dir},attached_bit={}]",
            u8::from(attached)
        ))
    };
    let tripwire = |east_west: bool| {
        let (ew, ns) = (u8::from(east_west), u8::from(!east_west));
        block(&format!(
            "trip_wire[attached_bit=true,minecraft:connection_east={ew},minecraft:connection_west={ew},minecraft:connection_north={ns},minecraft:connection_south={ns}]"
        ))
    };
    // Valeur de `vine_direction_bits` relevée sur les temples de BDS (15 pour les trois lianes).
    let vine = block("vine[vine_direction_bits=15]");

    // Premier piège : fil est-ouest devant l'escalier, distributeur au nord-ouest.
    p.place(canvas, hook(3, true), 1, -3, 8);
    p.place(canvas, hook(1, true), 4, -3, 8);
    p.place(canvas, tripwire(true), 2, -3, 8);
    p.place(canvas, tripwire(true), 3, -3, 8);
    for z in (2..=7).rev() {
        p.place(canvas, ns, 5, -3, z);
    }
    p.place(canvas, wire(["none", "none", "side", "side"]), 5, -3, 1);
    p.place(canvas, ew, 4, -3, 1);
    p.place(canvas, mossy_block, 3, -3, 1);
    p.dispenser(canvas, rng, (3, -2, 1), 3, DISPENSER_TABLE);
    p.place(canvas, vine, 3, -2, 2);

    // Second piège : fil nord-sud, distributeur à l'est.
    p.place(canvas, hook(0, false), 7, -3, 1);
    p.place(canvas, hook(2, false), 7, -3, 5);
    for z in 2..=4 {
        p.place(canvas, tripwire(false), 7, -3, z);
    }
    p.place(canvas, ew, 8, -3, 6);
    p.place(canvas, wire(["side", "none", "none", "side"]), 9, -3, 6);
    p.place(canvas, wire(["up", "none", "side", "none"]), 9, -3, 5);
    p.place(canvas, mossy_block, 9, -3, 4);
    p.place(canvas, ns, 9, -2, 4);
    p.dispenser(canvas, rng, (9, -2, 3), 4, DISPENSER_TABLE);
    p.place(canvas, vine, 8, -1, 3);
    p.place(canvas, vine, 8, -2, 3);
    p.chest(canvas, rng, (8, -3, 3), 4, CHEST_TABLE);
    for (x, y, z) in [
        (9, -3, 2),
        (8, -3, 1),
        (4, -3, 5),
        (5, -2, 5),
        (5, -1, 5),
        (6, -3, 5),
        (7, -2, 5),
        (7, -1, 5),
        (8, -3, 5),
    ] {
        p.place(canvas, mossy_block, x, y, z);
    }
    mossy(canvas, p, rng, (9, -1, 1), (9, -1, 5));

    // Chambre du coffre caché : leviers, pistons collants, répéteur.
    clear(canvas, p, (8, -3, 8), (10, -1, 10));
    let bricks = BLOCKS.get("minecraft:chiseled_stone_bricks");
    let lever = block("lever[lever_direction=south]");
    for x in 8..=10 {
        p.place(canvas, bricks, x, -2, 11);
    }
    for x in 8..=10 {
        p.place(canvas, lever, x, -2, 12);
    }
    mossy(canvas, p, rng, (8, -3, 8), (8, -3, 10));
    mossy(canvas, p, rng, (10, -3, 8), (10, -3, 10));
    p.place(canvas, mossy_block, 10, -2, 9);
    p.place(canvas, ns, 8, -2, 9);
    p.place(canvas, ns, 8, -2, 10);
    p.place(canvas, ns, 10, -1, 9);
    let piston = |facing: u8| block(&format!("sticky_piston[facing_direction={facing}]"));
    p.place(canvas, piston(1), 9, -2, 8);
    p.place(canvas, piston(5), 10, -2, 8);
    p.place(canvas, piston(5), 10, -1, 8);
    p.place(
        canvas,
        block("unpowered_repeater[minecraft:cardinal_direction=south]"),
        10,
        -2,
        10,
    );
    p.chest(canvas, rng, (9, -3, 10), 3, CHEST_TABLE);
}

#[cfg(test)]
mod tests {
    use crate::world::block_state_lookup;

    #[test]
    fn jungle_blocks_exist() {
        for spec in [
            "minecraft:cobblestone",
            "minecraft:mossy_cobblestone",
            "minecraft:redstone_wire",
            "minecraft:chiseled_stone_bricks",
            "tripwire_hook[direction=3,attached_bit=1]",
            "tripwire_hook[direction=0,attached_bit=0]",
            "trip_wire[attached_bit=true,minecraft:connection_east=1,minecraft:connection_west=1]",
            "redstone_wire[redstone_north=up,redstone_south=side]",
            "vine[vine_direction_bits=15]",
            "lever[lever_direction=south]",
            "sticky_piston[facing_direction=5]",
            "unpowered_repeater[minecraft:cardinal_direction=south]",
            "minecraft:stone_stairs[weirdo_direction=3]",
        ] {
            assert!(block_state_lookup::resolve(spec).is_some(), "{spec}");
        }
    }
}

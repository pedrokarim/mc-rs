//! Pyramide du désert (`DesertPyramidPiece::postProcess` de BDS 1.26.52.3, Linux, 0x4e8b6f0).
//!
//! Boîte de 21 × 15 × 21 au coin nord-ouest du chunk candidat : elle couvre 2 × 2 chunks, et chacun rejoue
//! le `postProcess` avec son propre générateur. Chaque chunk tire d'abord `nextInt(3)` ; le premier chunk
//! traité fixe la hauteur (plus bas sol de la boîte dans ce chunk, moins son tirage). Le sous-sol de 1.20
//! (escalier, salle de sable et sable suspect) suit le corps du bâtiment ; son tirage du sable suspect vient
//! d'un Xoroshiro128++ semé par la position du centre de la salle, identique pour tous les chunks.

use super::canvas::Canvas;
use super::piece::{block, next_boolean, stairs, Piece};
use crate::world::block_registry::BLOCKS;
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};
use crate::world::worldgen::rng::XoroshiroRandom;

/// Chunks au plus entre le chunk d'origine et un bloc de la pyramide.
pub(super) const REACH: i32 = 1;

const SIZE: i32 = 21;
const CHEST_TABLE: &str = "loot_tables/chests/desert_pyramid.json";

/// Blocs de la pyramide.
struct Blocks {
    sandstone: u32,
    cut: u32,
    chiseled: u32,
    orange: u32,
    blue: u32,
    sand: u32,
    air: u32,
}

/// Hauteur de la pyramide : plus bas sol (eau comprise) des colonnes de la boîte dans le chunk `first`,
/// moins le `nextInt(3)` de ce chunk.
///
/// shortcut: BDS prend le premier chunk de la boîte que son ordonnanceur traite, ordre qui dépend du
/// chargement des chunks ; mc-rs prend toujours le chunk d'origine (sur trois pyramides relevées, hauteur de
/// BDS une fois, à un bloc près une fois, huit blocs trop bas une fois), à reprendre si une règle
/// reproductible de BDS est identifiée.
fn base_y(canvas: &mut Canvas, seeds: &ChunkSeeds, p: &Piece, first: (i32, i32)) -> i32 {
    let mut low = i32::MAX;
    for z in p.z0..p.z0 + SIZE {
        for x in p.x0..p.x0 + SIZE {
            if (x >> 4, z >> 4) == first {
                low = low.min(Piece::ground(canvas, x, z));
            }
        }
    }
    low - BedrockRandom::new(seeds.at(first.0, first.1)).next_int(3)
}

/// Pose la part de la pyramide dont l'origine est le chunk `(cx, cz)` qui tombe dans le chunk du `canvas`.
pub(super) fn build(canvas: &mut Canvas, seeds: &ChunkSeeds, cx: i32, cz: i32) {
    let mut p = Piece::new(cx, cz, SIZE, 15, SIZE);
    let (ccx, ccz) = (canvas.chunk_x, canvas.chunk_z);
    if !p.touches(ccx, ccz) {
        return;
    }
    let mut rng = BedrockRandom::new(seeds.at(ccx, ccz));
    // Tirage de la hauteur, fait par chaque chunk même quand la hauteur est déjà fixée.
    rng.next_int(3);
    p.y0 = base_y(canvas, seeds, &p, (cx, cz));

    let b = Blocks {
        sandstone: BLOCKS.get("minecraft:sandstone"),
        cut: BLOCKS.get("minecraft:cut_sandstone"),
        chiseled: BLOCKS.get("minecraft:chiseled_sandstone"),
        orange: BLOCKS.get("minecraft:orange_terracotta"),
        blue: BLOCKS.get("minecraft:blue_terracotta"),
        sand: BLOCKS.get("minecraft:sand"),
        air: BLOCKS.air,
    };
    body(canvas, &p, &b);
    for (pos, facing) in [
        ((10, -11, 12), 2),
        ((8, -11, 10), 5),
        ((10, -11, 8), 3),
        ((12, -11, 10), 4),
    ] {
        p.chest(canvas, &mut rng, pos, facing, CHEST_TABLE);
    }
    cellar(canvas, &p, &b, &mut rng);
}

/// Corps de la pyramide, sans tirage : socle, gradins, tours, entrée, salle et chambre au trésor.
fn body(canvas: &mut Canvas, p: &Piece, b: &Blocks) {
    let (s, cut, chis, o, air) = (b.sandstone, b.cut, b.chiseled, b.orange, b.air);
    let w = SIZE;
    p.fill(canvas, (0, -4, 0), (w - 1, 0, w - 1), s, s, false);
    for i in 1..=9 {
        p.fill(canvas, (i, i, i), (w - 1 - i, i, w - 1 - i), s, s, false);
        p.fill(
            canvas,
            (i + 1, i, i + 1),
            (w - 2 - i, i, w - 2 - i),
            air,
            air,
            false,
        );
    }
    for x in 0..w {
        for z in 0..w {
            p.fill_column_down(canvas, s, x, -5, z);
        }
    }

    // Tours.
    let st = |data| stairs("minecraft:sandstone_stairs", data);
    for x in [0, w - 5] {
        p.fill(canvas, (x, 0, 0), (x + 4, 9, 4), s, air, false);
        p.fill(canvas, (x + 1, 10, 1), (x + 3, 10, 3), s, s, false);
        p.place(canvas, st(3), x + 2, 10, 0);
        p.place(canvas, st(2), x + 2, 10, 4);
        p.place(canvas, st(0), x, 10, 2);
        p.place(canvas, st(1), x + 4, 10, 2);
    }

    // Entrée et couloirs vers les tours.
    p.fill(canvas, (8, 0, 0), (12, 4, 4), s, air, false);
    p.fill(canvas, (9, 1, 0), (11, 3, 4), air, air, false);
    for (x, y) in [(9, 1), (9, 2), (9, 3), (10, 3), (11, 3), (11, 2), (11, 1)] {
        p.place(canvas, cut, x, y, 1);
    }
    p.fill(canvas, (4, 1, 1), (8, 3, 3), s, air, false);
    p.fill(canvas, (4, 1, 2), (8, 2, 2), air, air, false);
    p.fill(canvas, (12, 1, 1), (16, 3, 3), s, air, false);
    p.fill(canvas, (12, 1, 2), (16, 2, 2), air, air, false);

    // Salle centrale et balcons.
    p.fill(canvas, (5, 4, 5), (w - 6, 4, w - 6), s, s, false);
    p.fill(canvas, (9, 4, 9), (11, 4, 11), air, air, false);
    for (x, z) in [(8, 8), (12, 8), (8, 12), (12, 12)] {
        p.fill(canvas, (x, 1, z), (x, 3, z), cut, s, false);
    }
    p.fill(canvas, (1, 1, 5), (4, 4, 11), s, s, false);
    p.fill(canvas, (w - 5, 1, 5), (w - 2, 4, 11), s, s, false);
    p.fill(canvas, (6, 7, 9), (6, 7, 11), s, s, false);
    p.fill(canvas, (w - 7, 7, 9), (w - 7, 7, 11), s, s, false);
    p.fill(canvas, (5, 5, 9), (5, 7, 11), cut, cut, false);
    p.fill(canvas, (w - 6, 5, 9), (w - 6, 7, 11), cut, cut, false);
    for (x, y) in [(5, 5), (5, 6), (6, 6), (w - 6, 5), (w - 6, 6), (w - 7, 6)] {
        p.place(canvas, air, x, y, 10);
    }
    p.fill(canvas, (2, 4, 4), (2, 6, 4), air, air, false);
    p.fill(canvas, (w - 3, 4, 4), (w - 3, 6, 4), air, air, false);
    for (x, y, z) in [(2, 4, 5), (2, 3, 4), (w - 3, 4, 5), (w - 3, 3, 4)] {
        p.place(canvas, st(3), x, y, z);
    }
    p.fill(canvas, (1, 1, 3), (2, 2, 3), s, s, false);
    p.fill(canvas, (w - 3, 1, 3), (w - 2, 2, 3), s, s, false);
    p.place(canvas, st(0), 1, 1, 2);
    p.place(canvas, st(0), w - 2, 1, 2);
    let slab = block("minecraft:sandstone_slab[minecraft:vertical_half=bottom]");
    p.place(canvas, slab, 1, 2, 2);
    p.place(canvas, slab, w - 2, 2, 2);
    p.place(canvas, st(1), 2, 1, 2);
    p.place(canvas, st(0), w - 3, 1, 2);
    p.fill(canvas, (4, 3, 5), (4, 3, 18), s, s, false);
    p.fill(canvas, (w - 5, 3, 5), (w - 5, 3, 17), s, s, false);
    p.fill(canvas, (3, 1, 5), (4, 2, 16), air, air, false);
    p.fill(canvas, (w - 6, 1, 5), (w - 5, 2, 16), air, air, false);
    for z in (5..=17).step_by(2) {
        p.place(canvas, cut, 4, 1, z);
        p.place(canvas, chis, 4, 2, z);
        p.place(canvas, cut, w - 5, 1, z);
        p.place(canvas, chis, w - 5, 2, z);
    }

    // Motif du sol.
    for (x, z) in [
        (10, 7),
        (10, 8),
        (9, 9),
        (11, 9),
        (8, 10),
        (12, 10),
        (7, 10),
        (13, 10),
        (9, 11),
        (11, 11),
        (10, 12),
        (10, 13),
    ] {
        p.place(canvas, o, x, 0, z);
    }
    p.place(canvas, b.blue, 10, 0, 10);

    // Décor des tours : rangées de bas en haut (y = 2 à 8), trois blocs par rangée.
    let rows = [
        [cut, o, cut],
        [cut, o, cut],
        [o, chis, o],
        [cut, o, cut],
        [o, chis, o],
        [o, o, o],
        [cut, cut, cut],
    ];
    for x in [0, w - 1] {
        for (y, row) in (2..).zip(rows) {
            for (z, block) in (1..).zip(row) {
                p.place(canvas, block, x, y, z);
            }
        }
    }
    for x in [2, w - 3] {
        for (y, row) in (2..).zip(rows) {
            for (dx, block) in (-1..).zip(row) {
                p.place(canvas, block, x + dx, y, 0);
            }
        }
    }
    p.fill(canvas, (8, 4, 0), (12, 6, 0), cut, cut, false);
    p.place(canvas, air, 8, 6, 0);
    p.place(canvas, air, 12, 6, 0);
    p.place(canvas, o, 9, 5, 0);
    p.place(canvas, chis, 10, 5, 0);
    p.place(canvas, o, 11, 5, 0);

    // Chambre au trésor.
    p.fill(canvas, (8, -14, 8), (12, -11, 12), cut, cut, false);
    p.fill(canvas, (8, -10, 8), (12, -10, 12), chis, chis, false);
    p.fill(canvas, (8, -9, 8), (12, -9, 12), cut, cut, false);
    p.fill(canvas, (8, -8, 8), (12, -1, 12), s, s, false);
    p.fill(canvas, (9, -11, 9), (11, -1, 11), air, air, false);
    p.place(
        canvas,
        BLOCKS.get("minecraft:stone_pressure_plate"),
        10,
        -11,
        10,
    );
    let tnt = BLOCKS.get("minecraft:tnt");
    p.fill(canvas, (9, -13, 9), (11, -13, 11), tnt, air, false);
    for (x, z, ox, oz) in [
        (8, 10, 7, 10),
        (12, 10, 13, 10),
        (10, 8, 10, 7),
        (10, 12, 10, 13),
    ] {
        p.place(canvas, air, x, -11, z);
        p.place(canvas, air, x, -10, z);
        p.place(canvas, chis, ox, -10, oz);
        p.place(canvas, cut, ox, -11, oz);
    }
}

/// Sous-sol de 1.20 : escalier, salle remplie de sable, sable suspect.
fn cellar(canvas: &mut Canvas, p: &Piece, b: &Blocks, rng: &mut BedrockRandom) {
    let (s, sand, cut, chis, o) = (b.sandstone, b.sand, b.cut, b.chiseled, b.orange);
    let flag = next_boolean(rng);
    let st = stairs("minecraft:sandstone_stairs", 1);
    p.place(canvas, st, 13, -1, 17);
    p.place(canvas, st, 14, -2, 17);
    p.place(canvas, st, 15, -3, 17);
    for x in 12..=16 {
        p.place(canvas, sand, x, 0, 17);
    }
    p.place(canvas, sand, 14, -1, 17);
    p.place(canvas, if flag { sand } else { s }, 15, -1, 17);
    p.place(canvas, if flag { s } else { sand }, 16, -1, 17);
    p.place(canvas, sand, 15, -2, 17);
    p.place(canvas, s, 16, -2, 17);
    p.place(canvas, sand, 16, -3, 17);
    for (y, wall) in [(-3, cut), (-2, chis), (-1, cut)] {
        p.fill(canvas, (13, y, 10), (13, y, 15), wall, wall, true);
        p.fill(canvas, (19, y, 10), (19, y, 15), wall, wall, true);
        p.fill(canvas, (13, y, 10), (19, y, 11), wall, wall, true);
        p.fill(canvas, (13, y, 16), (19, y, 16), wall, wall, true);
    }

    let (wx, wy, wz) = p.world(16, -4, 13);
    let mut xoro = XoroshiroRandom::from_seed(position_seed(wx, wy, wz));
    let mut cells = Vec::new();
    for y in -3..=-1 {
        for x in 14..=18 {
            for z in 11..=15 {
                p.place(canvas, sand, x, y, z);
                cells.push((x, y, z));
            }
        }
    }
    for x in 14..=18 {
        for z in 11..=15 {
            let top = if xoro.next_int_bound(3) != 0 { sand } else { s };
            p.place(canvas, top, x, 0, z);
        }
    }
    p.place(canvas, b.blue, 16, -4, 13);
    for (x, z) in [
        (17, 14),
        (17, 12),
        (15, 14),
        (15, 12),
        (18, 13),
        (14, 13),
        (16, 15),
        (16, 11),
        (19, 13),
    ] {
        p.place(canvas, o, x, -4, z);
    }
    // Les quatre bras de la salle, dans l'ordre de BDS : terre cuite au sol (celle de l'est est posée avec le
    // motif ci-dessus), deux sables gardés pour le tirage, puis la pierre taillée au bout (sauf au sud, où
    // arrive l'escalier).
    for (x, z, floor, end) in [
        (19, 13, false, Some((20, 13))),
        (13, 13, true, Some((12, 13))),
        (16, 16, true, None),
        (16, 10, true, Some((16, 9))),
    ] {
        if floor {
            p.place(canvas, o, x, -4, z);
        }
        for y in [-3, -2] {
            p.place(canvas, sand, x, y, z);
            cells.push((x, y, z));
        }
        if let Some((ex, ez)) = end {
            p.place(canvas, cut, ex, -3, ez);
            p.place(canvas, chis, ex, -2, ez);
        }
    }

    let count = (xoro.next_int_bound(3) + 5).min(cells.len() as i32);
    for i in 1..cells.len() {
        let j = xoro.next_int_bound(i as i32 + 1) as usize;
        if i != j {
            cells.swap(i, j);
        }
    }
    for &(x, y, z) in cells.iter().take(count.max(1) as usize) {
        suspicious_sand(canvas, p, &mut xoro, (x, y, z));
    }
    let x = xoro.next_int_bound(5) + 14;
    let z = xoro.next_int_bound(5) + 11;
    suspicious_sand(canvas, p, &mut xoro, (x, 0, z));
}

/// Pose un sable suspect (0x4e90370). Dans le chunk, BDS lui donne une block entity et tire sa graine de
/// butin dans le Xoroshiro de la salle.
///
/// shortcut: mc-rs n'a pas de block entity de bloc à brosser, le butin `desert_pyramid_brushable_block`
/// n'est pas posé (le tirage est fait pour garder la suite), à reprendre avec le pinceau.
///
/// shortcut: seuls les sables du chunk en cours avancent le Xoroshiro ; chez BDS, un chunk voisin déjà
/// traité a aussi posé les siens et ses block entities comptent (sable du toit différent sur une pyramide
/// relevée sur trois), à reprendre si l'ordre de traitement des chunks de BDS devient reproductible.
fn suspicious_sand(
    canvas: &mut Canvas,
    p: &Piece,
    xoro: &mut XoroshiroRandom,
    (x, y, z): (i32, i32, i32),
) {
    // État relevé sur BDS : `hanging` vaut 1 sur tous les sables suspects des pyramides.
    p.place(canvas, block("suspicious_sand[hanging=true]"), x, y, z);
    if p.in_chunk(canvas, x, y, z) {
        xoro.next_long();
    }
}

/// Graine de position de BDS pour le Xoroshiro de la salle : `Mth::getSeed`, mais le résultat décalé de 16
/// bits est tronqué à 32 bits signés avant l'extension (0x4e8b6f0).
fn position_seed(x: i32, y: i32, z: i32) -> u64 {
    let l = i64::from(x.wrapping_mul(3_129_871) ^ y) ^ i64::from(z).wrapping_mul(116_129_781);
    let l = (l.wrapping_mul(42_317_861).wrapping_add(11).wrapping_mul(l) as u64 >> 16) as i32;
    i64::from(l) as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_state_lookup;

    #[test]
    fn pyramid_blocks_exist() {
        for spec in [
            "minecraft:sandstone",
            "minecraft:cut_sandstone",
            "minecraft:chiseled_sandstone",
            "minecraft:orange_terracotta",
            "minecraft:blue_terracotta",
            "minecraft:sand",
            "suspicious_sand[hanging=true]",
            "minecraft:tnt",
            "minecraft:stone_pressure_plate",
            "minecraft:sandstone_slab[minecraft:vertical_half=bottom]",
        ] {
            assert!(block_state_lookup::resolve(spec).is_some(), "{spec}");
        }
    }

    /// Hauteur candidate de chaque chunk de la boîte (plus bas sol moins le `nextInt(3)` du chunk), pour
    /// les pyramides relevées sur BDS (graine 4817747595384169343) : `cargo test --release -p mc-rs-server
    /// --bin mc-rs-server pyramid_height_candidates -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn pyramid_height_candidates() {
        use crate::world::worldgen::noise_chunk::GRID_LEN;
        let seed = 4_817_747_595_384_169_343u64;
        let seeds = ChunkSeeds::new(seed);
        for ((cx, cz), bds) in [((5, -128), 71), ((23, -152), 84), ((55, -151), 73)] {
            let mut grid = vec![BLOCKS.air; GRID_LEN];
            let mut canvas = Canvas::new(&mut grid, seed, cx, cz);
            let p = Piece::new(cx, cz, SIZE, 15, SIZE);
            for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let first = (cx + dx, cz + dz);
                let r = BedrockRandom::new(seeds.at(first.0, first.1)).next_int(3);
                println!(
                    "pyramide {cx},{cz} (BDS {bds}) : chunk {first:?} r {r} hauteur {}",
                    base_y(&mut canvas, &seeds, &p, first)
                );
            }
        }
    }

    /// La graine tronquée diffère de celle de Java dès que le produit dépasse 48 bits.
    #[test]
    fn position_seed_truncates_to_32_bits() {
        let s = position_seed(96, 67, -2035);
        assert_eq!(s, i64::from(s as i32) as u64);
    }
}

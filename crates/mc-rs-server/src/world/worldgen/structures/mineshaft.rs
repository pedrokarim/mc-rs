//! Mines abandonnées : choix des chunks de départ (`MineshaftFeature::isFeatureChunk` de BDS 1.26.52.3,
//! Linux, 0x4e497d0) et `/locate structure mineshaft`.
//!
//! Contrairement aux structures de grille, chaque chunk est tiré pour lui-même : deux `nextInt()` d'un
//! MT19937 semé par la graine du monde donnent `a` et `b`, puis un MT19937 semé par
//! `(b·cz) ^ (a·cx) ^ graine` tire un `nextInt()` perdu, un `nextFloat()` et un `nextInt(80)`. Le chunk est un
//! départ si le flottant est sous 0,004 et l'entier sous `max(|cx|, |cz|)` : les mines se raréfient près de
//! l'origine.
//!
//! La mine elle-même (pièces, pose dans les chunks) est dans `mineshaft_pieces`.

use super::canvas::Canvas;
use super::mineshaft_pieces;
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};
use crate::world::worldgen::noise_chunk::BiomeProbe;

/// Seuil du `nextFloat()` (constante 0x01198af4 de l'image).
const CHANCE: f32 = 0.004;

/// Anneaux de chunks parcourus par `/locate` avant d'abandonner.
const LOCATE_MAX_RING: i32 = 200;

/// Rayon (en chunks) autour d'un chunk où chercher les départs de mines qui peuvent l'atteindre : 80 blocs
/// de la salle à l'entrée d'une pièce, plus la longueur d'un couloir (20 blocs au plus).
const REACH: i32 = 7;

/// Graines communes à tous les chunks d'un monde.
pub(crate) struct MineshaftStarts {
    level: u32,
    a: u32,
    b: u32,
}

impl MineshaftStarts {
    pub(crate) fn new(seed: u64) -> Self {
        let level = seed as u32;
        let mut base = BedrockRandom::new(level);
        let a = base.next_int_unbounded() as u32;
        let b = base.next_int_unbounded() as u32;
        Self { level, a, b }
    }

    /// Le chunk `(cx, cz)` porte-t-il le départ d'une mine ?
    pub(crate) fn is_start(&self, cx: i32, cz: i32) -> bool {
        self.start_rng(cx, cz).is_some()
    }

    /// Si `(cx, cz)` est un départ, le générateur du test, là où le test l'a laissé : BDS continue avec le
    /// même objet pour créer la mine.
    fn start_rng(&self, cx: i32, cz: i32) -> Option<BedrockRandom> {
        let s = self.b.wrapping_mul(cz as u32) ^ self.a.wrapping_mul(cx as u32) ^ self.level;
        let mut rng = BedrockRandom::new(s);
        rng.next_int_unbounded();
        let f = rng.next_float();
        let r = rng.next_int(80);
        (f < CHANCE && r < cx.unsigned_abs().max(cz.unsigned_abs()) as i32).then_some(rng)
    }
}

/// Pose dans le chunk du `canvas` les mines dont la boîte le touche, et les rend pour leurs wagonnets
/// ([`place_minecarts`]).
///
/// shortcut: BDS fait partager le générateur du chunk à toutes les mines qui le touchent, dans l'ordre de
/// sa table des départs (non relevé) ; ici l'ordre est `cx` puis `cz` croissants, à reprendre si deux mines
/// voisines diffèrent de BDS là où elles se croisent.
pub(super) fn build(
    canvas: &mut Canvas,
    probe: &BiomeProbe,
    seeds: &ChunkSeeds,
) -> Vec<mineshaft_pieces::Mineshaft> {
    let starts = MineshaftStarts::new(canvas.seed);
    let (cx, cz) = (canvas.chunk_x, canvas.chunk_z);
    let mut rng = None;
    let mut mines = Vec::new();
    for sx in cx - REACH..=cx + REACH {
        for sz in cz - REACH..=cz + REACH {
            let Some(mut start) = starts.start_rng(sx, sz) else {
                continue;
            };
            let mine = mineshaft_pieces::create(&mut start, probe, sx, sz);
            if !mine.bounds.touches_chunk(cx, cz) {
                continue;
            }
            let rng = rng.get_or_insert_with(|| BedrockRandom::new(seeds.at(cx, cz)));
            mineshaft_pieces::place(canvas, probe, rng, &mine);
            mines.push(mine);
        }
    }
    mines
}

/// Wagonnets à coffre des mines `mines` (rendues par [`build`]), tirés dans `rng`, le générateur des créatures du
/// chunk : après la pose de toutes les structures du chunk, comme le `postProcessMobs` de BDS.
pub(super) fn place_minecarts(
    canvas: &mut Canvas,
    rng: &mut BedrockRandom,
    mines: &[mineshaft_pieces::Mineshaft],
) {
    for mine in mines {
        mineshaft_pieces::place_minecarts(canvas, rng, mine);
    }
}

/// `/locate structure mineshaft` : coin nord-ouest du chunk de départ trouvé depuis `(x, z)`.
///
/// Anneaux de chunks autour de celui de l'origine ; dans le premier anneau qui contient un départ, BDS rend
/// le premier rencontré en parcourant `cx` croissant puis `cz` croissant, même s'il en existe un plus proche
/// (84 réponses de BDS sur 84, dont 3 où l'anneau en contenait deux).
pub fn locate(seed: u64, x: i32, z: i32) -> Option<(i32, i32)> {
    locate_where(seed, x, z, &|_, _| true)
}

/// [`locate`] limité aux chunks de départ qui passent `accept`.
pub fn locate_where(
    seed: u64,
    x: i32,
    z: i32,
    accept: &dyn Fn(i32, i32) -> bool,
) -> Option<(i32, i32)> {
    let starts = MineshaftStarts::new(seed);
    let (ocx, ocz) = (x >> 4, z >> 4);
    for ring in 0..=LOCATE_MAX_RING {
        for cx in ocx - ring..=ocx + ring {
            for cz in ocz - ring..=ocz + ring {
                if (cx - ocx).abs() != ring && (cz - ocz).abs() != ring {
                    continue;
                }
                if starts.is_start(cx, cz) && accept(cx, cz) {
                    return Some((cx * 16, cz * 16));
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Départs relevés par `/locate structure mineshaft` sur BDS 1.26.66.1, graine 4817747595384169343.
    #[test]
    fn known_starts_match_bds() {
        let seed = 4_817_747_595_384_169_343u64;
        let starts = MineshaftStarts::new(seed);
        for (x, z) in [
            (-2928, -2912),
            (-3008, -2112),
            (-2944, -1568),
            (-3088, -736),
        ] {
            assert!(starts.is_start(x >> 4, z >> 4), "{x},{z}");
        }
        assert_eq!(locate(seed, -3000, -3000), Some((-2928, -2912)));
    }

    /// Coût de la passe des mines par chunk : chunks d'une mine (départ (-183, -182)) et chunks loin de
    /// toute mine.
    #[test]
    #[ignore]
    fn time_mineshaft_pass() {
        use crate::world::worldgen::noise_chunk::generate_chunk_grid;
        let seed = 4_817_747_595_384_169_343u64;
        let probe = BiomeProbe::new(seed);
        let seeds = ChunkSeeds::new(seed);
        for (label, x0, z0) in [("mine", -186, -186), ("sans mine", 40, 40)] {
            let mut total = std::time::Duration::ZERO;
            let mut n = 0;
            for cx in x0..x0 + 8 {
                for cz in z0..z0 + 8 {
                    let (mut grid, ..) = generate_chunk_grid(cx, cz, seed);
                    let mut canvas = Canvas::new(&mut grid, seed, cx, cz);
                    let t = std::time::Instant::now();
                    build(&mut canvas, &probe, &seeds);
                    total += t.elapsed();
                    n += 1;
                }
            }
            eprintln!("{label} : {:?} par chunk ({n} chunks)", total / n);
        }
    }
}

//! Mines abandonnées : choix des chunks de départ (`MineshaftFeature::isFeatureChunk` de BDS 1.26.52.3,
//! Linux, 0x4e497d0) et `/locate structure mineshaft`.
//!
//! Contrairement aux structures de grille, chaque chunk est tiré pour lui-même : deux `nextInt()` d'un
//! MT19937 semé par la graine du monde donnent `a` et `b`, puis un MT19937 semé par
//! `(b·cz) ^ (a·cx) ^ graine` tire un `nextInt()` perdu, un `nextFloat()` et un `nextInt(80)`. Le chunk est un
//! départ si le flottant est sous 0,004 et l'entier sous `max(|cx|, |cz|)` : les mines se raréfient près de
//! l'origine.

use crate::world::worldgen::bedrock_random::BedrockRandom;

/// Seuil du `nextFloat()` (constante 0x01198af4 de l'image).
const CHANCE: f32 = 0.004;

/// Anneaux de chunks parcourus par `/locate` avant d'abandonner.
const LOCATE_MAX_RING: i32 = 200;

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
        let s = self.b.wrapping_mul(cz as u32) ^ self.a.wrapping_mul(cx as u32) ^ self.level;
        let mut rng = BedrockRandom::new(s);
        rng.next_int_unbounded();
        let f = rng.next_float();
        let r = rng.next_int(80);
        f < CHANCE && r < cx.unsigned_abs().max(cz.unsigned_abs()) as i32
    }
}

/// `/locate structure mineshaft` : coin nord-ouest du chunk de départ trouvé depuis `(x, z)`.
///
/// Anneaux de chunks autour de celui de l'origine ; dans le premier anneau qui contient un départ, BDS rend
/// le premier rencontré en parcourant `cx` croissant puis `cz` croissant, même s'il en existe un plus proche
/// (84 réponses de BDS sur 84, dont 3 où l'anneau en contenait deux).
pub fn locate(seed: u64, x: i32, z: i32) -> Option<(i32, i32)> {
    let starts = MineshaftStarts::new(seed);
    let (ocx, ocz) = (x >> 4, z >> 4);
    for ring in 0..=LOCATE_MAX_RING {
        for cx in ocx - ring..=ocx + ring {
            for cz in ocz - ring..=ocz + ring {
                if (cx - ocx).abs() != ring && (cz - ocz).abs() != ring {
                    continue;
                }
                if starts.is_start(cx, cz) {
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
}

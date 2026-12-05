//! Forts (`stronghold`) : choix des chunks (`StrongholdFeature` de BDS 1.26.52.3, Linux) et
//! `/locate structure stronghold`.
//!
//! Deux sources (0x4e9efc0, `isFeatureChunk`) :
//! - trois forts en anneau (0x4e9f2d0), calculées une fois par monde : un MT19937 semé par la graine
//!   tire un angle (`nextFloat() · 2π`) et une distance (`40 + nextInt(16)` chunks). Autour du point
//!   `(⌊d·cos a⌋, ⌊d·sin a⌋)`, BDS cherche dans un carré de 16 chunks (x croissant, puis z croissant) le
//!   premier chunk de village (`VillageFeature::isFeatureChunk`, l'objet passé au constructeur 0x4e9eeb0).
//!   Trouvé : le fort y est posé, l'angle avance de 0,6π et la distance de 8. Sinon l'angle avance de
//!   π/4 et la distance de 4. Arrêt à trois forts ou après 999 essais ;
//! - une grille de régions de 200 chunks : un MT19937 semé par
//!   `cz_c·(-1100435783) + graine + cx_c·(-1683231919) + 0x5d534e7`, où `(cx_c, cz_c)` est le centre de la
//!   région, tire `50 + nextInt(100)` en x puis en z, et garde le fort si `nextFloat() < 0,25`. Les
//!   chunks à moins de 10 chunks de l'origine sont exclus.
//!
//! Le fort lui-même (pièces, pose dans les chunks) est dans `stronghold_pieces`. Son générateur de création
//! est celui du chunk de départ ([`ChunkSeeds`]) après un tirage perdu : `isFeatureChunk` ne touche pas à
//! l'objet que lui passe BDS, à la différence des mines.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use super::biome_ok;
use super::canvas::Canvas;
use super::placement::GridStructure;
use super::stronghold_pieces::{self, Stronghold};
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};
use crate::world::worldgen::noise_chunk::BiomeProbe;

/// Côté d'une région de la grille, en chunks.
const REGION: i32 = 200;

/// Régions de la grille parcourues par `/locate` autour de celle de l'origine : BDS s'en tient aux huit
/// voisines (avec deux anneaux de régions, une réponse de BDS sur 82 n'est plus retrouvée).
const LOCATE_RANGE: i32 = 1;

/// Chunks au plus entre le chunk de départ et une pièce : une sortie est abandonnée à plus de 112 blocs du
/// coin de l'escalier de départ (`16 cx + 2`), et la pièce qui part de là s'étend encore de 15 blocs au plus
/// (salle du portail), soit 129 blocs.
const REACH: i32 = 8;

/// Table de sinus de `mce::Math` (65 536 valeurs sur un tour).
fn table_sin(index: i32) -> f32 {
    (f64::from(index & 0xffff) * std::f64::consts::TAU / 65_536.0).sin() as f32
}

/// `mce::Math::sin` et `cos` : l'angle est converti en indice de table (`· 10430,378`), le cosinus décalé
/// d'un quart de tour.
fn mce_sin(a: f32) -> f32 {
    table_sin((a * 10_430.378) as i32)
}

fn mce_cos(a: f32) -> f32 {
    table_sin((a * 10_430.378 + 16_384.0) as i32)
}

/// Le chunk porte-t-il un village (candidat de la grille des villages et biome accepté) ?
fn is_village_chunk(probe: &BiomeProbe, seed: u64, cx: i32, cz: i32) -> bool {
    let spread = GridStructure::Village.spread();
    spread.candidate(seed, spread.region_of(cx), spread.region_of(cz)) == (cx, cz)
        && biome_ok(probe, GridStructure::Village, cx, cz)
}

/// Les trois forts en anneau du monde.
pub(crate) fn ring(probe: &BiomeProbe, seed: u64) -> Vec<(i32, i32)> {
    let mut rng = BedrockRandom::new(seed as u32);
    let mut angle = rng.next_float() * std::f32::consts::TAU;
    let mut dist = rng.next_int(16) + 40;
    let mut found = Vec::new();
    for _ in 0..999 {
        let x = (dist as f32 * mce_cos(angle)).floor() as i32;
        let z = (dist as f32 * mce_sin(angle)).floor() as i32;
        let hit = (x - 8..=x + 7)
            .flat_map(|cx| (z - 8..=z + 7).map(move |cz| (cx, cz)))
            .find(|&(cx, cz)| is_village_chunk(probe, seed, cx, cz));
        if let Some(pos) = hit {
            found.push(pos);
            if found.len() == 3 {
                break;
            }
            angle += 1.884_955_8;
            dist += 8;
        } else {
            angle += std::f32::consts::FRAC_PI_4;
            dist += 4;
        }
    }
    found
}

type RingCache = HashMap<u64, Arc<Vec<(i32, i32)>>>;
/// Forts en anneau déjà calculés, par graine : chaque chunk en a besoin, le calcul teste des milliers de
/// chunks de village.
static RINGS: LazyLock<Mutex<RingCache>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Les forts en anneau de la graine, calculés au premier appel. Le verrou reste pris pendant le calcul : les
/// autres fils de génération attendent son résultat au lieu de le refaire.
fn ring_cached(probe: &BiomeProbe, seed: u64) -> Arc<Vec<(i32, i32)>> {
    RINGS
        .lock()
        .unwrap()
        .entry(seed)
        .or_insert_with(|| Arc::new(ring(probe, seed)))
        .clone()
}

/// Fort de la grille dans la région `(rx, rz)`, si la région en a une.
fn grid_candidate(seed: u64, rx: i32, rz: i32) -> Option<(i32, i32)> {
    let (cx, cz) = (rx * REGION + REGION / 2, rz * REGION + REGION / 2);
    if cx * cx + cz * cz < 100 {
        return None;
    }
    let mixed = (cz as u32)
        .wrapping_mul(-1_100_435_783i32 as u32)
        .wrapping_add(seed as u32)
        .wrapping_add((cx as u32).wrapping_mul(-1_683_231_919i32 as u32))
        .wrapping_add(0x5d5_34e7);
    let mut rng = BedrockRandom::new(mixed);
    let x = rx * REGION + rng.next_int(100) + 50;
    let z = rz * REGION + rng.next_int(100) + 50;
    let kept = rng.next_float() < 0.25 && x * x + z * z >= 100;
    kept.then_some((x, z))
}

/// `/locate structure stronghold` : position (`x`, `z`) du fort le plus proche de `(x, z)` parmi
/// celles de l'anneau et de la grille proche, au bloc `(16·cx + 2, 16·cz + 2)` que rend BDS (coin de la
/// pièce de départ). 82 réponses de BDS sur 82.
pub fn locate(seed: u64, x: i32, z: i32) -> Option<(i32, i32)> {
    let probe = BiomeProbe::new(seed);
    let (rx, rz) = ((x >> 4).div_euclid(REGION), (z >> 4).div_euclid(REGION));
    let grid = (rx - LOCATE_RANGE..=rx + LOCATE_RANGE)
        .flat_map(|a| (rz - LOCATE_RANGE..=rz + LOCATE_RANGE).map(move |b| (a, b)))
        .filter_map(|(a, b)| grid_candidate(seed, a, b));
    let dist2 = |&(cx, cz): &(i32, i32)| {
        let (dx, dz) = ((cx * 16 + 2 - x) as i64, (cz * 16 + 2 - z) as i64);
        dx * dx + dz * dz
    };
    ring(&probe, seed)
        .into_iter()
        .chain(grid)
        .min_by_key(dist2)
        .map(|(cx, cz)| (cx * 16 + 2, cz * 16 + 2))
}

type LayoutCache = HashMap<(u64, i32, i32), Arc<Stronghold>>;
/// Forts déjà créés : chaque chunk d'un fort rejoue sa pose, la création ne se fait qu'une fois.
static LAYOUTS: LazyLock<Mutex<LayoutCache>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Forts gardés au plus en mémoire.
const LAYOUT_CAPACITY: usize = 64;

/// Fort du chunk de départ `(cx, cz)`, créé au premier appel.
fn layout(seed: u64, cx: i32, cz: i32) -> Arc<Stronghold> {
    if let Some(f) = LAYOUTS.lock().unwrap().get(&(seed, cx, cz)) {
        return f.clone();
    }
    let mut rng = BedrockRandom::new(ChunkSeeds::new(seed).at(cx, cz));
    rng.next_u32();
    let fort = Arc::new(stronghold_pieces::create(&mut rng, cx, cz));
    let mut cache = LAYOUTS.lock().unwrap();
    if cache.len() >= LAYOUT_CAPACITY {
        cache.clear();
    }
    cache.insert((seed, cx, cz), fort.clone());
    fort
}

/// Chunks de départ des forts (anneau et grille) dont les pièces peuvent atteindre le chunk `(cx, cz)`.
fn starts_near(probe: &BiomeProbe, seed: u64, cx: i32, cz: i32) -> Vec<(i32, i32)> {
    let near = |&(sx, sz): &(i32, i32)| (sx - cx).abs() <= REACH && (sz - cz).abs() <= REACH;
    let mut starts: Vec<(i32, i32)> = ring_cached(probe, seed)
        .iter()
        .copied()
        .filter(near)
        .collect();
    let regions = |c: i32| (c - REACH).div_euclid(REGION)..=(c + REACH).div_euclid(REGION);
    for rx in regions(cx) {
        for rz in regions(cz) {
            if let Some(s) = grid_candidate(seed, rx, rz) {
                if near(&s) && !starts.contains(&s) {
                    starts.push(s);
                }
            }
        }
    }
    starts
}

/// Pose dans le chunk du `canvas` les forts dont la boîte le touche, avec le générateur du chunk.
pub(super) fn build(canvas: &mut Canvas, probe: &BiomeProbe, seeds: &ChunkSeeds) {
    let (cx, cz) = (canvas.chunk_x, canvas.chunk_z);
    let mut rng = None;
    for (sx, sz) in starts_near(probe, canvas.seed, cx, cz) {
        let fort = layout(canvas.seed, sx, sz);
        if !fort.bounds.touches_chunk(cx, cz) {
            continue;
        }
        let rng = rng.get_or_insert_with(|| BedrockRandom::new(seeds.at(cx, cz)));
        stronghold_pieces::place(canvas, rng, &fort);
    }
}

#[cfg(test)]
mod tests {
    use super::super::jigsaw::BoundingBox;
    use super::*;

    const SEED: u64 = 4_817_747_595_384_169_343;

    /// Forts du chunk -55, -90 (grille) et 18, -123 (anneau), relevés sur BDS 1.26.66.1 : nombre de pièces de
    /// mc-rs (toutes retrouvées dans le relevé, hors une pièce recouverte par un donjon), escalier de départ
    /// descendu à la hauteur relevée, salle du portail à la place de ses cadres.
    #[test]
    fn stronghold_layouts_match_bds() {
        let a = layout(SEED, -55, -90);
        assert_eq!(a.pieces.len(), 184);
        let start = a.pieces[0].bb;
        assert_eq!(
            (start.x0, start.y0, start.z0, start.y1),
            (-878, -11, -1438, -1)
        );
        assert!(a.pieces.iter().any(|p| p.bb
            == BoundingBox {
                x0: -868,
                y0: -15,
                z0: -1472,
                x1: -858,
                y1: -8,
                z1: -1457
            }));
        let b = layout(SEED, 18, -123);
        assert_eq!(b.pieces.len(), 106);
        assert_eq!((b.pieces[0].bb.y0, b.pieces[0].bb.y1), (30, 40));
        assert!(b.pieces.iter().any(|p| p.bb
            == BoundingBox {
                x0: 293,
                y0: 28,
                z0: -1923,
                x1: 303,
                y1: 35,
                z1: -1908
            }));
    }

    /// Forts rendus par `/locate structure stronghold` de BDS : deux de la grille, deux de l'anneau.
    #[test]
    fn known_strongholds_match_bds() {
        assert_eq!(grid_candidate(SEED, -1, -1), Some((-55, -90)));
        assert_eq!(grid_candidate(SEED, 1, 0), Some((325, 70)));
        let ring = ring(&BiomeProbe::new(SEED), SEED);
        assert!(ring.contains(&(18, -123)), "{ring:?}");
        assert!(ring.contains(&(148, -58)), "{ring:?}");
    }

    /// Comparaison avec les 82 réponses de BDS : `MCRS_LOCATE_BDS=<locate_bds.json> cargo test --release -p
    /// mc-rs-server --bin mc-rs-server stronghold_locate_matches_bds -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn stronghold_locate_matches_bds() {
        let path = std::env::var("MCRS_LOCATE_BDS").expect("MCRS_LOCATE_BDS");
        let data: Vec<serde_json::Value> =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let (mut n, mut same) = (0, 0);
        for e in data.iter().filter(|e| e["kind"] == "stronghold") {
            let get = |k: &str, i: usize| e[k][i].as_i64().unwrap() as i32;
            let found = locate(SEED, get("origin", 0), get("origin", 1));
            n += 1;
            if found == Some((get("found", 0), get("found", 1))) {
                same += 1;
            } else {
                println!(
                    "origine {} : BDS {} mc-rs {found:?}",
                    e["origin"], e["found"]
                );
            }
        }
        println!("stronghold : {same} réponses sur {n}");
    }
}

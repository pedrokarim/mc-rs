//! Canyons de l'overworld, codés en dur dans le générateur de BDS (pas de définition JSON).
//!
//! Port de `CanyonFeature` du `bedrock_server` Linux 1.26.52.3, relu dans le désassemblage : départs et
//! tracé (`0x4989150`), creusement (`0x498a020`). Le générateur appelle les départs avec la table de
//! paramètres moderne (`0x158fc54` : base 64, hauteur limite 312, chance 1/100, hauteur de départ
//! `nextInt(58) + 74`), une fois pour `UnderwaterCanyonFeature` puis une fois pour `CanyonFeature`.
//!
//! `UnderwaterCanyonFeature` (creusement `0x49c7120`) suit le même tracé sans le tirage de la variante
//! géante, mais ne creuse que sous une hauteur lue dans la dimension et si le biome du départ porte un
//! tag. Sur quatre canyons partis d'océans tièdes de la graine 4817747595384169343, BDS 1.26.66.1 ne
//! creuse aucune case de son tracé : il n'est pas porté.
//! shortcut: canyon sous-marin absent, à reprendre si un monde BDS montre de l'eau, du magma ou de
//! l'obsidienne le long de ce tracé (hauteur limite et tag à lire dans le binaire).
//!
//! Le tracé suit le `CanyonWorldCarver` de Java, en flottants simple précision et avec les tirages de
//! Bedrock :
//!
//! - chaque chunk source à moins de 8 chunks initialise son MT avec la graine de chunk des grottes ;
//! - le tracé et la largeur par hauteur utilisent deux MT initialisés avec le même `nextInt()` du
//!   chunk source : le premier tire la longueur puis les 128 premières largeurs, le second les 192
//!   suivantes ;
//! - les hauteurs sont des indices de volume (0 = y −64) ; la case testée est `y`, la case écrite
//!   `y + 1`, comme pour les grottes.

use super::aquifer::{Aquifer, Fluid};
use super::bedrock_random::{BedrockRandom, ChunkSeeds};
use super::carver::{carvable, cos, sin};
use super::noise_chunk::{grid_index, MIN_Y};
use crate::world::block_registry::BLOCKS;

/// Rayon de recherche des chunks sources (en chunks).
const RANGE: i32 = 8;
/// Chance de départ par chunk source (`1 / CHANCE`).
const CHANCE: i32 = 100;
/// Hauteur maximale creusée (indice de volume).
const HEIGHT_LIMIT: i32 = 312;
/// Entrées de la table de largeur par hauteur.
const WIDTHS: usize = 320;
/// Aplatissement vertical (`4.0` ; `40.0` dans une variante que la table moderne n'active pas).
const Y_SCALE: f32 = 4.0;
const PI: f32 = std::f32::consts::PI;

/// Un pas du tracé à creuser.
struct Step {
    x: f32,
    y: f32,
    z: f32,
    radius: f32,
    vertical_radius: f32,
}

/// Facteur de largeur `(1 + a * b)²`, renouvelé une fois sur trois en montant.
fn width_factor(r: &mut BedrockRandom) -> f32 {
    let a = r.next_float();
    let b = r.next_float();
    let f = b * a + 1.0;
    f * f
}

/// Rejoue le canyon du chunk source `(sx, sz)` et appelle `carve(pas, largeurs, départ, générateur
/// du tracé)` pour chaque pas qui touche le chunk `(cx, cz)` ; le tracé s'arrête quand `carve` rend
/// `false`. Ne fait rien si la source n'a pas de canyon.
#[allow(clippy::too_many_arguments)]
fn trace(
    seeds: &ChunkSeeds,
    sx: i32,
    sz: i32,
    cx: i32,
    cz: i32,
    mut carve: impl FnMut(&Step, &[f32], (f32, f32, f32), &mut BedrockRandom) -> bool,
) {
    let mut rnd = BedrockRandom::new(seeds.at(sx, sz));
    if rnd.next_int(CHANCE) != 0 {
        return;
    }
    let ox = rnd.next_int(16);
    let y = rnd.next_int(58) + 64 + 10;
    rnd.next_u32();
    rnd.next_u32();
    let oz = rnd.next_int(16);
    let yaw_half = rnd.next_float() * PI;
    let mut pitch = (rnd.next_float() - 0.5) * 0.25;
    let f1 = rnd.next_float();
    let f2 = rnd.next_float();
    let thickness = f1 * 3.0 + f2 * 3.0;
    // `CanyonFeature` tire un flottant pour la variante géante (< 0,05), sans effet avec la table moderne.
    rnd.next_float();
    let mut yaw = yaw_half + yaw_half;
    let (mut x, mut y, mut z) = ((ox + sx * 16) as f32, y as f32, (oz + sz * 16) as f32);
    let start = (x, y, z);

    let seed = rnd.next_int_unbounded() as u32;
    let mut path = BedrockRandom::new(seed);
    let mut upper = BedrockRandom::new(seed);
    let steps = 120 - (path.next_u32() % 30) as i32;
    let mut widths = vec![0.0f32; WIDTHS];
    let mut f = width_factor(&mut path);
    widths[0] = f;
    for (i, w) in widths.iter_mut().enumerate().skip(1) {
        let r = if i < 128 { &mut path } else { &mut upper };
        if r.next_int(3) == 0 {
            f = width_factor(r);
        }
        *w = f;
    }

    let mid_x = (cx << 4 | 8) as f32;
    let mid_z = (cz << 4 | 8) as f32;
    let reach = thickness + 2.0 + 16.0;
    let reach2 = reach * reach;
    let (mut yaw_delta, mut pitch_delta) = (0.0f32, 0.0f32);
    let mut left = steps;
    for step in 0..steps {
        let base = sin(step as f32 * PI / steps as f32) * thickness + 1.5;
        let h = path.next_float();
        let v = path.next_float();
        let (cp, sp) = (cos(pitch), sin(pitch));
        x += cos(yaw) * cp;
        y += sp;
        z += sin(yaw) * cp;
        pitch *= 0.7;
        let yaw_decayed = yaw_delta * 0.5;
        let pitch_decayed = pitch_delta * 0.8;
        let p: [f32; 6] = std::array::from_fn(|_| path.next_float());
        let pitch_add = p[2] * (p[0] - p[1]) * 2.0;
        let yaw_add = p[5] * (p[3] - p[4]) * 4.0;
        if !path.next_u32().is_multiple_of(4) {
            let (dx, dz) = (x - mid_x, z - mid_z);
            if reach2 < dx * dx + dz * dz - left as f32 * left as f32 {
                break;
            }
            let radius = (h * 0.25 + 0.75) * base;
            let span = radius + radius;
            let outside = x > span + (mid_x + 16.0)
                || x < -span + (mid_x - 16.0)
                || z > span + (mid_z + 16.0)
                || z < -span + (mid_z - 16.0);
            if !outside {
                let step = Step {
                    x,
                    y,
                    z,
                    radius,
                    vertical_radius: (v * 0.25 + 0.75) * base * Y_SCALE,
                };
                if !carve(&step, &widths, start, &mut path) {
                    break;
                }
            }
        }
        yaw += yaw_delta * 0.05;
        pitch += pitch_delta * 0.05;
        left -= 1;
        yaw_delta = yaw_decayed + yaw_add;
        pitch_delta = pitch_decayed + pitch_add;
    }
}

/// Cases d'un pas du canyon dans le chunk `(cx, cz)` (`0x498a020`), colonne par colonne de haut en bas :
/// `visit(lx, wy, lz, first)` avec `wy` absolu (case écrite) et `first` vrai pour la première case de la
/// colonne.
fn step_cells(
    cx: i32,
    cz: i32,
    s: &Step,
    widths: &[f32],
    mut visit: impl FnMut(i32, i32, i32, bool),
) {
    let (bx, bz) = ((cx << 4) as f32, (cz << 4) as f32);
    let r = s.radius;
    let vr = s.vertical_radius;
    let x0 = (((s.x - r).floor() - bx) + -1.0) as i32;
    let x1 = (((s.x + r).floor() - bx) + 1.0) as i32;
    let y0 = ((s.y - vr).floor() + -1.0) as i32;
    let y1 = ((s.y + vr).floor() + 1.0) as i32;
    let z0 = (((s.z - r).floor() - bz) + -1.0) as i32;
    let z1 = (((s.z + r).floor() - bz) + 1.0) as i32;
    let (x0, x1, z0, z1) = (x0.max(0), x1.min(16), z0.max(0), z1.min(16));
    let y1 = y1.clamp(1, HEIGHT_LIMIT);
    let y0 = y0.clamp(1, y1);
    for lx in x0..x1 {
        let dx = (((cx * 16 + lx) as f32 + 0.5) - s.x) / r;
        let dx2 = dx * dx;
        for lz in z0..z1 {
            let dz = (((cz * 16 + lz) as f32 + 0.5) - s.z) / r;
            let d = dz * dz + dx2;
            if d >= 1.0 {
                continue;
            }
            let mut first = true;
            for vy in ((y0 + 1)..=y1).rev() {
                let dy = (((vy - 1) as f32 + 0.5) - s.y) / vr;
                if widths[(vy - 2) as usize] * d + (dy * dy) / 6.0 < 1.0 {
                    visit(lx, vy + MIN_Y, lz, first);
                    first = false;
                }
            }
        }
    }
}

/// Creuse un pas du canyon dans la grille du chunk `(cx, cz)` (branche avec aquifère de `0x498a020`).
fn carve_step(grid: &mut [u32], aquifer: &mut Aquifer, cx: i32, cz: i32, s: &Step, widths: &[f32]) {
    let mut grass = false;
    step_cells(cx, cz, s, widths, |lx, wy, lz, first| {
        if first {
            grass = false;
        }
        let i = grid_index(lx as usize, wy, lz as usize);
        let original = grid[i];
        grass |= original == BLOCKS.grass_block;
        if !carvable(original) {
            return;
        }
        match aquifer.compute(cx * 16 + lx, wy, cz * 16 + lz, 0.0) {
            None => {}
            Some(Fluid::Air) => grid[i] = BLOCKS.air,
            Some(Fluid::Water) => grid[i] = BLOCKS.water,
            Some(Fluid::Lava) => grid[i] = BLOCKS.lava,
        }
        // shortcut: la terre qui reçoit l'herbe est une liste de types du binaire (`0x0f713ce0`), réduite
        // ici à la terre, à reprendre si un canyon de BDS montre une autre surface reportée.
        if grass && wy > MIN_Y {
            let below = grid_index(lx as usize, wy - 1, lz as usize);
            if grid[below] == BLOCKS.dirt {
                grid[below] = BLOCKS.grass_block;
            }
        }
    });
}

/// Creuse les canyons qui touchent le chunk `(cx, cz)`.
pub(super) fn carve_canyons(grid: &mut [u32], aquifer: &mut Aquifer, seed: u64, cx: i32, cz: i32) {
    let seeds = ChunkSeeds::new(seed);
    for sx in cx - RANGE..=cx + RANGE {
        for sz in cz - RANGE..=cz + RANGE {
            // Premier tirage de la source : `nextInt(100)`, sans construire tout le générateur.
            let [first] = BedrockRandom::first_outputs::<1>(seeds.at(sx, sz));
            if !first.is_multiple_of(CHANCE as u32) {
                continue;
            }
            trace(&seeds, sx, sz, cx, cz, |s, widths, _, _| {
                carve_step(grid, aquifer, cx, cz, s, widths);
                true
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Canyon du chunk source (-8, 12) de la graine 4817747595384169343, relevé sur BDS 1.26.66.1 : départ
    /// dans le chunk source entre y 10 et 67, pas creusés dans ce chunk.
    #[test]
    fn known_canyon_starts_in_source_chunk() {
        let seeds = ChunkSeeds::new(4_817_747_595_384_169_343);
        let mut start = None;
        let mut steps = 0;
        trace(&seeds, -8, 12, -8, 12, |_, widths, from, _| {
            assert_eq!(widths.len(), WIDTHS);
            start = Some(from);
            steps += 1;
            true
        });
        let (x, y, z) = start.expect("canyon attendu");
        assert!((-128.0..-112.0).contains(&x) && (192.0..208.0).contains(&z));
        assert!((74.0..132.0).contains(&y));
        assert!(steps > 0);
        let mut none = 0;
        trace(&seeds, 0, 0, 0, 0, |_, _, _, _| {
            none += 1;
            true
        });
        assert_eq!(none, 0);
    }

    /// Cases creusables des canyons (géométrie seule) de chunks donnés, lancé à la demande pour la
    /// comparaison avec BDS : `MCRS_DUMP_SEED=<seed> MCRS_DUMP_CHUNKS="cx,cz…" MCRS_DUMP_OUT=<fichier.json>
    /// cargo test --release -p mc-rs-server --bin mc-rs-server dump_canyon_cells -- --ignored`. Écrit
    /// `{"cx,cz": [indices (y + 64) * 256 + x * 16 + z]}`.
    #[test]
    #[ignore]
    fn dump_canyon_cells() {
        let seed: u64 = std::env::var("MCRS_DUMP_SEED").unwrap().parse().unwrap();
        let chunks = std::env::var("MCRS_DUMP_CHUNKS").unwrap();
        let seeds = ChunkSeeds::new(seed);
        let mut out = String::from("{");
        for (n, c) in chunks.split_whitespace().enumerate() {
            let (cx, cz) = c.split_once(',').unwrap();
            let (cx, cz): (i32, i32) = (cx.parse().unwrap(), cz.parse().unwrap());
            let mut cells = std::collections::BTreeSet::new();
            for sx in cx - RANGE..=cx + RANGE {
                for sz in cz - RANGE..=cz + RANGE {
                    trace(&seeds, sx, sz, cx, cz, |s, widths, _, _| {
                        step_cells(cx, cz, s, widths, |lx, wy, lz, _| {
                            cells.insert((wy - MIN_Y) * 256 + lx * 16 + lz);
                        });
                        true
                    });
                }
            }
            let list: Vec<String> = cells.iter().map(|i| i.to_string()).collect();
            if n > 0 {
                out.push(',');
            }
            out.push_str(&format!("\"{cx},{cz}\":[{}]", list.join(",")));
        }
        out.push('}');
        std::fs::write(std::env::var("MCRS_DUMP_OUT").unwrap(), out).unwrap();
    }

    /// Canyons d'une graine autour de l'origine (chunk source, début du tracé, nombre de pas), lancé à
    /// la demande pour choisir des zones à relever sur BDS : `MCRS_DUMP_SEED=<seed> MCRS_RADIUS=<chunks>
    /// cargo test --release -p mc-rs-server --bin mc-rs-server list_canyons -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn list_canyons() {
        let seed: u64 = std::env::var("MCRS_DUMP_SEED").unwrap().parse().unwrap();
        let radius: i32 = std::env::var("MCRS_RADIUS").unwrap().parse().unwrap();
        let seeds = ChunkSeeds::new(seed);
        let probe = crate::world::worldgen::noise_chunk::BiomeProbe::new(seed);
        for sx in -radius..=radius {
            for sz in -radius..=radius {
                let mut steps = Vec::new();
                trace(&seeds, sx, sz, sx, sz, |s, _, _, _| {
                    steps.push((s.x, s.y, s.z));
                    true
                });
                {
                    if let (Some(a), Some(b)) = (steps.first(), steps.last()) {
                        let (x, y, z) = (a.0 as i32, a.1 as i32 + MIN_Y, a.2 as i32);
                        println!(
                            "{sx},{sz} {} de {:.0},{:.0},{:.0} à {:.0},{:.0},{:.0} ({} pas près de la source)",
                            probe.name(x, y, z),
                            a.0,
                            a.1 + MIN_Y as f32,
                            a.2,
                            b.0,
                            b.1 + MIN_Y as f32,
                            b.2,
                            steps.len()
                        );
                    }
                }
            }
        }
    }
}

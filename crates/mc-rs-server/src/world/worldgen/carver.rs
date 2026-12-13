//! Grottes en tunnels de Bedrock (`minecraft:cave_carver_feature`), passe `pregeneration_pass`.
//!
//! Port de `CaveFeature` du `bedrock_server` Linux 1.26.52.3 (définitions identiques en 1.26.66.1),
//! relu dans le désassemblage : départs (`0x4a8d8f0`), tunnel (`0x4a8c6a0`), salle (`0x4a8c080`),
//! creusement (`0x4a8ce90`) et constructeur (`0x4a8aed0`, constantes 40, 4, 4, 6, 4, 0.92, 0.7,
//! 0.9, 0.75). L'algorithme suit le `CaveWorldCarver` de Java, avec les tirages de Bedrock
//! (Mersenne Twister, `nextInt(n)` = reste de la division) et ses graines :
//!
//! - la graine du monde est tronquée à ses 32 bits de poids faible (`Level::getSeed`) ;
//! - `A = nextInt() | 1` et `B = nextInt() | 1` tirés d'un MT initialisé avec cette graine ;
//! - chaque chunk source `(sx, sz)` à moins de 8 chunks de la cible initialise son MT avec
//!   `(sz * B + sx * A) ^ graine` ;
//! - chaque tunnel et chaque salle initialisent leur propre MT avec `nextInt()` du parent.
//!
//! Les deux features vanilla (`underground_cave_carver_feature` et
//! `underground_extra_cave_carver_feature`) ne diffèrent que par la chance de départ et la hauteur
//! limite. Les hauteurs du carver sont des indices de volume (0 = y −64).
//!
//! Vérifié contre des mondes BDS dont un pack remplace le remplissage par de l'éponge (outil
//! `scripts/dev/world_block_classes.py`) : voir dev-docs/14-WORLD-GENERATION.md.

use super::aquifer::{Aquifer, Fluid};
use super::bedrock_random::{BedrockRandom, ChunkSeeds};
use std::sync::{Arc, LazyLock, Mutex};

use super::fifo_cache::FifoCache;
use super::noise_chunk::{grid_index, MIN_Y};
use crate::world::block_registry::BLOCKS;

/// Paramètres JSON d'un `minecraft:cave_carver_feature`.
pub(super) struct CaveCarverParams {
    skip_carve_chance: u32,
    height_limit: i32,
    y_scale: (f32, f32),
    horizontal_radius_multiplier: (f32, f32),
    vertical_radius_multiplier: (f32, f32),
    floor_level: (f32, f32),
}

/// `minecraft:underground_cave_carver_feature` (pack `vanilla_1.18.0`).
const CAVE: CaveCarverParams = CaveCarverParams {
    skip_carve_chance: 33,
    height_limit: 236,
    y_scale: (0.1, 0.9),
    horizontal_radius_multiplier: (0.7, 1.4),
    vertical_radius_multiplier: (0.8, 1.3),
    floor_level: (-1.0, -0.4),
};

/// `minecraft:underground_extra_cave_carver_feature` (pack `vanilla_1.18.0`).
const EXTRA_CAVE: CaveCarverParams = CaveCarverParams {
    skip_carve_chance: 66,
    height_limit: 103,
    ..CAVE
};

/// Constantes du constructeur de `CaveFeature`.
const START_BOUND: i32 = 40;
const ROOM_CHANCE: i32 = 4;
const EXTRA_TUNNELS: i32 = 4;
const STEEP_CHANCE: u32 = 6;
const SEGMENT_SKIP: u32 = 4;
const PITCH_FACTOR_STEEP: f32 = 0.92;
const PITCH_FACTOR: f32 = 0.7;
const PITCH_DECAY: f32 = 0.9;
const YAW_DECAY: f32 = 0.75;
/// Hauteur du volume d'un chunk de l'overworld.
const VOLUME_HEIGHT: i32 = 384;
/// Rayon de recherche des chunks sources (en chunks).
const RANGE: i32 = 8;
const PI: f32 = std::f32::consts::PI;

/// Rayons et plancher tirés une fois par départ et partagés par ses tunnels.
#[derive(Clone, Copy)]
struct Style {
    horizontal: f32,
    vertical: f32,
    floor: f32,
}

/// Ellipsoïde à creuser (le « segment » que Bedrock met en cache par chunk source).
struct Segment {
    x: f32,
    y: f32,
    z: f32,
    radius: f32,
    vertical_radius: f32,
    floor: f32,
    /// Pas courant et nombre de pas du tunnel, pour le test de portée.
    step: i32,
    steps: i32,
    thickness: f32,
}

/// `nextInt()` sans borne de Bedrock : 31 bits.
fn next_int_raw(r: &mut BedrockRandom) -> u32 {
    r.next_u32() >> 1
}

fn lerp(r: &mut BedrockRandom, (a, b): (f32, f32)) -> f32 {
    if a == b {
        return a;
    }
    a + (b - a) * r.next_float()
}

/// `sinf`/`cosf` de la glibc, arrondis correctement : le calcul en double puis l'arrondi en
/// simple donne la même valeur sur toutes les plateformes.
pub(super) fn sin(v: f32) -> f32 {
    (v as f64).sin() as f32
}

pub(super) fn cos(v: f32) -> f32 {
    (v as f64).cos() as f32
}

/// Tunnel (`0x4a8c6a0`), segments mis en cache sans test de portée.
#[allow(clippy::too_many_arguments)]
fn tunnel(
    parent: &mut BedrockRandom,
    (mut x, mut y, mut z): (f32, f32, f32),
    thickness: f32,
    mut yaw: f32,
    mut pitch: f32,
    y_scale: f32,
    start_step: i32,
    steps: i32,
    style: Style,
    out: &mut Vec<Segment>,
) {
    let mut rnd = BedrockRandom::new(next_int_raw(parent));
    let steps = if steps <= 0 {
        112 - (rnd.next_u32() % 28) as i32
    } else {
        steps
    };
    let mut branch = if steps == 1 {
        0
    } else {
        (rnd.next_u32() % (steps >> 1) as u32) as i32
    };
    let factor = if !rnd.next_u32().is_multiple_of(STEEP_CHANCE) {
        PITCH_FACTOR
    } else {
        PITCH_FACTOR_STEEP
    };
    if steps - start_step <= 0 {
        return;
    }
    branch += steps >> 2;
    let mut pitch_delta = 0.0f32;
    let mut yaw_delta = 0.0f32;
    let mut step = start_step;
    loop {
        let wave = sin(step as f32 * PI / steps as f32);
        let (cp, sp) = (cos(pitch), sin(pitch));
        x += cos(yaw) * cp;
        y += sp;
        z += sin(yaw) * cp;
        pitch *= factor;
        let f: [f32; 6] = std::array::from_fn(|_| rnd.next_float());
        let add_pitch = f[2] * (f[0] - f[1]) * 2.0;
        let add_yaw = f[5] * (f[3] - f[4]) * 4.0;
        // Largeur ajoutée (`width_modifier`) nulle dans les deux features vanilla.
        let radius = wave * thickness + 1.5;
        pitch += pitch_delta * 0.1;
        yaw += yaw_delta * 0.1;
        if thickness > 1.0 && step == branch {
            let pitch3 = pitch / 3.0;
            let t1 = rnd.next_float() * 0.5 + 0.5;
            tunnel(
                &mut rnd,
                (x, y, z),
                t1,
                yaw - std::f32::consts::FRAC_PI_2,
                pitch3,
                1.0,
                step,
                steps,
                style,
                out,
            );
            let t2 = rnd.next_float() * 0.5 + 0.5;
            tunnel(
                &mut rnd,
                (x, y, z),
                t2,
                yaw + std::f32::consts::FRAC_PI_2,
                pitch3,
                1.0,
                step,
                steps,
                style,
                out,
            );
            return;
        }
        if !rnd.next_u32().is_multiple_of(SEGMENT_SKIP) {
            out.push(Segment {
                x,
                y,
                z,
                radius,
                vertical_radius: y_scale * radius,
                floor: style.floor,
                step,
                steps,
                thickness,
            });
        }
        if step + 1 >= steps {
            return;
        }
        pitch_delta = pitch_delta * PITCH_DECAY + add_pitch;
        yaw_delta = yaw_delta * YAW_DECAY + add_yaw;
        step += 1;
    }
}

/// Salle (`0x4a8c080`) : un seul ellipsoïde, aux rayons multipliés par le style du départ.
fn room(
    parent: &mut BedrockRandom,
    params: &CaveCarverParams,
    (x, y, z): (f32, f32, f32),
    style: Style,
    out: &mut Vec<Segment>,
) {
    let size = parent.next_float();
    let mut rnd = BedrockRandom::new(next_int_raw(parent));
    let thickness = size * 6.0 + 1.0;
    let y_scale = lerp(&mut rnd, params.y_scale);
    let steps = 112 - (rnd.next_u32() % 28) as i32;
    let step = steps >> 1;
    let radius = sin(step as f32 * PI / steps as f32) * thickness + 1.5;
    out.push(Segment {
        x,
        y,
        z,
        radius: radius * style.horizontal,
        vertical_radius: y_scale * radius * style.vertical,
        floor: style.floor,
        step,
        steps,
        thickness,
    });
}

/// Départs d'un chunk source (`0x4a8d8f0`), pour le contexte « moderne » (aquifères, hauteurs
/// tirées avec `nextInt(h) + 8`).
fn source_segments(
    rnd: &mut BedrockRandom,
    params: &CaveCarverParams,
    sx: i32,
    sz: i32,
    out: &mut Vec<Segment>,
) {
    let a = rnd.next_int(START_BOUND);
    let b = rnd.next_int(a + 1);
    let count = rnd.next_int(b + 1);
    if count <= 0 || !rnd.next_u32().is_multiple_of(params.skip_carve_chance) {
        return;
    }
    for _ in 0..count {
        let z = (sz * 16 + rnd.next_int(16)) as f32;
        let y = (rnd.next_int(params.height_limit) + 8) as f32;
        let x = (sx * 16 + rnd.next_int(16)) as f32;
        let style = Style {
            horizontal: lerp(rnd, params.horizontal_radius_multiplier),
            vertical: lerp(rnd, params.vertical_radius_multiplier),
            floor: lerp(rnd, params.floor_level),
        };
        let mut tunnels = 1;
        if rnd.next_int(ROOM_CHANCE) == 0 {
            room(rnd, params, (x, y, z), style, out);
            tunnels = rnd.next_int(EXTRA_TUNNELS) + 1;
        }
        for _ in 0..tunnels {
            let yaw = rnd.next_float() * PI * 2.0;
            let pitch = (rnd.next_float() - 0.5) * 2.0 * 0.125;
            let f1 = rnd.next_float();
            let f2 = rnd.next_float();
            let mut thickness = f1 + f1 + f2;
            if rnd.next_int(10) == 0 {
                let f3 = rnd.next_float();
                let f4 = rnd.next_float();
                thickness *= f4 * f3 * 3.0 + 1.0;
            }
            let steps = 112 - rnd.next_int(28);
            tunnel(
                rnd,
                (x, y, z),
                thickness,
                yaw,
                pitch,
                1.0,
                0,
                steps,
                style,
                out,
            );
        }
    }
}

/// Bloc que le carver a le droit de creuser.
pub(super) fn carvable(block: u32) -> bool {
    // shortcut: tout sauf air, fluides et bedrock ; la liste exacte de Bedrock (fonction
    // `0x4a8ab80`, comparaisons à des types de blocs sans symbole) reste à identifier, à reprendre
    // quand un bloc non creusable par BDS apparaît dans la comparaison des grottes.
    block != BLOCKS.air && block != BLOCKS.water && block != BLOCKS.lava && block != BLOCKS.bedrock
}

/// Cases d'un ellipsoïde qui tombent dans le chunk cible (`0x4a8b1b0` puis `0x4a8ce90`), de haut en
/// bas dans chaque colonne : `visit(lx, y, lz)` avec `y` absolu.
fn segment_cells(
    params: &CaveCarverParams,
    chunk_x: i32,
    chunk_z: i32,
    s: &Segment,
    mut visit: impl FnMut(i32, i32, i32),
) {
    let mid_x = (chunk_x * 16 + 8) as f32;
    let mid_z = (chunk_z * 16 + 8) as f32;
    // Test de portée du cache : le tunnel peut-il encore atteindre ce chunk ?
    let (dx, dz) = (s.x - mid_x, s.z - mid_z);
    let left = (s.steps - s.step) as f32;
    let reach = s.thickness + 2.0 + 16.0;
    if dx * dx + dz * dz - left * left > reach * reach {
        return;
    }
    let span = s.radius + s.radius + 16.0;
    let fx = s.x.floor() as i32 as f32;
    let fz = s.z.floor() as i32 as f32;
    if fx < mid_x - span || fx > mid_x + span || fz < mid_z - span || fz > mid_z + span {
        return;
    }
    let r = s.radius;
    let vr = s.vertical_radius;
    let x0 = ((s.x - r).floor() as i32 - chunk_x * 16 - 1).max(0);
    let x1 = ((s.x + r).floor() as i32 - chunk_x * 16).min(15) + 1;
    let z0 = ((s.z - r).floor() as i32 - chunk_z * 16 - 1).max(0);
    let z1 = ((s.z + r).floor() as i32 - chunk_z * 16).min(15) + 1;
    let y_limit = (VOLUME_HEIGHT - 2).min(params.height_limit);
    let top = (vr + s.y).floor() as i32;
    let y1 = if top >= y_limit {
        y_limit
    } else {
        top.max(0) + 1
    };
    let bottom = (s.y - vr).floor() as i32 - 1;
    let y0 = if y1 < bottom { y1 } else { bottom.max(1) };
    for lx in x0..x1 {
        let ddx = ((chunk_x * 16 + lx) as f32 + 0.5 - s.x) / r;
        let ddx2 = ddx * ddx;
        for lz in z0..z1 {
            let ddz = ((chunk_z * 16 + lz) as f32 + 0.5 - s.z) / r;
            let ddz2 = ddz * ddz;
            if ddx2 + ddz2 >= 1.0 {
                continue;
            }
            for vy in (y0..y1).rev() {
                let ddy = (vy as f32 + 0.5 - s.y) / vr;
                // Bedrock teste la case `vy` mais écrit (et interroge l'aquifère) à `vy + 1` : la
                // position du bloc n'est décrémentée qu'en fin de tour de boucle.
                if s.floor < ddy && ddy * ddy + ddx2 + ddz2 < 1.0 {
                    visit(lx, vy + 1 + MIN_Y, lz);
                }
            }
        }
    }
}

/// Creuse un ellipsoïde dans la grille du chunk cible.
fn carve_segment(
    grid: &mut [u32],
    aquifer: &mut Aquifer,
    params: &CaveCarverParams,
    chunk_x: i32,
    chunk_z: i32,
    s: &Segment,
) {
    segment_cells(params, chunk_x, chunk_z, s, |lx, wy, lz| {
        let i = grid_index(lx as usize, wy, lz as usize);
        let original = grid[i];
        if !carvable(original) {
            return;
        }
        // shortcut: le soutien posé sous trois blocs tombants (types `0x0f713d10` et `0x0f71bef0` du
        // binaire, non identifiés) manque, à reprendre avec la liste de `carvable`.
        grid[i] = match aquifer.compute(chunk_x * 16 + lx, wy, chunk_z * 16 + lz, 0.0) {
            None => return,
            Some(Fluid::Air) => BLOCKS.air,
            Some(Fluid::Water) => BLOCKS.water,
            Some(Fluid::Lava) => BLOCKS.lava,
        };
        // Herbe creusée au-dessus de la terre : la terre devient de l'herbe (`0x4a8ae20`).
        if (original == BLOCKS.grass_block || original == BLOCKS.mycelium) && wy > MIN_Y {
            let below = grid_index(lx as usize, wy - 1, lz as usize);
            if grid[below] == BLOCKS.dirt {
                grid[below] = original;
            }
        }
    });
}

/// Creuse les grottes en tunnels des deux features vanilla dans la grille d'un chunk.
pub(super) fn carve_caves(
    grid: &mut [u32],
    aquifer: &mut Aquifer,
    seed: u64,
    chunk_x: i32,
    chunk_z: i32,
) {
    let seeds = ChunkSeeds::new(seed);
    for sx in chunk_x - RANGE..=chunk_x + RANGE {
        for sz in chunk_z - RANGE..=chunk_z + RANGE {
            // Les deux features rejouent la même suite de tirages : les quatre premiers décident
            // déjà si la source creuse quelque chose, sans construire tout le générateur.
            let chunk_seed = seeds.at(sx, sz);
            let [a, b, c, d] = BedrockRandom::first_outputs::<4>(chunk_seed);
            let b = b % (a % START_BOUND as u32 + 1);
            if c.is_multiple_of(b + 1) {
                continue;
            }
            for (feature, params) in [&CAVE, &EXTRA_CAVE].into_iter().enumerate() {
                if !d.is_multiple_of(params.skip_carve_chance) {
                    continue;
                }
                for s in source_segments_cached(seed, chunk_seed, feature, params, sx, sz).iter() {
                    carve_segment(grid, aquifer, params, chunk_x, chunk_z, s);
                }
            }
        }
    }
}

/// Segments d'une source, gardés : les 17 × 17 chunks à portée les relisent, et la marche des tunnels ne dépend
/// que de la source. Clé : graine du monde, chunk source, feature (grottes, grottes en plus).
type SegmentKey = (u64, i32, i32, usize);

/// Une vue de distance 16 et sa portée lisent environ 2 400 sources, dont une sur sept creuse ; quelques Ko
/// par source.
static SEGMENTS: LazyLock<Mutex<FifoCache<SegmentKey, Arc<[Segment]>>>> =
    LazyLock::new(|| Mutex::new(FifoCache::new(4096)));

fn source_segments_cached(
    seed: u64,
    chunk_seed: u32,
    feature: usize,
    params: &CaveCarverParams,
    sx: i32,
    sz: i32,
) -> Arc<[Segment]> {
    let key = (seed, sx, sz, feature);
    if let Some(segments) = SEGMENTS.lock().unwrap().get(&key) {
        return segments.clone();
    }
    let mut segments = Vec::new();
    let mut rnd = BedrockRandom::new(chunk_seed);
    source_segments(&mut rnd, params, sx, sz, &mut segments);
    let segments: Arc<[Segment]> = segments.into();
    SEGMENTS.lock().unwrap().insert(key, segments.clone());
    segments
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Outil de comparaison avec un monde BDS dont le carver principal remplit d'éponge, avec
    /// `skip_carve_chance` = 1 et le carver secondaire retiré, lancé à la demande :
    /// `MCRS_DUMP_SEED=<seed> MCRS_DUMP_CHUNKS="cx,cz…" MCRS_DUMP_OUT=<fichier.json>
    /// cargo test --release -p mc-rs-server --bin mc-rs-server dump_carved_cells -- --ignored`.
    /// Écrit `{"cx,cz": [256 colonnes (x puis z) de 144 caractères, y = -64 à 79]}`, `S` = case dans un
    /// ellipsoïde (géométrie seule, sans aquifère ni test des blocs), `#` sinon.
    #[test]
    #[ignore]
    fn dump_carved_cells() {
        let seed: u64 = std::env::var("MCRS_DUMP_SEED").unwrap().parse().unwrap();
        let chunks = std::env::var("MCRS_DUMP_CHUNKS").unwrap();
        let out = std::env::var("MCRS_DUMP_OUT").unwrap();
        let params = CaveCarverParams {
            skip_carve_chance: 1,
            ..CAVE
        };
        let seeds = ChunkSeeds::new(seed);
        let mut result = serde_json::Map::new();
        for key in chunks.split_whitespace() {
            let (cx, cz) = key.split_once(',').unwrap();
            let (cx, cz): (i32, i32) = (cx.parse().unwrap(), cz.parse().unwrap());
            let mut cells = vec![[b'#'; 144]; 256];
            let mut segments = Vec::new();
            for sx in cx - RANGE..=cx + RANGE {
                for sz in cz - RANGE..=cz + RANGE {
                    segments.clear();
                    source_segments(
                        &mut BedrockRandom::new(seeds.at(sx, sz)),
                        &params,
                        sx,
                        sz,
                        &mut segments,
                    );
                    for s in &segments {
                        segment_cells(&params, cx, cz, s, |lx, y, lz| {
                            if y < 80 {
                                cells[(lx * 16 + lz) as usize][(y - MIN_Y) as usize] = b'S';
                            }
                        });
                    }
                }
            }
            let columns: Vec<serde_json::Value> = cells
                .iter()
                .map(|c| String::from_utf8(c.to_vec()).unwrap().into())
                .collect();
            result.insert(key.to_string(), columns.into());
        }
        std::fs::write(out, serde_json::Value::Object(result).to_string()).unwrap();
    }
}

//! Grottes du Nether (`minecraft:nether_cave_carver_feature`, passe `pregeneration_pass`).
//!
//! Port de `NetherCaveFeature` du `bedrock_server` Linux 1.26.52.3, relu dans le désassemblage :
//! constructeur (`0x4f277f0`, borne des départs 10 par-dessus les constantes de `CaveFeature`),
//! parcours des chunks sources (`0x49b9630`), départs (`0x49ba710`), salle (`0x49b9850`) et tunnel
//! qui creuse lui-même chaque segment (`0x49b98f0`). L'algorithme suit le `NetherWorldCarver` de
//! Java 1.16, avec les tirages et les graines de Bedrock :
//!
//! - chaque chunk source à moins de 8 chunks de la cible initialise un MT avec la graine de chunk
//!   ([`ChunkSeeds`]) ;
//! - chaque tunnel initialise son propre MT avec `nextInt()` de son parent ;
//! - les angles passent par la table de sinus de `mce::Math` ;
//! - un segment dont la boîte touche de la lave (ou de la lave qui coule) n'est pas creusé ;
//! - seuls la netherrack, la terre, la terre stérile et l'herbe se creusent (liste `0x0f713ce0`).
//!
//! Paramètres JSON (`definitions/features/nether_cave_carver_feature.json`) : `skip_carve_chance`
//! 5, `height_limit` 120, `y_scale` 0,5, `floor_level` −0,7, `width_modifier` 0, remplissage air.

use std::sync::LazyLock;

use super::block_registry::BLOCKS;
use super::dimension_grid::DimGrid;
use super::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};
use super::worldgen::ore_features::{mce_cos, mce_sin};

/// Borne du premier tirage des départs (`NetherCaveFeature`, champ `0xf0`).
const START_BOUND: u32 = 10;
/// `skip_carve_chance` du JSON.
const SKIP_CARVE_CHANCE: u32 = 5;
/// Dernière case testée : `height_limit` − 1.
const TOP: i32 = 119;
/// `floor_level` du JSON.
const FLOOR: f32 = -0.7;
/// `y_scale` des tunnels de départ et des salles.
const Y_SCALE: f32 = 0.5;
/// Constantes de `CaveFeature` (`0x4a8aed0`).
const ROOM_CHANCE: i32 = 4;
const EXTRA_TUNNELS: i32 = 4;
const STEEP_CHANCE: u32 = 6;
const SEGMENT_SKIP: u32 = 4;
const PITCH_FACTOR_STEEP: f32 = 0.92;
const PITCH_FACTOR: f32 = 0.7;
const PITCH_DECAY: f32 = 0.9;
const YAW_DECAY: f32 = 0.75;
/// Rayon de recherche des chunks sources (en chunks).
const RANGE: i32 = 8;
const PI: f32 = std::f32::consts::PI;

/// Chunk cible et sa grille.
struct Target<'a> {
    grid: &'a mut DimGrid,
    chunk_x: i32,
    chunk_z: i32,
}

impl Target<'_> {
    fn get(&self, lx: i32, y: i32, lz: i32) -> u32 {
        self.grid
            .get_world(self.chunk_x * 16 + lx, y, self.chunk_z * 16 + lz)
    }

    fn set(&mut self, lx: i32, y: i32, lz: i32, block: u32) {
        let (wx, wz) = (self.chunk_x * 16 + lx, self.chunk_z * 16 + lz);
        self.grid.set(wx, y, wz, block);
    }
}

static NETHERRACK: LazyLock<u32> = LazyLock::new(|| BLOCKS.get("minecraft:netherrack"));
static FLOWING_LAVA: LazyLock<u32> = LazyLock::new(|| BLOCKS.get("minecraft:flowing_lava"));

/// Blocs que le carver du Nether remplace.
fn carvable(block: u32) -> bool {
    block == *NETHERRACK
        || block == BLOCKS.dirt
        || block == BLOCKS.coarse_dirt
        || block == BLOCKS.grass_block
}

fn is_lava(block: u32) -> bool {
    block == BLOCKS.lava || block == *FLOWING_LAVA
}

/// `nextInt()` sans borne : 31 bits.
fn next_int_raw(r: &mut BedrockRandom) -> u32 {
    r.next_u32() >> 1
}

/// Tunnel (`0x49b98f0`). `start_step` −1 et `steps` −1 décrivent une salle : un seul segment, après
/// un pas.
#[allow(clippy::too_many_arguments)]
fn tunnel(
    target: &mut Target,
    parent: &mut BedrockRandom,
    (mut x, mut y, mut z): (f32, f32, f32),
    thickness: f32,
    mut yaw: f32,
    mut pitch: f32,
    y_scale: f32,
    start_step: i32,
    steps: i32,
) {
    let mut rnd = BedrockRandom::new(next_int_raw(parent));
    let room = start_step == -1;
    let (steps, branch) = if steps < 1 {
        let steps = 112 - (rnd.next_u32() % 28) as i32;
        (steps, (rnd.next_u32() % (steps >> 1) as u32) as i32)
    } else if steps == 1 {
        (1, 0)
    } else {
        (steps, (rnd.next_u32() % (steps >> 1) as u32) as i32)
    };
    let start = if room { steps >> 1 } else { start_step };
    let factor = if !rnd.next_u32().is_multiple_of(STEEP_CHANCE) {
        PITCH_FACTOR
    } else {
        PITCH_FACTOR_STEEP
    };
    if start >= steps {
        return;
    }
    let branch = branch + (steps >> 2);
    let reach = 2.0 + thickness + 16.0;
    let reach2 = reach * reach;
    let mid_x = (target.chunk_x * 16 + 8) as f32;
    let mid_z = (target.chunk_z * 16 + 8) as f32;
    let mut pitch_delta = 0.0f32;
    let mut yaw_delta = 0.0f32;
    let mut step = start;
    loop {
        let radius = mce_sin(step as f32 * PI / steps as f32) * (0.0 + thickness) + 1.5;
        let cp = mce_cos(pitch);
        y += mce_sin(pitch);
        x += cp * mce_cos(yaw);
        z += cp * mce_sin(yaw);
        pitch = pitch_delta * 0.1 + pitch * factor;
        yaw += yaw_delta * 0.1;
        let f: [f32; 6] = std::array::from_fn(|_| rnd.next_float());
        pitch_delta = f[2] * (f[0] - f[1]) * 2.0 + PITCH_DECAY * pitch_delta;
        yaw_delta = f[5] * (f[3] - f[4]) * 4.0 + YAW_DECAY * yaw_delta;
        let carve = if room {
            true
        } else if thickness > 1.0 && step == branch {
            let pitch3 = pitch / 3.0;
            for side in [-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2] {
                let child = rnd.next_float() * 0.5 + 0.5;
                tunnel(
                    target,
                    &mut rnd,
                    (x, y, z),
                    child,
                    yaw + side,
                    pitch3,
                    1.0,
                    branch,
                    steps,
                );
            }
            return;
        } else {
            !rnd.next_u32().is_multiple_of(SEGMENT_SKIP)
        };
        // Un segment hors de portée du chunk ou bloqué par la lave fait passer au pas suivant, même
        // pour une salle : elle avance alors jusqu'à pouvoir creuser une fois.
        let mut done = false;
        if carve {
            let left = (steps - step) as f32;
            if reach2 < (x - mid_x) * (x - mid_x) + (z - mid_z) * (z - mid_z) - left * left {
                return;
            }
            let span = radius + radius;
            if !(span + (16.0 + mid_x) < x
                || span + (16.0 + mid_z) < z
                || x < (-16.0 + mid_x) - span
                || z < (-16.0 + mid_z) - span)
            {
                done = carve_segment(target, (x, y, z), radius, y_scale * radius);
            }
        }
        step += 1;
        if (room && done) || step >= steps {
            return;
        }
    }
}

/// Creuse l'ellipsoïde d'un segment dans le chunk cible ; `false` si sa boîte touche de la lave.
fn carve_segment(target: &mut Target, (x, y, z): (f32, f32, f32), r: f32, vr: f32) -> bool {
    let (bx, bz) = (target.chunk_x * 16, target.chunk_z * 16);
    let x0 = ((x - r).floor() as i32 - bx - 1).max(0);
    let x1 = ((x + r).floor() as i32 - bx).min(15);
    let z0 = ((z - r).floor() as i32 - bz - 1).max(0);
    let z1 = ((z + r).floor() as i32 - bz).min(15);
    let y0 = ((y - vr).floor() as i32).max(2);
    let y1 = ((y + vr).floor() as i32).min(TOP);
    if x0 > x1 || z0 > z1 {
        return true;
    }
    // Recherche de lave sur l'enveloppe de la boîte élargie d'une case en haut et en bas (deux
    // cases sous `y0`, deux au-dessus de `y1`) : arêtes en x et en z sur toute la hauteur, seulement
    // le haut et le bas à l'intérieur.
    let (top, bottom) = (y1 + 2, y0 - 2);
    if top >= bottom {
        for lx in x0..=x1 {
            for lz in z0..=z1 {
                let edge = lx == x0 || lx == x1 || lz == z0 || lz == z1;
                let mut ly = top;
                loop {
                    if (0..128).contains(&ly) && is_lava(target.get(lx, ly, lz)) {
                        return false;
                    }
                    if ly <= bottom {
                        break;
                    }
                    ly = if edge || ly != top { ly - 1 } else { bottom };
                }
            }
        }
    }
    if y0 - 1 > y1 {
        return true;
    }
    // Bedrock teste la case `ly` mais écrit à `ly + 1`, comme dans le carver de l'overworld.
    for lx in x0..=x1 {
        let dx = ((bx + lx) as f32 + 0.5 - x) / r;
        let dx2 = dx * dx;
        for lz in z0..=z1 {
            let dz = ((bz + lz) as f32 + 0.5 - z) / r;
            let dz2 = dz * dz;
            for ly in (y0 - 1..=y1).rev() {
                let dy = (ly as f32 + 0.5 - y) / vr;
                if FLOOR < dy && dy * dy + dx2 + dz2 < 1.0 && carvable(target.get(lx, ly + 1, lz)) {
                    target.set(lx, ly + 1, lz, BLOCKS.air);
                }
            }
        }
    }
    true
}

/// Départs d'un chunk source (`0x49ba710`).
fn carve_source(target: &mut Target, rnd: &mut BedrockRandom, sx: i32, sz: i32) {
    let a = rnd.next_int(START_BOUND as i32);
    let b = rnd.next_int(a + 1);
    let count = rnd.next_int(b + 1);
    let skip = rnd.next_u32() % SKIP_CARVE_CHANCE;
    if count <= 0 || skip != 0 {
        return;
    }
    for _ in 0..count {
        let z = (rnd.next_int(16) + sz * 16) as f32;
        let y = rnd.next_int(128) as f32;
        let x = (rnd.next_int(16) + sx * 16) as f32;
        let mut tunnels = 1;
        if rnd.next_int(ROOM_CHANCE) == 0 {
            let thickness = rnd.next_float() * 6.0 + 1.0;
            tunnel(target, rnd, (x, y, z), thickness, 0.0, 0.0, Y_SCALE, -1, -1);
            tunnels = rnd.next_int(EXTRA_TUNNELS) + 1;
        }
        for _ in 0..tunnels {
            let yaw = rnd.next_float() * PI * 2.0;
            let pitch = (rnd.next_float() + -0.5) * 2.0 * 0.125;
            let f1 = rnd.next_float();
            let f2 = rnd.next_float();
            let thickness = (f2 + (f1 + f1)) * 2.0;
            tunnel(target, rnd, (x, y, z), thickness, yaw, pitch, Y_SCALE, 0, 0);
        }
    }
}

/// Creuse les grottes du Nether dans la grille d'un chunk (`0x49b9630`).
pub fn carve(grid: &mut DimGrid, seed: u64, chunk_x: i32, chunk_z: i32) {
    let seeds = ChunkSeeds::new(seed);
    let mut target = Target {
        grid,
        chunk_x,
        chunk_z,
    };
    for sx in chunk_x - RANGE..=chunk_x + RANGE {
        for sz in chunk_z - RANGE..=chunk_z + RANGE {
            // Les quatre premiers tirages décident si la source creuse : inutile de construire le
            // générateur complet des autres.
            let [a, b, c, d] = BedrockRandom::first_outputs::<4>(seeds.at(sx, sz));
            let b = b % (a % START_BOUND + 1);
            let count = c % (b + 1);
            if count == 0 || !d.is_multiple_of(SKIP_CARVE_CHANCE) {
                continue;
            }
            let mut rnd = BedrockRandom::new(seeds.at(sx, sz));
            carve_source(&mut target, &mut rnd, sx, sz);
        }
    }
}

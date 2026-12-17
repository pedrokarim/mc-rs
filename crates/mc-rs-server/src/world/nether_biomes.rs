//! Biomes du Nether de BDS : quatre bruits de climat au quart de bloc, le biome le plus proche, puis un
//! zoom de Voronoï jusqu'au bloc.
//!
//! Relevé sur BDS 1.26.52.3 (Windows), constructeur de `NetherGenerator` (0x1481e6d60) :
//! - quatre couches de bruit (0x14824a450) : un Mersenne Twister initialisé avec les 32 bits faibles de la
//!   graine plus l'indice de la couche (0 à 3) crée deux bruits de Perlin de 2 octaves ; la valeur en
//!   `(x, z)` (au quart de bloc) est `(P1(x/64, 0, z/64) · n1 + P2(1,0181268 · x/64, 0, …) · n2) · 1,25`,
//!   le `NormalNoise` de Java en flottants. Les couches donnent température, humidité, altitude et
//!   étrangeté ;
//! - le biome (0x14824b460) est celui dont la cible est la plus proche, distance
//!   `poids² + Δétrangeté² + Δaltitude² + Δhumidité² + Δtempérature²`, cibles lues dans les définitions de
//!   biomes de BDS (`multinoise_generation_rules`) ;
//! - le zoom (0x14824b970 et 0x14824ff80) est le `GenLayerVoronoiZoom` de Java 1.12 en flottants, avec le
//!   générateur congruentiel des anciennes couches et la graine de base `0x86bab6d7626f4bd8`.

use super::legacy_noise::LegacyPerlinNoise;
use super::worldgen::bedrock_random::BedrockRandom;

/// Identifiants Bedrock des biomes du Nether.
pub const HELL: u32 = 8;
pub const SOULSAND_VALLEY: u32 = 178;
pub const CRIMSON_FOREST: u32 = 179;
pub const WARPED_FOREST: u32 = 180;
pub const BASALT_DELTAS: u32 = 181;

/// Cibles des biomes (température, humidité, altitude, étrangeté, poids), dans l'ordre des identifiants.
const TARGETS: [(u32, [f32; 5]); 5] = [
    (HELL, [0.0, 0.0, 0.0, 0.0, 0.0]),
    (SOULSAND_VALLEY, [0.0, -0.5, 0.0, 0.0, 0.0]),
    (CRIMSON_FOREST, [0.4, 0.0, 0.0, 0.0, 0.0]),
    (WARPED_FOREST, [0.0, 0.5, 0.0, 0.0, 0.375]),
    (BASALT_DELTAS, [-0.5, 0.0, 0.0, 0.0, 0.175]),
];

/// Multiplicateur et incrément du générateur des anciennes couches (`GenLayer` de Java).
const LCG_MUL: i64 = 0x5851_f42d_4c95_7f2d;
const LCG_ADD: i64 = 0x1405_7b7e_f767_814f;
/// Graine de base de la couche de zoom de Voronoï.
const VORONOI_SALT: i64 = 0x86ba_b6d7_626f_4bd8_u64 as i64;

#[inline]
fn lcg(state: i64, add: i64) -> i64 {
    state
        .wrapping_mul(LCG_MUL)
        .wrapping_add(LCG_ADD)
        .wrapping_mul(state)
        .wrapping_add(add)
}

/// Une couche de climat : deux bruits de Perlin de 2 octaves.
struct ClimateNoise {
    first: LegacyPerlinNoise,
    second: LegacyPerlinNoise,
    factor: f32,
}

impl ClimateNoise {
    fn new(seed: u64, index: i32) -> Self {
        let mut random = BedrockRandom::new((seed as i32).wrapping_add(index) as u32);
        let first = LegacyPerlinNoise::new(&mut random, 2);
        let second = LegacyPerlinNoise::new(&mut random, 2);
        // `1/6 / ((1/(octaves + 1) + 1) · 0,1)`, le dénominateur calculé en double.
        let factor = 0.166_666_67_f32 / ((1.0f64 / 3.0 + 1.0) * 0.1) as f32;
        Self {
            first,
            second,
            factor,
        }
    }

    fn value(&self, x: i32, z: i32) -> f32 {
        let (x, z) = (x as f32, z as f32);
        let a = self.first.sample(x * 0.015_625, 0.0, z * 0.015_625);
        let b = self.second.sample(
            x * 1.018_126_8 * 0.015_625,
            0.0,
            z * 1.018_126_8 * 0.015_625,
        );
        (b * self.second.norm() + a * self.first.norm()) * self.factor
    }
}

/// Source de biomes du Nether pour une graine.
pub struct NetherBiomeSource {
    climate: [ClimateNoise; 4],
    voronoi_seed: i64,
}

impl NetherBiomeSource {
    pub fn new(seed: u64) -> Self {
        let mut voronoi_seed = seed as i64;
        for _ in 0..3 {
            voronoi_seed = lcg(voronoi_seed, VORONOI_SALT);
        }
        Self {
            climate: std::array::from_fn(|k| ClimateNoise::new(seed, k as i32)),
            voronoi_seed,
        }
    }

    /// Biome d'une cellule de 4 × 4 blocs, avant le zoom.
    fn cell_biome(&self, x: i32, z: i32) -> u32 {
        let [t, h, a, w] = self.climate.each_ref().map(|c| c.value(x, z));
        let mut best = HELL;
        let mut best_distance = f32::MAX;
        for (id, target) in TARGETS {
            let dt = target[0] - t;
            let dh = target[1] - h;
            let da = target[2] - a;
            let dw = target[3] - w;
            let d = target[4] * target[4] + dw * dw + da * da + dh * dh + dt * dt;
            if d < best_distance {
                best = id;
                best_distance = d;
            }
        }
        best
    }

    /// Les deux décalages (x puis z) d'un coin de Voronoï, tirés dans `[-1,8 ; 1,8[`.
    fn corner_offsets(&self, x: i32, z: i32) -> (f32, f32) {
        let ws = self.voronoi_seed;
        let mut cs = ws;
        for add in [x, z, x, z] {
            cs = lcg(cs, i64::from(add));
        }
        let draw = |cs: i64| ((((cs >> 24) & 0x3ff) as f32) * 0.000_976_562_5 + -0.5) * 3.6;
        let a = draw(cs);
        let cs = lcg(cs, ws);
        (a, draw(cs))
    }

    /// Biomes des 16 × 16 colonnes du chunk (index `x * 16 + z`).
    pub fn chunk_biomes(&self, chunk_x: i32, chunk_z: i32) -> [u32; 256] {
        // Cellules couvertes : de `(16 cx - 2) >> 2` à `(16 cx + 13) >> 2`, plus la suivante pour les coins.
        let (cell_x0, cell_z0) = ((chunk_x * 16 - 2) >> 2, (chunk_z * 16 - 2) >> 2);
        const CELLS: usize = 6;
        let mut cells = [[0u32; CELLS]; CELLS];
        let mut offsets = [[(0.0f32, 0.0f32); CELLS]; CELLS];
        for i in 0..CELLS {
            for j in 0..CELLS {
                let (x, z) = (cell_x0 + i as i32, cell_z0 + j as i32);
                cells[i][j] = self.cell_biome(x, z);
                offsets[i][j] = self.corner_offsets(x << 2, z << 2);
            }
        }
        let mut out = [0u32; 256];
        for lx in 0..16i32 {
            for lz in 0..16i32 {
                let gx = chunk_x * 16 + lx - 2;
                let gz = chunk_z * 16 + lz - 2;
                let (i, j) = (
                    ((gx >> 2) - cell_x0) as usize,
                    ((gz >> 2) - cell_z0) as usize,
                );
                let corner = voronoi_corner(gx, gz, |di, dj| offsets[i + di][j + dj]);
                out[(lx * 16 + lz) as usize] = cells[i + corner.0][j + corner.1];
            }
        }
        out
    }

    /// Biome de la colonne `(x, z)`, le même que [`Self::chunk_biomes`] donne pour elle.
    pub fn column_biome(&self, x: i32, z: i32) -> u32 {
        let (gx, gz) = (x - 2, z - 2);
        let (cell_x, cell_z) = (gx >> 2, gz >> 2);
        let corner = voronoi_corner(gx, gz, |di, dj| {
            let (cx, cz) = (cell_x + di as i32, cell_z + dj as i32);
            self.corner_offsets(cx << 2, cz << 2)
        });
        self.cell_biome(cell_x + corner.0 as i32, cell_z + corner.1 as i32)
    }

    /// Colonne la plus proche de `(origin_x, origin_z)` où se trouve le biome `id`, pour `/locate biome` :
    /// biome lu par cellule de 4 × 4 blocs avant le zoom, recherche de l'Overworld
    /// ([`nearest_on_rings`](crate::world::worldgen::noise_chunk::nearest_on_rings)).
    pub fn locate(&self, origin_x: i32, origin_z: i32, id: u32) -> Option<(i32, i32)> {
        if !TARGETS.iter().any(|(target, _)| *target == id) {
            return None;
        }
        crate::world::worldgen::noise_chunk::nearest_on_rings(origin_x, origin_z, |x, z| {
            self.cell_biome(x >> 2, z >> 2) == id
        })
    }
}

/// Coin de Voronoï le plus proche de la colonne `(gx, gz)` (coordonnées déjà décalées de 2 blocs), parmi les
/// quatre coins de sa cellule : `(0 ou 1, 0 ou 1)`. `offsets(di, dj)` donne les décalages du coin.
fn voronoi_corner(
    gx: i32,
    gz: i32,
    offsets: impl Fn(usize, usize) -> (f32, f32),
) -> (usize, usize) {
    let (col, row) = ((gx & 3) as f32, (gz & 3) as f32);
    let distance = |di: usize, dj: usize| {
        let (a, b) = offsets(di, dj);
        let dx = a + di as f32 * 4.0 - col;
        let dz = b + dj as f32 * 4.0 - row;
        dx * dx + dz * dz
    };
    let d0 = distance(0, 0);
    let d1 = distance(1, 0);
    let d2 = distance(0, 1);
    let d3 = distance(1, 1);
    if d0 < d3 && d0 < d1 && d0 < d2 {
        (0, 0)
    } else if d1 < d3 && d1 < d0 && d1 < d2 {
        (1, 0)
    } else if d2 < d3 && d2 < d0 && d2 < d1 {
        (0, 1)
    } else {
        (1, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn biomes_are_deterministic_and_varied() {
        let source = NetherBiomeSource::new(4_817_747_595_384_169_343);
        assert_eq!(source.chunk_biomes(3, -2), source.chunk_biomes(3, -2));
        let mut seen = std::collections::HashSet::new();
        for cx in -40..40 {
            for cz in (-40..40).step_by(8) {
                seen.extend(source.chunk_biomes(cx * 4, cz * 4));
            }
        }
        assert_eq!(seen.len(), 5, "les cinq biomes du Nether : {seen:?}");
    }

    #[test]
    fn column_biome_matches_chunk_biomes() {
        let source = NetherBiomeSource::new(4_817_747_595_384_169_343);
        for (cx, cz) in [(0, 0), (-3, 5), (17, -11), (-40, -40)] {
            let chunk = source.chunk_biomes(cx, cz);
            for lx in 0..16 {
                for lz in 0..16 {
                    assert_eq!(
                        source.column_biome(cx * 16 + lx, cz * 16 + lz),
                        chunk[(lx * 16 + lz) as usize],
                        "colonne ({}, {})",
                        cx * 16 + lx,
                        cz * 16 + lz
                    );
                }
            }
        }
    }

    #[test]
    fn locate_finds_every_nether_biome() {
        let source = NetherBiomeSource::new(4_817_747_595_384_169_343);
        for (id, _) in TARGETS {
            let (x, z) = source.locate(0, 0, id).expect("biome du Nether trouvé");
            assert_eq!(source.cell_biome(x >> 2, z >> 2), id);
        }
        assert_eq!(
            source.locate(0, 0, 1),
            None,
            "les plaines ne sont pas dans le Nether"
        );
    }
}

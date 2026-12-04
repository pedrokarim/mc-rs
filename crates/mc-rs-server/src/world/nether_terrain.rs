//! Relief du Nether de BDS : netherrack, mer de lave et air, avant les surfaces et la décoration.
//!
//! Relevé sur BDS 1.26.52.3 (Windows) : `NetherGenerator` (constructeur 0x1481e6d60, densité 0x1481e9e90)
//! est le `ChunkProviderHell` de Java 1.12 recodé en `float`. Un Mersenne Twister initialisé avec les
//! 32 bits faibles de la graine crée dans l'ordre les bruits suivants (octaves) : 16, 16, 8 et 4 octaves
//! de Perlin, 4 octaves de simplex, 10 et 16 octaves de Perlin, 3 octaves de simplex. Le relief n'utilise
//! que les trois premiers : deux bruits « bas » et leur sélecteur, échantillonnés sur une grille de
//! 5 × 17 × 5 points (4 blocs en x et z, 8 en y), puis interpolés. Les deux bruits simplex servent aux
//! surfaces des biomes ([`super::nether_surface`]) ; les bruits de 4, 10 et 16 octaves de Perlin ne
//! servent à rien dans le Nether de BDS mais leurs tirages décalent le générateur.

use super::block_registry::BLOCKS;
use super::dimension_grid::DimGrid;
use super::legacy_noise::{LegacyPerlinNoise, LegacySimplexOctaves};
use super::worldgen::bedrock_random::BedrockRandom;
use super::worldgen::ore_features::mce_cos;

/// Hauteur du Nether.
pub const HEIGHT: i32 = 128;
/// Sous ce niveau, le vide du relief est de la lave.
const LAVA_LEVEL: i32 = 32;
/// Points de la grille : 5 en x et z, 17 en y.
const GRID_XZ: usize = 5;
const GRID_Y: usize = 17;

/// Bruits du relief, créés une fois par graine.
pub struct NetherTerrain {
    min_limit: LegacyPerlinNoise,
    max_limit: LegacyPerlinNoise,
    main: LegacyPerlinNoise,
    /// Décalage vertical de la densité par point de la grille (`cos` et resserrement en haut et en bas).
    y_offsets: [f32; GRID_Y],
    /// Bruit de profondeur des surfaces (4 octaves).
    surface_depth: LegacySimplexOctaves,
    /// Bruit des variantes de matériaux (`surface_material_adjustments`, 3 octaves).
    pub material_noise: LegacySimplexOctaves,
}

impl NetherTerrain {
    pub fn new(seed: u64) -> Self {
        let mut random = BedrockRandom::new(seed as u32);
        let min_limit = LegacyPerlinNoise::new(&mut random, 16);
        let max_limit = LegacyPerlinNoise::new(&mut random, 16);
        let main = LegacyPerlinNoise::new(&mut random, 8);
        LegacyPerlinNoise::new(&mut random, 4);
        let surface_depth = LegacySimplexOctaves::new(&mut random, 4);
        LegacyPerlinNoise::new(&mut random, 10);
        LegacyPerlinNoise::new(&mut random, 16);
        let material_noise = LegacySimplexOctaves::new(&mut random, 3);
        let mut y_offsets = [0.0f32; GRID_Y];
        for (k, offset) in y_offsets.iter_mut().enumerate() {
            let angle = k as f32 * std::f32::consts::PI;
            let cos = mce_cos(angle * 6.0 / GRID_Y as f32);
            let mut value = cos + cos;
            let mut edge = k as f32;
            if k > 8 {
                edge = 16.0 - edge;
            }
            if edge < 4.0 {
                let d = 4.0 - edge;
                value += d * d * d * -10.0;
            }
            *offset = value;
        }
        Self {
            min_limit,
            max_limit,
            main,
            y_offsets,
            surface_depth,
            material_noise,
        }
    }

    /// Profondeur de surface des 256 colonnes du chunk, index `z * 16 + x` (`loadChunk`, 0x1481ec000) :
    /// `Σ simplex2(X · a / 16 + xo, Z · a / 16 + yo) · 0,55 / a`, l'amplitude `a` partant de 1 et divisée
    /// par 2 à chaque octave.
    pub fn surface_depths(&self, chunk_x: i32, chunk_z: i32) -> [f32; 256] {
        let mut out = [0.0f32; 256];
        let (base_x, base_z) = ((chunk_x << 4) as f32, (chunk_z << 4) as f32);
        let mut amplitude = 1.0f32;
        for octave in self.surface_depth.octaves() {
            let (xo, yo) = octave.offsets();
            for z in 0..16 {
                for x in 0..16 {
                    let sx = (x as f32 + base_x) * amplitude * 0.0625 + xo;
                    let sz = (z as f32 + base_z) * amplitude * 0.0625 + yo;
                    out[z * 16 + x] += octave.sample_2d(sx, sz) * (0.55 / amplitude);
                }
            }
            amplitude *= 0.5;
        }
        out
    }

    /// Densité aux 5 × 5 × 17 points de la grille du chunk (ordre x, z, y).
    fn densities(&self, chunk_x: i32, chunk_z: i32) -> Vec<f32> {
        let origin = [(chunk_x << 2) as f32, 0.0, (chunk_z << 2) as f32];
        let size = [GRID_XZ, GRID_Y, GRID_XZ];
        let main = self.main.grid(origin, size, [8.555_15, 34.220_6, 8.555_15]);
        let min = self
            .min_limit
            .grid(origin, size, [684.412, 2_053.236, 684.412]);
        let max = self
            .max_limit
            .grid(origin, size, [684.412, 2_053.236, 684.412]);
        let mut out = vec![0.0f32; main.len()];
        for (i, value) in out.iter_mut().enumerate() {
            let k = i % GRID_Y;
            let low = min[i] * (1.0 / 512.0);
            let high = max[i] * (1.0 / 512.0);
            let t = (main[i] / 10.0 + 1.0) * 0.5;
            let mut d = if t < 0.0 {
                low
            } else if t <= 1.0 {
                (high - low) * t + low
            } else {
                high
            };
            d -= self.y_offsets[k];
            // Les trois derniers points glissent vers -10 (plafond).
            if k > GRID_Y - 4 {
                let f = (k - (GRID_Y - 4)) as f32 / 3.0;
                d = d * (1.0 - f) + -10.0 * f;
            }
            *value = d;
        }
        out
    }

    /// Pose le relief du chunk dans `grid` : netherrack où la densité interpolée est positive, lave sous
    /// le niveau 32, air ailleurs. L'interpolation suit BDS : interpolation directe (et non par pas
    /// cumulés comme Java) en x et z au quart, en y au huitième.
    pub fn fill(&self, grid: &mut DimGrid, chunk_x: i32, chunk_z: i32) {
        let d = self.densities(chunk_x, chunk_z);
        let at = |x: usize, z: usize, y: usize| d[(x * GRID_XZ + z) * GRID_Y + y];
        let (base_x, base_z) = (chunk_x * 16, chunk_z * 16);
        let netherrack = BLOCKS.get("minecraft:netherrack");
        for cx in 0..4usize {
            for cz in 0..4usize {
                for cy in 0..16usize {
                    let a = at(cx, cz, cy);
                    let b = at(cx + 1, cz, cy);
                    let c = at(cx, cz + 1, cy);
                    let e = at(cx + 1, cz + 1, cy);
                    let a1 = at(cx, cz, cy + 1);
                    let b1 = at(cx + 1, cz, cy + 1);
                    let c1 = at(cx, cz + 1, cy + 1);
                    let e1 = at(cx + 1, cz + 1, cy + 1);
                    for sz in 0..4usize {
                        let fz = sz as f32 * 0.25;
                        let low0 = (c - a) * fz + a;
                        let low1 = (c1 - a1) * fz + a1;
                        for sx in 0..4usize {
                            let fx = sx as f32 * 0.25;
                            let v0 = (((e - b) * fz + b) - low0) * fx + low0;
                            let dv = (fx * ((fz * (e1 - b1) + b1) - low1) + low1) - v0;
                            let wx = base_x + (cx * 4 + sx) as i32;
                            let wz = base_z + (cz * 4 + sz) as i32;
                            for sy in 0..8usize {
                                let y = (cy * 8 + sy) as i32;
                                let block = if 0.0 < dv * (sy as f32 * 0.125) + v0 {
                                    netherrack
                                } else if y < LAVA_LEVEL {
                                    BLOCKS.lava
                                } else {
                                    continue;
                                };
                                grid.set(wx, y, wz, block);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Générateur aléatoire du chunk (`NetherGenerator::loadChunk`, 0x1481ec000) : un Mersenne Twister
/// initialisé avec `cx · 0x9939f508 + cz · 0xf1565bd5` (les 32 bits faibles des multiplicateurs de Java
/// 1.12). Il pose le bedrock, puis sert aux surfaces des biomes.
pub fn chunk_random(chunk_x: i32, chunk_z: i32) -> BedrockRandom {
    BedrockRandom::new(
        (chunk_x as u32)
            .wrapping_mul(0x9939_f508)
            .wrapping_add((chunk_z as u32).wrapping_mul(0xf156_5bd5)),
    )
}

/// Bedrock du plancher et du plafond, colonne par colonne (x puis z) : `2 + nextInt(4)` blocs en bas sur
/// tout le chunk, puis `1 + nextInt(5)` blocs en haut.
pub fn place_bedrock(grid: &mut DimGrid, chunk_x: i32, chunk_z: i32, random: &mut BedrockRandom) {
    let (base_x, base_z) = (chunk_x * 16, chunk_z * 16);
    for x in 0..16 {
        for z in 0..16 {
            let layers = random.next_int(4) + 2;
            for y in 0..layers {
                grid.set(base_x + x, y, base_z + z, BLOCKS.bedrock);
            }
        }
    }
    for x in 0..16 {
        for z in 0..16 {
            let layers = random.next_int(5) + 1;
            for y in HEIGHT - layers..HEIGHT {
                grid.set(base_x + x, y, base_z + z, BLOCKS.bedrock);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn y_offsets_match_java_profile() {
        // `cos(k π 6 / 17) · 2`, moins `(4 - k)³ · 10` près du bas et du haut.
        let t = NetherTerrain::new(1);
        assert!((t.y_offsets[0] - (2.0 - 640.0)).abs() < 1e-3);
        assert!(
            (t.y_offsets[8] - 2.0 * (8.0 * std::f32::consts::PI * 6.0 / 17.0).cos()).abs() < 1e-3
        );
    }

    #[test]
    fn chunk_has_lava_sea_and_netherrack() {
        let terrain = NetherTerrain::new(4_817_747_595_384_169_343);
        let mut grid = DimGrid::new(0, 0, 0, HEIGHT);
        terrain.fill(&mut grid, 0, 0);
        assert!(grid.count(BLOCKS.get("minecraft:netherrack")) > 10_000);
        assert!(grid.count(BLOCKS.lava) > 0);
        assert!(grid.get_world(3, 40, 3) != BLOCKS.lava);
    }
}

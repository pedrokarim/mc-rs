//! Relief de l'End de BDS : pierre de l'End et air, avant les piliers et la décoration.
//!
//! Relevé sur BDS 1.26.52.3 (Windows) : `TheEndGenerator` (constructeur 0x1482414a0, densité 0x1482432f0,
//! remplissage 0x148243be0) est le `ChunkGeneratorEnd` de Java 1.12 recodé en `float`. Un Mersenne Twister
//! initialisé avec les 32 bits faibles de la graine crée dans l'ordre deux bruits de Perlin de 16 octaves,
//! un de 8 octaves, un bruit simplex (les îles) et trois octaves de simplex qui ne servent pas au relief.
//! La densité est échantillonnée sur une grille de 3 × 33 × 3 points (8 blocs en x et z, 4 en y), puis
//! interpolée. La hauteur des îles (`getIslandHeightValue`) donne l'île centrale et les îles extérieures.

use super::block_registry::BLOCKS;
use super::dimension_grid::DimGrid;
use super::legacy_noise::{LegacyPerlinNoise, LegacySimplexNoise};
use super::worldgen::bedrock_random::BedrockRandom;

/// Hauteur de la grille de l'End (le relief ne dépasse pas y = 128).
pub const HEIGHT: i32 = 256;
/// Points de la grille : 3 en x et z, 33 en y.
const GRID_XZ: usize = 3;
const GRID_Y: usize = 33;

/// Bruits du relief, créés une fois par graine.
pub struct EndTerrain {
    low: LegacyPerlinNoise,
    high: LegacyPerlinNoise,
    selector: LegacyPerlinNoise,
    islands: LegacySimplexNoise,
}

impl EndTerrain {
    pub fn new(seed: u64) -> Self {
        let mut random = BedrockRandom::new(seed as u32);
        let low = LegacyPerlinNoise::new(&mut random, 16);
        let high = LegacyPerlinNoise::new(&mut random, 16);
        let selector = LegacyPerlinNoise::new(&mut random, 8);
        let islands = LegacySimplexNoise::new(&mut random);
        Self {
            low,
            high,
            selector,
            islands,
        }
    }

    /// Hauteur des îles au point `(local_x, local_z)` (pas de 8 blocs) de la grille du chunk
    /// `(chunk_x, chunk_z)` (0x148244960 pour le point (1, 1)) : un dôme centré en 0, et les îles
    /// extérieures tirées par le bruit simplex sur les cellules de 8 blocs à plus de 512 blocs du centre.
    pub fn island_height(&self, chunk_x: i32, chunk_z: i32, local_x: i32, local_z: i32) -> f32 {
        let fx = (local_x + chunk_x * 2) as f32;
        let fz = (local_z + chunk_z * 2) as f32;
        let mut height = clamp_island((fz * fz + fx * fx).sqrt() * -8.0 + 100.0);
        for i in -12i64..=12 {
            let cell_x = chunk_x as i64 + i;
            let abs_x = (cell_x as i32).unsigned_abs();
            let dx = (local_x + i as i32 * -2) as f32;
            for j in -12i64..=12 {
                let cell_z = chunk_z as i64 + j;
                if (cell_z * cell_z + cell_x * cell_x) as u64 <= 4096 {
                    continue;
                }
                if self.islands.sample_2d(cell_x as f32, cell_z as f32) >= -0.9 {
                    continue;
                }
                let abs_z = (cell_z as i32).unsigned_abs();
                let mix = abs_z
                    .wrapping_mul(147)
                    .wrapping_add(abs_x.wrapping_mul(3439));
                let falloff = ((mix % 13) as i32 + 9) as f32;
                let dz = (local_z - j as i32 * 2) as f32;
                let island = clamp_island(100.0 - (dz * dz + dx * dx).sqrt() * falloff);
                if island > height {
                    height = island;
                }
            }
        }
        height
    }

    /// Densité aux 3 × 3 × 33 points de la grille du chunk (ordre x, z, y).
    fn densities(&self, chunk_x: i32, chunk_z: i32) -> Vec<f32> {
        let origin = [(chunk_x * 2) as f32, 0.0, (chunk_z * 2) as f32];
        let size = [GRID_XZ, GRID_Y, GRID_XZ];
        let selector = self
            .selector
            .grid(origin, size, [17.110_3, 4.277_575, 17.110_3]);
        let low = self.low.grid(origin, size, [1_368.824, 684.412, 1_368.824]);
        let high = self
            .high
            .grid(origin, size, [1_368.824, 684.412, 1_368.824]);
        let mut out = vec![0.0f32; low.len()];
        for x in 0..GRID_XZ {
            for z in 0..GRID_XZ {
                let island = self.island_height(chunk_x, chunk_z, x as i32, z as i32);
                let column = (x * GRID_XZ + z) * GRID_Y;
                for y in 0..GRID_Y {
                    let i = column + y;
                    let a = low[i] * 0.001_953_125;
                    let b = high[i] * 0.001_953_125;
                    let t = (selector[i] / 10.0 + 1.0) * 0.5;
                    let mixed = if t < 0.0 {
                        a
                    } else if t <= 1.0 {
                        (b - a) * t + a
                    } else {
                        b
                    };
                    out[i] = if y == GRID_Y - 1 {
                        // Dernier point : la pente du haut, constante, calculée à part par BDS.
                        (island + mixed + -8.0) * 0.718_75 + -843.75
                    } else {
                        let d = (mixed + -8.0) + island;
                        if y > 14 {
                            let s = ((y as i32 - 14) as f32 * 0.015_625).clamp(0.0, 1.0);
                            s * -3000.0 + (1.0 - s) * d
                        } else if y < 8 {
                            let s = (8 - y as i32) as f32 / 7.0;
                            s * -30.0 + (1.0 - s) * d
                        } else {
                            d
                        }
                    };
                }
            }
        }
        out
    }

    /// Pose le relief du chunk dans `grid` : pierre de l'End où la densité interpolée est positive.
    /// Interpolation directe, comme BDS : au huitième en x et z, au quart en y.
    pub fn fill(&self, grid: &mut DimGrid, chunk_x: i32, chunk_z: i32) {
        let d = self.densities(chunk_x, chunk_z);
        let at = |x: usize, z: usize, y: usize| d[(x * GRID_XZ + z) * GRID_Y + y];
        let (base_x, base_z) = (chunk_x * 16, chunk_z * 16);
        let end_stone = BLOCKS.get("minecraft:end_stone");
        for cx in 0..2usize {
            for cz in 0..2usize {
                for cy in 0..32usize {
                    let a = at(cx, cz, cy);
                    let a1 = at(cx, cz, cy + 1);
                    let b = at(cx + 1, cz, cy);
                    let b1 = at(cx + 1, cz, cy + 1);
                    let c = at(cx, cz + 1, cy);
                    let c1 = at(cx, cz + 1, cy + 1);
                    let e = at(cx + 1, cz + 1, cy);
                    let e1 = at(cx + 1, cz + 1, cy + 1);
                    for sz in 0..8usize {
                        let fz = sz as f32 * 0.125;
                        let near = (c - a) * fz + a;
                        let near1 = (c1 - a1) * fz + a1;
                        for sx in 0..8usize {
                            let fx = sx as f32 * 0.125;
                            let v0 = (((e - b) * fz + b) - near) * fx + near;
                            let dv = (fx * ((fz * (e1 - b1) + b1) - near1) + near1) - v0;
                            let wx = base_x + (cx * 8 + sx) as i32;
                            let wz = base_z + (cz * 8 + sz) as i32;
                            let y0 = (cy * 4) as i32;
                            let samples =
                                [dv * 0.0 + v0, dv * 0.25 + v0, dv * 0.5 + v0, v0 + dv * 0.75];
                            for (k, value) in samples.into_iter().enumerate() {
                                if value > 0.0 {
                                    grid.set(wx, y0 + k as i32, wz, end_stone);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Borne la hauteur d'île à [-100, 80].
fn clamp_island(value: f32) -> f32 {
    let low = if value <= -100.0 { -100.0 } else { value };
    if 80.0 < value {
        80.0
    } else {
        low
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn central_island_dome() {
        let terrain = EndTerrain::new(4_817_747_595_384_169_343);
        // Centre : 100 borné à 80 ; à 20 cellules du centre, le dôme est à -60.
        assert_eq!(terrain.island_height(0, 0, 0, 0), 80.0);
        assert_eq!(terrain.island_height(10, 0, 0, 0), -60.0);
    }

    #[test]
    fn center_chunk_is_solid_and_far_ring_is_empty() {
        let terrain = EndTerrain::new(4_817_747_595_384_169_343);
        let mut grid = DimGrid::new(0, 0, 0, HEIGHT);
        terrain.fill(&mut grid, 0, 0);
        assert!(grid.count(BLOCKS.get("minecraft:end_stone")) > 5_000);
        let mut ring = DimGrid::new(600, 0, 0, HEIGHT);
        terrain.fill(&mut ring, 600 >> 4, 0);
        assert_eq!(ring.count(BLOCKS.get("minecraft:end_stone")), 0);
    }
}

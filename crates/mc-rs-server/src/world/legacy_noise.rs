//! Bruits « anciens » de Bedrock, en flottants 32 bits, pour le Nether et l'End.
//!
//! Le terrain du Nether et de l'End de BDS ne vient pas des fonctions de densité de Java 1.18 : c'est
//! l'ancien générateur de Java 1.12 (`ChunkProviderHell`, `ChunkProviderEnd`) recodé en `float`, avec le
//! Mersenne Twister de Bedrock. Relevé sur BDS 1.26.52.3 (Windows) :
//! - `ImprovedNoise` (constructeur 0x145e29ee0) : décalages `nextFloat() · 256` en x, y, z, puis
//!   permutation de 256 entrées mélangée par `nextInt(256 - i) + i` ;
//! - remplissage d'une grille par une octave (0x145e23fc0) : la boucle de Java 1.12
//!   (`NoiseGeneratorImproved.populateNoiseArray`), y compris son cache des gradients le long de y,
//!   reproduit par deux options du bruit ;
//! - octaves : la fréquence est multipliée par 0,5 et l'amplitude par 2 à chaque octave.

use super::worldgen::bedrock_random::BedrockRandom;

/// Gradients de Perlin (les 16 de Java, table 0x14a89af90).
#[rustfmt::skip]
const GRADIENT: [[f32; 3]; 16] = [
    [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0], [1.0, -1.0, 0.0], [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0], [-1.0, 0.0, 1.0], [1.0, 0.0, -1.0], [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0], [0.0, -1.0, 1.0], [0.0, 1.0, -1.0], [0.0, -1.0, -1.0],
    [1.0, 1.0, 0.0], [0.0, -1.0, 1.0], [-1.0, 1.0, 0.0], [0.0, -1.0, -1.0],
];

#[inline]
fn grad(hash: i32, x: f32, y: f32, z: f32) -> f32 {
    let g = GRADIENT[(hash & 15) as usize];
    g[2] * z + g[1] * y + g[0] * x
}

/// Polynôme du fondu quintique sans son facteur `t³` : `(6t - 15)t + 10`.
#[inline]
fn fade_poly(t: f32) -> f32 {
    (t * 6.0 + -15.0) * t + 10.0
}

/// Une octave de bruit de Perlin (`ImprovedNoise` de Bedrock, 0x818 octets).
pub struct LegacyImprovedNoise {
    xo: f32,
    yo: f32,
    zo: f32,
    perm: [i32; 512],
}

impl LegacyImprovedNoise {
    pub fn new(random: &mut BedrockRandom) -> Self {
        let xo = random.next_float() * 256.0;
        let yo = random.next_float() * 256.0;
        let zo = random.next_float() * 256.0;
        let mut perm = [0i32; 512];
        for (i, p) in perm.iter_mut().take(256).enumerate() {
            *p = i as i32;
        }
        for i in 0..256usize {
            let j = random.next_int(256 - i as i32) as usize + i;
            perm.swap(i, j);
            perm[i + 256] = perm[i];
        }
        Self { xo, yo, zo, perm }
    }

    #[inline]
    fn p(&self, i: i32) -> i32 {
        self.perm[i as usize]
    }

    /// Valeur de l'octave en un point décalé de `(xo, yo, zo)` (0x145e27220, sans cache le long de y).
    pub fn sample(&self, x: f32, y: f32, z: f32) -> f32 {
        let (x, y, z) = (x + self.xo, y + self.yo, z + self.zo);
        let (x_floor, y_floor, z_floor) = (x.floor(), y.floor(), z.floor());
        let (fx, fy, fz) = (x - x_floor, y - y_floor, z - z_floor);
        let ix = (x_floor as i32) & 0xff;
        let iy = (y_floor as i32) & 0xff;
        let iz = (z_floor as i32) & 0xff;
        let u = fade_poly(fx) * fx * fx * fx;
        let v = fade_poly(fy) * fy * fy * fy;
        let (fx1, fy1, fz1) = (fx + -1.0, fy + -1.0, fz + -1.0);
        let a = self.p(ix) + iy;
        let b = self.p(ix + 1) + iy;
        let (aa, ba, ab, bb) = (
            self.p(a) + iz,
            self.p(b) + iz,
            self.p(a + 1) + iz,
            self.p(b + 1) + iz,
        );
        let lerp_x = |ha: i32, hb: i32, y: f32, z: f32| {
            let ga = grad(self.p(ha), fx, y, z);
            (grad(self.p(hb), fx1, y, z) - ga) * u + ga
        };
        let x00 = lerp_x(aa, ba, fy, fz);
        let x01 = lerp_x(aa + 1, ba + 1, fy, fz1);
        let x10 = lerp_x(ab, bb, fy1, fz);
        let x11 = lerp_x(ab + 1, bb + 1, fy1, fz1);
        let near = (x10 - x00) * v + x00;
        let far = (x11 - x01) * v + x01;
        (far - near) * fade_poly(fz) * fz * fz * fz + near
    }

    /// Ajoute l'octave à `out` (ordre x, z, y ; y le plus interne), échantillonnée en
    /// `(i + origin) · scale + décalage` et divisée par `amplitude`. Les gradients ne sont recalculés le
    /// long de y que quand la partie entière de y change, comme Java 1.12 : c'est ce qui donne au Nether
    /// ses strates.
    pub fn add_grid(
        &self,
        out: &mut [f32],
        origin: [f32; 3],
        size: [usize; 3],
        scale: [f32; 3],
        amplitude: f32,
    ) {
        let inv = 1.0 / amplitude;
        // Les deux options de BDS (`0x80c` et `0x80d`) sont à 1 ; la hauteur de référence vaut `yo`.
        let y_ref = scale[1] * 0.0 + self.yo;
        let mut last_y: u32 = u32::MAX;
        let (mut d1, mut d2, mut d3, mut d4) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let mut index = 0usize;
        for x in 0..size[0] {
            let fx_abs = (x as f32 + origin[0]) * scale[0] + self.xo;
            let fx_floor = fx_abs.floor();
            let ix = (fx_floor as i32) & 0xff;
            let fx = fx_abs - fx_floor;
            let u = fade_poly(fx) * fx * fx * fx;
            let fx1 = fx + -1.0;
            for z in 0..size[2] {
                let fz_abs = (z as f32 + origin[2]) * scale[2] + self.zo;
                let fz_floor = fz_abs.floor();
                let iz = (fz_floor as i32) & 0xff;
                let fz = fz_abs - fz_floor;
                let w_poly = fade_poly(fz);
                let fz1 = fz + -1.0;
                for y in 0..size[1] {
                    let fy_abs = (y as f32 + origin[1]) * scale[1] + self.yo;
                    let fy_floor = fy_abs.floor();
                    let iy = (fy_floor as i32 as u32) & 0xff;
                    let fy = fy_abs - fy_floor;
                    let recompute = if y_ref as i32 == fy_abs as i32 {
                        last_y = iy;
                        Some(y_ref - (y_ref as i32) as f32)
                    } else if iy != last_y {
                        last_y = iy;
                        Some(fy - (fy / scale[1]).floor() * scale[1])
                    } else {
                        None
                    };
                    if let Some(gy) = recompute {
                        let gy1 = gy + -1.0;
                        let a = self.p(ix) + iy as i32;
                        let b = self.p(ix + 1) + iy as i32;
                        let lerp_x = |ha: i32, hb: i32, y: f32, z: f32| {
                            let ga = grad(self.p(ha), fx, y, z);
                            (grad(self.p(hb), fx1, y, z) - ga) * u + ga
                        };
                        d1 = lerp_x(self.p(a) + iz, self.p(b) + iz, gy, fz);
                        d2 = lerp_x(self.p(a + 1) + iz, self.p(b + 1) + iz, gy1, fz);
                        d3 = lerp_x(self.p(a) + iz + 1, self.p(b) + iz + 1, gy, fz1);
                        d4 = lerp_x(self.p(a + 1) + iz + 1, self.p(b + 1) + iz + 1, gy1, fz1);
                    }
                    let v = fy * fy * fy * fade_poly(fy);
                    let near = (d2 - d1) * v + d1;
                    let far = (d4 - d3) * v + d3;
                    out[index] += ((far - near) * w_poly * fz * fz * fz + near) * inv;
                    index += 1;
                }
            }
        }
    }
}

/// Octaves de bruit de Perlin (`PerlinNoise` ancien de Bedrock).
pub struct LegacyPerlinNoise {
    octaves: Vec<LegacyImprovedNoise>,
    /// `1 / Σ 1/amplitude` : ramène la somme des octaves vers [-1, 1] (0x145e27060).
    norm: f32,
}

impl LegacyPerlinNoise {
    pub fn new(random: &mut BedrockRandom, count: usize) -> Self {
        let octaves = (0..count)
            .map(|_| LegacyImprovedNoise::new(random))
            .collect();
        let mut sum = 0.0f32;
        let mut amplitude = 1.0f32;
        for _ in 0..count {
            sum += 1.0 / amplitude;
            amplitude *= 0.5;
        }
        Self {
            octaves,
            norm: 1.0 / sum,
        }
    }

    /// Somme des octaves en un point, chacune à la fréquence `0,5^i` et divisée par elle.
    pub fn sample(&self, x: f32, y: f32, z: f32) -> f32 {
        let mut total = 0.0f32;
        let mut frequency = 1.0f32;
        for octave in &self.octaves {
            total += octave.sample(x * frequency, y * frequency, z * frequency) / frequency;
            frequency *= 0.5;
        }
        total
    }

    /// Facteur de normalisation de [`Self::sample`].
    pub fn norm(&self) -> f32 {
        self.norm
    }

    /// Grille de `size[0] × size[2] × size[1]` valeurs (ordre x, z, y), échantillonnée à partir de
    /// `origin` avec le pas `scale` pour la première octave.
    pub fn grid(&self, origin: [f32; 3], size: [usize; 3], scale: [f32; 3]) -> Vec<f32> {
        let mut out = vec![0.0f32; size[0] * size[1] * size[2]];
        let mut amplitude = 1.0f32;
        for octave in &self.octaves {
            let step = [
                amplitude * scale[0],
                amplitude * scale[1],
                amplitude * scale[2],
            ];
            octave.add_grid(&mut out, origin, size, step, amplitude);
            amplitude *= 0.5;
        }
        out
    }
}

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
//! - octaves : la fréquence est multipliée par 0,5 et l'amplitude par 2 à chaque octave ;
//! - bruit simplex (constructeur 0x145e2a730, 2D 0x145e27a70, 3D 0x145e27d50) : le `SimplexNoise` de Java
//!   en flottants, avec ses 12 gradients et ses constantes `F2`, `G2` arrondies en `float`.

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

/// Constantes du simplex 2D (`0,5 (√3 - 1)` et `(3 - √3) / 6`, 0x145e2d940).
const SIMPLEX_F2: f32 = 0.366_025_4;
const SIMPLEX_G2: f32 = 0.211_324_87;

/// `floor` du simplex de Java : `(int) v - 1` dès que `v <= 0`, même pour un entier.
#[inline]
fn fast_floor(v: f32) -> i32 {
    v as i32 - i32::from(v <= 0.0)
}

/// Une octave de bruit simplex (0x80c octets dans BDS).
pub struct LegacySimplexNoise {
    xo: f32,
    yo: f32,
    perm: [i32; 512],
}

impl LegacySimplexNoise {
    /// Trois tirages `nextFloat() · 256` puis la permutation, comme [`LegacyImprovedNoise::new`]. Le
    /// Nether passe l'option 0 : le décalage en x est le troisième tirage, celui en y le deuxième.
    pub fn new(random: &mut BedrockRandom) -> Self {
        // Le premier tirage est le décalage en z, qu'aucun des deux bruits n'utilise.
        random.next_float();
        let second = random.next_float();
        let third = random.next_float();
        let mut perm = [0i32; 512];
        for (i, p) in perm.iter_mut().take(256).enumerate() {
            *p = i as i32;
        }
        for i in 0..256usize {
            let j = random.next_int(256 - i as i32) as usize + i;
            perm.swap(i, j);
            perm[i + 256] = perm[i];
        }
        Self {
            xo: third * 256.0,
            yo: second * 256.0,
            perm,
        }
    }

    #[inline]
    fn p(&self, i: i32) -> i32 {
        self.perm[i as usize]
    }

    /// Décalages ajoutés par l'appelant aux coordonnées du bruit 2D.
    pub fn offsets(&self) -> (f32, f32) {
        (self.xo, self.yo)
    }

    /// Simplex 2D, sans décalage.
    pub fn sample_2d(&self, x: f32, y: f32) -> f32 {
        let s = (x + y) * SIMPLEX_F2;
        let i = fast_floor(x + s);
        let j = fast_floor(s + y);
        let t = (i + j) as f32 * SIMPLEX_G2;
        let y0 = y - (j as f32 - t);
        let x0 = x - (i as f32 - t);
        let (i1, j1) = if x0 <= y0 { (0, 1) } else { (1, 0) };
        let x1 = (x0 - i1 as f32) + SIMPLEX_G2;
        let y1 = (y0 - j1 as f32) + SIMPLEX_G2;
        let x2 = -1.0 + x0 + SIMPLEX_G2 + SIMPLEX_G2;
        let y2 = y0 + -1.0 + SIMPLEX_G2 + SIMPLEX_G2;
        let (ii, jj) = (i & 0xff, j & 0xff);
        let corner = |hash: i32, x: f32, y: f32| {
            let t = (0.5 - x * x) - y * y;
            if t < 0.0 {
                return 0.0;
            }
            let g = SIMPLEX_GRADIENT[(hash % 12) as usize];
            (y * g[1] + x * g[0]) * t * t * t * t
        };
        let n0 = corner(self.p(self.p(jj) + ii), x0, y0);
        let n1 = corner(self.p(self.p(jj + j1) + ii + i1), x1, y1);
        let n2 = corner(self.p(ii + self.p(jj + 1) + 1), x2, y2);
        (n0 + n1 + n2) * 70.0
    }

    /// Simplex 3D, sans décalage.
    pub fn sample_3d(&self, x: f32, y: f32, z: f32) -> f32 {
        const F3: f32 = 1.0 / 3.0;
        const G3: f32 = 1.0 / 6.0;
        let s = (x + y + z) * F3;
        let i = fast_floor(x + s);
        let j = fast_floor(y + s);
        let k = fast_floor(s + z);
        let t = (i + j + k) as f32 * G3;
        let z0 = z - (k as f32 - t);
        let y0 = y - (j as f32 - t);
        let x0 = x - (i as f32 - t);
        let (first, second) = if y0 <= x0 {
            if z0 <= y0 {
                ([1, 0, 0], [1, 1, 0])
            } else if x0 < z0 {
                ([0, 0, 1], [1, 0, 1])
            } else {
                ([1, 0, 0], [1, 0, 1])
            }
        } else if y0 < z0 {
            ([0, 0, 1], [0, 1, 1])
        } else if x0 < z0 {
            ([0, 1, 0], [0, 1, 1])
        } else {
            ([0, 1, 0], [1, 1, 0])
        };
        let (ii, jj, kk) = (i & 0xff, j & 0xff, k & 0xff);
        let hash = |o: [i32; 3]| self.p(o[0] + ii + self.p(o[1] + jj + self.p(o[2] + kk)));
        let corner = |hash: i32, x: f32, y: f32, z: f32| {
            let t = ((0.6 - x * x) - y * y) - z * z;
            if t < 0.0 {
                return 0.0;
            }
            let g = SIMPLEX_GRADIENT[(hash % 12) as usize];
            (g[2] * z + g[1] * y + g[0] * x) * t * t * t * t
        };
        let n0 = corner(hash([0, 0, 0]), x0, y0, z0);
        let n1 = corner(
            hash(first),
            (x0 - first[0] as f32) + G3,
            (y0 - first[1] as f32) + G3,
            (z0 - first[2] as f32) + G3,
        );
        let n2 = corner(
            hash(second),
            (x0 - second[0] as f32) + F3,
            (y0 - second[1] as f32) + F3,
            (z0 - second[2] as f32) + F3,
        );
        let n3 = corner(
            hash([1, 1, 1]),
            x0 + -1.0 + 0.5,
            y0 + -1.0 + 0.5,
            z0 + -1.0 + 0.5,
        );
        (n0 + n1 + n2 + n3) * 32.0
    }
}

/// Les 12 gradients du simplex de Java (table 0x14a89b110).
#[rustfmt::skip]
const SIMPLEX_GRADIENT: [[f32; 3]; 12] = [
    [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0], [1.0, -1.0, 0.0], [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0], [-1.0, 0.0, 1.0], [1.0, 0.0, -1.0], [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0], [0.0, -1.0, 1.0], [0.0, 1.0, -1.0], [0.0, -1.0, -1.0],
];

/// Octaves de bruit simplex.
pub struct LegacySimplexOctaves {
    octaves: Vec<LegacySimplexNoise>,
    /// `1 / Σ 1/amplitude`.
    norm: f32,
}

impl LegacySimplexOctaves {
    pub fn new(random: &mut BedrockRandom, count: usize) -> Self {
        let octaves = (0..count)
            .map(|_| LegacySimplexNoise::new(random))
            .collect();
        Self {
            octaves,
            norm: octave_norm(count),
        }
    }

    pub fn octaves(&self) -> &[LegacySimplexNoise] {
        &self.octaves
    }

    /// `Σ simplex3(p · f · a) / a` (amplitude `a` de 1 divisée par 2 à chaque octave), fois la
    /// normalisation (0x143907ca0).
    pub fn sample_3d_normalized(&self, x: f32, y: f32, z: f32, frequency: f32) -> f32 {
        let mut total = 0.0f32;
        let mut amplitude = 1.0f32;
        for octave in &self.octaves {
            total += octave.sample_3d(
                x * frequency * amplitude,
                y * frequency * amplitude,
                z * frequency * amplitude,
            ) / amplitude;
            amplitude *= 0.5;
        }
        total * self.norm
    }
}

/// `1 / Σ 1/amplitude` pour `count` octaves.
fn octave_norm(count: usize) -> f32 {
    let mut sum = 0.0f32;
    let mut amplitude = 1.0f32;
    for _ in 0..count {
        sum += 1.0 / amplitude;
        amplitude *= 0.5;
    }
    1.0 / sum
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
        Self {
            octaves,
            norm: octave_norm(count),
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

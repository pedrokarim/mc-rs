//! Adaptation du terrain aux pièces des structures puzzle (« barbe » de BDS 1.26.52.3, Linux, adresses de
//! l'image).
//!
//! Chaque pièce posée par l'assemblage et projetée `rigid` (vtable + 0x28 de l'élément à faux, 0xd337a80)
//! inscrit une entrée dans tous les chunks à 12 blocs au plus de sa boîte (0xd2ec770), selon le type d'ajustement
//! de la pièce (vtable + 0x88) : 0 pour les villages (0xd3801e0), 1 pour les cités antiques (0xd3ac6b0) et les
//! bastions (0xd3acac0). Entrée du type 0 (0xd30b6e0) : la boîte élargie de 2 blocs en X et en Z, et le niveau du sol,
//! `y0` plus le décalage de la pièce (1 pour la pièce de départ, 0xd3b370d ; pour les autres, la hauteur du
//! bloc puzzle de la pièce qui l'a raccordée à sa mère, 0xd3b49d3). Entrée du type 1 (0xd2edca0, puis
//! 0xd30bbd0) : la même boîte et le même sol, le centre de la boîte élargie (`x0 − 2 + (x1 − x0 + 5) / 2`,
//! division entière), son demi-côté `R = max(x1 − x0 + 5, z1 − z0 + 5) × 0,5` et deux rayons ajoutés, 1 sous le
//! sol et 5 au-dessus (0x11983f0, 0x1198988).
//!
//! En chaque bloc du chunk, la contribution (0xd2ee730) s'ajoute à la densité du terrain après le `squeeze`
//! (0x5288b10), en flottants simple précision, entrées du type 1 d'abord :
//! - type 1 : `dy = y − sol` sous le sol, 0 jusqu'au haut de la boîte, `y − y1` au-dessus ; `d` la distance
//!   du bloc au centre (avec `dy` en hauteur) et `r = R + 1` ou `R + 5` selon que `y` est au plus au sol ou
//!   au-dessus ; l'entrée ajoute `K(dx, dy, dz) × (1,5 − d / r)` si `d ≤ r` (0x119858c) ;
//! - type 0 : `0,8 × K(dx, y − sol, dz)` ;
//!
//! où `dx` et `dz` sont les distances à la boîte élargie (0 dedans) et `K` le noyau de 24 × 24 × 24 de
//! 0xd2ec2f0.
//!
//! Les structures portées de Java (`br::worldgen`, chambres d'épreuves, ruines de sentier) ont leur propre barbe
//! (0xd2f06a0), ajoutée au même endroit, en double précision : `Beardifier` de Java, avec des tables
//! précalculées en simple précision, `T(a, b, c) = 1 − √(a² + b² + c²) / 12` borné à [0, 1] (table de
//! 0xd2ef960). Pour `encapsulate` (type 4), chaque pièce rigide ajoute `0,8 × T(dx, dy, dz)`, distances à sa
//! boîte (0 dedans) ; pour `bury` (type 1), `T(2 dx, 2 dz, dy)`, `dy` mesuré depuis le sol de la pièce (`y0`
//! plus son décalage). Chaque raccord entre deux pièces ajoute `0,4 × K(dx, dy, dz)`, `dy` mesuré depuis le sol
//! du raccord.
//!
//! shortcut: barbe des bastions non appliquée au relief du Nether, et types `beard_thin`, `beard_box` de la barbe
//! de Java non portés, à reprendre si un relevé du Nether montre la barbe autour d'un bastion.

use std::sync::LazyLock;

use super::ancient_city;
use super::generate::starts_near;
use super::jigsaw::{BoundingBox, Projection};
use super::jigsaw_structure::{self, Adaptation};
use super::placement::GridStructure;
use super::village;
use crate::world::worldgen::noise_chunk::BiomeProbe;

/// Demi-côté du noyau.
const HALF: i32 = 12;
/// Côté du noyau.
const SIDE: usize = 2 * HALF as usize;
/// Poids d'une entrée du type 0 (0x11985e4).
const WEIGHT: f32 = 0.8;

/// Noyau du type 0 (0xd2ec2f0), indexé `[dz + 12][dx + 12][dy + 12]`, calculé comme BDS en simple précision :
/// `-e × r × 0,5 × E^-(e²/16 + d/16)`, avec `e = dy + 0,5`, `d = dx² + dz²` et `r` la racine carrée inverse
/// rapide (0x5f3759df, une itération de Newton) de `e²/2 + d/2`.
static KERNEL: LazyLock<Box<[f32]>> = LazyLock::new(|| {
    let mut k = vec![0.0f32; SIDE * SIDE * SIDE].into_boxed_slice();
    for z in 0..SIDE {
        let iz = z as i32 - HALF;
        for x in 0..SIDE {
            let ix = x as i32 - HALF;
            let d = (ix * ix + iz * iz) as f32;
            let d16 = d * 0.0625;
            let d2 = d * 0.5;
            for y in 0..SIDE {
                let e = ((y as i32 - HALF) as f64 + 0.5) as f32;
                let e2 = e * e;
                // `powf` de la glibc : arrondi correct, retrouvé par le calcul en double précision.
                let exp = -(e2 * 0.0625 + d16);
                let g = (std::f32::consts::E as f64).powf(exp as f64) as f32;
                let s = e2 * 0.5 + d2;
                let r = f32::from_bits(0x5f37_59df - (s.to_bits() >> 1));
                let r = (1.5 - s * 0.5 * r * r) * r;
                k[z * SIDE * SIDE + x * SIDE + y] = -e * r * 0.5 * g;
            }
        }
    }
    k
});

/// Valeur du noyau (0xd2ec220) : 0 hors de `[-12, 11]` sur un des trois axes.
fn kernel(dx: i32, dy: i32, dz: i32) -> f32 {
    let range = -HALF..HALF;
    if !range.contains(&dx) || !range.contains(&dy) || !range.contains(&dz) {
        return 0.0;
    }
    let i = (dz + HALF) as usize * SIDE * SIDE + (dx + HALF) as usize * SIDE + (dy + HALF) as usize;
    KERNEL[i]
}

/// Entrée du type 0 : boîte élargie de 2 blocs en X et en Z, et niveau du sol.
#[derive(Debug, Clone, Copy)]
struct Entry {
    bb: BoundingBox,
    ground: i32,
}

/// Entrée du type 1 (cités antiques).
#[derive(Debug, Clone, Copy)]
struct BoxEntry {
    /// Boîte élargie de 2 blocs en X et en Z.
    bb: BoundingBox,
    ground: i32,
    centre_x: i32,
    centre_z: i32,
    /// Demi-côté de la boîte élargie.
    half: f32,
}

/// Rayons ajoutés au demi-côté d'une entrée du type 1 : au plus au niveau du sol, puis au-dessus.
const BOX_BELOW: f32 = 1.0;
const BOX_ABOVE: f32 = 5.0;
/// Constante du poids d'une entrée du type 1 (0x119858c).
const BOX_FALLOFF: f32 = 1.5;

impl BoxEntry {
    fn new(b: BoundingBox, ground: i32) -> Self {
        let (w, d) = (b.x1 - b.x0 + 5, b.z1 - b.z0 + 5);
        Self {
            bb: BoundingBox {
                x0: b.x0 - 2,
                z0: b.z0 - 2,
                x1: b.x1 + 2,
                z1: b.z1 + 2,
                ..b
            },
            ground,
            centre_x: w / 2 + b.x0 - 2,
            centre_z: d / 2 + b.z0 - 2,
            half: (w as f32 * 0.5).max(d as f32 * 0.5),
        }
    }

    /// Contribution au bloc `(x, y, z)` (première boucle de 0xd2ee730).
    fn at(&self, x: i32, y: i32, z: i32) -> f32 {
        let b = &self.bb;
        let above = y > self.ground;
        // `y` borné à `[sol, y1]`, la borne haute appliquée en dernier comme BDS.
        let clamped = if y > b.y1 {
            b.y1
        } else if above {
            y
        } else {
            self.ground
        };
        let dy = y - clamped;
        let dx = (x - b.x1).max(b.x0 - x).max(0);
        let dz = (z - b.z1).max(b.z0 - z).max(0);
        let (cx, cz) = ((x - self.centre_x) as f32, (z - self.centre_z) as f32);
        let fy = dy as f32;
        let dist = (cx * cx + fy * fy + cz * cz).sqrt();
        let r = if above { BOX_ABOVE } else { BOX_BELOW } + self.half;
        let weight = if r > 0.0 && dist <= r {
            BOX_FALLOFF - dist / r
        } else {
            0.0
        };
        kernel(dx, dy, dz) * weight
    }
}

/// Table `T` de la barbe de Java (0xd2ef960), indexée `[a][c][b]` pour `a, b, c` de 0 à 11 :
/// `clampedMap(√((a/2)² + (b/2)² + (c/2)²), 0, 6, 1, 0)` arrondi en simple précision.
static JAVA_TABLE: LazyLock<Box<[f32]>> = LazyLock::new(|| {
    let n = HALF as usize;
    let mut t = vec![0.0f32; n * n * n].into_boxed_slice();
    for a in 0..n {
        for c in 0..n {
            for b in 0..n {
                let (fa, fb, fc) = (a as f64 * 0.5, b as f64 * 0.5, c as f64 * 0.5);
                let len = (fa * fa + fb * fb + fc * fc).sqrt();
                t[(a * n + c) * n + b] = (1.0 - (len / 6.0).clamp(0.0, 1.0)) as f32;
            }
        }
    }
    t
});

/// Pièce rigide d'une structure portée de Java : boîte, sol et adaptation.
#[derive(Debug, Clone, Copy)]
struct RigidEntry {
    bb: BoundingBox,
    ground: i32,
    adaptation: Adaptation,
}

/// Valeur de la table `T` pour des écarts signés : 0 si l'un d'eux sort de `]-12, 12[`.
fn table(a: i32, b: i32, c: i32) -> f64 {
    let (a, b, c) = (a.unsigned_abs(), b.unsigned_abs(), c.unsigned_abs());
    let n = HALF as u32;
    if a >= n || b >= n || c >= n {
        return 0.0;
    }
    JAVA_TABLE[((a * n + c) * n + b) as usize] as f64
}

/// Raccord d'une structure portée de Java : position et sol (`JigsawJunction`).
#[derive(Debug, Clone, Copy)]
struct JunctionEntry {
    x: i32,
    ground: i32,
    z: i32,
}

/// Entrées qui touchent un chunk.
#[derive(Debug, Default)]
pub(crate) struct TerrainAdjustment {
    entries: Vec<Entry>,
    /// Entrées du type 1.
    boxes: Vec<BoxEntry>,
    /// Pièces rigides des structures portées de Java.
    rigid: Vec<RigidEntry>,
    junctions: Vec<JunctionEntry>,
    /// Hauteurs hors desquelles aucune entrée ne contribue.
    y_min: i32,
    y_max: i32,
}

impl TerrainAdjustment {
    /// Entrées des pièces de structures puzzle inscrites dans le chunk `(cx, cz)`.
    pub(crate) fn for_chunk(seed: u64, cx: i32, cz: i32) -> Self {
        let probe = BiomeProbe::new(seed);
        let mut entries = Vec::new();
        let starts = starts_near(&probe, seed, GridStructure::Village, cx, cz, village::REACH);
        for (sx, sz) in starts {
            let Some(v) = village::layout(&probe, seed, sx, sz) else {
                continue;
            };
            for p in &v.pieces {
                if p.element.projection != Projection::Rigid {
                    continue;
                }
                let b = p.bb;
                // Chunks inscrits (0xd2ec770) : ceux de la boîte d'origine élargie de 12 blocs.
                if cx < (b.x0 - HALF) >> 4
                    || cx > (b.x1 + HALF) >> 4
                    || cz < (b.z0 - HALF) >> 4
                    || cz > (b.z1 + HALF) >> 4
                {
                    continue;
                }
                entries.push(Entry {
                    bb: BoundingBox {
                        x0: b.x0 - 2,
                        z0: b.z0 - 2,
                        x1: b.x1 + 2,
                        z1: b.z1 + 2,
                        ..b
                    },
                    ground: b.y0 + p.ground_delta,
                });
            }
        }
        let mut boxes = Vec::new();
        let starts = starts_near(
            &probe,
            seed,
            GridStructure::AncientCity,
            cx,
            cz,
            ancient_city::REACH,
        );
        for (sx, sz) in starts {
            let Some(city) = ancient_city::layout(seed, sx, sz) else {
                continue;
            };
            for p in &city.pieces {
                let b = p.bb;
                if p.element.projection != Projection::Rigid
                    || cx < (b.x0 - HALF) >> 4
                    || cx > (b.x1 + HALF) >> 4
                    || cz < (b.z0 - HALF) >> 4
                    || cz > (b.z1 + HALF) >> 4
                {
                    continue;
                }
                boxes.push(BoxEntry::new(b, b.y0 + p.ground_delta));
            }
        }
        let mut rigid = Vec::new();
        let mut junctions = Vec::new();
        let (x0, z0) = (cx * 16 - HALF, cz * 16 - HALF);
        let (x1, z1) = (cx * 16 + 15 + HALF, cz * 16 + 15 + HALF);
        for structure in jigsaw_structure::ALL {
            let starts = starts_near(&probe, seed, structure.kind, cx, cz, structure.reach);
            for (sx, sz) in starts {
                let Some(layout) = structure.layout(seed, sx, sz) else {
                    continue;
                };
                for (p, list) in layout.pieces.iter().zip(&layout.junctions) {
                    let b = p.bb;
                    // `isCloseToChunk(chunk, 12)` de Java.
                    if b.x1 < x0 || b.x0 > x1 || b.z1 < z0 || b.z0 > z1 {
                        continue;
                    }
                    if p.element.projection == Projection::Rigid {
                        rigid.push(RigidEntry {
                            bb: b,
                            ground: b.y0 + p.ground_delta,
                            adaptation: structure.adaptation,
                        });
                    }
                    for j in list {
                        if j.x > x0 && j.z > z0 && j.x < x1 && j.z < z1 {
                            junctions.push(JunctionEntry {
                                x: j.x,
                                ground: j.ground_y,
                                z: j.z,
                            });
                        }
                    }
                }
            }
        }
        let y_min = entries
            .iter()
            .map(|e| e.ground - HALF)
            .chain(boxes.iter().map(|e| e.ground - HALF))
            .chain(rigid.iter().map(|r| match r.adaptation {
                Adaptation::Encapsulate => r.bb.y0 - HALF + 1,
                Adaptation::Bury => r.ground - HALF + 1,
            }))
            .chain(junctions.iter().map(|j| j.ground - HALF))
            .min()
            .unwrap_or(0);
        let y_max = entries
            .iter()
            .map(|e| e.ground + HALF - 1)
            .chain(boxes.iter().map(|e| e.bb.y1.max(e.ground) + HALF - 1))
            .chain(rigid.iter().map(|r| match r.adaptation {
                Adaptation::Encapsulate => r.bb.y1 + HALF - 1,
                Adaptation::Bury => r.ground + HALF - 1,
            }))
            .chain(junctions.iter().map(|j| j.ground + HALF - 1))
            .max()
            .unwrap_or(-1);
        Self {
            entries,
            boxes,
            rigid,
            junctions,
            y_min,
            y_max,
        }
    }

    /// Vrai si aucune entrée ne touche le chunk.
    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
            && self.boxes.is_empty()
            && self.rigid.is_empty()
            && self.junctions.is_empty()
    }

    /// Contribution au bloc `(x, y, z)` : barbe de Bedrock (0xd2ee730, boucles des types 1 et 0), puis barbe
    /// de Java (0xd2f06a0).
    pub(crate) fn at(&self, x: i32, y: i32, z: i32) -> f64 {
        if y < self.y_min || y > self.y_max {
            return 0.0;
        }
        let mut sum = 0.0f32;
        for e in &self.boxes {
            sum += e.at(x, y, z);
        }
        for e in &self.entries {
            let dx = (e.bb.x0 - x).max(x - e.bb.x1).max(0);
            let dz = (e.bb.z0 - z).max(z - e.bb.z1).max(0);
            sum += kernel(dx, y - e.ground, dz) * WEIGHT;
        }
        let mut java = 0.0f64;
        for r in &self.rigid {
            let b = &r.bb;
            let dx = (x - b.x1).max(b.x0 - x).max(0);
            let dz = (z - b.z1).max(b.z0 - z).max(0);
            java += match r.adaptation {
                Adaptation::Encapsulate => {
                    let dy = (y - b.y1).max(b.y0 - y).max(0);
                    table(dx, dy, dz) * 0.8
                }
                Adaptation::Bury => table(2 * dx, y - r.ground, 2 * dz),
            };
        }
        let mut junctions = 0.0f64;
        for j in &self.junctions {
            junctions += kernel(x - j.x, y - j.ground, z - j.z) as f64 * 0.4;
        }
        sum as f64 + (java + junctions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kernel_pushes_up_below_ground_and_down_above() {
        // Sous le sol, le terrain est rehaussé ; au-dessus, creusé ; nul hors du noyau.
        assert!(kernel(0, -1, 0) > 0.0);
        assert!(kernel(0, 0, 0) < 0.0);
        assert_eq!(kernel(12, 0, 0), 0.0);
        assert_eq!(kernel(0, -13, 0), 0.0);
        assert!(kernel(0, 11, 0) != 0.0);
        // e = -0,5 au bloc sous le sol : r ≈ 1 / √0,125, exp(-1/64).
        let v = kernel(0, -1, 0);
        let expected = 0.5 * (1.0 / 0.125f64.sqrt()) * 0.5 * (-1.0f64 / 64.0).exp();
        assert!((v as f64 - expected).abs() < 1e-3, "{v} {expected}");
    }
}

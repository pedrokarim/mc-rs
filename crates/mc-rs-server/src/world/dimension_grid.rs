//! Grille de blocs pleine hauteur d'un chunk du Nether ou de l'End : le terrain y est posé, puis la
//! décoration et les structures, avant la sérialisation réseau.

use super::block_registry::BLOCKS;
use super::chunk_serializer;

/// Grille de blocs pleine hauteur d'un chunk, exposée à la décoration par dimension.
/// `set` accepte des coords MONDE et clippe hors du chunk (pour poser des features
/// dont le centre est dans un chunk voisin sans déborder).
pub struct DimGrid {
    cells: Vec<u32>,
    min_y: i32,
    height: i32,
    base_x: i32,
    base_z: i32,
}

impl DimGrid {
    /// Grille vide (air) d'un chunk dont le coin est en `(base_x, base_z)`.
    pub fn new(base_x: i32, base_z: i32, min_y: i32, height: i32) -> Self {
        Self {
            cells: vec![BLOCKS.air; height as usize * 256],
            min_y,
            height,
            base_x,
            base_z,
        }
    }

    /// Payload réseau du chunk : les sous-chunks de la grille, puis une section de biomes par sous-chunk
    /// (cellules de 4 × 4 × 4 blocs, `biome_at` lu au centre de chaque cellule) et le compte des blocs de
    /// bordure.
    pub fn serialize(&self, biome_at: impl Fn(i32, i32, i32) -> u32) -> Vec<u8> {
        let sub_count = (self.height / 16) as usize;
        let mut payload = Vec::with_capacity(8192);
        for sub_idx in 0..sub_count {
            let sub_y_start = self.min_y + sub_idx as i32 * 16;
            let mut blocks = [0u32; 4096];
            let mut palette: Vec<u32> = vec![BLOCKS.air];
            let mut has_blocks = false;
            for lx in 0..16usize {
                for lz in 0..16usize {
                    for ly in 0..16usize {
                        let block = self.get(lx, sub_y_start + ly as i32, lz);
                        if block == BLOCKS.air {
                            continue;
                        }
                        let pidx = palette.iter().position(|&b| b == block).unwrap_or_else(|| {
                            palette.push(block);
                            palette.len() - 1
                        });
                        blocks[(lx << 8) | (lz << 4) | ly] = pidx as u32;
                        has_blocks = true;
                    }
                }
            }
            if has_blocks {
                payload
                    .extend_from_slice(&chunk_serializer::serialize_sub_chunk(&blocks, &palette));
            } else {
                payload.push(8); // version
                payload.push(0); // 0 storage layers
            }
        }

        // Biomes 3D : une section 4×4×4 par sub-chunk, échantillonnée via `biome_at`
        // au centre de chaque cellule (mid-Y du sub-chunk).
        for sub_idx in 0..sub_count {
            let mid_y = self.min_y + sub_idx as i32 * 16 + 8;
            let mut cells = [0u32; 64];
            #[allow(clippy::needless_range_loop)]
            for cx in 0..4usize {
                for cz in 0..4usize {
                    let b = biome_at(
                        self.base_x + cx as i32 * 4 + 2,
                        mid_y,
                        self.base_z + cz as i32 * 4 + 2,
                    );
                    for cy in 0..4usize {
                        cells[(cx << 4) | (cz << 2) | cy] = b;
                    }
                }
            }
            payload.extend_from_slice(&chunk_serializer::serialize_biome_section(&cells));
        }
        payload.push(0); // border blocks count
        payload
    }

    #[inline]
    fn idx(&self, lx: usize, wy: i32, lz: usize) -> Option<usize> {
        let off = wy - self.min_y;
        if (0..self.height).contains(&off) {
            Some(off as usize * 256 + lx * 16 + lz)
        } else {
            None
        }
    }
    fn get(&self, lx: usize, wy: i32, lz: usize) -> u32 {
        self.idx(lx, wy, lz)
            .map(|i| self.cells[i])
            .unwrap_or(BLOCKS.air)
    }
    /// Pose un bloc à des coords MONDE (clippé hors du chunk courant).
    pub fn set(&mut self, wx: i32, wy: i32, wz: i32, block: u32) {
        let (lx, lz) = (wx - self.base_x, wz - self.base_z);
        if !(0..16).contains(&lx) || !(0..16).contains(&lz) {
            return;
        }
        if let Some(i) = self.idx(lx as usize, wy, lz as usize) {
            self.cells[i] = block;
        }
    }
    /// Lit un bloc à des coords MONDE (air si hors chunk/bornes).
    pub fn get_world(&self, wx: i32, wy: i32, wz: i32) -> u32 {
        let (lx, lz) = (wx - self.base_x, wz - self.base_z);
        if !(0..16).contains(&lx) || !(0..16).contains(&lz) {
            return BLOCKS.air;
        }
        self.get(lx as usize, wy, lz as usize)
    }

    /// Grille de test : sol plein `block` de `min_y` à `floor_top`, air au-dessus.
    #[cfg(test)]
    pub fn test_floor(
        base_x: i32,
        base_z: i32,
        min_y: i32,
        height: i32,
        block: u32,
        floor_top: i32,
    ) -> Self {
        let mut g = DimGrid::new(base_x, base_z, min_y, height);
        for lx in 0..16 {
            for lz in 0..16 {
                for wy in min_y..=floor_top {
                    g.set(base_x + lx, wy, base_z + lz, block);
                }
            }
        }
        g
    }

    /// Grille de test « caverne » : sol plein jusqu'à `floor_top`, vide, puis toit
    /// plein de `roof_bottom` au sommet (pour tester plafonds/glowstone).
    #[cfg(test)]
    pub fn test_cavern(
        base_x: i32,
        base_z: i32,
        height: i32,
        block: u32,
        floor_top: i32,
        roof_bottom: i32,
    ) -> Self {
        let mut g = Self::test_floor(base_x, base_z, 0, height, block, floor_top);
        for lx in 0..16 {
            for lz in 0..16 {
                for wy in roof_bottom..height {
                    g.set(base_x + lx, wy, base_z + lz, block);
                }
            }
        }
        g
    }

    /// Compte les cellules égales à `block` (tests).
    #[cfg(test)]
    pub fn count(&self, block: u32) -> usize {
        self.cells.iter().filter(|&&b| b == block).count()
    }
}

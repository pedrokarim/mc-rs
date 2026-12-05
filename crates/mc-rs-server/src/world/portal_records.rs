//! Portails du Nether connus du monde, comme la liste `PortalRecords` que BDS 1.26.66.1 garde sous la clé
//! LevelDB `portals` : dimension, coin bas du portail (`TpX`, `TpY`, `TpZ`), axe (`Xa`, `Za`) et largeur
//! (`Span`). Un portail y entre quand un joueur le traverse ou quand il est créé à l'arrivée.
//!
//! Recherche relevée sur BDS (bot qui traverse des portails) : le portail d'arrivée est le portail connu de
//! la dimension cible le plus proche du point visé (coordonnées divisées ou multipliées par 8), à 128 blocs
//! au plus sur chaque axe. Liés : 33 blocs en x dans le Nether ; 124 en x et 92 en z (155 en distance
//! euclidienne) dans l'overworld. Non lié : 130 blocs en x dans le Nether. Le joueur arrive dans la colonne
//! du portail la plus proche du point visé, au bas du portail, au centre du bloc.
//!
//! mc-rs garde la liste dans `worlds/<monde>/portals.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tracing::warn;

use super::chunk_cache::ChunkCache;
use super::nether_portal_build::is_portal_block;

/// Distance maximale, sur chaque axe, entre le point visé et un portail connu.
// shortcut: limite mesurée entre 124 (lié) et 130 (non lié), 128 retenu ; relever 128 et 129 si un écart
// apparaît.
const SEARCH_RADIUS: i32 = 128;
const FILE_NAME: &str = "portals.json";

/// Un portail du Nether connu, champs de `PortalRecords` de BDS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PortalRecord {
    pub dim_id: i32,
    /// Largeur de l'intérieur du portail, le long de son axe.
    pub span: u8,
    pub tp_x: i32,
    pub tp_y: i32,
    pub tp_z: i32,
    /// 1 si le portail s'étend le long de x.
    pub xa: u8,
    /// 1 si le portail s'étend le long de z.
    pub za: u8,
}

impl PortalRecord {
    /// Colonnes de l'intérieur du portail (x, z).
    fn columns(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        (0..self.span as i32).map(|i| {
            (
                self.tp_x + i * self.xa as i32,
                self.tp_z + i * self.za as i32,
            )
        })
    }

    /// Position d'arrivée (pieds) : colonne la plus proche de `target`, au bas du portail.
    pub fn arrival(&self, target: [i32; 2]) -> [f32; 3] {
        let (x, z) = self
            .columns()
            .min_by_key(|&(x, z)| {
                let (dx, dz) = ((x - target[0]) as i64, (z - target[1]) as i64);
                dx * dx + dz * dz
            })
            .unwrap_or((self.tp_x, self.tp_z));
        [x as f32 + 0.5, self.tp_y as f32 + 0.5, z as f32 + 0.5]
    }
}

#[derive(Debug, Default)]
pub struct PortalRecords {
    records: Vec<PortalRecord>,
    path: Option<PathBuf>,
}

impl PortalRecords {
    /// Liste du monde `world_dir` (vide si le fichier manque) ; `None` : pas de sauvegarde.
    pub fn load(world_dir: Option<&Path>) -> Self {
        let path = world_dir.map(|d| d.join(FILE_NAME));
        let records = path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        Self { records, path }
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let result = serde_json::to_string_pretty(&self.records)
            .map_err(std::io::Error::other)
            .and_then(|json| std::fs::write(path, json));
        if let Err(e) = result {
            warn!("[portails] sauvegarde impossible : {e}");
        }
    }

    pub fn records(&self) -> &[PortalRecord] {
        &self.records
    }

    /// Portail connu de `dim` le plus proche de `target` (x, z), à `SEARCH_RADIUS` au plus sur chaque axe.
    pub fn find(&self, dim: i32, target: [i32; 2]) -> Option<PortalRecord> {
        self.records
            .iter()
            .filter(|r| {
                r.dim_id == dim
                    && (r.tp_x - target[0]).abs() <= SEARCH_RADIUS
                    && (r.tp_z - target[1]).abs() <= SEARCH_RADIUS
            })
            .min_by_key(|r| {
                let (dx, dz) = ((r.tp_x - target[0]) as i64, (r.tp_z - target[1]) as i64);
                dx * dx + dz * dz
            })
            .copied()
    }

    /// Ajoute un portail s'il n'est pas déjà connu.
    pub fn add(&mut self, record: PortalRecord) {
        if !self.records.contains(&record) {
            self.records.push(record);
            self.save();
        }
    }
}

/// Le portail du Nether qui contient le bloc (x, y, z) de `dim` : coin bas, axe et largeur.
pub fn record_at(cache: &mut ChunkCache, dim: i32, x: i32, y: i32, z: i32) -> Option<PortalRecord> {
    if !is_portal_block(cache, x, y, z) {
        return None;
    }
    let mut bottom = y;
    while is_portal_block(cache, x, bottom - 1, z) {
        bottom -= 1;
    }
    let along_x = is_portal_block(cache, x - 1, y, z) || is_portal_block(cache, x + 1, y, z);
    let (sx, sz) = if along_x { (1, 0) } else { (0, 1) };
    let (mut min_x, mut min_z) = (x, z);
    while is_portal_block(cache, min_x - sx, y, min_z - sz) {
        min_x -= sx;
        min_z -= sz;
    }
    let mut span = 1u8;
    while span < 21 && is_portal_block(cache, min_x + sx * span as i32, y, min_z + sz * span as i32)
    {
        span += 1;
    }
    Some(PortalRecord {
        dim_id: dim,
        span,
        tp_x: min_x,
        tp_y: bottom,
        tp_z: min_z,
        xa: sx as u8,
        za: sz as u8,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(dim: i32, x: i32, z: i32, xa: u8) -> PortalRecord {
        PortalRecord {
            dim_id: dim,
            span: 2,
            tp_x: x,
            tp_y: 33,
            tp_z: z,
            xa,
            za: 1 - xa,
        }
    }

    #[test]
    fn search_matches_bds_links() {
        let mut list = PortalRecords::load(None);
        list.add(record(1, 17, 3, 0));
        list.add(record(0, 1176, 24, 1));
        // Relevés de BDS : liés à 33 blocs (Nether) et à 124 × 92 blocs (overworld), pas à 130.
        assert_eq!(list.find(1, [50, 5]), Some(record(1, 17, 3, 0)));
        assert_eq!(list.find(0, [1052, 116]), Some(record(0, 1176, 24, 1)));
        assert_eq!(list.find(1, [147, 3]), None);
        assert_eq!(list.find(0, [17, 3]), None);
    }

    #[test]
    fn arrival_uses_nearest_column() {
        // BDS : (17.5, 33.5, 4.5) pour le portail (17, 33, 3) le long de z visé depuis (50, 5).
        assert_eq!(record(1, 17, 3, 0).arrival([50, 5]), [17.5, 33.5, 4.5]);
        // (1176.5, 120.5, 24.5) pour le portail (1176, 120, 24) le long de x visé depuis (1052, 116).
        let overworld = PortalRecord {
            tp_y: 120,
            ..record(0, 1176, 24, 1)
        };
        assert_eq!(overworld.arrival([1052, 116]), [1176.5, 120.5, 24.5]);
    }
}

//! Positions suivies du monde : magnétites des boussoles liées, comme la base `PositionTrackingDB` de BDS.
//!
//! Relevé sur BDS 1.26.70.3 (suite `objets`, `sur-bloc-compass`) : une boussole cliquée sur une magnétite devient
//! `lodestone_compass` avec `trackingHandle` (entier, 1 pour la première), et le joueur reçoit
//! `PositionTrackingDBServerBroadcast` (mise à jour, `status` 0). Quand la magnétite disparaît (recouverte par
//! `/fill` au harnais suivant), BDS envoie au tick du changement l'action `Destroy` avec `status` 2.
//!
//! mc-rs garde la liste dans `worlds/<monde>/position_tracking.json`.
// shortcut: le stockage de BDS n'est pas relevé (le monde `parity` du banc est remis à neuf à chaque passe, la base
// lue après le harnais n'a plus aucune clé de suivi) ; à relever en lisant la LevelDB d'un monde BDS gardé après le
// lien d'une boussole, pour une migration des mondes entre les deux serveurs.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mc_rs_proto::packets::tracking::{
    tracking_action, PositionTrackingDbServerBroadcast, TrackedPosition,
};
use serde::{Deserialize, Serialize};
use tracing::warn;

use super::worlds::Worlds;

const FILE_NAME: &str = "position_tracking.json";
/// `status` d'une magnétite en place, puis disparue (valeurs de BDS 1.26.70.3).
const STATUS_VALID: i8 = 0;
const STATUS_DESTROYED: i8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    dimension: i32,
    position: [i32; 3],
    status: i8,
}

impl Entry {
    fn tracked(&self) -> TrackedPosition {
        TrackedPosition {
            dimension: self.dimension,
            position: self.position,
            status: self.status,
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Stored {
    entries: BTreeMap<i32, Entry>,
}

#[derive(Debug, Default)]
pub struct PositionTracking {
    stored: Stored,
    path: Option<PathBuf>,
}

impl PositionTracking {
    /// Liste du monde `world_dir` (vide si le fichier manque) ; `None` : pas de sauvegarde.
    pub fn load(world_dir: Option<&Path>) -> Self {
        let path = world_dir.map(|d| d.join(FILE_NAME));
        let stored = path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        Self { stored, path }
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let result = serde_json::to_string_pretty(&self.stored)
            .map_err(std::io::Error::other)
            .and_then(|json| std::fs::write(path, json));
        if let Err(e) = result {
            warn!("[positions suivies] sauvegarde impossible : {e}");
        }
    }

    /// Lie une boussole à la magnétite `position` de `dimension` : identifiant de l'entrée de cette magnétite,
    /// créée au besoin (1, 2… dans l'ordre), et le paquet de mise à jour pour le joueur.
    // shortcut: une magnétite déjà suivie garde son identifiant ; BDS n'a été relevé qu'avec une boussole et une
    // magnétite, à relever avec deux boussoles sur la même magnétite
    pub fn link(&mut self, dimension: i32, position: [i32; 3]) -> (i32, Vec<u8>) {
        let existing = self.stored.entries.iter().find_map(|(&id, e)| {
            (e.dimension == dimension && e.position == position && e.status == STATUS_VALID)
                .then_some(id)
        });
        let id = existing.unwrap_or_else(|| {
            let id = self
                .stored
                .entries
                .keys()
                .next_back()
                .map_or(1, |last| last + 1);
            self.stored.entries.insert(
                id,
                Entry {
                    dimension,
                    position,
                    status: STATUS_VALID,
                },
            );
            self.save();
            id
        });
        (id, self.broadcast(id))
    }

    /// Réponse à `PositionTrackingDBClientRequest` : l'entrée connue, ou « introuvable ».
    pub fn broadcast(&self, id: i32) -> Vec<u8> {
        let packet = match self.stored.entries.get(&id) {
            Some(entry) => PositionTrackingDbServerBroadcast {
                action: if entry.status == STATUS_VALID {
                    tracking_action::UPDATE
                } else {
                    tracking_action::DESTROY
                },
                tracking_id: id,
                entry: Some(entry.tracked()),
            },
            // shortcut: réponse « introuvable » sans entrée, jamais relevée chez BDS ; à relever avec une boussole
            // liée dans un autre monde
            None => PositionTrackingDbServerBroadcast {
                action: tracking_action::NOT_FOUND,
                tracking_id: id,
                entry: None,
            },
        };
        packet.encode()
    }

    /// Magnétites suivies dont le bloc a changé, dans un chunk chargé : l'entrée passe à `status` 2 et le paquet
    /// `Destroy` part pour tous les joueurs.
    // shortcut: `Destroy` envoyé à tous les joueurs ; BDS n'a été relevé qu'avec un seul joueur, à relever avec
    // un second joueur loin de la magnétite
    pub fn check_destroyed(&mut self, worlds: &Worlds) -> Vec<Vec<u8>> {
        let mut destroyed = Vec::new();
        for (&id, entry) in &mut self.stored.entries {
            if entry.status != STATUS_VALID {
                continue;
            }
            let [x, y, z] = entry.position;
            let still_there = worlds
                .get(entry.dimension)
                .lock()
                .map_or(true, |mut cache| {
                    !cache.is_loaded(x, z)
                        || crate::block::state::short_name(cache.get_block(x, y, z)) == "lodestone"
                });
            if !still_there {
                entry.status = STATUS_DESTROYED;
                destroyed.push(
                    PositionTrackingDbServerBroadcast {
                        action: tracking_action::DESTROY,
                        tracking_id: id,
                        entry: Some(entry.tracked()),
                    }
                    .encode(),
                );
            }
        }
        if !destroyed.is_empty() {
            self.save();
        }
        destroyed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_start_at_one_and_a_lodestone_keeps_its_id() {
        let mut tracking = PositionTracking::load(None);
        let (first, packet) = tracking.link(0, [2, 200, 0]);
        assert_eq!(first, 1);
        assert_eq!(packet[0], tracking_action::UPDATE);
        assert_eq!(tracking.link(0, [2, 200, 0]).0, 1);
        assert_eq!(tracking.link(1, [2, 200, 0]).0, 2);
    }

    #[test]
    fn an_unknown_id_is_not_found() {
        let tracking = PositionTracking::load(None);
        assert_eq!(tracking.broadcast(7)[0], tracking_action::NOT_FOUND);
    }
}

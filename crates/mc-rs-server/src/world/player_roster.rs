//! Joueurs en jeu et leur sommeil, partagés par toutes les connexions comme les dimensions (`Worlds`). Ils
//! remplissent le compte des joueurs endormis (`LevelEventGeneric` 9801) que BDS 1.26.66.1 envoie à la connexion,
//! à chaque changement de dimension et à chaque mort, avant que la boucle principale ait vu le paquet.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mc_rs_proto::packets::dimension::SleepingPlayers;

/// Joueur entré en jeu : s'il dort, et son rang dans la liste des joueurs (couleur de `PlayerList`).
#[derive(Clone, Copy)]
struct RosterEntry {
    sleeping: bool,
    rank: usize,
}

/// Couleur de chaque rang dans la liste des joueurs (ARGB), relevée sur BDS 1.26.70.3 avec dix joueurs (harnais
/// `paquets-du-client/couleurs-des-joueurs`).
const LIST_COLOURS: [u32; 10] = [
    0xFFED_EDED,
    0xFF54_FFFF,
    0xFFFF_A900,
    0xFFBD_EC9F,
    0xFFFD_FDAE,
    0xFFFF_54FF,
    0xFFA9_A9A9,
    0xFFA6_C3FF,
    0xFF54_FF54,
    0xFFE6_7B78,
];

/// Identifiant d'entité de chaque joueur entré en jeu, et s'il dort.
#[derive(Clone, Default)]
pub struct PlayerRoster(Arc<Mutex<HashMap<u64, RosterEntry>>>);

impl PlayerRoster {
    /// Le joueur entre en jeu (paquets d'avant StartGame).
    ///
    /// Rend son rang dans la liste des joueurs : le plus petit rang libre, comme BDS (un joueur qui entre reprend le
    /// rang de celui qui est parti). Le rang donne la couleur (`list_colour`) et l'index du joueur dans ses
    /// métadonnées (rang + 1, clé 27).
    pub fn join(&self, runtime_id: u64) -> usize {
        let Ok(mut players) = self.0.lock() else {
            return 0;
        };
        if let Some(entry) = players.get(&runtime_id) {
            return entry.rank;
        }
        let rank = (0..)
            .find(|rank| players.values().all(|entry| entry.rank != *rank))
            .unwrap_or(0);
        players.insert(
            runtime_id,
            RosterEntry {
                sleeping: false,
                rank,
            },
        );
        rank
    }

    /// Couleur d'un rang dans la liste des joueurs.
    // shortcut: palette relevée jusqu'à dix joueurs, reprise depuis le début au-delà ; à mesurer sur un serveur de
    // plus de dix places
    pub fn list_colour(rank: usize) -> u32 {
        LIST_COLOURS[rank % LIST_COLOURS.len()]
    }

    /// Le joueur quitte le serveur.
    pub fn leave(&self, runtime_id: u64) {
        if let Ok(mut players) = self.0.lock() {
            players.remove(&runtime_id);
        }
    }

    /// Le joueur se couche ou se lève.
    pub fn set_sleeping(&self, runtime_id: u64, sleeping: bool) {
        if let Ok(mut players) = self.0.lock() {
            if let Some(entry) = players.get_mut(&runtime_id) {
                entry.sleeping = sleeping;
            }
        }
    }

    /// Compte envoyé aux joueurs. BDS compte aussi le joueur qui est dans le Nether dans
    /// `overworldPlayerCount`.
    // shortcut: relevé avec un seul joueur (1, 1, 0) ; les deux premiers champs comptent tous les joueurs comme
    // Allay `encodeSleepingIndicator`, à mesurer avec deux joueurs dont un hors de l'Overworld
    pub fn sleeping_players(&self) -> SleepingPlayers {
        let (players, sleeping) = self
            .0
            .lock()
            .map(|p| (p.len(), p.values().filter(|e| e.sleeping).count()))
            .unwrap_or((0, 0));
        let players = players.max(1) as i32;
        SleepingPlayers {
            able_to_sleep: players,
            overworld_player_count: players,
            sleeping_player_count: sleeping as i32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_players_and_sleepers() {
        let roster = PlayerRoster::default();
        roster.join(1);
        assert_eq!(
            roster.sleeping_players(),
            SleepingPlayers {
                able_to_sleep: 1,
                overworld_player_count: 1,
                sleeping_player_count: 0,
            }
        );
        roster.join(2);
        roster.set_sleeping(2, true);
        let counts = roster.sleeping_players();
        assert_eq!(counts.overworld_player_count, 2);
        assert_eq!(counts.sleeping_player_count, 1);
        roster.leave(2);
        roster.set_sleeping(2, true);
        assert_eq!(roster.sleeping_players().sleeping_player_count, 0);
    }

    #[test]
    fn list_colour_takes_lowest_free_rank() {
        let roster = PlayerRoster::default();
        assert_eq!(roster.join(1), 0);
        assert_eq!(roster.join(2), 1);
        assert_eq!(roster.join(3), 2);
        // Le joueur qui revient dans les paquets d'avant StartGame (changement de dimension) garde son rang.
        assert_eq!(roster.join(2), 1);
        roster.leave(2);
        assert_eq!(roster.join(4), 1);
        assert_eq!(PlayerRoster::list_colour(1), 0xFF54_FFFF);
    }
}

//! Joueurs en jeu et leur sommeil, partagés par toutes les connexions comme les dimensions (`Worlds`). Ils
//! remplissent le compte des joueurs endormis (`LevelEventGeneric` 9801) que BDS 1.26.66.1 envoie à la connexion,
//! à chaque changement de dimension et à chaque mort, avant que la boucle principale ait vu le paquet.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mc_rs_proto::packets::dimension::SleepingPlayers;

/// Identifiant d'entité de chaque joueur entré en jeu, et s'il dort.
#[derive(Clone, Default)]
pub struct PlayerRoster(Arc<Mutex<HashMap<u64, bool>>>);

impl PlayerRoster {
    /// Le joueur entre en jeu (paquets d'avant StartGame).
    pub fn join(&self, runtime_id: u64) {
        if let Ok(mut players) = self.0.lock() {
            players.insert(runtime_id, false);
        }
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
            if let Some(state) = players.get_mut(&runtime_id) {
                *state = sleeping;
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
            .map(|p| (p.len(), p.values().filter(|s| **s).count()))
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
}

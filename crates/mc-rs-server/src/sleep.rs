//! Nuit passée en dormant : compte à rebours de PMMP (`World::$sleepTicks`, relancé à chaque coucher) puis
//! `World::checkSleep`, qui saute au matin et réveille tout le monde. PMMP exige que tous les joueurs dorment ;
//! la règle `playersSleepingPercentage` (100 par défaut, donc le même résultat) suit Nukkit `Level::checkSleep` :
//! spectateurs exclus, part de dormeurs comparée au pourcentage.
//!
//! Le joueur lui-même (coucher, réveil, lit occupé) est dans `connection/sleep.rs`.

use std::collections::HashMap;
use std::net::SocketAddr;

use crate::connection::Connection;
use crate::world::tick::WorldState;

/// PMMP `World::TIME_NIGHT`.
pub const TIME_NIGHT: i32 = 13000;
/// PMMP `World::TIME_SUNRISE`.
pub const TIME_SUNRISE: i32 = 23000;
/// PMMP `World::TIME_FULL`.
pub const TIME_FULL: i32 = 24000;
/// Ticks de jeu entre un coucher et la vérification (PMMP `Player::sleepOn` : `setSleepTicks(60)`).
pub const SLEEP_DELAY: u32 = 60;

/// Il fait nuit : on peut dormir (PMMP `Bed::onInteract`, `World::checkSleep`).
pub fn is_night(time: i32) -> bool {
    (TIME_NIGHT..TIME_SUNRISE).contains(&time.rem_euclid(TIME_FULL))
}

/// Assez de joueurs dorment : un au moins, et `percentage` % des joueurs comptés.
pub fn enough_sleeping(sleeping: usize, players: usize, percentage: i32) -> bool {
    sleeping > 0 && sleeping as i64 * 100 >= i64::from(percentage.max(0)) * players as i64
}

/// Ticks du serveur (100 par seconde) par tick de jeu (20 par seconde).
const SERVER_TICKS_PER_GAME_TICK: u32 = 5;

/// Compte à rebours du monde (PMMP `World::$sleepTicks`), compté en ticks du serveur comme l'heure du monde
/// (`WorldState::tick`) : la boucle principale peut lancer plusieurs ticks de jeu des joueurs par tranche de 5.
#[derive(Debug, Default)]
pub struct SleepClock {
    ticks: u32,
}

impl SleepClock {
    /// Un tick du serveur, après l'heure du monde (PMMP `World::actuallyDoTick`) : reprend les comptes posés par
    /// les joueurs (coucher : 60 ticks de jeu, réveil : 0), décompte, et vérifie à zéro.
    pub fn tick(
        &mut self,
        connections: &mut HashMap<SocketAddr, Connection>,
        world: &mut WorldState,
        percentage: i32,
    ) {
        for conn in connections.values_mut() {
            if let Some(ticks) = conn.player.sleep_ticks_request.take() {
                self.ticks = ticks * SERVER_TICKS_PER_GAME_TICK;
            }
        }
        if self.ticks == 0 {
            return;
        }
        self.ticks -= 1;
        if self.ticks == 0 {
            check_sleep(connections, world, percentage);
        }
    }
}

/// PMMP `World::checkSleep` : la nuit, si assez de joueurs de l'Overworld dorment, l'heure passe au matin et
/// tous se réveillent.
fn check_sleep(
    connections: &mut HashMap<SocketAddr, Connection>,
    world: &mut WorldState,
    percentage: i32,
) {
    let counted = || {
        connections
            .values()
            .filter(|c| c.is_in_game() && c.current_dimension == 0 && c.gamemode != 3)
    };
    let players = counted().count();
    let sleeping = counted().filter(|c| c.player.sleeping.is_some()).count();
    if !enough_sleeping(sleeping, players, percentage) {
        return;
    }
    let time = world.time.rem_euclid(TIME_FULL);
    if !is_night(time) {
        return;
    }
    world.set_time(world.time + TIME_FULL - time);
    for conn in connections.values_mut() {
        if conn.is_in_game() && conn.current_dimension == 0 {
            conn.stop_sleep();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn night_is_from_13000_to_23000() {
        assert!(!is_night(12999));
        assert!(is_night(13000));
        assert!(is_night(22999));
        assert!(!is_night(23000));
        assert!(is_night(24000 + 18000));
    }

    #[test]
    fn sleeping_percentage() {
        // 100 % (défaut, PMMP) : tout le monde.
        assert!(!enough_sleeping(1, 2, 100));
        assert!(enough_sleeping(2, 2, 100));
        // 50 % : un sur deux, deux sur trois.
        assert!(enough_sleeping(1, 2, 50));
        assert!(!enough_sleeping(1, 3, 50));
        assert!(enough_sleeping(2, 3, 50));
        // 0 % : il faut tout de même un dormeur.
        assert!(!enough_sleeping(0, 3, 0));
        assert!(enough_sleeping(1, 3, 0));
    }
}

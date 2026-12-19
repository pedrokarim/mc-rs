//! Horloge du monde envoyée au client par SyncWorldClocks, comme BDS.
//!
//! Relevé sur BDS 1.26.66.1 (`bds-capture parity`) : BDS n'envoie plus aucun SetTime. À la connexion, il
//! envoie l'état de l'horloge de l'Overworld (avant StartGame) puis le registre complet (horloge et six
//! marqueurs, après ItemRegistry) ; ensuite l'état seul toutes les 256 ticks de jeu et à chaque `/time`.
//! L'horloge n'est jamais « en pause », même avec `doDaylightCycle` à faux. Les identifiants sont le hash
//! FNV-1 64 bits du nom (`minecraft:overworld` → 7194480507151251734).

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use mc_rs_proto::packets::world::{SyncWorldClocks, TimeMarker, WorldClock};

/// Nom de l'horloge de l'Overworld, aussi paramètre des réponses de `/time`.
pub const OVERWORLD_CLOCK: &str = "minecraft:overworld";

/// Période de l'état envoyé sans changement d'heure, en ticks de jeu (BDS : un toutes les 12,8 s).
pub const SYNC_PERIOD_GAME_TICKS: u32 = 256;

/// Marqueurs de l'horloge de l'Overworld, dans l'ordre de BDS : nom, heure (période 24 000).
const OVERWORLD_MARKERS: [(&str, i32); 6] = [
    ("minecraft:sunrise", 23_000),
    ("minecraft:night", 13_000),
    ("minecraft:noon", 6_000),
    ("minecraft:midnight", 18_000),
    ("minecraft:day", 1_000),
    ("minecraft:sunset", 12_000),
];

const DAY_LENGTH: i32 = 24_000;

/// Full name of a clock or marker as a command names it: BDS 1.26.70.3 reads a name without a namespace in
/// `minecraft:` (`day`, `overworld`) and compares names case-sensitively (`DAY` is unknown).
pub fn qualified_name(name: &str) -> String {
    if name.contains(':') {
        name.to_string()
    } else {
        format!("minecraft:{name}")
    }
}

/// Time of day of a marker of the Overworld clock (`minecraft:day` or `day`).
pub fn marker_time(name: &str) -> Option<i32> {
    let name = qualified_name(name);
    OVERWORLD_MARKERS
        .iter()
        .find(|(marker, _)| *marker == name)
        .map(|&(_, time)| time)
}

/// Heure courante du monde, publiée par `WorldState` pour les connexions qui entrent en jeu (elles
/// n'ont pas accès à l'état du monde).
static CURRENT_TIME: AtomicI32 = AtomicI32::new(0);
/// Clock paused by `/time pause`, published the same way.
static CURRENT_PAUSED: AtomicBool = AtomicBool::new(false);

pub fn publish_time(time: i32) {
    CURRENT_TIME.store(time, Ordering::Relaxed);
}

pub fn current_time() -> i32 {
    CURRENT_TIME.load(Ordering::Relaxed)
}

pub fn publish_paused(paused: bool) {
    CURRENT_PAUSED.store(paused, Ordering::Relaxed);
}

pub fn current_paused() -> bool {
    CURRENT_PAUSED.load(Ordering::Relaxed)
}

/// FNV-1 64 bits (multiplication puis ou exclusif), hash des noms d'horloges et de marqueurs chez BDS.
fn clock_id(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325, |hash: u64, byte| {
        hash.wrapping_mul(0x0000_0100_0000_01b3) ^ u64::from(byte)
    })
}

/// État de l'horloge de l'Overworld (SyncWorldClocks, charge 0). `paused` is set by `/time pause` only:
/// BDS 1.26.70.3 sends `Paused` true after it, and false with `doDaylightCycle` off.
pub fn sync_state(time: i32, paused: bool) -> Vec<u8> {
    SyncWorldClocks::SyncState(vec![(clock_id(OVERWORLD_CLOCK), time, paused)]).encode()
}

/// Registre des horloges envoyé à la connexion (SyncWorldClocks, charge 1).
pub fn registry(time: i32, paused: bool) -> Vec<u8> {
    let markers = OVERWORLD_MARKERS
        .iter()
        .map(|&(name, marker_time)| TimeMarker {
            id: clock_id(name),
            name: name.to_string(),
            time: marker_time,
            period: Some(DAY_LENGTH),
        })
        .collect();
    SyncWorldClocks::InitializeRegistry(vec![WorldClock {
        id: clock_id(OVERWORLD_CLOCK),
        name: OVERWORLD_CLOCK.to_string(),
        time,
        paused,
        markers,
    }])
    .encode()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_match_bds() {
        // Identifiants relevés sur BDS 1.26.66.1.
        assert_eq!(clock_id(OVERWORLD_CLOCK), 7_194_480_507_151_251_734);
        assert_eq!(clock_id("minecraft:sunrise"), 2_625_810_911_898_139_949);
        assert_eq!(clock_id("minecraft:sunset"), 16_664_792_990_819_124_822);
    }

    #[test]
    fn sizes_match_bds() {
        // Tailles des paquets de BDS pour l'heure 104 : 14 et 237 octets.
        assert_eq!(sync_state(104, false).len(), 14);
        assert_eq!(registry(104, false).len(), 237);
    }
}

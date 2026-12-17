//! Capteurs sculk (`sculk_sensor`, `calibrated_sculk_sensor`) : une vibration (bloc posé ou cassé par un joueur)
//! dans leur rayon les réveille au bout d'autant de ticks que de blocs parcourus ; ils émettent alors une
//! puissance qui baisse avec la distance, et un comparateur lit la fréquence de la vibration. Phases de
//! `sculk_sensor_phase` : 0 au repos, 1 actif, 2 en recharge.
//!
//! PMMP, Allay et dragonfly n'ont pas de capteur sculk. Modèle de vanilla (`SculkSensorBlock`,
//! `VibrationSystem`), chaque valeur vérifiée sur BDS 1.26.70.3 (suite `capteurs`, harnais `sculk-pose`,
//! `sculk-casse`, `sculk-calibre`) :
//! - rayon 8 (16 pour le calibré), arrivée `floor(distance)` ticks après l'événement ;
//! - puissance `max(1, 15 - floor(15 x distance / rayon))` : 10 à 3 blocs du simple, 13 du calibré, 12 à 2 blocs ;
//! - fréquence lue par le comparateur pendant la phase active : 13 pour un bloc posé, 12 pour un bloc cassé ;
//! - phase active de 30 ticks (10 pour le calibré), puis recharge de 10 ticks ; la puissance tombe avec la phase
//!   active ; son `power.on.sculk_sensor` à l'activation, `power.off.sculk_sensor` au retour au repos, joués au
//!   coin du bloc.

use super::{notify_source, MAX_POWER};
use crate::block::behavior::{Behavior, PlaceContext, Transaction};
use crate::block::facing::Facing;
use crate::block::families::{oriented, player_facing};
use crate::block::state;
use crate::block::world::BlockWorld;

const PHASE: &str = "sculk_sensor_phase";
const INACTIVE: i32 = 0;
const ACTIVE: i32 = 1;
const COOLDOWN: i32 = 2;

/// Fréquence d'un bloc posé (vanilla `GameEvent.BLOCK_PLACE`).
pub const BLOCK_PLACE: u8 = 13;
/// Fréquence d'un bloc cassé (vanilla `GameEvent.BLOCK_DESTROY`).
pub const BLOCK_DESTROY: u8 = 12;

/// Vibration reçue par un capteur : en route tant que le capteur est au repos, puis lue pendant la phase active.
#[derive(Debug, Clone, Copy)]
pub struct Vibration {
    pub frequency: u8,
    pub power: u8,
    distance: f32,
}

/// Capteur sculk, simple ou calibré.
pub struct SculkSensor;

fn calibrated(id: u32) -> bool {
    state::short_name(id) == "calibrated_sculk_sensor"
}

fn is_sensor(id: u32) -> bool {
    matches!(
        state::short_name(id),
        "sculk_sensor" | "calibrated_sculk_sensor"
    )
}

fn phase(id: u32) -> i32 {
    state::get_int(id, PHASE).unwrap_or(INACTIVE)
}

fn range(id: u32) -> f32 {
    if calibrated(id) {
        16.0
    } else {
        8.0
    }
}

/// Vanilla `VibrationSystem::getRedstoneStrengthForDistance`.
fn strength(distance: f32, range: f32) -> u8 {
    (15 - (15.0 * distance / range).floor() as i32).clamp(1, MAX_POWER as i32) as u8
}

/// Un événement de fréquence `frequency` a lieu au bloc `source` : chaque capteur au repos à portée reçoit la
/// vibration. Deux vibrations en route vers le même capteur : la plus proche l'emporte.
// shortcut: seuls les blocs posés et cassés par un joueur vibrent, sans la laine qui bloque les vibrations ni la
// fréquence d'entrée du capteur calibré ; à étendre (pas, projectiles, explosions…) avec un harnais par source.
pub fn vibrate(w: &mut BlockWorld, source: [i32; 3], frequency: u8) {
    let reach = 16;
    let center = |p: [i32; 3]| [p[0] as f32 + 0.5, p[1] as f32 + 0.5, p[2] as f32 + 0.5];
    let from = center(source);
    let mut heard = Vec::new();
    for x in source[0] - reach..=source[0] + reach {
        for z in source[2] - reach..=source[2] + reach {
            if !w.is_loaded([x, 0, z]) {
                continue;
            }
            for y in source[1] - reach..=source[1] + reach {
                let pos = [x, y, z];
                let id = w.get(pos);
                if !is_sensor(id) || phase(id) != INACTIVE || pos == source {
                    continue;
                }
                let to = center(pos);
                let distance = (0..3)
                    .map(|i| (to[i] - from[i]).powi(2))
                    .sum::<f32>()
                    .sqrt();
                if distance <= range(id) {
                    heard.push((pos, id, distance));
                }
            }
        }
    }
    for (pos, id, distance) in heard {
        let vibration = Vibration {
            frequency,
            power: strength(distance, range(id)),
            distance,
        };
        let pending = &mut w.redstone().vibrations;
        if pending.get(&pos).is_some_and(|v| v.distance <= distance) {
            continue;
        }
        pending.insert(pos, vibration);
        w.schedule(pos, distance.floor() as u64);
    }
}

/// Sortie du comparateur : la fréquence de la vibration pendant la phase active (vanilla
/// `SculkSensorBlock::getAnalogOutputSignal`).
pub fn comparator_value(w: &BlockWorld, pos: [i32; 3], id: u32) -> u8 {
    if phase(id) != ACTIVE {
        return 0;
    }
    w.cache
        .block_updates
        .redstone
        .vibrations
        .get(&pos)
        .map_or(0, |v| v.frequency)
}

fn set_phase(w: &mut BlockWorld, pos: [i32; 3], id: u32, phase: i32) {
    if let Some(new_id) = state::with_int(id, PHASE, phase) {
        w.set(pos, new_id);
    }
}

fn corner(pos: [i32; 3]) -> [f32; 3] {
    [pos[0] as f32, pos[1] as f32, pos[2] as f32]
}

impl Behavior for SculkSensor {
    /// Capteur calibré posé par un joueur : tourné dans la direction de son regard, comme vanilla
    /// `CalibratedSculkSensorBlock` (BDS 1.26.70.3, `blocs-masse/sculk` : nord pour un regard au lacet 146°).
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let mut id = ctx.block;
        if calibrated(id) {
            if let Some(facing) = player_facing(ctx) {
                id = oriented::write_horizontal(id, facing).unwrap_or(id);
            }
        }
        tx.add(ctx.replace_pos, id);
        true
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        match phase(id) {
            INACTIVE => {
                if !w.redstone().vibrations.contains_key(&pos) {
                    return;
                }
                set_phase(w, pos, id, ACTIVE);
                w.world_sound("power.on.sculk_sensor", corner(pos));
                notify_source(w, pos);
                w.schedule(pos, if calibrated(id) { 10 } else { 30 });
            }
            ACTIVE => {
                set_phase(w, pos, id, COOLDOWN);
                w.redstone().vibrations.remove(&pos);
                notify_source(w, pos);
                w.schedule(pos, 10);
            }
            _ => {
                set_phase(w, pos, id, INACTIVE);
                w.world_sound("power.off.sculk_sensor", corner(pos));
            }
        }
    }

    fn weak_power(&self, w: &BlockWorld, pos: [i32; 3], id: u32, _face: Facing) -> u8 {
        if phase(id) != ACTIVE {
            return 0;
        }
        w.cache
            .block_updates
            .redstone
            .vibrations
            .get(&pos)
            .map_or(0, |v| v.power)
    }

    /// Vanilla `getDirectSignal` : puissance forte vers le bloc du dessus seulement.
    fn strong_power(&self, w: &BlockWorld, pos: [i32; 3], id: u32, face: Facing) -> u8 {
        if face == Facing::Up {
            self.weak_power(w, pos, id, face)
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strength_falls_with_distance() {
        // Relevés de BDS 1.26.70.3 (suite `capteurs`).
        assert_eq!(strength(3.0, 8.0), 10);
        assert_eq!(strength(2.0, 8.0), 12);
        assert_eq!(strength(3.0, 16.0), 13);
        assert_eq!(strength(14.32, 16.0), 2);
        assert_eq!(strength(8.0, 8.0), 1);
    }
}

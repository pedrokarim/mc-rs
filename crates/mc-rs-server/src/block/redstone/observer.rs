//! Observateur (Allay `BlockObserverBaseComponentImpl`) : `minecraft:facing_direction` désigne la face qui
//! observe ; tout changement d'état du bloc de ce côté programme une impulsion (`powered_bit`) émise par la face
//! opposée, puissance faible et forte 15.

use super::MAX_POWER;
use crate::block::behavior::{Behavior, PlaceContext, Transaction};
use crate::block::facing::{self, Facing};
use crate::block::state;
use crate::block::world::BlockWorld;

pub struct Observer;

const FACING: &str = "minecraft:facing_direction";

/// Délai entre le changement observé et l'impulsion, en ticks de jeu.
pub const ACTIVATION_DELAY: u64 = 2;
/// Durée de l'impulsion.
pub const PULSE: u64 = 2;

fn facing_from_name(name: &str) -> Option<Facing> {
    Some(match name {
        "down" => Facing::Down,
        "up" => Facing::Up,
        "north" => Facing::North,
        "south" => Facing::South,
        "west" => Facing::West,
        "east" => Facing::East,
        _ => return None,
    })
}

fn facing_name(face: Facing) -> &'static str {
    match face {
        Facing::Down => "down",
        Facing::Up => "up",
        Facing::North => "north",
        Facing::South => "south",
        Facing::West => "west",
        Facing::East => "east",
    }
}

/// Face observée.
pub fn observed_face(id: u32) -> Option<Facing> {
    if state::short_name(id) != "observer" {
        return None;
    }
    facing_from_name(state::get_str(id, FACING)?)
}

fn powered(id: u32) -> bool {
    state::get_bool(id, "powered_bit").unwrap_or(false)
}

/// Délai jusqu'à l'impulsion d'un observateur qui voit un changement au tick `now` : 2 ticks, ou 3 pour que
/// l'impulsion tombe sur un tick impair, juste avant une évaluation du circuit (ticks pairs). Relevé sur BDS
/// 1.26.66.1 (seize bascules d'un bloc observé, à des ticks de parité variée) : l'observateur s'allume 2 ou
/// 3 ticks après le changement, la lampe qu'il alimente toujours un tick après lui.
fn activation_delay(now: u64) -> u64 {
    ACTIVATION_DELAY + u64::from((now + ACTIVATION_DELAY).is_multiple_of(2))
}

/// Le bloc en `pos` a changé d'état : les observateurs tournés vers lui programment leur impulsion.
pub fn on_observed_change(w: &mut BlockWorld, pos: [i32; 3]) {
    let delay = activation_delay(w.now_tick());
    for face in Facing::ALL {
        let other = face.side(pos);
        let id = w.get(other);
        if observed_face(id) == Some(face.opposite()) && !powered(id) && !w.is_scheduled(other) {
            w.schedule(other, delay);
        }
    }
}

impl Observer {
    fn set_powered(w: &mut BlockWorld, pos: [i32; 3], id: u32, on: bool) {
        let Some(new_id) = state::with_bool(id, "powered_bit", on) else {
            return;
        };
        // Producteur : ses voisins et le bloc qu'il alimente le voient à l'évaluation suivante du circuit
        // (`redstone::on_state_change`).
        w.set(pos, new_id);
    }
}

impl Behavior for Observer {
    /// Allay `getPlacementFacing` : la face observée regarde dans le sens du regard du joueur (vers le haut ou
    /// le bas au-delà de 45°).
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let face = match ctx.player {
            Some(p) if p.pitch > 45.0 => Facing::Down,
            Some(p) if p.pitch < -45.0 => Facing::Up,
            Some(p) => facing::horizontal_facing_from_yaw(p.yaw),
            None => Facing::South,
        };
        let id = state::with_str(ctx.block, FACING, facing_name(face)).unwrap_or(ctx.block);
        tx.add(ctx.replace_pos, id);
        true
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if powered(id) {
            Self::set_powered(w, pos, id, false);
        } else {
            Self::set_powered(w, pos, id, true);
            // Allay : l'observateur voisin voit le changement pendant `setBlockState`, avant que la fin de
            // l'impulsion soit programmée ; il passe donc avant elle au même tick (horloge de 6 ticks sur BDS).
            on_observed_change(w, pos);
            w.schedule(pos, PULSE);
        }
    }

    fn weak_power(&self, _w: &BlockWorld, _pos: [i32; 3], id: u32, face: Facing) -> u8 {
        if powered(id) && observed_face(id).map(Facing::opposite) == Some(face) {
            MAX_POWER
        } else {
            0
        }
    }

    fn strong_power(&self, w: &BlockWorld, pos: [i32; 3], id: u32, face: Facing) -> u8 {
        self.weak_power(w, pos, id, face)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run};
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn observer_pulses_when_the_watched_block_changes() {
        // Le bloc observé change à un tick pair puis à un tick impair : l'observateur s'allume 2 ou 3 ticks
        // plus tard, toujours sur un tick impair, et la lampe un tick après lui (BDS 1.26.66.1).
        for wait in [3, 4] {
            let mut cache = flat_cache("observer");
            let y = ground(&mut cache);
            // Observe l'ouest, sortie à l'est vers une lampe.
            let observer =
                state::with_str(BLOCKS.get("minecraft:observer"), FACING, "west").unwrap();
            cache.set_block(1, y, 0, observer);
            cache.set_block(2, y, 0, BLOCKS.get("minecraft:redstone_lamp"));
            run(&mut cache, wait);
            assert!(!powered(block(&cache, [1, y, 0])));
            cache.set_block(0, y, 0, BLOCKS.stone);
            let changed = cache.block_updates.now();
            let mut on = None;
            for _ in 0..4 {
                run(&mut cache, 1);
                if powered(block(&cache, [1, y, 0])) {
                    on = Some(cache.block_updates.tick);
                    break;
                }
            }
            let on = on.expect("impulsion");
            assert!(matches!(on - changed, 2 | 3), "{changed} → {on}");
            assert!(!on.is_multiple_of(2), "{on}");
            assert_eq!(state::short_name(block(&cache, [2, y, 0])), "redstone_lamp");
            run(&mut cache, 1);
            assert_eq!(
                state::short_name(block(&cache, [2, y, 0])),
                "lit_redstone_lamp"
            );
            assert!(powered(block(&cache, [1, y, 0])));
            run(&mut cache, 1);
            assert!(!powered(block(&cache, [1, y, 0])));
        }
    }

    #[test]
    fn two_facing_observers_make_a_six_tick_clock() {
        // Relevé sur BDS 1.26.66.1 : chaque observateur s'allume toutes les 6 ticks de jeu, 2 ticks après l'autre.
        let mut cache = flat_cache("observer_clock");
        let y = ground(&mut cache);
        let east = state::with_str(BLOCKS.get("minecraft:observer"), FACING, "east").unwrap();
        let west = state::with_str(BLOCKS.get("minecraft:observer"), FACING, "west").unwrap();
        cache.set_block(1, y, 0, west);
        run(&mut cache, 1);
        cache.set_block(0, y, 0, east);
        let mut lit = Vec::new();
        for tick in 0..40 {
            run(&mut cache, 1);
            if powered(block(&cache, [0, y, 0])) {
                lit.push(tick);
            }
        }
        let starts: Vec<i32> = lit
            .iter()
            .zip(std::iter::once(&-10).chain(lit.iter()))
            .filter(|(t, prev)| **t != **prev + 1)
            .map(|(t, _)| *t)
            .collect();
        let periods: Vec<i32> = starts.windows(2).map(|p| p[1] - p[0]).collect();
        assert!(periods.len() >= 4, "{starts:?}");
        assert!(periods.iter().all(|&p| p == 6), "{starts:?}");
    }
}

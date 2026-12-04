//! Récepteurs : lampe de redstone, et réaction à la puissance des portes, trappes, portillons, bloc de notes et
//! TNT (appelée depuis leur comportement, `families::openable`, `families::note`, `families::fire`).

use super::{is_powered, power_edge};
use crate::block::behavior::Behavior;
use crate::block::facing::Facing;
use crate::block::state;
use crate::block::world::BlockWorld;

// ------------------------------------------------------------------------------------------------ Lampe

/// Lampe de redstone (`redstone_lamp`, `lit_redstone_lamp`) : s'allume dès qu'elle est alimentée, s'éteint
/// 4 ticks après la perte de puissance (vanilla `RedstoneLampBlock`, Allay `BlockRedstoneLampBaseComponentImpl`).
pub struct Lamp;

/// Délai d'extinction d'une lampe, en ticks de jeu.
pub const LAMP_OFF_DELAY: u64 = 4;

fn lamp_lit(id: u32) -> bool {
    state::short_name(id) == "lit_redstone_lamp"
}

impl Behavior for Lamp {
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let powered = is_powered(w, pos);
        if lamp_lit(id) {
            if !powered && !w.is_scheduled(pos) {
                w.schedule(pos, LAMP_OFF_DELAY);
            }
        } else if powered {
            if let Some(lit) = state::convert(id, "minecraft:lit_redstone_lamp") {
                w.set(pos, lit);
            }
        }
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if lamp_lit(id) && !is_powered(w, pos) {
            if let Some(off) = state::convert(id, "minecraft:redstone_lamp") {
                w.set(pos, off);
            }
        }
    }
}

// -------------------------------------------------------------------------------------------- Portes…

/// Porte (deux moitiés), trappe ou portillon en `pos` : sur un front de puissance (l'une ou l'autre moitié pour
/// une porte), l'état `open_bit` suit la puissance. Rend le nouvel état d'ouverture s'il change.
pub fn openable_power(
    w: &mut BlockWorld,
    pos: [i32; 3],
    other_half: Option<[i32; 3]>,
) -> Option<bool> {
    let powered = is_powered(w, pos) || other_half.is_some_and(|other| is_powered(w, other));
    let edge = power_edge(w, pos, powered);
    if let Some(other) = other_half {
        // Les deux moitiés partagent le même front.
        if powered {
            w.redstone().powered.insert(other);
        } else {
            w.redstone().powered.remove(&other);
        }
    }
    edge
}

// -------------------------------------------------------------------------------------- Bloc de notes

/// Bloc de notes : joue sa note sur un front montant (Allay `BlockNoteblockBaseComponentImpl`).
pub fn note_power(w: &mut BlockWorld, pos: [i32; 3]) {
    let powered = is_powered(w, pos);
    if power_edge(w, pos, powered) == Some(true) {
        crate::block::families::note::play(w, pos);
    }
}

// ------------------------------------------------------------------------------------------------- TNT

/// TNT alimentée : allumée (vanilla `TntBlock::neighborChanged`, mèche de 80 ticks).
pub fn tnt_power(w: &mut BlockWorld, pos: [i32; 3]) -> bool {
    if is_powered(w, pos) {
        crate::block::families::fire::Tnt::ignite(w, pos, 80);
        return true;
    }
    false
}

/// Une porte est-elle haute (pour trouver l'autre moitié) ?
pub fn door_other_half(pos: [i32; 3], top: bool) -> [i32; 3] {
    if top {
        Facing::Down.side(pos)
    } else {
        Facing::Up.side(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run};
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn lamp_lights_at_once_and_goes_off_after_four_ticks() {
        let mut cache = flat_cache("lamp");
        let y = ground(&mut cache);
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:redstone_lamp"));
        cache.set_block(1, y, 0, BLOCKS.get("minecraft:redstone_block"));
        run(&mut cache, 1);
        assert!(lamp_lit(block(&cache, [0, y, 0])));
        cache.set_block(1, y, 0, BLOCKS.air);
        run(&mut cache, 4);
        assert!(lamp_lit(block(&cache, [0, y, 0])));
        run(&mut cache, 1);
        assert!(!lamp_lit(block(&cache, [0, y, 0])));
    }
}

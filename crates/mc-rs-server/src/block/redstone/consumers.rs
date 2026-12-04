//! Récepteurs : lampe de redstone, et front de puissance des récepteurs sans propriété « alimenté » (portes,
//! trappes et portillons de `families::openable`, bloc de notes de `families::note`).

use super::{is_powered, power_edge};
use crate::block::behavior::Behavior;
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

/// Récepteur sans propriété « alimenté » (porte, trappe, portillon, bloc de notes) : front de puissance reçue par
/// l'une des positions `parts` (les deux moitiés d'une porte), retenu sous la clé `key`. `Some(true)` front
/// montant, `Some(false)` descendant, `None` sans changement.
pub fn power_front(w: &mut BlockWorld, key: [i32; 3], parts: &[[i32; 3]]) -> Option<bool> {
    let powered = parts.iter().any(|&p| is_powered(w, p));
    power_edge(w, key, powered)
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

    #[test]
    fn powered_trapdoor_opens_and_a_hand_opened_one_stays_open() {
        let mut cache = flat_cache("trapdoor_power");
        let y = ground(&mut cache);
        let trapdoor = BLOCKS.get("minecraft:spruce_trapdoor");
        cache.set_block(0, y, 0, trapdoor);
        run(&mut cache, 1);
        let open = |cache: &crate::world::chunk_cache::ChunkCache| {
            state::get_bool(block(cache, [0, y, 0]), "open_bit").unwrap()
        };
        cache.set_block(1, y, 0, BLOCKS.get("minecraft:redstone_block"));
        run(&mut cache, 1);
        assert!(open(&cache));
        cache.set_block(1, y, 0, BLOCKS.air);
        run(&mut cache, 1);
        assert!(!open(&cache));
        // Ouverte à la main, puis un voisin change sans puissance : elle reste ouverte.
        let opened = state::with_bool(block(&cache, [0, y, 0]), "open_bit", true).unwrap();
        cache.set_block(0, y, 0, opened);
        cache.set_block(0, y, 1, BLOCKS.stone);
        run(&mut cache, 1);
        assert!(open(&cache));
    }

    #[test]
    fn powered_tnt_is_ignited() {
        let mut cache = flat_cache("tnt_power");
        let y = ground(&mut cache);
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:tnt"));
        cache.set_block(1, y, 0, BLOCKS.get("minecraft:redstone_block"));
        run(&mut cache, 1);
        assert_eq!(block(&cache, [0, y, 0]), BLOCKS.air);
        assert!(cache
            .block_updates
            .effects
            .entities
            .iter()
            .any(|e| matches!(e, crate::block::world::EntityRequest::PrimedTnt { .. })));
    }
}

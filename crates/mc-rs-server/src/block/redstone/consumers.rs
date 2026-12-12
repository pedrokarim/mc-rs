//! Récepteurs : lampe de redstone, ampoule de cuivre, et front de puissance des récepteurs sans propriété « alimenté » (portes,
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

// ------------------------------------------------------------------------------------- Ampoule de cuivre

/// Ampoule de cuivre (`copper_bulb` et ses variantes oxydées ou cirées) : chaque front montant de puissance
/// inverse `lit` ; `powered_bit` retient l'entrée pour ne basculer qu'une fois (Allay
/// `BlockCopperBulbBaseComponentImpl`, vanilla `CopperBulbBlock::checkAndFlip`). Un comparateur lit 15 quand
/// elle est allumée.
pub struct CopperBulb;

pub fn is_copper_bulb(short: &str) -> bool {
    short.ends_with("copper_bulb")
}

pub fn copper_bulb_lit(id: u32) -> bool {
    state::get_bool(id, "lit").unwrap_or(false)
}

impl Behavior for CopperBulb {
    fn on_post_place(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        self.on_nearby_block_change(w, pos, id);
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let powered = is_powered(w, pos);
        if powered == state::get_bool(id, "powered_bit").unwrap_or(false) {
            return;
        }
        let mut next = id;
        if powered {
            let lit = !copper_bulb_lit(id);
            next = state::with_bool(next, "lit", lit).unwrap_or(next);
            next = state::with_bool(next, "powered_bit", true).unwrap_or(next);
            let sound = if lit {
                "block.copper_bulb.turn_on"
            } else {
                "block.copper_bulb.turn_off"
            };
            w.world_block_sound(sound, pos, next);
        } else {
            next = state::with_bool(next, "powered_bit", false).unwrap_or(next);
        }
        w.set(pos, next);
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
    fn powered_iron_door_writes_its_open_state_in_both_halves() {
        let mut cache = flat_cache("iron_door_power");
        let y = ground(&mut cache);
        let door = BLOCKS.get("minecraft:iron_door");
        let lower = state::with_bool(door, "upper_block_bit", false).unwrap();
        let upper = state::with_bool(door, "upper_block_bit", true).unwrap();
        cache.set_block(0, y, 0, lower);
        cache.set_block(0, y + 1, 0, upper);
        run(&mut cache, 1);
        let open = |cache: &crate::world::chunk_cache::ChunkCache, dy: i32| {
            state::get_bool(block(cache, [0, y + dy, 0]), "open_bit").unwrap()
        };
        cache.set_block(1, y, 0, BLOCKS.get("minecraft:redstone_block"));
        run(&mut cache, 1);
        assert!(open(&cache, 0) && open(&cache, 1));
        cache.set_block(1, y, 0, BLOCKS.air);
        run(&mut cache, 1);
        assert!(!open(&cache, 0) && !open(&cache, 1));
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

    #[test]
    fn copper_bulb_toggles_on_each_rising_edge() {
        let mut cache = flat_cache("copper_bulb");
        let y = ground(&mut cache);
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:copper_bulb"));
        run(&mut cache, 1);
        let lit = |cache: &crate::world::chunk_cache::ChunkCache| {
            copper_bulb_lit(block(cache, [0, y, 0]))
        };
        assert!(!lit(&cache));
        cache.set_block(1, y, 0, BLOCKS.get("minecraft:redstone_block"));
        run(&mut cache, 1);
        assert!(lit(&cache));
        // L'entrée tenue ne rebascule pas ; la perte de puissance garde la lumière.
        run(&mut cache, 5);
        assert!(lit(&cache));
        cache.set_block(1, y, 0, BLOCKS.air);
        run(&mut cache, 1);
        assert!(lit(&cache));
        cache.set_block(1, y, 0, BLOCKS.get("minecraft:redstone_block"));
        run(&mut cache, 1);
        assert!(!lit(&cache));
        let w = BlockWorld::new(&mut cache);
        assert_eq!(
            crate::block::redstone::sources::comparator_value(&w, [0, y, 0], w.get([0, y, 0])),
            Some(0)
        );
    }
}

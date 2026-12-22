//! Glace et neige : glace qui fond près d'une lumière (PMMP `Ice`), glace givrée des bottes Semelles givrantes
//! (`FrostedIce`), couche de neige qui s'empile et fond (`SnowLayer`).

use crate::block::behavior::{Behavior, PlaceContext, Transaction};
use crate::block::facing::Facing;
use crate::block::physics;
use crate::block::state;
use crate::block::world::BlockWorld;
use crate::world::block_registry::BLOCKS;

/// PMMP `World::getHighestAdjacentBlockLight($pos) >= $min`.
fn adjacent_block_light_at_least(w: &BlockWorld, pos: [i32; 3], min: u8) -> bool {
    Facing::ALL
        .into_iter()
        .any(|f| w.block_light_at_least(f.side(pos), min))
}

/// PMMP `World::getHighestAdjacentFullLightAt($pos) >= $min`.
fn adjacent_light_at_least(w: &BlockWorld, pos: [i32; 3], min: u8) -> bool {
    Facing::ALL
        .into_iter()
        .any(|f| w.light_at_least(f.side(pos), min))
}

/// PMMP `Ice::onBreak` : cassée par un joueur en survie sans Toucher de soie, la glace laisse de l'eau. Appelé par
/// le cassage des joueurs, qui seul connaît le mode de jeu et l'outil.
pub fn on_player_break(
    w: &mut BlockWorld,
    pos: [i32; 3],
    id: u32,
    survival: bool,
    silk_touch: bool,
) {
    if state::short_name(id) == "ice" && survival && !silk_touch {
        w.set(pos, w.poured_water());
    }
}

/// PMMP `Ice` : fond à la lumière d'un bloc voisin de niveau 12 au moins.
pub struct Ice;

impl Behavior for Ice {
    fn ticks_randomly(&self, _id: u32) -> bool {
        true
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if adjacent_block_light_at_least(w, pos, 12) {
            w.melt(pos, w.poured_water());
        }
    }
}

const FROSTED_MAX_AGE: i32 = 3;

fn frosted_age(id: u32) -> i32 {
    state::get_int(id, "age").unwrap_or(0)
}

fn is_frosted(id: u32) -> bool {
    state::short_name(id) == "frosted_ice"
}

/// PMMP `FrostedIce` (`age` 0 à 3) : vieillit puis fond, plus vite à la lumière et loin d'autre glace givrée.
pub struct FrostedIce;

impl FrostedIce {
    /// PMMP `checkAdjacentBlocks` : au moins `requirement` glaces givrées parmi les huit voisines horizontales.
    fn enough_neighbours(w: &BlockWorld, pos: [i32; 3], requirement: usize) -> bool {
        let mut found = 0;
        for dx in -1..=1 {
            for dz in -1..=1 {
                if (dx, dz) != (0, 0) && is_frosted(w.get([pos[0] + dx, pos[1], pos[2] + dz])) {
                    found += 1;
                    if found >= requirement {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// PMMP `tryMelt` : `true` si la glace a fondu.
    fn try_melt(w: &mut BlockWorld, pos: [i32; 3]) -> bool {
        let id = w.get(pos);
        let age = frosted_age(id);
        if age >= FROSTED_MAX_AGE {
            return w.melt(pos, w.poured_water());
        }
        if let Some(older) = state::with_int(id, "age", age + 1) {
            w.set(pos, older);
        }
        let delay = w.rand_range(20, 40) as u64;
        w.schedule(pos, delay);
        false
    }
}

impl Behavior for FrostedIce {
    // Pas de `on_nearby_block_change` (PMMP y programme le vieillissement) : chez BDS 1.26.70.3, un voisin qui change
    // ne fait pas vieillir la glace, même à côté d'un bloc de lumière 15 (`appui/glace-givree`,
    // `appui/glace-givree-appui`) ; seuls les ticks aléatoires la font fondre.

    fn ticks_randomly(&self, _id: u32) -> bool {
        true
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let age = frosted_age(id);
        if (!Self::enough_neighbours(w, pos, 4) || w.rand_range(0, 2) == 0)
            && adjacent_light_at_least(w, pos, (12 - age).max(0) as u8)
        {
            if Self::try_melt(w, pos) {
                for face in Facing::ALL {
                    let side = face.side(pos);
                    if is_frosted(w.get(side)) {
                        Self::try_melt(w, side);
                    }
                }
            }
        } else {
            let delay = w.rand_range(20, 40) as u64;
            w.schedule(pos, delay);
        }
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        self.on_random_tick(w, pos, id);
    }
}

const MAX_LAYERS: i32 = 8;

/// Nombre de couches (PMMP `layers`, 1 à 8 ; `height` 0 à 7 sur le réseau).
fn layers(id: u32) -> i32 {
    state::get_int(id, "height").unwrap_or(0) + 1
}

/// PMMP `SnowLayer` : s'empile jusqu'à huit couches sur un appui plein, tombe comme le sable (`FallableTrait`),
/// fond à une lumière de bloc de 12.
pub struct SnowLayer;

impl Behavior for SnowLayer {
    fn can_be_replaced(&self, id: u32) -> bool {
        layers(id) < MAX_LAYERS
    }

    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let mut id = ctx.block;
        if state::short_name(ctx.replace_id) == "snow_layer" {
            let existing = layers(ctx.replace_id);
            if existing >= MAX_LAYERS {
                return false;
            }
            // Le reste de l'état (`covered_bit`) suit le bloc remplacé.
            id = state::with_int(ctx.replace_id, "height", existing).unwrap_or(id);
        }
        let below = w.side(ctx.replace_pos, Facing::Down);
        if !physics::support(below, Facing::Up).is_full() {
            return false;
        }
        tx.add(ctx.replace_pos, id);
        true
    }

    // Pas de `on_nearby_block_change` (PMMP la fait tomber comme du sable) : chez BDS 1.26.70.3, une couche de
    // neige reste en l'air quand un voisin ou le bloc du dessous change (`appui/neige`, `appui/neige-appui`).

    fn ticks_randomly(&self, _id: u32) -> bool {
        true
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if w.block_light_at_least(pos, 12) {
            w.melt(pos, BLOCKS.air);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::behavior::on_random_tick;
    use crate::block::testing::{block, flat_cache, ground};

    #[test]
    fn ice_melts_next_to_a_torch_only() {
        let mut cache = flat_cache("ice");
        let y = ground(&mut cache);
        let ice = BLOCKS.get("minecraft:ice");
        cache.set_block(0, y, 0, ice);
        on_random_tick(&mut BlockWorld::new(&mut cache), [0, y, 0], ice);
        assert_eq!(block(&cache, [0, y, 0]), ice);
        // Torche (lumière 14) posée à côté : la glace fond en eau, une fois la lumière propagée (fin du tick).
        cache.set_block(1, y, 0, BLOCKS.get("minecraft:torch"));
        cache.execute_light_updates();
        on_random_tick(&mut BlockWorld::new(&mut cache), [0, y, 0], ice);
        assert_eq!(block(&cache, [0, y, 0]), BLOCKS.water);
    }

    #[test]
    fn ice_broken_in_survival_leaves_water() {
        let mut cache = flat_cache("ice-break");
        let y = ground(&mut cache);
        let ice = BLOCKS.get("minecraft:ice");
        let mut w = BlockWorld::new(&mut cache);
        w.set([0, y, 0], BLOCKS.air);
        on_player_break(&mut w, [0, y, 0], ice, true, true);
        assert_eq!(w.get([0, y, 0]), BLOCKS.air);
        on_player_break(&mut w, [0, y, 0], ice, false, false);
        assert_eq!(w.get([0, y, 0]), BLOCKS.air);
        on_player_break(&mut w, [0, y, 0], ice, true, false);
        assert_eq!(w.get([0, y, 0]), BLOCKS.water);
    }

    #[test]
    fn ice_leaves_no_water_in_the_nether() {
        let (mut cache, y) = crate::block::testing::nether_floor();
        let ice = BLOCKS.get("minecraft:ice");
        let mut w = BlockWorld::new(&mut cache);
        on_player_break(&mut w, [0, y, 0], ice, true, false);
        assert_eq!(w.get([0, y, 0]), BLOCKS.air);
    }

    #[test]
    fn frosted_ice_ages_then_melts_in_daylight() {
        let mut cache = flat_cache("frosted");
        let y = ground(&mut cache);
        let frosted = BLOCKS.get("minecraft:frosted_ice");
        cache.set_block(0, y, 0, frosted);
        // Midi (pas de baisse de la lumière du ciel) : seule, la glace vieillit à chaque tick puis fond.
        for _ in 0..4 {
            let id = block(&cache, [0, y, 0]);
            on_random_tick(&mut BlockWorld::new(&mut cache), [0, y, 0], id);
        }
        assert_eq!(block(&cache, [0, y, 0]), BLOCKS.water);
    }

    #[test]
    fn snow_layers_stack_and_need_full_support() {
        let mut cache = flat_cache("snow");
        let y = ground(&mut cache);
        let snow = BLOCKS.get("minecraft:snow_layer");
        let w = BlockWorld::new(&mut cache);
        let ctx = |replace_id: u32, pos: [i32; 3]| PlaceContext {
            item_name: "minecraft:snow_layer".into(),
            block: snow,
            replace_pos: pos,
            replace_id,
            clicked_pos: pos,
            clicked_id: replace_id,
            face: Facing::Up,
            click: [0.5, 0.5, 0.5],
            player: None,
        };
        let mut tx = Transaction::default();
        assert!(SnowLayer.place(&w, &ctx(BLOCKS.air, [0, y, 0]), &mut tx));
        assert_eq!(layers(tx.blocks[0].1), 1);
        let three = state::with_int(snow, "height", 2).unwrap();
        let mut tx = Transaction::default();
        assert!(SnowLayer.place(&w, &ctx(three, [0, y, 0]), &mut tx));
        assert_eq!(layers(tx.blocks[0].1), 4);
        let full = state::with_int(snow, "height", 7).unwrap();
        assert!(!SnowLayer.can_be_replaced(full));
        assert!(!SnowLayer.place(&w, &ctx(full, [0, y, 0]), &mut Transaction::default()));
        // Pas d'appui plein en dessous (air) : refusée.
        assert!(!SnowLayer.place(
            &w,
            &ctx(BLOCKS.air, [0, y + 2, 0]),
            &mut Transaction::default()
        ));
    }
}

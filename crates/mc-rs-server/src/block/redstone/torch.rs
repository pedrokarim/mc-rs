//! Torche de redstone (`redstone_torch` allumée, `unlit_redstone_torch` éteinte) : s'éteint quand son bloc
//! d'appui est alimenté, après un délai de 2 ticks de jeu (Allay `BlockRedstoneTorchBaseComponentImpl`, 100 ms).
//! Grillage de dragonfly (`redstone.go`) et de vanilla : éteinte 8 fois en 60 ticks, elle reste éteinte tant que
//! la fenêtre ne s'est pas vidée, et revérifie toutes les 160 ticks.
//!
//! Puissance faible 15 vers toutes ses faces sauf son appui, forte 15 vers le haut (le bloc au-dessus).
//! Pose et appui : ceux des torches (`families::attached::Torch`).

use super::{notify_around, strong_power_into, weak_power, MAX_POWER};
use crate::block::behavior::{Behavior, PlaceContext, Transaction};
use crate::block::facing::Facing;
use crate::block::families::attached;
use crate::block::state;
use crate::block::world::BlockWorld;

pub struct RedstoneTorch;

/// Délai d'une torche (1 tick de redstone).
pub const DELAY: u64 = 2;
/// Extinctions qui grillent une torche, et leur fenêtre en ticks.
const BURNOUT_COUNT: usize = 8;
const BURNOUT_WINDOW: u64 = 60;
/// Nouvel essai d'une torche grillée.
const BURNOUT_RETRY: u64 = 160;

fn is_lit(id: u32) -> bool {
    state::short_name(id) == "redstone_torch"
}

/// Face du support (vers le bloc qui tient la torche).
fn support_face(id: u32) -> Facing {
    attached::torch_facing(id).map_or(Facing::Down, Facing::opposite)
}

/// Le bloc d'appui reçoit de la puissance d'ailleurs que de la torche (vanilla `hasNeighborSignal` sur le bloc
/// d'appui, la torche ne s'éteignant pas elle-même).
fn support_powered(w: &BlockWorld, pos: [i32; 3], id: u32) -> bool {
    let face = support_face(id);
    let support = face.side(pos);
    let support_id = w.get(support);
    // Puissance faible du bloc d'appui lui-même vers la torche (répéteur, comparateur, bloc de redstone…), ou
    // puissance forte qu'il reçoit d'ailleurs s'il est conducteur.
    if weak_power(w, support, support_id, face.opposite()) > 0 {
        return true;
    }
    super::is_conductor(support_id)
        && strong_power_into(w, support, Some(face.opposite()), false) > 0
}

impl RedstoneTorch {
    fn switch(w: &mut BlockWorld, pos: [i32; 3], id: u32, lit: bool) {
        let name = if lit {
            "minecraft:redstone_torch"
        } else {
            "minecraft:unlit_redstone_torch"
        };
        if let Some(new_id) = state::convert(id, name) {
            w.set(pos, new_id);
            notify_around(w, pos);
            notify_around(w, Facing::Up.side(pos));
        }
    }

    /// Note une extinction forcée ; `true` si la torche grille.
    fn record_off(w: &mut BlockWorld, pos: [i32; 3]) -> bool {
        let now = w.current_tick();
        let offs = w.redstone().torch_offs.entry(pos).or_default();
        offs.retain(|&t| now.saturating_sub(t) < BURNOUT_WINDOW);
        offs.push(now);
        offs.len() >= BURNOUT_COUNT
    }

    fn burned_out(w: &mut BlockWorld, pos: [i32; 3]) -> bool {
        let now = w.current_tick();
        let state = w.redstone();
        let Some(offs) = state.torch_offs.get_mut(&pos) else {
            return false;
        };
        offs.retain(|&t| now.saturating_sub(t) < BURNOUT_WINDOW);
        if offs.is_empty() {
            state.torch_offs.remove(&pos);
            return false;
        }
        offs.len() >= BURNOUT_COUNT
    }
}

impl Behavior for RedstoneTorch {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        attached::Torch.place(w, ctx, tx)
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        attached::Torch.on_nearby_block_change(w, pos, id);
        if w.get(pos) != id {
            return;
        }
        if is_lit(id) == support_powered(w, pos, id) && !w.is_scheduled(pos) {
            w.schedule(pos, DELAY);
        }
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let powered = support_powered(w, pos, id);
        if is_lit(id) {
            if powered {
                let burned = Self::record_off(w, pos);
                Self::switch(w, pos, id, false);
                if burned {
                    // Vanilla : son et fumée de la torche qui grille (LevelEvent 2001 de PMMP absent :
                    // `random.fizz`).
                    w.sound("random.fizz", crate::block::world::center(pos));
                    w.schedule(pos, BURNOUT_RETRY);
                }
            }
        } else if !powered {
            if Self::burned_out(w, pos) {
                w.schedule(pos, BURNOUT_RETRY);
            } else {
                Self::switch(w, pos, id, true);
            }
        }
    }

    fn weak_power(&self, _w: &BlockWorld, _pos: [i32; 3], id: u32, face: Facing) -> u8 {
        if is_lit(id) && face != support_face(id) {
            MAX_POWER
        } else {
            0
        }
    }

    fn strong_power(&self, _w: &BlockWorld, _pos: [i32; 3], id: u32, face: Facing) -> u8 {
        if is_lit(id) && face == Facing::Up {
            MAX_POWER
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run};
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn torch_turns_off_two_ticks_after_its_block_is_powered() {
        let mut cache = flat_cache("rs-torch");
        let y = ground(&mut cache);
        cache.set_block(0, y, 0, BLOCKS.stone);
        // Torche au sommet du bloc de pierre, lampe au-dessus d'elle.
        let torch = state::with_str(
            BLOCKS.get("minecraft:redstone_torch"),
            "torch_facing_direction",
            "top",
        )
        .unwrap();
        cache.set_block(0, y + 1, 0, torch);
        cache.set_block(0, y + 2, 0, BLOCKS.get("minecraft:redstone_lamp"));
        run(&mut cache, 1);
        assert_eq!(
            state::short_name(block(&cache, [0, y + 2, 0])),
            "lit_redstone_lamp"
        );
        // Bloc de redstone contre la pierre : la pierre n'est que faiblement alimentée par un bloc de redstone,
        // qui ne conduit pas ; un levier activé contre la pierre l'alimente fortement.
        let lever = state::with_bool(
            state::with_str(BLOCKS.get("minecraft:lever"), "lever_direction", "east").unwrap(),
            "open_bit",
            true,
        )
        .unwrap();
        cache.set_block(1, y, 0, lever);
        run(&mut cache, 2);
        assert_eq!(
            state::short_name(block(&cache, [0, y + 1, 0])),
            "redstone_torch"
        );
        run(&mut cache, 1);
        assert_eq!(
            state::short_name(block(&cache, [0, y + 1, 0])),
            "unlit_redstone_torch"
        );
    }
}

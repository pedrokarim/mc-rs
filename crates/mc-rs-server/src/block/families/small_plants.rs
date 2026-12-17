//! Petites plantes à règle de pose propre, relevées sur BDS 1.26.70.3 (`blocs-masse/plantes-1`) : frai de grenouille,
//! mousse pâle suspendue, champignon d'étagère ; et l'œuf de tortue, qui partage le son de casse du frai. PMMP ne les connaît pas ; les règles suivent vanilla
//! (`FrogspawnBlock`, `HangingMossBlock`, archétype `wall_foliage_block` du pack de BDS).

use super::adjacent_support;
use crate::block::behavior::{Behavior, PlaceContext, Transaction};
use crate::block::facing::Facing;
use crate::block::state;
use crate::block::world::BlockWorld;

/// Frai de grenouille : posé seulement sur une source d'eau, à la place d'un bloc sans liquide (vanilla
/// `FrogspawnBlock::mayPlaceOn`) ; BDS refuse la pose sur la terre. Cassé, il joue `block.frog_spawn.break` au coin
/// du bloc, au tick suivant.
// shortcut: seul le refus sur la terre est relevé ; pose sur l'eau à relever quand le banc saura viser un liquide.
pub struct FrogSpawn;

impl Behavior for FrogSpawn {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let below = w.side(ctx.replace_pos, Facing::Down);
        if state::short_name(below) != "water" || state::get_int(below, "liquid_depth") != Some(0) {
            return false;
        }
        tx.add(ctx.replace_pos, ctx.block);
        true
    }

    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        w.remove(pos);
        w.world_sound_next_tick("block.frog_spawn.break", corner(pos));
    }
}

/// Mousse pâle suspendue : tient sous la face pleine d'un bloc ou sous une autre mousse suspendue (vanilla
/// `HangingMossBlock::canStayAtPosition`) ; BDS refuse la pose sur le dessus de la terre. `tip` vaut 1 quand aucune
/// mousse ne pend dessous : `/setblock` pose ainsi l'état par défaut (`tip` 0) avec `tip` 1.
pub struct PaleHangingMoss;

const PALE_HANGING_MOSS: &str = "pale_hanging_moss";

impl PaleHangingMoss {
    fn supported(w: &BlockWorld, pos: [i32; 3]) -> bool {
        let above = w.side(pos, Facing::Up);
        state::short_name(above) == PALE_HANGING_MOSS
            || adjacent_support(w, pos, Facing::Up).is_full()
    }
}

/// État de la mousse suspendue `id` posée au-dessus de `below`.
pub fn hanging_moss_tip(id: u32, below: u32) -> u32 {
    if state::short_name(id) != PALE_HANGING_MOSS {
        return id;
    }
    let tip = state::short_name(below) != PALE_HANGING_MOSS;
    state::with_bool(id, "tip", tip).unwrap_or(id)
}

impl Behavior for PaleHangingMoss {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        if !Self::supported(w, ctx.replace_pos) {
            return false;
        }
        let below = w.side(ctx.replace_pos, Facing::Down);
        tx.add(ctx.replace_pos, hanging_moss_tip(ctx.block, below));
        true
    }
}

/// Champignon d'étagère (archétype `wall_foliage_block`) : posé contre une face latérale, jamais sur le dessus ni le
/// dessous d'un bloc ; BDS refuse la pose sur le dessus de la terre.
// shortcut: pose contre une face latérale non relevée (appui exigé, orientation), à mesurer par une suite qui clique
// les côtés d'un tronc.
pub struct ShelfMushroom;

impl Behavior for ShelfMushroom {
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        if !ctx.face.is_horizontal() {
            return false;
        }
        tx.add(ctx.replace_pos, ctx.block);
        true
    }
}

/// Œuf de tortue : cassé, il joue `block.turtle_egg.break` au coin du bloc, au tick suivant (BDS 1.26.70.3,
/// `blocs-masse/divers-2`).
// shortcut: relevé sur un œuf seul ; un bloc de plusieurs œufs perd un œuf par casse dans vanilla
// (`TurtleEggBlock::decreaseEggs`), à relever sur BDS avant de le porter.
pub struct TurtleEgg;

impl Behavior for TurtleEgg {
    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        w.remove(pos);
        w.world_sound_next_tick("block.turtle_egg.break", corner(pos));
    }
}

/// Coin du bloc, où BDS joue les sons « monde » des blocs.
fn corner(pos: [i32; 3]) -> [f32; 3] {
    [pos[0] as f32, pos[1] as f32, pos[2] as f32]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_registry::BLOCKS;

    /// `/setblock … pale_hanging_moss` au-dessus de la terre : BDS pose `tip` 1 (`blocs-masse/plantes-1`).
    #[test]
    fn hanging_moss_is_a_tip_unless_moss_hangs_below() {
        let moss = state::default_state("minecraft:pale_hanging_moss").unwrap();
        let dirt = BLOCKS.get("minecraft:dirt");
        assert_eq!(
            state::get_bool(hanging_moss_tip(moss, dirt), "tip"),
            Some(true)
        );
        let tip = hanging_moss_tip(moss, dirt);
        assert_eq!(
            state::get_bool(hanging_moss_tip(moss, tip), "tip"),
            Some(false)
        );
        assert_eq!(hanging_moss_tip(dirt, dirt), dirt);
    }
}

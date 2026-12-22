//! Bubble columns over soul sand (`drag_down` 0) and magma (`drag_down` 1), as BDS 1.26.70.3 builds them (kept records
//! `bulles` and `essai-bulles`): the soul sand turns the source above it into a column in the tick it is placed, the
//! magma one tick later, then the column climbs one block per game tick. Each block keeps its water in the second
//! layer, written twice in the same packet: `water` with flags 2, then `flowing_water` with flags 3.

use crate::block::behavior::Behavior;
use crate::block::facing::Facing;
use crate::block::state;
use crate::block::world::BlockWorld;
use crate::liquid_flow::{Kind, Liquid};
use crate::world::block_registry::BLOCKS;

pub fn is_column(id: u32) -> bool {
    state::short_name(id) == "bubble_column"
}

fn is_source(id: u32) -> bool {
    Liquid::from_id(id).is_some_and(|l| l.kind == Kind::Water && l.is_source())
}

/// `drag_down` of the column that stands on `below`, `None` when nothing feeds one.
fn drag_above(below: u32) -> Option<bool> {
    match state::short_name(below) {
        "soul_sand" => Some(false),
        "magma" => Some(true),
        "bubble_column" => state::get_bool(below, "drag_down"),
        _ => None,
    }
}

/// Ticks between a change beside a column block and its answer.
const COLUMN_DELAY: u64 = 6;

/// Writes the column block of direction `drag` at `pos`, over its water; the block above follows a tick later.
fn write(w: &mut BlockWorld, pos: [i32; 3], drag: bool) {
    let column = state::with_bool(BLOCKS.get("minecraft:bubble_column"), "drag_down", drag);
    let Some(column) = column else {
        return;
    };
    let source = |still| {
        Liquid {
            still,
            ..Liquid::new(Kind::Water, 0, false)
        }
        .id()
    };
    if is_column(w.get(pos)) {
        // Reversing the column leaves its water untouched (BDS base-changee).
        w.set(pos, column);
    } else {
        w.set_with_liquid(pos, column, &[(source(true), 2), (source(false), 3)]);
    }
    w.schedule(pos, 1);
}

/// Puts the block of a column back to water.
fn fall_back(w: &mut BlockWorld, pos: [i32; 3]) {
    // The primary water block clears the second layer implicitly (BDS base-retiree).
    w.set_with_liquid(pos, Liquid::new(Kind::Water, 0, false).id(), &[]);
}

/// Turns the water source at `pos` into the column fed from below. A column above it that answers in the same tick falls
/// back first: BDS shows it as water for a tick (`colonnes-de-bulles/trouee`).
fn raise(w: &mut BlockWorld, pos: [i32; 3]) {
    let Some(drag) = drag_above(w.side(pos, Facing::Down)) else {
        return;
    };
    if !is_source(w.get(pos)) {
        return;
    }
    let above = Facing::Up.side(pos);
    if is_column(w.get(above)) && w.is_due(above) {
        fall_back(w, above);
    }
    write(w, pos, drag);
}

/// Soul sand and magma: feed the water above. A column of the other direction turns by itself ([`BubbleColumn`]).
pub struct ColumnBase;

impl Behavior for ColumnBase {
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if state::short_name(id) == "magma" {
            w.schedule(pos, 1);
        } else {
            raise(w, Facing::Up.side(pos));
        }
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        raise(w, Facing::Up.side(pos));
    }
}

/// A block of the column. A change beside it is answered six ticks later, so a column that loses its base or gets the
/// other one changes from the bottom, one block every six ticks (`base-retiree`, `base-changee`, `coupee`).
pub struct BubbleColumn;

impl Behavior for BubbleColumn {
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        wait(w, pos, COLUMN_DELAY);
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        match drag_above(w.side(pos, Facing::Down)) {
            None => fall_back(w, pos),
            Some(drag) if state::get_bool(id, "drag_down") != Some(drag) => write(w, pos, drag),
            Some(_) => raise(w, Facing::Up.side(pos)),
        }
    }
}

fn wait(w: &mut BlockWorld, pos: [i32; 3], delay: u64) {
    // BDS turns a column placed without water into air (`blocs-masse/techniques`).
    if w.get_liquid(pos) == BLOCKS.air {
        w.set(pos, BLOCKS.air);
    } else {
        w.schedule(pos, delay);
    }
}

/// A column placed by a command checks its base one tick later (`colonnes-de-bulles/commande-colonne`).
pub fn on_command_placed(w: &mut BlockWorld, pos: [i32; 3]) {
    wait(w, pos, 1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{flat_cache, ground, run};

    /// A well of `height` sources in stone, its base at `y` − 1.
    fn well(name: &str, height: i32) -> (crate::world::chunk_cache::ChunkCache, i32) {
        let mut cache = flat_cache(name);
        let y = ground(&mut cache) + 1;
        for x in -1..=1 {
            for z in -1..=1 {
                for dy in -1..height {
                    let id = if x == 0 && z == 0 && dy >= 0 {
                        BLOCKS.water
                    } else {
                        BLOCKS.stone
                    };
                    cache.set_block(x, y + dy, z, id);
                }
            }
        }
        run(&mut cache, 20);
        (cache, y)
    }

    fn drag(cache: &mut crate::world::chunk_cache::ChunkCache, y: i32) -> Option<bool> {
        let id = cache.get_block(0, y, 0);
        is_column(id)
            .then(|| state::get_bool(id, "drag_down"))
            .flatten()
    }

    #[test]
    fn soul_sand_raises_one_block_per_tick() {
        let (mut cache, y) = well("bubble-up", 5);
        cache.set_block(0, y - 1, 0, BLOCKS.get("minecraft:soul_sand"));
        for tick in 0..5 {
            run(&mut cache, 1);
            assert_eq!(drag(&mut cache, y + tick), Some(false), "tick {tick}");
            assert_eq!(drag(&mut cache, y + tick + 1), None, "tick {tick}");
        }
        assert!(is_source(cache.get_liquid(0, y, 0)));
    }

    #[test]
    fn magma_starts_a_tick_later_and_the_column_leaves_with_it() {
        let (mut cache, y) = well("bubble-down", 3);
        cache.set_block(0, y - 1, 0, BLOCKS.get("minecraft:magma"));
        run(&mut cache, 1);
        assert_eq!(drag(&mut cache, y), None);
        run(&mut cache, 3);
        assert_eq!(drag(&mut cache, y + 2), Some(true));
        cache.set_block(0, y - 1, 0, BLOCKS.stone);
        run(&mut cache, 20);
        for dy in 0..3 {
            assert_eq!(cache.get_block(0, y + dy, 0), BLOCKS.water);
        }
    }

    /// Ticks, counted from the change, at which each block of the well becomes `wanted`.
    fn ticks_to(cache: &mut crate::world::chunk_cache::ChunkCache, y: i32, wanted: Option<bool>) {
        for tick in 0..=6 * 4 {
            run(cache, 1);
            for dy in 0..4 {
                let done = tick >= 6 * (dy + 1);
                assert_eq!(
                    drag(cache, y + dy) == wanted,
                    done,
                    "tick {tick}, block {dy}"
                );
            }
        }
    }

    /// BDS 1.26.70.3, `colonnes-de-bulles/base-retiree` and `base-changee`: six ticks per block, from the bottom.
    #[test]
    fn a_column_follows_its_base_every_six_ticks() {
        let (mut cache, y) = well("bubble-base", 4);
        cache.set_block(0, y - 1, 0, BLOCKS.get("minecraft:soul_sand"));
        run(&mut cache, 20);
        cache.block_updates.take_effects();
        cache.set_block(0, y - 1, 0, BLOCKS.get("minecraft:magma"));
        ticks_to(&mut cache, y, Some(true));
        cache.set_block(0, y - 1, 0, BLOCKS.stone);
        ticks_to(&mut cache, y, None);
        let effects = cache.block_updates.take_effects();
        assert!(effects.extra.is_empty());
        assert!(effects.liquid_changed.is_empty());
        for dy in 0..4 {
            assert_eq!(cache.get_liquid(0, y + dy, 0), BLOCKS.air);
        }
    }

    /// BDS 1.26.70.3, `colonnes-de-bulles/trouee`: the block above the hole is water at tick 6, a column at tick 7.
    #[test]
    fn a_hole_filled_with_water_closes_in_seven_ticks() {
        let (mut cache, y) = well("bubble-hole", 6);
        cache.set_block(0, y - 1, 0, BLOCKS.get("minecraft:soul_sand"));
        run(&mut cache, 20);
        cache.set_liquid(0, y + 2, 0, BLOCKS.air);
        cache.set_block(0, y + 2, 0, BLOCKS.water);
        run(&mut cache, 6);
        assert_eq!(drag(&mut cache, y + 2), None);
        run(&mut cache, 1);
        assert_eq!(drag(&mut cache, y + 2), Some(false));
        assert_eq!(cache.get_block(0, y + 3, 0), BLOCKS.water);
        run(&mut cache, 1);
        assert_eq!(drag(&mut cache, y + 3), Some(false));
        assert_eq!(drag(&mut cache, y + 5), Some(false));
    }
}

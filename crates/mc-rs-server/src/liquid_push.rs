//! What water does to a body: bubble columns and current, shared by the players, the mobs and the items on the ground.
//! Values of vanilla (`BubbleColumnBlock`, `FlowingFluid.getFlow`), checked on BDS 1.26.70.3 (`bulles`,
//! `colonnes-de-bulles`, `liquides/courant-objet`).

use crate::block::families::bubble::is_column;
use crate::block::state;
use crate::liquids;
use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;

/// [`liquids::water_height_percent`] of a source, (0 + 1) / 9: the water fills 8/9 of its block.
const SOURCE_HEIGHT_PERCENT: f32 = 1.0 / 9.0;

/// Push of one column block per tick and its bound: up in a column, up at its top (air above), down in a column and
/// down at its top; the body's box is 1e-5 smaller on every side (`checkInsideBlocks`).
const BUBBLE_UP: f32 = 0.06;
const BUBBLE_UP_MAX: f32 = 0.7;
const BUBBLE_UP_TOP: f32 = 0.1;
const BUBBLE_UP_TOP_MAX: f32 = 1.8;
const BUBBLE_DOWN: f32 = 0.03;
const BUBBLE_DOWN_MAX: f32 = 0.3;
const BUBBLE_DOWN_TOP_MAX: f32 = 0.9;
const BUBBLE_BOX_DEFLATE: f32 = 1.0e-5;

/// [`liquids::water_height_percent`], with a bubble column as a water source: it is one in vanilla, and BDS 1.26.70.3
/// slows a body in it as in water (suite `bulles`).
pub fn water_height_percent(id: u32) -> Option<f32> {
    liquids::water_height_percent(id).or_else(|| is_column(id).then_some(SOURCE_HEIGHT_PERCENT))
}

/// Vertical velocity `vy` of a body at `feet` after the bubble columns it overlaps: each block of them pushes it once
/// (vanilla `BubbleColumnBlock.entityInside`), after the friction. A column whose block above is air pushes harder up
/// and lets the body fall faster down.
pub fn bubble_push(
    cache: &ChunkCache,
    feet: [f32; 3],
    [width, height]: [f32; 2],
    mut vy: f32,
) -> f32 {
    let half = width / 2.0 - BUBBLE_BOX_DEFLATE;
    let blocks = |from: f32, to: f32| (from.floor() as i32)..=(to.floor() as i32);
    let [x, y, z] = feet;
    for bx in blocks(x - half, x + half) {
        for bz in blocks(z - half, z + half) {
            for by in blocks(y + BUBBLE_BOX_DEFLATE, y + height - BUBBLE_BOX_DEFLATE) {
                let Some(id) = cache.peek_block(bx, by, bz).filter(|&id| is_column(id)) else {
                    continue;
                };
                let top = cache.peek_block(bx, by + 1, bz) == Some(BLOCKS.air);
                let down = state::get_bool(id, "drag_down") == Some(true);
                vy = match (down, top) {
                    (false, false) => (vy + BUBBLE_UP).min(BUBBLE_UP_MAX),
                    (false, true) => (vy + BUBBLE_UP_TOP).min(BUBBLE_UP_TOP_MAX),
                    (true, false) => (vy - BUBBLE_DOWN).max(-BUBBLE_DOWN_MAX),
                    (true, true) => (vy - BUBBLE_DOWN).max(-BUBBLE_DOWN_TOP_MAX),
                };
            }
        }
    }
    vy
}

/// Direction (x, z) of the current of the water at `pos`, of length 1, or 0 in still water: toward the lower water and
/// the drops beside it.
// shortcut: the downward pull of water falling along a wall is left out; to add with a BDS record of an item in a
// waterfall.
pub fn current(cache: &ChunkCache, [x, y, z]: [i32; 3]) -> [f32; 2] {
    let level = |x: i32, y: i32, z: i32| {
        cache
            .peek_block(x, y, z)
            .and_then(water_height_percent)
            .map(|percent| 1.0 - percent)
    };
    let Some(own) = level(x, y, z) else {
        return [0.0; 2];
    };
    let mut flow = [0.0f32; 2];
    for [dx, dz] in [[-1, 0], [1, 0], [0, -1], [0, 1]] {
        let beside = [x + dx, y, z + dz];
        let drop = if let Some(side) = level(beside[0], y, beside[2]) {
            own - side
        } else {
            let open = cache
                .peek_block(beside[0], y, beside[2])
                .is_some_and(|id| !crate::block::physics::is_solid(id));
            match level(beside[0], y - 1, beside[2]) {
                Some(below) if open => own - (below - (1.0 - SOURCE_HEIGHT_PERCENT)),
                _ => 0.0,
            }
        };
        flow[0] += dx as f32 * drop;
        flow[1] += dz as f32 * drop;
    }
    let length = flow[0].hypot(flow[1]);
    if length < 1.0e-4 {
        [0.0; 2]
    } else {
        flow.map(|v| v / length)
    }
}

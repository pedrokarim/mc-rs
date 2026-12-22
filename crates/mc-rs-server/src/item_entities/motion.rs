//! Move of an item on the ground: gravity, water, collisions, then friction, in the order of vanilla `ItemEntity.tick`.
//! In water and lava, the item floats up slowly and the current of the water carries it. The trajectories of BDS
//! 1.26.70.3 (`liquides/objet-flotte`, `courant-objet`, `colonnes-de-bulles/objet-monte`, `objet-descend`) come out
//! within 0.005 block over 90 ticks.

use super::{
    ItemEntity, AIR_DRAG, GRAVITY, GROUND_FRICTION, ITEM_HALF_WIDTH, ITEM_HEIGHT, MOTION_THRESHOLD,
    MOVEMENT_EPSILON,
};
use crate::liquid_push::{bubble_push, current, water_height_percent};
use crate::liquids::lava_height_percent;
use crate::mob_entities::is_supporting_block;
use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;

/// Drag of a liquid on every axis, before the friction, and its lift, in blocks per tick.
const LIQUID_DRAG: f32 = 0.99;
const LIQUID_LIFT: f32 = 0.0011;
/// Push of the water current per tick.
const CURRENT_PUSH: f32 = 0.014;

/// Block at `p`, air outside the chunks in memory: the move of an item never loads one.
fn block_at(cache: &ChunkCache, p: [f32; 3]) -> u32 {
    let [x, y, z] = p.map(|v| v.floor() as i32);
    cache.peek_block(x, y, z).unwrap_or(BLOCKS.air)
}

/// Is the whole box of an item at `feet` under the surface of a liquid?
fn is_submerged(cache: &ChunkCache, [x, y, z]: [f32; 3]) -> bool {
    let level = |y: f32| {
        let id = block_at(cache, [x, y, z]);
        water_height_percent(id)
            .or_else(|| lava_height_percent(id))
            .map(|percent| 1.0 - percent)
    };
    let top = y + ITEM_HEIGHT;
    level(y).is_some()
        && level(top)
            .is_some_and(|surface| level(top + 1.0).is_some() || top - top.floor() <= surface)
}

impl ItemEntity {
    /// Are the chunks the box can touch in this tick all in memory?
    fn reach_is_loaded(&self, cache: &ChunkCache) -> bool {
        let reach = |axis: usize| ITEM_HALF_WIDTH + self.velocity[axis].abs() + CURRENT_PUSH;
        let ends = |axis: usize| {
            [-reach(axis), reach(axis)].map(|d| (self.position[axis] + d).floor() as i32)
        };
        ends(0)
            .into_iter()
            .all(|x| ends(2).into_iter().all(|z| cache.is_loaded(x, z)))
    }

    /// One game tick of motion: (on the ground, position or velocity changed). An item beside a chunk out of memory
    /// waits for it with its speed: loading it here would generate terrain in the main loop.
    pub(super) fn step(&mut self, cache: &ChunkCache) -> (bool, bool) {
        if !self.reach_is_loaded(cache) {
            return (false, false);
        }
        let old_velocity = self.velocity;
        let flow = current(cache, self.position.map(|v| v.floor() as i32));
        self.velocity[0] += flow[0] * CURRENT_PUSH;
        self.velocity[2] += flow[1] * CURRENT_PUSH;
        if is_submerged(cache, self.position) {
            self.velocity = self.velocity.map(|v| v * LIQUID_DRAG);
            self.velocity[1] += LIQUID_LIFT;
        } else {
            self.velocity[1] -= GRAVITY;
        }

        self.move_sideways(cache, 0);
        self.move_sideways(cache, 2);
        let on_ground = self.move_vertically(cache);

        let ground = if on_ground { GROUND_FRICTION } else { 1.0 };
        self.velocity[0] *= AIR_DRAG * ground;
        self.velocity[1] *= AIR_DRAG;
        self.velocity[2] *= AIR_DRAG * ground;
        let size = [2.0 * ITEM_HALF_WIDTH, ITEM_HEIGHT];
        self.velocity[1] = bubble_push(cache, self.position, size, self.velocity[1]);
        // Negligible components become zero (PMMP `Entity::tryChangeMovement`).
        for v in &mut self.velocity {
            if v.abs() <= MOTION_THRESHOLD {
                *v = 0.0;
            }
        }

        // Compared with the last position sent: an item that drifts slowly in water still moves for the players.
        let differs = |a: [f32; 3], b: [f32; 3]| {
            a.into_iter()
                .zip(b)
                .any(|(a, b)| (a - b).abs() > MOVEMENT_EPSILON)
        };
        let moved =
            differs(self.position, self.sent_position) || differs(self.velocity, old_velocity);
        if moved {
            self.sent_position = self.position;
        }
        (on_ground, moved)
    }

    /// Horizontal move along `axis` (0 or 2), stopped by the block the side of the box meets. A box that starts inside a
    /// wall is put against it and loses its speed (BDS, items that `/loot spawn` drops on a block edge).
    fn move_sideways(&mut self, cache: &ChunkCache, axis: usize) {
        let at = self.position[axis];
        let wall = |reach: f32| {
            let mut p = self.position;
            p[axis] = reach;
            is_supporting_block(block_at(cache, p))
        };
        let against = |reach: f32, side: f32| {
            if side < 0.0 {
                reach.floor() + 1.0 + ITEM_HALF_WIDTH
            } else {
                reach.floor() - ITEM_HALF_WIDTH
            }
        };
        let speed = self.velocity[axis];
        // An item in the block of a slab or of another partial block it lies on keeps the test of its centre.
        if wall(at) {
            if wall(at + speed) {
                self.velocity[axis] = 0.0;
            } else {
                self.position[axis] = at + speed;
            }
            return;
        }
        for side in [-1.0, 1.0] {
            let reach = at + side * (ITEM_HALF_WIDTH - 1.0e-3);
            if wall(reach) {
                let away = if speed * side < 0.0 { speed } else { 0.0 };
                self.position[axis] = against(reach, side) + away;
                self.velocity[axis] = 0.0;
                return;
            }
        }
        let side = speed.signum();
        let reach = at + speed + side * ITEM_HALF_WIDTH;
        if speed != 0.0 && wall(reach) {
            self.position[axis] = against(reach, side);
            self.velocity[axis] = 0.0;
        } else {
            self.position[axis] = at + speed;
        }
    }

    /// Vertical move, stopped by the floor and the ceiling: is the item on the ground?
    // shortcut: BDS puts an item against the ceiling it hits (`survie-regles/lit-nether`) and pushes out one born inside
    // blocks (`commandes/kill`, `structures/portail-15-m71`); here it stops where it was. To revisit with a harness that
    // drops items under a ceiling and inside blocks.
    fn move_vertically(&mut self, cache: &ChunkCache) -> bool {
        let [x, y, z] = self.position;
        let next = y + self.velocity[1];
        if self.velocity[1] > 0.0 {
            if is_supporting_block(block_at(cache, [x, next + ITEM_HEIGHT, z])) {
                self.velocity[1] = 0.0;
            } else {
                self.position[1] = next;
            }
            return false;
        }
        let support = (next - 0.01).floor();
        let floor = support + 1.0;
        let on_ground = next <= floor && is_supporting_block(block_at(cache, [x, support, z]));
        if on_ground {
            self.velocity[1] = 0.0;
        }
        self.position[1] = if on_ground { floor } else { next };
        on_ground
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ItemEntityManager, PendingItemEntitySpawn};
    use super::*;
    use crate::block::state;
    use crate::block::testing::{flat_cache, ground};

    fn item(position: [f32; 3], velocity: [f32; 3]) -> ItemEntity {
        let id = crate::item_registry::required_item_id("minecraft:dirt");
        let stack = mc_rs_proto::packets::player::ItemStack::new(id, 1, 0);
        ItemEntityManager::new().spawn(PendingItemEntitySpawn {
            velocity,
            ..PendingItemEntitySpawn::stationary(stack, position)
        })
    }

    /// The chunks of `flat_cache` end at x = 48. An item at rest whose box crosses that edge stays where it is and loads
    /// nothing; it falls once the chunk is there.
    #[test]
    fn an_item_at_the_edge_waits_for_the_next_chunk() {
        let mut cache = flat_cache("item-edge");
        let start = [47.95, ground(&mut cache) as f32 + 2.0, 0.5];
        let mut item = item(start, [0.0; 3]);
        for _ in 0..10 {
            assert_eq!(item.step(&cache), (false, false));
            assert!(item.tick_fire(&cache).is_none());
        }
        assert_eq!(item.position, start);
        assert!(!cache.is_loaded(48, 0));

        cache.get_block(48, 0, 0);
        assert!(item.step(&cache).1);
        assert!(item.position[1] < start[1]);
        assert_eq!(item.position[0], start[0]);
    }

    /// Ten blocks of `id` in a stone shaft, on a stone floor whose top is the height returned.
    fn shaft(name: &str, id: u32) -> (ChunkCache, f32) {
        let mut cache = flat_cache(name);
        let y = ground(&mut cache);
        for dy in 0..10 {
            for x in -1..=1 {
                for z in -1..=1 {
                    let block = if x == 0 && z == 0 { id } else { BLOCKS.stone };
                    cache.set_block(x, y + dy, z, block);
                }
            }
        }
        (cache, y as f32)
    }

    fn column(drag_down: bool) -> u32 {
        let id = BLOCKS.get("minecraft:bubble_column");
        state::with_bool(id, "drag_down", drag_down).unwrap()
    }

    /// Follows the item and compares its height above the start after the ticks 1, 3, 5…
    fn assert_heights(cache: &ChunkCache, start: f32, bds: &[f32]) {
        let mut item = item([0.5, start, 0.5], [0.0, 0.2, 0.0]);
        for (i, want) in bds.iter().enumerate() {
            item.step(cache);
            let height = item.position[1] - start;
            assert!(
                (height - want).abs() < 0.005,
                "tick {}: {height} for {want}",
                2 * i + 1
            );
            item.step(cache);
        }
    }

    /// BDS 1.26.70.3, `colonnes-de-bulles/objet-monte`: the item leaves the column of ten blocks upward.
    #[test]
    fn a_soul_sand_column_throws_the_item_up() {
        let (cache, y) = shaft("item-up", column(false));
        let bds = [
            0.1991, 0.7594, 1.6421, 2.7114, 3.9563, 5.3445, 6.7327, 8.1209, 9.7124,
        ];
        assert_heights(&cache, y + 1.0, &bds);
    }

    /// BDS 1.26.70.3, `colonnes-de-bulles/objet-descend`.
    #[test]
    fn a_magma_column_pulls_the_item_down() {
        let (cache, y) = shaft("item-down", column(true));
        let bds = [0.1991, 0.4947, 0.6602, 0.7033, 0.6312, 0.4505, 0.1678];
        assert_heights(&cache, y + 8.0, &bds);
    }

    /// BDS 1.26.70.3, `liquides/objet-flotte`: four blocks of water over the item.
    #[test]
    fn an_item_floats_up_in_still_water() {
        let (cache, y) = shaft("item-float", BLOCKS.water);
        let bds = [
            0.1991, 0.5829, 0.9485, 1.2970, 1.6293, 1.9464, 2.2492, 2.5385, 2.8152,
        ];
        assert_heights(&cache, y + 1.0, &bds);
    }

    /// BDS 1.26.70.3, `liquides/courant-objet`: a channel of eight blocks, water of depth 0 to 7 toward the east.
    #[test]
    fn the_current_carries_the_item() {
        let mut cache = flat_cache("item-current");
        let y = ground(&mut cache);
        for x in 0..8 {
            cache.set_block(x, y, -1, BLOCKS.stone);
            cache.set_block(x, y, 0, BLOCKS.water + x as u32);
            cache.set_block(x, y, 1, BLOCKS.stone);
        }
        cache.set_block(-1, y, 0, BLOCKS.stone);
        cache.set_block(8, y, 0, BLOCKS.stone);
        let mut item = item([1.1832, y as f32 + 0.1991, 0.5], [0.0, 0.1951, 0.0]);
        let mut at = Vec::new();
        for _ in 0..CURRENT_TICKS {
            item.step(&cache);
            at.push(item.position[0] - 1.1832);
        }
        for (tick, want) in CURRENT_BDS {
            let got = at[tick - 1];
            assert!((got - want).abs() < 0.005, "tick {tick}: {got} for {want}");
        }
    }

    /// Ticks after the first move of the record, and the way covered then.
    const CURRENT_TICKS: usize = 35;
    const CURRENT_BDS: [(usize, f32); 5] = [
        (6, 0.2823),
        (13, 1.1713),
        (19, 2.0029),
        (27, 3.5351),
        (35, 5.2074),
    ];
}

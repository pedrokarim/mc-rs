//! Iron golems and cats that a village spawns, read in the village tick of BDS 1.26.52.3 (Linux, function at
//! 0xbd0f8c0) and measured on BDS 1.26.70.3 (suite `villages-naissances`).
//!
//! Each tick, with `doMobSpawning` on, a village draws one chance in 700 to spawn an iron golem
//! (`minecraft:from_village`) when it has at least 20 beds and no fewer beds than villagers, when three
//! quarters of its villagers worked at their job site in the last day, and while it has fewer golems than a
//! tenth of its villagers. A villager works on its first tick at its job site, then every 1200 ticks while it
//! stays there (`WorkGoal`, 0x54fe970). `golem`: twenty beds, ten composters and ten villagers during working
//! hours, a golem 47.5 s after the villagers appear.
//!
//! Every 1200 game ticks, with `doMobSpawning` on, a village spawns one cat while it counts fewer cats than a
//! quarter of its villagers and fewer than five, in a box of 48 blocks around the center of its bounds. On a
//! full-moon night (day divisible by 8, sky darkened by 4 or more), half of them are black
//! (`minecraft:spawn_midnight_cat`), the others take a village coat (`minecraft:spawn_from_village`).
//! `chats-villageois`: eight villagers and two beds, a cat 60 s then 120 s after the village appears;
//! `chats-lits`: seven beds and one villager, no cat.

use rand::Rng;

use super::poi::{Village, Villages};
use crate::block::physics::is_material_solid;
use crate::mob_entities::{MobEntityManager, MobKind};
use crate::player::blocks::is_liquid;
use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;

/// Beds a village needs before it spawns golems (and no fewer than its villagers).
const GOLEM_BEDS: usize = 20;
/// Villagers per golem a village keeps.
const VILLAGERS_PER_GOLEM: usize = 10;
/// Share of the villagers that must have worked in the last day.
const GOLEM_WORKERS: f32 = 0.75;
/// One chance in this many, each tick, to spawn a golem.
const GOLEM_CHANCE: u32 = 700;
/// Game ticks a work record counts.
const WORK_MEMORY: u64 = 24000;
/// Game ticks between two work records of a villager staying at its job site.
pub(super) const WORK_RECORD_INTERVAL: u32 = 1200;

/// Game ticks between two cat checks of a village (`+0x190 = tick + 0x4b0`).
const CAT_INTERVAL: u64 = 1200;
/// Villagers per cat a village keeps.
const VILLAGERS_PER_CAT: usize = 4;
/// Cats above which a village spawns no more, whatever its villagers.
const MAX_CATS: usize = 5;
/// Half side of the box, around the center of the bounds, where the cats of a village are counted.
const CAT_COUNT_REACH: f32 = 48.0;
/// Columns drawn to place a newborn (search at 0xc7bd740, called with 10, 8 and 6).
const SPAWN_TRIES: u32 = 10;
/// Spread of a drawn column on x and z around the center.
const SPAWN_SPREAD: i32 = 8;
/// Height scanned above and below the center, from the top down.
const SPAWN_HEIGHT: i32 = 6;
/// Sky darkening from which a full-moon cat can be black.
const MIDNIGHT_DARKNESS: u8 = 4;
/// Day length in game ticks.
const DAY: i32 = 24000;

/// A mob a village spawns this tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Birth {
    /// Village that spawns it.
    pub(super) village: u64,
    pub(super) kind: MobKind,
    pub(super) feet: [f32; 3],
    /// Cat of `minecraft:spawn_midnight_cat`.
    pub(super) midnight: bool,
}

/// Births of the villages of a dimension at the game tick `tick`.
pub(super) fn update(
    villages: &mut Villages,
    mobs: &MobEntityManager,
    cache: &ChunkCache,
    dimension: i32,
    tick: u64,
    rng: &mut impl Rng,
) -> Vec<Birth> {
    let rules = &cache.block_updates.rules;
    if !rules.do_mob_spawning {
        return Vec::new();
    }
    // shortcut: BDS also skips the births when a second test of the level fails (call at +0x3b0, byte 2 of the
    // result), true in every measured case and not identified; revisit if a world spawns no cat on BDS.
    let midnight_sky = full_moon(crate::world_clock::current_time())
        && rules.sky_light_reduction >= MIDNIGHT_DARKNESS;
    let mut births = Vec::new();
    for village in villages.list_mut() {
        let villagers = villagers(mobs, dimension, village.id);
        if golem_due(village, mobs, villagers, tick, rng) {
            if let Some(feet) = spawn_spot(cache, village, rng) {
                births.push(Birth {
                    village: village.id,
                    kind: MobKind::IronGolem,
                    feet,
                    midnight: false,
                });
            }
        }
        if village.next_cat_check > tick {
            continue;
        }
        village.next_cat_check = tick + CAT_INTERVAL;
        let cap = villagers / VILLAGERS_PER_CAT;
        if cap == 0 || cats_around(mobs, dimension, village) >= cap.min(MAX_CATS) {
            continue;
        }
        let midnight = midnight_sky && rng.gen_range(0..2) == 0;
        if let Some(feet) = spawn_spot(cache, village, rng) {
            births.push(Birth {
                village: village.id,
                kind: MobKind::Cat,
                feet,
                midnight,
            });
        }
    }
    births
}

/// The village draws a golem this tick: enough beds and workers, fewer golems than a tenth of its villagers,
/// then one chance in 700.
fn golem_due(
    village: &mut Village,
    mobs: &MobEntityManager,
    villagers: usize,
    tick: u64,
    rng: &mut impl Rng,
) -> bool {
    if village.beds() < villagers.max(GOLEM_BEDS) {
        return false;
    }
    village.worked.retain(|(_, at)| *at + WORK_MEMORY > tick);
    if (village.worked.len() as f32) < GOLEM_WORKERS * villagers as f32 {
        return false;
    }
    village
        .golems
        .retain(|id| mobs.get(*id).is_some_and(|golem| golem.health() > 0.0));
    village.golems.len() + village.golems_away.len() < villagers / VILLAGERS_PER_GOLEM
        && rng.gen_range(0..GOLEM_CHANCE) == 0
}

/// Full-moon day: BDS divides the level time by a day and keeps every eighth day.
fn full_moon(time: i32) -> bool {
    (time / DAY).unsigned_abs().is_multiple_of(8)
}

/// Villagers living in the village `id`.
fn villagers(mobs: &MobEntityManager, dimension: i32, id: u64) -> usize {
    mobs.all()
        .filter(|mob| mob.base.dimension == dimension && mob.health() > 0.0)
        .filter_map(|mob| mob.state.villager.as_ref())
        .filter(|data| data.life.dweller.village() == Some(id))
        .count()
}

/// Cats within 48 blocks of the center of the village bounds, on each axis.
fn cats_around(mobs: &MobEntityManager, dimension: i32, village: &Village) -> usize {
    let center = village.area().center().map(f32::floor);
    mobs.all()
        .filter(|mob| mob.kind == MobKind::Cat && mob.base.dimension == dimension)
        .filter(|mob| mob.health() > 0.0)
        .filter(|mob| {
            (0..3).all(|axis| (mob.base.position[axis] - center[axis]).abs() <= CAT_COUNT_REACH)
        })
        .count()
}

/// Feet of a newborn: ten columns drawn within 8 blocks of the center of the bounds, each kept if it lies in
/// the bounds 6 blocks above the center, then scanned from 6 above to 6 below for an open block on firm
/// ground. The first such block ends the column, kept if nothing blocks the mob there.
fn spawn_spot(cache: &ChunkCache, village: &Village, rng: &mut impl Rng) -> Option<[f32; 3]> {
    let area = village.area();
    let [cx, cy, cz] = area.center().map(|value| value.floor() as i32);
    for _ in 0..SPAWN_TRIES {
        let x = cx + rng.gen_range(0..=2 * SPAWN_SPREAD) - SPAWN_SPREAD;
        let z = cz + rng.gen_range(0..=2 * SPAWN_SPREAD) - SPAWN_SPREAD;
        if !area.contains([x, cy + SPAWN_HEIGHT, z], 0) {
            continue;
        }
        let found = (cy - SPAWN_HEIGHT..=cy + SPAWN_HEIGHT)
            .rev()
            .find(|&y| open(cache, [x, y, z]) && firm(cache, [x, y - 1, z]));
        if let Some(y) = found {
            if unobstructed(cache, [x, y, z]) {
                return Some([x as f32 + 0.5, y as f32, z as f32 + 0.5]);
            }
        }
    }
    None
}

/// Block a mob can stand in (0xc7e12b0): air, or a block whose material is replaceable.
fn open(cache: &ChunkCache, [x, y, z]: [i32; 3]) -> bool {
    cache.peek_block(x, y, z).is_some_and(|id| {
        BLOCKS.name_for(id).is_some_and(|name| {
            name == "minecraft:air" || crate::block_attachment::is_replaceable(name)
        })
    })
}

/// Ground a mob can stand on (0xc7e12b0): a solid material that is not a liquid.
fn firm(cache: &ChunkCache, [x, y, z]: [i32; 3]) -> bool {
    cache
        .peek_block(x, y, z)
        .is_some_and(|id| is_material_solid(id) && !is_liquid(id))
}

/// BDS checks the spawn obstruction of the new actor before adding it.
// shortcut: liquids only, the other actors in the way are not checked; revisit with a case where villagers
// stand on every free spot of a small village.
fn unobstructed(cache: &ChunkCache, [x, y, z]: [i32; 3]) -> bool {
    cache.peek_block(x, y, z).is_some_and(|id| !is_liquid(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_moon_comes_every_eighth_day() {
        assert!(full_moon(0));
        assert!(full_moon(23_999));
        assert!(!full_moon(30_000));
        assert!(full_moon(8 * DAY + 18_000));
        assert!(!full_moon(9 * DAY));
    }
}

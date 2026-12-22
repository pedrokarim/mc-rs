//! Flows of BDS 1.26.70.3, taken from the records of the suites `liquides` and `liquides-nether`. The tick 0 of a record
//! is the one of the command, here the first tick run after `set_block`.

use super::*;
use crate::block::testing::{flat_cache, ground, nether_floor, run};
use crate::world::chunk_cache::ChunkCache;

/// What each block of the line x (z = 0) becomes, and when: (tick, x, block).
fn line(cache: &mut ChunkCache, y: i32, ticks: i32) -> Vec<(i32, i32, u32)> {
    let mut before: Vec<u32> = (-9..=9).map(|x| cache.get_block(x, y, 0)).collect();
    let mut changes = Vec::new();
    for tick in 0..=ticks {
        run(cache, 1);
        for x in -9..=9 {
            let id = cache.get_block(x, y, 0);
            let old = &mut before[(x + 9) as usize];
            if *old != id {
                *old = id;
                changes.push((tick, x, id));
            }
        }
    }
    changes
}

fn assert_has(changes: &[(i32, i32, u32)], wanted: &[(i32, i32, u32)]) {
    for want in wanted {
        assert!(changes.contains(want), "{want:?} missing from {changes:?}");
    }
}

fn water(depth: u32) -> u32 {
    IDS.water + depth
}

fn lava(depth: u32) -> u32 {
    IDS.lava + depth
}

/// `commande-eau-coulante`: seven blocks, five ticks per block, one tick early past a chunk border (x = -1 to -2).
#[test]
fn water_runs_seven_blocks_in_a_diamond() {
    let mut cache = flat_cache("record-water");
    let y = ground(&mut cache);
    cache.set_block(0, y, 0, water(0));
    let changes = line(&mut cache, y, 60);
    let mut wanted: Vec<_> = (1..=7).map(|d| (5 * d, d, water(d as u32))).collect();
    wanted.push((5, -1, water(1)));
    wanted.extend((2..=7).map(|d| (5 * d - 1, -d, water(d as u32))));
    assert_eq!(changes.len(), wanted.len(), "{changes:?}");
    assert_has(&changes, &wanted);
    for x in -8i32..=8 {
        for z in -8i32..=8 {
            let distance = x.abs() + z.abs();
            let want = if distance <= 7 {
                water(distance as u32)
            } else {
                BLOCKS.air
            };
            assert_eq!(cache.get_block(x, y, z), want, "{x} {z}");
        }
    }
    assert_eq!(cache.block_updates.pending(), 0);
}

/// `commande-lave-coulante`: three blocks, thirty ticks per block, two depths at a time.
#[test]
fn lava_runs_three_blocks() {
    let mut cache = flat_cache("record-lava");
    let y = ground(&mut cache);
    cache.set_block(0, y, 0, lava(0));
    let changes = line(&mut cache, y, 200);
    let wanted = [
        (30, -1, lava(2)),
        (30, 1, lava(2)),
        (60, 2, lava(4)),
        (90, 3, lava(6)),
    ];
    assert_has(&changes, &wanted);
    assert_eq!(changes.len(), 6);
}

/// `liquides-nether/lave-coulante` and `eau-evaporee`: ten ticks per block and seven blocks for lava; the water of a
/// command flows as in the Overworld.
#[test]
fn the_nether_speeds_lava_up_and_keeps_water() {
    let (mut cache, y) = nether_floor();
    cache.set_block(0, y, 0, lava(0));
    let changes = line(&mut cache, y, 120);
    let wanted: Vec<_> = (1..=7).map(|d| (10 * d, d, lava(d as u32))).collect();
    assert_has(&changes, &wanted);
    assert_eq!(cache.get_block(8, y, 0), BLOCKS.air);

    cache.set_block(8, y, 8, water(0));
    run(&mut cache, 6);
    assert_eq!(cache.get_block(9, y, 8), water(1));
}

/// `source-retiree`: the water left without a source sinks one depth after the other, the last of it at tick 35.
#[test]
fn water_dries_from_the_source_out() {
    let mut cache = flat_cache("record-dry");
    let y = ground(&mut cache);
    cache.set_block(0, y, 0, water(0));
    run(&mut cache, 80);
    cache.set_block(0, y, 0, BLOCKS.air);
    let changes = line(&mut cache, y, 60);
    let wanted = [
        (5, 1, water(3)),
        (10, 2, water(4)),
        (15, 3, water(5)),
        (20, 4, water(6)),
        (25, 5, water(7)),
        (30, 6, BLOCKS.air),
        (35, 7, BLOCKS.air),
    ];
    assert_has(&changes, &wanted);
    assert_eq!(changes.iter().map(|c| c.0).max(), Some(35));
    assert!((-9..=9).all(|x| cache.get_block(x, y, 0) == BLOCKS.air));
}

/// `source-lave-retiree`.
#[test]
fn lava_dries_without_its_source() {
    let mut cache = flat_cache("record-dry-lava");
    let y = ground(&mut cache);
    cache.set_block(0, y, 0, lava(0));
    run(&mut cache, 200);
    cache.set_block(0, y, 0, BLOCKS.air);
    let changes = line(&mut cache, y, 200);
    let wanted = [
        // BDS recorded the negative x axis, across the chunk boundary.
        (30, -1, lava(6)),
        (60, -2, BLOCKS.air),
        (88, -1, BLOCKS.air),
        (90, -3, BLOCKS.air),
    ];
    assert_has(&changes, &wanted);
}

/// `source-infinie`: a source forms between two others over a slab.
#[test]
fn a_slab_holds_an_infinite_source() {
    let mut cache = flat_cache("record-slab");
    let y = ground(&mut cache);
    cache.set_block(3, y - 1, 3, BLOCKS.get("minecraft:oak_slab"));
    cache.set_block(2, y, 3, water(0));
    cache.set_block(4, y, 3, water(0));
    run(&mut cache, 40);
    assert_eq!(cache.get_block(3, y, 3), water(0));
}

/// A corridor along x in the chunk (0, 0), closed at its start.
fn corridor(cache: &mut ChunkCache, y: i32, length: i32) {
    for x in 0..=length {
        cache.set_block(x, y, 4, BLOCKS.stone);
        cache.set_block(x, y, 6, BLOCKS.stone);
    }
    cache.set_block(0, y, 5, BLOCKS.stone);
    cache.set_block(length, y, 5, BLOCKS.stone);
}

/// `casse-eau`: water crosses the lever, the tripwire and the repeater, which stay with the water in their second layer.
#[test]
fn water_crosses_the_blocks_that_can_hold_it() {
    for name in ["lever", "trip_wire", "unpowered_repeater"] {
        let mut cache = flat_cache("record-cross");
        let y = ground(&mut cache);
        corridor(&mut cache, y, 7);
        let block = BLOCKS.get(&format!("minecraft:{name}"));
        let block = if name == "lever" {
            crate::block::state::with_str(block, "lever_direction", "up_north_south").unwrap()
        } else {
            block
        };
        cache.set_block(3, y, 5, block);
        cache.block_updates.command_placed.insert([3, y, 5]);
        cache.set_block(1, y, 5, water(0));
        run(&mut cache, 40);
        assert!(
            crate::block::state::same_type(cache.get_block(3, y, 5), block),
            "{name}"
        );
        assert_eq!(cache.get_liquid(3, y, 5), water(2), "{name}");
        assert_eq!(cache.get_block(4, y, 5), water(3), "{name}");
    }
}

/// `casse-lave`: lava covers a torch without its item.
#[test]
fn lava_leaves_no_item() {
    let mut cache = flat_cache("record-lava-torch");
    let y = ground(&mut cache);
    corridor(&mut cache, y, 5);
    cache.set_block(2, y, 5, BLOCKS.get("minecraft:torch"));
    cache.set_block(1, y, 5, lava(0));
    let mut drops = Vec::new();
    for _ in 0..40 {
        run(&mut cache, 1);
        drops.extend(cache.block_updates.take_effects().drops);
    }
    assert_eq!(cache.get_block(2, y, 5), lava(2));
    assert!(drops.is_empty());
}

/// `eau-sur-lave`: water turns the lava source into obsidian, the flowing lava into cobblestone whatever its depth.
#[test]
fn water_hardens_lava_of_any_depth() {
    for (depth, solid) in [
        (0, IDS.obsidian),
        (2, IDS.cobblestone),
        (6, IDS.cobblestone),
    ] {
        let mut cache = flat_cache("record-harden");
        let y = ground(&mut cache);
        cache.set_block(3, y, 5, lava(depth));
        cache.set_block(2, y, 5, water(0));
        run(&mut cache, 2);
        assert_eq!(cache.get_block(3, y, 5), solid, "depth {depth}");
    }
}

/// `basalte`: the lava that arrives over soul soil beside blue ice only shows as basalt.
#[test]
fn lava_arrives_as_basalt() {
    let mut cache = flat_cache("record-basalt");
    let y = ground(&mut cache);
    corridor(&mut cache, y, 5);
    for x in 1..=4 {
        cache.set_block(x, y - 1, 5, IDS.soul_soil);
    }
    cache.set_block(4, y, 6, IDS.blue_ice);
    cache.set_block(1, y, 5, lava(0));
    let mut seen = Vec::new();
    for tick in 0..=100 {
        run(&mut cache, 1);
        let id = cache.get_block(4, y, 5);
        if seen.last().is_none_or(|&(_, last)| last != id) {
            seen.push((tick, id));
        }
    }
    assert_eq!(seen, [(0, BLOCKS.air), (90, IDS.basalt)]);
}

/// A sheet of three sources settles, and drying it leaves nothing: neither water nor pending update.
#[test]
fn a_large_sheet_settles() {
    let mut cache = flat_cache("record-sheet");
    let y = ground(&mut cache);
    let sources = [[-10, y, -10], [0, y, 0], [10, y, 10]];
    for [x, y, z] in sources {
        cache.set_block(x, y, z, water(0));
    }
    run(&mut cache, 80);
    assert_eq!(cache.block_updates.pending(), 0);
    for [x, y, z] in sources {
        cache.set_block(x, y, z, BLOCKS.air);
    }
    run(&mut cache, 80);
    assert_eq!(cache.block_updates.pending(), 0);
    for x in -18..=18 {
        for z in -18..=18 {
            assert_eq!(cache.get_block(x, y, z), BLOCKS.air, "{x} {z}");
        }
    }
}

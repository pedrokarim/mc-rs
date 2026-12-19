//! Single plants and flowers of the surface rules.

use super::*;

impl SurfaceDecor {
    /// Single plants and flowers: blocks, attached blocks, double plants, foliage patches, legacy flowers and flower beds.
    pub(super) fn run_plant(
        &self,
        index: usize,
        feature: &Feature,
        p: [i32; 3],
        ctx: &mut Context,
    ) -> bool {
        let attempt = Attempt::of(index);
        match feature {
            Feature::SingleBlock { block, .. } => {
                ctx.rng.next_u32();
                ctx.out.push(attempt(p, *block, Write::Plant));
                let ok = ctx.proxy.air(p) && ctx.proxy.on_ground(p);
                if ok {
                    ctx.proxy.put(p, *block, false);
                }
                ok
            }
            Feature::Attached(a) => {
                // The block list draws first, then the sides are checked. Without `may_replace`, the block takes air or
                // a plant placed before it: on BDS 1.26.70.3 a cocoa replaces the vine its jungle tree hung beside the
                // trunk.
                ctx.rng.next_u32();
                if !ctx.proxy.takes_leaf(p) || !attaches(a, p, ctx.proxy) {
                    return false;
                }
                // shortcut: a cocoa beside two logs takes the first side in the order north, south, west, east;
                // to measure when such a cocoa shows on BDS.
                let block = match a.facing {
                    Some(states) => (0..4)
                        .find(|&i| attached_side(a, p, i, ctx.proxy))
                        .map_or(a.block, |i| states[i]),
                    None => a.block,
                };
                ctx.out.push(attempt(p, block, Write::Attached));
                ctx.proxy.put(p, block, true);
                true
            }
            Feature::DoublePlant { lower, upper, .. } => {
                ctx.rng.next_u32();
                ctx.out.push(attempt(p, *lower, Write::Plant));
                let up = [p[0], p[1] + 1, p[2]];
                let ok = ctx.proxy.air(p) && ctx.proxy.on_ground(p) && ctx.proxy.air(up);
                if ok {
                    ctx.rng.next_u32();
                    ctx.proxy.put(p, *lower, false);
                    ctx.proxy.put(up, *upper, false);
                }
                ok
            }
            Feature::ForestFoliage {
                offset,
                points,
                tries,
                plants,
            } => {
                let mut placed = false;
                for _ in 0..ctx.rng.next_int(5) + offset {
                    let plant = plants[ctx.rng.next_int(plants.len() as i32) as usize];
                    for _ in 0..*points {
                        // x then z in the origin chunk, then y below the heightmap plus 32.
                        let x = p[0] + ctx.rng.next_int(16);
                        let z = p[2] + ctx.rng.next_int(16);
                        let height = ctx.proxy.tree_height(x, z) + 32;
                        if height > 0 {
                            let y = ctx.rng.next_int(height);
                            placed |= self.double_plant_patch(index, plant, [x, y, z], *tries, ctx);
                        }
                    }
                }
                placed
            }
            Feature::LegacyFlower { kind, tries } => {
                if !ctx.proxy.air(p) {
                    return false;
                }
                let flower = match kind {
                    FlowerKind::Plains => plains_flower(ctx.rng, p),
                    FlowerKind::FlowerForest => flower_forest_flower(p),
                    FlowerKind::Overworld if ctx.rng.next_int(3) == 0 => {
                        BLOCKS.get("minecraft:dandelion")
                    }
                    FlowerKind::Overworld => BLOCKS.get("minecraft:poppy"),
                    FlowerKind::Swamp => BLOCKS.get("minecraft:blue_orchid"),
                };
                let mut q = p;
                let mut placed = false;
                for _ in 0..*tries {
                    ctx.out.push(attempt(q, flower, Write::Plant));
                    if ctx.proxy.air(q) && ctx.proxy.on_ground(q) {
                        ctx.proxy.put(q, flower, false);
                        placed = true;
                    }
                    let mut offset = |mask: u32| {
                        let a = ctx.rng.next_u32() & mask;
                        let b = ctx.rng.next_u32() & mask;
                        a as i32 - b as i32
                    };
                    let dz = offset(7);
                    let dy = offset(3);
                    let dx = offset(7);
                    q = [p[0] + dx, p[1] + dy, p[2] + dz];
                }
                placed
            }
            Feature::FlowerBed { states } => {
                let growth = ctx.rng.next_int(4) as usize;
                let direction = ctx.rng.next_int(4) as usize;
                if !(ctx.proxy.air(p) && ctx.proxy.on_ground(p)) {
                    return false;
                }
                let block = states[growth][direction];
                ctx.out.push(attempt(p, block, Write::Plant));
                ctx.proxy.put(p, block, false);
                true
            }
            _ => unreachable!("run_plant runs only its own features"),
        }
    }

    /// `DoublePlantFeature::place` with a given plant (ELF `0x49a1160`): nothing when `p` is more than 4 blocks above
    /// the height of the chunks within 7 blocks, otherwise `tries` tries at `p` moved by `(u32 & 7) - (u32 & 7)` on z,
    /// `(u32 & 3) - (u32 & 3)` on y and the same as z on x, drawn in that order; a try places the plant on air whose
    /// block above is air too.
    fn double_plant_patch(
        &self,
        index: usize,
        (lower, upper): (u32, u32),
        p: [i32; 3],
        tries: i32,
        ctx: &mut Context,
    ) -> bool {
        // shortcut: the height BDS keeps per chunk (`LevelChunk + 0xfd8`) is taken as the highest column of the noise
        // plus 10: on the BDS 1.26.70.3 forests, 8 to 12 give 19 double flowers out of 19 and 15 out of 17 at their
        // block, 0 gives 19 and 5, no test 19 (with 10 more) and 15; to read in `LevelChunk` when a mountain forest
        // differs.
        let mut top = MIN_Y;
        for cx in (p[0] - 7) >> 4..=(p[0] + 7) >> 4 {
            for cz in (p[2] - 7) >> 4..=(p[2] + 7) >> 4 {
                for lx in 0..16 {
                    for lz in 0..16 {
                        top = top.max(ctx.proxy.tree_height(cx * 16 + lx, cz * 16 + lz) + 10);
                    }
                }
            }
        }
        if top < p[1] - 4 {
            return false;
        }
        let mut placed = false;
        for _ in 0..tries {
            let mut offset = |mask: u32| {
                let a = ctx.rng.next_u32() & mask;
                let b = ctx.rng.next_u32() & mask;
                a as i32 - b as i32
            };
            let dz = offset(7);
            let dy = offset(3);
            let dx = offset(7);
            let q = [p[0] + dx, p[1] + dy, p[2] + dz];
            let up = [q[0], q[1] + 1, q[2]];
            if ctx.proxy.on_ground(q) && ctx.proxy.air(q) && ctx.proxy.air(up) {
                ctx.out.push(Attempt {
                    pos: q,
                    block: lower,
                    feature: index as u32,
                    write: Write::Plant,
                });
                ctx.proxy.put(q, lower, false);
                ctx.proxy.put(up, upper, false);
                placed = true;
            }
        }
        placed
    }
}

/// Flower of the plains (ELF `0xd2d6c50`, kind 3): a tulip where the noise at `(x / 200, z / 200)` is below −0.8,
/// otherwise a dandelion one time in four, or one of four other flowers.
fn plains_flower(rng: &mut BedrockRandom, p: [i32; 3]) -> u32 {
    static FLOWERS: LazyLock<[u32; 9]> = LazyLock::new(|| {
        [
            // shortcut: order of the tulips unread (BDS fills the table at start-up), Java order assumed; to measure
            // on a BDS world where the noise is below −0.8.
            BLOCKS.get("minecraft:orange_tulip"),
            BLOCKS.get("minecraft:red_tulip"),
            BLOCKS.get("minecraft:pink_tulip"),
            BLOCKS.get("minecraft:white_tulip"),
            BLOCKS.get("minecraft:dandelion"),
            BLOCKS.get("minecraft:poppy"),
            BLOCKS.get("minecraft:azure_bluet"),
            BLOCKS.get("minecraft:oxeye_daisy"),
            BLOCKS.get("minecraft:cornflower"),
        ]
    });
    if query_noise(p[0] as f32 / 200.0, p[2] as f32 / 200.0) < -0.8 {
        return FLOWERS[rng.next_int(4) as usize];
    }
    if rng.next_int(4) < 1 {
        return FLOWERS[4];
    }
    FLOWERS[5 + rng.next_int(4) as usize]
}

/// Flower of the flower forest (ELF `0xd2d6c50`, kind 0): `(noise(x / 48, z / 48) + 1) / 2`, kept within 0 and
/// 0.9999, picks one of eleven flowers. BDS fills the table at start-up; its order is read on the flowers of a BDS
/// 1.26.70.3 flower forest, each slot holding one flower only (558 flowers; slot 0, six poppies).
fn flower_forest_flower(p: [i32; 3]) -> u32 {
    static FLOWERS: LazyLock<[u32; 11]> = LazyLock::new(|| {
        [
            "poppy",
            "poppy",
            "allium",
            "azure_bluet",
            "red_tulip",
            "orange_tulip",
            "white_tulip",
            "pink_tulip",
            "oxeye_daisy",
            "cornflower",
            "lily_of_the_valley",
        ]
        .map(|n| BLOCKS.get(&format!("minecraft:{n}")))
    });
    let v = (query_noise(p[0] as f32 / 48.0, p[2] as f32 / 48.0) + 1.0) * 0.5;
    let v = if v > 0.9999 { 0.9999 } else { v.max(0.0) };
    FLOWERS[(v * FLOWERS.len() as f32) as usize]
}

/// Marks in `kinds` the plants a feature and the features it calls place.
/// Whether a block at `p` touches what `a` asks: the top and the bottom when listed, and `min_sides` of the four
/// horizontal sides (ELF `0xd30bc80`). A side lists block names; `minecraft:air` matches air.
/// Whether side `i` (north, south, west, east) of `p` holds a block `a` hangs on.
fn attached_side(a: &Attached, p: [i32; 3], i: usize, proxy: &Proxy) -> bool {
    let [x, y, z] = p;
    let q = [[x, y, z - 1], [x, y, z + 1], [x - 1, y, z], [x + 1, y, z]][i];
    a.sides[i]
        .as_ref()
        .is_some_and(|names| match proxy.placed.get(&q) {
            Some(b) => names.contains(&state::name(b.block)),
            None => proxy.air(q) && names.contains(&"minecraft:air"),
        })
}

fn attaches(a: &Attached, p: [i32; 3], proxy: &Proxy) -> bool {
    let matches = |q: [i32; 3], names: &[&str]| match proxy.placed.get(&q) {
        Some(b) => names.contains(&state::name(b.block)),
        None => proxy.air(q) && names.contains(&"minecraft:air"),
    };
    let [x, y, z] = p;
    if a.top.as_ref().is_some_and(|t| !matches([x, y + 1, z], t))
        || a.bottom
            .as_ref()
            .is_some_and(|b| !matches([x, y - 1, z], b))
    {
        return false;
    }
    let around = [[x, y, z - 1], [x, y, z + 1], [x - 1, y, z], [x + 1, y, z]];
    let touching = around
        .iter()
        .zip(&a.sides)
        .filter(|(q, side)| side.as_ref().is_some_and(|names| matches(**q, names)))
        .count();
    touching as i32 >= a.min_sides
}

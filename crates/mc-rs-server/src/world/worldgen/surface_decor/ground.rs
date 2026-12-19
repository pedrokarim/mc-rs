//! Tree features, swamp foliage, seagrass, podzol, rocks and mushrooms of the surface rules.

use super::*;

impl SurfaceDecor {
    /// Trees and what covers the ground near water: tree features, swamp foliage, seagrass, podzol and rocks.
    pub(super) fn run_ground(
        &self,
        index: usize,
        feature: &Feature,
        p: [i32; 3],
        ctx: &mut Context,
    ) -> bool {
        let attempt = Attempt::of(index);
        match feature {
            Feature::Tree(tree) => self.place_tree(index, tree, p, ctx),
            Feature::LegacyTrees {
                count,
                selector,
                trees,
            } => {
                let n = if ctx.rng.next_int(10) == 0 {
                    (count * ctx.rng.next_float()) as i32
                } else if *count >= 1.0 {
                    ctx.rng.next_int(10).max(7) + *count as i32 - 7
                } else {
                    i32::from(ctx.rng.next_float() < *count)
                };
                self.legacy_tree_loop(n, *selector, trees, p, ctx)
            }
            Feature::SwampFoliage { seagrass, trees } => {
                let n = if ctx.rng.next_int(10) == 0 {
                    (2.0 * ctx.rng.next_float()) as i32
                } else {
                    ctx.rng.next_int(10).max(7) - 5
                };
                for _ in 0..10 {
                    let x = p[0] + ctx.rng.next_int(16);
                    let z = p[2] + ctx.rng.next_int(16);
                    self.run_feature(*seagrass, [x, p[1] + 54, z], ctx);
                }
                self.legacy_tree_loop(n, Selector::Swamp, trees, p, ctx)
            }
            Feature::Seagrass { states, chance } => {
                // Down to the first solid block of the column, then up to its first water or air block. Water there
                // that stands on the ground draws `nextFloat()`: the seagrass at `chance` or more, otherwise the tall
                // seagrass when the block above is water too. The seagrass of a biome colder than 0.15 needs water
                // above it, which no biome of these rules is.
                let ground = (ctx.proxy.top_of)(p[0], p[2]);
                let q = [p[0], ground + 1, p[2]];
                let covered = (q[1]..p[1]).any(|y| {
                    ctx.proxy
                        .placed
                        .get(&[p[0], y, p[2]])
                        .is_some_and(|b| b.tree || y == q[1])
                });
                let mut placed = false;
                if q[1] < SEA_LEVEL && !covered {
                    let blocks: &[u32] = if ctx.rng.next_float() >= *chance {
                        &states[..1]
                    } else if q[1] + 1 < SEA_LEVEL {
                        &states[1..]
                    } else {
                        &[]
                    };
                    for (dy, &block) in blocks.iter().enumerate() {
                        let at = [q[0], q[1] + dy as i32, q[2]];
                        ctx.out.push(attempt(at, block, Write::Water));
                        ctx.proxy.put(at, block, false);
                        placed = true;
                    }
                }
                // Four draws move the next iteration, drawn after the last one too.
                for _ in 0..4 {
                    ctx.rng.next_u32();
                }
                placed
            }
            Feature::PodzolArea { block, .. } => {
                let r = ctx.rng.next_int(4) + 1;
                for x in -r..=r {
                    for z in -r..=r {
                        if x * x + z * z <= r * r {
                            let at = [p[0] + x, p[1] - 1, p[2] + z];
                            ctx.out.push(attempt(at, *block, Write::Convert));
                        }
                    }
                }
                true
            }
            Feature::ForestRock { block, radius } => {
                let r = *radius;
                for _ in 0..ctx.rng.next_int(3) {
                    let dz = ctx.rng.next_int(16);
                    let dx = ctx.rng.next_int(16);
                    let (x, z) = (p[0] + dx, p[2] + dz);
                    let q = [x, (ctx.proxy.top_of)(x, z) + 1, z];
                    self.forest_rock(index, *block, r, q, ctx);
                }
                true
            }
            _ => unreachable!("run_ground runs only its own features"),
        }
    }

    /// Small and huge mushrooms.
    pub(super) fn run_mushroom(
        &self,
        index: usize,
        feature: &Feature,
        p: [i32; 3],
        ctx: &mut Context,
    ) -> bool {
        let attempt = Attempt::of(index);
        match feature {
            Feature::HugeMushroom => {
                let shape = Shape::draw(ctx.rng);
                let proxy = &*ctx.proxy;
                let room = |q: [i32; 3]| match proxy.placed.get(&q) {
                    Some(b) => state::name(b.block).ends_with("_leaves"),
                    None => proxy.air(q),
                };
                let fits = p[1] > MIN_Y
                    && p[1] + shape.height + 1 < MAX_Y
                    && proxy.grows_on([p[0], p[1] - 1, p[2]], &SOIL)
                    && (0..=shape.height + 1).all(|dy| {
                        let r = if dy > 3 { MAX_RADIUS } else { 0 };
                        (-r..=r)
                            .all(|dx| (-r..=r).all(|dz| room([p[0] + dx, p[1] + dy, p[2] + dz])))
                    });
                if fits {
                    shape.blocks(p, |q, block| {
                        ctx.out.push(attempt(q, block, Write::Leaf));
                        ctx.proxy.put(q, block, true);
                    });
                }
                fits
            }
            Feature::Mushroom { block } => {
                let below = [p[0], p[1] - 1, p[2]];
                let ok = ctx.proxy.air(p)
                    && ctx.proxy.holds(below)
                    && (ctx.proxy.log(below)
                        || MUSHROOM_SHADE
                            .iter()
                            .all(|&(dx, dz)| ctx.proxy.shaded([p[0] + dx, p[1], p[2] + dz])));
                if ok {
                    ctx.out.push(attempt(p, *block, Write::Plant));
                    ctx.proxy.put(p, *block, false);
                }
                // shortcut: the 1.26.52.3 code draws six offsets after its try, a BDS 1.26.70.3 fallen birch with two
                // mushrooms gives five draws per mushroom with the chance of `optional_log_brown_mushroom_feature`,
                // so four here; to measure on more mushrooms (taiga, forest).
                for _ in 0..4 {
                    ctx.rng.next_u32();
                }
                ok
            }
            _ => unreachable!("run_mushroom runs only its own features"),
        }
    }
}

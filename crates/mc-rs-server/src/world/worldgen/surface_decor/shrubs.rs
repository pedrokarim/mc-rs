//! Bushes, melons, bamboo and vines of the surface rules.

use super::*;

impl SurfaceDecor {
    /// Bushes and patches: berry bushes, dead bushes and melons.
    pub(super) fn run_shrub(
        &self,
        index: usize,
        feature: &Feature,
        p: [i32; 3],
        ctx: &mut Context,
    ) -> bool {
        let attempt = Attempt::of(index);
        match feature {
            Feature::BerryBush { states, tries } => {
                let mut q = p;
                let mut placed = false;
                for _ in 0..*tries {
                    let below = [q[0], q[1] - 1, q[2]];
                    if ctx.proxy.air(q) && ctx.proxy.grows_on(below, &["minecraft:grass_block"]) {
                        let block = states[ctx.rng.next_int(8) as usize];
                        ctx.out.push(attempt(q, block, Write::Plant));
                        ctx.proxy.put(q, block, false);
                        placed = true;
                    }
                    let mut offset = |mask: u32| {
                        let a = ctx.rng.next_u32() & mask;
                        let b = ctx.rng.next_u32() & mask;
                        a as i32 - b as i32
                    };
                    let dx = offset(7);
                    let dz = offset(7);
                    let dy = offset(3);
                    q = [p[0] + dx, p[1] + dy, p[2] + dz];
                }
                placed
            }
            Feature::DeadBush { block, tries } => {
                let mut base = p;
                while base[1] > MIN_Y && (ctx.proxy.air(base) || ctx.proxy.leaves(base)) {
                    base[1] -= 1;
                }
                base[1] -= 1;
                let mut placed = false;
                for _ in 0..*tries {
                    let mut offset = |mask: u32| {
                        let a = ctx.rng.next_u32() & mask;
                        let b = ctx.rng.next_u32() & mask;
                        a as i32 - b as i32
                    };
                    let dz = offset(7);
                    let dy = offset(3);
                    let dx = offset(7);
                    let q = [base[0] + dx, base[1] + dy, base[2] + dz];
                    if ctx.proxy.air(q) && ctx.proxy.on_ground(q) {
                        ctx.out.push(attempt(q, *block, Write::Plant));
                        ctx.proxy.put(q, *block, false);
                        placed = true;
                    }
                }
                placed
            }
            Feature::Melon { block, tries } => {
                let mut placed = false;
                for _ in 0..*tries {
                    let mut offset = |mask: u32| {
                        let a = ctx.rng.next_u32() & mask;
                        let b = ctx.rng.next_u32() & mask;
                        a as i32 - b as i32
                    };
                    let dz = offset(7);
                    let dy = offset(3);
                    let dx = offset(7);
                    let q = [p[0] + dx, p[1] + dy, p[2] + dz];
                    let below = [q[0], q[1] - 1, q[2]];
                    if ctx.proxy.replaceable(q, &MELON_REPLACES)
                        && ctx.proxy.grows_on(below, &["minecraft:grass_block"])
                    {
                        ctx.out.push(attempt(q, *block, Write::Plant));
                        ctx.proxy.put(q, *block, false);
                        placed = true;
                    }
                }
                placed
            }
            _ => unreachable!("run_shrub runs only its own features"),
        }
    }

    /// Bamboo and vines.
    pub(super) fn run_climber(
        &self,
        index: usize,
        feature: &Feature,
        p: [i32; 3],
        ctx: &mut Context,
    ) -> bool {
        let attempt = Attempt::of(index);
        match feature {
            Feature::Bamboo {
                stalk,
                large,
                small,
                ..
            } => {
                if !ctx.proxy.air(p) || !ctx.proxy.on_ground(p) {
                    return false;
                }
                let mut h =
                    (p[2] as u32).wrapping_mul(0x6ebfff5) ^ (p[0] as u32).wrapping_mul(0x2fc20f);
                h = h.wrapping_mul(0x285b825).wrapping_add(0xb).wrapping_mul(h);
                let count = ctx.rng.next_int(8 + ((h >> 24) % 5) as i32) + 5;
                let mut q = p;
                for i in 0..count {
                    if !ctx.proxy.air(q) {
                        break;
                    }
                    let write = if i == 0 { Write::Plant } else { Write::Stalk };
                    ctx.out.push(attempt(q, *stalk, write));
                    ctx.proxy.put(q, *stalk, false);
                    q[1] += 1;
                }
                if q[1] - p[1] >= 3 {
                    for (dy, block) in [(0, *large), (-1, *large), (-2, *small)] {
                        let at = [q[0], q[1] + dy, q[2]];
                        ctx.out.push(attempt(at, block, Write::Stalk));
                        ctx.proxy.put(at, block, false);
                    }
                }
                true
            }
            Feature::Vines { block } => {
                // The 1.26.52.3 code walks up to the highest block of the chunks around the column; above the blocks
                // the proxy knows, the walk only meets air and draws nothing.
                let top = ctx
                    .proxy
                    .placed
                    .keys()
                    .map(|q| q[1])
                    .max()
                    .unwrap_or(0)
                    .max((ctx.proxy.top_of)(p[0], p[2]));
                let mut q = [p[0], 64, p[2]];
                let mut placed = false;
                while q[1] <= top {
                    if ctx.proxy.air(q) {
                        let face = VINE_FACES.iter().find(|(_, [dx, dz])| {
                            ctx.proxy.holds_vine([q[0] + dx, q[1], q[2] + dz])
                        });
                        if let Some(&(bits, _)) = face {
                            let vine = state::with_int(*block, "vine_direction_bits", bits)
                                .expect("vine_direction_bits");
                            ctx.out.push(attempt(q, vine, Write::Beside));
                            ctx.proxy.put(q, vine, false);
                            placed = true;
                        }
                    } else {
                        for axis in [0, 2] {
                            let a = ctx.rng.next_u32() & 3;
                            let b = ctx.rng.next_u32() & 3;
                            q[axis] += a as i32 - b as i32;
                        }
                    }
                    q[1] += 1;
                }
                placed
            }
            _ => unreachable!("run_climber runs only its own features"),
        }
    }
}

/// Faces `VinesFeature` tries, in its order (2 to 5), as the direction bits of the vine and the offset of the block
/// that holds it: the face is that of the holding block, opposite the vine (tables at ELF `0x1491886` and
/// `0x1adfef8` of the 1.26.52.3 code).
const VINE_FACES: [(i32, [i32; 2]); 4] = [(1, [0, 1]), (4, [0, -1]), (8, [1, 0]), (2, [-1, 0])];

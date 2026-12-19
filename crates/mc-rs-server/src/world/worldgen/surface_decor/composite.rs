//! Surface features that run other features: scatter, sequence, search, weighted and aggregate.

use super::*;

impl SurfaceDecor {
    /// Features that run other features: scatter, sequence, search, weighted and aggregate.
    pub(super) fn run_composite(&self, feature: &Feature, p: [i32; 3], ctx: &mut Context) -> bool {
        match feature {
            Feature::Scatter {
                iterations,
                chance,
                order,
                coords,
                feature,
            } => {
                let passes = match chance {
                    None => true,
                    Some(Chance::Ratio(num, den)) => num == den || ctx.rng.next_u32() % den < *num,
                    Some(Chance::Percent {
                        by_biome,
                        without_source,
                    }) => {
                        let percent = if *ctx.source_set {
                            by_biome[ctx.biome as usize]
                        } else {
                            *without_source
                        };
                        percent >= 100.0
                            || (percent > 0.0 && ctx.rng.next_float() * 100.0 < percent)
                    }
                };
                *ctx.source_set = true;
                let mut placed = false;
                for i in 0..if passes { *iterations } else { 0 } {
                    let mut d = [0i32; 3];
                    // The grid counter counts the iterations down: on BDS 1.26.70.3 the cocoa of a jungle tree goes
                    // to (0, 1), (1, 0), (2, 0), (0, −1) in that order (both layers of a tree whose draws all match).
                    let mut grid = (*iterations - 1 - i) as u32;
                    for &axis in order {
                        d[axis] = match coords[axis] {
                            // shortcut: the noise top ignores the carvers, so the 2 seagrass BDS grows in a carved
                            // pond of the measured swamp are missed (its 9 others stand where the surface of mc-rs
                            // differs); to revisit when the rules can read the carved terrain of the neighbours.
                            Coord::Heightmap => {
                                (ctx.proxy.top_of)(p[0] + d[0], p[2] + d[2]) + 1 - p[axis]
                            }
                            ref c => c.sample(ctx.rng, &mut grid),
                        };
                    }
                    placed |=
                        self.run_feature(*feature, [p[0] + d[0], p[1] + d[1], p[2] + d[2]], ctx);
                }
                placed
            }
            Feature::Sequence { features } => {
                let mut q = p;
                for &f in features {
                    *ctx.given = None;
                    if !self.run_feature(f, q, ctx) {
                        return false;
                    }
                    q = ctx.given.take().unwrap_or(q);
                }
                true
            }
            Feature::Search { from, to, feature } => (from[1]..=*to).any(|dy| {
                let q = [p[0] + from[0], p[1] + dy, p[2] + from[2]];
                self.run_feature(*feature, q, ctx)
            }),
            Feature::Weighted { features } => {
                let total = features.iter().fold(0, |t, (_, w)| (t as f32 + w) as i32);
                let mut pick = if total == 0 {
                    0
                } else {
                    ctx.rng.next_int(total)
                };
                for &(f, w) in features {
                    pick = (pick as f32 - w) as i32;
                    if pick < 0 {
                        return self.run_feature(f, p, ctx);
                    }
                }
                false
            }
            Feature::Aggregate {
                early_out,
                features,
            } => {
                let mut placed = false;
                for &f in features {
                    if self.run_feature(f, p, ctx) {
                        placed = true;
                        if *early_out == EarlyOut::FirstSuccess {
                            break;
                        }
                    } else if *early_out == EarlyOut::FirstFailure && !placed {
                        break;
                    }
                }
                placed
            }
            _ => unreachable!("run_composite runs only its own features"),
        }
    }
}

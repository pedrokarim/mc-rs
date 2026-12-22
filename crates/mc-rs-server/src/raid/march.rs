//! March of the raiders to the village (`minecraft:behavior.move_to_village`, `goal_radius` 2).
//!
//! Read in the kept records of BDS 1.26.70.3 (suite `raids`, harnesses `marche`, `defaite` and `seuil`): a raider
//! wanders for 3 to 5 s after its spawn, the `minecraft:dweller` interval of `minecraft:raid_configuration`
//! (`update_interval_base` 60, `update_interval_variant` 40), then walks to a point of its own inside the village
//! bounds and stops there. Eleven raiders stopped at eleven points, up to 30 blocks from the center on each axis.
//! After a defeat each raider starts its party on the tick it stops.

use rand::Rng;

use super::waves::march_speed;
use crate::ai::memory::Routine;
use crate::entity_interact::villager_life::poi::VillageArea;
use crate::entity_interact::Ctx;
use crate::world::chunk_cache::ChunkCache;

/// Ticks between the spawn of a raider and its march.
const JOIN_TICKS: std::ops::RangeInclusive<u32> = 60..=100;
/// `goal_radius` of `move_to_village`, squared.
const ARRIVAL_SQ: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// Not yet part of the village: ticks left.
    Joining(u32),
    /// On its way to this point.
    Walking([f64; 3]),
}

/// Raiders that have not reached their point of the village.
#[derive(Debug, Default)]
pub struct March {
    raiders: Vec<(u64, Step)>,
}

impl March {
    /// The raider `id` has just spawned.
    pub fn add(&mut self, id: u64, rng: &mut impl Rng) {
        let wait = rng.gen_range(JOIN_TICKS);
        self.raiders.push((id, Step::Joining(wait)));
    }

    /// Whether the raider `id` is still on its way.
    pub fn is_marching(&self, id: u64) -> bool {
        self.raiders.iter().any(|(raider, _)| *raider == id)
    }

    /// The raiders still waiting leave now. After a defeat 0.25 s after a spawn (`raids/seuil`), the five raiders
    /// left within 0.3 s.
    pub fn hurry(&mut self) {
        for (_, step) in &mut self.raiders {
            if matches!(step, Step::Joining(_)) {
                *step = Step::Joining(1);
            }
        }
    }

    /// One tick: departures, then arrivals, which free the raider for its other behaviors.
    // shortcut: a raider whose point cannot be reached keeps trying and never parties; to revisit with a record of
    // a raid on a generated village, where a point may fall inside a house.
    pub fn tick(
        &mut self,
        ctx: &mut Ctx,
        area: VillageArea,
        cache: &mut ChunkCache,
        rng: &mut impl Rng,
    ) {
        self.raiders.retain_mut(|(id, step)| {
            let Some(mob) = ctx.mobs.get(*id).filter(|mob| mob.health() > 0.0) else {
                return false;
            };
            let (kind, position) = (mob.kind, mob.base.position);
            match step {
                Step::Joining(left) if *left > 1 => *left -= 1,
                Step::Joining(_) => {
                    let target = goal(area, cache, rng);
                    *step = Step::Walking(target);
                    ctx.mobs.set_routine(
                        *id,
                        Some(Routine {
                            target: Some(target),
                            speed: kind.movement_speed() * march_speed(kind),
                            look: None,
                            stop_sq: Some(ARRIVAL_SQ),
                        }),
                    );
                }
                Step::Walking(target) => {
                    let (dx, dz) = (
                        f64::from(position[0]) - target[0],
                        f64::from(position[2]) - target[2],
                    );
                    if dx * dx + dz * dz <= ARRIVAL_SQ {
                        ctx.mobs.set_routine(*id, None);
                        return false;
                    }
                }
            }
            true
        });
    }
}

/// Point of the village a raider walks to: a column drawn inside the bounds, on its surface when it is loaded.
fn goal(area: VillageArea, cache: &mut ChunkCache, rng: &mut impl Rng) -> [f64; 3] {
    let x = rng.gen_range(area.min[0]..=area.max[0]);
    let z = rng.gen_range(area.min[2]..=area.max[2]);
    let y =
        super::raids::surface(cache, x, z).map_or_else(|| f64::from(area.center()[1]), f64::from);
    [f64::from(x) + 0.5, y, f64::from(z) + 0.5]
}

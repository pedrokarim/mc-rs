//! Walk of the pillager patrols: the captain goes to a distant block (`move_to_random_block`, 512 blocks, speed × 0.55)
//! and its followers stay around it (`follow_target_leader`, 5 blocks, speed × 0.8, a leader within 64 blocks).
//!
//! Recorded on BDS 1.26.70.3 (suite `patrouilles-marche`, two patrols followed for 40 s): the captain walks at a steady
//! 1.6 blocks/s without a stop, 62 blocks almost in a straight line. Its followers set off once it is about 5 blocks
//! away, then walk at 3.3 blocks/s from one point to another, ahead of it as well as behind.

use std::collections::HashMap;

use rand::Rng;

use super::captain::IllagerRole;
use crate::ai::memory::Routine;
use crate::entity_interact::Ctx;
use crate::world::worlds::Worlds;

/// `block_distance` of `move_to_random_block`.
// shortcut: block drawn evenly in the square; both recorded captains left toward negative x, too few to tell a rule. To
// revisit with ten captains.
const BLOCK_DISTANCE: i32 = 512;
/// `within_radius` of `move_to_random_block`: the captain has arrived and draws another block.
const BLOCK_REACHED: f64 = 8.0;
const CAPTAIN_SPEED: f32 = 0.55;
/// Length of a leg: the route to the block is walked by legs, a route of 512 blocks being out of reach.
const LEG: f64 = 12.0;
/// The next leg starts at this distance from the end of the last one, so that the captain does not stop.
const LEG_REACHED: f64 = 2.0;
/// A leg that takes longer is blocked (water, cliff): another distant block is drawn.
const LEG_TIMEOUT: u32 = 240;

/// `within_radius`, `follow_distance` and `search_cooldown` (1 s) of `follow_target_leader`.
const LEADER_RANGE: f64 = 64.0;
const FOLLOW_DISTANCE: f64 = 5.0;
const SEARCH_TICKS: u32 = 20;
const FOLLOWER_SPEED: f32 = 0.8;
const FOLLOWER_ARRIVAL: f64 = 1.0;
const FOLLOWER_TIMEOUT: u32 = 100;

#[derive(Default)]
struct Walk {
    /// Distant block of a captain (x, z).
    block: Option<[f64; 2]>,
    /// End of the current leg.
    leg: Option<[f64; 3]>,
    /// Ticks since the leg started or, without one, since the last search.
    ticks: u32,
}

/// Patrol members on the move, by runtime ID.
#[derive(Default)]
pub struct Patrols {
    walks: HashMap<u64, Walk>,
}

struct Member {
    id: u64,
    dimension: i32,
    position: [f32; 3],
    speed: f32,
    captain: bool,
}

fn distance(a: [f32; 3], x: f64, z: f64) -> f64 {
    (f64::from(a[0]) - x).hypot(f64::from(a[2]) - z)
}

/// End of the next leg from `from` to the block, straight at it.
fn next_leg(from: [f32; 3], block: [f64; 2]) -> [f64; 2] {
    let left = distance(from, block[0], block[1]);
    let part = (LEG / left.max(LEG)).min(1.0);
    let (x, z) = (f64::from(from[0]), f64::from(from[2]));
    [x + (block[0] - x) * part, z + (block[1] - z) * part]
}

impl Patrols {
    /// One game tick of the patrols.
    pub fn tick(&mut self, ctx: &mut Ctx, worlds: &Worlds, rng: &mut impl Rng) {
        let members: Vec<Member> = ctx
            .mobs
            .all()
            .filter(|mob| mob.health() > 0.0 && mob.state.raid.is_none())
            .filter_map(|mob| {
                let captain = match mob.state.illager_role? {
                    IllagerRole::PatrolCaptain => true,
                    IllagerRole::PatrolFollower => false,
                    IllagerRole::SquadCaptain => return None,
                };
                let factor = if captain {
                    CAPTAIN_SPEED
                } else {
                    FOLLOWER_SPEED
                };
                Some(Member {
                    id: mob.base.entity_runtime_id,
                    dimension: mob.base.dimension,
                    position: mob.base.position,
                    speed: mob.kind.movement_speed() * factor,
                    captain,
                })
            })
            .collect();
        if members.is_empty() {
            self.walks.clear();
            return;
        }
        self.walks
            .retain(|id, _| members.iter().any(|member| member.id == *id));
        for member in &members {
            let leader = (!member.captain)
                .then(|| nearest_captain(member, &members))
                .flatten();
            let leader_walks =
                leader.is_some_and(|l| self.walks.get(&l.id).is_some_and(|w| w.leg.is_some()));
            let walk = self.walks.entry(member.id).or_default();
            walk.ticks += 1;
            let had_leg = walk.leg.is_some();
            let goal = if member.captain {
                walk.captain_goal(member, rng)
            } else {
                walk.follower_goal(member, leader, leader_walks, rng)
            };
            if let Some([x, z]) = goal {
                let at = |v: f64| v.floor() as i32;
                walk.leg = worlds.get(member.dimension).lock().ok().and_then(|mut c| {
                    let y = super::raids::surface(&mut c, at(x), at(z))?;
                    Some([x, f64::from(y), z])
                });
                walk.ticks = 0;
            }
            if goal.is_some() || (had_leg && walk.leg.is_none()) {
                let routine = walk.leg.map(|target| Routine {
                    target: Some(target),
                    speed: member.speed,
                    look: None,
                    stop_sq: None,
                });
                ctx.mobs.set_routine(member.id, routine);
            }
        }
    }
}

fn nearest_captain<'a>(member: &Member, members: &'a [Member]) -> Option<&'a Member> {
    let gap = |other: &Member| {
        distance(
            member.position,
            f64::from(other.position[0]),
            f64::from(other.position[2]),
        )
    };
    members
        .iter()
        .filter(|other| other.captain && other.dimension == member.dimension)
        .filter(|other| gap(other) <= LEADER_RANGE)
        .min_by(|a, b| gap(a).total_cmp(&gap(b)))
}

impl Walk {
    /// Where the captain's next leg ends, `None` while it walks the current one.
    fn captain_goal(&mut self, member: &Member, rng: &mut impl Rng) -> Option<[f64; 2]> {
        match self.leg {
            Some([x, _, z]) => {
                if self.ticks >= LEG_TIMEOUT {
                    self.block = None;
                } else if distance(member.position, x, z) > LEG_REACHED {
                    return None;
                }
            }
            // The next column was not loaded: another try each second, toward another block.
            None if self.block.is_some() => {
                if self.ticks < SEARCH_TICKS {
                    return None;
                }
                self.block = None;
            }
            None => {}
        }
        let block = self
            .block
            .filter(|[x, z]| distance(member.position, *x, *z) > BLOCK_REACHED)
            .unwrap_or_else(|| {
                [member.position[0], member.position[2]].map(|v| {
                    f64::from(v).floor()
                        + f64::from(rng.gen_range(-BLOCK_DISTANCE..=BLOCK_DISTANCE))
                        + 0.5
                })
            });
        self.block = Some(block);
        Some(next_leg(member.position, block))
    }

    /// Where the follower goes next, `None` while it walks or waits.
    fn follower_goal(
        &mut self,
        member: &Member,
        leader: Option<&Member>,
        leader_walks: bool,
        rng: &mut impl Rng,
    ) -> Option<[f64; 2]> {
        let Some(leader) = leader else {
            self.leg = None;
            return None;
        };
        let (x, z) = (f64::from(leader.position[0]), f64::from(leader.position[2]));
        match self.leg {
            Some([lx, _, lz]) => {
                let arrived = distance(member.position, lx, lz) <= FOLLOWER_ARRIVAL;
                if !arrived && self.ticks < FOLLOWER_TIMEOUT {
                    return None;
                }
                if !leader_walks {
                    self.leg = None;
                    self.ticks = 0;
                    return None;
                }
            }
            None => {
                if self.ticks < SEARCH_TICKS || distance(member.position, x, z) <= FOLLOW_DISTANCE {
                    return None;
                }
            }
        }
        let mut offset = || rng.gen_range(-FOLLOW_DISTANCE..=FOLLOW_DISTANCE);
        Some([x + offset(), z + offset()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: u64, x: f32, captain: bool) -> Member {
        Member {
            id,
            dimension: 0,
            position: [x, 64.0, 0.5],
            speed: 0.2,
            captain,
        }
    }

    #[test]
    fn captain_walks_by_legs_to_a_distant_block() {
        let mut rng = rand::thread_rng();
        let mut walk = Walk::default();
        let captain = member(1, 0.5, true);
        let end = walk.captain_goal(&captain, &mut rng).unwrap();
        assert!(distance(captain.position, end[0], end[1]) <= LEG + 1e-6);
        walk.leg = Some([end[0], 64.0, end[1]]);
        // Same leg until its end is near, then the next one toward the same block.
        if distance(captain.position, end[0], end[1]) > LEG_REACHED {
            assert_eq!(walk.captain_goal(&captain, &mut rng), None);
        }
        walk.block = Some([300.5, 0.5]);
        walk.leg = Some([1.5, 64.0, 0.5]);
        let next = walk.captain_goal(&captain, &mut rng).unwrap();
        assert!((next[0] - 12.5).abs() < 1e-6 && (next[1] - 0.5).abs() < 1e-6);
        assert_eq!(walk.block, Some([300.5, 0.5]));
    }

    #[test]
    fn follower_waits_until_the_captain_is_away() {
        let mut rng = rand::thread_rng();
        let mut walk = Walk {
            ticks: SEARCH_TICKS,
            ..Walk::default()
        };
        let follower = member(2, 0.5, false);
        let near = member(1, 4.5, true);
        assert_eq!(
            walk.follower_goal(&follower, Some(&near), true, &mut rng),
            None
        );
        let away = member(1, 7.5, true);
        let end = walk
            .follower_goal(&follower, Some(&away), true, &mut rng)
            .unwrap();
        assert!((end[0] - 7.5).abs() <= FOLLOW_DISTANCE && (end[1] - 0.5).abs() <= FOLLOW_DISTANCE);
        // Without a captain in range, it stops.
        walk.leg = Some([end[0], 64.0, end[1]]);
        assert_eq!(walk.follower_goal(&follower, None, false, &mut rng), None);
        assert!(walk.leg.is_none());
    }
}

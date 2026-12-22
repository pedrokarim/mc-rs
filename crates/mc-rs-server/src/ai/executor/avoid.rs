//! Villager routines and fleeing from players and mobs.

use super::*;

// ---------------------------------------------------------------------------
// Fuite devant le joueur (`minecraft:behavior.avoid_mob_type`)
// ---------------------------------------------------------------------------

/// Emploi du temps du villageois : marche vers la case posée dans `memory.routine`, puis reste sur
/// place tant qu'elle est atteinte (`minecraft:behavior.work`, `mingle`, `sleep`).
#[derive(Default)]
pub struct RoutineExecutor {
    target: Option<[f64; 3]>,
    looking: bool,
}

impl RoutineExecutor {
    pub fn active(
        memory: &Memory,
        _base: &EntityBase,
        _players: &[super::super::PlayerSnapshot],
    ) -> bool {
        memory.routine.is_some()
    }
}

impl Executor for RoutineExecutor {
    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let Some(routine) = ctx.memory.routine else {
            return false;
        };
        ctx.memory.movement_speed = routine.speed;
        let mut target = routine.target;
        let mut look = routine.look;
        if let (Some(t), Some(stop_sq)) = (target, routine.stop_sq) {
            let p = ctx.base.position;
            let d2 = (f64::from(p[0]) - t[0]).powi(2) + (f64::from(p[2]) - t[2]).powi(2);
            if d2 <= stop_sq {
                target = None;
            } else {
                look = None;
            }
        }
        if let Some(look) = look {
            ctx.memory.look_target = Some(look);
            self.looking = true;
        } else if std::mem::take(&mut self.looking) {
            ctx.memory.look_target = None;
        }
        match target {
            None => {
                if self.target.take().is_some() {
                    ctx.memory.move_target = None;
                    ctx.memory.clear_move_direction();
                }
            }
            Some(target) => {
                // Une cible mobile ne relance la route que lorsqu'elle change de bloc.
                let block = |t: [f64; 3]| t.map(|v| v.floor() as i64);
                if self.target.map(block) != Some(block(target)) || ctx.memory.move_target.is_none()
                {
                    ctx.memory.route_update_required = true;
                }
                ctx.memory.move_target = Some(target);
                self.target = Some(target);
            }
        }
        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.target = None;
        memory.move_target = None;
        memory.clear_move_direction();
        if std::mem::take(&mut self.looking) {
            memory.look_target = None;
        }
    }
}

/// Le mob s'éloigne du joueur le plus proche tant qu'il est à moins de `max_dist` blocs (évocateur :
/// 8 blocs, `walk_speed_multiplier` 0,6). Il vise un point à `FLEE_STEP` blocs à l'opposé du joueur,
/// recalculé quand il l'atteint ou toutes les secondes.
pub struct AvoidPlayerExecutor {
    speed: f32,
    max_dist_sq: f64,
    repick: u32,
}

/// Distance du point de fuite (blocs).
pub(super) const FLEE_STEP: f32 = 7.0;
/// Ticks entre deux choix du point de fuite.
pub(super) const FLEE_REPICK_TICKS: u32 = 20;

impl AvoidPlayerExecutor {
    pub fn new(speed: f32, max_dist: f64) -> Self {
        Self {
            speed,
            max_dist_sq: max_dist * max_dist,
            repick: 0,
        }
    }

    fn nearest(
        &self,
        base: &EntityBase,
        players: &[super::super::PlayerSnapshot],
    ) -> Option<[f32; 3]> {
        players
            .iter()
            .filter(|p| p.is_attackable())
            .map(|p| (dist_sq(base.position, p.position), p.position))
            .filter(|(d, _)| *d <= self.max_dist_sq)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, p)| p)
    }

    /// Lançable si un joueur attaquable est à portée.
    pub fn should_flee(
        max_dist: f64,
    ) -> impl Fn(&Memory, &EntityBase, &[super::super::PlayerSnapshot]) -> bool {
        let probe = Self::new(0.0, max_dist);
        move |_m, base, players| probe.nearest(base, players).is_some()
    }
}

impl Executor for AvoidPlayerExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.movement_speed = self.speed;
        self.repick = 0;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let Some(player) = self.nearest(ctx.base, ctx.players) else {
            return false;
        };
        steer_away(ctx, player, &mut self.repick);
        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.move_target = None;
        memory.clear_move_direction();
    }
}

/// Aims the mob at a point `FLEE_STEP` blocks away from `threat`, on the opposite side, picked again when the mob
/// reaches it or every second (`repick` counts the ticks down).
pub(super) fn steer_away(ctx: &mut ExecCtx, threat: [f32; 3], repick: &mut u32) {
    let reached = ctx.memory.move_target.is_none_or(|t| {
        let dx = t[0] - ctx.base.position[0] as f64;
        let dz = t[2] - ctx.base.position[2] as f64;
        dx * dx + dz * dz < TARGET_REACHED_DIST_SQ
    });
    if *repick == 0 || reached {
        let (dx, dz) = (
            ctx.base.position[0] - threat[0],
            ctx.base.position[2] - threat[2],
        );
        let len = (dx * dx + dz * dz).sqrt().max(1e-3);
        ctx.memory.move_target = Some([
            (ctx.base.position[0] + dx / len * FLEE_STEP) as f64,
            ctx.base.position[1] as f64,
            (ctx.base.position[2] + dz / len * FLEE_STEP) as f64,
        ]);
        ctx.memory.route_update_required = true;
        *repick = FLEE_REPICK_TICKS;
    }
    *repick -= 1;
}

/// The villager walks away from the nearest mob of `memory.threats` closer than `max_dist`
/// (`minecraft:behavior.avoid_mob_type` of `villager_v2.json`: zombie, zombie_villager, illager, vex and zoglin
/// families, 8 blocks, walk and sprint speed × 0.6). Each flight aims at one point drawn as Java's
/// `DefaultRandomPos.getPosAway` with the defaults of `avoid_target_xz` (16) and `avoid_target_y` (7): within 90° of
/// the direction away from the threat, up to 16 blocks on each axis, and farther from the threat than the mob. The
/// flight ends at that point or when its route fails. Measured on BDS
/// 1.26.70.3 by `villages-restes/poursuite-noye` and `poursuite-zombie`: villager at 3.1 blocks/s, undead at 2.2.
///
/// A flight is followed by a rest ([`FLEE_REST_TICKS`]): the villager stands still while the undead comes back to it,
/// until its first hit makes it panic.
// shortcut: no line of sight required and no vertical draw (the point stays at the mob's height), where BDS needs
// to see the threat and falls back on a point twice as far from it when no draw fits; to revisit with a chase
// behind a wall or on uneven ground.
pub struct AvoidMobExecutor {
    speed: f32,
    max_dist_sq: f32,
}

/// Rest after a flight, in ticks. Deduced from the records, not read in BDS: over 32 chases the villager stood still up
/// to 2.6 s with the undead at reach without fleeing again, and the shortest time from the end of a flight to the next
/// one is 4.95 s, so any rest between these two values fits. One trial is set aside: it fled 1.8 s after a walk that had
/// begun with the undead at 5 blocks, taken for another behavior.
// shortcut: 4.5 s is a choice inside that range; to revisit with a longer chase out of reach of the undead.
const FLEE_REST_TICKS: u32 = 90;

/// Horizontal reach of the flee point (`avoid_target_xz`).
pub(super) const AVOID_TARGET_XZ: f64 = 16.0;
/// Draws of the flee point before the flight is given up (`RandomPos` tries ten times).
pub(super) const AVOID_TRIES: u32 = 10;

impl AvoidMobExecutor {
    pub fn new(speed: f32, max_dist: f32) -> Self {
        Self {
            speed,
            max_dist_sq: max_dist * max_dist,
        }
    }

    fn nearest(max_dist_sq: f32, memory: &Memory, base: &EntityBase) -> Option<[f32; 3]> {
        memory
            .threats
            .iter()
            .map(|t| {
                let range_sq = t.start_distance.map_or(max_dist_sq, |d| d * d);
                (dist_sq(base.position, t.position), range_sq, t.position)
            })
            .filter(|(d, range_sq, _)| *d <= f64::from(*range_sq))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, _, t)| t)
    }

    /// Can start with a threat in range, once rested from the last flight.
    pub fn should_flee(
        max_dist: f32,
    ) -> impl Fn(&Memory, &EntityBase, &[super::super::PlayerSnapshot]) -> bool {
        let max_dist_sq = max_dist * max_dist;
        move |memory, base, _players| {
            memory.flee_rest == 0 && Self::nearest(max_dist_sq, memory, base).is_some()
        }
    }

    /// Flee point away from `threat` (`getPosAway`), `None` if no draw fits.
    pub(super) fn flee_point(
        position: [f32; 3],
        threat: [f32; 3],
        rng: &mut impl Rng,
    ) -> Option<[f64; 3]> {
        let (px, pz) = (f64::from(position[0]), f64::from(position[2]));
        let (away_x, away_z) = (px - f64::from(threat[0]), pz - f64::from(threat[2]));
        let threat_sq = |x: f64, z: f64| {
            (x - f64::from(threat[0])).powi(2) + (z - f64::from(threat[2])).powi(2)
        };
        let current = threat_sq(px, pz);
        for _ in 0..AVOID_TRIES {
            let angle = away_z.atan2(away_x)
                + f64::from(2.0 * rng.gen::<f32>() - 1.0) * std::f64::consts::FRAC_PI_2;
            let reach = rng.gen::<f64>().sqrt() * std::f64::consts::SQRT_2 * AVOID_TARGET_XZ;
            let (dx, dz) = (reach * angle.cos(), reach * angle.sin());
            if dx.abs() > AVOID_TARGET_XZ || dz.abs() > AVOID_TARGET_XZ {
                continue;
            }
            let (x, z) = ((px + dx).floor() + 0.5, (pz + dz).floor() + 0.5);
            if threat_sq(x, z) > current {
                return Some([x, f64::from(position[1]), z]);
            }
        }
        None
    }
}

impl Executor for AvoidMobExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.movement_speed = self.speed;
        memory.move_target = None;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let Some(target) = ctx.memory.move_target else {
            let Some(threat) = Self::nearest(self.max_dist_sq, ctx.memory, ctx.base) else {
                return false;
            };
            let Some(point) = Self::flee_point(ctx.base.position, threat, &mut rand::thread_rng())
            else {
                return false;
            };
            ctx.memory.move_target = Some(point);
            ctx.memory.route_update_required = true;
            return true;
        };
        let dx = target[0] - ctx.base.position[0] as f64;
        let dz = target[2] - ctx.base.position[2] as f64;
        let failed = ctx
            .memory
            .failed_route
            .is_some_and(|(_, goal)| goal == target.map(|v| v.floor() as i32));
        !failed && dx * dx + dz * dz >= TARGET_REACHED_DIST_SQ
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.flee_rest = FLEE_REST_TICKS;
        memory.move_target = None;
        memory.clear_move_direction();
    }
}

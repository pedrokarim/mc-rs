//! Ender dragon: flight, phases and attacks.
//!
//! BDS ports the Java 1.12 dragon (`EntityDragon` and `dragon/phase/*`): the constants and the order of the
//! computations in `EnderDragon::aiStep` and in the `dragon*` goals of BDS Linux 1.26.66.1 are Java's (twenty-four
//! nodes on three circles and their neighbours, a 0.06 thrust, turns capped at 50°, the head hitting for 10 and the
//! wings for 5, wing flaps and growls). Differences measured on BDS and kept here:
//!
//! - the dragon moves twice per tick: the common physics moves it by the previous tick's velocity and slows that
//!   velocity by 0.91 horizontally, then `aiStep` moves it by the velocity it has just computed (`dragon/vol`: 0.06,
//!   then 0.17 and 0.25 blocks over the first ticks, 0.86 blocks per tick when cruising; the model gives 0.06,
//!   0.169, 0.263 and 0.8635);
//! - the outer ring of nodes is used only while crystals remain (`> 0` in the holding pattern, `>= 0` in Java);
//! - strafing and charging start only if the dragon sees the player;
//! - the perched dragon turns towards the player with a factor of 1 (0.7 in Java), without the `* 0.1` of flight,
//!   and looks for the player within 20 blocks with no height limit; BDS has no `SittingAttacking` phase.

use mc_rs_proto::packets::player::entity_flags;
use rand::Rng;

use super::bee::FlightRequest;
use super::{ControlCtx, Controller, PlayerSnapshot};
use crate::world::chunk_cache::ChunkCache;

/// Neighbours of the 24 nodes (`EnderDragon::findPath`), one bit per node; table read in BDS, same as Java.
const NEIGHBORS: [u32; 24] = [
    6146, 8197, 8202, 16404, 32808, 32848, 65696, 131392, 131712, 263424, 526848, 525313, 1581057,
    3166214, 2138120, 6373424, 4358208, 12910976, 9044480, 9706496, 15216640, 13688832, 11763712,
    8257536,
];
/// End sea level; nodes fly at least 10 blocks higher.
// shortcut: 63 as in Java, the value BDS reads (`Dimension` + 0xac) is not measured; revisit if the flight heights
// measured over the main island differ.
const SEA_LEVEL: i32 = 63;
/// Height of the dragon's eyes for line of sight, until its head is placed (first tick).
const EYE_HEIGHT: f32 = 3.4;

/// Reach of the head attach point toward the head, in blocks.
const HEAD_SOUND_REACH: f32 = 5.6875;

/// Where BDS plays the dragon's `mob.warning` and its growl in flight: 5.6875 blocks toward the head and 1 above the
/// feet the dragon had before its move of the tick (BDS 1.26.70.3, `dragon/flammes`: exact on the perched dragon;
/// `dragon/vol`: same offset from the previous position for each sound in flight). The growls of the perched
/// attack and the one of the charge from the perch stay at mid-height of the body, as on BDS.
pub fn head_sound_position(feet: [f32; 3], yaw_degrees: f32) -> [f32; 3] {
    let yaw = yaw_degrees.to_radians();
    [
        feet[0] + yaw.sin() * HEAD_SOUND_REACH,
        feet[1] + 1.0,
        feet[2] - yaw.cos() * HEAD_SOUND_REACH,
    ]
}
/// Player size.
const PLAYER_WIDTH: f64 = 0.6;
const PLAYER_HEIGHT: f64 = 1.8;
const PLAYER_EYE: f32 = 1.62;
/// `dragon_fireball.json`: power, uncertainty, start offset; the projectile leaves from the middle of the
/// dragon's box (`anchor: middle`), one block in front of it towards its target.
const FIREBALL_POWER: f32 = 1.3;
const FIREBALL_UNCERTAINTY: f32 = 10.0;
const FIREBALL_OFFSET: f32 = 0.5;
const MIDDLE: f32 = 2.0;
/// `LevelEvent` for the particles of a block broken by the dragon (BDS: 2009, data 65).
pub const DESTROY_EVENT: i32 = 2009;
pub const DESTROY_EVENT_DATA: i32 = 65;

/// Path between nodes (Java `Path`): points and index of the next one.
#[derive(Debug, Clone)]
struct Path {
    points: Vec<[i32; 3]>,
    index: usize,
}

impl Path {
    fn finished(&self) -> bool {
        self.index >= self.points.len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PhaseKind {
    HoldingPattern,
    Strafe,
    LandingApproach,
    Landing,
    Scanning,
    /// `SittingAttacking` of Java: the growl before the flames.
    Attacking,
    Flaming,
    Takeoff,
    Charge,
}

/// Box of a body part (head, neck, body, wings).
#[derive(Debug, Clone, Copy, Default)]
struct Part {
    min: [f64; 3],
    max: [f64; 3],
}

impl Part {
    /// Box of `width` × `height` standing on `feet`, like `Entity::setPosition`.
    fn at(feet: [f64; 3], width: f64, height: f64) -> Self {
        Self {
            min: [feet[0] - width / 2.0, feet[1], feet[2] - width / 2.0],
            max: [
                feet[0] + width / 2.0,
                feet[1] + height,
                feet[2] + width / 2.0,
            ],
        }
    }

    fn grow(self, x: f64, y: f64, z: f64) -> Self {
        Self {
            min: [self.min[0] - x, self.min[1] - y, self.min[2] - z],
            max: [self.max[0] + x, self.max[1] + y, self.max[2] + z],
        }
    }

    fn offset(self, y: f64) -> Self {
        Self {
            min: [self.min[0], self.min[1] + y, self.min[2]],
            max: [self.max[0], self.max[1] + y, self.max[2]],
        }
    }

    fn touches(self, player: [f64; 3]) -> bool {
        let half = PLAYER_WIDTH / 2.0;
        player[0] + half > self.min[0]
            && player[0] - half < self.max[0]
            && player[1] + PLAYER_HEIGHT > self.min[1]
            && player[1] < self.max[1]
            && player[2] + half > self.min[2]
            && player[2] - half < self.max[2]
    }
}

pub struct DragonFlight {
    /// The 24 nodes, computed when first needed (`initPathPoints`).
    nodes: Vec<[i32; 3]>,
    /// Frozen nodes: placed over a loaded chunk. The others are computed again on the next need (Java and BDS
    /// compute them once, when first needed, in a world where the arena is already loaded).
    nodes_ready: [bool; 24],
    phase: PhaseKind,
    path: Option<Path>,
    target: Option<[f64; 3]>,
    /// Player being strafed, shown to the client in key 6.
    strafe_player: Option<u64>,
    fireball_charge: u32,
    holding_clockwise: bool,
    strafe_clockwise: bool,
    /// Phase counter: scanning time, flaming ticks, ticks since the end of the charge.
    timer: u32,
    takeoff_first: bool,
    flame_count: u32,
    velocity: [f64; 3],
    yaw_velocity: f32,
    ring: [[f64; 2]; 64],
    ring_index: i32,
    anim: f32,
    prev_anim: f32,
    growl: i32,
    slowed: bool,
    head: Option<Part>,
    neck: Option<Part>,
}

impl Default for DragonFlight {
    fn default() -> Self {
        Self::new()
    }
}

impl DragonFlight {
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            nodes_ready: [false; 24],
            phase: PhaseKind::HoldingPattern,
            path: None,
            target: None,
            strafe_player: None,
            fireball_charge: 0,
            holding_clockwise: false,
            strafe_clockwise: false,
            timer: 0,
            takeoff_first: false,
            flame_count: 0,
            velocity: [0.0; 3],
            yaw_velocity: 0.0,
            ring: [[0.0; 2]; 64],
            ring_index: -1,
            anim: 0.0,
            prev_anim: 0.0,
            growl: 100,
            slowed: false,
            head: None,
            neck: None,
        }
    }

    fn stationary(&self) -> bool {
        matches!(
            self.phase,
            PhaseKind::Scanning | PhaseKind::Attacking | PhaseKind::Flaming
        )
    }

    /// `PhaseManager::setPhase`: nothing if the phase does not change, otherwise `initPhase` of the new one.
    fn set_phase(&mut self, phase: PhaseKind) {
        if phase == self.phase {
            return;
        }
        self.phase = phase;
        self.path = None;
        self.target = None;
        self.timer = 0;
        if matches!(
            phase,
            PhaseKind::Scanning | PhaseKind::Attacking | PhaseKind::Flaming
        ) {
            // Perched, the dragon no longer moves (`dragon/vol`: no movement during the ~100 perched ticks).
            self.velocity = [0.0; 3];
        }
        match phase {
            PhaseKind::Strafe => {
                self.fireball_charge = 0;
                self.strafe_player = None;
            }
            PhaseKind::Flaming => self.flame_count += 1,
            PhaseKind::Takeoff => self.takeoff_first = true,
            _ => {}
        }
        if phase != PhaseKind::Strafe {
            self.strafe_player = None;
        }
    }

    // --- Nodes and paths ---

    /// `initPathPoints` then `getNearestPpIdx` of the dragon's position.
    fn init_nodes(
        &mut self,
        cache: &mut ChunkCache,
        feet: [f64; 3],
        crystals: Option<u32>,
    ) -> usize {
        if self.nodes.is_empty() {
            self.nodes = vec![[0; 3]; 24];
        }
        for i in 0..24 {
            if !self.nodes_ready[i] {
                self.nodes[i] = node(cache, i);
                self.nodes_ready[i] = cache.readable(self.nodes[i][0], self.nodes[i][2]);
            }
        }
        self.nearest_node(feet, crystals)
    }

    fn nearest_node(&self, at: [f64; 3], crystals: Option<u32>) -> usize {
        let p = at.map(|v| v.floor() as i32);
        let first = if crystals.unwrap_or(0) == 0 { 12 } else { 0 };
        let mut best = 10000.0f32;
        let mut index = 0;
        for (k, n) in self.nodes.iter().enumerate().skip(first) {
            let d = distance_sq(*n, p);
            if d < best {
                best = d;
                index = k;
            }
        }
        index
    }

    /// `findPath`: A* between nodes `start` and `end`, `extra` appended at the end of the path.
    fn find_path(
        &self,
        start: usize,
        end: usize,
        extra: Option<[i32; 3]>,
        crystals: Option<u32>,
    ) -> Option<Path> {
        let first = if crystals.unwrap_or(0) == 0 { 12 } else { 0 };
        let mut total = [0.0f32; 24];
        let mut estimate = [0.0f32; 24];
        let mut previous: [Option<usize>; 24] = [None; 24];
        let mut assigned = [false; 24];
        let mut visited = [false; 24];
        let dist = |a: usize, b: usize| distance_sq(self.nodes[a], self.nodes[b]).sqrt();
        let mut open = vec![start];
        assigned[start] = true;
        estimate[start] = dist(start, end);
        let mut closest = start;
        while !open.is_empty() {
            let at = (0..open.len())
                .min_by(|&a, &b| estimate[open[a]].total_cmp(&estimate[open[b]]))
                .unwrap_or(0);
            let p = open.remove(at);
            assigned[p] = false;
            if p == end {
                return Some(self.make_path(start, end, &previous, extra));
            }
            if dist(p, end) < dist(closest, end) {
                closest = p;
            }
            visited[p] = true;
            for q in first..24 {
                if NEIGHBORS[p] & (1 << q) == 0 || visited[q] {
                    continue;
                }
                let cost = total[p] + dist(p, q);
                let queued = open.contains(&q);
                if !queued || cost < total[q] {
                    previous[q] = Some(p);
                    total[q] = cost;
                    estimate[q] = cost + dist(q, end);
                    if !queued {
                        open.push(q);
                        assigned[q] = true;
                    }
                }
            }
        }
        (closest != start).then(|| self.make_path(start, closest, &previous, extra))
    }

    fn make_path(
        &self,
        start: usize,
        end: usize,
        previous: &[Option<usize>; 24],
        extra: Option<[i32; 3]>,
    ) -> Path {
        let mut points = vec![self.nodes[end]];
        let mut at = end;
        while at != start {
            match previous[at] {
                Some(p) => {
                    points.push(self.nodes[p]);
                    at = p;
                }
                None => break,
            }
        }
        points.reverse();
        points.extend(extra);
        Path { points, index: 0 }
    }

    /// `navigateToNextPathNode`: next point of the path, raised by 0 to 20 blocks.
    fn next_point(&mut self) {
        let Some(path) = self.path.as_mut().filter(|p| !p.finished()) else {
            return;
        };
        let p = path.points[path.index];
        path.index += 1;
        let y = f64::from(p[1]) + f64::from(rand::thread_rng().gen::<f32>() * 20.0);
        self.target = Some([f64::from(p[0]), y, f64::from(p[2])]);
    }

    /// End node of a round: outer ring while crystals remain, otherwise middle ring.
    fn ring_end(k: i32, crystals: Option<u32>) -> usize {
        if crystals.unwrap_or(0) > 0 {
            k.rem_euclid(12) as usize
        } else {
            (((k - 12) & 7) + 12) as usize
        }
    }

    fn new_round(&mut self, ctx: &mut ControlCtx, crystals: Option<u32>, strafe: bool) {
        let feet = ctx.base.position.map(f64::from);
        let start = self.init_nodes(ctx.chunk_cache, feet, crystals);
        let mut k = start as i32;
        let clockwise = if strafe {
            &mut self.strafe_clockwise
        } else {
            &mut self.holding_clockwise
        };
        if rand::thread_rng().gen_range(0..8) == 0 {
            *clockwise = !*clockwise;
            k += 6;
        }
        k += if *clockwise { 1 } else { -1 };
        self.path = self.find_path(start, Self::ring_end(k, crystals), None, crystals);
        if let Some(path) = self.path.as_mut() {
            path.index += 1;
        }
    }

    // --- Phases ---

    fn holding_pattern(&mut self, ctx: &mut ControlCtx, crystals: Option<u32>, podium: [i32; 3]) {
        let feet = ctx.base.position.map(f64::from);
        let d = self.target.map_or(0.0, |t| distance_sq_f(t, feet));
        if !(100.0..=22500.0).contains(&d) {
            if self.path.as_ref().is_some_and(Path::finished) {
                let alive = crystals.unwrap_or(0);
                let mut rng = rand::thread_rng();
                if rng.gen_range(0..alive + 3) == 0 {
                    self.set_phase(PhaseKind::LandingApproach);
                    return;
                }
                let center = podium.map(|v| f64::from(v) + 0.5);
                let player = nearest_player(ctx.players, center, 64.0);
                if let Some(player) = player {
                    let p = player.position.map(f64::from);
                    let spread = (distance_sq_f(center, p) / 512.0) as i32;
                    if (rng.gen_range(0..spread.abs() + 2) == 0 || rng.gen_range(0..alive + 2) == 0)
                        && self.sees(ctx, &player)
                    {
                        self.strafe(ctx, player.runtime_id, crystals);
                        return;
                    }
                }
            }
            if self.path.as_ref().is_none_or(Path::finished) {
                self.new_round(ctx, crystals, false);
            }
            self.next_point();
        }
    }

    /// Start strafing `player` (`setTarget` of `PhaseStrafePlayer`).
    fn strafe(&mut self, ctx: &mut ControlCtx, player: u64, crystals: Option<u32>) {
        self.set_phase(PhaseKind::Strafe);
        self.strafe_player = Some(player);
        let Some(p) = ctx.players.iter().find(|p| p.runtime_id == player) else {
            return;
        };
        let feet = ctx.base.position.map(f64::from);
        let at = p.position.map(f64::from);
        let start = self.init_nodes(ctx.chunk_cache, feet, crystals);
        let end = self.nearest_node(at, crystals);
        let (bx, bz) = (at[0].floor() as i32, at[2].floor() as i32);
        let horizontal = (f64::from(bx) - feet[0]).hypot(f64::from(bz) - feet[2]);
        let rise = (0.4000000059604645 + horizontal / 80.0 - 1.0).min(10.0);
        let extra = [bx, (at[1] + rise).floor() as i32, bz];
        self.path = self.find_path(start, end, Some(extra), crystals);
        if let Some(path) = self.path.as_mut() {
            path.index += 1;
            self.next_point();
        }
    }

    fn strafe_tick(&mut self, ctx: &mut ControlCtx, crystals: Option<u32>, origin: [f32; 3]) {
        let Some(player) = self
            .strafe_player
            .and_then(|id| ctx.players.iter().find(|p| p.runtime_id == id))
            .filter(|p| p.is_attackable())
            .copied()
        else {
            self.set_phase(PhaseKind::HoldingPattern);
            return;
        };
        let feet = ctx.base.position.map(f64::from);
        let at = player.position.map(f64::from);
        if self.path.as_ref().is_some_and(Path::finished) {
            let horizontal = (at[0] - feet[0]).hypot(at[2] - feet[2]);
            let rise = (0.4000000059604645 + horizontal / 80.0 - 1.0).min(10.0);
            self.target = Some([at[0], at[1] + rise, at[2]]);
        }
        let d = self.target.map_or(0.0, |t| distance_sq_f(t, feet));
        if !(100.0..=22500.0).contains(&d) {
            if self.path.as_ref().is_none_or(Path::finished) {
                self.new_round(ctx, crystals, true);
            }
            self.next_point();
        }
        if distance_sq_f(at, feet) < 4096.0 && self.sees(ctx, &player) {
            self.fireball_charge += 1;
            let to = normalize([at[0] - feet[0], 0.0, at[2] - feet[2]]);
            let yaw = f64::from(ctx.base.yaw).to_radians();
            let facing = normalize([yaw.sin(), 0.0, -yaw.cos()]);
            let dot = (to[0] * facing[0] + to[2] * facing[2]) as f32;
            let angle = f64::from(dot).acos().to_degrees() as f32 + 0.5;
            if self.fireball_charge >= 5 && (0.0..10.0).contains(&angle) {
                self.shoot(ctx, &player, origin);
                self.fireball_charge = 0;
                if let Some(path) = self.path.as_mut() {
                    path.index = path.points.len();
                }
                self.set_phase(PhaseKind::HoldingPattern);
            }
        } else if self.fireball_charge > 0 {
            self.fireball_charge -= 1;
        }
    }

    /// Dragon fireball: `minecraft:shooter` of `ender_dragon.json`, projectile `dragon_fireball.json`. Measured in
    /// `dragon/vol`: it leaves 2.5 blocks above the dragon's feet (middle of its box plus the 0.5 offset), one block in
    /// front of it towards the player, from the position it had at the start of the tick.
    fn shoot(&mut self, ctx: &mut ControlCtx, player: &PlayerSnapshot, origin: [f32; 3]) {
        let aimed = [
            player.position[0],
            player.position[1] + PLAYER_HEIGHT as f32 / 2.0,
            player.position[2],
        ];
        let middle = [origin[0], origin[1] + MIDDLE, origin[2]];
        let (dx, dz) = (aimed[0] - middle[0], aimed[2] - middle[2]);
        let horizontal = dx.hypot(dz).max(1e-6);
        let from = [
            middle[0] + dx / horizontal,
            middle[1] + FIREBALL_OFFSET,
            middle[2] + dz / horizontal,
        ];
        let aim = [aimed[0] - from[0], aimed[1] - from[1], aimed[2] - from[2]];
        let velocity = super::charged_shot::shot_velocity(
            aim,
            FIREBALL_POWER,
            FIREBALL_UNCERTAINTY,
            &mut rand::thread_rng(),
        );
        ctx.memory.flight.push(FlightRequest::DragonShot {
            origin,
            from,
            velocity,
        });
    }

    fn landing_approach(&mut self, ctx: &mut ControlCtx, crystals: Option<u32>, podium: [i32; 3]) {
        let feet = ctx.base.position.map(f64::from);
        let d = self.target.map_or(0.0, |t| distance_sq_f(t, feet));
        if !(100.0..=22500.0).contains(&d) {
            if self.path.as_ref().is_none_or(Path::finished) {
                let start = self.init_nodes(ctx.chunk_cache, feet, crystals);
                let center = podium.map(f64::from);
                let end = match nearest_player(ctx.players, center, 128.0) {
                    Some(p) => {
                        let v =
                            normalize([f64::from(p.position[0]), 0.0, f64::from(p.position[2])]);
                        self.nearest_node([-v[0] * 40.0, 105.0, -v[2] * 40.0], crystals)
                    }
                    None => self.nearest_node([40.0, f64::from(podium[1]), 0.0], crystals),
                };
                self.path = self.find_path(start, end, Some(podium), crystals);
                if let Some(path) = self.path.as_mut() {
                    path.index += 1;
                }
            }
            self.next_point();
            if self.path.as_ref().is_some_and(Path::finished) {
                self.set_phase(PhaseKind::Landing);
            }
        }
    }

    fn landing(&mut self, ctx: &mut ControlCtx, podium: [i32; 3]) {
        let target = *self.target.get_or_insert(podium.map(f64::from));
        if distance_sq_f(target, ctx.base.position.map(f64::from)) < 1.0 {
            self.flame_count = 0;
            self.set_phase(PhaseKind::Scanning);
        }
    }

    fn scanning(&mut self, ctx: &mut ControlCtx) {
        self.timer += 1;
        let feet = ctx.base.position.map(f64::from);
        if let Some(player) = nearest_player(ctx.players, feet, 20.0) {
            // BDS 1.26.70.3 (`dragon/flammes`): 28 ticks between the end of the flames and the first growl, three
            // more than Java's `scanningTime > 25`.
            if self.timer > 28 {
                self.set_phase(PhaseKind::Attacking);
                self.strafe_player = Some(player.runtime_id);
                return;
            }
            let to = normalize([
                f64::from(player.position[0]) - feet[0],
                0.0,
                f64::from(player.position[2]) - feet[2],
            ]);
            let yaw = f64::from(ctx.base.yaw).to_radians();
            let facing = normalize([yaw.sin(), 0.0, -yaw.cos()]);
            let angle = ((to[0] * facing[0] + to[2] * facing[2]) as f32)
                .acos()
                .to_degrees()
                + 0.5;
            if !(0.0..=10.0).contains(&angle) {
                // Head of the perched dragon, taken at block precision as BDS does.
                let head = self.head.map_or(feet, |h| {
                    [
                        (h.min[0] + h.max[0]) / 2.0,
                        h.min[1],
                        (h.min[2] + h.max[2]) / 2.0,
                    ]
                });
                let dx = f64::from(player.position[0]) - head[0].floor();
                let dz = f64::from(player.position[2]) - head[2].floor();
                let turn = wrap_degrees(180.0 - dx.atan2(dz).to_degrees() as f32 - ctx.base.yaw)
                    .clamp(-100.0, 100.0);
                let f2 = (dx * dx + dz * dz).sqrt() as f32 + 1.0;
                self.yaw_velocity = self.yaw_velocity * 0.8 + turn * (1.0 / f2.min(40.0) / f2);
                ctx.base.yaw += self.yaw_velocity;
            }
        } else if let Some(player) = self.strafe_player {
            // Target picked on the previous tick: BDS shows it for one tick (key 6), then the charge heads for its
            // position with a growl (`dragon/vol`).
            let at = ctx
                .players
                .iter()
                .find(|p| p.runtime_id == player)
                .map(|p| p.position);
            self.set_phase(PhaseKind::Takeoff);
            if let Some(at) = at {
                self.set_phase(PhaseKind::Charge);
                self.target = Some(at.map(f64::from));
                ctx.memory.flight.push(FlightRequest::Sound(
                    mc_rs_proto::packets::world::LevelSoundEvent::MAD,
                ));
            }
        } else if self.timer >= 100 {
            match nearest_player(ctx.players, feet, 150.0).filter(|p| self.sees(ctx, p)) {
                Some(player) => self.strafe_player = Some(player.runtime_id),
                None => self.set_phase(PhaseKind::Takeoff),
            }
        }
    }

    /// `SittingAttacking`: 41 ticks, a growl on each but the first (BDS 1.26.70.3, `dragon/flammes`: 40 `mad` one tick
    /// apart, the flame cloud ten ticks after the last).
    fn attacking(&mut self, ctx: &mut ControlCtx) {
        let ticks = self.timer;
        self.timer += 1;
        if ticks > 0 {
            ctx.memory.flight.push(FlightRequest::Sound(
                mc_rs_proto::packets::world::LevelSoundEvent::MAD,
            ));
        }
        if ticks >= 40 {
            self.set_phase(PhaseKind::Flaming);
        }
    }

    /// `SittingFlaming`: the flame cloud on the tenth tick, then scanning or take-off after 200 ticks and four flames
    /// (BDS 1.26.70.3, `dragon/flammes`: four clouds 267 ticks apart, then the dragon flies off).
    fn flaming(&mut self, ctx: &mut ControlCtx) {
        self.timer += 1;
        if self.timer == 10 {
            if let Some(at) = self.flame_spot(ctx) {
                ctx.memory.flight.push(FlightRequest::DragonFlame { at });
            }
        }
        if self.timer >= 200 {
            self.set_phase(if self.flame_count >= 4 {
                PhaseKind::Takeoff
            } else {
                PhaseKind::Scanning
            });
        }
    }

    /// Spot of the flame cloud (Java's `SittingFlaming`): 2.5 blocks ahead of the head, at the middle of its height,
    /// lowered to the first block that is not air, then set on top of it.
    // shortcut: Java's spot; on BDS (`dragon/flammes`, one perch facing the player) the cloud is 8.15 blocks ahead of
    // the dragon's feet instead of 9; revisit with a harness where the player stands beside the perched dragon.
    fn flame_spot(&self, ctx: &mut ControlCtx) -> Option<[f64; 3]> {
        let head = self.head?;
        let feet = ctx.base.position.map(f64::from);
        let center = [0, 1, 2].map(|i| (head.min[i] + head.max[i]) / 2.0);
        let ahead = normalize([center[0] - feet[0], 0.0, center[2] - feet[2]]);
        let x = center[0] + ahead[0] * 2.5;
        let z = center[2] + ahead[2] * 2.5;
        let mut y = center[1];
        loop {
            let block =
                ctx.chunk_cache
                    .get_block(x.floor() as i32, y.floor() as i32, z.floor() as i32);
            if block != crate::world::block_registry::BLOCKS.air {
                break;
            }
            y -= 1.0;
            if y < 0.0 {
                y = 0.0;
                break;
            }
        }
        Some([x, y.floor() + 1.0, z])
    }

    fn takeoff(&mut self, ctx: &mut ControlCtx, crystals: Option<u32>, podium: [i32; 3]) {
        let feet = ctx.base.position.map(f64::from);
        if !self.takeoff_first && self.path.is_some() {
            let center = podium.map(|v| f64::from(v) + 0.5);
            if distance_sq_f(center, feet) > 100.0 {
                self.set_phase(PhaseKind::HoldingPattern);
            }
            return;
        }
        self.takeoff_first = false;
        let start = self.init_nodes(ctx.chunk_cache, feet, crystals);
        let look = self.takeoff_look(ctx, podium);
        let k = self.nearest_node([-look[0] * 40.0, 105.0, -look[2] * 40.0], crystals) as i32;
        self.path = self.find_path(start, Self::ring_end(k, crystals), None, crystals);
        if let Some(path) = self.path.as_mut() {
            path.index += 1;
            self.next_point();
        }
    }

    /// `getHeadLookVec` at takeoff: look lowered according to the distance to the portal.
    fn takeoff_look(&self, ctx: &ControlCtx, podium: [i32; 3]) -> [f64; 3] {
        let feet = ctx.base.position.map(f64::from);
        let center = podium.map(|v| f64::from(v) + 0.5);
        let f = ((distance_sq_f(center, feet).sqrt() as f32) / 4.0).max(1.0);
        let pitch = f64::from(-(6.0 / f) * 1.5 * 5.0).to_radians();
        let yaw = f64::from(ctx.base.yaw).to_radians();
        [
            -yaw.sin() * pitch.cos(),
            -pitch.sin(),
            yaw.cos() * pitch.cos(),
        ]
    }

    fn charge(&mut self, ctx: &mut ControlCtx) {
        let Some(target) = self.target else {
            self.set_phase(PhaseKind::HoldingPattern);
            return;
        };
        if self.timer > 0 {
            self.timer += 1;
            if self.timer > 10 {
                self.set_phase(PhaseKind::HoldingPattern);
            }
            return;
        }
        let d = distance_sq_f(target, ctx.base.position.map(f64::from));
        // The dragon goes through blocks: no collision ever stops the charge.
        if !(100.0..=22500.0).contains(&d) {
            self.timer += 1;
        }
    }

    fn max_rise(&self) -> f64 {
        match self.phase {
            PhaseKind::Landing => 1.5,
            PhaseKind::Charge => 3.0,
            _ => 0.6,
        }
    }

    fn yaw_factor(&self) -> f32 {
        let f = (self.velocity[0].hypot(self.velocity[2]) as f32) + 1.0;
        let capped = f.min(40.0);
        if self.phase == PhaseKind::Landing {
            capped / f
        } else {
            0.7 / capped / f
        }
    }

    fn local_update(
        &mut self,
        ctx: &mut ControlCtx,
        crystals: Option<u32>,
        podium: [i32; 3],
        origin: [f32; 3],
    ) {
        match self.phase {
            PhaseKind::HoldingPattern => self.holding_pattern(ctx, crystals, podium),
            PhaseKind::Strafe => self.strafe_tick(ctx, crystals, origin),
            PhaseKind::LandingApproach => self.landing_approach(ctx, crystals, podium),
            PhaseKind::Landing => self.landing(ctx, podium),
            PhaseKind::Scanning => self.scanning(ctx),
            PhaseKind::Attacking => self.attacking(ctx),
            PhaseKind::Flaming => self.flaming(ctx),
            PhaseKind::Takeoff => self.takeoff(ctx, crystals, podium),
            PhaseKind::Charge => self.charge(ctx),
        }
    }

    /// Line of sight to the player's eyes. BDS casts it from the dragon's attach point 3 (the head, `getAttachPos`
    /// called by the sight test of the `dragonstrafeplayer` and `dragonscanning` goals).
    // shortcut: centre of Java's head part for that point, the position BDS derives is not measured; revisit with a
    // harness where a low wall blocks the perched dragon's view.
    fn sees(&self, ctx: &mut ControlCtx, player: &PlayerSnapshot) -> bool {
        let feet = ctx.base.position;
        let eye = self
            .head
            .map_or([feet[0], feet[1] + EYE_HEIGHT, feet[2]], |h| {
                [0, 1, 2].map(|i| ((h.min[i] + h.max[i]) / 2.0) as f32)
            });
        let target = [
            player.position[0],
            player.position[1] + PLAYER_EYE,
            player.position[2],
        ];
        super::sensor::line_of_sight(ctx.chunk_cache, eye, target)
    }

    /// `getMovementOffsets(offset)`: yaw and height `offset` ticks earlier.
    fn offsets(&self, offset: i32) -> [f64; 2] {
        self.ring[((self.ring_index - offset) & 63) as usize]
    }

    // --- Tick ---

    /// BDS common physics: move by the previous tick's velocity, without collision, then horizontal air drag (the
    /// dragon has no gravity, hence no vertical drag).
    fn common_move(&mut self, base: &mut crate::entity::EntityBase) {
        for (axis, v) in self.velocity.iter().enumerate() {
            base.position[axis] += *v as f32;
        }
        self.velocity[0] *= 0.91;
        self.velocity[2] *= 0.91;
    }

    fn tick(&mut self, ctx: &mut ControlCtx) {
        let origin = ctx.base.position;
        self.common_move(ctx.base);
        // Wing flap: the animation phase climbs back above -0.3.
        let before = (self.prev_anim * std::f32::consts::PI * 2.0).cos();
        let now = (self.anim * std::f32::consts::PI * 2.0).cos();
        if before <= -0.3 && now >= -0.3 {
            ctx.memory.flight.push(FlightRequest::Sound(
                mc_rs_proto::packets::world::LevelSoundEvent::FLAP,
            ));
        }
        if !self.stationary() {
            self.growl -= 1;
            if self.growl < 0 {
                ctx.memory.flight.push(FlightRequest::SoundAt {
                    sound: mc_rs_proto::packets::world::LevelSoundEvent::MAD,
                    at: head_sound_position(origin, ctx.base.yaw),
                });
                self.growl = 200 + rand::thread_rng().gen_range(0..200);
            }
        }
        self.prev_anim = self.anim;
        let speed = self.velocity[0].hypot(self.velocity[2]) as f32;
        let step = 0.2 / (speed * 10.0 + 1.0) * 2f32.powf(self.velocity[1] as f32);
        self.anim += if self.stationary() {
            0.1
        } else if self.slowed {
            step * 0.5
        } else {
            step
        };
        ctx.base.yaw = wrap_degrees(ctx.base.yaw);
        let y = f64::from(ctx.base.position[1]);
        if self.ring_index < 0 {
            self.ring = [[f64::from(ctx.base.yaw), y]; 64];
        }
        self.ring_index = (self.ring_index + 1) & 63;
        self.ring[self.ring_index as usize] = [f64::from(ctx.base.yaw), y];

        let crystals = ctx.memory.end_crystals;
        let podium = top_solid(ctx.chunk_cache, 0, 0);
        let phase = self.phase;
        self.local_update(ctx, crystals, podium, origin);
        if self.phase != phase {
            self.local_update(ctx, crystals, podium, origin);
        }
        let target = match self.phase {
            PhaseKind::Scanning | PhaseKind::Attacking | PhaseKind::Flaming => None,
            _ => self.target,
        };
        if let Some(target) = target {
            self.fly_towards(ctx, target);
        }
        self.parts(ctx);
        ctx.base.head_yaw = ctx.base.yaw;
        ctx.base.body_yaw = ctx.base.yaw;
        // shortcut: pitch kept at 0; BDS lowers it at times in flight (down to -50°), rule not measured, revisit if the
        // client shows a badly oriented dragon.
        ctx.base.pitch = 0.0;
        ctx.memory.aggro_target = self.strafe_player;
        let flags = [
            ctx.base
                .set_entity_flag(entity_flags::SITTING, self.stationary()),
            ctx.base
                .set_entity_flag(entity_flags::MOVING, ctx.base.position != origin),
        ];
        if flags.contains(&true) {
            ctx.memory.flight.push(FlightRequest::Sync {
                keys: vec![0],
                properties: false,
            });
        }
    }

    /// Fly towards `target`: bounded climb, turn capped at 50°, forward thrust, then air drag.
    fn fly_towards(&mut self, ctx: &mut ControlCtx, target: [f64; 3]) {
        let feet = ctx.base.position.map(f64::from);
        let (dx, mut dy, dz) = (
            target[0] - feet[0],
            target[1] - feet[1],
            target[2] - feet[2],
        );
        let d2 = dx * dx + dy * dy + dz * dz;
        let max_rise = self.max_rise();
        let horizontal = dx.hypot(dz);
        if horizontal > 0.0 {
            dy = (dy / horizontal).clamp(-max_rise, max_rise);
        }
        self.velocity[1] += dy * 0.10000000149011612;
        ctx.base.yaw = wrap_degrees(ctx.base.yaw);
        let turn = f64::from(wrap_degrees(
            (180.0 - dx.atan2(dz).to_degrees() - f64::from(ctx.base.yaw)) as f32,
        ))
        .clamp(-50.0, 50.0);
        let to = normalize([dx, target[1] - feet[1], dz]);
        let yaw = f64::from(ctx.base.yaw).to_radians();
        let heading = normalize([
            f64::from((yaw as f32).sin()),
            self.velocity[1],
            f64::from(-(yaw as f32).cos()),
        ]);
        let align = ((dot(heading, to) as f32 + 0.5) / 1.5).max(0.0);
        self.yaw_velocity *= 0.8;
        self.yaw_velocity =
            (f64::from(self.yaw_velocity) + turn * f64::from(self.yaw_factor())) as f32;
        ctx.base.yaw += self.yaw_velocity * 0.1;
        let near = (2.0 / (d2 + 1.0)) as f32;
        let thrust = f64::from(0.06 * (align * near + (1.0 - near)));
        // `moveRelative(0, 0, -1, thrust)`: towards the dragon's front, opposite to its yaw.
        let yaw = f64::from(ctx.base.yaw).to_radians();
        self.velocity[0] += thrust * f64::from((yaw as f32).sin());
        self.velocity[2] -= thrust * f64::from((yaw as f32).cos());
        let factor = if self.slowed { 0.8 } else { 1.0 };
        for axis in 0..3 {
            ctx.base.position[axis] += (self.velocity[axis] * factor) as f32;
        }
        let moving = normalize(self.velocity);
        let keep = 0.8 + 0.15 * ((dot(moving, heading) as f32 + 1.0) / 2.0);
        self.velocity[0] *= f64::from(keep);
        self.velocity[2] *= f64::from(keep);
        self.velocity[1] *= 0.9100000262260437;
        ctx.base.velocity = self.velocity.map(|v| v as f32);
    }

    /// Body parts: wings that push, head and neck that hit, blocks broken by the head, the neck and the body.
    fn parts(&mut self, ctx: &mut ControlCtx) {
        let feet = ctx.base.position.map(f64::from);
        let pitch = ((self.offsets(5)[1] - self.offsets(10)[1]) * 10.0) as f32;
        let pitch = pitch.to_radians();
        let (f13, f14) = (pitch.cos() as f64, pitch.sin() as f64);
        let yaw = ctx.base.yaw.to_radians();
        let (f16, f17) = (yaw.sin() as f64, yaw.cos() as f64);
        let body = Part::at(
            [feet[0] + f16 * 0.5, feet[1], feet[2] - f17 * 0.5],
            5.0,
            3.0,
        );
        let wings = [
            Part::at(
                [feet[0] + f17 * 4.5, feet[1] + 2.0, feet[2] + f16 * 4.5],
                4.0,
                2.0,
            ),
            Part::at(
                [feet[0] - f17 * 4.5, feet[1] + 2.0, feet[2] - f16 * 4.5],
                4.0,
                3.0,
            ),
        ];
        // shortcut: wings hit without Java's push (4 / d² outwards, 0.2 upwards) and without waiting for the end of the
        // dragon's invulnerability; revisit with a harness where the dragon flies through the player.
        for player in ctx.players.iter().filter(|p| p.is_attackable()) {
            let at = player.position.map(f64::from);
            let buffeted = wings
                .iter()
                .any(|w| w.grow(4.0, 2.0, 4.0).offset(-2.0).touches(at));
            if buffeted && !self.stationary() {
                ctx.memory.flight.push(FlightRequest::Strike {
                    target: player.runtime_id,
                    damage: 5.0,
                });
            }
            let bitten = [self.head, self.neck]
                .iter()
                .flatten()
                .any(|p| p.grow(1.0, 1.0, 1.0).touches(at));
            if bitten {
                ctx.memory.flight.push(FlightRequest::Strike {
                    target: player.runtime_id,
                    damage: 10.0,
                });
            }
        }
        let turn = yaw - self.yaw_velocity * 0.01;
        let (f18, f19) = (turn.sin() as f64, turn.cos() as f64);
        let lift = if self.stationary() {
            -1.0
        } else {
            self.offsets(5)[1] - self.offsets(0)[1]
        };
        let head = Part::at(
            [
                feet[0] + f18 * 6.5 * f13,
                feet[1] + lift + f14 * 6.5,
                feet[2] - f19 * 6.5 * f13,
            ],
            1.0,
            1.0,
        );
        let neck = Part::at(
            [
                feet[0] + f18 * 5.5 * f13,
                feet[1] + lift + f14 * 5.5,
                feet[2] - f19 * 5.5 * f13,
            ],
            3.0,
            3.0,
        );
        self.head = Some(head);
        self.neck = Some(neck);
        let griefing = ctx.memory.mob_griefing;
        let mut slowed = false;
        let mut broken = Vec::new();
        for part in [head, neck, body] {
            slowed |= destroy_blocks(ctx, part, griefing, &mut broken);
        }
        self.slowed = slowed;
    }
}

/// `destroyBlocksInAABB`: breaks the blocks of the box that the dragon can break; true if a block held it back.
/// `broken_before`: blocks already broken this tick by another body part, air by then in Java.
// shortcut: blocks that resist the dragon taken from Java (`dragon_immune` tag) plus invisible bedrock; BDS
// compares 19 of them (unnamed in the binary), to measure with a harness where the dragon lands on each.
fn destroy_blocks(
    ctx: &mut ControlCtx,
    part: Part,
    griefing: bool,
    broken_before: &mut Vec<[i32; 3]>,
) -> bool {
    let min = part.min.map(|v| v.floor() as i32);
    let max = part.max.map(|v| v.floor() as i32);
    let mut held = false;
    let mut broken = Vec::new();
    for x in min[0]..=max[0] {
        for y in min[1]..=max[1] {
            for z in min[2]..=max[2] {
                if !ctx.chunk_cache.readable(x, z) || broken_before.contains(&[x, y, z]) {
                    continue;
                }
                let block = ctx.chunk_cache.get_block(x, y, z);
                let name = crate::player::blocks::state_name(block).unwrap_or("minecraft:air");
                if name == "minecraft:air"
                    || name == "minecraft:fire"
                    || name == "minecraft:soul_fire"
                {
                    continue;
                }
                if !griefing || resists_dragon(name) {
                    held = true;
                } else {
                    broken.push([x, y, z]);
                }
            }
        }
    }
    if !broken.is_empty() {
        let mut rng = rand::thread_rng();
        let at = [0, 1, 2]
            .map(|i| (part.min[i] + rng.gen::<f64>() * (part.max[i] - part.min[i])) as f32);
        broken_before.extend_from_slice(&broken);
        ctx.memory
            .flight
            .push(FlightRequest::DragonBreak { blocks: broken, at });
    }
    held
}

fn resists_dragon(name: &str) -> bool {
    matches!(
        name,
        "minecraft:barrier"
            | "minecraft:bedrock"
            | "minecraft:invisible_bedrock"
            | "minecraft:end_portal"
            | "minecraft:end_portal_frame"
            | "minecraft:end_gateway"
            | "minecraft:command_block"
            | "minecraft:repeating_command_block"
            | "minecraft:chain_command_block"
            | "minecraft:structure_block"
            | "minecraft:jigsaw"
            | "minecraft:moving_block"
            | "minecraft:obsidian"
            | "minecraft:crying_obsidian"
            | "minecraft:end_stone"
            | "minecraft:iron_bars"
            | "minecraft:respawn_anchor"
            | "minecraft:reinforced_deepslate"
    )
}

impl Controller for DragonFlight {
    fn control(&mut self, ctx: &mut ControlCtx) {
        self.tick(ctx);
    }
}

/// Node `i`: three circles (radii 60, 40 and 20), at least 10 blocks above sea level and 5 (15 on the middle
/// circle) above the ground, 128 at most (a BDS bound, absent from Java).
fn node(cache: &mut ChunkCache, i: usize) -> [i32; 3] {
    let (radius, angle, above) = if i < 12 {
        (60.0, 0.2617994 * i as f32, 5)
    } else if i < 20 {
        (40.0, std::f32::consts::FRAC_PI_8 * (i - 12) as f32, 15)
    } else {
        (20.0, std::f32::consts::FRAC_PI_4 * (i - 20) as f32, 5)
    };
    let a = 2.0 * (-std::f32::consts::PI + angle);
    let (x, z) = ((radius * a.cos()) as i32, (radius * a.sin()) as i32);
    let y = (SEA_LEVEL + 10)
        .max(top_solid(cache, x, z)[1] + above)
        .min(128);
    [x, y, z]
}

/// `getTopSolidOrLiquidBlock`: the cell above the highest block that blocks movement.
fn top_solid(cache: &mut ChunkCache, x: i32, z: i32) -> [i32; 3] {
    let (min_y, _) = cache.y_bounds();
    if !cache.readable(x, z) {
        return [x, min_y, z];
    }
    let mut y = cache.highest_loaded_y(x, z);
    while y >= min_y {
        if !crate::projectile::ray::collision_boxes(cache.get_block(x, y, z)).is_empty() {
            return [x, y + 1, z];
        }
        y -= 1;
    }
    [x, min_y, z]
}

/// Nearest attackable player to `at`, within `range` horizontally (`getNearestAttackablePlayer`; Java compares the
/// height difference with the square of its bound, which leaves nobody out in the End).
fn nearest_player(players: &[PlayerSnapshot], at: [f64; 3], range: f64) -> Option<PlayerSnapshot> {
    players
        .iter()
        .filter(|p| p.is_attackable())
        .map(|p| {
            let pos = p.position.map(f64::from);
            (p, (pos[0] - at[0]).powi(2) + (pos[2] - at[2]).powi(2))
        })
        .filter(|(_, d)| *d < range * range)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(p, _)| *p)
}

fn distance_sq(a: [i32; 3], b: [i32; 3]) -> f32 {
    (0..3).map(|i| ((a[i] - b[i]) as f32).powi(2)).sum()
}

fn distance_sq_f(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum()
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize(v: [f64; 3]) -> [f64; 3] {
    let l = dot(v, v).sqrt();
    if l < 1.0E-4 {
        [0.0; 3]
    } else {
        v.map(|c| c / l)
    }
}

fn wrap_degrees(angle: f32) -> f32 {
    let a = angle % 360.0;
    let a = if a >= 180.0 { a - 360.0 } else { a };
    if a < -180.0 {
        a + 360.0
    } else {
        a
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warning_plays_at_the_head_attach_point_of_bds() {
        // Perched dragon of `dragon/flammes` on BDS 1.26.70.3: feet (-0.026, 63.878, -0.900), facing +z (yaw about
        // 179.2°), `mob.warning` at (0.053, 64.878, 4.787).
        let feet = [-0.025_939, 63.877_82, -0.899_655];
        let at = head_sound_position(feet, 179.21);
        for (got, want) in at.iter().zip([0.052_549, 64.877_78, 4.787_303]) {
            assert!((got - want).abs() < 0.002, "{at:?}");
        }
    }

    fn flat_nodes() -> DragonFlight {
        let mut d = DragonFlight::new();
        d.nodes = (0..24)
            .map(|i| {
                let (radius, angle) = if i < 12 {
                    (60.0, 0.2617994 * i as f32)
                } else if i < 20 {
                    (40.0, std::f32::consts::FRAC_PI_8 * (i - 12) as f32)
                } else {
                    (20.0, std::f32::consts::FRAC_PI_4 * (i - 20) as f32)
                };
                let a = 2.0 * (-std::f32::consts::PI + angle);
                [(radius * a.cos()) as i32, 73, (radius * a.sin()) as i32]
            })
            .collect();
        d
    }

    #[test]
    fn neighbours_are_symmetric() {
        for (a, mask) in NEIGHBORS.iter().enumerate() {
            for (b, other) in NEIGHBORS.iter().enumerate() {
                if mask & (1 << b) != 0 {
                    assert!(other & (1 << a) != 0, "{a} -> {b}");
                }
            }
        }
    }

    #[test]
    fn inner_rings_without_crystals() {
        let d = flat_nodes();
        // Without crystals, the nearest node is taken from the two inner circles.
        assert!(d.nearest_node([60.0, 73.0, 0.0], Some(0)) >= 12);
        assert_eq!(d.nearest_node([60.0, 73.0, 0.0], Some(10)), 0);
        assert_eq!(DragonFlight::ring_end(13, Some(0)), 13);
        assert_eq!(DragonFlight::ring_end(11, Some(0)), 19);
        assert_eq!(DragonFlight::ring_end(-1, Some(3)), 11);
    }

    #[test]
    fn path_follows_neighbours() {
        let d = flat_nodes();
        let path = d.find_path(0, 6, None, Some(10)).expect("path");
        assert_eq!(path.points.first(), Some(&d.nodes[0]));
        assert_eq!(path.points.last(), Some(&d.nodes[6]));
        let index = |p: &[i32; 3]| d.nodes.iter().position(|n| n == p).unwrap();
        for pair in path.points.windows(2) {
            let (a, b) = (index(&pair[0]), index(&pair[1]));
            assert!(NEIGHBORS[a] & (1 << b) != 0, "{a} -> {b}");
        }
        let extra = d
            .find_path(12, 16, Some([0, 64, 0]), Some(0))
            .expect("path");
        assert_eq!(extra.points.last(), Some(&[0, 64, 0]));
    }

    #[test]
    fn descent_matches_the_double_move() {
        // `dragon/vol`: from (0, 128, 0) towards a far target below, the height drops by 0.06, 0.169, 0.269 then
        // 0.359 blocks over the first four ticks.
        let mut d = DragonFlight::new();
        let mut base = crate::entity::EntityBase::new(
            "minecraft:ender_dragon",
            "minecraft:ender_dragon",
            "Ender Dragon",
            [0.0, 128.0, 0.0],
            Vec::new(),
            Vec::new(),
        );
        let mut steps = Vec::new();
        for _ in 0..4 {
            let before = base.position[1];
            d.common_move(&mut base);
            let mut memory = super::super::memory::Memory::default();
            let feet = base.position.map(f64::from);
            let target = [feet[0], feet[1] - 1000.0, feet[2] - 300.0];
            let mut cache = ChunkCache::with_shared_storage(None, 0, "flat", 2);
            let mut ctx = ControlCtx {
                base: &mut base,
                kind: crate::mob_entities::MobKind::EnderDragon,
                memory: &mut memory,
                players: &[],
                chunk_cache: &mut cache,
            };
            d.fly_towards(&mut ctx, target);
            steps.push(before - base.position[1]);
        }
        for (got, want) in steps.iter().zip([0.06, 0.169, 0.269, 0.359]) {
            assert!((got - want).abs() < 0.002, "{steps:?}");
        }
    }

    #[test]
    fn cruise_speed_matches_bds() {
        // `dragon/vol`: in a straight line, the dragon covers 0.86 blocks per tick.
        let mut d = DragonFlight::new();
        let mut base = crate::entity::EntityBase::new(
            "minecraft:ender_dragon",
            "minecraft:ender_dragon",
            "Ender Dragon",
            [0.0, 100.0, 0.0],
            Vec::new(),
            Vec::new(),
        );
        let mut cache = ChunkCache::with_shared_storage(None, 0, "flat", 2);
        let mut step = 0.0;
        for _ in 0..200 {
            let before = base.position;
            d.common_move(&mut base);
            let mut memory = super::super::memory::Memory::default();
            let mut ctx = ControlCtx {
                base: &mut base,
                kind: crate::mob_entities::MobKind::EnderDragon,
                memory: &mut memory,
                players: &[],
                chunk_cache: &mut cache,
            };
            d.fly_towards(&mut ctx, [0.0, 100.0, -100_000.0]);
            step = (base.position[0] - before[0]).hypot(base.position[2] - before[2]);
        }
        assert!((step - 0.86).abs() < 0.01, "{step}");
    }
}

//! Perroquet relevé sur BDS 1.26.70.3 (`parrot.json` de bedrock-samples, scénarios `parrot-wander`,
//! `parrot-wander3` et `ptame` de 18-MOB-AI) : chute freinée par les ailes, repos au sol, vols courts de
//! `random_fly` ; apprivoisé, il suit son propriétaire et se pose sur son épaule.
//!
//! Comme pour l'abeille, le contrôleur déplace lui-même la boîte avec les collisions ; il renvoie ses drapeaux par
//! [`Memory::flight`](super::memory::Memory::flight) (`FlightRequest::Sync`).

use mc_rs_proto::packets::player::entity_flags;
use rand::Rng;

use super::bee::{ground_below, move_box, FlightRequest};
use super::{BehaviorGroup, ControlCtx, Controller};

/// Chute, relevée tick par tick (0,0784, 0,0932, 0,1018… jusqu'à 0,1142 bloc) : gravité et traînée des mobs, puis
/// les ailes gardent 0,6 de la vitesse quand le perroquet tombait déjà au tick précédent.
const GRAVITY: f64 = 0.08;
const VERTICAL_DRAG: f64 = 0.98;
const FLAP: f64 = 0.6;
/// Traînée horizontale en l'air, et au sol (0,91 × 0,6 de l'herbe) : relevé 0,040, 0,037, 0,020, 0,011 après
/// l'atterrissage.
const AIR_DRAG: f64 = 0.91;
const GROUND_DRAG: f64 = 0.546;

/// Décollage : la vitesse verticale monte de 0,02 bloc par tick à partir de 0,04 jusqu'à un bloc au-dessus du sol
/// (relevé 0,04 à 0,18, puis 0,065 et 0,036).
const TAKEOFF_START: f64 = 0.04;
const TAKEOFF_STEP: f64 = 0.02;
const TAKEOFF_HEIGHT: f64 = 1.0;
const TAKEOFF_EASE: f64 = 0.55;
/// Croisière : le pas horizontal garde 0,91 du précédent et gagne 0,0185 bloc vers le point visé (0,205 bloc par
/// tick au plus, relevé 0,2051 et 0,2196) ; le vertical garde 0,91 et gagne 0,011 fois l'écart à l'altitude visée,
/// 2,1 blocs au-dessus du sol (ajusté sur les neuf premiers ticks des deux vols, à 0,002 bloc près).
const CRUISE_ACCEL: f64 = 0.0185;
const CLIMB_GAIN: f64 = 0.011;
const CRUISE_HEIGHT: f64 = 2.1;
/// Changement de point en vol : le pas horizontal tombe au quart (0,1685 → 0,0453 relevé).
const LEG_BRAKE: f64 = 0.27;
/// Point atteint.
const LEG_REACHED: f64 = 1.0;
/// Deux étapes par vol dans les deux relevés, de 1,9 à 8,5 blocs (`random_fly` : `xz_dist` 15, `y_dist` 1).
const LEGS: u32 = 2;
const LEG_RANGE: [f64; 2] = [2.0, 9.0];

/// Tirage de `random_fly`, relevé sur BDS 1.26.70.3 (`volants_parrot_cycles` et `volants_parrot_range` : 96
/// perroquets posés au sol à l'apparition, 150 décollages, `flyers_report.py hazard`) : la chance de décoller dépend
/// du temps passé au sol. Après l'apparition, 0,38 décollage par seconde pendant 5 s, puis 0,18 ; après un
/// atterrissage, 0,19 par seconde pendant 3 s, puis 0,05. Au bout de 12 s au sol, le perroquet ne s'envole plus (un
/// seul décollage en 263 s de perroquets au sol au-delà, aucun en 20 min de `volants_parrot_flights`). Chances par
/// tick : 1 sur 53, 1 sur 110, 1 sur 105, 1 sur 400.
const FIRST_FLIGHT_CHANCE: u32 = 53;
const FIRST_EARLY_TICKS: u32 = 100;
const FIRST_LATE_CHANCE: u32 = 110;
const LANDED_FLIGHT_CHANCE: u32 = 105;
const LANDED_EARLY_TICKS: u32 = 60;
const LATE_FLIGHT_CHANCE: u32 = 400;
const GROUNDED_TICKS: u32 = 240;

/// Pas d'un tick sous lequel MOVING tombe (comme l'abeille).
const MOVING_STEP: f64 = 0.02;

/// Tamed (`parrot_tame`): `follow_owner` starts beyond 5 blocks from the owner's eyes; `find_mount` waits 100 ticks
/// after taming, then mounts the shoulder within 2 blocks. On BDS 1.26.70.3 (suite `perroquet-suivi`, nine flights
/// toward an owner 6 to 19 blocks away) the follow flight ends under 5 blocks in five runs (3.4 to 4.9 blocks
/// horizontally) and the parrot lands; the other four came within 0.5 to 2.3 blocks.
const FOLLOW_START: f64 = 5.0;
/// Beyond 12 blocks between its feet and the owner's, `follow_owner` teleports the parrot beside the owner (BDS
/// 1.26.70.3, `perroquet-suivi`: owner 19 blocks away, parrot moved on the next tick to a block 2 or 3 blocks from
/// the owner; 12 blocks exactly, no teleport). The spot is drawn as in Java's `FollowOwnerGoal`: up to 10 tries at
/// -3 to 3 blocks on x and z and -1 to 1 on y, at least 2 blocks away on x or z, on a solid block.
const TELEPORT_DISTANCE: f64 = 12.0;
const TELEPORT_TRIES: u32 = 10;
/// Flight toward the owner, fitted on six BDS 1.26.70.3 flights (`perroquet-suivi`, 18 December): the parrot goes
/// from node to node of a path, block centres, climbing one block per node up to 3 blocks above the ground, 4 when
/// the owner is 10 blocks or more away (owner 6, 8 and 9 blocks away: 3 blocks in six flights; 10 and 12 blocks: 4 in
/// four flights). The first climbing node lies 1 to 3 blocks ahead, the next ones 1 or 2 further; the last node is
/// the owner's block, at the height reached (BDS landed on it in four flights of eight, the others ending one or two
/// blocks short). A node is reached within 0.5 block horizontally (its block) and 0.165 block vertically: BDS passes 0.17
/// block under a node without stopping, and stops 0.16 block under one.
// shortcut: the nodes follow the measured layout instead of BDS's fly pathfinder, so a wall on the way is not
// avoided; port `navigation.fly` with a harness that puts a wall between the parrot and its owner.
const PATH_LEVEL: f64 = 3.0;
const FAR_OWNER: f64 = 10.0;
const FIRST_NODE: [u32; 2] = [1, 3];
const NEXT_NODE: [u32; 2] = [1, 2];
const NODE_REACH: f64 = 0.5;
const NODE_HEIGHT: f64 = 0.165;
/// A node not reached after 5 s is skipped (the parrot is stuck).
const NODE_TIMEOUT: u32 = 100;
const MOUNT_DELAY: u32 = 100;
/// `mount_distance`, from the owner's feet: BDS mounts the parrot on the tick after it lands 1 to 1.2 blocks from
/// the owner, and not in flight 1.9 blocks from the owner's eyes and 3 blocks from the feet (`perroquet-suivi`).
const MOUNT_DISTANCE: f64 = 2.0;
/// Landed out of mount reach, the parrot stays on the ground 6.7 to 10.4 s (seven runs of `perroquet-suivi`, 8.8 s on
/// average) before `find_mount` flies it to the owner, within `within_radius` 16.
// shortcut: the wait is drawn uniformly over the measured range; take its law from twenty more BDS waits.
const MOUNT_WAIT_TICKS: [u32; 2] = [134, 208];
const MOUNT_RADIUS: f64 = 16.0;
/// Yeux du joueur au-dessus de ses pieds : sur l'épaule, BDS envoie le perroquet à la position réseau du joueur.
const PLAYER_EYE: f64 = 1.62;

enum State {
    /// Au sol ou en chute libre, ailes battantes.
    Perched,
    /// Montée d'un bloc vers `top`.
    TakeOff { top: f64 },
    /// Étape de vol vers `target` ; `legs` étapes restent après celle-ci.
    Cruise { target: [f64; 3], legs: u32 },
}

struct Parrot {
    started: bool,
    state: State,
    velocity: [f64; 3],
    falling: bool,
    /// Ticks depuis l'apprivoisement (délai de `find_mount`).
    tamed_ticks: u32,
    /// Flight toward the owner in progress (`follow_owner`, or `find_mount` when `seeking_mount`).
    following: bool,
    seeking_mount: bool,
    /// Ticks left on the ground before `find_mount` flies to the owner.
    mount_wait: Option<u32>,
    /// Ticks passés au sol depuis l'apparition ou le dernier atterrissage, et si un vol a déjà eu lieu.
    grounded_ticks: u32,
    has_flown: bool,
    /// Sur une épaule au tick précédent.
    riding: bool,
    /// Nodes left on the path to the owner, the next one first, and the owner's block when it was drawn.
    path: Vec<[f64; 3]>,
    path_owner: Option<[i32; 3]>,
    /// Ticks spent flying toward the current node.
    node_ticks: u32,
}

pub(super) fn behavior_group() -> BehaviorGroup {
    BehaviorGroup::new(
        vec![],
        vec![],
        vec![],
        vec![Box::new(Parrot {
            started: false,
            state: State::Perched,
            velocity: [0.0; 3],
            falling: false,
            tamed_ticks: 0,
            following: false,
            seeking_mount: false,
            mount_wait: None,
            grounded_ticks: 0,
            has_flown: false,
            riding: false,
            path: Vec::new(),
            path_owner: None,
            node_ticks: 0,
        })],
        false,
    )
}

impl Controller for Parrot {
    fn control(&mut self, ctx: &mut ControlCtx) {
        let flags = [
            entity_flags::MOVING,
            entity_flags::HAS_GRAVITY,
            entity_flags::BREATHING,
        ];
        let flags_before = flags.map(|bit| ctx.base.has_entity_flag(bit));
        if !std::mem::replace(&mut self.started, true) {
            ctx.base.set_entity_flag(entity_flags::BREATHING, true);
        }
        ctx.memory.panic = None;
        let position = ctx.base.position.map(f64::from);
        let mut rng = rand::thread_rng();

        let tamed = ctx.base.has_entity_flag(entity_flags::TAMED);
        let owner = tamed.then(|| owner_runtime(ctx)).flatten();
        if let Some(player) = ctx.memory.shoulder {
            if self.ride(ctx, player) {
                self.riding = true;
                self.sync(ctx, flags, flags_before);
                return;
            }
        }
        if std::mem::take(&mut self.riding) {
            // Off the shoulder: `find_mount` restarts its 100-tick delay (`volants_shoulder3`: back on the shoulder
            // 7.0 s after the player's fall, the player standing still).
            self.tamed_ticks = 0;
        }
        let sitting = ctx.base.has_entity_flag(entity_flags::SITTING);
        if tamed {
            self.tamed_ticks = self.tamed_ticks.saturating_add(1);
        }
        let mut owner_distance = None;
        if let (Some((runtime_id, feet)), false) = (owner, sitting) {
            if distance(position, feet) > TELEPORT_DISTANCE {
                if let Some(spot) = teleport_spot(ctx.chunk_cache, feet, &mut rng) {
                    ctx.base.position = spot.map(|v| v as f32);
                    ctx.base.velocity = [0.0; 3];
                    self.velocity = [0.0; 3];
                    self.state = State::Perched;
                    self.following = false;
                    self.mount_wait = None;
                    self.path.clear();
                    ctx.memory.flight.push(FlightRequest::Teleport);
                    self.sync(ctx, flags, flags_before);
                    return;
                }
            }
            let eye = [feet[0], feet[1] + PLAYER_EYE, feet[2]];
            let feet_distance = distance(position, feet);
            let distance = distance(position, eye);
            owner_distance = Some(distance);
            if self.tamed_ticks >= MOUNT_DELAY && feet_distance < MOUNT_DISTANCE {
                ctx.memory
                    .flight
                    .push(FlightRequest::Mount { player: runtime_id });
            }
            let grounded = matches!(self.state, State::Perched) && ctx.base.on_ground;
            let mut take_off = false;
            if !self.following && distance > FOLLOW_START {
                self.seeking_mount = false;
                take_off = true;
            } else if !self.following
                && grounded
                && feet_distance >= MOUNT_DISTANCE
                && distance <= MOUNT_RADIUS
            {
                let left = self.mount_wait.get_or_insert_with(|| {
                    rng.gen_range(MOUNT_WAIT_TICKS[0]..=MOUNT_WAIT_TICKS[1])
                });
                *left -= 1;
                if *left == 0 {
                    self.seeking_mount = true;
                    take_off = true;
                }
            }
            if take_off {
                self.following = true;
                self.mount_wait = None;
                if matches!(self.state, State::Perched) {
                    self.state = State::TakeOff {
                        top: position[1] + TAKEOFF_HEIGHT,
                    };
                    self.velocity = [0.0, TAKEOFF_START - TAKEOFF_STEP, 0.0];
                }
            }
        } else {
            self.following = false;
            self.mount_wait = None;
        }
        let owner_feet = owner.filter(|_| self.following).map(|(_, feet)| feet);
        if let (State::Cruise { target, legs }, Some(feet)) = (&mut self.state, owner_feet) {
            // The owner moved to another block: a new path from here.
            if self.path_owner != Some(block_of(feet)) {
                self.path = follow_path(ctx.chunk_cache, position, feet, &mut rng);
                self.path_owner = Some(block_of(feet));
                self.node_ticks = 0;
            }
            if let Some(&node) = self.path.first() {
                *target = node;
            }
            *legs = 0;
        }

        match &mut self.state {
            State::Perched => {
                let on_ground = ctx.base.on_ground;
                if on_ground {
                    self.grounded_ticks = self.grounded_ticks.saturating_add(1);
                }
                // Tamed, it loses `random_fly` (group `parrot_wild`).
                if !tamed && on_ground && self.takes_off(&mut rng) {
                    self.has_flown = true;
                    self.grounded_ticks = 0;
                    self.state = State::TakeOff {
                        top: position[1] + TAKEOFF_HEIGHT,
                    };
                    self.velocity = [0.0, TAKEOFF_START - TAKEOFF_STEP, 0.0];
                } else {
                    let previous = self.velocity[1];
                    let mut vy = (previous - GRAVITY) * VERTICAL_DRAG;
                    if self.falling && previous < 0.0 {
                        vy *= FLAP;
                    }
                    let drag = if on_ground { GROUND_DRAG } else { AIR_DRAG };
                    self.velocity = [self.velocity[0] * drag, vy, self.velocity[2] * drag];
                }
            }
            State::TakeOff { top } => {
                let left = *top - position[1];
                let vy = (self.velocity[1] + TAKEOFF_STEP).min(left * TAKEOFF_EASE);
                if left < 0.05 {
                    let target = match owner_feet {
                        Some(feet) => {
                            self.path = follow_path(ctx.chunk_cache, position, feet, &mut rng);
                            self.path_owner = Some(block_of(feet));
                            self.node_ticks = 0;
                            self.path.first().copied().unwrap_or(feet)
                        }
                        None => leg_target(ctx, position, &mut rng),
                    };
                    self.state = State::Cruise {
                        target,
                        legs: LEGS - 1,
                    };
                }
                self.velocity = [0.0, vy, 0.0];
            }
            State::Cruise { target, legs } => {
                let [dx, dz] = [target[0] - position[0], target[2] - position[2]];
                let distance = dx.hypot(dz);
                if self.following {
                    self.node_ticks += 1;
                    let at_node = (dx.abs() < NODE_REACH
                        && dz.abs() < NODE_REACH
                        && (target[1] - position[1]).abs() < NODE_HEIGHT)
                        || self.node_ticks > NODE_TIMEOUT;
                    let close =
                        !self.seeking_mount && owner_distance.is_some_and(|d| d < FOLLOW_START);
                    if at_node && !close {
                        self.path.remove(0);
                        self.node_ticks = 0;
                    }
                    if close || (at_node && self.path.is_empty()) {
                        self.following = false;
                        self.path.clear();
                        self.path_owner = None;
                        self.state = State::Perched;
                    } else if at_node {
                        *target = self.path[0];
                        self.velocity = self.velocity.map(|v| v * LEG_BRAKE);
                    } else {
                        self.velocity[0] =
                            self.velocity[0] * AIR_DRAG + CRUISE_ACCEL * dx / distance.max(1e-6);
                        self.velocity[2] =
                            self.velocity[2] * AIR_DRAG + CRUISE_ACCEL * dz / distance.max(1e-6);
                        self.velocity[1] =
                            self.velocity[1] * AIR_DRAG + CLIMB_GAIN * (target[1] - position[1]);
                    }
                } else if distance < LEG_REACHED {
                    if *legs == 0 {
                        self.following = false;
                        self.state = State::Perched;
                    } else {
                        *legs -= 1;
                        *target = leg_target(ctx, position, &mut rng);
                        self.velocity[0] *= LEG_BRAKE;
                        self.velocity[2] *= LEG_BRAKE;
                    }
                } else {
                    self.velocity[0] = self.velocity[0] * AIR_DRAG + CRUISE_ACCEL * dx / distance;
                    self.velocity[2] = self.velocity[2] * AIR_DRAG + CRUISE_ACCEL * dz / distance;
                    self.velocity[1] =
                        self.velocity[1] * AIR_DRAG + CLIMB_GAIN * (target[1] - position[1]);
                }
            }
        }

        let flying = !matches!(self.state, State::Perched);
        ctx.base.set_entity_flag(entity_flags::HAS_GRAVITY, !flying);
        let step = self.velocity;
        let moved = move_box(ctx.chunk_cache, ctx.base, ctx.kind, step);
        // Collisions: speed cancelled on the blocked axis (`move_box` did it on the entity's velocity).
        self.velocity = ctx.base.velocity.map(f64::from);
        self.falling = !flying && !ctx.base.on_ground && self.velocity[1] < 0.0;
        ctx.base
            .set_entity_flag(entity_flags::MOVING, moved > MOVING_STEP);
        self.sync(ctx, flags, flags_before);
    }
}

impl Parrot {
    /// Tirage de `random_fly` du tick, selon le temps passé au sol.
    fn takes_off(&self, rng: &mut impl Rng) -> bool {
        let chance = match (self.has_flown, self.grounded_ticks) {
            (_, t) if t > GROUNDED_TICKS => return false,
            (false, t) if t <= FIRST_EARLY_TICKS => FIRST_FLIGHT_CHANCE,
            (false, _) => FIRST_LATE_CHANCE,
            (true, t) if t <= LANDED_EARLY_TICKS => LANDED_FLIGHT_CHANCE,
            (true, _) => LATE_FLIGHT_CHANCE,
        };
        rng.gen_range(0..chance) == 0
    }

    /// Sur l'épaule de `player` : le perroquet suit sa position réseau. `false` s'il en descend (joueur parti ou
    /// mort).
    fn ride(&mut self, ctx: &mut ControlCtx, player: u64) -> bool {
        let Some(feet) = ctx
            .players
            .iter()
            .find(|p| p.runtime_id == player && p.alive)
            .map(|p| p.position)
        else {
            ctx.memory.shoulder = None;
            ctx.memory.flight.push(FlightRequest::Dismount { player });
            self.state = State::Perched;
            self.following = false;
            return false;
        };
        ctx.base.position = [feet[0], feet[1] + PLAYER_EYE as f32, feet[2]];
        ctx.base.velocity = [0.0; 3];
        self.velocity = [0.0; 3];
        self.following = false;
        self.state = State::Perched;
        ctx.base.set_entity_flag(entity_flags::MOVING, false);
        true
    }

    fn sync(&self, ctx: &mut ControlCtx, flags: [i64; 3], before: [bool; 3]) {
        if flags.map(|bit| ctx.base.has_entity_flag(bit)) != before {
            ctx.memory.flight.push(FlightRequest::Sync {
                keys: vec![0],
                properties: false,
            });
        }
    }
}

/// Propriétaire (clé 5) parmi les joueurs de la dimension : identifiant d'exécution et pieds.
fn owner_runtime(ctx: &ControlCtx) -> Option<(u64, [f64; 3])> {
    let owner = ctx
        .base
        .metadata
        .iter()
        .find_map(|(key, _, value)| match value {
            mc_rs_proto::packets::player::MetadataValue::Long(id) if *key == OWNER_KEY => Some(*id),
            _ => None,
        })?;
    ctx.players
        .iter()
        .find(|p| p.alive && crate::player_registry::unique_id_of(p.runtime_id) == owner)
        .map(|p| (p.runtime_id, p.position.map(f64::from)))
}

fn block_of(feet: [f64; 3]) -> [i32; 3] {
    feet.map(|v| v.floor() as i32)
}

/// `follow_owner` teleport: a free spot on a solid block near the owner's feet, or `None` after 10 tries.
fn teleport_spot(
    cache: &mut crate::world::chunk_cache::ChunkCache,
    feet: [f64; 3],
    rng: &mut impl Rng,
) -> Option<[f64; 3]> {
    let [ox, oy, oz] = block_of(feet);
    let solid = |cache: &mut crate::world::chunk_cache::ChunkCache, x: i32, y: i32, z: i32| {
        crate::mob_entities::is_supporting_block(cache.get_block(x, y, z))
    };
    (0..TELEPORT_TRIES).find_map(|_| {
        let [dx, dy, dz]: [i32; 3] = [
            rng.gen_range(-3..=3),
            rng.gen_range(-1..=1),
            rng.gen_range(-3..=3),
        ];
        if dx.abs() < 2 && dz.abs() < 2 {
            return None;
        }
        let [x, y, z] = [ox + dx, oy + dy, oz + dz];
        (solid(cache, x, y - 1, z) && !solid(cache, x, y, z) && !solid(cache, x, y + 1, z))
            .then(|| [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5])
    })
}

/// Path toward the owner's feet from `start` (see [`PATH_LEVEL`]): climbing nodes, then the owner's block at the
/// height reached.
fn follow_path(
    cache: &crate::world::chunk_cache::ChunkCache,
    start: [f64; 3],
    owner: [f64; 3],
    rng: &mut impl Rng,
) -> Vec<[f64; 3]> {
    let ground = ground_below(cache, start[0], start[1], start[2]).unwrap_or(start[1] - 1.0);
    let [dx, dz] = [owner[0] - start[0], owner[2] - start[2]];
    let total = dx.hypot(dz);
    let climb = PATH_LEVEL + if total >= FAR_OWNER { 1.0 } else { 0.0 };
    let level = (ground.max(owner[1]) + climb).round();
    if total < 1e-6 {
        return Vec::new();
    }
    let end = total;
    let node = |along: f64, y: f64| {
        [
            (start[0] + dx / total * along).floor() + 0.5,
            y,
            (start[2] + dz / total * along).floor() + 0.5,
        ]
    };
    let mut nodes = Vec::new();
    let (mut along, mut y) = (0.0, start[1].round());
    while y < level {
        let [low, high] = if nodes.is_empty() {
            FIRST_NODE
        } else {
            NEXT_NODE
        };
        along += f64::from(rng.gen_range(low..=high));
        if along >= end {
            break;
        }
        y += 1.0;
        nodes.push(node(along, y));
    }
    nodes.push(node(end, y));
    nodes
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3)
        .map(|axis| (a[axis] - b[axis]).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// Clé du propriétaire.
const OWNER_KEY: u32 = 5;

/// Point d'une étape de vol : 2 à 9 blocs dans une direction au hasard, 2,1 blocs au-dessus du sol.
fn leg_target(ctx: &ControlCtx, position: [f64; 3], rng: &mut impl Rng) -> [f64; 3] {
    let angle = rng.gen_range(0.0..std::f64::consts::TAU);
    let reach = rng.gen_range(LEG_RANGE[0]..LEG_RANGE[1]);
    let [x, z] = [
        position[0] + angle.cos() * reach,
        position[2] + angle.sin() * reach,
    ];
    let ground =
        ground_below(ctx.chunk_cache, x, position[1] + 4.0, z).unwrap_or(position[1] - 1.0);
    [x, ground + CRUISE_HEIGHT, z]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `perroquet-suivi/est-8` on BDS: nodes at x 4.5 (y -58), 5.5 (y -57), then the owner's block, 9.5 (y -57).
    #[test]
    fn path_climbs_to_three_blocks_then_reaches_the_owner() {
        let dir = std::env::temp_dir().join(format!("mc-rs-parrot-path-{}", std::process::id()));
        let cache = crate::world::chunk_cache::ChunkCache::new(&dir, 1, "flat");
        let mut rng = rand::thread_rng();
        for _ in 0..50 {
            let path = follow_path(&cache, [1.5, -59.0, 0.5], [9.5, -60.0, 0.5], &mut rng);
            assert_eq!(path.len(), 3, "{path:?}");
            assert_eq!(path[0][1], -58.0);
            assert!((2.5..=4.5).contains(&path[0][0]), "{path:?}");
            assert_eq!(path[1][1], -57.0);
            assert!(path[1][0] - path[0][0] <= 2.0, "{path:?}");
            assert_eq!(path[2], [9.5, -57.0, 0.5]);
        }
        // Owner 12 blocks away: one more block of climb.
        let path = follow_path(&cache, [1.5, -59.0, 0.5], [13.5, -60.0, 0.5], &mut rng);
        assert_eq!(path.last().map(|node| node[1]), Some(-56.0), "{path:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_flight_after_twelve_seconds_grounded() {
        let mut parrot = Parrot {
            started: true,
            state: State::Perched,
            velocity: [0.0; 3],
            falling: false,
            tamed_ticks: 0,
            following: false,
            seeking_mount: false,
            mount_wait: None,
            grounded_ticks: GROUNDED_TICKS + 1,
            has_flown: true,
            riding: false,
            path: Vec::new(),
            path_owner: None,
            node_ticks: 0,
        };
        let mut rng = rand::thread_rng();
        assert!((0..10_000).all(|_| !parrot.takes_off(&mut rng)));
        // Juste après l'apparition, environ un décollage par 53 ticks.
        parrot.grounded_ticks = 1;
        parrot.has_flown = false;
        let flights = (0..53_000).filter(|_| parrot.takes_off(&mut rng)).count();
        assert!((800..1200).contains(&flights), "{flights}");
    }

    /// Chute relevée sur BDS : 0,0784, 0,0932, 0,1018, 0,1069 puis 0,1142 bloc par tick.
    #[test]
    fn flapping_fall_matches_bds() {
        let mut vy: f64 = 0.0;
        let mut falling = false;
        let mut steps = Vec::new();
        for _ in 0..30 {
            let previous = vy;
            vy = (previous - GRAVITY) * VERTICAL_DRAG;
            if falling && previous < 0.0 {
                vy *= FLAP;
            }
            falling = vy < 0.0;
            steps.push(-vy);
        }
        for (step, expected) in steps.iter().zip([0.0784, 0.0932, 0.1018, 0.1069]) {
            assert!((step - expected).abs() < 0.0005, "{step} contre {expected}");
        }
        assert!((steps[29] - 0.1142).abs() < 0.0005);
    }

    /// Croisière : 0,205 bloc par tick au plus, comme BDS.
    #[test]
    fn cruise_speed_matches_bds() {
        let terminal = CRUISE_ACCEL / (1.0 - AIR_DRAG);
        assert!((terminal - 0.2055).abs() < 0.002);
    }
}

//! Wither : marche au sol sans cible, montée au-dessus de sa cible, crânes tirés sur elle et crânes bleus tirés au
//! hasard par les têtes latérales.
//!
//! Relevé sur BDS 1.26.70.3 (suite `wither-restes`, harnais `vol`, `vol-loin`, `sans-cible` et `sans-cible-long`) :
//!
//! - Sans cible, le wither reste au sol et s'y promène (`random_stroll`, `navigation.walk`) : à moins de 6 blocs
//!   de son point d'apparition en 70 s.
//! - Avec une cible, il monte jusqu'à 5 blocs au-dessus de ses pieds et s'y tient (4,9 à 5,5 blocs), sans
//!   s'approcher d'elle à l'horizontale (vache à 8 ou à 16 blocs). La montée suit `WitherBoss.aiStep` de Java :
//!   la vitesse verticale est multipliée par 0,6 à chaque tick, puis, tant que le wither est sous la cible
//!   (ou sous la cible plus 5 au-dessus de la moitié de sa vie), ramenée à 0 au moins et augmentée de
//!   0,3 − 0,6 × v ; la gravité (0,08) et le frottement de l'air (0,98) viennent ensuite. Vitesse de montée
//!   établie : 0,368 bloc par tick (BDS : 1,10 bloc tous les 3 ticks) ; chute établie : 0,114 bloc par tick (BDS :
//!   0,11 et 2,28 blocs par seconde).
//! - Sans cible et après la charge, une tête latérale tire un crâne bleu vers un point tiré au hasard autour du
//!   wither : intervalles de 242 à 254 ticks sur quatre relevés, le premier 223 ticks après la charge. Le crâne part
//!   à 2,6 blocs au-dessus des pieds, à côté du wither, à 0,6 bloc par tick.
//!
//! - Dashes, read in BDS 1.26.52.3 (`WitherBoss` update 0xbbbd900, `WitherRandomAttackPosGoal`) and measured on
//!   BDS 1.26.70.3 (`wither-restes/ruees`): the fourth skull of a series arms a 40-tick delay; above half life the
//!   wither then flies to a point 10 blocks from its target, holding its height, and rests 20 ticks. No skull
//!   leaves during the delay, the dash or the rest (`Memory::shots_held`).
//!
//! shortcut: the direct dash under half life (20 ticks head down, 10 ticks at twice the direction to the target,
//! blocks broken and entities hurt by 0xbbbd200) only holds the skulls for its 50 ticks, without moving; port it
//! after reading 0xbbbd200 and recording a harness of a wither under half life.
//! shortcut: a hit from the target more than 30 blocks away does not cut the delay to 1 tick (0xbbc0780); port it
//! with a harness that shoots the wither from that far.

use rand::Rng;

use super::behavior::{Behavior, Executor};
use super::executor::{AlternateShot, FlyShootExecutor};
use super::{AiEffect, BehaviorGroup, ControlCtx, Controller, ExecCtx, Sensor};
use crate::entity::EntityBase;
use crate::mob_entities::MobKind;

/// Ticks entre deux crânes sur la cible, et avant le premier (BDS 1.26.70.3, `wither/attaque`).
const SKULL_COOLDOWN: u32 = 20;
const FIRST_SKULL: u32 = 10;
/// Hauteur du départ des crânes au-dessus des pieds.
const SKULL_HEIGHT: f32 = 2.6;
/// `power` du crâne noir (1,2 bloc par tick de jeu), ramené au tick serveur (les projectiles avancent au tick
/// serveur, cinq par tick de jeu).
const SKULL_SPEED: f32 = 1.2 / 5.0;
/// Le crâne bleu va deux fois moins vite (`power` 0,6 de `wither_skull_dangerous.json`).
const DANGEROUS_SPEED_FACTOR: f32 = 0.5;
const DANGEROUS_SKULL: &str = "minecraft:wither_skull_dangerous";
const SKULL: &str = "minecraft:wither_skull";
const SKULL_DAMAGE: f32 = 8.0;
/// Range of the skulls on the target. BDS's update (0xbbbd900) fires at its target whatever the distance, which
/// matters once a dash has carried the wither 20 to 30 blocks away; the target itself is kept up to 40 blocks
/// (`MobKind::sight_range`).
const SHOOT_RANGE: f64 = 40.0;
const SERVER_TICKS_PER_GAME_TICK: f32 = 5.0;

/// Hauteur tenue au-dessus de la cible au-dessus de la moitié de la vie.
const HOVER_HEIGHT: f32 = 5.0;
/// Freinage vertical de chaque tick et poussée vers le haut (`WitherBoss.aiStep` de Java).
const VERTICAL_DAMPING: f32 = 0.6;
const LIFT: f32 = 0.3;

/// Tête latérale : écart au centre (Java `getHeadX`), et tirages de la cible au hasard (`performRangedAttack`
/// vers un point à 10 blocs sur x et z, 5 en hauteur).
const SIDE_HEAD_OFFSET: f32 = 1.3;
const RANDOM_AIM_HORIZONTAL: f32 = 10.0;
const RANDOM_AIM_VERTICAL: f32 = 5.0;
/// Mises à jour de la tête latérale : toutes les 10 à 19 ticks ; le tir part à la 17e.
// shortcut: Java tire à la 16e mise à jour de chaque tête (232 ticks en moyenne, deux têtes) ; BDS tire d'une seule
// tête toutes les 247 ticks en moyenne sur quatre intervalles, d'où 17 mises à jour (246,5 ticks) ; loi à reprendre
// avec une vingtaine d'intervalles relevés.
const HEAD_UPDATE_MIN: u32 = 10;
const HEAD_UPDATE_SPREAD: u32 = 10;
const IDLE_UPDATES_PER_SHOT: u32 = 17;

/// Le wither se déplace-t-il avec sa propre physique (gravité, montée de Java) ?
pub fn walks(kind: MobKind) -> bool {
    kind == MobKind::Wither
}

/// La charge d'apparition est-elle en cours (clé 48 positive avant la mort) ?
fn charging(base: &EntityBase) -> bool {
    metadata_int(base, crate::mob_wither::INVULNERABLE_KEY).is_some_and(|ticks| ticks > 0)
}

/// Sous la moitié de sa vie : la clé 52 est passée à 0.
fn powered(base: &EntityBase) -> bool {
    base.metadata.iter().any(|(key, _, value)| {
        *key == crate::mob_wither::AERIAL_ATTACK_KEY
            && matches!(value, mc_rs_proto::packets::player::MetadataValue::Short(0))
    })
}

fn metadata_int(base: &EntityBase, key: u32) -> Option<i32> {
    base.metadata.iter().find_map(|(k, _, value)| match value {
        mc_rs_proto::packets::player::MetadataValue::Int(v) if *k == key => Some(*v),
        _ => None,
    })
}

/// Vitesse verticale d'un tick, avant la gravité : freinée, puis poussée vers le haut sous `ceiling`.
pub fn vertical_step(velocity: f32, feet: f32, ceiling: Option<f32>) -> f32 {
    let v = velocity * VERTICAL_DAMPING;
    match ceiling {
        Some(top) if feet < top => {
            let v = v.max(0.0);
            v + LIFT - v * VERTICAL_DAMPING
        }
        _ => v,
    }
}

/// Groupe du wither : tir sur la cible, promenade au sol (`roam`) avec les tirs au hasard, contrôleurs de marche
/// et de regard, puis le contrôleur vertical.
pub(super) fn behavior_group(
    sensors: Vec<Box<dyn Sensor>>,
    speed: f32,
    sense_range: f64,
    roam: Box<dyn Executor>,
    roam_priority: i32,
    mut controllers: Vec<Box<dyn Controller>>,
) -> BehaviorGroup {
    // BDS 1.26.70.3 (`wither/attaque`) : premier crâne 10 ticks après la prise de cible, puis un toutes les 20 ; le
    // quatrième de chaque série est bleu, lancé à la moitié de la vitesse, suivi de la ruée, que la cible meure ou
    // non.
    let shooter = FlyShootExecutor::new(
        speed,
        sense_range.max(SHOOT_RANGE + 4.0),
        SHOOT_RANGE,
        SKULL_SPEED,
        SKULL_DAMAGE,
        SKULL_COOLDOWN,
        SKULL,
    )
    .with_first_shot(FIRST_SKULL)
    .with_muzzle_height(SKULL_HEIGHT)
    .with_alternate(AlternateShot {
        every: 4,
        projectile: DANGEROUS_SKULL,
        speed_factor: DANGEROUS_SPEED_FACTOR,
        // The 80 or 100 ticks without skull that follow come from the dash: delay, dash and rest hold the skulls,
        // and the next one waits for its 20-tick slot.
        pause: SKULL_COOLDOWN,
    });
    let idle = Behavior::new(
        Box::new(super::behavior::AlwaysEvaluator),
        Box::new(IdleHeads::new(roam)),
        roam_priority,
        1,
    );
    controllers.push(Box::new(WitherFlight::default()));
    BehaviorGroup::new(
        vec![],
        vec![super::species::combat_behavior(Box::new(shooter)), idle],
        sensors,
        controllers,
        true,
    )
}

/// Promenade sans cible, et tirs au hasard d'une tête latérale.
struct IdleHeads {
    roam: Box<dyn Executor>,
    /// Ticks comptés depuis la fin de la charge, prochaine mise à jour de la tête, mises à jour depuis le dernier
    /// tir, tête qui tire (1 ou 2).
    clock: u32,
    next_update: u32,
    updates: u32,
    head: u8,
}

impl IdleHeads {
    fn new(roam: Box<dyn Executor>) -> Self {
        Self {
            roam,
            clock: 0,
            next_update: 0,
            updates: 0,
            head: 1,
        }
    }

    fn shoot(&mut self, ctx: &mut ExecCtx) {
        let mut rng = rand::thread_rng();
        let base = &*ctx.base;
        let angle = (base.body_yaw + 180.0 * f32::from(self.head - 1)).to_radians();
        self.head = 3 - self.head;
        let from = [
            base.position[0] + angle.cos() * SIDE_HEAD_OFFSET,
            base.position[1] + SKULL_HEIGHT,
            base.position[2] + angle.sin() * SIDE_HEAD_OFFSET,
        ];
        let aim = [
            base.position[0] + rng.gen_range(-RANDOM_AIM_HORIZONTAL..RANDOM_AIM_HORIZONTAL),
            base.position[1] + rng.gen_range(-RANDOM_AIM_VERTICAL..RANDOM_AIM_VERTICAL),
            base.position[2] + rng.gen_range(-RANDOM_AIM_HORIZONTAL..RANDOM_AIM_HORIZONTAL),
        ];
        let d: [f32; 3] = std::array::from_fn(|i| aim[i] - from[i]);
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(0.001);
        let f = SKULL_SPEED * DANGEROUS_SPEED_FACTOR * SERVER_TICKS_PER_GAME_TICK / len;
        ctx.effects.push(AiEffect::ShootFireball {
            shooter_runtime_id: base.entity_runtime_id,
            from,
            velocity: d.map(|v| v * f),
            damage: SKULL_DAMAGE,
            actor_type: DANGEROUS_SKULL,
            homing_target: None,
            target: None,
        });
    }
}

impl Executor for IdleHeads {
    fn on_start(&mut self, memory: &mut super::Memory, base: &mut EntityBase) {
        self.roam.on_start(memory, base);
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        if !charging(ctx.base) && ctx.memory.target().is_none() {
            self.clock += 1;
            if self.clock >= self.next_update {
                self.next_update = self.clock
                    + HEAD_UPDATE_MIN
                    + rand::thread_rng().gen_range(0..HEAD_UPDATE_SPREAD);
                self.updates += 1;
                if self.updates >= IDLE_UPDATES_PER_SHOT {
                    self.updates = 0;
                    self.shoot(ctx);
                }
            }
        }
        self.roam.execute(ctx)
    }

    fn on_stop(&mut self, memory: &mut super::Memory, base: &mut EntityBase) {
        self.roam.on_stop(memory, base);
    }

    fn on_interrupt(&mut self, memory: &mut super::Memory, base: &mut EntityBase) {
        self.roam.on_interrupt(memory, base);
    }
}

/// Dash delay after the fourth skull of a series, doubled under half life (+0x4f0).
const DASH_DELAY: u32 = 40;
/// Under half life, every second series cancels its dash and rests instead (+0x4fc).
const SERIES_REST: u32 = 60;
/// Rest at the end of the dash.
const DASH_REST: u32 = 20;
/// Skulls held by the direct dash under half life: 20 ticks of preparation, 10 of dash, 20 of rest.
const DIRECT_DASH_HOLD: u32 = 50;
/// Horizontal reach of `wither_random_attack_pos_goal`: the point lies this far from the target.
const ATTACK_POS_RANGE: f32 = 10.0;
/// `random_stroll` draw that orients the point: up to 10 blocks on x and z, 10 tries.
const STROLL_RANGE: i32 = 10;
const STROLL_TRIES: u32 = 10;
/// Horizontal push of each dash tick toward the point. Fitted on BDS 1.26.70.3 (`wither-restes/ruees`): 1.37,
/// 2.42, 3.28, 3.92 and 4.40 blocks in successive 3-tick steps, with the air friction of 0.91.
const DASH_PUSH: f32 = 0.173;
/// The dash ends once the wither stands within half its width (0.9) of the centre of the point's block on x and
/// z, and within a block of it in height (waypoint test of Java's `PathNavigation.followThePath`). At 1.5 blocks per
/// tick it often steps over that box, turns back and comes again, as on BDS (`wither-restes/vol-loin`: 55 and 57
/// ticks from start to end, three passes over the point).
const NODE_REACH: f32 = 0.45;

/// Climb above the target and braked fall, facing the target; dash delay, dash and rest.
#[derive(Default)]
struct WitherFlight {
    delay: u32,
    rest: u32,
    /// Flag +0x4e0: `wither_random_attack_pos_goal` may start.
    attack_pos: bool,
    /// Running dash: the centre of its point's block.
    dash: Option<[f32; 3]>,
    /// Under half life, the next series cancels its dash.
    second_series: bool,
}

impl WitherFlight {
    /// Arms the delay at the end of a series and counts it down (update 0xbbbd900).
    fn schedule(&mut self, series_done: bool, powered: bool) {
        self.rest = self.rest.saturating_sub(1);
        if series_done {
            self.delay = if powered { 2 * DASH_DELAY } else { DASH_DELAY };
            if powered {
                self.second_series = !self.second_series;
                if !self.second_series {
                    self.delay = 0;
                    self.rest = SERIES_REST;
                }
            }
        } else if self.delay > 0 {
            self.delay -= 1;
            if self.delay == 0 {
                if powered {
                    self.rest = DIRECT_DASH_HOLD;
                } else {
                    self.attack_pos = true;
                }
            }
        }
    }

    fn holds_skulls(&self) -> bool {
        self.delay > 0 || self.attack_pos || self.rest > 0
    }
}

/// Point of `wither_random_attack_pos_goal`: the target moved 10 blocks in the direction of a `random_stroll`
/// draw around the wither, at the wither's height.
fn attack_point(feet: [f32; 3], target: [f32; 3], rng: &mut impl Rng) -> Option<[f32; 3]> {
    (0..STROLL_TRIES).find_map(|_| {
        let dx = rng.gen_range(-STROLL_RANGE..=STROLL_RANGE) as f32;
        let dz = rng.gen_range(-STROLL_RANGE..=STROLL_RANGE) as f32;
        let len = dx.hypot(dz);
        (len > 0.0).then(|| {
            [
                target[0] + dx / len * ATTACK_POS_RANGE,
                feet[1],
                target[2] + dz / len * ATTACK_POS_RANGE,
            ]
        })
    })
}

/// Centre of the block holding `point`, at its floor: the path node the dash heads for.
fn node_of(point: [f32; 3]) -> [f32; 3] {
    [
        point[0].floor() + 0.5,
        point[1].floor(),
        point[2].floor() + 0.5,
    ]
}

/// One dash tick: push toward the node at a held height, or `false` once the node is reached.
fn dash_step(node: [f32; 3], feet: [f32; 3], velocity: &mut [f32; 3]) -> bool {
    let (dx, dz) = (node[0] - feet[0], node[2] - feet[2]);
    if dx.abs() < NODE_REACH && dz.abs() < NODE_REACH && (node[1] - feet[1]).abs() < 1.0 {
        return false;
    }
    let dist = dx.hypot(dz).max(1e-6);
    velocity[0] += dx / dist * DASH_PUSH;
    velocity[2] += dz / dist * DASH_PUSH;
    velocity[1] = 0.0;
    true
}

impl Controller for WitherFlight {
    fn control(&mut self, ctx: &mut ControlCtx) {
        let target = ctx
            .memory
            .target()
            .and_then(|id| ctx.players.iter().find(|p| p.runtime_id == id))
            .filter(|p| p.is_attackable())
            .map(|p| p.position);
        let feet = ctx.base.position;
        let powered = powered(ctx.base);
        self.schedule(std::mem::take(&mut ctx.memory.series_done), powered);
        if self.attack_pos && self.dash.is_none() {
            self.dash = target
                .and_then(|t| attack_point(feet, t, &mut rand::thread_rng()))
                .map(node_of);
        }
        if let Some(node) = self.dash {
            if dash_step(node, feet, &mut ctx.base.velocity) {
                let (dx, dz) = (node[0] - feet[0], node[2] - feet[2]);
                super::controller::face_flight(ctx.base, dx.into(), dz.into());
                ctx.memory.shots_held = true;
                return;
            }
            // shortcut: BDS asks `navigation.walk` for a path to the point and follows its nodes; mc-rs flies straight
            // to the last one, which matches the measured dashes over open air (doc 18) but not a path around walls,
            // and BDS sometimes never ends its goal and fires no more skull (doc 19, one pass in two or three);
            // revisit with a harness that puts a wall between the wither and its point, and the goal's path code.
            self.dash = None;
            self.attack_pos = false;
            self.rest = DASH_REST;
        }
        ctx.memory.shots_held = self.holds_skulls();
        let ceiling = target.filter(|_| !charging(ctx.base)).map(|t| {
            if powered {
                t[1]
            } else {
                t[1] + HOVER_HEIGHT
            }
        });
        ctx.base.velocity[1] = vertical_step(ctx.base.velocity[1], feet[1], ceiling);
        if let Some(t) = target {
            let (dx, dz) = (f64::from(t[0] - feet[0]), f64::from(t[2] - feet[2]));
            if dx * dx + dz * dz > 1e-6 {
                super::controller::face_flight(ctx.base, dx, dz);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une étape de la physique : vitesse du tick, puis gravité et frottement de l'air (`mob_physics`).
    fn settle(ceiling: Option<f32>) -> f32 {
        let mut v = 0.0;
        let mut moved = 0.0;
        for _ in 0..40 {
            moved = vertical_step(v, 0.0, ceiling);
            v = (moved - 0.08) * 0.98;
        }
        moved
    }

    #[test]
    fn dash_speeds_match_bds() {
        // BDS 1.26.70.3 (`wither-restes/ruees`): 1.37, 2.42, 3.28, 3.92 and 4.40 blocks in successive 3-tick
        // steps, from the second tick of the dash.
        let node = [100.5, 0.0, 0.5];
        let (mut feet, mut velocity) = ([0.0f32, 0.0, 0.5], [0.0f32; 3]);
        let mut steps = Vec::new();
        for _ in 0..16 {
            assert!(dash_step(node, feet, &mut velocity));
            steps.push(velocity[0]);
            feet[0] += velocity[0];
            velocity[0] *= crate::mob_physics::AIR_FRICTION;
        }
        let bds = [1.37, 2.42, 3.28, 3.92, 4.40];
        for (i, expected) in bds.iter().enumerate() {
            let moved: f32 = steps[1 + 3 * i..4 + 3 * i].iter().sum();
            assert!(
                (moved - expected).abs() < 0.1,
                "step {i}: {moved} vs {expected}"
            );
        }
    }

    #[test]
    fn dash_ends_on_its_node() {
        let node = node_of([5.2, 70.5, -3.7]);
        assert_eq!(node, [5.5, 70.0, -3.5]);
        let mut velocity = [0.0f32; 3];
        assert!(dash_step(node, [4.9, 70.5, -3.5], &mut velocity));
        assert!(!dash_step(node, [5.2, 70.5, -3.2], &mut velocity));
        // Too high above the node: the dash goes on.
        assert!(dash_step(node, [5.5, 71.2, -3.5], &mut velocity));
    }

    #[test]
    fn series_arm_and_cancel_the_dash() {
        let mut flight = WitherFlight::default();
        flight.schedule(true, false);
        for _ in 0..39 {
            flight.schedule(false, false);
            assert!(flight.holds_skulls() && !flight.attack_pos);
        }
        flight.schedule(false, false);
        assert!(flight.attack_pos);
        // Under half life, the first series arms an 80-tick delay, the second cancels it for 60 ticks of rest.
        let mut flight = WitherFlight::default();
        flight.schedule(true, true);
        assert_eq!(flight.delay, 80);
        flight.schedule(true, true);
        assert_eq!((flight.delay, flight.rest), (0, SERIES_REST));
    }

    #[test]
    fn attack_point_lies_ten_blocks_from_the_target() {
        let mut rng = rand::thread_rng();
        for _ in 0..50 {
            let p = attack_point([0.0, 70.0, 0.0], [16.0, 64.0, 0.0], &mut rng).unwrap();
            assert!(((p[0] - 16.0).hypot(p[2]) - ATTACK_POS_RANGE).abs() < 1e-4);
            assert_eq!(p[1], 70.0);
        }
    }

    #[test]
    fn climb_and_fall_reach_the_bds_speeds() {
        // BDS : 1,10 bloc tous les 3 ticks en montée, 0,11 bloc par tick en chute.
        assert!((settle(Some(10.0)) - 0.3677).abs() < 1e-3);
        assert!((settle(None) + 0.1142).abs() < 1e-3);
    }
}

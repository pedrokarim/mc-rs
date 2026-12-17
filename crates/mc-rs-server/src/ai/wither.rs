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
//! shortcut: BDS fait faire au wither des ruées horizontales d'environ 0,85 bloc par tick pendant une seconde
//! (fin de la charge, puis à peu près toutes les 6 s, 17 blocs dans une direction qui n'est pas celle de la cible) ;
//! non portées, à reprendre avec un relevé de leurs directions et de leurs déclencheurs.

use rand::Rng;

use super::behavior::{Behavior, Executor};
use super::executor::{AlternateShot, FlyShootExecutor};
use super::{AiEffect, BehaviorGroup, ControlCtx, Controller, ExecCtx, Sensor};
use crate::entity::EntityBase;
use crate::mob_entities::MobKind;

/// Ticks entre deux crânes sur la cible, et avant le premier (BDS 1.26.70.3, `wither/attaque`).
const SKULL_COOLDOWN: u32 = 20;
const FIRST_SKULL: u32 = 10;
/// Pause après le crâne bleu : 100 ticks dans deux relevés, 80 dans deux autres.
// shortcut: pause fixe de 100 ticks, alors que BDS en fait 80 ou 100 d'un relevé à l'autre ; à reprendre avec une dizaine de pauses relevées pour en tirer la loi.
const SKULL_PAUSE: u32 = 100;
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
/// Portée du tir sur la cible.
const SHOOT_RANGE: f64 = 24.0;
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
    // quatrième de chaque série est bleu, lancé à la moitié de la vitesse, suivi de 100 ticks sans tir, que la cible
    // meure ou non.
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
        pause: SKULL_PAUSE,
    });
    let idle = Behavior::new(
        Box::new(super::behavior::AlwaysEvaluator),
        Box::new(IdleHeads::new(roam)),
        roam_priority,
        1,
    );
    controllers.push(Box::new(WitherFlight));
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

/// Montée au-dessus de la cible et chute freinée ; tourné vers la cible.
struct WitherFlight;

impl Controller for WitherFlight {
    fn control(&mut self, ctx: &mut ControlCtx) {
        let target = ctx
            .memory
            .target()
            .and_then(|id| ctx.players.iter().find(|p| p.runtime_id == id))
            .filter(|p| p.is_attackable())
            .map(|p| p.position);
        let feet = ctx.base.position;
        let ceiling = target.filter(|_| !charging(ctx.base)).map(|t| {
            if powered(ctx.base) {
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
    fn climb_and_fall_reach_the_bds_speeds() {
        // BDS : 1,10 bloc tous les 3 ticks en montée, 0,11 bloc par tick en chute.
        assert!((settle(Some(10.0)) - 0.3677).abs() < 1e-3);
        assert!((settle(None) + 0.1142).abs() < 1e-3);
    }
}

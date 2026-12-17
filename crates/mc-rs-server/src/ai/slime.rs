//! Slime et cube de magma : déplacement par bonds (`minecraft:movement.jump`, `behavior.slime_attack`,
//! `slime_random_direction`, `slime_keep_on_jumping`) et coups au contact (`minecraft:area_attack`).
//!
//! Relevé sur BDS 1.26.70.3 (`mobs-restes/slime-cadence`, slime moyen à 2 blocs du joueur) : le slime se tourne
//! vers sa cible de 30° par tick au plus, attend au sol 4 à 7 ticks, puis bondit. Le tick du saut le porte de
//! 0,157 bloc (0,98 × 0,4², la vitesse de marche pleine dès le saut, sans la montée progressive des autres mobs)
//! et 0,42 vers le haut ; en l'air il avance de 0,093 à 0,090 bloc par tick (accélération de l'air, 0,98 × 0,4 ×
//! 0,02, et frottement de 0,91), puis glisse à l'atterrissage. Les coups partent quand la boîte du joueur passe à
//! 0,15 bloc de la sienne (`damage_range`), au plus un toutes les 0,5 s (`damage_cooldown`) : 8 coups en 12 s,
//! espacés de 0,9 à 2,5 s, chacun avec le son `attack` au milieu de la boîte et sans ActorEvent ARM_SWING.

use rand::Rng;

use super::bee::FlightRequest;
use super::{BehaviorGroup, ControlCtx, Controller, PlayerSnapshot, Sensor};
use crate::mob_entities::MobKind;
use crate::mob_physics::WalkIntent;

/// Rotation la plus grande d'un tick, en degrés (relevé : 330° → 0° → 29,5° → 59° → 90°).
const MAX_TURN: f32 = 30.0;
/// `damage_range` et `damage_cooldown` (10 ticks) de `minecraft:area_attack`.
const DAMAGE_RANGE: f64 = 0.15;
const DAMAGE_COOLDOWN: u32 = 10;
/// `slime_random_direction` sans réglage : nouvelle direction au bout de 2 s plus 0 à 3 s, n'importe où.
const RANDOM_DIRECTION_MIN: u32 = 40;
const RANDOM_DIRECTION_EXTRA: u32 = 60;
/// Boîte du joueur.
const PLAYER_HALF_WIDTH: f64 = 0.3;
const PLAYER_HEIGHT: f64 = 1.8;

/// Le mob se déplace-t-il par bonds ?
pub fn moves_by_jumps(kind: MobKind) -> bool {
    matches!(kind, MobKind::Slime | MobKind::MagmaCube)
}

/// `jump_delay` de `minecraft:movement.jump`, en secondes : au calme (`slime_calm`) et une fois la cible prise
/// (`slime_aggressive`, posé par `on_target_acquired`).
fn jump_delay(kind: MobKind, aggressive: bool) -> (f32, f32) {
    match (kind, aggressive) {
        (MobKind::MagmaCube, true) => (0.667, 2.0),
        (MobKind::MagmaCube, false) => (2.0, 6.0),
        (_, true) => (0.16, 0.5),
        (_, false) => (0.5, 1.5),
    }
}

/// `damage_per_tick` de `minecraft:area_attack` selon la taille (groupes `slime_small`, `_medium`, `_large`) : le
/// petit slime n'en a pas.
fn contact_damage(kind: MobKind, size: i32) -> Option<f32> {
    match (kind, size) {
        (MobKind::Slime, 2) => Some(2.0),
        (MobKind::Slime, 4) => Some(4.0),
        (MobKind::MagmaCube, 1) => Some(3.0),
        (MobKind::MagmaCube, 2) => Some(4.0),
        (MobKind::MagmaCube, 4) => Some(6.0),
        _ => None,
    }
}

struct Slime {
    /// Ticks au sol avant le prochain bond.
    jump_wait: Option<u32>,
    /// Direction voulue (yaw) sans cible, et ticks avant d'en changer.
    wander_yaw: f32,
    wander_ticks: u32,
    /// Ticks avant que le contact puisse de nouveau blesser.
    cooldown: u32,
}

pub(super) fn behavior_group(sensors: Vec<Box<dyn Sensor>>) -> BehaviorGroup {
    BehaviorGroup::new(
        vec![],
        vec![],
        sensors,
        vec![Box::new(Slime {
            jump_wait: None,
            wander_yaw: 0.0,
            wander_ticks: 0,
            cooldown: 0,
        })],
        false,
    )
}

impl Controller for Slime {
    fn control(&mut self, ctx: &mut ControlCtx) {
        ctx.memory.walk = None;
        ctx.memory.jump = false;
        let mut rng = rand::thread_rng();
        let position = ctx.base.position.map(f64::from);
        let target = ctx
            .memory
            .target()
            .and_then(|id| ctx.players.iter().find(|p| p.runtime_id == id))
            .filter(|player| player.is_attackable());

        // `slime_attack` : face à la cible ; sinon `slime_random_direction`.
        let wanted = match target {
            Some(player) => crate::ai::controller::yaw_from_vector(
                f64::from(player.position[0]) - position[0],
                f64::from(player.position[2]) - position[2],
            ) as f32,
            None => {
                if self.wander_ticks == 0 {
                    self.wander_yaw = rng.gen_range(0.0..360.0);
                    self.wander_ticks =
                        RANDOM_DIRECTION_MIN + rng.gen_range(0..=RANDOM_DIRECTION_EXTRA);
                }
                self.wander_ticks -= 1;
                self.wander_yaw
            }
        };
        let turn = (wanted - ctx.base.yaw + 540.0).rem_euclid(360.0) - 180.0;
        let yaw = (ctx.base.yaw + turn.clamp(-MAX_TURN, MAX_TURN)).rem_euclid(360.0);
        ctx.base.yaw = yaw;
        ctx.base.body_yaw = yaw;
        ctx.base.head_yaw = yaw;

        // `minecraft:movement.jump` : attente au sol, puis bond à vitesse pleine ; avance en l'air.
        let speed = movement_speed(ctx);
        let (sin, cos) = yaw.to_radians().sin_cos();
        let intent = WalkIntent {
            dir_x: -sin,
            dir_z: cos,
            speed,
        };
        if ctx.base.on_ground {
            let wait = match self.jump_wait {
                Some(wait) => wait,
                None => {
                    let (lo, hi) = jump_delay(ctx.kind, target.is_some());
                    (rng.gen_range(lo..=hi) * 20.0).round() as u32
                }
            };
            if wait == 0 {
                ctx.memory.walk = Some(intent);
                ctx.memory.jump = true;
                self.jump_wait = None;
            } else {
                self.jump_wait = Some(wait - 1);
            }
        } else {
            ctx.memory.walk = Some(intent);
        }

        // `minecraft:area_attack`.
        self.cooldown = self.cooldown.saturating_sub(1);
        let size = slime_size(ctx);
        if let (Some(player), Some(damage), 0) =
            (target, contact_damage(ctx.kind, size), self.cooldown)
        {
            let (width, height) = box_size(ctx, size);
            if touches(position, width / 2.0, height, player) {
                ctx.memory.flight.push(FlightRequest::Strike {
                    target: player.runtime_id,
                    damage,
                });
                self.cooldown = DAMAGE_COOLDOWN;
            }
        }
    }
}

/// Vitesse de marche : l'attribut `minecraft:movement` du mob, que fixe sa taille.
fn movement_speed(ctx: &ControlCtx) -> f32 {
    ctx.base
        .attributes
        .iter()
        .find(|a| a.name == "minecraft:movement")
        .map_or_else(|| ctx.kind.movement_speed(), |a| a.current)
}

/// Taille du slime : sa variante (métadonnée 2).
fn slime_size(ctx: &ControlCtx) -> i32 {
    ctx.base
        .metadata
        .iter()
        .find_map(|(key, _, value)| match (key, value) {
            (2, mc_rs_proto::packets::player::MetadataValue::Int(size)) => Some(*size),
            _ => None,
        })
        .unwrap_or(1)
}

/// Boîte de la taille (métadonnées 53 et 54, posées avec la taille), à défaut celle de l'espèce.
fn box_size(ctx: &ControlCtx, size: i32) -> (f64, f64) {
    let float = |wanted: u32| {
        ctx.base
            .metadata
            .iter()
            .find_map(|(key, _, value)| match (key, value) {
                (k, mc_rs_proto::packets::player::MetadataValue::Float(v)) if *k == wanted => {
                    Some(f64::from(*v))
                }
                _ => None,
            })
    };
    let (width, height) = ctx.kind.size();
    (
        float(53).unwrap_or(f64::from(width) * f64::from(size)),
        float(54).unwrap_or(f64::from(height) * f64::from(size)),
    )
}

/// La boîte du joueur est-elle à moins de `DAMAGE_RANGE` de celle du slime (demi-largeur `half`) ?
fn touches(feet: [f64; 3], half: f64, height: f64, player: &PlayerSnapshot) -> bool {
    let p = player.position.map(f64::from);
    let reach = half + PLAYER_HALF_WIDTH + DAMAGE_RANGE;
    (p[0] - feet[0]).abs() <= reach
        && (p[2] - feet[2]).abs() <= reach
        && p[1] <= feet[1] + height + DAMAGE_RANGE
        && p[1] + PLAYER_HEIGHT >= feet[1] - DAMAGE_RANGE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contact_reaches_fifteen_hundredths_past_the_boxes() {
        let player = PlayerSnapshot {
            runtime_id: 1,
            position: [0.5, 200.0, 0.5],
            gamemode: 0,
            alive: true,
            held_item: 0,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
        };
        // Slime moyen (demi-largeur 0,52) : 0,52 + 0,3 + 0,15 = 0,97.
        assert!(touches([1.47, 200.0, 0.5], 0.52, 1.04, &player));
        assert!(!touches([1.53, 200.0, 0.5], 0.52, 1.04, &player));
    }

    #[test]
    fn small_slime_has_no_contact_damage() {
        assert_eq!(contact_damage(MobKind::Slime, 1), None);
        assert_eq!(contact_damage(MobKind::Slime, 2), Some(2.0));
        assert_eq!(contact_damage(MobKind::MagmaCube, 1), Some(3.0));
    }
}

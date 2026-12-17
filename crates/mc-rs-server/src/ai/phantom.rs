//! Phantom : cercles au-dessus de sa cible (`circle_around_anchor`), piqués (`swoop_attack`) et vol plané
//! (`movement.glide`).
//!
//! Relevé sur BDS 1.26.70.3 (`volants-restes/phantom-pique`, phantom invoqué 20 blocs au-dessus du joueur, de nuit) :
//!
//! - le phantom prend le joueur pour cible et pique dans le même tick (`mob.warning` et `swoop`) ;
//! - le piqué part dans le sens où il volait : il s'éloigne d'abord du joueur en descendant, freine à la hauteur
//!   du joueur, fait demi-tour et le frappe en rase-mottes 5,1 s plus tard (ActorEvent 4, coup de 6, son `attack`
//!   à mi-hauteur de sa boîte) ;
//! - après le coup, il remonte tourner entre 20 et 40 blocs au-dessus du joueur ; il repique 44,4 s après le coup
//!   (`phantom-cadence`, 60 s), et aucun des trois relevés de 25 s ne montre de second piqué.
//!
//! Les paramètres de `phantom.json` sont ceux du phantom de Java (vitesse de départ 0,1, 0,2 en virage, 1,8 au plus,
//! une chance sur 350 de changer de hauteur et sur 250 d'élargir le cercle, 15° par point). Le vol plané reprend donc
//! la loi de vol du phantom de Java (cap tourné de 4° par tick au plus, vitesse qui monte quand le cap tient, écart
//! vertical retranché de la distance horizontale) : sur le piqué relevé, elle retrouve la trajectoire de BDS à un bloc
//! près en moyenne, avec une vitesse rapprochée par quart de l'écart à chaque tick (ajusté sur le relevé) et le
//! frottement de l'air des volants (0,91).

use mc_rs_proto::packets::player::entity_flags;
use rand::Rng;
use serde_json::Value;

use super::bee::FlightRequest;
use super::controller::face_flight;
use super::{BehaviorGroup, ControlCtx, Controller, PlayerSnapshot, Sensor};
use crate::mob_entities::MobKind;

/// `movement.glide` de `phantom.json` : vitesse de départ, vitesse en virage ; `movement` : vitesse de croisière.
const START_SPEED: f32 = 0.1;
const TURN_SPEED: f32 = 0.2;
const MAX_SPEED: f32 = 1.8;
/// Cap tourné au plus de 4° par tick ; un cap qui a tourné de moins de 3° compte comme tenu.
const TURN_STEP: f32 = 4.0;
const HELD_HEADING: f32 = 3.0;
/// Part de l'écart à la vitesse voulue rattrapée à chaque tick, ajustée sur le piqué relevé sur BDS.
const STEERING: f32 = 0.25;
/// Frottement de l'air des volants.
const AIR_DRAG: f32 = 0.91;
/// Ticks entre un coup et le piqué suivant, relevés sur BDS 1.26.70.3 (`volants-restes/phantom-cadence` : 44,4 s).
/// BDS ne suit pas les 10 à 20 s que la documentation de Mojang donne pour `delay_range` de `swoop_attack`.
// shortcut: un seul intervalle relevé, tenu fixe ; à remplacer par l'intervalle réel quand plusieurs relevés longs en donneront les bornes.
const SWOOP_REST_TICKS: u32 = 888;
/// Taille du joueur visé.
const TARGET_WIDTH: f64 = 0.6;
const TARGET_HEIGHT: f64 = 1.8;

/// Bornes d'un intervalle de la définition, écrit `{min, max}`, `[min, max]` ou en un seul nombre.
fn range(value: Option<&Value>, default: (f64, f64)) -> (f64, f64) {
    match value {
        Some(Value::Object(o)) => (
            o.get("min").and_then(Value::as_f64).unwrap_or(default.0),
            o.get("max").and_then(Value::as_f64).unwrap_or(default.1),
        ),
        Some(Value::Array(a)) if a.len() == 2 => (
            a[0].as_f64().unwrap_or(default.0),
            a[1].as_f64().unwrap_or(default.1),
        ),
        Some(Value::Number(n)) => n.as_f64().map_or(default, |v| (v, v)),
        _ => default,
    }
}

fn number(value: Option<&Value>, default: f64) -> f64 {
    value.and_then(Value::as_f64).unwrap_or(default)
}

fn draw(rng: &mut impl Rng, (min, max): (f64, f64)) -> f64 {
    if max > min {
        rng.gen_range(min..max)
    } else {
        min
    }
}

/// Paramètres de `circle_around_anchor` et de `swoop_attack`, avec les valeurs par défaut de la documentation de
/// Mojang pour ceux que `phantom.json` ne donne pas.
struct Params {
    goal_radius: f64,
    height_offset: (f64, f64),
    height_above_target: (f64, f64),
    height_chance: f64,
    radius_chance: f64,
    radius_change: f64,
    radius: (f64, f64),
    angle_change: f64,
    damage_reach: f64,
}

impl Params {
    fn load() -> Self {
        let behaviors = crate::mob_definitions::get(MobKind::Phantom.actor_type())
            .map(|d| d.behaviors.clone())
            .unwrap_or_default();
        let circle = behaviors.get("circle_around_anchor");
        let swoop = behaviors.get("swoop_attack");
        let c = |key: &str| circle.and_then(|v| v.get(key));
        let s = |key: &str| swoop.and_then(|v| v.get(key));
        Self {
            goal_radius: number(c("goal_radius"), 0.5),
            height_offset: range(c("height_offset_range"), (0.0, 0.0)),
            height_above_target: range(c("height_above_target_range"), (0.0, 0.0)),
            height_chance: number(
                c("height_adjustment_chance").or(c("height_change_chance")),
                0.002_857,
            ),
            radius_chance: number(
                c("radius_adjustment_chance").or(c("radius_change_chance")),
                0.004,
            ),
            radius_change: number(c("radius_change"), 1.0),
            radius: range(c("radius_range"), (5.0, 15.0)),
            angle_change: number(c("angle_change"), 15.0),
            damage_reach: number(s("damage_reach"), 0.2),
        }
    }
}

pub(super) fn behavior_group(sensors: Vec<Box<dyn Sensor>>) -> BehaviorGroup {
    BehaviorGroup::new(
        vec![],
        vec![],
        sensors,
        vec![Box::new(PhantomFlight::new())],
        false,
    )
}

struct PhantomFlight {
    params: Params,
    /// Point autour duquel il tourne : sa propre case tant qu'il n'a pas piqué, puis au-dessus de sa cible.
    anchor: Option<[f64; 3]>,
    distance: f64,
    height: f64,
    clockwise: f64,
    angle: f64,
    point: [f64; 3],
    swooping: bool,
    /// Ticks avant le prochain piqué, comptés pendant qu'il tourne.
    cooldown: u32,
    /// Vitesse et cap du vol plané (degrés, 0 vers +x).
    speed: f32,
    heading: f32,
}

impl PhantomFlight {
    fn new() -> Self {
        let params = Params::load();
        let mut rng = rand::thread_rng();
        Self {
            distance: draw(&mut rng, params.radius),
            height: draw(&mut rng, params.height_offset),
            clockwise: if rng.gen() { 1.0 } else { -1.0 },
            angle: 0.0,
            anchor: None,
            point: [0.0; 3],
            swooping: false,
            cooldown: 0,
            speed: START_SPEED,
            heading: rng.gen_range(-180.0..180.0),
            params,
        }
    }

    fn next_point(&mut self) {
        let anchor = self.anchor.unwrap_or_default();
        self.angle += self.clockwise * self.params.angle_change.to_radians();
        self.point = [
            anchor[0] + self.distance * self.angle.cos(),
            anchor[1] + self.height,
            anchor[2] + self.distance * self.angle.sin(),
        ];
    }

    /// Le point visé ce tick : la cible pendant un piqué, sinon le point du cercle.
    fn goal(&mut self, ctx: &mut ControlCtx, target: Option<PlayerSnapshot>) -> [f64; 3] {
        let mut rng = rand::thread_rng();
        let feet = ctx.base.position.map(f64::from);
        if self.anchor.is_none() {
            self.anchor = Some(feet.map(f64::floor));
            self.next_point();
        }
        if let Some(t) = target.filter(|_| !self.swooping && self.cooldown == 0) {
            // Piqué : le cercle suivant se fera au-dessus de la cible.
            self.swooping = true;
            let block = t.position.map(|v| f64::from(v).floor());
            self.anchor = Some([
                block[0],
                block[1] + draw(&mut rng, self.params.height_above_target).floor(),
                block[2],
            ]);
            ctx.memory.flight.push(FlightRequest::Sound(
                mc_rs_proto::packets::world::LevelSoundEvent::SWOOP,
            ));
        }
        if self.swooping {
            if let Some(t) = target {
                let t_feet = t.position.map(f64::from);
                if self.touches(ctx, t_feet) {
                    ctx.memory.flight.push(FlightRequest::Strike {
                        target: t.runtime_id,
                        damage: ctx.kind.attack_damage(),
                    });
                    self.end_swoop(SWOOP_REST_TICKS);
                } else {
                    // shortcut: le piqué ne s'arrête ni sur un coup reçu ni sur une collision horizontale (`swoop_attack`) ; à reprendre avec un harnais qui frappe le phantom pendant son piqué.
                    return t_feet;
                }
            } else {
                self.end_swoop(0);
            }
        }
        if self.cooldown > 0 {
            self.cooldown -= 1;
        }
        if rng.gen::<f64>() < self.params.height_chance {
            self.height = draw(&mut rng, self.params.height_offset);
        }
        if rng.gen::<f64>() < self.params.radius_chance {
            self.distance += self.params.radius_change;
            if self.distance > self.params.radius.1 {
                self.distance = self.params.radius.0;
                self.clockwise = -self.clockwise;
            }
        }
        let d = [0, 1, 2].map(|i| self.point[i] - feet[i]);
        if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < self.params.goal_radius.powi(2) {
            self.next_point();
        }
        // shortcut: pas de relèvement du point quand un bloc est sous le phantom ou au-dessus de lui ; à reprendre avec un harnais de phantom sous un plafond.
        self.point
    }

    /// Fin du piqué : retour au cercle, prochain piqué dans `rest` ticks.
    fn end_swoop(&mut self, rest: u32) {
        self.swooping = false;
        self.cooldown = rest;
        self.next_point();
    }

    /// Boîte du phantom élargie de `damage_reach` qui touche celle du joueur.
    fn touches(&self, ctx: &ControlCtx, target: [f64; 3]) -> bool {
        let (width, height) = ctx.kind.size();
        let reach = self.params.damage_reach;
        let half = f64::from(width) / 2.0 + reach + TARGET_WIDTH / 2.0;
        let feet = ctx.base.position.map(f64::from);
        (feet[0] - target[0]).abs() <= half
            && (feet[2] - target[2]).abs() <= half
            && feet[1] - reach <= target[1] + TARGET_HEIGHT
            && target[1] <= feet[1] + f64::from(height) + reach
    }

    /// Un tick de vol plané vers `goal`, avec les collisions.
    fn glide(&mut self, ctx: &mut ControlCtx, goal: [f64; 3]) {
        let base = &mut *ctx.base;
        let feet = base.position.map(f64::from);
        let (mut dx, dy, mut dz) = (goal[0] - feet[0], goal[1] - feet[1], goal[2] - feet[2]);
        if dx.hypot(dz) <= 1e-5 {
            // À la verticale exacte du point visé : le point est pris juste derrière lui, pour que le phantom parte
            // dans le sens de son cap, comme le piqué relevé sur BDS qui s'éloigne d'abord du joueur.
            let heading = f64::from(self.heading).to_radians();
            dx = -heading.cos() * 1e-3;
            dz = -heading.sin() * 1e-3;
        }
        let horizontal = dx.hypot(dz);
        if horizontal > 1e-5 {
            // Écart vertical retranché de l'horizontale : au-dessus de sa cible, le phantom s'en éloigne en
            // descendant avant de revenir sur elle.
            let scale = 1.0 - (dy * 0.7).abs() / horizontal;
            dx *= scale;
            dz *= scale;
            let horizontal = dx.hypot(dz);
            let length = horizontal.hypot(dy);
            let previous = self.heading;
            let wanted = dz.atan2(dx).to_degrees() as f32;
            let turn = wrap_degrees(wanted - self.heading).clamp(-TURN_STEP, TURN_STEP);
            self.heading = wrap_degrees(self.heading + turn);
            self.speed = if wrap_degrees(self.heading - previous).abs() < HELD_HEADING {
                approach(self.speed, MAX_SPEED, 0.005 * (MAX_SPEED / self.speed))
            } else {
                approach(self.speed, TURN_SPEED, 0.025)
            };
            let pitch = dy.atan2(horizontal);
            let heading = f64::from(self.heading).to_radians();
            let speed = f64::from(self.speed);
            let wanted = [
                speed * heading.cos() * (dx / length).abs(),
                speed * pitch.sin() * (dy / length).abs(),
                speed * heading.sin() * (dz / length).abs(),
            ];
            for (v, w) in base.velocity.iter_mut().zip(wanted) {
                *v += (w as f32 - *v) * STEERING;
            }
            base.pitch = -(pitch.to_degrees() as f32);
        }
        face_flight(
            base,
            f64::from(self.heading).to_radians().cos(),
            f64::from(self.heading).to_radians().sin(),
        );
        let (width, height) = ctx.kind.size();
        let wanted = base.velocity.map(f64::from);
        let result = crate::mob_physics::fly_with_collisions(
            ctx.chunk_cache,
            feet,
            f64::from(width),
            f64::from(height),
            wanted,
        );
        base.position = result.position.map(|value| value as f32);
        base.on_ground = result.on_ground;
        base.set_entity_flag(entity_flags::MOVING, result.moved != [0.0; 3]);
        let blocked_x = result.moved[0] != wanted[0];
        let blocked_z = result.moved[2] != wanted[2];
        for (axis, v) in base.velocity.iter_mut().enumerate() {
            *v = if result.moved[axis] == wanted[axis] {
                *v * AIR_DRAG
            } else {
                0.0
            };
        }
        if blocked_x || blocked_z {
            // Collision horizontale : demi-tour, vitesse de départ.
            self.heading = wrap_degrees(self.heading + 180.0);
            self.speed = START_SPEED;
        }
    }
}

impl Controller for PhantomFlight {
    fn control(&mut self, ctx: &mut ControlCtx) {
        let target = ctx
            .memory
            .target()
            .and_then(|id| ctx.players.iter().find(|p| p.runtime_id == id))
            .filter(|p| p.is_attackable())
            .cloned();
        let goal = self.goal(ctx, target);
        ctx.memory.move_target = Some(goal);
        self.glide(ctx, goal);
    }
}

fn wrap_degrees(angle: f32) -> f32 {
    let a = angle.rem_euclid(360.0);
    if a >= 180.0 {
        a - 360.0
    } else {
        a
    }
}

fn approach(value: f32, goal: f32, step: f32) -> f32 {
    if value < goal {
        (value + step).min(goal)
    } else {
        (value - step).max(goal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn params_come_from_the_vanilla_definition() {
        let p = Params::load();
        assert_eq!(p.goal_radius, 1.0);
        assert_eq!(p.height_offset, (-4.0, 5.0));
        assert_eq!(p.height_above_target, (20.0, 40.0));
        assert_eq!(p.radius, (5.0, 15.0));
    }

    #[test]
    fn wrap_and_approach() {
        assert_eq!(wrap_degrees(190.0), -170.0);
        assert_eq!(wrap_degrees(-190.0), 170.0);
        assert_eq!(approach(0.1, 1.8, 0.09), 0.19);
        assert_eq!(approach(0.3, 0.2, 0.025), 0.275);
    }
}

//! Controllers — traduisent la [`Memory`] en mouvement/rotation réels du mob.
//! Port de `server/.../ai/controller/` d'Allay (`WalkController`, `LookController`).

use super::{ControlCtx, Controller};
use crate::entity::EntityBase;

/// Yaw (degrés) depuis un vecteur direction horizontal — port exact
/// `MathUtils.getYawFromVector`.
pub fn yaw_from_vector(dx: f64, dz: f64) -> f64 {
    let length = dx * dx + dz * dz;
    if length == 0.0 {
        return 0.0;
    }
    let yaw = (-dx / length.sqrt()).asin().to_degrees();
    if -dz > 0.0 {
        180.0 - yaw
    } else if yaw.abs() < 1e-10 {
        0.0
    } else {
        yaw
    }
}

/// Pitch (degrés) depuis un vecteur direction 3D — port exact
/// `MathUtils.getPitchFromVector`.
pub fn pitch_from_vector(dx: f64, dy: f64, dz: f64) -> f64 {
    let length = dx * dx + dy * dy + dz * dz;
    if length == 0.0 {
        return 0.0;
    }
    let pitch = (-dy / length.sqrt()).asin().to_degrees();
    if pitch.abs() < 1e-10 {
        0.0
    } else {
        pitch
    }
}

/// Marche au sol : demande à la physique d'avancer vers le waypoint courant (`Memory::walk`) et de
/// sauter quand il est plus haut qu'une marche. La vitesse, l'inertie et les collisions sont celles
/// de `mob_physics::travel`, au tick de jeu.
///
/// Saut (relevé sur BDS 1.26.66.1, zombie devant un mur d'un bloc et devant six couches de neige) :
/// le saut part au tick où le centre du mob est à moins d'un bloc du waypoint surélevé, avant le
/// contact, comme le `MoveControl` de Java (`dy > marche` et distance² < max(1, largeur)).
/// En approche du dernier waypoint, la vitesse visée tombe de moitié (vache qui finit sa balade :
/// 0,086 puis 0,043 bloc par tick sur le dernier demi-bloc).
#[derive(Default)]
pub struct WalkController;

impl WalkController {
    pub fn new() -> Self {
        Self
    }
}

/// Distance au dernier waypoint sous laquelle la marche ralentit.
const ARRIVAL_SLOWDOWN_DIST: f64 = 0.5;

impl Controller for WalkController {
    fn control(&mut self, ctx: &mut ControlCtx) {
        ctx.memory.walk = None;
        ctx.memory.jump = std::mem::take(&mut ctx.memory.leap);
        let Some(end) = ctx.memory.move_dir_end else {
            return;
        };
        let base = &*ctx.base;
        let dx = end[0] - base.position[0] as f64;
        let dz = end[2] - base.position[2] as f64;
        let h2 = dx * dx + dz * dz;
        let h = h2.sqrt();
        if h < 0.01 {
            return;
        }
        let mut speed = ctx.memory.movement_speed;
        if !ctx.memory.has_next_node() && h < ARRIVAL_SLOWDOWN_DIST {
            speed *= 0.5;
        }
        ctx.memory.walk = Some(crate::mob_physics::WalkIntent {
            dir_x: (dx / h) as f32,
            dir_z: (dz / h) as f32,
            speed,
        });
        let (width, _) = ctx.kind.size();
        let dy = end[1] - base.position[1] as f64;
        // L'araignée de BDS ne saute pas devant un mur : elle y monte dès le contact (`mob_entities`).
        if base.on_ground
            && !ctx.kind.can_climb()
            && dy > crate::mob_physics::STEP_HEIGHT
            && h2 < f64::from(width).max(1.0)
        {
            ctx.memory.jump = true;
        }
    }
}

/// Vol 3D : déplace le mob directement vers `memory.move_target` en 3 dimensions
/// (sans route ni gravité) et l'oriente vers son mouvement. Pour les volants.
#[derive(Default)]
pub struct FlyController;

impl FlyController {
    pub fn new() -> Self {
        Self
    }
}

impl Controller for FlyController {
    fn control(&mut self, ctx: &mut ControlCtx) {
        let Some(target) = ctx.memory.move_target else {
            ctx.base.velocity = [0.0, 0.0, 0.0];
            return;
        };
        let base = &mut *ctx.base;
        let [dx, dy, dz] = flight_offset(base, target);
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if dist < 0.3 {
            base.velocity = [0.0, 0.0, 0.0];
            return;
        }
        // `movement_speed` en blocs par tick de jeu.
        let f = (ctx.memory.movement_speed as f64 / dist).min(1.0);
        base.velocity = [(dx * f) as f32, (dy * f) as f32, (dz * f) as f32];
        // Orientation vers la direction de vol.
        face_flight(base, dx, dz);
        base.pitch = pitch_from_vector(dx, dy, dz) as f32;
    }
}

pub(super) fn flight_offset(base: &EntityBase, target: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| target[i] - f64::from(base.position[i]))
}

pub(super) fn face_flight(base: &mut EntityBase, dx: f64, dz: f64) {
    base.yaw = yaw_from_vector(dx, dz) as f32;
    base.body_yaw = base.yaw;
    base.head_yaw = base.yaw;
}

/// Oriente le mob : `look_at_route` aligne le corps sur la direction de marche,
/// `look_at_target` aligne la tête/le pitch sur la cible de regard. Port
/// `LookController`.
pub struct LookController {
    look_at_target: bool,
    look_at_route: bool,
}

impl LookController {
    pub fn new(look_at_target: bool, look_at_route: bool) -> Self {
        Self {
            look_at_target,
            look_at_route,
        }
    }
}

impl Controller for LookController {
    fn control(&mut self, ctx: &mut ControlCtx) {
        let pos = ctx.base.position;
        let (x, y, z) = (pos[0] as f64, pos[1] as f64, pos[2] as f64);
        let mut body_yaw = ctx.base.yaw as f64;
        let mut head_yaw = ctx.base.head_yaw as f64;
        let mut pitch = ctx.base.pitch as f64;

        if self.look_at_route && ctx.memory.has_move_direction() {
            if let Some(end) = ctx.memory.move_dir_end {
                let (rx, ry, rz) = (end[0] - x, end[1] - y, end[2] - z);
                body_yaw = yaw_from_vector(rx, rz);
                if !self.look_at_target {
                    head_yaw = body_yaw;
                    pitch = pitch_from_vector(rx, ry, rz);
                }
            }
        }

        if self.look_at_target {
            let eye = y + eye_height(ctx.kind) as f64;
            if let Some(target) = ctx.memory.look_target {
                let (tx, ty, tz) = (target[0] - x, target[1] - eye, target[2] - z);
                pitch = pitch_from_vector(tx, ty, tz);
                head_yaw = yaw_from_vector(tx, tz);
                body_yaw = head_yaw;
            } else {
                // Regard au repos, ou retour de la tête vers le corps : au plus HEAD_TURN_SPEED degrés par
                // tick, jamais plus de MAX_HEAD_OFFSET degrés du corps.
                let (wanted, wanted_pitch) = match ctx.memory.idle_look {
                    Some(point) => {
                        let (tx, ty, tz) = (point[0] - x, point[1] - eye, point[2] - z);
                        (yaw_from_vector(tx, tz), pitch_from_vector(tx, ty, tz))
                    }
                    None => (body_yaw, 0.0),
                };
                head_yaw = approach_angle(head_yaw, wanted, HEAD_TURN_SPEED);
                let offset =
                    wrap_degrees(head_yaw - body_yaw).clamp(-MAX_HEAD_OFFSET, MAX_HEAD_OFFSET);
                head_yaw = (body_yaw + offset).rem_euclid(360.0);
                pitch = wanted_pitch;
            }
        }

        ctx.base.yaw = body_yaw as f32;
        ctx.base.body_yaw = body_yaw as f32;
        ctx.base.head_yaw = head_yaw as f32;
        ctx.base.pitch = pitch as f32;
    }
}

/// Vitesse de rotation de la tête, en degrés par tick de jeu. Relevé sur BDS 1.26.66.1 : la tête d'une
/// vache au repos revient vers son corps par pas de 9,8 à 9,9 degrés (octets d'angle).
const HEAD_TURN_SPEED: f64 = 10.0;
/// Écart maximal entre la tête et le corps. Relevé sur BDS : 74,5 degrés au plus (corps à 324,8, tête à
/// 250,3) sur 30 s d'une vache au repos.
const MAX_HEAD_OFFSET: f64 = 75.0;

/// Angle ramené dans ]-180, 180].
fn wrap_degrees(angle: f64) -> f64 {
    let a = angle.rem_euclid(360.0);
    if a > 180.0 {
        a - 360.0
    } else {
        a
    }
}

/// `from` tourné vers `to` d'au plus `step` degrés, par le plus court chemin.
fn approach_angle(from: f64, to: f64, step: f64) -> f64 {
    let delta = wrap_degrees(to - from).clamp(-step, step);
    (from + delta).rem_euclid(360.0)
}

/// Hauteur des yeux approximative d'un mob (≈ 0.9 × hauteur de hitbox).
pub(crate) fn eye_height(kind: crate::mob_entities::MobKind) -> f32 {
    let (_w, h) = kind.size();
    h * 0.9
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_turns_by_steps_through_the_short_way() {
        // 350° vers 20° : on passe par 0, pas par 180.
        assert!((approach_angle(350.0, 20.0, HEAD_TURN_SPEED) - 0.0).abs() < 1e-9);
        assert!((approach_angle(0.0, 5.0, HEAD_TURN_SPEED) - 5.0).abs() < 1e-9);
        assert!((wrap_degrees(-250.0) - 110.0).abs() < 1e-9);
    }

    #[test]
    fn yaw_faces_positive_z_as_zero() {
        // Direction +Z (sud) → yaw 0 (convention Bedrock/Allay).
        assert!(yaw_from_vector(0.0, 1.0).abs() < 1e-6);
    }

    #[test]
    fn yaw_faces_negative_x() {
        // Direction -X → yaw 90.
        assert!((yaw_from_vector(-1.0, 0.0) - 90.0).abs() < 1e-6);
    }

    #[test]
    fn pitch_down_is_positive() {
        // Regarder vers le bas (dy < 0) → pitch positif.
        assert!(pitch_from_vector(0.0, -1.0, 0.0) > 0.0);
    }
}

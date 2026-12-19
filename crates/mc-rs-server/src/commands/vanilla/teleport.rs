//! `/teleport` (`/tp`) et `/spreadplayers`.

use mc_rs_command::{ArgValue, ParsedCommand};

use super::{addr_of, fmt2, name_of, notify, targets, Env};
use crate::commands::context::CommandCx;
use crate::world::block_registry::BLOCKS;

/// Horizontal limit of the world: BDS 1.26.70.3 brings `x` and `z` back to it (`/tp @s 30000001 200 0` lands at
/// 30000000, suite `commandes-tp`); the height has no limit.
const WORLD_LIMIT: f64 = 30_000_000.0;

/// A yaw brought back to `[-180, 180)`, as BDS 1.26.70.3 sends it (`/tp @s ~ ~ ~ 190`: -170, suite `commandes-tp`).
fn wrap_yaw(yaw: f32) -> f32 {
    (yaw + 180.0).rem_euclid(360.0) - 180.0
}

/// Rotation `[lacet, tangage]` qui regarde `target` depuis `eyes`.
pub fn look_at(eyes: [f64; 3], target: [f64; 3]) -> [f32; 2] {
    let dx = target[0] - eyes[0];
    let dy = target[1] - eyes[1];
    let dz = target[2] - eyes[2];
    let horizontal = (dx * dx + dz * dz).sqrt();
    let yaw = (-dx).atan2(dz).to_degrees();
    let pitch = -dy.atan2(horizontal).to_degrees();
    // `+ 0.0` turns -0 into 0, as BDS sends it.
    [wrap_yaw(yaw as f32) + 0.0, pitch as f32 + 0.0]
}

/// Angle d'un argument `value` (relatif à `base` avec `~`).
fn angle(parsed: &ParsedCommand, name: &str, base: f32) -> Option<f32> {
    match parsed.get(name)? {
        ArgValue::Value { value, relative } => Some(if *relative { base + value } else { *value }),
        ArgValue::Float(v) => Some(*v),
        ArgValue::Int(v) => Some(*v as f32),
        _ => None,
    }
}

/// Le bloc (pieds et tête) laisse passer une entité.
fn is_clear(env: &Env<'_>, feet: [f64; 3]) -> bool {
    let x = feet[0].floor() as i32;
    let y = feet[1].floor() as i32;
    let z = feet[2].floor() as i32;
    env.rt.world_block_at(x, y, z) == BLOCKS.air && env.rt.world_block_at(x, y + 1, z) == BLOCKS.air
}

fn coords_text(feet: [f64; 3]) -> String {
    format!("{}, {}, {}", fmt2(feet[0]), fmt2(feet[1]), fmt2(feet[2]))
}

/// `/teleport` : toutes les surcharges du catalogue de BDS.
pub fn teleport(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    // Victimes : l'argument `victim`, sinon l'exécutant.
    let victims = match parsed.target("victim") {
        Some(target) => match targets(env, cx, target) {
            Some(found) => found,
            None => return,
        },
        None => match super::self_entity(env, cx) {
            Some(entity) => vec![entity],
            None => {
                cx.out.error("commands.generic.noTargetMatch", Vec::new());
                return;
            }
        },
    };
    let check_blocks = parsed.bool_enum("checkForBlocks").unwrap_or(false);

    // Destination : une entité, ou des coordonnées.
    if let Some(ArgValue::Target(dest)) = parsed.get("destination") {
        let Some(found) = targets(env, cx, dest) else {
            return;
        };
        if found.len() > 1 {
            cx.out.error("commands.generic.tooManyTargets", Vec::new());
            return;
        }
        let Some(destination) = found.into_iter().next() else {
            return;
        };
        let feet = destination.position.map(f64::from);
        let dest_name = name_of(&destination);
        let mut moved = Vec::new();
        for victim in &victims {
            if check_blocks && !is_clear(env, feet) {
                cx.out.error(
                    "commands.tp.safeTeleportFail",
                    vec![name_of(victim), dest_name.clone()],
                );
                continue;
            }
            // The victim takes the yaw of the destination and looks straight ahead (`/tp @s @s` after
            // `/tp @s ~ ~ ~ 30 45` gives 30, 0 on BDS 1.26.70.3, suite `commandes-tp`).
            if env.rt.teleport_entity(
                victim.id,
                feet,
                Some([wrap_yaw(destination.rotation[0]), 0.0]),
                Some(destination.dimension),
            ) {
                if let Some(addr) = addr_of(env, victim) {
                    notify(
                        env,
                        addr,
                        "commands.tp.successVictim",
                        std::slice::from_ref(&dest_name),
                    );
                }
                moved.push(name_of(victim));
            }
        }
        // BDS 1.26.70.3 names every victim in one answer and counts the destination too (`/tp @e[type=cow] @s` with
        // two cows: "Cow, Cow", 3; suite `commandes-tp`).
        if !moved.is_empty() {
            let count = moved.len() as u32 + 1;
            cx.out
                .success("commands.tp.success", vec![moved.join(", "), dest_name]);
            cx.out.count(count);
        }
        return;
    }

    let Some(coords) = parsed.coords("destination") else {
        return;
    };
    let mut feet = coords.resolve_centered(cx.origin.anchor_position(), cx.origin.rotation);
    feet[0] = feet[0].clamp(-WORLD_LIMIT, WORLD_LIMIT);
    feet[2] = feet[2].clamp(-WORLD_LIMIT, WORLD_LIMIT);
    // BDS keeps positions in 32-bit floats: 29999999.9 is answered as 30000000.00.
    let feet = feet.map(|v| f64::from(v as f32));
    // Where to look: `facing <position>` or `facing <entity>`. BDS 1.26.70.3 looks from the feet of the victim at the
    // feet of an entity (suite `commandes-tp`, harnesses `teleport-12` and `teleport-13`).
    let look_target = if let Some(position) = super::position(cx, parsed, "lookAtPosition") {
        Some(position)
    } else if let Some(target) = parsed.target("lookAtEntity") {
        let Some(found) = targets(env, cx, target) else {
            return;
        };
        let Some(entity) = found.first() else {
            return;
        };
        Some(entity.position.map(f64::from))
    } else {
        None
    };
    let mut moved = Vec::new();
    for victim in &victims {
        let rotation = match look_target {
            Some(target) => Some(look_at(feet, target)),
            None => {
                let yaw = angle(parsed, "yRot", victim.rotation[0]);
                let pitch = angle(parsed, "xRot", victim.rotation[1]);
                match (yaw, pitch) {
                    (None, None) => None,
                    // A given pitch stops at 89 (`-100` gives -89), `facing` reaches 90.
                    (yaw, pitch) => Some([
                        wrap_yaw(yaw.unwrap_or(victim.rotation[0])),
                        pitch.unwrap_or(victim.rotation[1]).clamp(-89.0, 89.0),
                    ]),
                }
            }
        };
        if check_blocks && !is_clear(env, feet) {
            cx.out.error(
                "commands.tp.safeTeleportFail",
                vec![name_of(victim), coords_text(feet)],
            );
            continue;
        }
        if !env
            .rt
            .teleport_entity(victim.id, feet, rotation, Some(cx.origin.dimension))
        {
            continue;
        }
        if let Some(addr) = addr_of(env, victim) {
            notify(env, addr, "commands.tp.successVictim", &[coords_text(feet)]);
        }
        moved.push(name_of(victim));
    }
    if !moved.is_empty() {
        let [x, y, z] = feet.map(fmt2);
        cx.out.success(
            "commands.tp.success.coordinates",
            vec![moved.join(", "), x, y, z],
        );
    }
    cx.out.count(moved.len() as u32);
}

// --- /spreadplayers ---

/// Itérations maximales de l'écartement (vanilla `SpreadPlayersCommand`).
const SPREAD_ITERATIONS: usize = 10_000;
/// Plancher du monde (surface de l'Overworld).
const MIN_BUILD_HEIGHT: i32 = -64;

#[derive(Clone, Copy, Default)]
struct Spot {
    x: f64,
    z: f64,
}

impl Spot {
    fn dist(&self, other: &Spot) -> f64 {
        ((self.x - other.x).powi(2) + (self.z - other.z).powi(2)).sqrt()
    }

    fn randomize(&mut self, env: &mut Env<'_>, bounds: [f64; 4]) {
        self.x = random_between(env, bounds[0], bounds[2]);
        self.z = random_between(env, bounds[1], bounds[3]);
    }

    /// Ramène le point dans les bornes ; vrai s'il a bougé.
    fn clamp(&mut self, bounds: [f64; 4]) -> bool {
        let before = (self.x, self.z);
        self.x = self.x.clamp(bounds[0], bounds[2]);
        self.z = self.z.clamp(bounds[1], bounds[3]);
        before != (self.x, self.z)
    }

    /// Hauteur où poser l'entité : premier bloc plein sous deux blocs d'air, en descendant depuis
    /// `max_height` (vanilla `Position.getSpawnY`).
    fn spawn_y(&self, env: &Env<'_>, max_height: i32) -> i32 {
        let x = self.x.floor() as i32;
        let z = self.z.floor() as i32;
        let air = |y: i32| env.rt.world_block_at(x, y, z) == BLOCKS.air;
        let mut y = max_height + 1;
        let mut above = air(y + 1);
        let mut here = air(y);
        while y > MIN_BUILD_HEIGHT {
            y -= 1;
            let below = air(y);
            if !below && here && above {
                return y + 1;
            }
            above = here;
            here = below;
        }
        max_height + 1
    }

    /// Le sol n'est ni un liquide ni du feu (vanilla `Position.isSafe`).
    fn is_safe(&self, env: &Env<'_>, max_height: i32) -> bool {
        let y = self.spawn_y(env, max_height) - 1;
        if y >= max_height {
            return false;
        }
        let block = env
            .rt
            .world_block_at(self.x.floor() as i32, y, self.z.floor() as i32);
        let name = BLOCKS.name_for(block).unwrap_or_default();
        !matches!(
            name,
            "minecraft:water"
                | "minecraft:flowing_water"
                | "minecraft:lava"
                | "minecraft:flowing_lava"
                | "minecraft:fire"
                | "minecraft:soul_fire"
        )
    }
}

fn random_between(env: &mut Env<'_>, min: f64, max: f64) -> f64 {
    if min >= max {
        return min;
    }
    let fraction = env.rt.random_index(1 << 24) as f64 / f64::from(1u32 << 24);
    min + fraction * (max - min)
}

/// `/spreadplayers <x> <z> <écart> <portée> <cibles> [hauteur max]`.
pub fn spreadplayers(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let origin = cx.origin.position;
    let axis = |name: &str, base: f64| match parsed.get(name) {
        Some(ArgValue::Value { value, relative }) => {
            let v = f64::from(*value);
            Some(if *relative { base + v } else { v })
        }
        _ => parsed.float(name).map(f64::from),
    };
    let (Some(cx_pos), Some(cz_pos)) = (axis("x", origin[0]), axis("z", origin[2])) else {
        return;
    };
    let spread = f64::from(parsed.float("spreadDistance").unwrap_or(0.0));
    let range = f64::from(parsed.float("maxRange").unwrap_or(0.0));
    if spread < 0.0 {
        cx.out.error(
            "commands.generic.num.tooSmall",
            vec![fmt2(spread), fmt2(0.0)],
        );
        return;
    }
    if range < spread + 1.0 {
        cx.out.error(
            "commands.generic.num.tooSmall",
            vec![fmt2(range), fmt2(spread + 1.0)],
        );
        return;
    }
    let max_height = axis("maxHeight", origin[1])
        .map(|h| h.floor() as i32)
        .unwrap_or(320);
    let Some(found) = parsed.target("victim").and_then(|t| targets(env, cx, t)) else {
        return;
    };
    let bounds = [
        cx_pos - range,
        cz_pos - range,
        cx_pos + range,
        cz_pos + range,
    ];
    let mut spots = vec![Spot::default(); found.len()];
    for spot in &mut spots {
        spot.randomize(env, bounds);
    }
    let mut min_distance = f64::MAX;
    let mut iteration = 0;
    let mut moved = true;
    while iteration < SPREAD_ITERATIONS && moved {
        moved = false;
        min_distance = f64::MAX;
        for k in 0..spots.len() {
            let mut push = Spot::default();
            let mut close = 0;
            for l in 0..spots.len() {
                if k == l {
                    continue;
                }
                let distance = spots[k].dist(&spots[l]);
                min_distance = min_distance.min(distance);
                if distance < spread {
                    close += 1;
                    push.x += spots[l].x - spots[k].x;
                    push.z += spots[l].z - spots[k].z;
                }
            }
            if close > 0 {
                push.x /= f64::from(close);
                push.z /= f64::from(close);
                let length = (push.x * push.x + push.z * push.z).sqrt();
                if length > 0.0 {
                    spots[k].x -= push.x / length;
                    spots[k].z -= push.z / length;
                } else {
                    spots[k].randomize(env, bounds);
                }
                moved = true;
            }
            if spots[k].clamp(bounds) {
                moved = true;
            }
        }
        if !moved {
            for spot in spots.iter_mut() {
                if !spot.is_safe(env, max_height) {
                    spot.randomize(env, bounds);
                    moved = true;
                }
            }
        }
        iteration += 1;
    }
    if min_distance == f64::MAX {
        min_distance = 0.0;
    }
    if iteration >= SPREAD_ITERATIONS {
        cx.out.error(
            "commands.spreadplayers.failure.players",
            vec![
                found.len().to_string(),
                fmt2(cx_pos),
                fmt2(cz_pos),
                fmt2(min_distance),
            ],
        );
        return;
    }
    for (entity, spot) in found.iter().zip(&spots) {
        let feet = [
            spot.x.floor() + 0.5,
            f64::from(spot.spawn_y(env, max_height)),
            spot.z.floor() + 0.5,
        ];
        env.rt.teleport_entity(entity.id, feet, None, None);
    }
    cx.out.success(
        "commands.spreadplayers.success.players",
        vec![found.len().to_string(), fmt2(cx_pos), fmt2(cz_pos)],
    );
    cx.out.count(found.len() as u32);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn look_at_follows_bedrock_angles() {
        // Vers +X : lacet −90 ; vers +Z : 0 ; vers le haut : tangage −90.
        let [yaw, pitch] = look_at([0.0, 0.0, 0.0], [5.0, 0.0, 0.0]);
        assert!((yaw + 90.0).abs() < 1e-4 && pitch.abs() < 1e-4);
        let [yaw, _] = look_at([0.0, 0.0, 0.0], [0.0, 0.0, 5.0]);
        assert!(yaw.abs() < 1e-4);
        let [_, pitch] = look_at([0.0, 0.0, 0.0], [0.0, 5.0, 0.0]);
        assert!((pitch + 90.0).abs() < 1e-4);
    }

    // Expected values: the MovePlayer packets of BDS 1.26.70.3 (suite `commandes-tp`, harnesses `teleport-12` and
    // `teleport-13`).
    #[test]
    fn rotations_follow_bds() {
        assert_eq!(look_at([0.5, 200.0, 0.5], [0.5, 200.0, 0.5]), [0.0, 0.0]);
        assert_eq!(
            look_at([0.5, 200.0, 0.5], [0.5, 200.0, -0.5]),
            [-180.0, 0.0]
        );
        assert_eq!(look_at([0.5, 200.0, 0.5], [0.5, 200.001, 0.5])[1], -90.0);
        assert_eq!(
            [
                wrap_yaw(180.0),
                wrap_yaw(190.0),
                wrap_yaw(400.0),
                wrap_yaw(-720.0)
            ],
            [-180.0, -170.0, 40.0, 0.0]
        );
    }
}

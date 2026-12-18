//! Physique des mobs, un pas par tick de jeu (20 par seconde).
//!
//! Constantes relevées sur BDS 1.26.66.1 (positions des `MoveActorDelta`, tick par tick, captures de
//! `bds-capture scenario` ; méthode et chiffres dans `dev-docs/18-MOB-AI.md`) :
//!
//! - chute : `vy = (vy - 0,08) × 0,98` après le déplacement (vache lâchée de 10 blocs : -0,078,
//!   -0,155, -0,230… au bloc près) ;
//! - marche : la vitesse horizontale suit `v = 0,546 × v + 0,98 × s²`, `s` étant la vitesse de marche
//!   (attribut `minecraft:movement` × `speed_multiplier` du comportement), soit une vitesse de croisière
//!   de `0,98 × s² / 0,454` blocs par tick (zombie 0,114, vache qui erre 0,086, creeper 0,135) ;
//! - démarrage : `s` monte de 10 % de sa valeur visée par tick (pleine vitesse en 10 ticks) ;
//! - recul : vitesse posée à 0,4 à l'horizontale et 0,4 à la verticale, puis la même physique ;
//! - saut : 0,42 vers le haut, demandé par `WalkController` un bloc avant une marche trop haute
//!   (zombie devant un mur d'un bloc : le saut part avant le contact) ;
//! - frottement : `bloc × 0,91` au sol (0,6 × 0,91 = 0,546 sur la pierre), 0,91 en l'air.
//!
//! Le déplacement et ses collisions sont le port de PMMP `Entity::move` (boîtes de collision de chaque
//! état de bloc, `projectile::ray::collision_boxes`, marche automatique comprise).

use crate::block::families::scaffolding;
use crate::projectile::ray::{collision_boxes, Aabb};
use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;

pub const GRAVITY: f32 = 0.08;
pub const VERTICAL_DRAG: f32 = 0.98;
const SLOW_FALLING_GRAVITY: f32 = 0.01;
/// Frottement de l'air, et facteur appliqué au frottement du bloc au sol.
pub const AIR_FRICTION: f32 = 0.91;
pub const DEFAULT_BLOCK_FRICTION: f32 = 0.6;
/// Part de l'entrée de marche gardée à chaque tick (`xxa`/`zza` × 0,98).
const INPUT_DAMPING: f32 = 0.98;
/// Accélération en l'air, par unité de vitesse de marche.
const AIR_ACCELERATION: f32 = 0.02;
/// Fraction de la vitesse visée gagnée (ou perdue) par tick.
pub const SPEED_RAMP: f32 = 0.1;
pub const JUMP_VELOCITY: f32 = 0.42;
/// Plafond de la vitesse verticale donnée par un recul.
pub const KNOCKBACK_VERTICAL_LIMIT: f32 = 0.4;
/// Hauteur franchie sans sauter. Sur BDS, un zombie monte une dalle (0,5) sans sauter et saute pour
/// six couches de neige (0,75) : la valeur est entre les deux ; 0,6 est celle de PMMP pour le joueur.
pub const STEP_HEIGHT: f64 = 0.6;

/// Frottement d'un bloc (`Block::getFrictionFactor` de PMMP).
pub fn block_friction(runtime_id: u32) -> f32 {
    match BLOCKS.name_for(runtime_id).unwrap_or("") {
        "minecraft:ice" | "minecraft:packed_ice" | "minecraft:frosted_ice" => 0.98,
        "minecraft:blue_ice" => 0.989,
        "minecraft:slime" => 0.8,
        _ => DEFAULT_BLOCK_FRICTION,
    }
}

/// Demande de marche posée par l'IA pour le tick : direction horizontale (normée) et vitesse visée.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WalkIntent {
    pub dir_x: f32,
    pub dir_z: f32,
    pub speed: f32,
}

/// État de mouvement propre à un mob, gardé d'un tick à l'autre.
#[derive(Debug, Clone, Copy, Default)]
pub struct MotionState {
    /// Vitesse de marche courante, qui rejoint la vitesse visée par paliers de [`SPEED_RAMP`].
    pub walk_speed: f32,
    /// Le dernier déplacement a été arrêté par un obstacle à l'horizontale.
    pub horizontal_collision: bool,
}

/// Fait monter ou descendre la vitesse de marche vers `target`.
pub fn ramp_speed(current: f32, target: f32) -> f32 {
    let step = SPEED_RAMP * current.max(target);
    if current < target {
        (current + step).min(target)
    } else {
        (current - step).max(target)
    }
}

/// Résultat d'un déplacement avec collisions.
#[derive(Debug, Clone, Copy)]
pub struct MoveOutcome {
    pub position: [f64; 3],
    /// Déplacement réellement appliqué.
    pub moved: [f64; 3],
    pub on_ground: bool,
    pub horizontal_collision: bool,
    pub vertical_collision: bool,
}

/// Boîtes de collision des blocs qui touchent `area`, en coordonnées du monde (PMMP
/// `World::getBlockCollisionBoxes`, une couche de plus en dessous pour les clôtures et les murs).
fn block_boxes(cache: &mut ChunkCache, area: &Aabb, player: Option<PlayerContext>) -> Vec<Aabb> {
    let min = [
        area.min[0].floor() as i32,
        area.min[1].floor() as i32 - 1,
        area.min[2].floor() as i32,
    ];
    let max = [
        area.max[0].floor() as i32,
        area.max[1].floor() as i32,
        area.max[2].floor() as i32,
    ];
    let mut out = Vec::new();
    for x in min[0]..=max[0] {
        for z in min[2]..=max[2] {
            if !cache.is_loaded(x, z) {
                // Chunk absent : mur plein, le mob ne sort pas du terrain connu.
                for y in min[1]..=max[1] {
                    out.push(Aabb::new(
                        [x as f64, y as f64, z as f64],
                        [x as f64 + 1.0, y as f64 + 1.0, z as f64 + 1.0],
                    ));
                }
                continue;
            }
            for y in min[1]..=max[1] {
                let id = cache.get_block(x, y, z);
                if id == BLOCKS.air {
                    continue;
                }
                let origin = [x as f64, y as f64, z as f64];
                if let Some(player) = player {
                    if scaffolding::is_scaffolding(id) {
                        if player.stands_on_scaffolding(y) {
                            out.extend(
                                SCAFFOLDING_STABLE
                                    .iter()
                                    .map(|b| b.offset(origin))
                                    .filter(|b| b.intersects(area)),
                            );
                        }
                        continue;
                    }
                }
                for b in collision_boxes(id) {
                    let world = b.offset(origin);
                    if world.intersects(area) {
                        out.push(world);
                    }
                }
            }
        }
    }
    out
}

/// Chevauchement toléré entre une boîte et un bloc qu'elle touche. Les positions des entités sont gardées en
/// `f32` : une araignée arrêtée contre un mur en x = -190 repart avec un bord à -189,999997, dans le mur, et
/// le mur cessait de compter pour elle (elle le traversait au tick suivant). Le bloc compte encore tant que le
/// chevauchement reste sous ce seuil, et la boîte en ressort ; sur les autres axes, un chevauchement aussi
/// faible ne compte pas comme un contact.
// shortcut: seuil qui couvre l'arrondi des f32 jusqu'à 16 000 blocs de l'origine, à retirer quand les positions passeront en f64.
const CONTACT_EPSILON: f64 = 1e-3;

fn x_offset(block: &Aabb, moving: &Aabb, mut dx: f64) -> f64 {
    if moving.max[1] <= block.min[1] + CONTACT_EPSILON
        || moving.min[1] >= block.max[1] - CONTACT_EPSILON
    {
        return dx;
    }
    if moving.max[2] <= block.min[2] + CONTACT_EPSILON
        || moving.min[2] >= block.max[2] - CONTACT_EPSILON
    {
        return dx;
    }
    if dx > 0.0 && moving.max[0] <= block.min[0] + CONTACT_EPSILON {
        dx = dx.min(block.min[0] - moving.max[0]);
    } else if dx < 0.0 && moving.min[0] >= block.max[0] - CONTACT_EPSILON {
        dx = dx.max(block.max[0] - moving.min[0]);
    }
    dx
}

fn y_offset(block: &Aabb, moving: &Aabb, mut dy: f64) -> f64 {
    if moving.max[0] <= block.min[0] + CONTACT_EPSILON
        || moving.min[0] >= block.max[0] - CONTACT_EPSILON
    {
        return dy;
    }
    if moving.max[2] <= block.min[2] + CONTACT_EPSILON
        || moving.min[2] >= block.max[2] - CONTACT_EPSILON
    {
        return dy;
    }
    if dy > 0.0 && moving.max[1] <= block.min[1] + CONTACT_EPSILON {
        dy = dy.min(block.min[1] - moving.max[1]);
    } else if dy < 0.0 && moving.min[1] >= block.max[1] - CONTACT_EPSILON {
        dy = dy.max(block.max[1] - moving.min[1]);
    }
    dy
}

fn z_offset(block: &Aabb, moving: &Aabb, mut dz: f64) -> f64 {
    if moving.max[0] <= block.min[0] + CONTACT_EPSILON
        || moving.min[0] >= block.max[0] - CONTACT_EPSILON
    {
        return dz;
    }
    if moving.max[1] <= block.min[1] + CONTACT_EPSILON
        || moving.min[1] >= block.max[1] - CONTACT_EPSILON
    {
        return dz;
    }
    if dz > 0.0 && moving.max[2] <= block.min[2] + CONTACT_EPSILON {
        dz = dz.min(block.min[2] - moving.max[2]);
    } else if dz < 0.0 && moving.min[2] >= block.max[2] - CONTACT_EPSILON {
        dz = dz.max(block.max[2] - moving.min[2]);
    }
    dz
}

/// Applique `wanted` à la boîte `bb` contre `boxes`, axe Y puis X puis Z (PMMP `Entity::move`).
fn clip(bb: Aabb, boxes: &[Aabb], wanted: [f64; 3]) -> (Aabb, [f64; 3]) {
    let mut d = wanted;
    for b in boxes {
        d[1] = y_offset(b, &bb, d[1]);
    }
    let mut bb = bb.offset([0.0, d[1], 0.0]);
    for b in boxes {
        d[0] = x_offset(b, &bb, d[0]);
    }
    bb = bb.offset([d[0], 0.0, 0.0]);
    for b in boxes {
        d[2] = z_offset(b, &bb, d[2]);
    }
    bb = bb.offset([0.0, 0.0, d[2]]);
    (bb, d)
}

/// Déplace une boîte de `width` × `height` posée en `feet` de `wanted`, avec collisions et marche
/// automatique (port de PMMP `Entity::move`, sans `ySize`).
pub fn move_with_collisions(
    cache: &mut ChunkCache,
    feet: [f64; 3],
    width: f64,
    height: f64,
    on_ground: bool,
    wanted: [f64; 3],
) -> MoveOutcome {
    resolve_movement(
        cache,
        feet,
        width,
        height,
        on_ground,
        wanted,
        STEP_HEIGHT,
        None,
    )
}

/// What the scaffolding a player moves through depends on (vanilla `EntityCollisionContext`): the height of its feet
/// before the move and whether it descends (sneak key held).
#[derive(Debug, Clone, Copy)]
pub struct PlayerContext {
    pub feet_y: f64,
    pub descending: bool,
}

impl PlayerContext {
    /// Vanilla `ScaffoldingBlock.getCollisionShape`: a player that does not descend stands on a scaffolding block whose
    /// top is under its feet (`isAbove`); otherwise it passes through. Vanilla's margin is 1e-5, under the rounding of
    /// the f32 positions of mc-rs ([`CONTACT_EPSILON`]): a player standing on the top would fall through it.
    fn stands_on_scaffolding(self, block_y: i32) -> bool {
        !self.descending && self.feet_y > block_y as f64 + 1.0 - CONTACT_EPSILON
    }
}

/// Vanilla `ScaffoldingBlock.STABLE_SHAPE`: the top board, two pixels thick, and the four corner posts. BDS 1.26.70.3
/// gives scaffolding no collision box of its own (Allay's dump of `collisionShape`), and a player stands on its top
/// and walks through its sides as in Java (suite `echafaudage-mouvement`).
const SCAFFOLDING_STABLE: [Aabb; 5] = [
    Aabb::new([0.0, 0.875, 0.0], [1.0, 1.0, 1.0]),
    Aabb::new([0.0, 0.0, 0.0], [0.125, 1.0, 0.125]),
    Aabb::new([0.875, 0.0, 0.0], [1.0, 1.0, 0.125]),
    Aabb::new([0.0, 0.0, 0.875], [0.125, 1.0, 1.0]),
    Aabb::new([0.875, 0.0, 0.875], [1.0, 1.0, 1.0]),
];

/// [`move_with_collisions`] for a player, whose collisions with scaffolding depend on it ([`PlayerContext`]).
pub fn move_player_with_collisions(
    cache: &mut ChunkCache,
    feet: [f64; 3],
    width: f64,
    height: f64,
    on_ground: bool,
    wanted: [f64; 3],
    player: PlayerContext,
) -> MoveOutcome {
    resolve_movement(
        cache,
        feet,
        width,
        height,
        on_ground,
        wanted,
        STEP_HEIGHT,
        Some(player),
    )
}

pub fn fly_with_collisions(
    cache: &mut ChunkCache,
    feet: [f64; 3],
    width: f64,
    height: f64,
    wanted: [f64; 3],
) -> MoveOutcome {
    resolve_movement(cache, feet, width, height, false, wanted, 0.0, None)
}

#[allow(clippy::too_many_arguments)]
fn resolve_movement(
    cache: &mut ChunkCache,
    feet: [f64; 3],
    width: f64,
    height: f64,
    on_ground: bool,
    wanted: [f64; 3],
    step_height: f64,
    player: Option<PlayerContext>,
) -> MoveOutcome {
    let start = Aabb::of_entity(feet, width, height);
    let boxes = block_boxes(cache, &start.add_coord(wanted), player);
    let (mut bb, mut d) = clip(start, &boxes, wanted);
    let falling_flag = on_ground || (d[1] != wanted[1] && wanted[1] < 0.0);

    if step_height > 0.0 && falling_flag && (d[0] != wanted[0] || d[2] != wanted[2]) {
        let step_wanted = [wanted[0], step_height, wanted[2]];
        let step_boxes = block_boxes(cache, &start.add_coord(step_wanted), player);
        let (step_bb, mut sd) = clip(start, &step_boxes, step_wanted);
        let mut down = -sd[1];
        for b in &step_boxes {
            down = y_offset(b, &step_bb, down);
        }
        sd[1] += down;
        let step_bb = step_bb.offset([0.0, down, 0.0]);
        if d[0] * d[0] + d[2] * d[2] < sd[0] * sd[0] + sd[2] * sd[2] {
            bb = step_bb;
            d = sd;
        }
    }

    let horizontal_collision = d[0] != wanted[0] || d[2] != wanted[2];
    let vertical_collision = d[1] != wanted[1];
    MoveOutcome {
        position: [
            (bb.min[0] + bb.max[0]) / 2.0,
            bb.min[1],
            (bb.min[2] + bb.max[2]) / 2.0,
        ],
        moved: d,
        on_ground: vertical_collision && wanted[1] < 0.0,
        horizontal_collision,
        vertical_collision,
    }
}

/// Un tick de marche d'un mob terrestre (port de `LivingEntity::travel`, constantes de BDS).
///
/// `velocity` est la vitesse en blocs par tick, gardée d'un tick à l'autre ; `intent` la demande de
/// l'IA pour ce tick ; `jump` un saut demandé. Rend le résultat du déplacement.
#[allow(clippy::too_many_arguments)]
pub fn travel(
    cache: &mut ChunkCache,
    feet: &mut [f32; 3],
    velocity: &mut [f32; 3],
    on_ground: &mut bool,
    state: &mut MotionState,
    width: f32,
    height: f32,
    intent: Option<WalkIntent>,
    jump: bool,
    slow_falling: bool,
) -> MoveOutcome {
    let was_on_ground = *on_ground;
    let below = cache.get_block(
        feet[0].floor() as i32,
        (feet[1] - 0.5).floor() as i32,
        feet[2].floor() as i32,
    );
    let block_friction = if was_on_ground {
        block_friction(below)
    } else {
        1.0
    };

    let target = intent.map(|i| i.speed).unwrap_or(0.0);
    state.walk_speed = if intent.is_some() {
        ramp_speed(state.walk_speed, target)
    } else {
        0.0
    };

    if jump && was_on_ground {
        velocity[1] = JUMP_VELOCITY;
    }

    if let Some(i) = intent {
        let s = state.walk_speed;
        let accel = if was_on_ground {
            let f3 = block_friction * block_friction * block_friction;
            INPUT_DAMPING * s * s * (0.216 / f3)
        } else {
            INPUT_DAMPING * s * AIR_ACCELERATION
        };
        velocity[0] += i.dir_x * accel;
        velocity[2] += i.dir_z * accel;
    }

    let outcome = move_with_collisions(
        cache,
        [feet[0] as f64, feet[1] as f64, feet[2] as f64],
        width as f64,
        height as f64,
        was_on_ground,
        [velocity[0] as f64, velocity[1] as f64, velocity[2] as f64],
    );
    *feet = outcome.position.map(|v| v as f32);
    *on_ground = outcome.on_ground;
    state.horizontal_collision = outcome.horizontal_collision;
    if outcome.moved[0] != velocity[0] as f64 {
        velocity[0] = 0.0;
    }
    if outcome.moved[2] != velocity[2] as f64 {
        velocity[2] = 0.0;
    }
    if outcome.vertical_collision {
        velocity[1] = 0.0;
    }

    let friction = if was_on_ground {
        block_friction * AIR_FRICTION
    } else {
        AIR_FRICTION
    };
    velocity[1] = vertical_velocity(velocity[1], slow_falling);
    velocity[0] *= friction;
    velocity[2] *= friction;
    outcome
}

/// BDS applique la gravité réduite dès que la vitesse devient négative.
fn vertical_velocity(velocity: f32, slow_falling: bool) -> f32 {
    let gravity = if slow_falling && velocity < 0.0 {
        SLOW_FALLING_GRAVITY
    } else {
        GRAVITY
    };
    (velocity - gravity) * VERTICAL_DRAG
}

/// Un mob de cette taille tient-il en `feet` sans toucher une boîte de collision ?
pub fn fits(cache: &mut ChunkCache, feet: [f64; 3], width: f64, height: f64) -> bool {
    let bb = Aabb::of_entity(feet, width, height);
    block_boxes(cache, &bb, None)
        .iter()
        .all(|b| !b.intersects(&bb))
}

/// Recul d'un coup (`Living::knockBack` de PMMP) : la moitié de la vitesse gardée, plus `force` à
/// l'opposé de l'attaquant et `force` vers le haut (plafonné à 0,4), réduit par la résistance au
/// recul. BDS, coup de poing sur une vache et un zombie : 0,4 et 0,4.
pub fn knockback(velocity: &mut [f32; 3], dx: f32, dz: f32, force: f32, resistance: f32) {
    let force = force * (1.0 - resistance.clamp(0.0, 1.0));
    if force <= 0.0 {
        return;
    }
    let len = (dx * dx + dz * dz).sqrt();
    let (nx, nz) = if len > 1.0e-4 {
        (dx / len, dz / len)
    } else {
        (0.0, 0.0)
    };
    velocity[0] = velocity[0] / 2.0 + nx * force;
    velocity[2] = velocity[2] / 2.0 + nz * force;
    // Au sol, la gravité laisse -0,078 dans la vitesse verticale ; BDS n'en tient pas compte (le mob
    // frappé monte de 1,15 bloc, soit 0,4 au départ).
    velocity[1] = (velocity[1].max(0.0) / 2.0 + force).min(KNOCKBACK_VERTICAL_LIMIT);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vitesse de croisière atteinte par la récurrence de BDS.
    fn cruise(speed: f32) -> f32 {
        let mut v = 0.0;
        let mut s = 0.0;
        for _ in 0..200 {
            s = ramp_speed(s, speed);
            v += INPUT_DAMPING * s * s;
            v *= DEFAULT_BLOCK_FRICTION * AIR_FRICTION;
        }
        v / (DEFAULT_BLOCK_FRICTION * AIR_FRICTION)
    }

    #[test]
    fn cruise_speeds_match_bds() {
        // Relevés sur BDS 1.26.66.1, en blocs par tick.
        assert!(
            (cruise(0.23) - 0.114).abs() < 0.002,
            "zombie {}",
            cruise(0.23)
        );
        assert!(
            (cruise(0.25 * 0.8) - 0.086).abs() < 0.002,
            "vache {}",
            cruise(0.2)
        );
        assert!(
            (cruise(0.2 * 1.25) - 0.135).abs() < 0.002,
            "creeper {}",
            cruise(0.25)
        );
        assert!(
            (cruise(0.35) - 0.264).abs() < 0.006,
            "bébé zombie {}",
            cruise(0.35)
        );
    }

    #[test]
    fn speed_ramps_in_ten_ticks() {
        let mut s = 0.0;
        for _ in 0..9 {
            s = ramp_speed(s, 0.35);
        }
        assert!(s < 0.35);
        s = ramp_speed(s, 0.35);
        assert!((s - 0.35).abs() < 1.0e-6);
    }

    #[test]
    fn slow_falling_vertical_velocity_matches_bds() {
        let mut velocity = 0.0;
        for expected in [-0.0784, -0.086632, -0.09469936] {
            velocity = vertical_velocity(velocity, true);
            assert!((velocity - expected).abs() < 1e-6);
        }
        assert_eq!(
            vertical_velocity(0.42, true),
            vertical_velocity(0.42, false)
        );
        assert_eq!(vertical_velocity(-0.49, true), -0.49);
    }

    #[test]
    fn knockback_matches_bds() {
        let mut v = [0.0, -0.0784, 0.0];
        knockback(&mut v, 1.0, 0.0, 0.4, 0.0);
        assert_eq!(v, [0.4, 0.4, 0.0]);
    }
    #[test]
    fn wall_still_blocks_a_box_rounded_into_it() {
        let dir = std::env::temp_dir().join(format!("mc-rs-wall-f32-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cache = ChunkCache::new(&dir, 1, "flat");
        for y in 64..70 {
            cache.set_block(-190, y, 0, BLOCKS.stone);
        }
        // Bord de l'araignée (1,4 de large) arrondi en f32 : -190,7 + 0,7 dépasse -190 de 3 millionièmes.
        let feet = [f64::from(-190.7_f32), 64.5, 0.5];
        assert!(feet[0] + 0.7 > -190.0);
        let outcome = move_with_collisions(&mut cache, feet, 1.4, 0.9, false, [0.05, 0.0, 0.0]);
        assert!(outcome.horizontal_collision);
        assert!(outcome.position[0] + 0.7 <= -190.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

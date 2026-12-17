//! Charge à la lance du zombie (`minecraft:behavior.use_kinetic_weapon`).

use rand::Rng;

use super::behavior::Executor;
use super::controller::eye_height;
use super::memory::Memory;
use super::{AiEffect, ExecCtx};
use crate::entity::EntityBase;
use crate::mob_entities::{MobEntity, MobKind};
use crate::projectile::ray::{block_intercept, distance_squared, voxels_between, Aabb};
use crate::world::chunk_cache::ChunkCache;

// Pack vanilla_1.26.0, iron_spear.json, et vanilla_1.26.50, zombie.json.
const MIN_REACH: f64 = 2.0 * 0.5;
const MAX_REACH: f64 = 4.5 * 0.5;
const REACH_MIDPOINT: f64 = (MIN_REACH + MAX_REACH) / 2.0;
const HITBOX_MARGIN: f64 = 0.25;
const DELAY: u32 = 12;
const DAMAGE_DURATION: u32 = 225;
const KNOCKBACK_DURATION: u32 = 135;
const MIN_DAMAGE_SPEED: f64 = 4.6 * 0.2;
const MIN_KNOCKBACK_SPEED: f64 = 5.1 * 0.2;
// cx-mounted-zombie-bds-01 : 16 ticks entre USING_ITEM et le premier pas sur les deux charges à 10 blocs.
const MOUNTED_WINDUP: u32 = 16;
// Valeurs par défaut du schéma Mojang de `minecraft:behavior.use_kinetic_weapon` (1.26.40) que zombie.json ne
// fixe pas : `cooldown_time` 1 s, `melee_fov` 90°.
const COOLDOWN: u32 = 20;
const MELEE_FOV_DEGREES: f64 = 90.0;
// UseKineticWeaponGoal::tick de BDS (binaire Linux 1.26.66.1, 0x56a09b0) : un repli ou une attente prend fin
// quand la route est finie, ou quand un compteur de la navigation atteint 21. Les replis relevés sur la grande
// plateforme (`cavalier/serie`, `cavalier/long`) vont tous jusqu'au point, de 29 à 43 ticks ; ceux de l'arène de
// `monstres/cavalier`, dont le point tombe derrière le mur, s'arrêtent avant lui. Le compteur est lu ici comme le
// temps passé sans avancer.
// shortcut: sens du compteur de 21 déduit des relevés, pas du code de la navigation ; à reprendre si un repli
// relevé s'arrête en terrain libre avant son point.
const STUCK_TICKS: u32 = 21;
// Avance horizontale qui remet le compteur à zéro : un mob en route la couvre en 3 à 5 ticks, un mob bloqué
// contre le joueur ne la couvre pas.
const MIN_PROGRESS: f64 = 1.0;

/// Distances du comportement selon que le zombie est monté ou à pied (zombie.json).
struct Ranges {
    approach: f64,
    reposition: [f64; 2],
    cooldown: [f64; 2],
    speed: f32,
}

fn ranges(mounted: bool) -> Ranges {
    if mounted {
        Ranges {
            approach: 12.0,
            reposition: [8.0, 9.0],
            cooldown: [11.0, 13.0],
            speed: 1.4,
        }
    } else {
        Ranges {
            approach: 10.0,
            reposition: [6.0, 7.0],
            cooldown: [9.0, 11.0],
            speed: 1.0,
        }
    }
}

/// Point de repli de BDS (`UseKineticWeaponGoal`, 0x56a1120) : l'angle de la cible vu du mob, en radians,
/// décalé au hasard de la moitié de `melee_fov`, passe tel quel à la conversion d'une rotation en degrés en
/// direction. Le point tombe donc toujours au sud de la cible (+z), à 3,9° près, quel que soit le côté d'où
/// vient le mob : relevé de `monstres/cavalier`, où le cheval repart vers +z après chaque passage.
pub(crate) fn retreat_point(
    mob: [f64; 3],
    target: [f64; 3],
    range: [f64; 2],
    rng: &mut impl Rng,
) -> [f64; 3] {
    let delta: [f64; 3] = std::array::from_fn(|i| target[i] - mob[i]);
    let length = delta[0].hypot(delta[1]).hypot(delta[2]);
    let angle = if length < 1.0e-4 {
        0.0
    } else {
        (delta[2] / length).atan2(delta[0] / length)
    };
    let half = MELEE_FOV_DEGREES.to_radians() * 0.5;
    let angle = angle + (2.0 * half * rng.gen::<f64>() - half);
    let distance = range[0] + (range[1] - range[0]) * rng.gen::<f64>();
    let yaw = angle.to_radians();
    [
        (target[0] - yaw.sin() * distance).floor() + 0.5,
        target[1].floor(),
        (target[2] + yaw.cos() * distance).floor() + 0.5,
    ]
}

/// Point pris au hasard autour du mob quand la cible reste à portée au bout du repli (`RandomPos`, appelé par
/// 0x56a16e0 avec une portée horizontale de la distance minimale plus le milieu de la portée de l'arme).
// shortcut: le point n'est pas contrôlé (BDS fait dix essais de `RandomPos` sur des blocs où le mob tient) ; à
// reprendre si un relevé montre un repli contre un mur.
fn random_point(mob: [f64; 3], range: [f64; 2], rng: &mut impl Rng) -> [f64; 3] {
    let reach = (range[0] + REACH_MIDPOINT).floor();
    [
        (mob[0] + rng.gen_range(-reach..=reach)).floor() + 0.5,
        mob[1].floor(),
        (mob[2] + rng.gen_range(-reach..=reach)).floor() + 0.5,
    ]
}

/// Le comportement commande les contrôleurs de l'acteur qui marche, cheval ou zombie.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Wielder {
    pub runtime_id: u64,
    pub position: [f32; 3],
    pub speed: f32,
    pub mounted: bool,
}

pub(crate) fn has_spear(mob: &MobEntity) -> bool {
    mob.zombie_rider
        && mob.equipment.mainhand.as_ref().is_some_and(|item| {
            crate::item_registry::item_name_by_id(item.id) == Some("minecraft:iron_spear")
        })
}

/// Le segment et le recul du coup, contrôlés avant l'application des dégâts.
#[derive(Debug, Clone, Copy)]
pub struct Hit {
    from: [f64; 3],
    impact: [f64; 3],
    pub knockback: bool,
}

impl Hit {
    pub(crate) fn clear(self, cache: &mut ChunkCache) -> bool {
        voxels_between(self.from, self.impact)
            .into_iter()
            .all(|block| {
                let [x, y, z] = block;
                cache.readable(x, z)
                    && block_intercept(cache.get_block(x, y, z), block, self.from, self.impact)
                        .is_none()
            })
    }
}

/// États de `UseKineticWeaponGoal` chez BDS (champ 0x210).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Phase {
    #[default]
    Approach,
    Charge,
    Reposition,
    Cooldown,
}

#[derive(Default)]
pub(super) struct KineticExecutor {
    wielder: Option<u64>,
    phase: Phase,
    use_ticks: u32,
    windup: u32,
    cooldown: u32,
    goal: Option<[f64; 3]>,
    stuck_ticks: u32,
    walk_from: Option<[f64; 3]>,
    last_target: Option<(u64, [f32; 3])>,
    last_walker_position: Option<[f32; 3]>,
}

impl KineticExecutor {
    pub(super) fn ready(memory: &Memory, _: &EntityBase, _: &[super::PlayerSnapshot]) -> bool {
        memory.kinetic_wielder.is_some() && memory.target().is_some()
    }

    fn head_to(&mut self, memory: &mut Memory, goal: [f64; 3]) {
        self.goal = Some(goal);
        self.stuck_ticks = 0;
        self.walk_from = None;
        memory.clear_move_direction();
        memory.chase(goal);
    }

    /// Repli ou attente en cours : vrai tant que le mob n'est pas arrivé et avance encore.
    fn walking(&mut self, base: &EntityBase) -> bool {
        let Some(goal) = self.goal else {
            return false;
        };
        // Avance mesurée depuis un point de référence, pas d'un tick à l'autre : un mob qui pousse contre le
        // joueur garde une vitesse voulue et tremble d'un dixième de bloc sans avancer (`cavalier/a-pied-nord` :
        // le zombie de BDS reste collé au joueur, puis recharge une soixantaine de ticks après son dernier coup).
        let position = base.position.map(f64::from);
        let from = *self.walk_from.get_or_insert(position);
        if (position[0] - from[0]).hypot(position[2] - from[2]) >= MIN_PROGRESS {
            self.walk_from = Some(position);
            self.stuck_ticks = 0;
        } else {
            self.stuck_ticks += 1;
        }
        let arrived = (position[0] - goal[0]).hypot(position[2] - goal[2]) < 1.0;
        !arrived && self.stuck_ticks < STUCK_TICKS
    }

    /// Fin de l'utilisation (`max_duration` des dégâts écoulée) : attente au loin, lance baissée.
    fn start_cooldown(&mut self, ctx: &mut ExecCtx, wielder: Wielder, target: [f64; 3]) {
        self.phase = Phase::Cooldown;
        self.use_ticks = 0;
        self.cooldown = COOLDOWN;
        let point = retreat_point(
            wielder.position.map(f64::from),
            target,
            ranges(wielder.mounted).cooldown,
            &mut rand::thread_rng(),
        );
        self.head_to(ctx.memory, point);
    }

    /// Vrai si le coup a porté.
    fn hit(
        &mut self,
        ctx: &mut ExecCtx,
        wielder: Wielder,
        target_id: u64,
        target: [f32; 3],
    ) -> bool {
        let previous = self.last_target.replace((target_id, target));
        let last = self.last_walker_position.replace(ctx.base.position);
        if !(DELAY..DELAY + DAMAGE_DURATION).contains(&self.use_ticks) {
            return false;
        }
        let mut eye = wielder.position.map(f64::from);
        eye[1] += f64::from(eye_height(MobKind::Zombie));
        let feet = target.map(f64::from);
        let aim = [feet[0] - eye[0], feet[1] + 1.62 - eye[1], feet[2] - eye[2]];
        let length = aim[0].hypot(aim[2]).hypot(aim[1]);
        if length == 0.0 {
            return false;
        }
        let direction = aim.map(|axis| axis / length);
        let point = |reach: f64| std::array::from_fn(|i| eye[i] + direction[i] * reach);
        let start = point(MIN_REACH);
        let end = point(MAX_REACH);
        let hitbox =
            Aabb::of_entity(feet, 0.6, 1.8).expanded(HITBOX_MARGIN, HITBOX_MARGIN, HITBOX_MARGIN);
        let Some(hit) = hitbox.calculate_intercept(start, end) else {
            return false;
        };
        let speed: f64 = last.map_or(0.0, |pos| {
            (0..3)
                .map(|i| direction[i] * f64::from(ctx.base.position[i] - pos[i]))
                .sum()
        });
        // shortcut: vitesse du joueur estimée entre deux ticks d'IA, à remplacer quand la
        // simulation du joueur fournit sa vitesse après collision.
        let target_speed = previous
            .filter(|(id, pos)| {
                *id == target_id && distance_squared(pos.map(f64::from), feet) <= 1.0
            })
            .map_or(0.0, |(_, pos)| {
                (0..3)
                    .map(|i| direction[i] * (feet[i] - f64::from(pos[i])))
                    .sum()
            });
        let relative_speed = (speed - target_speed) * 20.0;
        if relative_speed >= MIN_DAMAGE_SPEED {
            ctx.effects.push(AiEffect::Attack {
                attacker_runtime_id: wielder.runtime_id,
                attacker_position: wielder.position,
                target_runtime_id: target_id,
                damage: 3.0 + (relative_speed as f32 * 0.95).floor(),
                kinetic: Some(Hit {
                    from: eye,
                    impact: hit.point,
                    knockback: self.use_ticks < DELAY + KNOCKBACK_DURATION
                        && speed * 20.0 >= MIN_KNOCKBACK_SPEED,
                }),
            });
            return true;
        }
        false
    }
}

impl Executor for KineticExecutor {
    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let Some(wielder) = ctx.memory.kinetic_wielder else {
            return false;
        };
        let Some(player) = ctx
            .players
            .iter()
            .find(|p| Some(p.runtime_id) == ctx.memory.target() && p.is_attackable())
        else {
            return false;
        };
        let target = player.position;
        let feet = target.map(f64::from);
        let owner = wielder.position.map(f64::from);
        let horizontal = (owner[0] - feet[0]).hypot(owner[2] - feet[2]);
        let ranges = ranges(wielder.mounted);
        if self.wielder != Some(wielder.runtime_id) {
            *self = Self {
                wielder: Some(wielder.runtime_id),
                windup: if wielder.mounted && horizontal >= REACH_MIDPOINT {
                    MOUNTED_WINDUP
                } else {
                    0
                },
                ..Self::default()
            };
        }

        let aim = [feet[0], feet[1] + 1.62, feet[2]];
        ctx.memory.kinetic_look = wielder.mounted.then_some(aim);
        ctx.memory.look_target = (!wielder.mounted).then_some(aim);
        // `speed_multiplier` en charge, `reposition_speed_multiplier` (0x184) au repli comme à l'attente : 1,4
        // tous deux pour le cavalier, la valeur par défaut (1) à pied.
        ctx.memory.movement_speed = wielder.speed * ranges.speed;

        if self.use_ticks > 0 {
            self.use_ticks += 1;
        }
        // Les coups ne dépendent pas de l'état du comportement : la lance frappe à chaque tick d'utilisation où
        // la vitesse et la ligne de visée le permettent, au passage comme au repli (`monstres/cavalier` : trois
        // coups au même passage, à 11 et 16 ticks d'écart, l'invulnérabilité du joueur entre deux).
        self.hit(ctx, wielder, player.runtime_id, target);
        if self.use_ticks >= DELAY + DAMAGE_DURATION && self.phase != Phase::Cooldown {
            self.start_cooldown(ctx, wielder, feet);
        }

        match self.phase {
            Phase::Approach => {
                // Une utilisation en cours continue d'une charge à l'autre (0x56a0e1d : BDS ne relance l'objet que
                // si USING_ITEM est baissé) ; `cavalier/long` la garde 238 ticks d'un bout à l'autre.
                if horizontal < ranges.approach {
                    self.phase = Phase::Charge;
                    if self.use_ticks == 0 {
                        self.use_ticks = 1;
                    }
                }
            }
            Phase::Charge => {
                if horizontal < REACH_MIDPOINT {
                    self.phase = Phase::Reposition;
                    let point =
                        retreat_point(owner, feet, ranges.reposition, &mut rand::thread_rng());
                    self.head_to(ctx.memory, point);
                }
            }
            Phase::Reposition => {
                if !self.walking(ctx.base) {
                    if distance_squared(owner, feet) >= REACH_MIDPOINT * REACH_MIDPOINT {
                        self.phase = Phase::Approach;
                        self.goal = None;
                        ctx.memory.route_update_required = true;
                    } else {
                        // shortcut: bloqué contre le joueur, le zombie à pied de BDS ne part pas vers un point au
                        // hasard (`cavalier/a-pied-nord` après 11 s) et celui de mc-rs le contourne ; à reprendre
                        // en lisant les essais de RandomPos (0x56a16e0) et la fin de route de la navigation.
                        let point = random_point(owner, ranges.reposition, &mut rand::thread_rng());
                        self.head_to(ctx.memory, point);
                    }
                }
            }
            Phase::Cooldown => {
                self.cooldown = self.cooldown.saturating_sub(1);
                if !self.walking(ctx.base) {
                    if self.cooldown == 0 {
                        self.phase = Phase::Approach;
                        self.goal = None;
                        ctx.memory.route_update_required = true;
                    } else {
                        let point = random_point(owner, ranges.cooldown, &mut rand::thread_rng());
                        self.head_to(ctx.memory, point);
                    }
                }
            }
        }
        ctx.memory.kinetic_using = self.use_ticks > 0;

        match (self.phase, self.goal) {
            (Phase::Reposition | Phase::Cooldown, Some(goal)) => ctx.memory.chase(goal),
            _ if self.windup > 0 => {
                self.windup -= 1;
                ctx.memory.move_target = None;
            }
            _ => ctx.memory.chase(feet),
        }
        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _: &mut EntityBase) {
        *self = Self::default();
        memory.kinetic_using = false;
        memory.kinetic_look = None;
        memory.look_target = None;
        memory.move_target = None;
        memory.route.clear();
        memory.clear_move_direction();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::StdRng;
    use rand::SeedableRng;

    #[test]
    fn retreat_point_falls_south_of_the_target_from_every_side() {
        let mut rng = StdRng::seed_from_u64(7);
        let target = [0.5, 200.0, 0.5];
        for mob in [
            [-7.5, 200.0, 0.5],
            [8.5, 200.0, 0.5],
            [0.5, 200.0, -7.5],
            [0.5, 200.0, 8.5],
        ] {
            for _ in 0..50 {
                let point = retreat_point(mob, target, [8.0, 9.0], &mut rng);
                let (dx, dz) = (point[0] - target[0], point[2] - target[2]);
                assert!((7.0..=9.5).contains(&dz), "{mob:?} -> {point:?}");
                assert!(dx.abs() <= 1.0, "{mob:?} -> {point:?}");
            }
        }
    }
}

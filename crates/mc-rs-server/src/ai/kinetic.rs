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
// Valeur par défaut du composant use_kinetic_weapon dans la documentation Mojang.
const COOLDOWN: u32 = 20;
const RETREAT_STUCK_TICKS: u32 = 20;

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

#[derive(Default)]
pub(super) struct KineticExecutor {
    wielder: Option<u64>,
    use_ticks: u32,
    windup: u32,
    cooldown: u32,
    retreat: Option<[f64; 3]>,
    retreat_stuck_ticks: u32,
    last_target: Option<(u64, [f32; 3])>,
    last_walker_position: Option<[f32; 3]>,
}

impl KineticExecutor {
    pub(super) fn ready(memory: &Memory, _: &EntityBase, _: &[super::PlayerSnapshot]) -> bool {
        memory.kinetic_wielder.is_some() && memory.target().is_some()
    }

    fn start_retreat(
        &mut self,
        ctx: &mut ExecCtx,
        target: [f32; 3],
        offset: [f64; 2],
        mounted: bool,
        after_hit: bool,
    ) {
        let away = offset[1].atan2(offset[0]);
        // shortcut: l'angle choisi par BDS pour se repositionner reste à isoler avec un relevé
        // sans obstacle. Une diagonale écarte le cheval de la boîte du joueur après la charge.
        let angle = if mounted {
            away + if rand::random() {
                std::f64::consts::FRAC_PI_4
            } else {
                -std::f64::consts::FRAC_PI_4
            }
        } else {
            away
        };
        let range = match (mounted, self.cooldown > 0) {
            // Après un coup, le cheval de BDS 1.26.70.3 frappe 4 à 6 fois en 12 s, à 47 à 75 ticks d'écart (`monstres/cavalier`).
            (true, false) if after_hit => 6.0..=7.0,
            (true, false) => 8.0..=9.0,
            (true, true) => 11.0..=13.0,
            (false, false) => 6.0..=7.0,
            (false, true) => 9.0..=11.0,
        };
        let distance = REACH_MIDPOINT + rand::thread_rng().gen_range(range);
        self.retreat = Some([
            f64::from(target[0]) + distance * angle.cos(),
            f64::from(target[1]),
            f64::from(target[2]) + distance * angle.sin(),
        ]);
        self.retreat_stuck_ticks = 0;
        ctx.memory.clear_move_direction();
    }

    fn stop_retreat(&mut self, memory: &mut Memory) {
        self.retreat = None;
        memory.clear_move_direction();
        memory.route_update_required = true;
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
        let offset = [
            f64::from(ctx.base.position[0] - target[0]),
            f64::from(ctx.base.position[2] - target[2]),
        ];
        let distance = offset[0].hypot(offset[1]);
        if self.wielder != Some(wielder.runtime_id) {
            *self = Self {
                wielder: Some(wielder.runtime_id),
                windup: if wielder.mounted && distance >= REACH_MIDPOINT {
                    MOUNTED_WINDUP
                } else {
                    0
                },
                ..Self::default()
            };
        }

        if self.last_target.is_some_and(|(id, pos)| {
            id != player.runtime_id
                || distance_squared(pos.map(f64::from), target.map(f64::from)) > 1.0
        }) {
            self.stop_retreat(ctx.memory);
        }
        let aim = [
            f64::from(target[0]),
            f64::from(target[1]) + 1.62,
            f64::from(target[2]),
        ];
        ctx.memory.kinetic_look = wielder.mounted.then_some(aim);
        ctx.memory.look_target = (!wielder.mounted).then_some(aim);
        ctx.memory.movement_speed = wielder.speed * if wielder.mounted { 1.4 } else { 1.0 };

        self.cooldown = self.cooldown.saturating_sub(1);
        let approach = if wielder.mounted { 12.0 } else { 10.0 };
        if self.use_ticks == 0
            && self.cooldown == 0
            && self.retreat.is_none()
            && distance <= approach
        {
            self.use_ticks = 1;
        } else if self.use_ticks > 0 {
            self.use_ticks += 1;
        }
        if self.use_ticks == DELAY + DAMAGE_DURATION {
            self.use_ticks = 0;
            self.cooldown = COOLDOWN;
            self.start_retreat(ctx, target, offset, wielder.mounted, false);
        }
        ctx.memory.kinetic_using = self.use_ticks > 0;
        // Après un coup, le cavalier se replace avant de recharger, la lance toujours en main : BDS 1.26.70.3
        // (`monstres/cavalier`) frappe aux ticks 49, 105, 180 et 243, les deux derniers coups sans recul (fenêtre de
        // recul de la même utilisation passée), chaque ActorEvent 80 suivi d'un coup reçu.
        if self.hit(ctx, wielder, player.runtime_id, target) && self.retreat.is_none() {
            self.start_retreat(ctx, target, offset, wielder.mounted, true);
        }

        if self.retreat.is_none() && self.use_ticks > 0 && distance < REACH_MIDPOINT {
            self.start_retreat(ctx, target, offset, wielder.mounted, false);
        }
        if let Some(goal) = self.retreat {
            let position = ctx.base.position.map(f64::from);
            if ctx.base.velocity[0].hypot(ctx.base.velocity[2]) < 0.001 {
                self.retreat_stuck_ticks += 1;
            } else {
                self.retreat_stuck_ticks = 0;
            }
            if distance_squared(position, goal) < 1.0
                || self.retreat_stuck_ticks >= RETREAT_STUCK_TICKS
            {
                self.stop_retreat(ctx.memory);
            } else {
                ctx.memory.chase(goal);
                return true;
            }
        }
        if self.cooldown > 0 || self.windup > 0 {
            self.windup = self.windup.saturating_sub(1);
            ctx.memory.move_target = None;
        } else {
            ctx.memory.chase(target.map(f64::from));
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

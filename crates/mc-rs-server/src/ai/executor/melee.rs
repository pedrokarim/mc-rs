//! Melee attack and the creeper's fuse.

use super::*;

// ---------------------------------------------------------------------------
// Attaque mêlée (chasse + frappe) — port `MeleeAttackExecutor`
// ---------------------------------------------------------------------------

pub struct MeleeAttackExecutor {
    speed: f32,
    max_sense_range_sq: f64,
    attack_range_sq: f64,
    /// Boîte d'attaque de `minecraft:behavior.melee_box_attack` : (demi-largeur du mob plus
    /// `horizontal_reach`, hauteur du mob). `None` : portée sphérique `attack_range_sq`.
    attack_box: Option<(f32, f32)>,
    cooldown: u32,
    attack_tick: u32,
    last_target_block: Option<[i32; 3]>,
    /// Bondit sur la cible proche (`minecraft:behavior.leap_at_target`).
    leap: bool,
}

/// Distance horizontale de centre à centre sous laquelle l'araignée bondit (BDS 1.26.66.1,
/// `spider_web.json` et `spider_web2.json`, joueur tenu en place par une toile : aucun bond au-delà de 1,9 bloc
/// sur 160 ticks au sol entre 1,9 et 3 blocs ; 56 bonds sur 185 ticks entre 1,0 et 1,3).
pub(super) const LEAP_DISTANCE: f32 = 1.3;
/// Distance sous laquelle elle ne bondit plus (même relevé : aucun bond sur 89 ticks sous 0,5 bloc).
pub(super) const LEAP_MIN_DISTANCE: f32 = 0.5;
/// Chance de bondir à chaque tick au sol sous [`LEAP_DISTANCE`] (même relevé : 0,30).
// shortcut: déclencheur du bond approché par une distance et une chance mesurées (BDS bondit aussi, plus rarement, entre 0,5 et 0,9 bloc et entre 1,3 et 1,9), à reprendre si un relevé isole la règle exacte.
pub(super) const LEAP_CHANCE: f64 = 0.3;

/// Demi-largeur et hauteur de la boîte d'un joueur.
pub(in crate::ai) const PLAYER_HALF_WIDTH: f32 = 0.3;
pub(super) const PLAYER_HEIGHT: f32 = 1.8;

/// La boîte d'attaque d'un mob en `mob` (pieds), élargie de `reach` à l'horizontale, touche-t-elle le
/// joueur dont les pieds sont en `target` ? Relevé sur BDS 1.26.66.1 (survie-combat) : le zombie
/// (0,6 de large, portée par défaut 0,8) frappe à 1,44 bloc du centre du joueur.
pub(super) fn box_touches(mob: [f32; 3], half_reach: f32, height: f32, target: [f32; 3]) -> bool {
    let limit = half_reach + PLAYER_HALF_WIDTH;
    (mob[0] - target[0]).abs() <= limit
        && (mob[2] - target[2]).abs() <= limit
        && mob[1] <= target[1] + PLAYER_HEIGHT
        && target[1] <= mob[1] + height
}

impl MeleeAttackExecutor {
    pub fn new(speed: f32, max_sense_range: f64, attack_range: f64, cooldown: u32) -> Self {
        Self {
            speed,
            max_sense_range_sq: max_sense_range * max_sense_range,
            attack_range_sq: attack_range * attack_range,
            attack_box: None,
            cooldown,
            attack_tick: 0,
            last_target_block: None,
            leap: false,
        }
    }

    /// Bondit sur la cible proche (`leap_at_target`). Le bond relevé sur BDS est un saut ordinaire
    /// (0,42 bloc par tick vers le haut, comme `jump.static`, pas le `yd` de 0,4 de la définition) pendant
    /// que la marche continue.
    pub fn with_leap(mut self) -> Self {
        self.leap = true;
        self
    }

    /// Frappe dans une boîte (`melee_box_attack`) plutôt que dans une sphère.
    pub fn with_attack_box(mut self, half_reach: f32, height: f32) -> Self {
        self.attack_box = Some((half_reach, height));
        self
    }
}

impl Executor for MeleeAttackExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.attack_tick = 0;
        self.last_target_block = None;
        memory.movement_speed = self.speed;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        self.attack_tick += 1;

        let Some(target_id) = ctx.memory.target() else {
            return false;
        };
        let Some(tpos) = player_pos(ctx.players, target_id) else {
            return false;
        };

        let d2 = dist_sq(ctx.base.position, tpos);
        if d2 > self.max_sense_range_sq {
            return false;
        }

        // Chasse : pose la cible de mouvement (le RouteFinder s'en occupe) + la
        // cible de regard (yeux du joueur, hauteur approximée).
        ctx.memory.move_target = Some([tpos[0] as f64, tpos[1] as f64, tpos[2] as f64]);
        ctx.memory.look_target = Some([tpos[0] as f64, (tpos[1] + 1.62) as f64, tpos[2] as f64]);

        // Force un recalcul de route si la cible a changé de bloc.
        let tblock = [
            tpos[0].floor() as i32,
            tpos[1].floor() as i32,
            tpos[2].floor() as i32,
        ];
        if self.last_target_block != Some(tblock) {
            ctx.memory.route_update_required = true;
            self.last_target_block = Some(tblock);
        }

        if self.leap && ctx.base.on_ground {
            let (dx, dz) = (
                tpos[0] - ctx.base.position[0],
                tpos[2] - ctx.base.position[2],
            );
            let d2 = dx * dx + dz * dz;
            if (LEAP_MIN_DISTANCE * LEAP_MIN_DISTANCE..=LEAP_DISTANCE * LEAP_DISTANCE).contains(&d2)
                && rand::thread_rng().gen_bool(LEAP_CHANCE)
            {
                ctx.memory.leap = true;
            }
        }

        // Frappe si à portée et cooldown écoulé.
        let in_reach = match self.attack_box {
            Some((half_reach, height)) => box_touches(ctx.base.position, half_reach, height, tpos),
            None => d2 <= self.attack_range_sq,
        };
        // `attack_tick` vient d'être incrémenté : `>=` frappe toutes les `cooldown` ticks. Sur BDS
        // 1.26.66.1, le zombie frappe le joueur toutes les 20 ticks (survie-combat, zombie-attaque).
        if in_reach && self.attack_tick >= self.cooldown {
            let damage = ctx.kind.attack_damage();
            if damage > 0.0 {
                ctx.effects.push(AiEffect::Attack {
                    attacker_runtime_id: ctx.base.entity_runtime_id,
                    attacker_position: ctx.base.position,
                    target_runtime_id: target_id,
                    damage,
                    kinetic: None,
                });
            }
            self.attack_tick = 0;
        }

        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.move_target = None;
        memory.look_target = None;
        memory.clear_move_direction();
        self.last_target_block = None;
    }
}

// ---------------------------------------------------------------------------
// Creeper : chasse + amorçage (fuse) + explosion
// ---------------------------------------------------------------------------

/// Le creeper traque le joueur ; à portée d'amorçage il s'arrête et amorce
/// (fuse). Si le joueur s'éloigne, le fuse se réinitialise. À la fin du fuse, il
/// émet [`AiEffect::Explode`] (le mob est ensuite retiré par `server/mob_step.rs`).
pub struct CreeperSwellExecutor {
    speed: f32,
    max_sense_range_sq: f64,
    ignite_range_sq: f64,
    /// Distance au-delà de laquelle une mèche allumée s'éteint (`swell.stop_distance`).
    stop_range_sq: f64,
    fuse_max: u32,
    fuse_tick: u32,
}

impl CreeperSwellExecutor {
    pub fn new(speed: f32, max_sense_range: f64, ignite_range: f64, fuse_max: u32) -> Self {
        Self {
            speed,
            max_sense_range_sq: max_sense_range * max_sense_range,
            ignite_range_sq: ignite_range * ignite_range,
            stop_range_sq: ignite_range * ignite_range,
            fuse_max,
            fuse_tick: 0,
        }
    }

    /// Distances de `minecraft:behavior.swell` : amorçage sous `start`, extinction au-delà de `stop`.
    pub fn with_distances(mut self, start: f64, stop: f64) -> Self {
        self.ignite_range_sq = start * start;
        self.stop_range_sq = stop.max(start) * stop.max(start);
        self
    }
}

impl Executor for CreeperSwellExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.fuse_tick = 0;
        memory.movement_speed = self.speed;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let Some(target_id) = ctx.memory.target() else {
            return false;
        };
        let Some(tpos) = player_pos(ctx.players, target_id) else {
            return false;
        };
        let d2 = dist_sq(ctx.base.position, tpos);
        if d2 > self.max_sense_range_sq {
            return false;
        }

        ctx.memory.look_target = Some([tpos[0] as f64, (tpos[1] + 1.62) as f64, tpos[2] as f64]);

        let in_range = if self.fuse_tick > 0 {
            d2 <= self.stop_range_sq
        } else {
            d2 <= self.ignite_range_sq
        };
        if in_range {
            // À portée : on s'arrête et on amorce. Sur BDS 1.26.66.1 (mobs_movement.json, étape
            // creeper), la clé 55 vaut 29 au tick de l'amorçage, descend d'un par tick jusqu'à 0, et
            // l'explosion a lieu au tick suivant : 30 ticks en tout.
            ctx.memory.move_target = None;
            ctx.memory.clear_move_direction();
            self.fuse_tick += 1;
            if self.fuse_tick > self.fuse_max {
                ctx.memory.fuse = None;
                ctx.effects.push(AiEffect::Explode {
                    attacker_runtime_id: ctx.base.entity_runtime_id,
                    center: ctx.base.position,
                });
                return false; // explose → le mob sera retiré
            }
            ctx.memory.fuse = Some(self.fuse_max - self.fuse_tick);
        } else {
            // Joueur hors de portée : on désamorce et on continue de traquer.
            self.fuse_tick = 0;
            ctx.memory.fuse = None;
            ctx.memory
                .chase([tpos[0] as f64, tpos[1] as f64, tpos[2] as f64]);
        }

        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.fuse_tick = 0;
        memory.fuse = None;
        memory.move_target = None;
        memory.look_target = None;
        memory.clear_move_direction();
    }
}

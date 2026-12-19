//! The creaking and the guardian.

use super::*;

// ---------------------------------------------------------------------------
// Creaking : immobile tant qu'un joueur le regarde, sinon fonce et frappe
// ---------------------------------------------------------------------------

/// Seuil de produit scalaire pour « le joueur me regarde » (~30° de demi-angle).
pub(super) const CREAKING_LOOK_DOT: f32 = 0.86;

pub struct CreakingExecutor {
    speed: f32,
    max_sense_range_sq: f64,
    attack_range_sq: f64,
    damage: f32,
    cooldown: u32,
    attack_tick: u32,
}

impl CreakingExecutor {
    pub fn new(
        speed: f32,
        max_sense_range: f64,
        attack_range: f64,
        damage: f32,
        cooldown: u32,
    ) -> Self {
        Self {
            speed,
            max_sense_range_sq: max_sense_range * max_sense_range,
            attack_range_sq: attack_range * attack_range,
            damage,
            cooldown,
            attack_tick: 0,
        }
    }

    /// Un joueur (en portée) regarde-t-il le creaking ?
    fn is_watched(
        base: &EntityBase,
        players: &[super::super::PlayerSnapshot],
        range_sq: f64,
    ) -> bool {
        let center = [base.position[0], base.position[1] + 1.3, base.position[2]];
        for p in players {
            if !p.alive {
                continue;
            }
            let to = [
                center[0] - p.position[0],
                center[1] - (p.position[1] + 1.62),
                center[2] - p.position[2],
            ];
            let len = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
            if (len * len) as f64 > range_sq || len < 0.001 {
                continue;
            }
            let dot = (to[0] * p.look_dir[0] + to[1] * p.look_dir[1] + to[2] * p.look_dir[2]) / len;
            if dot > CREAKING_LOOK_DOT {
                return true;
            }
        }
        false
    }
}

impl Executor for CreakingExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.attack_tick = 0;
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

        // Figé tant qu'un joueur le regarde (mécanique signature du creaking).
        if Self::is_watched(ctx.base, ctx.players, self.max_sense_range_sq) {
            ctx.memory.move_target = None;
            ctx.memory.clear_move_direction();
            return true;
        }

        // Sinon : fonce et frappe au contact.
        ctx.memory
            .chase([tpos[0] as f64, tpos[1] as f64, tpos[2] as f64]);
        ctx.memory.look_target = Some([tpos[0] as f64, (tpos[1] + 1.62) as f64, tpos[2] as f64]);
        if d2 <= self.attack_range_sq && self.attack_tick > self.cooldown {
            self.attack_tick = 0;
            ctx.effects.push(AiEffect::Attack {
                attacker_runtime_id: ctx.base.entity_runtime_id,
                attacker_position: ctx.base.position,
                target_runtime_id: target_id,
                damage: self.damage,
                kinetic: None,
            });
        }
        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.move_target = None;
        memory.look_target = None;
        memory.clear_move_direction();
    }
}

// ---------------------------------------------------------------------------
// Guardian : se tient à distance, charge un rayon, puis frappe à distance
// ---------------------------------------------------------------------------

pub struct GuardianLaserExecutor {
    speed: f32,
    max_sense_range_sq: f64,
    hold_range_sq: f64,
    damage: f32,
    charge_ticks: u32,
    charge: u32,
}

impl GuardianLaserExecutor {
    pub fn new(
        speed: f32,
        max_sense_range: f64,
        hold_range: f64,
        damage: f32,
        charge_ticks: u32,
    ) -> Self {
        Self {
            speed,
            max_sense_range_sq: max_sense_range * max_sense_range,
            hold_range_sq: hold_range * hold_range,
            damage,
            charge_ticks,
            charge: 0,
        }
    }
}

impl Executor for GuardianLaserExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.charge = 0;
        memory.movement_speed = self.speed;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let Some(target_id) = ctx.memory.nearest_player else {
            self.charge = 0;
            return false;
        };
        let Some(tpos) = player_pos(ctx.players, target_id) else {
            return false;
        };
        let d2 = dist_sq(ctx.base.position, tpos);
        if d2 > self.max_sense_range_sq {
            return false;
        }
        ctx.memory.look_target = Some([tpos[0] as f64, (tpos[1] + 1.0) as f64, tpos[2] as f64]);

        if d2 > self.hold_range_sq {
            // Trop loin : s'approche à portée de tir (la ligne de vue est déjà
            // garantie par le sensor, qui n'a posé nearest_player que si LOS OK).
            ctx.memory.move_target = Some([tpos[0] as f64, tpos[1] as f64, tpos[2] as f64]);
            self.charge = 0;
        } else {
            // À portée : reste en place et charge le rayon, puis frappe.
            ctx.memory.move_target = Some([
                ctx.base.position[0] as f64,
                ctx.base.position[1] as f64,
                ctx.base.position[2] as f64,
            ]);
            self.charge += 1;
            if self.charge >= self.charge_ticks {
                self.charge = 0;
                ctx.effects.push(AiEffect::Attack {
                    attacker_runtime_id: ctx.base.entity_runtime_id,
                    attacker_position: ctx.base.position,
                    target_runtime_id: target_id,
                    damage: self.damage,
                    kinetic: None,
                });
            }
        }
        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.charge = 0;
        memory.move_target = None;
        memory.look_target = None;
    }
}

//! Riposte du lama et du lama de marchand : crachat sur l'agresseur (`minecraft:behavior.ranged_attack` du groupe
//! `minecraft:llama_angry`, `minecraft:shooter` → `minecraft:llama_spit`).
//!
//! Relevé sur BDS 1.26.70.3 (`monstres/lama`, joueur à 3 blocs qui frappe le lama une fois) : clé 6 et drapeau
//! ANGRY au coup, `mob.warning` au tick suivant, `warn` et drapeau CHARGED 20 ticks après le coup (`charge_charged_trigger`
//! d'une seconde), CHARGED retiré 39 ticks après, crachat 41 ticks après (`charge_shoot_trigger` de deux secondes),
//! colère finie 80 ticks après (`minecraft:angry` de 4 s) : ANGRY retiré, clé 6 à zéro.

use super::behavior::Executor;
use super::memory::Memory;
use super::{AiEffect, ExecCtx};
use crate::entity::EntityBase;

/// Colère du lama frappé (`duration` de `minecraft:angry`, 4 s).
pub const ANGER_TICKS: u32 = 80;
const CHARGED_AT: u32 = 20;
const UNCHARGED_AT: u32 = 39;
const SHOOT_AT: u32 = 41;
/// `power` de `llama_spit.json`, en blocs par tick de jeu.
const SPIT_SPEED: f32 = 1.5;
/// Départ du crachat : yeux du lama (0,9 de sa hauteur de 1,87) moins le décalage de 0,1 de `llama_spit.json`, un bloc
/// devant lui vers la cible (AddActor relevé à 1,583 bloc au-dessus des pieds et 1 bloc vers le joueur).
const SPIT_HEIGHT: f32 = 1.583;
const SPIT_FORWARD: f32 = 1.0;
/// `impact_damage` de `llama_spit.json`.
const SPIT_DAMAGE: f32 = 1.0;

/// Les espèces qui crachent sur leur agresseur.
pub fn spits(kind: crate::mob_entities::MobKind) -> bool {
    matches!(
        kind,
        crate::mob_entities::MobKind::Llama | crate::mob_entities::MobKind::TraderLlama
    )
}

/// Un seul crachat par colère : BDS 1.26.70.3 ne recharge pas dans les 38 ticks de colère qui suivent le crachat.
#[derive(Default)]
pub(super) struct SpitExecutor {
    /// Ticks depuis le coup qui a mis le lama en colère.
    tick: u32,
    /// Colère restante au tick précédent : une colère qui remonte est un nouveau coup.
    anger: u32,
}

impl Executor for SpitExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.tick = 0;
        self.anger = memory.aggro_ticks;
        memory.move_target = None;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let Some(target_id) = ctx.memory.aggro_target else {
            return false;
        };
        let Some(target) = ctx
            .players
            .iter()
            .find(|p| p.runtime_id == target_id)
            .map(|p| p.position)
        else {
            return false;
        };
        if ctx.memory.aggro_ticks > self.anger {
            self.tick = 0;
            ctx.memory.charged = false;
        }
        self.anger = ctx.memory.aggro_ticks;
        let tick = self.tick;
        self.tick = self.tick.saturating_add(1);
        let feet = ctx.base.position;
        ctx.memory.move_target = None;
        ctx.memory.look_target = Some([
            f64::from(target[0]),
            f64::from(target[1]) + 1.62,
            f64::from(target[2]),
        ]);
        match tick {
            CHARGED_AT => ctx.memory.charged = true,
            UNCHARGED_AT => ctx.memory.charged = false,
            SHOOT_AT => {
                let (dx, dz) = (target[0] - feet[0], target[2] - feet[2]);
                let horizontal = dx.hypot(dz).max(1e-6);
                let from = [
                    feet[0] + dx / horizontal * SPIT_FORWARD,
                    feet[1] + SPIT_HEIGHT,
                    feet[2] + dz / horizontal * SPIT_FORWARD,
                ];
                // Java `Llama::spit` : visée au tiers de la hauteur de la cible, relevée de 0,2 × la distance
                // horizontale ; même direction sur BDS à la dispersion près.
                let aim = [
                    target[0] - from[0],
                    target[1] + 1.8 / 3.0 - from[1],
                    target[2] - from[2],
                ];
                let lift = aim[0].hypot(aim[2]) * 0.2;
                let dir = [aim[0], aim[1] + lift, aim[2]];
                let length = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2])
                    .sqrt()
                    .max(1e-6);
                // shortcut: dispersion du tir (`uncertainty_base` 10 de `llama_spit.json`) non tirée, à reprendre avec plusieurs crachats relevés.
                ctx.effects.push(AiEffect::ShootFireball {
                    shooter_runtime_id: ctx.base.entity_runtime_id,
                    from,
                    velocity: dir.map(|c| c / length * SPIT_SPEED),
                    damage: SPIT_DAMAGE,
                    actor_type: "minecraft:llama_spit",
                    homing_target: None,
                    target: Some(target_id),
                });
            }
            _ => {}
        }
        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.tick = 0;
        memory.charged = false;
        memory.look_target = None;
    }
}

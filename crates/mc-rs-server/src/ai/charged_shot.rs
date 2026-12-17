//! Tir chargé de `minecraft:behavior.ranged_attack` avec une charge visible (`charge_shoot_trigger`) : blaze et
//! ghast. Drapeau CHARGED et son `warn` au début de la charge, CHARGED baissé deux ticks avant le premier tir, une
//! salve, puis un repos avant la charge suivante.
//!
//! Relevé sur BDS 1.26.70.3 (`volants-restes/blaze-tirs`, `blaze-haut`, `ghast-tirs`, au tick près sur quatre cycles
//! du blaze et cinq du ghast) :
//!
//! - blaze : charge dès la prise de cible, tirs 81, 87 et 93 ticks après le début de la charge, charge suivante
//!   80 ticks après le dernier tir (le tirage de 3 à 5 s de `attack_interval` n'apparaît pas : 80 ticks à chaque
//!   relevé) ;
//! - ghast : charge 19 ticks après la prise de cible, tir 21 ticks après le début de la charge, charge suivante
//!   60 ticks après le tir ;
//! - le projectile part à un bloc du milieu du tireur vers la cible, `offset` de sa définition en hauteur (blaze
//!   + 0,5, ghast − 1,5), vers le milieu de la cible.

use rand::Rng;

use super::behavior::Executor;
use super::memory::Memory;
use super::{AiEffect, ExecCtx};
use crate::entity::EntityBase;

/// Espèces dont la charge se voit (drapeau CHARGED, son `warn`), recopiée par `mob_entities`.
pub fn charges(kind: crate::mob_entities::MobKind) -> bool {
    use crate::mob_entities::MobKind;
    matches!(kind, MobKind::Blaze | MobKind::Ghast)
}

/// Hauteur du joueur visé : la visée part vers le milieu de sa boîte.
const TARGET_HEIGHT: f32 = 1.8;
/// Écart du départ vers la cible, à l'horizontale.
const MUZZLE_FORWARD: f32 = 1.0;
/// Le drapeau CHARGED tombe deux ticks avant le premier tir.
const UNCHARGE_LEAD: u32 = 2;
/// Bruit gaussien par unité de `uncertainty_base`, sur la direction normalisée (Java `Projectile::shoot`).
const UNCERTAINTY_SCALE: f32 = 0.0075;

/// Réglages d'un tir chargé.
#[derive(Clone, Copy, Debug)]
pub struct ShotSpec {
    /// Type d'entité du projectile.
    pub projectile: &'static str,
    /// `power` du projectile, en blocs par tick de jeu.
    pub power: f32,
    /// `uncertainty_base` du projectile.
    pub uncertainty: f32,
    /// Départ au-dessus du milieu du tireur (`offset` du projectile).
    pub muzzle: f32,
    /// `impact_damage` du projectile.
    pub damage: f32,
    /// Ticks entre la prise de cible et le début de la première charge.
    pub first_charge: u32,
    /// Ticks entre le début de la charge et le premier tir.
    pub charge: u32,
    /// Tirs d'une salve et ticks entre deux tirs.
    pub burst: u32,
    pub burst_interval: u32,
    /// Ticks entre le dernier tir d'une salve et la charge suivante.
    pub rest: u32,
    /// Portée de l'attaque (`attack_radius` ou `attack_range`).
    pub range: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// Charge suivante dans `n` ticks.
    Waiting(u32),
    /// Charge commencée depuis `n` ticks.
    Charging(u32),
    /// `left` tirs restants, prochain dans `next` ticks.
    Bursting { left: u32, next: u32 },
}

pub(super) struct ChargedShotExecutor {
    spec: ShotSpec,
    phase: Phase,
}

impl ChargedShotExecutor {
    pub fn new(spec: ShotSpec) -> Self {
        Self {
            spec,
            phase: Phase::Waiting(spec.first_charge),
        }
    }

    /// Un tick du cycle : `true` quand un tir part ce tick.
    fn advance(&mut self, memory: &mut Memory) -> bool {
        let spec = self.spec;
        let mut shoot = false;
        self.phase = match self.phase {
            Phase::Waiting(0) | Phase::Charging(0) => {
                memory.charged = true;
                Phase::Charging(1)
            }
            Phase::Waiting(n) => Phase::Waiting(n - 1),
            Phase::Charging(n) => {
                if n + UNCHARGE_LEAD >= spec.charge {
                    memory.charged = false;
                }
                if n >= spec.charge {
                    shoot = true;
                    next_after_shot(spec, spec.burst.saturating_sub(1))
                } else {
                    Phase::Charging(n + 1)
                }
            }
            Phase::Bursting { left, next: 0 } => {
                shoot = true;
                next_after_shot(spec, left - 1)
            }
            Phase::Bursting { left, next } => Phase::Bursting {
                left,
                next: next - 1,
            },
        };
        shoot
    }
}

/// Phase qui suit un tir quand il en reste `left` dans la salve.
fn next_after_shot(spec: ShotSpec, left: u32) -> Phase {
    if left == 0 {
        Phase::Waiting(spec.rest - 1)
    } else {
        Phase::Bursting {
            left,
            next: spec.burst_interval - 1,
        }
    }
}

/// Vitesse d'un tir vers `aim` : direction normalisée, bruit gaussien de `uncertainty` × 0,0075 par composante,
/// puis `power` (Java `Projectile::shoot` ; sur BDS 1.26.70.3, les petites boules de feu du blaze s'écartent de
/// 0,09 en moyenne de la direction du joueur, à 1,16 à 1,39 bloc par tick pour un `power` de 1,3).
pub fn shot_velocity(aim: [f32; 3], power: f32, uncertainty: f32, rng: &mut impl Rng) -> [f32; 3] {
    let length = (aim[0] * aim[0] + aim[1] * aim[1] + aim[2] * aim[2])
        .sqrt()
        .max(1e-6);
    aim.map(|c| (c / length + gaussian(rng) * UNCERTAINTY_SCALE * uncertainty) * power)
}

/// Tirage d'une loi normale centrée réduite (Box-Muller).
fn gaussian(rng: &mut impl Rng) -> f32 {
    let u: f32 = rng.gen_range(f32::EPSILON..1.0);
    let v: f32 = rng.gen();
    (-2.0 * u.ln()).sqrt() * (std::f32::consts::TAU * v).cos()
}

impl Executor for ChargedShotExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.phase = Phase::Waiting(self.spec.first_charge);
        memory.charged = false;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let Some(target_id) = ctx.memory.target() else {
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
        let (_, height) = ctx.kind.size();
        let feet = ctx.base.position;
        let middle = [feet[0], feet[1] + height / 2.0, feet[2]];
        let aimed = [target[0], target[1] + TARGET_HEIGHT / 2.0, target[2]];
        ctx.memory.look_target = Some(aimed.map(f64::from));
        let out_of_range = (0..3).map(|i| (aimed[i] - middle[i]).powi(2)).sum::<f32>()
            > self.spec.range * self.spec.range;
        if out_of_range {
            return true;
        }
        if !self.advance(ctx.memory) {
            return true;
        }
        let (dx, dz) = (aimed[0] - middle[0], aimed[2] - middle[2]);
        let horizontal = dx.hypot(dz).max(1e-6);
        let from = [
            middle[0] + dx / horizontal * MUZZLE_FORWARD,
            middle[1] + self.spec.muzzle,
            middle[2] + dz / horizontal * MUZZLE_FORWARD,
        ];
        let aim = [aimed[0] - from[0], aimed[1] - from[1], aimed[2] - from[2]];
        let velocity = shot_velocity(
            aim,
            self.spec.power,
            self.spec.uncertainty,
            &mut rand::thread_rng(),
        );
        ctx.effects.push(AiEffect::ShootFireball {
            shooter_runtime_id: ctx.base.entity_runtime_id,
            from,
            velocity,
            damage: self.spec.damage,
            actor_type: self.spec.projectile,
            homing_target: None,
            target: Some(target_id),
        });
        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.charged = false;
        memory.look_target = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blaze() -> ShotSpec {
        ShotSpec {
            projectile: "minecraft:small_fireball",
            power: 1.3,
            uncertainty: 10.0,
            muzzle: 0.5,
            damage: 5.0,
            first_charge: 0,
            charge: 81,
            burst: 3,
            burst_interval: 6,
            rest: 80,
            range: 48.0,
        }
    }

    /// Ticks des tirs et du drapeau CHARGED sur `ticks` ticks.
    fn timeline(spec: ShotSpec, ticks: u32) -> (Vec<u32>, Vec<(u32, bool)>) {
        let mut executor = ChargedShotExecutor::new(spec);
        let mut memory = Memory::default();
        let (mut shots, mut flags) = (Vec::new(), Vec::new());
        let mut charged = false;
        for tick in 0..ticks {
            if executor.advance(&mut memory) {
                shots.push(tick);
            }
            if memory.charged != charged {
                charged = memory.charged;
                flags.push((tick, charged));
            }
        }
        (shots, flags)
    }

    #[test]
    fn blaze_bursts_like_bds() {
        let (shots, flags) = timeline(blaze(), 300);
        assert_eq!(shots, [81, 87, 93, 254, 260, 266]);
        assert_eq!(flags, [(0, true), (79, false), (173, true), (252, false)]);
    }

    #[test]
    fn ghast_shoots_once_per_charge() {
        let spec = ShotSpec {
            first_charge: 19,
            charge: 21,
            burst: 1,
            rest: 60,
            ..blaze()
        };
        let (shots, flags) = timeline(spec, 200);
        assert_eq!(shots, [40, 121]);
        assert_eq!(flags[..2], [(19, true), (38, false)]);
        assert_eq!(flags[2], (100, true));
    }
}

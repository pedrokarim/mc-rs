//! Executors — la logique exécutée par les behaviors. Port de
//! `server/.../ai/executor/` d'Allay (MeleeAttack, FlatRandomRoam) + un Panic/Flee.

use rand::Rng;

use super::behavior::Executor;
use super::memory::Memory;
use super::{AiEffect, ExecCtx};
use crate::entity::EntityBase;

/// Distance² « cible atteinte » pour le roam.
const TARGET_REACHED_DIST_SQ: f64 = 1.0;
/// Ticks de jeu sans progrès avant d'abandonner une cible de roam.
const MAX_STUCK_TICKS: u32 = 40;
/// Intervalle d'errance : entre deux balades, le mob attend (chance 1/INTERVAL
/// par tick de jeu) avant de choisir une nouvelle destination. Fidèle à vanilla
/// `minecraft:behavior.random_stroll` (`interval` défaut 120 ticks).
const ROAM_INTERVAL: u32 = 120;

/// Position 3D d'un joueur par runtime id (cherchée dans le snapshot).
fn player_pos(players: &[super::PlayerSnapshot], runtime_id: u64) -> Option<[f32; 3]> {
    players
        .iter()
        .find(|p| p.runtime_id == runtime_id && p.is_attackable())
        .map(|p| p.position)
}

/// Distance² 3D entre deux positions.
fn dist_sq(a: [f32; 3], b: [f32; 3]) -> f64 {
    let dx = (a[0] - b[0]) as f64;
    let dy = (a[1] - b[1]) as f64;
    let dz = (a[2] - b[2]) as f64;
    dx * dx + dy * dy + dz * dz
}

mod avoid;
mod flying;
mod melee;
mod ranged;
mod roam;
mod special;

pub use avoid::*;
pub use flying::*;
pub use melee::*;
pub use ranged::*;
pub use roam::*;
pub use special::*;

#[cfg(test)]
mod tests;

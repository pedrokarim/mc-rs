//! Minerais de redstone (`redstone_ore`, `deepslate_redstone_ore` et leurs formes allumées), port de PMMP
//! `RedstoneOre`, corrigé d'après BDS 1.26.70.3 (suite `blocs-masse`, harnais `minerais-*`) : le premier coup du
//! joueur allume le minerai (le StartBreak, avant les fissures, dont la particule porte déjà l'état allumé),
//! alors qu'un voisin qui change ne l'allume pas (PMMP `onNearbyBlockChange` l'allume).

use super::super::behavior::{Behavior, InteractContext};
use super::super::state;
use super::super::world::BlockWorld;

pub struct RedstoneOre;
pub static REDSTONE_ORE: RedstoneOre = RedstoneOre;

/// Forme allumée ou éteinte d'un minerai de redstone (les deux n'ont pas d'état).
fn with_lit(id: u32, lit: bool) -> Option<u32> {
    let short = state::short_name(id);
    let base = short.strip_prefix("lit_").unwrap_or(short);
    if lit {
        state::default_state(&format!("lit_{base}"))
    } else {
        state::default_state(base)
    }
}

fn is_lit(id: u32) -> bool {
    state::short_name(id).starts_with("lit_")
}

/// Allume le minerai s'il ne l'est pas.
fn light(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    if !is_lit(id) {
        if let Some(lit) = with_lit(id, true) {
            w.set(pos, lit);
        }
    }
}

impl Behavior for RedstoneOre {
    /// BDS : le coup allume le minerai, puis le cassage continue.
    fn on_attack(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32, _creative: bool) -> bool {
        light(w, pos, id);
        false
    }

    /// PMMP `onInteract` : allume, sans arrêter la pose d'un bloc.
    // shortcut: le joueur ou une entité qui marche sur le minerai ne l'allume pas encore (BDS le fait), à brancher
    // quand le banc saura faire marcher le bot sur un bloc posé
    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        _ctx: &mut InteractContext,
    ) -> bool {
        light(w, pos, id);
        false
    }

    fn ticks_randomly(&self, id: u32) -> bool {
        is_lit(id)
    }

    /// PMMP `onRandomTick` : le minerai allumé s'éteint.
    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if is_lit(id) {
            if let Some(unlit) = with_lit(id, false) {
                w.set(pos, unlit);
            }
        }
    }
}

/// Comportement d'un nom de la palette.
pub fn behavior_for(short: &str) -> Option<&'static dyn Behavior> {
    match short {
        "redstone_ore"
        | "lit_redstone_ore"
        | "deepslate_redstone_ore"
        | "lit_deepslate_redstone_ore" => Some(&REDSTONE_ORE),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lit_forms_swap_both_ways() {
        for name in ["redstone_ore", "deepslate_redstone_ore"] {
            let unlit = state::default_state(name).unwrap();
            let lit = with_lit(unlit, true).unwrap();
            assert_eq!(state::short_name(lit), format!("lit_{name}"));
            assert_eq!(with_lit(lit, false), Some(unlit));
            assert!(is_lit(lit) && !is_lit(unlit));
        }
    }
}

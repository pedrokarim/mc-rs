//! Répéteur et comparateur (Allay `BlockRedstoneDiodeBaseComponentImpl`, `BlockRedstoneRepeaterBaseComponentImpl`,
//! `BlockRedstoneComparatorBaseComponentImpl`).
//!
//! `minecraft:cardinal_direction` désigne le côté de l'entrée : le joueur qui pose regarde vers la sortie
//! (Allay : direction opposée au regard). Répéteur : délai `repeater_delay` + 1 ticks de redstone (2 ticks de
//! jeu chacun), sortie 15, verrouillé par un répéteur ou un comparateur alimenté qui pointe sur son côté.
//! Comparateur : 1 tick de redstone, sortie gardée dans son block entity (`OutputSignal`), comparaison
//! (`output_subtract_bit` 0) ou soustraction, lecture des conteneurs et des blocs qui ont une valeur pour lui.

use super::{
    components, emitted, is_conductor, is_wire, notify_around, strong_power, wire, MAX_POWER,
};
use crate::block::behavior::{Behavior, InteractContext, PlaceContext, Transaction};
use crate::block::facing::Facing;
use crate::block::physics;
use crate::block::state;
use crate::block::world::BlockWorld;
use crate::block_entities::{BlockEntity, BlockEntityKind};

const CARDINAL: &str = "minecraft:cardinal_direction";
/// Un tick de redstone, en ticks de jeu.
const REDSTONE_TICK: u64 = 2;

/// Côté de l'entrée.
pub fn input_face(id: u32) -> Option<Facing> {
    Facing::from_cardinal_name(state::get_str(id, CARDINAL)?)
}

/// Côté de la sortie.
pub fn output_face(id: u32) -> Option<Facing> {
    input_face(id).map(Facing::opposite)
}

fn is_diode(id: u32) -> bool {
    matches!(
        state::short_name(id),
        "unpowered_repeater" | "powered_repeater" | "unpowered_comparator" | "powered_comparator"
    )
}

fn is_powered_diode(id: u32) -> bool {
    matches!(
        state::short_name(id),
        "powered_repeater" | "powered_comparator"
    )
}

/// Vanilla `DiodeBlock::canSurvive` : dessus plein du bloc du dessous.
fn supported(w: &BlockWorld, pos: [i32; 3]) -> bool {
    physics::support(w.side(pos, Facing::Down), Facing::Up).is_full()
}

/// Allay `calculateInputStrength` : puissance qui arrive par l'entrée, niveau du fil compris.
fn input_strength(w: &BlockWorld, pos: [i32; 3], id: u32) -> u8 {
    let Some(face) = input_face(id) else {
        return 0;
    };
    let input = face.side(pos);
    let input_id = w.get(input);
    let mut power = emitted(w, input, face.opposite(), false);
    if is_wire(input_id) {
        power = power.max(wire::signal(input_id));
    }
    power
}

/// Puissance d'un côté pour le verrouillage du répéteur : seulement d'un répéteur ou d'un comparateur.
fn diode_side_power(w: &BlockWorld, pos: [i32; 3], side: Facing) -> u8 {
    let other = side.side(pos);
    let other_id = w.get(other);
    if !is_diode(other_id) {
        return 0;
    }
    strong_power(w, other, other_id, side.opposite())
}

/// Puissance des côtés du comparateur (Allay `getPowerFromSide`) : fil (son niveau), bloc de redstone (15),
/// autre source (sa puissance forte vers le comparateur).
fn comparator_side_power(w: &BlockWorld, pos: [i32; 3], side: Facing) -> u8 {
    let other = side.side(pos);
    let other_id = w.get(other);
    if !components::is_signal_source(other_id) && state::short_name(other_id) != "redstone_block" {
        return 0;
    }
    if is_wire(other_id) {
        return wire::signal(other_id);
    }
    if state::short_name(other_id) == "redstone_block" {
        return MAX_POWER;
    }
    strong_power(w, other, other_id, side.opposite())
}

fn sides_power(id: u32, f: impl Fn(Facing) -> u8) -> u8 {
    let Some(out) = output_face(id) else {
        return 0;
    };
    f(out.rotate_y(false)).max(f(out.rotate_y(true)))
}

/// Pose commune : appui plein dessous, entrée du côté du joueur.
fn place_diode(w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
    if !supported(w, ctx.replace_pos) {
        return false;
    }
    let mut id = ctx.block;
    if let Some(facing) = super::super::families::player_facing(ctx) {
        id =
            state::with_str(id, CARDINAL, facing.opposite().cardinal_name().unwrap()).unwrap_or(id);
    }
    tx.add(ctx.replace_pos, id);
    true
}

/// Changement de sortie : voisins du composant et du bloc devant lui (Allay `updateNeighborsOnStateChange`).
fn notify_output(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    w.update_around(pos);
    if let Some(out) = output_face(id) {
        notify_around(w, out.side(pos));
    }
}

// ---------------------------------------------------------------------------------------------- Répéteur

pub struct Repeater;

impl Repeater {
    fn delay(id: u32) -> u64 {
        (state::get_int(id, "repeater_delay").unwrap_or(0) as u64 + 1) * REDSTONE_TICK
    }

    fn locked(w: &BlockWorld, pos: [i32; 3], id: u32) -> bool {
        sides_power(id, |side| diode_side_power(w, pos, side)) > 0
    }

    fn switch(w: &mut BlockWorld, pos: [i32; 3], id: u32, powered: bool) {
        let name = if powered {
            "minecraft:powered_repeater"
        } else {
            "minecraft:unpowered_repeater"
        };
        if let Some(new_id) = state::convert(id, name) {
            w.set(pos, new_id);
            notify_output(w, pos, new_id);
        }
    }
}

impl Behavior for Repeater {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        place_diode(w, ctx, tx)
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        _ctx: &mut InteractContext,
    ) -> bool {
        let delay = (state::get_int(id, "repeater_delay").unwrap_or(0) + 1) % 4;
        if let Some(new_id) = state::with_int(id, "repeater_delay", delay) {
            w.set(pos, new_id);
        }
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if !supported(w, pos) {
            w.break_naturally(pos);
            return;
        }
        if Self::locked(w, pos, id) || w.is_scheduled(pos) {
            return;
        }
        if is_powered_diode(id) != (input_strength(w, pos, id) > 0) {
            let delay = super::capacitor_delay(w, Self::delay(id));
            w.schedule(pos, delay);
        }
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if Self::locked(w, pos, id) {
            return;
        }
        let should = input_strength(w, pos, id) > 0;
        let powered = is_powered_diode(id);
        if powered && !should {
            Self::switch(w, pos, id, false);
        } else if !powered {
            // L'entrée a pu retomber pendant le délai : l'impulsion passe quand même, puis s'éteint au délai
            // suivant (longueur minimale = délai).
            Self::switch(w, pos, id, true);
            if !should {
                w.schedule(pos, Self::delay(id));
            }
        }
    }

    fn weak_power(&self, _w: &BlockWorld, _pos: [i32; 3], id: u32, face: Facing) -> u8 {
        if is_powered_diode(id) && output_face(id) == Some(face) {
            MAX_POWER
        } else {
            0
        }
    }

    fn strong_power(&self, w: &BlockWorld, pos: [i32; 3], id: u32, face: Facing) -> u8 {
        self.weak_power(w, pos, id, face)
    }
}

// -------------------------------------------------------------------------------------------- Comparateur

pub struct Comparator;

impl Comparator {
    fn subtract(id: u32) -> bool {
        state::get_bool(id, "output_subtract_bit").unwrap_or(false)
    }

    pub fn output(w: &BlockWorld, pos: [i32; 3]) -> u8 {
        w.block_entity(pos)
            .filter(|be| be.kind == BlockEntityKind::Comparator)
            .map_or(0, |be| be.output_signal)
    }

    fn set_output(w: &mut BlockWorld, pos: [i32; 3], signal: u8) {
        match w.block_entity_mut(pos) {
            Some(be) if be.kind == BlockEntityKind::Comparator => be.output_signal = signal,
            _ => {
                let mut be = BlockEntity::new(BlockEntityKind::Comparator, pos);
                be.output_signal = signal;
                w.set_block_entity(be);
            }
        }
    }

    /// Allay `calculateInputStrength` du comparateur : valeur lue sur le bloc d'entrée (conteneur…), ou à
    /// travers un conducteur sur le bloc d'après, sinon la puissance reçue.
    fn input(w: &BlockWorld, pos: [i32; 3], id: u32) -> u8 {
        let mut power = input_strength(w, pos, id);
        let Some(face) = input_face(id) else {
            return power;
        };
        let input = face.side(pos);
        let input_id = w.get(input);
        if let Some(value) = super::sources::comparator_value(w, input, input_id) {
            power = value;
        } else if power < MAX_POWER && is_conductor(input_id) {
            let behind = face.side(input);
            if let Some(value) = super::sources::comparator_value(w, behind, w.get(behind)) {
                power = value;
            }
        }
        power
    }

    /// Vanilla `ComparatorBlock::calculateOutputSignal`.
    fn compute(w: &BlockWorld, pos: [i32; 3], id: u32) -> u8 {
        let input = Self::input(w, pos, id);
        let side = sides_power(id, |s| comparator_side_power(w, pos, s));
        if Self::subtract(id) {
            input.saturating_sub(side)
        } else if input >= side {
            input
        } else {
            0
        }
    }

    /// Vanilla `ComparatorBlock::shouldTurnOn`.
    fn should_turn_on(w: &BlockWorld, pos: [i32; 3], id: u32) -> bool {
        let input = Self::input(w, pos, id);
        if input == 0 {
            return false;
        }
        let side = sides_power(id, |s| comparator_side_power(w, pos, s));
        input > side || (input == side && !Self::subtract(id))
    }

    /// Vanilla `ComparatorBlock::checkTickOnNeighbor` : programme la mise à jour si la sortie ou l'état doit
    /// changer et qu'aucune n'est déjà prévue.
    fn update(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if w.is_scheduled(pos) {
            return;
        }
        if Self::compute(w, pos, id) != Self::output(w, pos)
            || is_powered_diode(id) != Self::should_turn_on(w, pos, id)
        {
            let delay = super::capacitor_delay(w, REDSTONE_TICK);
            w.schedule(pos, delay);
        }
    }

    /// Vanilla `ComparatorBlock::refreshOutputState`.
    fn refresh(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let new = Self::compute(w, pos, id);
        let old = Self::output(w, pos);
        Self::set_output(w, pos, new);
        if old == new && Self::subtract(id) {
            return;
        }
        let should = Self::should_turn_on(w, pos, id);
        let name = if should {
            "minecraft:powered_comparator"
        } else {
            "minecraft:unpowered_comparator"
        };
        let new_id = state::convert(id, name)
            .and_then(|i| state::with_bool(i, "output_lit_bit", should))
            .unwrap_or(id);
        if new_id != id {
            w.set(pos, new_id);
        }
        notify_output(w, pos, new_id);
    }
}

impl Behavior for Comparator {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        place_diode(w, ctx, tx)
    }

    fn on_post_place(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        Self::set_output(w, pos, 0);
        Self::update(w, pos, id);
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        _ctx: &mut InteractContext,
    ) -> bool {
        let Some(new_id) = state::with_bool(id, "output_subtract_bit", !Self::subtract(id)) else {
            return false;
        };
        w.set(pos, new_id);
        w.block_sound("random.click", pos, new_id);
        Self::refresh(w, pos, new_id);
        true
    }

    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        w.remove_block_entity(pos);
        w.remove(pos);
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if !supported(w, pos) {
            w.break_naturally(pos);
            return;
        }
        Self::update(w, pos, id);
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        Self::refresh(w, pos, id);
    }

    fn weak_power(&self, w: &BlockWorld, pos: [i32; 3], id: u32, face: Facing) -> u8 {
        if is_powered_diode(id) && output_face(id) == Some(face) {
            Self::output(w, pos)
        } else {
            0
        }
    }

    fn strong_power(&self, w: &BlockWorld, pos: [i32; 3], id: u32, face: Facing) -> u8 {
        self.weak_power(w, pos, id, face)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run};
    use crate::world::block_registry::BLOCKS;

    fn repeater(input: &str, delay: i32) -> u32 {
        let id =
            state::with_str(BLOCKS.get("minecraft:unpowered_repeater"), CARDINAL, input).unwrap();
        state::with_int(id, "repeater_delay", delay).unwrap()
    }

    #[test]
    fn repeater_delays_by_its_setting_and_powers_forward() {
        let mut cache = flat_cache("repeater");
        let y = ground(&mut cache);
        // Entrée à l'ouest, sortie à l'est, délai 3 (4 ticks de redstone, 8 ticks de jeu).
        cache.set_block(1, y, 0, repeater("west", 3));
        cache.set_block(2, y, 0, BLOCKS.get("minecraft:redstone_lamp"));
        run(&mut cache, 1);
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:redstone_block"));
        run(&mut cache, 8);
        assert_eq!(
            state::short_name(block(&cache, [1, y, 0])),
            "unpowered_repeater"
        );
        run(&mut cache, 1);
        assert_eq!(
            state::short_name(block(&cache, [1, y, 0])),
            "powered_repeater"
        );
        assert_eq!(
            state::short_name(block(&cache, [2, y, 0])),
            "lit_redstone_lamp"
        );
    }

    #[test]
    fn comparator_subtracts_side_power() {
        let mut cache = flat_cache("comparator");
        let y = ground(&mut cache);
        let comparator = state::with_bool(
            state::with_str(
                BLOCKS.get("minecraft:unpowered_comparator"),
                CARDINAL,
                "west",
            )
            .unwrap(),
            "output_subtract_bit",
            true,
        )
        .unwrap();
        cache.set_block(1, y, 0, comparator);
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:redstone_block"));
        // Côté nord : fil alimenté à 13 par une ligne de deux fils depuis un bloc de redstone.
        let wire = BLOCKS.get("minecraft:redstone_wire");
        cache.set_block(1, y, -1, wire);
        cache.set_block(1, y, -2, wire);
        cache.set_block(1, y, -3, wire);
        cache.set_block(1, y, -4, BLOCKS.get("minecraft:redstone_block"));
        run(&mut cache, 4);
        assert_eq!(wire::signal(block(&cache, [1, y, -1])), 13);
        let w = BlockWorld::new(&mut cache);
        assert_eq!(Comparator::output(&w, [1, y, 0]), 2);
        assert_eq!(
            state::short_name(block(&cache, [1, y, 0])),
            "powered_comparator"
        );
    }
}

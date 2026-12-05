//! Boutons et leviers : PMMP `Button` (`StoneButton` 20 ticks, `WoodenButton` 30 ticks) et `Lever`, encodés
//! comme `encodeButton` (`facing_direction`, `button_pressed_bit`) et le modèle `LEVER` (`lever_direction`,
//! `open_bit`).
//!
//! Sons relevés sur BDS 1.26.66.1 : `button.click_on` / `button.click_off` pour les deux, avec le nouvel état du
//! bloc (PMMP envoie `power.on` / `power.off` sans bloc).
//!
//! Redstone : les deux émettent 15 quand ils sont actifs (`weak_power`, et `strong_power` vers leur bloc
//! d'appui). Chaque changement d'état passe par `redstone::on_state_change`, qui prévient leurs voisins et ceux
//! de leur bloc d'appui.

use super::adjacent_support;
use crate::block::behavior::{Behavior, InteractContext, PlaceContext, Transaction};
use crate::block::facing::{self, Facing};
use crate::block::state;
use crate::block::world::BlockWorld;

// -------------------------------------------------------------------------------------------- Boutons

pub struct Button;

impl Button {
    fn facing(id: u32) -> Option<Facing> {
        Facing::from_index(state::get_int(id, "facing_direction")?)
    }

    fn pressed(id: u32) -> bool {
        state::get_bool(id, "button_pressed_bit").unwrap_or(false)
    }

    /// PMMP `getActivationTime`.
    fn activation_time(id: u32) -> u64 {
        match state::short_name(id) {
            "stone_button" | "polished_blackstone_button" => 20,
            _ => 30,
        }
    }

    /// PMMP `Button::canBeSupportedAt` : appui central sur le bloc derrière le bouton.
    fn supported(w: &BlockWorld, pos: [i32; 3], facing: Facing) -> bool {
        adjacent_support(w, pos, facing.opposite()).has_center_support()
    }
}

impl Behavior for Button {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        if !Self::supported(w, ctx.replace_pos, ctx.face) {
            return false;
        }
        let Some(id) = state::with_int(ctx.block, "facing_direction", ctx.face.index() as i32)
        else {
            return false;
        };
        tx.add(ctx.replace_pos, id);
        true
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        _ctx: &mut InteractContext,
    ) -> bool {
        if !Self::pressed(id) {
            if let Some(pressed) = state::with_bool(id, "button_pressed_bit", true) {
                w.set(pos, pressed);
                w.schedule(pos, Self::activation_time(id));
                // Son et état comme BDS 1.26.66.1 (PMMP : `RedstonePowerOnSound`, « power.on »).
                w.block_sound("button.click_on", pos, pressed);
            }
        }
        true
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if Self::pressed(id) {
            if let Some(released) = state::with_bool(id, "button_pressed_bit", false) {
                w.set(pos, released);
                w.block_sound("button.click_off", pos, released);
            }
        }
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if let Some(facing) = Self::facing(id) {
            if !Self::supported(w, pos, facing) {
                w.break_naturally(pos);
            }
        }
    }

    fn weak_power(&self, _w: &BlockWorld, _pos: [i32; 3], id: u32, _face: Facing) -> u8 {
        if Self::pressed(id) {
            15
        } else {
            0
        }
    }

    fn strong_power(&self, _w: &BlockWorld, _pos: [i32; 3], id: u32, face: Facing) -> u8 {
        // Vers le bloc d'appui seulement.
        if Self::pressed(id) && Self::facing(id).map(Facing::opposite) == Some(face) {
            15
        } else {
            0
        }
    }
}

// -------------------------------------------------------------------------------------------- Leviers

pub struct Lever;

/// Valeurs de `lever_direction` (PMMP `ValueMappings::leverFacing`) et face d'attache correspondante.
fn lever_face(direction: &str) -> Option<Facing> {
    Some(match direction {
        "up_east_west" | "up_north_south" => Facing::Up,
        "down_east_west" | "down_north_south" => Facing::Down,
        "north" => Facing::North,
        "south" => Facing::South,
        "west" => Facing::West,
        "east" => Facing::East,
        _ => return None,
    })
}

impl Lever {
    fn face(id: u32) -> Option<Facing> {
        lever_face(state::get_str(id, "lever_direction")?)
    }

    fn on(id: u32) -> bool {
        state::get_bool(id, "open_bit").unwrap_or(false)
    }

    /// PMMP `Lever::canBeSupportedAt($block, $face)` : appui central de ce côté.
    fn supported(w: &BlockWorld, pos: [i32; 3], toward: Facing) -> bool {
        adjacent_support(w, pos, toward).has_center_support()
    }
}

impl Behavior for Lever {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        if !Self::supported(w, ctx.replace_pos, ctx.face.opposite()) {
            return false;
        }
        // PMMP `selectUpDownPos` : axe X si le joueur regarde vers l'est ou l'ouest.
        let axis_x = ctx
            .player
            .is_none_or(|p| facing::horizontal_facing_from_yaw(p.yaw).axis() == facing::Axis::X);
        let direction = match ctx.face {
            Facing::Down if axis_x => "down_east_west",
            Facing::Down => "down_north_south",
            Facing::Up if axis_x => "up_east_west",
            Facing::Up => "up_north_south",
            Facing::North => "north",
            Facing::South => "south",
            Facing::West => "west",
            Facing::East => "east",
        };
        let Some(id) = state::with_str(ctx.block, "lever_direction", direction) else {
            return false;
        };
        tx.add(ctx.replace_pos, id);
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if let Some(face) = Self::face(id) {
            if !Self::supported(w, pos, face.opposite()) {
                w.break_naturally(pos);
            }
        }
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        _ctx: &mut InteractContext,
    ) -> bool {
        let on = !Self::on(id);
        let Some(new_id) = state::with_bool(id, "open_bit", on) else {
            return false;
        };
        w.set(pos, new_id);
        // Comme BDS 1.26.66.1 : les sons du bouton, avec le nouvel état (PMMP : « power.on » / « power.off »).
        let sound = if on {
            "button.click_on"
        } else {
            "button.click_off"
        };
        w.block_sound(sound, pos, new_id);
        true
    }

    fn weak_power(&self, _w: &BlockWorld, _pos: [i32; 3], id: u32, _face: Facing) -> u8 {
        if Self::on(id) {
            15
        } else {
            0
        }
    }

    fn strong_power(&self, _w: &BlockWorld, _pos: [i32; 3], id: u32, face: Facing) -> u8 {
        if Self::on(id) && Self::face(id).map(Facing::opposite) == Some(face) {
            15
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run, use_item};
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn stone_button_releases_after_twenty_ticks() {
        let mut cache = flat_cache("button");
        let y = ground(&mut cache);
        cache.set_block(1, y, 0, BLOCKS.stone);
        use_item(
            &mut cache,
            "minecraft:stone_button",
            [1, y, 0],
            Facing::West,
            [0.0, 0.5, 0.5],
            0.0,
        );
        let id = block(&cache, [0, y, 0]);
        assert_eq!(state::name(id), "minecraft:stone_button");
        assert_eq!(Button::facing(id), Some(Facing::West));
        use_item(
            &mut cache,
            "minecraft:air",
            [0, y, 0],
            Facing::West,
            [0.5; 3],
            0.0,
        );
        assert!(Button::pressed(block(&cache, [0, y, 0])));
        // L'appui, reçu entre deux ticks, appartient au tick qui vient : relâché 20 ticks après lui.
        run(&mut cache, 20);
        assert!(Button::pressed(block(&cache, [0, y, 0])));
        run(&mut cache, 1);
        assert!(!Button::pressed(block(&cache, [0, y, 0])));
    }

    #[test]
    fn button_needs_center_support() {
        let mut cache = flat_cache("button-support");
        let y = ground(&mut cache);
        // Une barrière n'offre qu'un appui central sur ses faces haute et basse, rien sur les côtés.
        cache.set_block(1, y, 0, BLOCKS.get("minecraft:oak_fence"));
        use_item(
            &mut cache,
            "minecraft:stone_button",
            [1, y, 0],
            Facing::West,
            [0.0, 0.5, 0.5],
            0.0,
        );
        assert_eq!(block(&cache, [0, y, 0]), BLOCKS.air);
    }

    #[test]
    fn lever_on_floor_follows_player_axis_and_toggles() {
        let mut cache = flat_cache("lever");
        let y = ground(&mut cache);
        // Joueur tourné vers l'est (yaw 270) : axe X.
        use_item(
            &mut cache,
            "minecraft:lever",
            [0, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            270.0,
        );
        let id = block(&cache, [0, y, 0]);
        assert_eq!(state::get_str(id, "lever_direction"), Some("up_east_west"));
        use_item(
            &mut cache,
            "minecraft:air",
            [0, y, 0],
            Facing::Up,
            [0.5; 3],
            270.0,
        );
        let id = block(&cache, [0, y, 0]);
        assert!(Lever::on(id));
        assert_eq!(
            Lever.strong_power(
                &crate::block::world::BlockWorld::new(&mut cache),
                [0, y, 0],
                id,
                Facing::Down
            ),
            15
        );
        // Sol retiré : le levier tombe.
        cache.set_block(0, y - 1, 0, BLOCKS.air);
        run(&mut cache, 1);
        assert_eq!(block(&cache, [0, y, 0]), BLOCKS.air);
    }
}

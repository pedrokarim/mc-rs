//! Blocs orientés à la pose : PMMP `PillarRotationTrait` (axe de la face cliquée), `FacesOppositePlacingPlayerTrait`
//! (face tournée vers le joueur), `Anvil`, `Stair`, `Slab` (dont la dalle double).
//!
//! Non calculé : la forme d'angle des escaliers (`minecraft:corner`, état de voisinage apparu en 1.26.50,
//! inconnu de PMMP) reste `none`.

use super::player_facing;
use crate::block::behavior::{Behavior, PlaceContext, Transaction};
use crate::block::facing::{self, Axis, Facing};
use crate::block::state;
use crate::block::world::BlockWorld;

const CARDINAL: &str = "minecraft:cardinal_direction";

/// Écrit une direction horizontale dans la propriété que porte le bloc, avec la correspondance de PMMP :
/// `minecraft:cardinal_direction` (`horizontalFacingCardinal`), `facing_direction` des terres cuites vernissées
/// (`horizontalFacingClassic`), `direction` (`horizontalFacingSWNE` : métier à tisser, bibliothèque sculptée,
/// lits).
pub fn write_horizontal(id: u32, facing: Facing) -> Option<u32> {
    if let Some(name) = facing.cardinal_name() {
        if state::has(id, CARDINAL) {
            return state::with_str(id, CARDINAL, name);
        }
    }
    if state::has(id, "facing_direction") {
        return state::with_int(id, "facing_direction", facing.index() as i32);
    }
    if state::has(id, "direction") {
        return state::with_int(id, "direction", facing::swne_value(facing)?);
    }
    None
}

/// Lit la direction horizontale écrite par `write_horizontal`.
pub fn read_horizontal(id: u32) -> Option<Facing> {
    if let Some(name) = state::get_str(id, CARDINAL) {
        return Facing::from_cardinal_name(name);
    }
    if let Some(v) = state::get_int(id, "facing_direction") {
        return Facing::from_index(v);
    }
    facing::from_swne_value(state::get_int(id, "direction")?)
}

/// Blocs de PMMP qui utilisent `FacesOppositePlacingPlayerTrait` (et les fourneaux, `Furnace`).
pub fn faces_opposite_player(short: &str) -> bool {
    matches!(
        short,
        "carved_pumpkin"
            | "lit_pumpkin"
            | "chest"
            | "trapped_chest"
            | "ender_chest"
            | "end_portal_frame"
            | "furnace"
            | "lit_furnace"
            | "blast_furnace"
            | "lit_blast_furnace"
            | "smoker"
            | "lit_smoker"
            | "lectern"
            | "loom"
            | "stonecutter_block"
            | "chiseled_bookshelf"
    ) || short.ends_with("_glazed_terracotta")
}

/// PMMP `FacesOppositePlacingPlayerTrait::place`.
pub fn place_facing_opposite(ctx: &PlaceContext, tx: &mut Transaction) -> bool {
    let mut id = ctx.block;
    if let Some(facing) = player_facing(ctx) {
        id = write_horizontal(id, facing.opposite()).unwrap_or(id);
    }
    tx.add(ctx.replace_pos, id);
    true
}

pub struct FacesOppositePlayer;

impl Behavior for FacesOppositePlayer {
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        place_facing_opposite(ctx, tx)
    }
}

/// PMMP `PillarRotationTrait::place` : axe de la face cliquée.
pub struct Pillar;

impl Behavior for Pillar {
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let axis = match ctx.face.axis() {
            Axis::X => "x",
            Axis::Y => "y",
            Axis::Z => "z",
        };
        tx.add(
            ctx.replace_pos,
            state::with_str(ctx.block, "pillar_axis", axis).unwrap_or(ctx.block),
        );
        true
    }
}

/// PMMP `Anvil::place` : direction du joueur tournée d'un quart de tour antihoraire.
pub struct Anvil;

impl Behavior for Anvil {
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let mut id = ctx.block;
        if let Some(facing) = player_facing(ctx) {
            id = write_horizontal(id, facing.rotate_y(false)).unwrap_or(id);
        }
        tx.add(ctx.replace_pos, id);
        true
    }
}

/// PMMP `Stair::place` (encodage `encodeStairs` : `weirdo_direction` « 5 moins », `upside_down_bit`).
pub struct Stairs;

impl Behavior for Stairs {
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let mut id = ctx.block;
        if let Some(facing) = player_facing(ctx) {
            id = state::with_int(
                id,
                "weirdo_direction",
                facing::five_minus_value(facing).unwrap(),
            )
            .unwrap_or(id);
        }
        let upside_down =
            (ctx.click[1] > 0.5 && ctx.face != Facing::Up) || ctx.face == Facing::Down;
        id = state::with_bool(id, "upside_down_bit", upside_down).unwrap_or(id);
        tx.add(ctx.replace_pos, id);
        true
    }
}

/// Moitié d'une dalle simple.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Half {
    Top,
    Bottom,
}

fn half(id: u32) -> Option<Half> {
    match state::get_str(id, "minecraft:vertical_half")? {
        "top" => Some(Half::Top),
        "bottom" => Some(Half::Bottom),
        _ => None,
    }
}

/// Dalle double d'une dalle simple (`oak_slab` → `oak_double_slab`), PMMP `encodeSlab` : position écrite
/// « bottom » pour la dalle double.
pub fn double_slab_of(slab: u32) -> Option<u32> {
    let short = state::short_name(slab);
    let base = short.strip_suffix("_slab")?;
    let double = state::default_state(&format!("minecraft:{base}_double_slab"))?;
    state::with_str(double, "minecraft:vertical_half", "bottom").or(Some(double))
}

/// PMMP `Slab::canBePlacedAt` / `place`.
pub struct Slab;

impl Slab {
    /// La dalle remplacée est une dalle simple du même type, que l'on complète.
    fn combines(ctx: &PlaceContext, is_clicked: bool) -> bool {
        if !state::same_type(ctx.replace_id, ctx.block) {
            return false;
        }
        match half(ctx.replace_id) {
            Some(Half::Top) => ctx.click[1] <= 0.5 || (!is_clicked && ctx.face == Facing::Up),
            Some(Half::Bottom) => ctx.click[1] >= 0.5 || (!is_clicked && ctx.face == Facing::Down),
            None => false,
        }
    }
}

impl Behavior for Slab {
    fn can_be_placed_at(&self, _w: &BlockWorld, ctx: &PlaceContext, is_clicked: bool) -> bool {
        crate::block::behavior::can_be_replaced(ctx.replace_id) || Self::combines(ctx, is_clicked)
    }

    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let fills = state::same_type(ctx.replace_id, ctx.block)
            && match half(ctx.replace_id) {
                Some(Half::Top) => ctx.click[1] <= 0.5 || ctx.face == Facing::Up,
                Some(Half::Bottom) => ctx.click[1] >= 0.5 || ctx.face == Facing::Down,
                None => false,
            };
        let id = if fills {
            match double_slab_of(ctx.block) {
                Some(double) => double,
                None => return false,
            }
        } else {
            let top = (ctx.face != Facing::Up && ctx.click[1] > 0.5) || ctx.face == Facing::Down;
            state::with_str(
                ctx.block,
                "minecraft:vertical_half",
                if top { "top" } else { "bottom" },
            )
            .unwrap_or(ctx.block)
        };
        tx.add(ctx.replace_pos, id);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_slabs_exist_for_slabs() {
        let oak = state::default_state("oak_slab").unwrap();
        let double = double_slab_of(oak).unwrap();
        assert_eq!(state::name(double), "minecraft:oak_double_slab");
        assert!(double_slab_of(state::default_state("stone").unwrap()).is_none());
    }

    #[test]
    fn horizontal_properties_round_trip() {
        for name in ["furnace", "loom", "black_glazed_terracotta", "chest"] {
            let id = state::default_state(name).unwrap();
            for facing in Facing::HORIZONTAL {
                let written = write_horizontal(id, facing).unwrap_or_else(|| panic!("{name}"));
                assert_eq!(read_horizontal(written), Some(facing), "{name} {facing:?}");
            }
        }
    }
}

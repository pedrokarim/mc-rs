//! Blocs qui ouvrent une interface ou agissent sur le joueur au clic : coffres, établi, enclumes, table
//! d'enchantement, fourneau (PMMP `Chest`, `CraftingTable`, `Anvil`, `EnchantingTable`, `Furnace` :
//! `onInteract` ouvre la fenêtre), et lit (PMMP `Bed` : deux blocs, point de réapparition).

use super::oriented::{self, place_facing_opposite};
use super::player_facing;
use crate::block::behavior::{Behavior, InteractContext, PlaceContext, Transaction, UiRequest};
use crate::block::facing::{self, Facing};
use crate::block::physics;
use crate::block::state;
use crate::block::world::BlockWorld;

/// Bloc qui ouvre une interface, orienté vers le joueur à la pose si `facing` le dit.
pub struct Ui {
    ui: UiRequest,
    placement: Placement,
}

#[derive(Clone, Copy)]
enum Placement {
    Plain,
    FacesOpposite,
    Anvil,
}

impl Behavior for Ui {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        match self.placement {
            Placement::Plain => {
                tx.add(ctx.replace_pos, ctx.block);
                true
            }
            Placement::FacesOpposite => place_facing_opposite(ctx, tx),
            Placement::Anvil => oriented::Anvil.place(w, ctx, tx),
        }
    }

    fn on_interact(
        &self,
        _w: &mut BlockWorld,
        _pos: [i32; 3],
        _id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        ctx.ui = Some(self.ui);
        true
    }

    /// PMMP `Anvil` utilise `FallableTrait`.
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if matches!(self.placement, Placement::Anvil) {
            super::gravity::start_falling(w, pos, id);
        }
    }
}

static CHEST: Ui = Ui {
    ui: UiRequest::Chest,
    placement: Placement::FacesOpposite,
};
static CRAFTING_TABLE: Ui = Ui {
    ui: UiRequest::CraftingTable,
    placement: Placement::Plain,
};
static ANVIL: Ui = Ui {
    ui: UiRequest::Anvil,
    placement: Placement::Anvil,
};
static ENCHANTING: Ui = Ui {
    ui: UiRequest::Enchanting,
    placement: Placement::Plain,
};
static FURNACE: Ui = Ui {
    ui: UiRequest::Furnace,
    placement: Placement::FacesOpposite,
};
static BED: Bed = Bed;

pub fn behavior_for(short: &str) -> Option<&'static dyn Behavior> {
    Some(match short {
        "chest" | "trapped_chest" => &CHEST,
        "crafting_table" => &CRAFTING_TABLE,
        "anvil" | "chipped_anvil" | "damaged_anvil" => &ANVIL,
        "enchanting_table" => &ENCHANTING,
        "furnace" | "lit_furnace" => &FURNACE,
        "bed" => &BED,
        _ => return None,
    })
}

/// PMMP `Bed` (`direction` SWNE, `head_piece_bit`).
pub struct Bed;

impl Bed {
    fn facing(id: u32) -> Option<Facing> {
        facing::from_swne_value(state::get_int(id, "direction")?)
    }

    fn is_head(id: u32) -> bool {
        state::get_bool(id, "head_piece_bit").unwrap_or(false)
    }

    /// PMMP `getOtherHalf`.
    fn other_half(w: &BlockWorld, pos: [i32; 3], id: u32) -> Option<[i32; 3]> {
        let facing = Self::facing(id)?;
        let side = if Self::is_head(id) {
            facing.opposite()
        } else {
            facing
        };
        let other_pos = side.side(pos);
        let other = w.get(other_pos);
        (state::same_type(other, id)
            && Self::is_head(other) != Self::is_head(id)
            && Self::facing(other) == Some(facing))
        .then_some(other_pos)
    }

    /// PMMP `Bed::canBeSupportedAt` : un appui quelconque dessous.
    fn supported(w: &BlockWorld, pos: [i32; 3]) -> bool {
        physics::support(w.get(Facing::Down.side(pos)), Facing::Up) != physics::Support::NONE
    }
}

impl Behavior for Bed {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        if !Self::supported(w, ctx.replace_pos) {
            return false;
        }
        let facing = player_facing(ctx).unwrap_or(Facing::North);
        let next = facing.side(ctx.replace_pos);
        if !crate::block::behavior::can_be_replaced(w.get(next)) || !Self::supported(w, next) {
            return false;
        }
        let Some(foot) = oriented::write_horizontal(ctx.block, facing)
            .and_then(|id| state::with_bool(id, "head_piece_bit", false))
        else {
            return false;
        };
        let Some(head) = state::with_bool(foot, "head_piece_bit", true) else {
            return false;
        };
        tx.add(ctx.replace_pos, foot).add(next, head);
        true
    }

    fn on_interact(
        &self,
        _w: &mut BlockWorld,
        _pos: [i32; 3],
        _id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        ctx.set_spawn = true;
        true
    }

    /// PMMP `getAffectedBlocks` : les deux moitiés partent ensemble.
    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if let Some(other) = Self::other_half(w, pos, id) {
            w.remove(other);
        }
        w.remove(pos);
    }
}

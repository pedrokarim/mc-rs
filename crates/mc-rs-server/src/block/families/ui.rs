//! Blocs qui ouvrent une interface ou agissent sur le joueur au clic : coffres, établi, enclumes, table
//! d'enchantement, fourneau (PMMP `Chest`, `CraftingTable`, `Anvil`, `EnchantingTable`, `Furnace` :
//! `onInteract` ouvre la fenêtre), et lit (PMMP `Bed` : deux blocs, on s'y couche la nuit).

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
    /// Haut et bas compris (tonneau).
    TowardPlayer,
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
            Placement::TowardPlayer => {
                crate::block::redstone::dispenser::place_toward_player(ctx, tx)
            }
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
static BARREL: Ui = Ui {
    ui: UiRequest::Chest,
    placement: Placement::TowardPlayer,
};
static BED: Bed = Bed;

pub fn behavior_for(short: &str) -> Option<&'static dyn Behavior> {
    Some(match short {
        // Le coffre piégé est dans `redstone::sources::TrappedChest`, qui reprend ce comportement.
        "chest" => &CHEST,
        "barrel" => &BARREL,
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

    /// PMMP `Bed::onInteract` : la nuit, le joueur à deux blocs au plus d'une moitié se couche dans la tête du lit,
    /// si elle est libre ; sinon un message dit pourquoi.
    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        let Some(player) = ctx.player else {
            return true;
        };
        // shortcut: hors de l'Overworld le lit devrait exploser (dragonfly `Bed::Activate` ; PMMP n'a qu'un monde), à
        // faire quand un bloc pourra déclencher une explosion
        if w.dimension() != 0 {
            return true;
        }
        let Some(other) = Self::other_half(w, pos, id) else {
            // PMMP `pocketmine.block.bed.incomplete`, traduit par le serveur.
            ctx.message = Some("This bed is incomplete");
            return true;
        };
        let distance_sq = |p: [i32; 3]| -> f32 {
            (0..3)
                .map(|i| (player.position[i] - p[i] as f32).powi(2))
                .sum()
        };
        if distance_sq(pos) > 4.0 && distance_sq(other) > 4.0 {
            ctx.message = Some("%tile.bed.tooFar");
            return true;
        }
        if !crate::sleep::is_night(w.rules().time_of_day) {
            ctx.message = Some("%tile.bed.noSleep");
            return true;
        }
        let head = if Self::is_head(id) { pos } else { other };
        if state::get_bool(w.get(head), "occupied_bit").unwrap_or(false) {
            ctx.message = Some("%tile.bed.occupied");
            return true;
        }
        ctx.sleep_on = Some(head);
        true
    }

    /// PMMP `Bed::onNearbyBlockChange` : le pied du lit reprend l'état « occupé » de la tête.
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if Self::is_head(id) {
            return;
        }
        let Some(other) = Self::other_half(w, pos, id) else {
            return;
        };
        let occupied = state::get_bool(w.get(other), "occupied_bit").unwrap_or(false);
        if state::get_bool(id, "occupied_bit") != Some(occupied) {
            if let Some(next) = state::with_bool(id, "occupied_bit", occupied) {
                w.set(pos, next);
            }
        }
    }

    /// PMMP `getAffectedBlocks` : les deux moitiés partent ensemble.
    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if let Some(other) = Self::other_half(w, pos, id) {
            w.remove(other);
        }
        w.remove(pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::interact::{interact, UseContext};
    use crate::block::testing::{block, flat_cache, ground, player, run, use_item};
    use crate::world::chunk_cache::ChunkCache;

    /// Clic droit, main vide, sur `clicked` par un joueur debout en `feet`.
    fn click_bed(cache: &mut ChunkCache, clicked: [i32; 3], feet: [f32; 3]) -> InteractContext {
        let mut view = player(0.0);
        view.position = feet;
        view.eyes = [feet[0], feet[1] + crate::player::EYE_HEIGHT, feet[2]];
        let use_ctx = UseContext {
            clicked,
            face: Facing::Up,
            click: [0.5, 0.5, 0.5],
            item: mc_rs_proto::packets::player::ItemStack::AIR,
            item_name: "minecraft:air".to_string(),
            player: view,
        };
        let mut world = BlockWorld::new(cache);
        interact(&mut world, &use_ctx).ctx
    }

    #[test]
    fn bed_sleep_only_at_night_close_and_free() {
        let mut cache = flat_cache("bed");
        let y = ground(&mut cache);
        use_item(
            &mut cache,
            "minecraft:bed",
            [0, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
        let foot = [0, y, 0];
        let head = [0, y, 1];
        assert!(Bed::is_head(block(&cache, head)));
        let near = [1.5, y as f32, 0.5];

        cache.block_updates.rules.time_of_day = 6000;
        let ctx = click_bed(&mut cache, foot, near);
        assert_eq!(ctx.message, Some("%tile.bed.noSleep"));
        assert_eq!(ctx.sleep_on, None);

        cache.block_updates.rules.time_of_day = 18000;
        let ctx = click_bed(&mut cache, foot, [6.5, y as f32, 0.5]);
        assert_eq!(ctx.message, Some("%tile.bed.tooFar"));

        // Clic sur le pied : on dort dans la tête.
        let ctx = click_bed(&mut cache, foot, near);
        assert_eq!(ctx.message, None);
        assert_eq!(ctx.sleep_on, Some(head));

        // Tête occupée : refus, et le pied prend l'état de la tête au tick suivant.
        let occupied = state::with_bool(block(&cache, head), "occupied_bit", true).unwrap();
        BlockWorld::new(&mut cache).set(head, occupied);
        run(&mut cache, 1);
        assert_eq!(
            state::get_bool(block(&cache, foot), "occupied_bit"),
            Some(true)
        );
        let ctx = click_bed(&mut cache, foot, near);
        assert_eq!(ctx.message, Some("%tile.bed.occupied"));
        assert_eq!(ctx.sleep_on, None);
    }
}

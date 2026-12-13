//! Blocs qui tombent quand leur support disparaît, sans comportement plus précis : règles de
//! `block_attachment.rs` (plantes, torches, rails, tapis…), appliquées à la mise à jour des voisins comme PMMP
//! `onNearbyBlockChange` → `World::useBreakOn`. Torches et échelles ont leur propre pose et leur propre appui
//! (PMMP `Torch`, `Ladder`).

use super::adjacent_support;
use crate::block::behavior::{Behavior, PlaceContext, Transaction};
use crate::block::facing::Facing;
use crate::block::state;
use crate::block::world::BlockWorld;
use crate::block_attachment;

pub struct Attached;

impl Behavior for Attached {
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let Some(mut rule) = block_attachment::attachment_rule(state::name(id)) else {
            return;
        };
        // Pointe de dripstone posée debout : elle tient sur le bloc du dessous (BDS 1.26.70.3, pointe sur un bloc
        // de dripstone intacte au harnais `survie-regles/projectiles-cassent`).
        if state::short_name(id) == "pointed_dripstone"
            && state::get_bool(id, "hanging") == Some(false)
        {
            rule = block_attachment::AttachmentRule::NeedsBlockBelow;
        }
        let get = |x: i32, y: i32, z: i32| w.get([x, y, z]);
        if !block_attachment::check_support(&get, pos[0], pos[1], pos[2], rule) {
            w.break_naturally(pos);
        }
    }
}

/// Valeur de `torch_facing_direction` pour une torche tournée vers `facing` (PMMP `ValueMappings::torchFacing`,
/// directions horizontales inversées par le bogue MCPE-152036).
fn torch_value(facing: Facing) -> Option<&'static str> {
    Some(match facing {
        Facing::West => "east",
        Facing::South => "north",
        Facing::North => "south",
        Facing::East => "west",
        Facing::Up => "top",
        Facing::Down => return None,
    })
}

pub fn torch_facing(id: u32) -> Option<Facing> {
    Some(match state::get_str(id, "torch_facing_direction")? {
        "east" => Facing::West,
        "north" => Facing::South,
        "south" => Facing::North,
        "west" => Facing::East,
        // « unknown » : posée par un ancien format, tenue par le bloc du dessous comme PMMP.
        _ => Facing::Up,
    })
}

/// Torches (toutes couleurs, de redstone, sous-marine) : PMMP `Torch`.
pub struct Torch;

impl Torch {
    /// PMMP `Torch::canBeSupportedAt` : appui central dessous, face pleine sur les côtés.
    fn supported(w: &BlockWorld, pos: [i32; 3], toward: Facing) -> bool {
        let support = adjacent_support(w, pos, toward);
        if toward == Facing::Down {
            support.has_center_support()
        } else {
            support.is_full()
        }
    }
}

impl Behavior for Torch {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let facing = if ctx.face != Facing::Down
            && Self::supported(w, ctx.replace_pos, ctx.face.opposite())
        {
            ctx.face
        } else {
            let Some(side) = [
                Facing::South,
                Facing::West,
                Facing::North,
                Facing::East,
                Facing::Down,
            ]
            .into_iter()
            .find(|&side| Self::supported(w, ctx.replace_pos, side)) else {
                return false;
            };
            side.opposite()
        };
        let Some(id) = torch_value(facing)
            .and_then(|v| state::with_str(ctx.block, "torch_facing_direction", v))
        else {
            return false;
        };
        tx.add(ctx.replace_pos, id);
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if let Some(facing) = torch_facing(id) {
            if !Self::supported(w, pos, facing.opposite()) {
                w.break_naturally(pos);
            }
        }
    }
}

/// PMMP `Ladder` : contre une face pleine, jamais au sol ni au plafond (`facing_direction`).
pub struct Ladder;

impl Behavior for Ladder {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        if !ctx.face.is_horizontal()
            || !adjacent_support(w, ctx.replace_pos, ctx.face.opposite()).is_full()
        {
            return false;
        }
        let Some(id) = state::with_int(ctx.block, "facing_direction", ctx.face.index() as i32)
        else {
            return false;
        };
        tx.add(ctx.replace_pos, id);
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let Some(facing) = state::get_int(id, "facing_direction").and_then(Facing::from_index)
        else {
            return;
        };
        if !adjacent_support(w, pos, facing.opposite()).is_full() {
            w.break_naturally(pos);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run, use_item};
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn torch_on_wall_then_falls_with_it() {
        let mut cache = flat_cache("torch");
        let y = ground(&mut cache);
        cache.set_block(1, y, 0, BLOCKS.stone);
        // Face ouest du bloc de pierre : torche tournée vers l'ouest, encodée « east ».
        use_item(
            &mut cache,
            "minecraft:torch",
            [1, y, 0],
            Facing::West,
            [0.0, 0.5, 0.5],
            0.0,
        );
        let id = block(&cache, [0, y, 0]);
        assert_eq!(state::get_str(id, "torch_facing_direction"), Some("east"));
        cache.set_block(1, y, 0, BLOCKS.air);
        run(&mut cache, 1);
        assert_eq!(block(&cache, [0, y, 0]), BLOCKS.air);
        let drops = cache.block_updates.take_effects().drops;
        assert_eq!(drops.len(), 1);
    }

    #[test]
    fn torch_on_floor_is_top_and_ladder_needs_a_wall() {
        let mut cache = flat_cache("torch-floor");
        let y = ground(&mut cache);
        use_item(
            &mut cache,
            "minecraft:torch",
            [0, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
        assert_eq!(
            state::get_str(block(&cache, [0, y, 0]), "torch_facing_direction"),
            Some("top")
        );
        use_item(
            &mut cache,
            "minecraft:ladder",
            [3, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
        assert_eq!(block(&cache, [3, y, 0]), BLOCKS.air);
    }
}

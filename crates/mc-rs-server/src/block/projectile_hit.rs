//! Blocs qu'un projectile casse en les touchant (règle `projectilesCanBreakBlocks`).
//!
//! Relevé sur BDS 1.26.70.3 (harnais `survie-regles/projectiles-cassent` et `projectiles-sans-casse`) : flèche,
//! boule de neige, œuf et charge de vent tirés par un distributeur, flèche et boule de neige du joueur, cassent le
//! pot décoré et la fleur de chorus ; la pointe de dripstone ne casse que sous le trident, le bourgeon d'améthyste
//! et la vitre résistent. La règle à faux, rien ne casse.

use super::state;
use super::world::{center, item_stack, BlockWorld};

/// Le projectile qui touche `pos` casse le bloc : `true` si le bloc est parti. `trident` : le projectile est un
/// trident lancé.
pub fn break_on_impact(w: &mut BlockWorld, pos: [i32; 3], trident: bool) -> bool {
    if !w.rules().projectiles_can_break_blocks {
        return false;
    }
    let id = w.get(pos);
    match state::short_name(id) {
        "decorated_pot" => {
            shatter_pot(w, pos, id);
            true
        }
        "chorus_flower" => {
            w.break_naturally(pos);
            true
        }
        "pointed_dripstone" if trident => {
            w.break_naturally(pos);
            true
        }
        _ => false,
    }
}

/// Pot brisé (BDS : particule de destruction, quatre briques, son `shatter_pot` au coin du bloc avec son état) :
/// il lâche aussi l'objet qu'il contenait.
// shortcut: mc-rs ne garde pas les tessons d'un pot, qui lâche toujours quatre briques ; à reprendre quand le bloc
// les enregistrera
fn shatter_pot(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    use mc_rs_proto::packets::world::LevelEvent;
    w.level_event(LevelEvent::PARTICLE_DESTROY, center(pos), id as i32);
    let content = w
        .block_entity(pos)
        .and_then(|be| be.items.first().cloned())
        .filter(|item| !item.is_air());
    if w.rules().do_tile_drops {
        for _ in 0..4 {
            if let Some(brick) = item_stack("minecraft:brick", 1) {
                w.drop_item(center(pos), brick);
            }
        }
    }
    if let Some(item) = content {
        w.drop_item(center(pos), item);
    }
    w.remove_block_entity(pos);
    w.remove(pos);
    w.world_block_sound("shatter_pot", pos, id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{flat_cache, ground};
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn pot_and_dripstone_break_only_when_allowed() {
        let mut cache = flat_cache("projectile_hit");
        let y = ground(&mut cache);
        let pot = BLOCKS.get("minecraft:decorated_pot");
        let dripstone = BLOCKS.get("minecraft:pointed_dripstone");
        cache.set_block(0, y, 0, pot);
        cache.set_block(2, y, 0, dripstone);
        cache.block_updates.rules.projectiles_can_break_blocks = false;
        assert!(!break_on_impact(
            &mut BlockWorld::new(&mut cache),
            [0, y, 0],
            false
        ));
        assert_eq!(cache.get_block(0, y, 0), pot);

        cache.block_updates.rules.projectiles_can_break_blocks = true;
        assert!(!break_on_impact(
            &mut BlockWorld::new(&mut cache),
            [2, y, 0],
            false
        ));
        assert!(break_on_impact(
            &mut BlockWorld::new(&mut cache),
            [0, y, 0],
            false
        ));
        assert_eq!(cache.get_block(0, y, 0), BLOCKS.air);
        assert_eq!(cache.block_updates.effects.drops.len(), 4);
        // La pointe de dripstone ne casse que sous le trident.
        assert!(break_on_impact(
            &mut BlockWorld::new(&mut cache),
            [2, y, 0],
            true
        ));
        assert_eq!(cache.get_block(2, y, 0), BLOCKS.air);
    }
}

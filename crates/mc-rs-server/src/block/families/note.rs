//! Bloc de notes. PMMP le laisse muet (`Note` : « TODO ») ; le comportement suit Allay
//! (`BlockNoteblockBaseComponentImpl`) et dragonfly (`Note::Activate`) : un clic monte la note d'un demi-ton (0 à
//! 24, puis 0) et la joue si l'air est libre au-dessus, avec l'instrument du bloc du dessous. La hauteur est gardée
//! dans le block entity `Music` (tag `note`), comme PMMP `tile\Note`.
//!
//! Redstone : la note est jouée sur un front montant de puissance (Allay `onNeighborUpdate`).

use crate::block::behavior::{Behavior, InteractContext};
use crate::block::facing::Facing;
use crate::block::physics;
use crate::block::world::{center, BlockWorld};
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::block_registry::BLOCKS;

const MAX_PITCH: u8 = 24;

/// Hauteur enregistrée (0 sans block entity).
pub fn pitch(w: &BlockWorld, pos: [i32; 3]) -> u8 {
    w.block_entity(pos)
        .filter(|be| be.kind == BlockEntityKind::NoteBlock)
        .map_or(0, |be| be.note)
}

/// Joue la note enregistrée : son `note` (`extra_data` = instrument × 256 + hauteur, PMMP `NoteSound`). Muet si le
/// bloc du dessus n'est pas de l'air.
// shortcut: pas de particule de note (paquet BlockEvent absent de mc-rs-proto), à ajouter avec ce paquet
pub fn play(w: &mut BlockWorld, pos: [i32; 3]) -> bool {
    if w.side(pos, Facing::Up) != BLOCKS.air {
        return false;
    }
    let instrument = physics::note_instrument(w.side(pos, Facing::Down)) as i32;
    let pitch = pitch(w, pos) as i32;
    w.sound_with_data("note", center(pos), (instrument << 8) | pitch);
    w.spawn(crate::block::world::EntityRequest::NoteHeard { position: pos });
    true
}

pub struct Note;

impl Behavior for Note {
    fn on_post_place(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        w.set_block_entity(BlockEntity::new(BlockEntityKind::NoteBlock, pos));
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        _id: u32,
        _ctx: &mut InteractContext,
    ) -> bool {
        if w.side(pos, Facing::Up) != BLOCKS.air {
            return false;
        }
        let mut be = w
            .block_entity(pos)
            .filter(|be| be.kind == BlockEntityKind::NoteBlock)
            .cloned()
            .unwrap_or_else(|| BlockEntity::new(BlockEntityKind::NoteBlock, pos));
        be.note = (be.note + 1) % (MAX_PITCH + 1);
        w.set_block_entity(be);
        play(w, pos)
    }

    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        w.remove_block_entity(pos);
        w.remove(pos);
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if crate::block::redstone::consumers::power_front(w, pos, &[pos]) == Some(true) {
            play(w, pos);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, use_item};

    #[test]
    fn clicks_raise_the_pitch_and_wrap() {
        let mut cache = flat_cache("note");
        let y = ground(&mut cache);
        let pos = [0, y, 0];
        cache.set_block(0, y - 1, 0, BLOCKS.get("minecraft:gold_block"));
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:noteblock"));
        for expected in (1..=24).chain([0, 1]) {
            assert!(use_item(
                &mut cache,
                "minecraft:air",
                pos,
                Facing::Up,
                [0.5, 1.0, 0.5],
                0.0
            )
            .is_some());
            assert_eq!(pitch(&BlockWorld::new(&mut cache), pos), expected);
        }
        // Son de la dernière note : cloche (6) sur l'or, hauteur 1.
        assert_eq!(
            physics::note_instrument(BLOCKS.get("minecraft:gold_block")),
            6
        );
        assert_eq!(
            physics::note_instrument(BLOCKS.get("minecraft:oak_planks")),
            4
        );
        assert_eq!(physics::note_instrument(BLOCKS.get("minecraft:dirt")), 0);
        // Un bloc au-dessus l'empêche de jouer ; la hauteur ne change pas.
        cache.set_block(0, y + 1, 0, BLOCKS.stone);
        assert!(!play(&mut BlockWorld::new(&mut cache), pos));
        assert_eq!(block(&cache, pos), BLOCKS.get("minecraft:noteblock"));
    }
}

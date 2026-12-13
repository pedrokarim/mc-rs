//! Pupitre : reçoit un livre (livre et plume, livre écrit), l'ouvre au clic suivant, et émet une impulsion de
//! puissance 15 pendant 4 ticks de jeu quand un joueur tourne une page (paquet `LecternUpdate`). Un comparateur
//! lit la page ouverte.
//!
//! Port d'Allay (`BlockLecternBaseComponentImpl`, `LecternUpdatePacketProcessor`), PMMP `Lectern` pour la pose
//! du livre et le block entity (`tile\Lectern`). Le livre est `items[0]` du block entity `Lectern`.

use super::{notify_around, MAX_POWER};
use crate::block::behavior::{
    Behavior, InteractContext, ItemChange, PlaceContext, Transaction, UiRequest,
};
use crate::block::facing::Facing;
use crate::block::families::oriented::place_facing_opposite;
use crate::block::state;
use crate::block::world::{center, BlockWorld};
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::chunk_cache::ChunkCache;
use mc_rs_nbt::NbtTag;
use mc_rs_proto::packets::player::ItemStack;

/// Durée de l'impulsion d'une page tournée (Allay `executeRedstonePulse`).
const PULSE: u64 = 4;

/// Distance maximale entre les yeux du joueur et le centre du pupitre (Allay `MAX_INTERACTION_DISTANCE`).
const MAX_DISTANCE: f32 = 6.0;

/// `lectern`.
pub struct Lectern;

fn powered(id: u32) -> bool {
    state::get_bool(id, "powered_bit").unwrap_or(false)
}

fn is_book(name: &str) -> bool {
    matches!(name, "minecraft:writable_book" | "minecraft:written_book")
}

/// Nombre de pages d'un livre (liste `pages` de sa NBT).
pub fn page_count(book: &ItemStack) -> usize {
    match crate::item_extra_data::nbt_of(book).and_then(|nbt| nbt.get("pages").cloned()) {
        Some(NbtTag::List(pages)) => pages.len(),
        _ => 0,
    }
}

/// Livre posé sur le pupitre en `pos`.
fn book<'w>(w: &'w BlockWorld, pos: [i32; 3]) -> Option<(&'w ItemStack, u32)> {
    let be = w
        .block_entity(pos)
        .filter(|be| be.kind == BlockEntityKind::Lectern)?;
    be.items
        .first()
        .filter(|b| !b.is_air())
        .map(|b| (b, be.page))
}

/// Allay `getComparatorInputOverride` : 0 sans livre, sinon 1 à 15 selon la page ouverte.
pub fn comparator_value(w: &BlockWorld, pos: [i32; 3]) -> u8 {
    let Some((book, page)) = book(w, pos) else {
        return 0;
    };
    let total = page_count(book);
    if total == 0 {
        return 0;
    }
    if total == 1 {
        return 1;
    }
    1 + (page as f32 / (total - 1) as f32 * 14.0) as u8
}

impl Behavior for Lectern {
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        place_facing_opposite(ctx, tx)
    }

    /// Allay `onInteract` : un livre tenu se pose sur un pupitre vide ; sur un pupitre garni, le livre s'ouvre.
    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        _id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        if book(w, pos).is_some() {
            ctx.ui = Some(UiRequest::Lectern);
            return true;
        }
        if !is_book(&ctx.item_name) {
            return false;
        }
        let mut be = BlockEntity::new(BlockEntityKind::Lectern, pos);
        be.items = vec![ItemStack {
            count: 1,
            ..ctx.item.clone()
        }];
        w.set_block_entity(be);
        w.send_block_entity(pos);
        w.world_sound("item.book.put", center(pos));
        ctx.item_change = ItemChange::Consume(1);
        notify_around(w, pos);
        true
    }

    /// PMMP `Lectern::onAttack` : le coup fait tomber le livre et le cassage continue. Relevé BDS (harnais
    /// `casse-tuiles/pupitre`) : début de cassage, livre lâché, tuile renvoyée sans livre.
    fn on_attack(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32, _creative: bool) -> bool {
        if let Some((book, _)) = book(w, pos) {
            let book = book.clone();
            w.drop_item(center(pos), book);
            w.set_block_entity(BlockEntity::new(BlockEntityKind::Lectern, pos));
            w.send_block_entity(pos);
            notify_around(w, pos);
        }
        false
    }

    /// PMMP `Lectern::getDrops` : le livre tombe avec le pupitre.
    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if let Some((book, _)) = book(w, pos) {
            let book = book.clone();
            w.drop_item(center(pos), book);
        }
        w.remove_block_entity(pos);
        w.remove(pos);
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if powered(id) {
            if let Some(off) = state::with_bool(id, "powered_bit", false) {
                w.set(pos, off);
            }
        }
    }

    fn weak_power(&self, _w: &BlockWorld, _pos: [i32; 3], id: u32, _face: Facing) -> u8 {
        if powered(id) {
            MAX_POWER
        } else {
            0
        }
    }

    fn strong_power(&self, w: &BlockWorld, pos: [i32; 3], id: u32, face: Facing) -> u8 {
        if face == Facing::Down {
            self.weak_power(w, pos, id, face)
        } else {
            0
        }
    }
}

/// Allay `onPageTurn` : la page change, le pupitre émet une impulsion. Refermer le livre renvoie la page en
/// cours, qui ne déclenche rien. `player` : position du joueur qui lit, à 6 blocs au plus.
pub fn turn_page(cache: &mut ChunkCache, pos: [i32; 3], page: u8, player: [f32; 3]) {
    let c = center(pos);
    let d = [player[0] - c[0], player[1] - c[1], player[2] - c[2]];
    if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > MAX_DISTANCE * MAX_DISTANCE {
        return;
    }
    let mut w = BlockWorld::new(cache);
    let id = w.get(pos);
    if state::short_name(id) != "lectern" {
        return;
    }
    let Some((book, current)) = book(&w, pos) else {
        return;
    };
    let page = u32::from(page);
    if page == current || page as usize >= page_count(book).max(1) {
        return;
    }
    if let Some(be) = w.block_entity_mut(pos) {
        be.page = page;
    }
    if let Some(on) = state::with_bool(id, "powered_bit", true) {
        w.set(pos, on);
    }
    w.schedule(pos, PULSE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run};
    use crate::world::block_registry::BLOCKS;
    use mc_rs_nbt::tag::NbtCompound;

    fn written_book(pages: usize) -> ItemStack {
        let mut nbt = NbtCompound::new();
        nbt.insert(
            "pages".into(),
            NbtTag::List(vec![NbtTag::Compound(NbtCompound::new()); pages]),
        );
        ItemStack {
            extra_data: crate::item_extra_data::with_nbt(&nbt),
            ..crate::block::world::item_stack("minecraft:written_book", 1).unwrap()
        }
    }

    #[test]
    fn page_turn_sends_a_four_tick_pulse_and_sets_the_comparator() {
        let mut cache = flat_cache("lectern");
        let y = ground(&mut cache);
        let pos = [0, y, 0];
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:lectern"));
        cache.set_block(1, y, 0, BLOCKS.get("minecraft:redstone_wire"));
        run(&mut cache, 1);
        let mut ctx = InteractContext::new(
            written_book(3),
            "minecraft:written_book".into(),
            Facing::Up,
            [0.5, 1.0, 0.5],
        );
        let id = block(&cache, pos);
        let mut w = BlockWorld::new(&mut cache);
        assert!(Lectern.on_interact(&mut w, pos, id, &mut ctx));
        assert!(matches!(ctx.item_change, ItemChange::Consume(1)));
        let w = BlockWorld::new(&mut cache);
        assert_eq!(comparator_value(&w, pos), 1);

        turn_page(&mut cache, pos, 2, [0.5, y as f32 + 1.6, 2.0]);
        run(&mut cache, 1);
        assert!(powered(block(&cache, pos)));
        // Le fil le voit à l'évaluation suivante du circuit (au plus deux ticks).
        run(&mut cache, 2);
        assert_eq!(
            state::get_int(block(&cache, [1, y, 0]), "redstone_signal"),
            Some(15)
        );
        let w = BlockWorld::new(&mut cache);
        assert_eq!(comparator_value(&w, pos), 15);
        run(&mut cache, 4);
        assert!(!powered(block(&cache, pos)));
        assert_eq!(
            state::get_int(block(&cache, [1, y, 0]), "redstone_signal"),
            Some(0)
        );
        // Même page : aucune impulsion.
        turn_page(&mut cache, pos, 2, [0.5, y as f32 + 1.6, 2.0]);
        run(&mut cache, 1);
        assert!(!powered(block(&cache, pos)));
    }
}

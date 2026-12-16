//! Pupitre : reçoit un livre (livre et plume, livre écrit), l'ouvre au clic suivant, et émet une impulsion de
//! puissance 15 pendant 2 ticks de jeu quand un joueur tourne une page (paquet `LecternUpdate`). Un comparateur
//! lit 15 s'il porte un livre.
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

/// Durée de l'impulsion d'une page tournée : 2 ticks chez BDS 1.26.70.3 (`capteurs/pupitre-page`), 4 chez Allay.
const PULSE: u64 = 2;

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

/// Sortie du comparateur : 0 sans livre, 15 avec un livre, quelle que soit la page ouverte. BDS 1.26.70.3 rend 15
/// aux pages 0, 1 et 2 d'un livre de trois pages, même pour un comparateur posé après la page tournée
/// (`capteurs/pupitre-livre`, `pupitre-relecture`) ; Java et Allay suivent la page (1 + 14 x la part tournée).
pub fn comparator_value(w: &BlockWorld, pos: [i32; 3]) -> u8 {
    if book(w, pos).is_some() {
        MAX_POWER
    } else {
        0
    }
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
        // BDS renvoie le pupitre et sa tuile au tick suivant (banc `capteurs/pupitre-livre`).
        w.resend_with_tile_next_tick(pos);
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
            w.resend_with_tile_next_tick(pos);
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

    /// Seule `turn_page` programme le pupitre : éteint, il commence l'impulsion ; allumé, il la termine. BDS
    /// renvoie la tuile avec chaque état (`capteurs/pupitre-page`).
    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let Some(next) = state::with_bool(id, "powered_bit", !powered(id)) else {
            return;
        };
        w.set(pos, next);
        w.send_block_entity(pos);
        if !powered(id) {
            w.schedule(pos, PULSE);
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

/// Allay `onPageTurn` : la page change, le pupitre émet une impulsion au tick suivant. Refermer le livre renvoie la page en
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
    // BDS 1.26.70.3 (`capteurs/pupitre-page`) : le pupitre et sa tuile repartent tout de suite avec la nouvelle page,
    // l'impulsion commence au tick suivant.
    w.resend(pos, None);
    w.send_block_entity(pos);
    w.schedule(pos, 1);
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
    fn page_turn_sends_a_two_tick_pulse_and_keeps_the_comparator() {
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
        assert_eq!(comparator_value(&w, pos), 15);

        turn_page(&mut cache, pos, 2, [0.5, y as f32 + 1.6, 2.0]);
        assert!(!powered(block(&cache, pos)));
        // Impulsion au tick suivant, pendant deux ticks ; le fil la voit tant qu'elle dure.
        let mut lit = Vec::new();
        let mut wire = 0;
        for _ in 0..8 {
            run(&mut cache, 1);
            lit.push(powered(block(&cache, pos)));
            let signal = state::get_int(block(&cache, [1, y, 0]), "redstone_signal").unwrap_or(0);
            wire = wire.max(signal);
        }
        assert_eq!(lit.iter().filter(|&&on| on).count(), 2, "{lit:?}");
        assert!(!lit[lit.len() - 1]);
        assert_eq!(wire, 15);
        assert_eq!(
            state::get_int(block(&cache, [1, y, 0]), "redstone_signal"),
            Some(0)
        );
        let w = BlockWorld::new(&mut cache);
        assert_eq!(comparator_value(&w, pos), 15);

        // Même page : aucune impulsion.
        turn_page(&mut cache, pos, 2, [0.5, y as f32 + 1.6, 2.0]);
        run(&mut cache, 1);
        assert!(!powered(block(&cache, pos)));
    }
}

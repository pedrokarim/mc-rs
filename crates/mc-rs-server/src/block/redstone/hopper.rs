//! Entonnoir : verse un item à la fois dans le conteneur vers lequel il est tourné, prend un item à la fois dans
//! le conteneur du dessus ou aspire les items au sol au-dessus de lui, toutes les 8 ticks de jeu ; bloqué tant
//! qu'il est alimenté (`toggle_bit`).
//!
//! Port d'Allay (`BlockHopperBaseComponentImpl`, `BlockEntityHopperBaseComponentImpl`), qui suit vanilla. Le
//! contenu est celui du block entity (`crate::block::container`).

use super::is_powered;
use crate::block::behavior::{Behavior, InteractContext, PlaceContext, Transaction, UiRequest};
use crate::block::container;
use crate::block::facing::Facing;
use crate::block::state;
use crate::block::world::{BlockWorld, EntityRequest};
use crate::block_entities::BlockEntityKind;
use crate::world::chunk_cache::ChunkCache;
use mc_rs_proto::packets::player::ItemStack;

/// Ticks de jeu entre deux transferts (Allay `TRANSFER_COOLDOWN`).
pub const TRANSFER_COOLDOWN: u8 = 8;

/// Délai du premier transfert après le déverrouillage : le tick du déverrouillage compte (le délai baisse avant
/// le transfert), le premier item part deux ticks après.
const UNLOCK_DELAY: u8 = 3;

/// `hopper`.
pub struct Hopper;

fn facing(id: u32) -> Facing {
    state::get_int(id, "facing_direction")
        .and_then(Facing::from_index)
        .unwrap_or(Facing::Down)
}

fn disabled(id: u32) -> bool {
    state::get_bool(id, "toggle_bit").unwrap_or(false)
}

impl Behavior for Hopper {
    /// Tourné vers le bloc cliqué ; vers le bas quand on clique la face du dessous d'un bloc.
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let mut face = ctx.face.opposite();
        if face == Facing::Up {
            face = Facing::Down;
        }
        let id = state::with_int(ctx.block, "facing_direction", face.index() as i32)
            .unwrap_or(ctx.block);
        tx.add(ctx.replace_pos, id);
        true
    }

    fn on_post_place(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        container::inventory_mut(w, pos);
        self.on_nearby_block_change(w, pos, id);
    }

    fn on_interact(
        &self,
        _w: &mut BlockWorld,
        _pos: [i32; 3],
        _id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        ctx.ui = Some(UiRequest::Container);
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let powered = is_powered(w, pos);
        if powered != disabled(id) {
            if let Some(next) = state::with_bool(id, "toggle_bit", powered) {
                w.set(pos, next);
            }
            // Déverrouillé, il ne verse son premier item que deux ticks plus tard (BDS 1.26.66.1 : comparateur
            // allumé 4 ticks après le déverrouillage derrière un entonnoir, 12 derrière deux ; banc de parité,
            // `survie-redstone/entonnoir-seul` et `entonnoirs`).
            if !powered {
                if let Some(be) = w.block_entity_mut(pos) {
                    be.transfer_cooldown = be.transfer_cooldown.max(UNLOCK_DELAY);
                }
            }
        }
    }
}

/// Un tick de jeu des entonnoirs des chunks donnés.
pub fn tick(cache: &mut ChunkCache, chunks: &[(i32, i32)]) {
    for pos in cache.block_entity_positions(chunks, &[BlockEntityKind::Hopper]) {
        let mut w = BlockWorld::new(cache);
        tick_one(&mut w, pos);
    }
}

fn tick_one(w: &mut BlockWorld, pos: [i32; 3]) {
    let id = w.get(pos);
    if state::short_name(id) != "hopper" || disabled(id) {
        return;
    }
    let Some(be) = w.block_entity_mut(pos) else {
        return;
    };
    // Vanilla `HopperBlockEntity::pushItemsTick` : le délai baisse d'abord, le transfert a lieu quand il atteint
    // 0, soit un item toutes les 8 ticks (Allay teste avant de baisser, d'où une période de 9).
    be.transfer_cooldown = be.transfer_cooldown.saturating_sub(1);
    if be.transfer_cooldown > 0 {
        return;
    }
    let Some(slots) = container::inventory(w, pos) else {
        return;
    };
    let empty = slots.iter().all(|s| s.is_air() || s.count == 0);
    let full = slots
        .iter()
        .all(|s| !s.is_air() && s.count >= container::max_stack(s));
    let mut changed = false;
    if !empty {
        changed |= push(w, pos, facing(id));
    }
    if !full {
        changed |= pull(w, pos);
    }
    if changed {
        if let Some(be) = w.block_entity_mut(pos) {
            be.transfer_cooldown = TRANSFER_COOLDOWN;
        }
        w.update_around(pos);
    }
}

/// Une pile d'un seul item de `stack`.
fn one(stack: &ItemStack) -> ItemStack {
    ItemStack {
        count: 1,
        ..stack.clone()
    }
}

/// Retire un item de la case `slot` du conteneur en `pos`.
fn take_one(w: &mut BlockWorld, pos: [i32; 3], slot: usize) {
    if let Some(slots) = container::inventory_mut(w, pos) {
        let stack = &mut slots[slot];
        stack.count -= 1;
        if stack.count == 0 {
            *stack = ItemStack::AIR;
        }
    }
}

/// Met un item dans les cases `allowed` du conteneur en `target` ; `false` s'il n'y a pas de place.
fn give_one(
    w: &mut BlockWorld,
    target: [i32; 3],
    allowed: std::ops::Range<usize>,
    item: ItemStack,
) -> bool {
    let Some(slots) = container::inventory_mut(w, target) else {
        return false;
    };
    if !container::can_insert(slots, allowed.clone(), &item) {
        return false;
    }
    container::insert(slots, allowed, item);
    true
}

/// L'entonnoir de destination ou de départ attend lui aussi 8 ticks (Allay `tryMoveOneItem`).
fn reset_cooldown(w: &mut BlockWorld, pos: [i32; 3]) {
    if let Some(be) = w
        .block_entity_mut(pos)
        .filter(|be| be.kind == BlockEntityKind::Hopper)
    {
        be.transfer_cooldown = TRANSFER_COOLDOWN;
    }
}

/// Allay `tryPushItems` : le premier item qui trouve une place dans le conteneur visé.
fn push(w: &mut BlockWorld, pos: [i32; 3], face: Facing) -> bool {
    let target = face.side(pos);
    if container::kind_of(w.get(target)).is_none() {
        return false;
    }
    let slots = container::inventory(w, pos).unwrap_or(&[]).to_vec();
    for (slot, stack) in slots.iter().enumerate() {
        if stack.is_air() || stack.count == 0 {
            continue;
        }
        if container::give(w, target, face == Facing::Down, one(stack)) {
            take_one(w, pos, slot);
            reset_cooldown(w, target);
            w.update_around(target);
            return true;
        }
    }
    false
}

/// Allay `tryPullItems` : un item du conteneur du dessus, sinon les items au sol.
fn pull(w: &mut BlockWorld, pos: [i32; 3]) -> bool {
    let above = Facing::Up.side(pos);
    if let Some(kind) = container::kind_of(w.get(above)) {
        let slots = container::inventory(w, above).unwrap_or(&[]).to_vec();
        for slot in container::extract_slots(kind) {
            let Some(stack) = slots.get(slot) else {
                continue;
            };
            if stack.is_air() || stack.count == 0 {
                continue;
            }
            if give_one(
                w,
                pos,
                0..container::size(BlockEntityKind::Hopper),
                one(stack),
            ) {
                take_one(w, above, slot);
                reset_cooldown(w, above);
                w.update_around(above);
                return true;
            }
        }
        return false;
    }
    pull_items(w, pos)
}

/// Allay `tryPullFromItemEntities` : aspire autant que possible du premier item au sol dans la boîte de
/// l'entonnoir et du bloc au-dessus.
fn pull_items(w: &mut BlockWorld, pos: [i32; 3]) -> bool {
    let min = [pos[0] as f32, pos[1] as f32, pos[2] as f32];
    let max = [min[0] + 1.0, min[1] + 2.0, min[2] + 1.0];
    let candidates: Vec<(usize, u64, ItemStack)> = w
        .redstone()
        .entities
        .iter()
        .enumerate()
        .filter(|(_, e)| e.intersects(min, max))
        .filter_map(|(i, e)| e.item.clone().map(|(id, item)| (i, id, item)))
        .collect();
    let size = container::size(BlockEntityKind::Hopper);
    for (index, entity, item) in candidates {
        if item.is_air() || item.count == 0 {
            continue;
        }
        let Some(slots) = container::inventory_mut(w, pos) else {
            return false;
        };
        let rest = container::insert(slots, 0..size, item.clone());
        let taken = item.count - if rest.is_air() { 0 } else { rest.count };
        if taken == 0 {
            continue;
        }
        // L'item au sol perd ce qui a été pris, pour les autres entonnoirs du même tick.
        if let Some((_, left)) = w.redstone().entities[index].item.as_mut() {
            left.count -= taken;
        }
        w.spawn(EntityRequest::TakeItem {
            entity,
            count: taken,
        });
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run};
    use crate::world::block_registry::BLOCKS;

    fn cobble(count: u16) -> ItemStack {
        crate::block::world::item_stack("minecraft:cobblestone", count).unwrap()
    }

    fn count(cache: &mut ChunkCache, pos: [i32; 3]) -> u16 {
        let w = BlockWorld::new(cache);
        container::inventory(&w, pos)
            .unwrap_or(&[])
            .iter()
            .filter(|s| !s.is_air())
            .map(|s| s.count)
            .sum()
    }

    fn ticks(cache: &mut ChunkCache, n: u32) {
        for _ in 0..n {
            run(cache, 1);
            tick(cache, &[(0, 0)]);
        }
    }

    #[test]
    fn moves_one_item_every_eight_ticks_and_stops_when_powered() {
        let mut cache = flat_cache("hopper");
        let y = ground(&mut cache);
        let hopper =
            state::with_int(BLOCKS.get("minecraft:hopper"), "facing_direction", 5).unwrap();
        cache.set_block(1, y, 1, hopper);
        cache.set_block(1, y + 1, 1, BLOCKS.get("minecraft:chest"));
        cache.set_block(2, y, 1, BLOCKS.get("minecraft:chest"));
        run(&mut cache, 1);
        {
            let mut w = BlockWorld::new(&mut cache);
            container::inventory_mut(&mut w, [1, y + 1, 1]).unwrap()[0] = cobble(3);
        }
        // Tick 1 : l'entonnoir prend un item ; tick 9 : il le verse et en prend un autre.
        ticks(&mut cache, 1);
        assert_eq!(count(&mut cache, [1, y, 1]), 1);
        ticks(&mut cache, 8);
        assert_eq!(count(&mut cache, [2, y, 1]), 1);
        assert_eq!(count(&mut cache, [1, y + 1, 1]), 1);
        // Alimenté : plus rien ne bouge.
        cache.set_block(1, y, 0, BLOCKS.get("minecraft:redstone_block"));
        ticks(&mut cache, 20);
        assert!(disabled(block(&cache, [1, y, 1])));
        assert_eq!(count(&mut cache, [2, y, 1]), 1);
        cache.set_block(1, y, 0, BLOCKS.air);
        ticks(&mut cache, 30);
        assert_eq!(count(&mut cache, [2, y, 1]), 3);
    }

    #[test]
    fn picks_up_items_lying_on_top() {
        let mut cache = flat_cache("hopper_items");
        let y = ground(&mut cache);
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:hopper"));
        run(&mut cache, 1);
        let mut item = crate::block::redstone::sources::EntityBox::at_feet(
            crate::block::redstone::sources::EntityKind::Item,
            [0.5, y as f32 + 1.0, 0.5],
            0.25,
            0.25,
        );
        item.item = Some((42, cobble(5)));
        cache.block_updates.redstone.entities = vec![item];
        tick(&mut cache, &[(0, 0)]);
        assert_eq!(count(&mut cache, [0, y, 0]), 5);
        let taken = cache.block_updates.take_effects().entities;
        assert_eq!(
            taken,
            vec![EntityRequest::TakeItem {
                entity: 42,
                count: 5
            }]
        );
    }
}

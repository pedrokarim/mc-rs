//! Feu de camp et feu de camp des âmes : port de PMMP `block\Campfire` et `tile\Campfire`. Quatre emplacements d'une
//! seule pièce ; tant que le feu brûle, chaque emplacement cuit 10 ticks par mise à jour programmée, jusqu'à 600
//! (`FurnaceType::CAMPFIRE`), puis le résultat tombe au-dessus du feu. Allumé au briquet, à la boule de feu ou à
//! l'aura de feu, éteint à la pelle ou par l'eau au-dessus.
//!
//! NBT (PMMP `tile\Campfire`) : `Item1` à `Item4` (compound d'item), `ItemTime1` à `ItemTime4` (Int).

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::player::ItemStack;

use super::{item_name, nbt_int};
use crate::block::behavior::{Behavior, InteractContext, ItemChange, PlaceContext, Transaction};
use crate::block::facing::Facing;
use crate::block::families::{oriented, player_facing};
use crate::block::state;
use crate::block::world::{center, BlockWorld};
use crate::block_entities::{item_compound, item_from_compound, BlockEntity, BlockEntityKind};

/// PMMP `Campfire::UPDATE_INTERVAL_TICKS`.
const UPDATE_INTERVAL_TICKS: u64 = 10;
/// PMMP `FurnaceType::CAMPFIRE` et `SOUL_CAMPFIRE` : 600 ticks.
const COOK_DURATION: i32 = 600;
const SLOTS: usize = 4;

pub struct Campfire;

pub static CAMPFIRE: Campfire = Campfire;

fn is_lit(id: u32) -> bool {
    state::get_bool(id, "extinguished") == Some(false)
}

/// Résultat de cuisson au feu de camp (recettes BDS des blocs `campfire` et `soul_campfire`).
pub fn cook_result(input: &ItemStack) -> Option<ItemStack> {
    let db = crate::crafting::RECIPE_DB.get()?;
    Some(db.match_campfire(input)?.output.clone())
}

fn entity_mut<'w>(w: &'w mut BlockWorld, pos: [i32; 3]) -> &'w mut BlockEntity {
    if !w
        .block_entity(pos)
        .is_some_and(|be| be.kind == BlockEntityKind::Campfire)
    {
        w.set_block_entity(BlockEntity::new(BlockEntityKind::Campfire, pos));
    }
    let be = w
        .block_entity_mut(pos)
        .expect("block entity posé juste avant");
    be.items.resize(SLOTS, ItemStack::AIR);
    be
}

fn set_lit(w: &mut BlockWorld, pos: [i32; 3], id: u32, lit: bool) {
    if let Some(next) = state::with_bool(id, "extinguished", !lit) {
        w.set(pos, next);
    }
    if lit {
        // PMMP `ignite` : `FlintSteelSound`, puis mise à jour programmée.
        w.sound("ignite", center(pos));
        w.schedule(pos, UPDATE_INTERVAL_TICKS);
    } else {
        // PMMP `extinguish` : `FireExtinguishSound`.
        w.sound("extinguish.fire", center(pos));
    }
}

impl Behavior for Campfire {
    /// PMMP `Campfire::place` : pas sur un autre feu de camp, tourné comme le joueur, allumé.
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let below = w.get(Facing::Down.side(ctx.replace_pos));
        if state::short_name(below).ends_with("campfire") {
            return false;
        }
        let mut id = ctx.block;
        if let Some(facing) = player_facing(ctx) {
            id = oriented::write_horizontal(id, facing).unwrap_or(id);
        }
        id = state::with_bool(id, "extinguished", false).unwrap_or(id);
        tx.add(ctx.replace_pos, id);
        true
    }

    fn on_post_place(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        entity_mut(w, pos);
        if is_lit(id) {
            w.schedule(pos, UPDATE_INTERVAL_TICKS);
        }
    }

    /// PMMP `Campfire::onInteract`.
    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        let short = ctx.item_short().to_string();
        if !is_lit(id) {
            if short == "fire_charge" {
                ctx.item_change = ItemChange::Consume(1);
                set_lit(w, pos, id, true);
                // PMMP `BlazeShootSound` : LevelEvent `SOUND_BLAZE_SHOOT`.
                w.level_event(1009, center(pos), 0);
                return true;
            }
            let fire_aspect = crate::enchantments::enchantments_of(&ctx.item)
                .iter()
                .any(|e| e.kind == crate::enchantments::EnchantmentKind::FireAspect);
            if short == "flint_and_steel" || fire_aspect {
                if crate::durability::max_durability_by_name(&ctx.item_name).is_some() {
                    ctx.item_change = ItemChange::Damage(1);
                }
                set_lit(w, pos, id, true);
                return true;
            }
        } else if short.ends_with("_shovel") {
            ctx.item_change = ItemChange::Damage(1);
            set_lit(w, pos, id, false);
            return true;
        }
        if cook_result(&ctx.item).is_some() {
            let be = entity_mut(w, pos);
            if let Some(slot) = be.items.iter().position(|i| i.is_air()) {
                let mut one = ctx.item.clone();
                one.count = 1;
                be.items[slot] = one;
                be.data.campfire_times[slot] = 0;
                ctx.item_change = ItemChange::Consume(1);
                w.send_block_entity(pos);
                // PMMP `ItemFrameAddItemSound`.
                w.sound("block.itemframe.add_item", center(pos));
                return true;
            }
        }
        false
    }

    /// PMMP `ContainerTrait::onBlockDestroyedHook` : les items en train de cuire tombent.
    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        for item in take_items(w, pos) {
            w.drop_item(center(pos), item);
        }
        w.remove(pos);
    }

    /// PMMP `Campfire::onNearbyBlockChange` : l'eau au-dessus éteint le feu.
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let above = Facing::Up.side(pos);
        if is_lit(id) && crate::block_attachment::is_water(state::name(w.get(above))) {
            set_lit(w, pos, id, false);
        }
    }

    /// PMMP `Campfire::onScheduledUpdate`.
    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if !is_lit(id) {
            return;
        }
        let be = entity_mut(w, pos);
        let mut done = Vec::new();
        let mut any = false;
        for slot in 0..SLOTS {
            let item = be.items[slot].clone();
            if item.is_air() {
                continue;
            }
            any = true;
            let time = &mut be.data.campfire_times[slot];
            *time = (*time + UPDATE_INTERVAL_TICKS as i32).min(COOK_DURATION);
            if *time >= COOK_DURATION {
                *time = 0;
                be.items[slot] = ItemStack::AIR;
                done.push(cook_result(&item).unwrap_or(ItemStack::AIR));
            }
        }
        for result in done {
            if !result.is_air() {
                let [x, y, z] = pos;
                w.drop_item([x as f32 + 0.5, y as f32 + 1.0, z as f32 + 0.5], result);
            }
        }
        if any {
            w.send_block_entity(pos);
        }
        if w.rand_range(1, 6) == 1 {
            // PMMP `FurnaceType::CAMPFIRE::getCookSound` : `CampfireSound`.
            w.sound("block.campfire.crackle", center(pos));
        }
        w.schedule(pos, UPDATE_INTERVAL_TICKS);
    }
}

/// PMMP `tile\Campfire::writeSaveData` (le réseau reçoit les mêmes `Item1` à `Item4`).
pub fn write_nbt(be: &BlockEntity, c: &mut NbtCompound) {
    for (slot, item) in be.items.iter().enumerate().take(SLOTS) {
        if item.is_air() {
            continue;
        }
        if let Some(mut tag) = item_compound(item, slot as u8) {
            tag.remove("Slot");
            c.insert(format!("Item{}", slot + 1), NbtTag::Compound(tag));
            c.insert(
                format!("ItemTime{}", slot + 1),
                NbtTag::Int(be.data.campfire_times[slot]),
            );
        }
    }
}

/// PMMP `tile\Campfire::readSaveData`.
pub fn read_nbt(be: &mut BlockEntity, c: &NbtCompound) {
    be.items.resize(SLOTS, ItemStack::AIR);
    for slot in 0..SLOTS {
        if let Some(NbtTag::Compound(tag)) = c.get(&format!("Item{}", slot + 1)) {
            if let Some((_, item)) = item_from_compound(tag) {
                be.items[slot] = item;
            }
        }
        if let Some(time) = nbt_int(c, &format!("ItemTime{}", slot + 1)) {
            be.data.campfire_times[slot] = time;
        }
    }
}

/// Items d'un feu de camp cassé (PMMP `ContainerTrait::onBlockDestroyedHook`).
pub fn take_items(w: &mut BlockWorld, pos: [i32; 3]) -> Vec<ItemStack> {
    let Some(be) = w.block_entity_mut(pos) else {
        return Vec::new();
    };
    std::mem::take(&mut be.items)
        .into_iter()
        .filter(|i| !i.is_air() && item_name(i).is_some())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run, use_item};

    #[test]
    fn campfire_cooks_beef_in_600_ticks() {
        crate::crafting::init_for_tests();
        let mut cache = flat_cache("campfire");
        let y = ground(&mut cache);
        let pos = [0, y, 0];
        use_item(
            &mut cache,
            "minecraft:campfire",
            [0, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
        assert!(is_lit(block(&cache, pos)));
        use_item(
            &mut cache,
            "minecraft:beef",
            pos,
            Facing::Up,
            [0.5, 0.5, 0.5],
            0.0,
        );
        let be = cache.block_entity(pos).unwrap();
        assert_eq!(item_name(&be.items[0]), Some("minecraft:beef"));
        run(&mut cache, 590);
        assert!(!cache.block_entity(pos).unwrap().items[0].is_air());
        run(&mut cache, 20);
        assert!(cache.block_entity(pos).unwrap().items[0].is_air());
    }
}

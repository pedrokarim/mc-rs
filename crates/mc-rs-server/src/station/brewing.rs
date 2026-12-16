//! Alambic : port de PMMP `tile\BrewingStand::onUpdate` (une poudre de blaze donne 20 charges, une charge par
//! infusion de 400 ticks, ingrédient retiré à la fin) et `CraftingManager::matchBrewingRecipe` (changements de
//! contenant d'abord, puis mélanges de potions ; recettes de BDS).
//!
//! Cases (PMMP `BrewingStandInventory`) : 0 ingrédient, 1 à 3 fioles, 4 poudre de blaze.

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::player::ItemStack;

use super::{item_name, nbt_int, BlockData};
use crate::block::world::{center, BlockWorld};
use crate::block_entities::BlockEntityKind;
use crate::world::chunk_cache::ChunkCache;

pub const SLOT_INGREDIENT: usize = 0;
pub const SLOT_BOTTLES: [usize; 3] = [1, 2, 3];
pub const SLOT_FUEL: usize = 4;

/// PMMP `BrewingStand::BREW_TIME_TICKS`.
pub const BREW_TIME_TICKS: i32 = 400;
/// PMMP `BrewingFuelUseEvent::$fuelTime`.
pub const FUEL_PER_BLAZE_POWDER: i32 = 20;

/// `ContainerSetData` (PMMP `PROPERTY_BREWING_STAND_*`).
pub const PROPERTY_BREW_TIME: i32 = 0;
pub const PROPERTY_FUEL_AMOUNT: i32 = 1;
pub const PROPERTY_FUEL_TOTAL: i32 = 2;

/// Tag des fioles qui sortent d'une infusion.
const TAG_WAS_JUST_BREWED: &str = "wasJustBrewed";

/// PMMP `CraftingManager::matchBrewingRecipe` puis `getResultFor` : fiole obtenue avec cet ingrédient.
pub fn brew_result(input: &ItemStack, ingredient: &ItemStack) -> Option<ItemStack> {
    if input.is_air() || ingredient.is_air() {
        return None;
    }
    let db = crate::crafting::RECIPE_DB.get()?;
    for mix in &db.container_mixes {
        if mix.reagent == ingredient.id && mix.input == input.id {
            let mut out = input.clone();
            out.id = mix.output;
            return Some(out);
        }
    }
    for mix in &db.potion_mixes {
        if mix.reagent == (ingredient.id, ingredient.meta as i32)
            && mix.input == (input.id, input.meta as i32)
        {
            let mut out = ItemStack::new(mix.output.0, 1, 0);
            out.meta = mix.output.1 as u32;
            return Some(out);
        }
    }
    None
}

/// Alambics des chunks actifs, un tick de jeu.
pub fn tick(cache: &mut ChunkCache, chunks: &[(i32, i32)]) {
    for pos in cache.block_entity_positions(chunks, &[BlockEntityKind::BrewingStand]) {
        let mut w = BlockWorld::new(cache);
        tick_one(&mut w, pos);
    }
}

/// PMMP `BrewingStand::onUpdate`.
fn tick_one(w: &mut BlockWorld, pos: [i32; 3]) {
    let Some(be) = w.block_entity(pos) else {
        return;
    };
    let mut items = be.items.clone();
    items.resize(5, ItemStack::AIR);
    let mut d = be.data.clone();
    let before = (items.clone(), d.clone());

    let ingredient = items[SLOT_INGREDIENT].clone();
    let recipes: Vec<(usize, ItemStack)> = SLOT_BOTTLES
        .iter()
        .filter_map(|&slot| brew_result(&items[slot], &ingredient).map(|out| (slot, out)))
        .collect();
    let can_brew = !recipes.is_empty();

    if d.fuel_amount <= 0 && can_brew {
        // PMMP `checkFuel` : une poudre de blaze.
        let fuel = &mut items[SLOT_FUEL];
        if item_name(fuel) == Some("minecraft:blaze_powder") {
            fuel.count -= 1;
            if fuel.count == 0 {
                *fuel = ItemStack::AIR;
            }
            d.fuel_amount = FUEL_PER_BLAZE_POWDER;
            d.fuel_total = FUEL_PER_BLAZE_POWDER;
        }
    }

    let mut brewed = false;
    if d.fuel_amount > 0 {
        if can_brew {
            if d.brew_time == 0 {
                d.brew_time = BREW_TIME_TICKS;
                d.fuel_amount -= 1;
            }
            d.brew_time -= 1;
            if d.brew_time <= 0 {
                for (slot, mut out) in recipes {
                    // BDS 1.26.70.3 marque chaque fiole sortie de l'alambic (relevé par la suite `alambic`).
                    crate::item_extra_data::edit_nbt(&mut out, |nbt| {
                        nbt.insert(TAG_WAS_JUST_BREWED.into(), NbtTag::Byte(1));
                    });
                    items[slot] = out;
                    brewed = true;
                }
                let ingredient = &mut items[SLOT_INGREDIENT];
                ingredient.count -= 1;
                if ingredient.count == 0 {
                    *ingredient = ItemStack::AIR;
                }
                d.brew_time = 0;
            }
        } else {
            d.brew_time = 0;
        }
    } else {
        d.brew_time = 0;
        d.fuel_amount = 0;
        d.fuel_total = 0;
    }

    if (items.clone(), d.clone()) != before {
        if let Some(be) = w.block_entity_mut(pos) {
            be.items = items;
            be.data = d;
        }
        w.update_around(pos);
    }
    if brewed {
        // PMMP `PotionFinishBrewingSound`.
        w.sound("potion.brewed", center(pos));
    }
}

/// Valeurs envoyées aux joueurs qui regardent l'alambic.
pub fn window_data(data: &BlockData) -> Vec<(i32, i32)> {
    vec![
        (PROPERTY_BREW_TIME, data.brew_time),
        (PROPERTY_FUEL_AMOUNT, data.fuel_amount),
        (PROPERTY_FUEL_TOTAL, data.fuel_total),
    ]
}

/// `CookTime`, `FuelAmount`, `FuelTotal` (PMMP `tile\BrewingStand::writeSaveData`, Short).
pub fn write_nbt(data: &BlockData, c: &mut NbtCompound) {
    c.insert("CookTime".into(), NbtTag::Short(data.brew_time as i16));
    c.insert("FuelAmount".into(), NbtTag::Short(data.fuel_amount as i16));
    c.insert("FuelTotal".into(), NbtTag::Short(data.fuel_total as i16));
}

/// PMMP `tile\BrewingStand::readSaveData`.
pub fn read_nbt(data: &mut BlockData, c: &NbtCompound) {
    data.brew_time = nbt_int(c, "BrewTime")
        .or_else(|| nbt_int(c, "CookTime"))
        .unwrap_or(0);
    data.fuel_total = nbt_int(c, "FuelTotal").unwrap_or(0);
    data.fuel_amount = nbt_int(c, "Fuel")
        .or_else(|| nbt_int(c, "FuelAmount"))
        .unwrap_or(0);
    if data.fuel_total == 0 {
        data.fuel_total = data.fuel_amount;
    }
    if data.fuel_amount == 0 {
        data.fuel_total = 0;
        data.brew_time = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{flat_cache, ground};
    use crate::block_entities::BlockEntity;

    fn potion(meta: u32) -> ItemStack {
        let mut p = super::super::stack("minecraft:potion", 1).unwrap();
        p.meta = meta;
        p
    }

    #[test]
    fn water_and_nether_wart_make_awkward_potions() {
        crate::crafting::init_for_tests();
        let mut cache = flat_cache("brewing");
        let y = ground(&mut cache);
        let pos = [0, y, 0];
        let id = crate::block::state::default_state("minecraft:brewing_stand").unwrap();
        {
            let mut w = BlockWorld::new(&mut cache);
            w.set(pos, id);
            let mut be = BlockEntity::new(BlockEntityKind::BrewingStand, pos);
            be.items = vec![
                super::super::stack("minecraft:nether_wart", 2).unwrap(),
                potion(0),
                potion(0),
                ItemStack::AIR,
                super::super::stack("minecraft:blaze_powder", 1).unwrap(),
            ];
            w.set_block_entity(be);
        }
        for _ in 0..BREW_TIME_TICKS {
            tick_one(&mut BlockWorld::new(&mut cache), pos);
        }
        let be = cache.block_entity(pos).unwrap();
        // Potion étrange : type 4 (PMMP `PotionTypeIds::AWKWARD`).
        assert_eq!(be.items[1].meta, 4);
        assert_eq!(be.items[2].meta, 4);
        assert!(be.items[3].is_air());
        assert_eq!(be.items[SLOT_INGREDIENT].count, 1);
        assert!(be.items[SLOT_FUEL].is_air());
        assert_eq!(be.data.fuel_amount, FUEL_PER_BLAZE_POWDER - 1);
    }
}

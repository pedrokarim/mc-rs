//! Table de cartographie. Ni PMMP, ni dragonfly, ni Allay ne la gèrent. Les deux recettes sans forme de BDS (papier
//! en carte vide, papier et boussole en carte de localisation) passent par `CraftRecipe`, et le renommage par
//! `CraftRecipeOptional` avec le nom saisi.
// shortcut: copie, agrandissement et verrouillage des cartes (recettes « multiples » de BDS) refusés, à faire quand
// mc-rs aura des cartes remplies (identifiant de carte, `MapInfoRequest`)

use mc_rs_proto::packets::player::ItemStack;

use super::item_nbt::set_custom_name;
use super::Craft;

pub const SLOT_INPUT: usize = 0;
pub const SLOT_ADDITIONAL: usize = 1;

pub fn craft(slots: &[ItemStack], recipe_id: u32, name: Option<&str>) -> Result<Craft, String> {
    let input = slots.get(SLOT_INPUT).cloned().unwrap_or(ItemStack::AIR);
    let additional = slots
        .get(SLOT_ADDITIONAL)
        .cloned()
        .unwrap_or(ItemStack::AIR);
    let db = crate::crafting::RECIPE_DB
        .get()
        .ok_or("recipes not loaded")?;
    if let Some(recipe) = db
        .shapeless
        .iter()
        .find(|r| r.info.net_id == recipe_id && r.info.block == "cartography_table")
    {
        // Chaque ingrédient est pris dans une case différente, dans l'ordre de la recette.
        let mut used = [false, false];
        let mut consume = Vec::new();
        for ingredient in &recipe.ingredients {
            let found = [(SLOT_INPUT, &input), (SLOT_ADDITIONAL, &additional)]
                .into_iter()
                .find(|(slot, item)| !used[*slot] && ingredient.matches(item))
                .ok_or("ingredient missing")?;
            used[found.0] = true;
            consume.push((found.0, 1));
        }
        let mut output = recipe
            .output
            .first()
            .cloned()
            .ok_or("recipe without output")?;
        if let Some(name) = name {
            set_custom_name(&mut output, name);
        }
        return Ok(Craft { output, consume });
    }
    // Renommage seul : une carte dans l'entrée, rien dans la case du bas.
    match name {
        Some(name) if !input.is_air() && additional.is_air() => {
            let mut output = input.clone();
            set_custom_name(&mut output, name);
            Ok(Craft {
                output,
                consume: vec![(SLOT_INPUT, input.count)],
            })
        }
        _ => Err(format!("cartography recipe {recipe_id} is not supported")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::station::{item_name, stack};

    #[test]
    fn paper_and_compass_make_a_locator_map() {
        crate::crafting::init_for_tests();
        let db = crate::crafting::RECIPE_DB.get().unwrap();
        let recipe = db
            .shapeless
            .iter()
            .find(|r| r.info.id == "minecraft:cartography_table_locator_map")
            .unwrap();
        let paper = stack("minecraft:paper", 1).unwrap();
        let compass = stack("minecraft:compass", 1).unwrap();
        let craft = craft(&[paper.clone(), compass], recipe.info.net_id, None).unwrap();
        assert_eq!(item_name(&craft.output), Some("minecraft:empty_map"));
        assert_eq!(craft.output.meta, 2);
        assert_eq!(craft.consume, vec![(0, 1), (1, 1)]);
        assert!(super::craft(&[paper, ItemStack::AIR], recipe.info.net_id, None).is_err());
    }
}

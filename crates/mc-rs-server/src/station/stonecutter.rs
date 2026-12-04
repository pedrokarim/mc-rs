//! Tailleur de pierre : port de dragonfly `handleStonecutting` (PMMP n'en a pas). Recette sans forme du bloc
//! `stonecutter` désignée par son identifiant réseau ; l'entrée perd une pièce par fabrication et la sortie est
//! multipliée d'autant.

use mc_rs_proto::packets::player::ItemStack;

use super::Craft;

pub const SLOT_INPUT: usize = 0;

pub fn craft(slots: &[ItemStack], recipe_id: u32, times: u8) -> Result<Craft, String> {
    let db = crate::crafting::RECIPE_DB
        .get()
        .ok_or("recipes not loaded")?;
    let recipe = db
        .shapeless
        .iter()
        .find(|r| r.info.net_id == recipe_id)
        .ok_or_else(|| format!("unknown recipe {recipe_id}"))?;
    if recipe.info.block != "stonecutter" {
        return Err(format!("recipe {recipe_id} is not a stonecutter recipe"));
    }
    let times = u16::from(times);
    if times < 1 {
        return Err("times crafted must be at least 1".into());
    }
    let input = slots.get(SLOT_INPUT).cloned().unwrap_or(ItemStack::AIR);
    if input.count < times {
        return Err("input count is less than the number of crafts".into());
    }
    let expected = recipe.ingredients.first().ok_or("recipe without input")?;
    let mut one = input.clone();
    one.count = 1;
    if !expected.matches(&one) {
        return Err("input item does not match the recipe".into());
    }
    let mut output = recipe
        .output
        .first()
        .cloned()
        .ok_or("recipe without output")?;
    output.count *= times;
    Ok(Craft {
        output,
        consume: vec![(SLOT_INPUT, times)],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::station::{item_name, stack};

    #[test]
    fn stone_into_slabs() {
        crate::crafting::init_for_tests();
        let db = crate::crafting::RECIPE_DB.get().unwrap();
        let stone = stack("minecraft:stone", 3).unwrap();
        let recipe = db
            .shapeless
            .iter()
            .find(|r| {
                r.info.block == "stonecutter"
                    && r.ingredients[0].matches(&stone)
                    && item_name(&r.output[0]) == Some("minecraft:stone_slab")
            })
            .or_else(|| {
                db.shapeless.iter().find(|r| {
                    r.info.block == "stonecutter"
                        && r.ingredients[0].matches(&stone)
                        && r.output[0].count == 2
                })
            })
            .expect("recette de dalles de pierre");
        let craft = craft(std::slice::from_ref(&stone), recipe.info.net_id, 2).unwrap();
        assert_eq!(craft.output.count, 4);
        assert_eq!(craft.consume, vec![(0, 2)]);
        assert!(super::craft(&[stone], recipe.info.net_id, 4).is_err());
    }
}

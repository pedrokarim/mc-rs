//! Table de forgeron : port de dragonfly `handleSmithing` (PMMP n'en a pas). Recettes de BDS : amélioration en
//! netherite (l'objet garde sa NBT, enchantements et usure compris, et change de type) et garnitures d'armure
//! (NBT `Trim` : `Material` et `Pattern`, dragonfly `armourTrim`). Une pièce de chaque case part.

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::player::ItemStack;

use super::{short_name, Craft};
use crate::item_extra_data::edit_nbt;

/// Cases (dragonfly `smithingInputSlot`, `smithingMaterialSlot`, `smithingTemplateSlot` : 51, 52, 53).
pub const SLOT_INPUT: usize = 0;
pub const SLOT_MATERIAL: usize = 1;
pub const SLOT_TEMPLATE: usize = 2;

/// Matériau de garniture d'un objet (dragonfly `ArmourTrimMaterial::TrimMaterial`).
pub fn trim_material(item: &str) -> Option<&'static str> {
    Some(match item {
        "amethyst_shard" => "amethyst",
        "copper_ingot" => "copper",
        "diamond" => "diamond",
        "emerald" => "emerald",
        "gold_ingot" => "gold",
        "iron_ingot" => "iron",
        "lapis_lazuli" => "lapis",
        "quartz" => "quartz",
        "netherite_ingot" => "netherite",
        "redstone" => "redstone",
        "resin_brick" => "resin",
        _ => return None,
    })
}

pub fn craft(slots: &[ItemStack], recipe_id: u32) -> Result<Craft, String> {
    let db = crate::crafting::RECIPE_DB
        .get()
        .ok_or("recipes not loaded")?;
    let (recipe, trim) = db
        .smithing_transform
        .iter()
        .map(|r| (r, false))
        .chain(db.smithing_trim.iter().map(|r| (r, true)))
        .find(|(r, _)| r.net_id == recipe_id)
        .ok_or_else(|| format!("unknown smithing recipe {recipe_id}"))?;
    let slot = |i: usize| {
        let mut item = slots.get(i).cloned().unwrap_or(ItemStack::AIR);
        item.count = item.count.min(1);
        item
    };
    let (input, material, template) = (slot(SLOT_INPUT), slot(SLOT_MATERIAL), slot(SLOT_TEMPLATE));
    if !recipe.base.matches(&input) {
        return Err("input item does not match the recipe".into());
    }
    if !recipe.addition.matches(&material) {
        return Err("material does not match the recipe".into());
    }
    if !recipe.template.matches(&template) {
        return Err("template does not match the recipe".into());
    }
    let mut output = input.clone();
    if trim {
        let pattern = short_name(&template)
            .strip_suffix("_armor_trim_smithing_template")
            .ok_or("template is not an armour trim")?
            .to_string();
        let material = trim_material(short_name(&material)).ok_or("not a trim material")?;
        edit_nbt(&mut output, |nbt| {
            let mut tag = NbtCompound::new();
            tag.insert("Material".into(), NbtTag::String(material.to_string()));
            tag.insert("Pattern".into(), NbtTag::String(pattern));
            nbt.insert("Trim".into(), NbtTag::Compound(tag));
        });
    } else {
        let target = recipe.output.as_ref().ok_or("transform without output")?;
        output.id = target.id;
        output.meta = target.meta;
        output.block_runtime_id = target.block_runtime_id;
    }
    Ok(Craft {
        output,
        consume: vec![(SLOT_INPUT, 1), (SLOT_MATERIAL, 1), (SLOT_TEMPLATE, 1)],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::durability::{damage_of, set_damage};
    use crate::station::{item_name, stack};

    #[test]
    fn netherite_upgrade_keeps_damage_and_trim_adds_nbt() {
        crate::crafting::init_for_tests();
        let db = crate::crafting::RECIPE_DB.get().unwrap();
        let mut sword = stack("minecraft:diamond_sword", 1).unwrap();
        set_damage(&mut sword, 30);
        let ingot = stack("minecraft:netherite_ingot", 1).unwrap();
        let template = stack("minecraft:netherite_upgrade_smithing_template", 1).unwrap();
        let recipe = db
            .smithing_transform
            .iter()
            .find(|r| r.base.matches(&sword))
            .expect("recette de l'épée en netherite");
        let craft = craft(&[sword, ingot, template], recipe.net_id).unwrap();
        assert_eq!(item_name(&craft.output), Some("minecraft:netherite_sword"));
        assert_eq!(damage_of(&craft.output), 30);

        let helmet = stack("minecraft:iron_helmet", 1).unwrap();
        let gold = stack("minecraft:gold_ingot", 1).unwrap();
        let coast = stack("minecraft:coast_armor_trim_smithing_template", 1).unwrap();
        let trim = db.smithing_trim.first().expect("recette de garniture");
        let trimmed = super::craft(&[helmet, gold, coast], trim.net_id).unwrap();
        let nbt = crate::item_extra_data::nbt_of(&trimmed.output).unwrap();
        let Some(NbtTag::Compound(tag)) = nbt.get("Trim") else {
            panic!("pas de garniture");
        };
        assert_eq!(tag.get("Pattern"), Some(&NbtTag::String("coast".into())));
        assert_eq!(tag.get("Material"), Some(&NbtTag::String("gold".into())));
    }
}

//! Table de cartographie. Ni PMMP, ni dragonfly, ni Allay ne la gèrent. Les deux recettes sans forme de BDS (papier
//! en carte vide, papier et boussole en carte de localisation) passent par `CraftRecipe`, et le renommage par
//! `CraftRecipeOptional` avec le nom saisi.
//!
//! Recettes « multiples » relevées sur BDS 1.26.70.3 (suite des cartes), demandées par `CraftRecipeOptional`
//! (BDS se fige parfois sur un `CraftRecipe` pour elles) :
//! - copie : carte remplie et carte vide donnent deux cartes au même `map_uuid` ;
//! - agrandissement : carte remplie et papier donnent une nouvelle carte, échelle suivante, centrée sur la grille de
//!   cette échelle, identifiants pris au compteur des acteurs ;
//! - verrou : carte remplie et vitre donnent une copie verrouillée, identifiant hors du compteur.
//!
//! Les deux nouvelles cartes portent `map_is_init` en plus de `map_uuid`.
// shortcut: carte de localisation améliorée (recette multiple `98c84b38`) refusée, à faire avec les cartes de
// localisation et leurs marqueurs

use mc_rs_nbt::NbtTag;
use mc_rs_proto::packets::player::ItemStack;

use super::item_nbt::set_custom_name;
use super::{item_name, Craft, CraftContext};
use crate::map;

pub const SLOT_INPUT: usize = 0;
pub const SLOT_ADDITIONAL: usize = 1;

/// Recettes multiples de la table (identifiants `ComplexRecipeIds` de BDS).
const CLONING: &str = "442d85ed-8272-4543-a6f1-418f90ded05d";
const EXTENDING: &str = "8b36268c-1829-483c-a0f1-993b7156a8f2";
const LOCKING: &str = "602234e4-cac1-4353-8bb7-b1ebff70024b";

pub fn craft(
    slots: &[ItemStack],
    recipe_id: u32,
    name: Option<&str>,
    ctx: &CraftContext,
) -> Result<Craft, String> {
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
    if let Some(multi) = db.multi.iter().find(|m| m.net_id == recipe_id) {
        let mut craft = map_recipe(multi.uuid, &input, &additional, ctx)?;
        if let Some(name) = name {
            set_custom_name(&mut craft.output, name);
        }
        return Ok(craft);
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

fn is(uuid: [u8; 16], text: &str) -> bool {
    crate::recipes_bds::parse_uuid(text).is_ok_and(|u| u == uuid)
}

/// Copie, agrandissement ou verrou d'une carte remplie.
fn map_recipe(
    uuid: [u8; 16],
    input: &ItemStack,
    additional: &ItemStack,
    ctx: &CraftContext,
) -> Result<Craft, String> {
    if item_name(input) != Some(map::FILLED_MAP) {
        return Err("a filled map is required".into());
    }
    let source = map::map_id_of(input)
        .and_then(map::get)
        .ok_or("unknown map")?;
    // BDS réserve les échelles englobantes de la carte copiée ou verrouillée, pas de celle qu'on agrandit.
    let reserve_parents = || map::ensure_parents(ctx.actor_world_start, source.id);
    let consume = vec![(SLOT_INPUT, 1), (SLOT_ADDITIONAL, 1)];
    let wanted = |name: &str| -> Result<(), String> {
        if item_name(additional) == Some(name) {
            Ok(())
        } else {
            Err(format!("{name} is required"))
        }
    };
    let mut output = input.clone();
    output.count = 1;
    let created = if is(uuid, CLONING) {
        wanted("minecraft:empty_map")?;
        reserve_parents();
        output.count = 2;
        return Ok(Craft { output, consume });
    } else if is(uuid, EXTENDING) {
        wanted("minecraft:paper")?;
        if source.scale >= map::MAX_SCALE || source.locked {
            return Err("this map cannot be extended".into());
        }
        let scale = source.scale + 1;
        // Centre de la grille de l'échelle suivante qui contient le centre de la carte (Java
        // `MapItemSavedData::scaled`).
        let center = source.center.map(|c| map::center_for(c as f32, scale));
        map::create(ctx.actor_world_start, scale, center, source.dimension)
    } else if is(uuid, LOCKING) {
        wanted("minecraft:glass_pane")?;
        if source.locked {
            return Err("this map is already locked".into());
        }
        reserve_parents();
        map::create_locked_copy(&source)
    } else {
        return Err("map recipe not supported".into());
    };
    crate::item_extra_data::edit_nbt(&mut output, |nbt| {
        nbt.insert(map::TAG_MAP_IS_INIT.into(), NbtTag::Byte(1));
        nbt.insert(map::TAG_MAP_UUID.into(), NbtTag::Long(created.id));
    });
    Ok(Craft { output, consume })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::station::stack;

    fn multi(uuid: &str) -> u32 {
        let wanted = crate::recipes_bds::parse_uuid(uuid).unwrap();
        crate::crafting::RECIPE_DB
            .get()
            .unwrap()
            .multi
            .iter()
            .find(|m| m.uuid == wanted)
            .unwrap()
            .net_id
    }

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
        let ctx = CraftContext::default();
        let craft = craft(&[paper.clone(), compass], recipe.info.net_id, None, &ctx).unwrap();
        assert_eq!(item_name(&craft.output), Some("minecraft:empty_map"));
        assert_eq!(craft.output.meta, 2);
        assert_eq!(craft.consume, vec![(0, 1), (1, 1)]);
        assert!(super::craft(&[paper, ItemStack::AIR], recipe.info.net_id, None, &ctx).is_err());
    }

    #[test]
    fn map_copy_extension_and_lock_follow_bds() {
        crate::crafting::init_for_tests();
        let ctx = CraftContext::default();
        let source = map::create(0, 0, [0, 0], 0);
        let mut filled = stack(map::FILLED_MAP, 1).unwrap();
        map::set_map_id(&mut filled, source.id, None);

        let empty = stack(map::EMPTY_MAP, 1).unwrap();
        let copy = craft(&[filled.clone(), empty.clone()], multi(CLONING), None, &ctx).unwrap();
        assert_eq!(copy.output.count, 2);
        assert_eq!(map::map_id_of(&copy.output), Some(source.id));
        assert_eq!(copy.consume, vec![(0, 1), (1, 1)]);

        let paper = stack("minecraft:paper", 1).unwrap();
        let extended = craft(&[filled.clone(), paper], multi(EXTENDING), None, &ctx).unwrap();
        let bigger = map::get(map::map_id_of(&extended.output).unwrap()).unwrap();
        // BDS : échelle 1, origine (64, 64), puis quatre identifiants (la carte et les échelles 2 à 4) une fois
        // tenue en main.
        assert_eq!((bigger.scale, bigger.center), (1, [64, 64]));
        let bigger = map::ensure_parents(0, bigger.id).unwrap();
        assert_eq!(bigger.included_in().len(), 4);

        let pane = stack("minecraft:glass_pane", 1).unwrap();
        let locked = craft(&[filled.clone(), pane], multi(LOCKING), None, &ctx).unwrap();
        let copy = map::get(map::map_id_of(&locked.output).unwrap()).unwrap();
        assert!(copy.locked && copy.id > 0 && copy.center == source.center);

        assert!(craft(&[filled, empty], multi(LOCKING), None, &ctx).is_err());
    }
}

//! Enclume : port de dragonfly `handleCraftRecipeOptional` (`server/session/handler_anvil.go`), PMMP n'en ayant
//! pas. Réparation par le matériau (un quart de la durabilité par pièce), fusion de deux objets du même type
//! (durabilités additionnées plus 12 %), fusion des enchantements (coût de rareté × niveaux gagnés, divisé par
//! deux depuis un livre), renommage (1 niveau). Le coût total ajoute les `RepairCost` des deux entrées ; à 40 ou
//! plus l'opération est refusée hors créatif, sauf un simple renommage ramené à 39. Le résultat reçoit
//! `RepairCost` = 2 × max(résultat, matériau) + 1, sauf un simple renommage.

use mc_rs_proto::packets::player::ItemStack;

use super::item_nbt::{repair_cost, set_custom_name, set_repair_cost};
use super::{short_name, Craft, CraftContext};
use crate::durability::{damage_of, max_durability, set_damage};
use crate::enchantments::{enchantments_of, set_enchantments, EnchantmentInstance};

pub const SLOT_INPUT: usize = 0;
pub const SLOT_MATERIAL: usize = 1;

/// Coût au-delà duquel l'enclume refuse (« Trop cher ! »).
const TOO_EXPENSIVE: i32 = 40;

/// Matériau qui répare l'objet à l'enclume (composant `minecraft:repairable` des objets vanilla ; dragonfly
/// `toolTierRepairable`, `armourTierRepairable`, `Elytra`, `TurtleShell`).
pub fn repairs(input: &str, material: &str) -> bool {
    let prefix = |p: &str| input.starts_with(p);
    if prefix("wooden_") || input == "shield" {
        return material.ends_with("_planks");
    }
    if prefix("stone_") {
        return matches!(material, "cobblestone" | "cobbled_deepslate" | "blackstone");
    }
    if prefix("leather_") {
        return material == "leather";
    }
    if prefix("golden_") {
        return material == "gold_ingot";
    }
    if prefix("copper_") {
        return material == "copper_ingot";
    }
    if prefix("iron_") || prefix("chainmail_") {
        return material == "iron_ingot";
    }
    if prefix("diamond_") {
        return material == "diamond";
    }
    if prefix("netherite_") {
        return material == "netherite_ingot";
    }
    match input {
        "elytra" => material == "phantom_membrane",
        "turtle_helmet" => material == "turtle_scute",
        "mace" => material == "breeze_rod",
        "wolf_armor" => material == "armadillo_scute",
        _ => false,
    }
}

fn remaining(item: &ItemStack) -> i32 {
    max_durability(item).map_or(0, |max| max as i32 - damage_of(item) as i32)
}

fn set_remaining(item: &mut ItemStack, remaining: i32) {
    if let Some(max) = max_durability(item) {
        set_damage(item, (max as i32 - remaining).clamp(0, max as i32) as u32);
    }
}

/// dragonfly `repairItemWithMaterial` : chaque pièce rend un quart de la durabilité maximale.
fn repair_with_material(
    input: &ItemStack,
    material: &ItemStack,
    result: &mut ItemStack,
) -> Result<(i32, u16), String> {
    let max = max_durability(input).unwrap_or(0) as i32;
    let delta = |item: &ItemStack| (max - remaining(item)).min(max / 4);
    if delta(input) <= 0 {
        return Err("input item is already fully repaired".into());
    }
    let (mut cost, mut count) = (0, 0u16);
    while delta(result) > 0 && count < material.count {
        let next = remaining(result) + delta(result);
        set_remaining(result, next);
        cost += 1;
        count += 1;
    }
    Ok((cost, count))
}

/// dragonfly `repairItemWithDurable` : les deux durabilités plus 12 % du maximum.
fn repair_with_durable(input: &ItemStack, other: &ItemStack, result: &mut ItemStack) -> i32 {
    let max = max_durability(input).unwrap_or(0) as i32;
    let durability = (remaining(input) + remaining(other) + max * 12 / 100).min(max);
    if durability > remaining(input) {
        set_remaining(result, durability);
        2
    } else {
        0
    }
}

/// dragonfly `mergeEnchantments` : renvoie (au moins un enchantement compatible, au moins un incompatible).
fn merge_enchantments(
    input: &ItemStack,
    material: &ItemStack,
    result: &mut ItemStack,
    cost: &mut i32,
    from_book: bool,
) -> (bool, bool) {
    let input_name = super::item_name(input).unwrap_or("");
    let input_is_book = short_name(input) == "enchanted_book";
    let existing = enchantments_of(input);
    let mut merged = enchantments_of(result);
    let (mut has_compatible, mut has_incompatible) = (false, false);
    for enchant in enchantments_of(material) {
        let kind = enchant.kind;
        let mut compatible = input_is_book || kind.applies_to(input_name);
        for other in &existing {
            if other.kind != kind && !kind.compatible_with(other.kind) {
                compatible = false;
                *cost += 1;
            }
        }
        if !compatible {
            has_incompatible = true;
            continue;
        }
        has_compatible = true;
        let mut level = enchant.level;
        let mut level_cost = i32::from(level);
        if let Some(current) = existing.iter().find(|e| e.kind == kind) {
            if current.level > level || (current.level == level && level == kind.max_level()) {
                has_incompatible = true;
                continue;
            } else if current.level == level {
                level += 1;
            }
            level_cost = i32::from(level) - i32::from(current.level);
        }
        let mut rarity_cost = kind.anvil_cost() as i32;
        if from_book {
            rarity_cost = (rarity_cost / 2).max(1);
        }
        match merged.iter_mut().find(|e| e.kind == kind) {
            Some(e) => e.level = level,
            None => merged.push(EnchantmentInstance::new(kind, level)),
        }
        *cost += rarity_cost * level_cost;
        if input.count > 1 {
            *cost = TOO_EXPENSIVE;
        }
    }
    set_enchantments(result, &merged);
    (has_compatible, has_incompatible)
}

/// `CraftRecipeOptional` à l'enclume : `name` est le nom saisi, s'il y en a un.
pub fn craft(
    slots: &[ItemStack],
    name: Option<&str>,
    ctx: &mut CraftContext,
) -> Result<Craft, String> {
    let input = slots.get(SLOT_INPUT).cloned().unwrap_or(ItemStack::AIR);
    if input.is_air() {
        return Err("no item in input slot".into());
    }
    let material = slots.get(SLOT_MATERIAL).cloned().unwrap_or(ItemStack::AIR);
    let mut result = input.clone();
    let mut anvil_cost = repair_cost(&input) as i32;
    if !material.is_air() {
        anvil_cost += repair_cost(&material) as i32;
    }
    let (mut action_cost, mut rename_cost, mut repair_count) = (0, 0, 0u16);
    if !material.is_air() {
        if max_durability(&input).is_some() && repairs(short_name(&input), short_name(&material)) {
            (action_cost, repair_count) = repair_with_material(&input, &material, &mut result)?;
        } else {
            let from_book =
                short_name(&material) == "enchanted_book" && !enchantments_of(&material).is_empty();
            let durable = max_durability(&input).is_some();
            if !from_book && (input.id != material.id || !durable) {
                return Err("material can neither repair nor enchant the input".into());
            }
            if durable && !from_book {
                action_cost = repair_with_durable(&input, &material, &mut result);
            }
            let (compatible, incompatible) =
                merge_enchantments(&input, &material, &mut result, &mut action_cost, from_book);
            if !durable && incompatible && !compatible {
                return Err("no compatible enchantments".into());
            }
        }
    }
    if let Some(name) = name {
        rename_cost = 1;
        action_cost += rename_cost;
        set_custom_name(&mut result, name);
    }
    let mut cost = action_cost + anvil_cost;
    if cost <= 0 {
        return Err("no action was taken".into());
    }
    let rename_only = rename_cost == action_cost && rename_cost > 0;
    if rename_only && cost >= TOO_EXPENSIVE {
        cost = TOO_EXPENSIVE - 1;
    }
    if !ctx.creative {
        if cost >= TOO_EXPENSIVE {
            return Err("too expensive".into());
        }
        if ctx.xp_level < cost {
            return Err("not enough experience".into());
        }
        ctx.effects.xp_levels_spent = cost;
        ctx.effects.anvil_used = true;
    }
    let mut new_cost = repair_cost(&result);
    if !material.is_air() {
        new_cost = new_cost.max(repair_cost(&material));
    }
    if !rename_only {
        new_cost = new_cost * 2 + 1;
    }
    set_repair_cost(&mut result, new_cost);

    let mut consume = vec![(SLOT_INPUT, input.count)];
    if !material.is_air() {
        let count = if repair_count > 0 {
            repair_count
        } else {
            material.count
        };
        consume.push((SLOT_MATERIAL, count));
    }
    Ok(Craft {
        output: result,
        consume,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enchantments::EnchantmentKind;
    use crate::station::item_nbt::custom_name;
    use crate::station::stack;

    fn ctx(level: i32) -> CraftContext {
        CraftContext {
            xp_level: level,
            ..Default::default()
        }
    }

    fn damaged(name: &str, damage: u32) -> ItemStack {
        let mut item = stack(name, 1).unwrap();
        set_damage(&mut item, damage);
        item
    }

    #[test]
    fn material_repairs_a_quarter_per_piece() {
        // Pioche en diamant (1562) usée de 1000 : chaque diamant rend un quart (390), le troisième finit la
        // réparation (390 + 390 + 220), les deux autres restent.
        let pick = damaged("minecraft:diamond_pickaxe", 1000);
        let diamonds = stack("minecraft:diamond", 5).unwrap();
        let mut c = ctx(30);
        let craft = craft(&[pick, diamonds], None, &mut c).unwrap();
        assert_eq!(damage_of(&craft.output), 0);
        assert_eq!(craft.consume, vec![(0, 1), (1, 3)]);
        // Coût : 3 (pièces) + 0 (RepairCost des entrées).
        assert_eq!(c.effects.xp_levels_spent, 3);
        assert!(c.effects.anvil_used);
        assert_eq!(repair_cost(&craft.output), 1);
    }

    #[test]
    fn two_tools_merge_durability_and_enchantments() {
        let mut a = damaged("minecraft:iron_sword", 200);
        let mut b = damaged("minecraft:iron_sword", 100);
        set_enchantments(
            &mut a,
            &[EnchantmentInstance::new(EnchantmentKind::Sharpness, 2)],
        );
        set_enchantments(
            &mut b,
            &[EnchantmentInstance::new(EnchantmentKind::Sharpness, 2)],
        );
        let mut c = ctx(30);
        let craft = craft(&[a, b], None, &mut c).unwrap();
        // Épée en fer (251) : 51 + 151 + 30 (12 %) = 232 restants.
        assert_eq!(damage_of(&craft.output), 19);
        let enchants = enchantments_of(&craft.output);
        assert_eq!(
            enchants,
            vec![EnchantmentInstance::new(EnchantmentKind::Sharpness, 3)]
        );
        // 2 (réparation) + 1 (tranchant, rareté commune) × 1 niveau gagné.
        assert_eq!(c.effects.xp_levels_spent, 3);
    }

    #[test]
    fn book_halves_the_rarity_cost() {
        let pick = stack("minecraft:diamond_pickaxe", 1).unwrap();
        let mut book = stack("minecraft:enchanted_book", 1).unwrap();
        set_enchantments(
            &mut book,
            &[EnchantmentInstance::new(EnchantmentKind::SilkTouch, 1)],
        );
        let mut c = ctx(30);
        let craft = craft(&[pick, book], None, &mut c).unwrap();
        // Toucher de soie : rareté très rare (8), divisée par deux depuis un livre.
        assert_eq!(c.effects.xp_levels_spent, 4);
        assert_eq!(
            enchantments_of(&craft.output),
            vec![EnchantmentInstance::new(EnchantmentKind::SilkTouch, 1)]
        );
    }

    #[test]
    fn rename_costs_one_and_is_capped() {
        let mut sword = stack("minecraft:iron_sword", 1).unwrap();
        set_repair_cost(&mut sword, 63);
        let mut c = ctx(50);
        let craft = craft(&[sword.clone(), ItemStack::AIR], Some("Lame"), &mut c).unwrap();
        assert_eq!(custom_name(&craft.output).as_deref(), Some("Lame"));
        assert_eq!(c.effects.xp_levels_spent, 39);
        // Simple renommage : le coût de réparation ne double pas.
        assert_eq!(repair_cost(&craft.output), 63);
        assert!(craft.consume == vec![(0, 1)]);
        let mut poor = ctx(10);
        assert!(super::craft(&[sword, ItemStack::AIR], Some("Lame"), &mut poor).is_err());
    }

    #[test]
    fn refuses_unrelated_items_and_too_expensive() {
        let sword = stack("minecraft:iron_sword", 1).unwrap();
        let dirt = stack("minecraft:dirt", 1).unwrap();
        assert!(craft(&[sword.clone(), dirt], None, &mut ctx(30)).is_err());
        let mut costly = damaged("minecraft:iron_sword", 100);
        set_repair_cost(&mut costly, 39);
        let iron = stack("minecraft:iron_ingot", 1).unwrap();
        assert!(craft(&[costly.clone(), iron.clone()], None, &mut ctx(100)).is_err());
        let mut creative = CraftContext {
            creative: true,
            ..Default::default()
        };
        assert!(craft(&[costly, iron], None, &mut creative).is_ok());
        assert_eq!(creative.effects.xp_levels_spent, 0);
    }
}

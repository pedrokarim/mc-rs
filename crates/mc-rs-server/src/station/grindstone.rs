//! Meule : port de dragonfly `handleGrindstoneCraft` (PMMP n'en a pas). Une ou deux pièces seules ; deux pièces
//! doivent être le même objet durable, leurs durabilités s'additionnent plus 5 % du maximum et les enchantements
//! de la seconde passent sur la première. Le résultat perd ses enchantements sauf les malédictions, son
//! `RepairCost` revient à 0, et le joueur reçoit de l'expérience : la moitié (arrondie au-dessus) des coûts
//! minimaux des enchantements retirés, plus un tirage entre 0 et cette moitié.

use mc_rs_proto::packets::player::ItemStack;
use rand::Rng;

use super::item_nbt::set_repair_cost;
use super::{short_name, stack, Craft, CraftContext};
use crate::durability::{damage_of, max_durability, set_damage};
use crate::enchantments::{enchantments_of, set_enchantments, EnchantmentInstance};

pub const SLOT_INPUT: usize = 0;
pub const SLOT_ADDITIONAL: usize = 1;

/// dragonfly `experienceFromEnchantments`.
fn experience(enchants: &[EnchantmentInstance], rng: &mut impl Rng) -> u32 {
    let total: i32 = enchants
        .iter()
        .filter(|e| !e.kind.is_curse())
        .map(|e| e.kind.min_power(e.level))
        .sum();
    if total <= 0 {
        return 0;
    }
    let min = (total + 1) / 2;
    (min + rng.gen_range(0..min)) as u32
}

pub fn craft(slots: &[ItemStack], ctx: &mut CraftContext) -> Result<Craft, String> {
    let first = slots.get(SLOT_INPUT).cloned().unwrap_or(ItemStack::AIR);
    let second = slots
        .get(SLOT_ADDITIONAL)
        .cloned()
        .unwrap_or(ItemStack::AIR);
    if first.is_air() && second.is_air() {
        return Err("input items are empty".into());
    }
    if first.count > 1 || second.count > 1 {
        return Err("input items are not single items".into());
    }
    let mut result = if first.is_air() {
        second.clone()
    } else {
        first.clone()
    };
    if !first.is_air() && !second.is_air() {
        if first.id != second.id || first.meta != second.meta {
            return Err("input items must be the same type".into());
        }
        let Some(max) = max_durability(&first) else {
            return Err("input items must be durable".into());
        };
        let mut merged = enchantments_of(&first);
        for enchant in enchantments_of(&second) {
            match merged.iter_mut().find(|e| e.kind == enchant.kind) {
                Some(e) => *e = enchant,
                None => merged.push(enchant),
            }
        }
        set_enchantments(&mut result, &merged);
        let max = max as i32;
        let remaining = |item: &ItemStack| max - damage_of(item) as i32;
        let durability = (remaining(&first) + remaining(&second) + max * 5 / 100).min(max);
        set_damage(&mut result, (max - durability) as u32);
    }
    let enchants = enchantments_of(&result);
    ctx.effects.xp_orbs = experience(&enchants, &mut rand::thread_rng());
    let curses: Vec<_> = enchants.into_iter().filter(|e| e.kind.is_curse()).collect();
    set_enchantments(&mut result, &curses);
    // Livre enchanté vidé : redevient un livre (vanilla `GrindstoneMenu`, absent de dragonfly).
    if short_name(&result) == "enchanted_book" && curses.is_empty() {
        result = stack("minecraft:book", 1).ok_or("no book item")?;
    }
    set_repair_cost(&mut result, 0);
    let mut consume = Vec::new();
    if !first.is_air() {
        consume.push((SLOT_INPUT, 1));
    }
    if !second.is_air() {
        consume.push((SLOT_ADDITIONAL, 1));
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
    use crate::station::item_nbt::repair_cost;

    #[test]
    fn strips_enchantments_but_keeps_curses() {
        let mut sword = stack("minecraft:iron_sword", 1).unwrap();
        set_enchantments(
            &mut sword,
            &[
                EnchantmentInstance::new(EnchantmentKind::Sharpness, 3),
                EnchantmentInstance::new(EnchantmentKind::VanishingCurse, 1),
            ],
        );
        set_repair_cost(&mut sword, 5);
        let mut ctx = CraftContext::default();
        let craft = craft(&[sword, ItemStack::AIR], &mut ctx).unwrap();
        assert_eq!(
            enchantments_of(&craft.output),
            vec![EnchantmentInstance::new(EnchantmentKind::VanishingCurse, 1)]
        );
        assert_eq!(repair_cost(&craft.output), 0);
        // Tranchant III : coût minimal 1 + 2 × 11 = 23, moitié 12, expérience de 12 à 23.
        assert!((12..24).contains(&ctx.effects.xp_orbs));
        assert_eq!(craft.consume, vec![(0, 1)]);
    }

    #[test]
    fn two_tools_add_durability() {
        let mut a = stack("minecraft:iron_pickaxe", 1).unwrap();
        let mut b = a.clone();
        set_damage(&mut a, 200);
        set_damage(&mut b, 200);
        let craft = craft(&[a, b.clone()], &mut CraftContext::default()).unwrap();
        // Pioche en fer (251) : 51 + 51 + 12 (5 %).
        assert_eq!(damage_of(&craft.output), 251 - 114);
        let dirt = stack("minecraft:dirt", 1).unwrap();
        assert!(super::craft(&[b, dirt], &mut CraftContext::default()).is_err());
    }
}

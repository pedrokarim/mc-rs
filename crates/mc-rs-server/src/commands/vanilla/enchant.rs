//! `/enchant`, measured on BDS 1.26.70.3 (suite `commandes-enchant`).

use mc_rs_command::{ParsedCommand, SelectorEntity};
use mc_rs_proto::packets::player::ItemStack;

use super::{addr_of, name_of, names_of, targets_or_self, Env};
use crate::commands::context::CommandCx;
use crate::commands::names::{self, EnchantInfo};
use crate::enchantments::{add_enchantment, enchantments_of, EnchantmentInstance, EnchantmentKind};

const MAIN_HAND: &str = "slot.weapon.mainhand";

/// `/enchant <player> <enchantment|id> [level]`: BDS checks the enchantment, then the level, then looks for the
/// targets. Each refused target has its line, the enchanted ones share the last.
pub fn enchant(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some((name, info)) = requested(cx, parsed) else {
        return;
    };
    let level = parsed.int("level").unwrap_or(1);
    if !level_in_range(cx, info, level) {
        return;
    }
    let Some(targets) = targets_or_self(env, cx, parsed, "player") else {
        return;
    };
    let mut enchanted = Vec::new();
    for target in targets {
        let Some(held) = held_item(env, &target).filter(|item| !item.is_air()) else {
            cx.out
                .error("commands.enchant.noItem", vec![name_of(&target)]);
            continue;
        };
        let Some(item) = enchanted_item(held, name, info, level) else {
            cx.out
                .error("commands.enchant.cantEnchant", vec![name_of(&target)]);
            continue;
        };
        set_held_item(env, &target, item);
        enchanted.push(target);
    }
    if !enchanted.is_empty() {
        cx.out
            .success("commands.enchant.success", vec![names_of(&enchanted)]);
    }
    cx.out.count(enchanted.len() as u32);
}

/// The enchantment the line names. BDS keeps the low byte of a number: -1 is not found as 255, and
/// -2147483648 is protection.
fn requested(
    cx: &mut CommandCx,
    parsed: &ParsedCommand,
) -> Option<(&'static str, &'static EnchantInfo)> {
    let Some(number) = parsed.int("enchantmentId") else {
        return parsed.text("enchantmentName").and_then(names::enchant);
    };
    let id = number as u8;
    let found = names::enchant_by_id(i32::from(id));
    if found.is_none() {
        cx.out
            .error("commands.enchant.notFound", vec![id.to_string()]);
    }
    found
}

fn level_in_range(cx: &mut CommandCx, info: &EnchantInfo, level: i32) -> bool {
    let (key, bound) = if level > info.max {
        ("commands.generic.num.tooBig", info.max)
    } else if level < 1 {
        ("commands.generic.num.tooSmall", 1)
    } else {
        return true;
    };
    cx.out
        .error(key, vec![level.to_string(), bound.to_string()]);
    cx.out.error(
        "commands.enchant.invalidLevel",
        vec![format!("%{}", info.key), level.to_string()],
    );
    false
}

fn held_item(env: &Env<'_>, target: &SelectorEntity) -> Option<ItemStack> {
    match addr_of(env, target) {
        Some(addr) => env.rt.held_item(addr),
        None => env.rt.mob_slot_item(target.id, MAIN_HAND).flatten(),
    }
}

fn set_held_item(env: &mut Env<'_>, target: &SelectorEntity, item: ItemStack) {
    match addr_of(env, target) {
        Some(addr) => env.rt.set_held_item(addr, item),
        None => {
            env.rt.replace_mob_slot(target.id, MAIN_HAND, item);
        }
    }
}

/// The item with the enchantment, `None` when BDS refuses it: item of another category, enchantment in conflict
/// with one it has, or same enchantment at this level or higher (a higher level replaces it). A stack of books
/// becomes one enchanted book.
fn enchanted_item(
    item: ItemStack,
    name: &str,
    info: &EnchantInfo,
    level: i32,
) -> Option<ItemStack> {
    let identifier = crate::item_registry::item_name_by_id(item.id).unwrap_or_default();
    let category = names::enchant_category(identifier)?;
    if !info.items.iter().any(|accepted| accepted == category) {
        return None;
    }
    let refused = enchantments_of(&item).iter().any(|present| {
        let id = i32::from(present.kind.id());
        if id == info.id {
            return i32::from(present.level) >= level;
        }
        names::enchant_by_id(id).is_some_and(|(other, _)| {
            other != name && info.conflicts.iter().any(|conflict| conflict == other)
        })
    });
    if refused {
        return None;
    }
    let kind = EnchantmentKind::from_id(u8::try_from(info.id).ok()?)?;
    let mut result = item;
    if identifier == "minecraft:book" {
        result.id = crate::item_registry::network_id("minecraft:enchanted_book")?;
        result.count = 1;
    }
    add_enchantment(&mut result, EnchantmentInstance::new(kind, level as u8));
    Some(result)
}

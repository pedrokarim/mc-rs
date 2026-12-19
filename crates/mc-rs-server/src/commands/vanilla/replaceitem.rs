//! `/replaceitem`: a slot of a player, of a mob or of a container block.

use mc_rs_command::{ParsedCommand, SelectorEntity};
use mc_rs_proto::packets::player::ItemStack;

use super::give::apply_components;
use super::player::{item_identifier, item_stack};
use super::{addr_of, name_of, targets, Env};
use crate::commands::context::CommandCx;
use crate::commands::names;
use crate::inventory_manager::InvKey;

/// Case d'inventaire d'un emplacement de `/replaceitem entity` : (inventaire, case, nombre de cases).
pub fn equipment_slot(slot_type: &str, slot: i32, held: usize) -> Option<(InvKey, usize, i32)> {
    let index = usize::try_from(slot).ok();
    Some(match slot_type {
        "slot.weapon.mainhand" => (InvKey::Main, held, 1),
        "slot.weapon.offhand" => (InvKey::Offhand, 0, 1),
        "slot.armor.head" => (InvKey::Armor, 0, 1),
        "slot.armor.chest" => (InvKey::Armor, 1, 1),
        "slot.armor.legs" => (InvKey::Armor, 2, 1),
        "slot.armor.feet" => (InvKey::Armor, 3, 1),
        "slot.hotbar" => (InvKey::Main, index?, 9),
        "slot.inventory" => (InvKey::Main, index? + 9, 27),
        _ => return None,
    })
}

/// `/replaceitem entity <cible> <emplacement> <case> [destroy|keep] <item> [quantité] [données]
/// [composants]`, `/replaceitem block <position> slot.container …`.
/// `/replaceitem block <position> slot.container <case> <item> [nombre]` : une case d'un coffre,
/// d'un tonneau, d'un entonnoir… Réponses relevées sur BDS (suite `blocknames`, harnais
/// `container`) : `success`, `noContainer`, `badSlotNumber`, et `failed` avec le type d'emplacement
/// `none` quand `keep` trouve la case occupée.
fn replace_container_item(
    env: &mut Env<'_>,
    cx: &mut CommandCx,
    parsed: &ParsedCommand,
    pos: [i32; 3],
    identifier: &str,
    amount: i32,
    keep: bool,
) {
    let slot_type = parsed
        .text("slotType")
        .unwrap_or("slot.container")
        .to_string();
    let slot_id = parsed.int("slotId").unwrap_or(0);
    let Some(slots) = env.rt.container_slots(pos) else {
        cx.out.error(
            "commands.replaceitem.noContainer",
            vec![format!("Pos({},{},{})", pos[0], pos[1], pos[2])],
        );
        return;
    };
    let item_name = names::item_name(identifier);
    if slot_id < 0 || slot_id as usize >= slots.len() {
        cx.out.error(
            "commands.replaceitem.badSlotNumber",
            vec![
                slot_id.to_string(),
                "0".into(),
                (slots.len().saturating_sub(1)).to_string(),
            ],
        );
        return;
    }
    let Some(stack) = replacement_stack(identifier, amount, parsed) else {
        cx.out
            .error("commands.give.item.notFound", vec![identifier.to_string()]);
        return;
    };
    let failed = vec![
        slot_type.clone(),
        slot_id.to_string(),
        amount.to_string(),
        item_name.clone(),
    ];
    if keep && !slots[slot_id as usize].is_air() {
        let mut params = failed;
        params[0] = "none".to_string();
        cx.out.error("commands.replaceitem.failed", params);
        return;
    }
    if env
        .rt
        .set_container_slot(pos, slot_id as usize, stack)
        .is_err()
    {
        cx.out.error("commands.replaceitem.failed", failed);
        return;
    }
    cx.out.success("commands.replaceitem.success", failed);
    cx.out.count(1);
}

/// L'objet posé par `/replaceitem`, composants compris. `air` vide la case, comme chez BDS 1.26.66.1
/// (harnais `survie-combat/armure-pose`) : le registre de mc-rs connaît `minecraft:air` comme
/// objet-bloc, qui partirait sinon en objet d'identifiant -158.
fn replacement_stack(identifier: &str, amount: i32, parsed: &ParsedCommand) -> Option<ItemStack> {
    if identifier == "minecraft:air" {
        return Some(ItemStack::AIR);
    }
    let mut stack = item_stack(identifier, amount as u16, parsed.int("data").unwrap_or(0))?;
    if let Some(json) = parsed.text("components") {
        apply_components(&mut stack, json);
    }
    Some(stack)
}

/// `/replaceitem entity` sur un mob, relevé sur BDS 1.26.66.1 (harnais `equipement-des-mobs`) : tout
/// mob a les deux mains, les quatre pièces d'armure et le corps (une vache prend un casque, un zombie une
/// armure de cheval) ; le numéro de case est ignoré (`slot.armor.head 3` réussit) ; `keep` sur une case
/// occupée donne `failed`, comme pour un joueur ; `slot.hotbar` et `slot.inventory` donnent
/// `commands.generic.exception`, sauf `slot.inventory` sur l'allay, sa réserve d'une case (BDS 1.26.70.3, relevé
/// `volants_allay2`).
// shortcut: les autres emplacements (selle, coffre, `slot.equippable`) et les entités qui ne sont pas des mobs
// suivis (porte-armure, wagonnet) répondent `failed`, à relever sur BDS avant de les brancher.
/// `failed` : paramètres de `commands.replaceitem.failed` (emplacement, case, nombre, nom de l'objet).
fn replace_mob_item(
    env: &mut Env<'_>,
    cx: &mut CommandCx,
    target: &SelectorEntity,
    failed: &[String],
    keep: bool,
    stack: &ItemStack,
) -> bool {
    let slot_type = failed[0].as_str();
    if matches!(slot_type, "slot.hotbar" | "slot.inventory")
        && env.rt.mob_slot_item(target.id, slot_type).is_none()
    {
        cx.out.error("commands.generic.exception", Vec::new());
        return false;
    }
    let replaced = match env.rt.mob_slot_item(target.id, slot_type) {
        Some(current) if !(keep && current.is_some()) => {
            env.rt.replace_mob_slot(target.id, slot_type, stack.clone())
        }
        _ => false,
    };
    if !replaced {
        cx.out.error("commands.replaceitem.failed", failed.to_vec());
        return false;
    }
    cx.out.success(
        "commands.replaceitem.success.entity",
        vec![
            failed[0].clone(),
            failed[1].clone(),
            name_of(target),
            failed[2].clone(),
            failed[3].clone(),
        ],
    );
    true
}

/// A slot of a player for `/replaceitem entity`.
enum PlayerSlot {
    Inventory(InvKey, usize),
    EnderChest(usize),
    /// `slot.armor.body`: BDS 1.26.70.3 answers success for a player.
    Body,
}

/// The slot of a player that `/replaceitem entity` fills, as BDS 1.26.70.3 picks it (suite `commandes-give`): the
/// hands and the armor pieces take any slot number, the hotbar, the inventory and the ender chest refuse a number
/// out of their range with their last slot (`Err`); `None` for the slots a player does not have (saddle, chest,
/// `slot.armor`, `slot.equippable`), refused with `commands.generic.exception`.
fn player_slot(slot_type: &str, slot_id: i32, held: usize) -> Result<Option<PlayerSlot>, i32> {
    let ranged = |size: i32| {
        if (0..size).contains(&slot_id) {
            Ok(slot_id as usize)
        } else {
            Err(size - 1)
        }
    };
    Ok(Some(match slot_type {
        "slot.hotbar" => PlayerSlot::Inventory(InvKey::Main, ranged(9)?),
        "slot.inventory" => PlayerSlot::Inventory(InvKey::Main, ranged(27)? + 9),
        "slot.enderchest" => PlayerSlot::EnderChest(ranged(27)?),
        "slot.armor.body" => PlayerSlot::Body,
        other => match equipment_slot(other, 0, held) {
            Some((key, index, _)) => PlayerSlot::Inventory(key, index),
            None => return Ok(None),
        },
    }))
}

/// `/replaceitem entity` on a player; `failed`: the parameters of `commands.replaceitem.failed`.
fn replace_player_item(
    env: &mut Env<'_>,
    cx: &mut CommandCx,
    target: &SelectorEntity,
    failed: &[String; 4],
    keep: bool,
    stack: &ItemStack,
) -> bool {
    let Some(addr) = addr_of(env, target) else {
        cx.out.error("commands.replaceitem.failed", failed.to_vec());
        return false;
    };
    let slot_id = failed[1].parse().unwrap_or(0);
    let slot = match player_slot(&failed[0], slot_id, env.rt.player_held_slot(addr)) {
        Ok(Some(slot)) => slot,
        Ok(None) => {
            cx.out.error("commands.generic.exception", Vec::new());
            return false;
        }
        Err(last) => {
            let range = vec![failed[1].clone(), "0".into(), last.to_string()];
            cx.out.error("commands.replaceitem.badSlotNumber", range);
            return false;
        }
    };
    let held = match slot {
        PlayerSlot::Inventory(key, index) => env.rt.player_slot_item(addr, key, index),
        PlayerSlot::EnderChest(index) => env.rt.ender_chest_slot(addr, index, None),
        PlayerSlot::Body => None,
    };
    if keep && held.is_some_and(|item| !item.is_air()) {
        cx.out.error("commands.replaceitem.failed", failed.to_vec());
        return false;
    }
    let placed = match slot {
        // BDS 1.26.70.3 answers success but leaves the chest, the legs and the feet as they were for an item not
        // worn there (`slot.armor.chest 0 iron_helmet`, `slot.armor.feet 0 stone`); the head takes any item.
        PlayerSlot::Inventory(InvKey::Armor, index)
            if index > 0 && !stack.is_air() && crate::armor::wear_slot(stack.id) != Some(index) =>
        {
            true
        }
        PlayerSlot::Inventory(key, index) => env
            .rt
            .replace_player_slot(addr, key, index, stack.clone())
            .is_ok(),
        PlayerSlot::EnderChest(index) => env
            .rt
            .ender_chest_slot(addr, index, Some(stack.clone()))
            .is_some(),
        // shortcut: the body slot of a player keeps nothing in mc-rs (what BDS keeps there is not measured); to
        // redo when a player has a body slot.
        PlayerSlot::Body => true,
    };
    if placed {
        let [slot_type, slot_id, amount, item_name] = failed.clone();
        let params = vec![slot_type, slot_id, name_of(target), amount, item_name];
        cx.out
            .success("commands.replaceitem.success.entity", params);
    }
    placed
}

pub fn replaceitem(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let slot_type = parsed.text("slotType").unwrap_or_default().to_string();
    let slot_id = parsed.int("slotId").unwrap_or(0);
    let identifier = item_identifier(parsed.text("itemName").unwrap_or_default());
    let keep = parsed.enum_value("oldItemHandling") == Some("keep");
    if parsed.has("block") {
        let pos = super::block_position(cx, parsed, "position").unwrap_or_default();
        let amount = parsed.int("amount").unwrap_or(1).clamp(1, 64);
        replace_container_item(env, cx, parsed, pos, &identifier, amount, keep);
        return;
    }
    let Some(found) = parsed.target("target").and_then(|t| targets(env, cx, t)) else {
        return;
    };
    // BDS 1.26.70.3 refuses a count out of 1 to 64 for an entity (suite `commandes-give`).
    let amount = parsed.int("amount").unwrap_or(1);
    if !super::give::count_in_range(cx, amount, 1, 64) {
        return;
    }
    // Un item du catalogue de BDS absent du registre de mc-rs : même réponse que `/give`, jamais
    // de l'air posé en silence.
    let Some(stack) = replacement_stack(&identifier, amount, parsed) else {
        cx.out
            .error("commands.give.item.notFound", vec![identifier]);
        return;
    };
    if let Some(message) = parsed
        .text("components")
        .and_then(super::give::components_error)
    {
        cx.out.error(message, Vec::new());
        return;
    }
    // The name follows the variant the data value picked (`stone 1 1`: "Granite"), as for `/give`.
    let item_name = super::give::stack_name(&stack, &identifier);
    let failed = [
        slot_type,
        slot_id.to_string(),
        amount.to_string(),
        item_name,
    ];
    let mut done = 0;
    for target in &found {
        let replaced = if target.is_player {
            replace_player_item(env, cx, target, &failed, keep, &stack)
        } else {
            replace_mob_item(env, cx, target, &failed, keep, &stack)
        };
        done += u32::from(replaced);
    }
    cx.out.count(done);
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected values: the answers of BDS 1.26.70.3 (suite `commandes-give`, harness `replaceitem-4`).
    #[test]
    fn player_slots_follow_bds() {
        let slot = |slot_type: &str, id: i32| match player_slot(slot_type, id, 4) {
            Ok(Some(PlayerSlot::Inventory(key, index))) => Ok(Some(format!("{key:?} {index}"))),
            Ok(Some(PlayerSlot::EnderChest(index))) => Ok(Some(format!("ender {index}"))),
            Ok(Some(PlayerSlot::Body)) => Ok(Some("body".to_string())),
            Ok(None) => Ok(None),
            Err(last) => Err(last),
        };
        assert_eq!(
            slot("slot.weapon.mainhand", 24000),
            Ok(Some("Main 4".into()))
        );
        assert_eq!(slot("slot.armor.head", 5), Ok(Some("Armor 0".into())));
        assert_eq!(
            slot("slot.weapon.offhand", -3),
            Ok(Some("Offhand 0".into()))
        );
        assert_eq!(slot("slot.hotbar", 8), Ok(Some("Main 8".into())));
        assert_eq!(slot("slot.hotbar", -1), Err(8));
        assert_eq!(slot("slot.inventory", 26), Ok(Some("Main 35".into())));
        assert_eq!(slot("slot.inventory", 27), Err(26));
        assert_eq!(slot("slot.enderchest", 26), Ok(Some("ender 26".into())));
        assert_eq!(slot("slot.enderchest", 27), Err(26));
        assert_eq!(slot("slot.armor.body", 0), Ok(Some("body".into())));
        assert_eq!(slot("slot.saddle", 0), Ok(None));
        assert_eq!(slot("slot.equippable", 0), Ok(None));
    }
}

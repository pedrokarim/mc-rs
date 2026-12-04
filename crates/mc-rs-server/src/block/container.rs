//! Inventaires des blocs conteneurs, gardés dans leur block entity (`BlockEntity::items`) : lecture par un
//! comparateur, ajout et retrait d'items par un entonnoir, un distributeur ou un dropper.

use mc_rs_proto::packets::player::ItemStack;

use super::state;
use super::world::BlockWorld;
use crate::block_entities::{BlockEntity, BlockEntityKind};

/// Sorte de block entity d'un bloc conteneur, `None` si le bloc n'a pas d'inventaire.
pub fn kind_of(id: u32) -> Option<BlockEntityKind> {
    Some(match state::short_name(id) {
        "chest" => BlockEntityKind::Chest,
        "trapped_chest" => BlockEntityKind::TrappedChest,
        "barrel" => BlockEntityKind::Barrel,
        "hopper" => BlockEntityKind::Hopper,
        "dispenser" => BlockEntityKind::Dispenser,
        "dropper" => BlockEntityKind::Dropper,
        "furnace" | "lit_furnace" => BlockEntityKind::Furnace,
        "blast_furnace" | "lit_blast_furnace" => BlockEntityKind::BlastFurnace,
        "smoker" | "lit_smoker" => BlockEntityKind::Smoker,
        "brewing_stand" => BlockEntityKind::BrewingStand,
        s if s.ends_with("shulker_box") => BlockEntityKind::ShulkerBox,
        _ => return None,
    })
}

/// Nombre de cases d'un conteneur.
pub fn size(kind: BlockEntityKind) -> usize {
    match kind {
        BlockEntityKind::ShulkerBox | BlockEntityKind::Barrel | BlockEntityKind::TrappedChest => 27,
        other => other.inventory_size().unwrap_or(0),
    }
}

/// Nom d'un item (pour sa taille de pile), `None` pour l'air ou un identifiant inconnu.
pub fn item_name(item: &ItemStack) -> Option<&'static str> {
    if item.is_air() {
        return None;
    }
    crate::item_registry::item_name_by_id(item.id)
}

/// Taille de pile d'un item.
pub fn max_stack(item: &ItemStack) -> u16 {
    item_name(item).map_or(64, crate::stack_sizes::max_stack_size)
}

/// Inventaire du conteneur en `pos`, créé vide s'il manque (bloc posé par commande, monde ancien).
pub fn inventory_mut<'w>(w: &'w mut BlockWorld, pos: [i32; 3]) -> Option<&'w mut Vec<ItemStack>> {
    let kind = kind_of(w.get(pos))?;
    let slots = size(kind);
    let fresh = !w.block_entity(pos).is_some_and(|be| be.kind == kind);
    if fresh {
        w.set_block_entity(BlockEntity::new(kind, pos));
    }
    let be = w.block_entity_mut(pos)?;
    if be.items.len() < slots {
        be.items.resize(slots, ItemStack::AIR);
    }
    Some(&mut be.items)
}

/// Inventaire du conteneur en `pos`, s'il en a un.
pub fn inventory<'w>(w: &'w BlockWorld, pos: [i32; 3]) -> Option<&'w [ItemStack]> {
    let kind = kind_of(w.get(pos))?;
    w.block_entity(pos)
        .filter(|be| be.kind == kind)
        .map(|be| be.items.as_slice())
}

/// Vanilla `AbstractContainerMenu::getRedstoneSignalFromContainer` : remplissage moyen des cases ramené à 14,
/// plus 1 dès qu'un item est présent.
// shortcut: un coffre double est lu moitié par moitié (mc-rs n'apparie pas encore les coffres), à reprendre avec l'appariement `pairx`/`pairz`
pub fn comparator_level(w: &BlockWorld, pos: [i32; 3], id: u32) -> Option<u8> {
    let kind = kind_of(id)?;
    let slots = inventory(w, pos).unwrap_or(&[]);
    let count = size(kind);
    if count == 0 {
        return Some(0);
    }
    let mut fill = 0.0f32;
    let mut any = false;
    for item in slots {
        if item.is_air() || item.count == 0 {
            continue;
        }
        fill += item.count as f32 / max_stack(item) as f32;
        any = true;
    }
    let fill = fill / count as f32;
    Some((fill * 14.0).floor() as u8 + u8::from(any))
}

/// Ajoute `item` (une pile) dans l'inventaire `slots`, en complétant d'abord les piles du même item puis dans
/// la première case vide ; `allowed` borne les cases visées. Rend le reste qui n'a pas trouvé de place.
pub fn insert(
    slots: &mut [ItemStack],
    allowed: impl Iterator<Item = usize> + Clone,
    mut item: ItemStack,
) -> ItemStack {
    let max = max_stack(&item);
    for i in allowed.clone() {
        if item.count == 0 {
            break;
        }
        let slot = &mut slots[i];
        if !slot.is_air() && same_item(slot, &item) && slot.count < max {
            let moved = (max - slot.count).min(item.count);
            slot.count += moved;
            item.count -= moved;
        }
    }
    for i in allowed {
        if item.count == 0 {
            break;
        }
        if slots[i].is_air() {
            slots[i] = item.clone();
            item.count = 0;
        }
    }
    if item.count == 0 {
        ItemStack::AIR
    } else {
        item
    }
}

/// Même item, même méta, mêmes données (empilables entre eux).
pub fn same_item(a: &ItemStack, b: &ItemStack) -> bool {
    a.id == b.id
        && a.meta == b.meta
        && a.block_runtime_id == b.block_runtime_id
        && a.extra_data == b.extra_data
}

/// Peut-on ajouter au moins un exemplaire de `item` dans les cases `allowed` ?
pub fn can_insert(
    slots: &[ItemStack],
    allowed: impl Iterator<Item = usize>,
    item: &ItemStack,
) -> bool {
    let max = max_stack(item);
    allowed.into_iter().any(|i| {
        let slot = &slots[i];
        slot.is_air() || (same_item(slot, item) && slot.count < max)
    })
}

/// Cases dans lesquelles un entonnoir peut verser depuis la face `from` (vanilla `WorldlyContainer`) : le
/// fourneau reçoit le combustible par les côtés et l'ingrédient par le dessus, l'alambic les fioles par les
/// côtés et l'ingrédient par le dessus.
pub fn insert_slots(kind: BlockEntityKind, from_above: bool) -> std::ops::Range<usize> {
    match kind {
        BlockEntityKind::Furnace | BlockEntityKind::BlastFurnace | BlockEntityKind::Smoker => {
            if from_above {
                0..1
            } else {
                1..2
            }
        }
        BlockEntityKind::BrewingStand => {
            if from_above {
                0..1
            } else {
                1..4
            }
        }
        other => 0..size(other),
    }
}

/// Cases qu'un entonnoir peut vider par-dessous (le fourneau ne rend que la sortie).
pub fn extract_slots(kind: BlockEntityKind) -> std::ops::Range<usize> {
    match kind {
        BlockEntityKind::Furnace | BlockEntityKind::BlastFurnace | BlockEntityKind::Smoker => 2..3,
        BlockEntityKind::BrewingStand => 1..4,
        other => 0..size(other),
    }
}

/// Items d'un conteneur cassé, à lâcher (vanilla `Containers::dropContents`).
pub fn take_all(w: &mut BlockWorld, pos: [i32; 3]) -> Vec<ItemStack> {
    let Some(be) = w.block_entity_mut(pos) else {
        return Vec::new();
    };
    std::mem::take(&mut be.items)
        .into_iter()
        .filter(|item| !item.is_air() && item.count > 0)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(id: i32, count: u16) -> ItemStack {
        ItemStack {
            id,
            count,
            meta: 0,
            block_runtime_id: 0,
            extra_data: Vec::new(),
        }
    }

    #[test]
    fn insert_fills_matching_stacks_first() {
        let cobble = crate::item_registry::network_id("minecraft:cobblestone").unwrap();
        let mut slots = vec![ItemStack::AIR, stack(cobble, 60), ItemStack::AIR];
        let rest = insert(&mut slots, 0..3, stack(cobble, 10));
        assert!(rest.is_air());
        assert_eq!(slots[1].count, 64);
        assert_eq!(slots[0].count, 6);
    }
}

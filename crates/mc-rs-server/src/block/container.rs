//! Inventaires des blocs conteneurs, gardés dans leur block entity (`BlockEntity::items`, sauvegardé avec le
//! chunk) : fenêtre ouverte par un joueur, lecture par un comparateur, ajout et retrait d'items par un entonnoir,
//! un distributeur ou un dropper, items lâchés quand le bloc casse.

use mc_rs_proto::packets::player::ItemStack;

use super::state;
use super::world::BlockWorld;
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::chunk_cache::ChunkCache;

/// Sorte de block entity d'un bloc conteneur, `None` si le bloc n'a pas d'inventaire.
pub fn kind_of(id: u32) -> Option<BlockEntityKind> {
    Some(match state::short_name(id) {
        "chest" => BlockEntityKind::Chest,
        "trapped_chest" => BlockEntityKind::TrappedChest,
        // Coffre en cuivre, ciré ou oxydé : block entity `Chest` chez BDS 1.26.70.3 (harnais `coffre-en-cuivre`).
        // shortcut: coffre en cuivre toujours simple (pas d'appariement en coffre double) et sans oxydation ni golem
        // de cuivre, à reprendre avec un harnais qui en pose deux côte à côte
        s if s.ends_with("copper_chest") => BlockEntityKind::Chest,
        "barrel" => BlockEntityKind::Barrel,
        "hopper" => BlockEntityKind::Hopper,
        "dispenser" => BlockEntityKind::Dispenser,
        "dropper" => BlockEntityKind::Dropper,
        "furnace" | "lit_furnace" => BlockEntityKind::Furnace,
        "blast_furnace" | "lit_blast_furnace" => BlockEntityKind::BlastFurnace,
        "smoker" | "lit_smoker" => BlockEntityKind::Smoker,
        "brewing_stand" => BlockEntityKind::BrewingStand,
        "crafter" => BlockEntityKind::Crafter,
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
    be.unpack_loot();
    Some(&mut be.items)
}

/// Inventaire du conteneur en `pos`, s'il en a un.
///
/// shortcut: lu sans tirer le butin en attente (un comparateur voit vide un coffre de structure jamais ouvert) ;
/// à reprendre si un relevé de BDS montre qu'il le tire à la lecture.
pub fn inventory<'w>(w: &'w BlockWorld, pos: [i32; 3]) -> Option<&'w [ItemStack]> {
    let kind = kind_of(w.get(pos))?;
    w.block_entity(pos)
        .filter(|be| be.kind == kind)
        .map(|be| be.items.as_slice())
}

/// Vanilla `AbstractContainerMenu::getRedstoneSignalFromContainer` : remplissage moyen des cases ramené à 14,
/// plus 1 dès qu'un item est présent. Un coffre double est lu en entier (54 cases), le crafteur compte ses cases
/// pleines ou désactivées (`CrafterBlockEntity::getRedstoneSignal`).
pub fn comparator_level(w: &BlockWorld, pos: [i32; 3], id: u32) -> Option<u8> {
    let kind = kind_of(id)?;
    if kind == BlockEntityKind::Crafter {
        return Some(crate::station::crafter::comparator_level(w, pos));
    }
    let parts = crate::station::chest::parts(w, pos);
    let mut slots = Vec::new();
    for part in &parts {
        let mut inv = inventory(w, *part).unwrap_or(&[]).to_vec();
        inv.resize(size(kind), ItemStack::AIR);
        slots.extend(inv);
    }
    let count = size(kind) * parts.len();
    if count == 0 {
        return Some(0);
    }
    let mut fill = 0.0f32;
    let mut any = false;
    for item in &slots {
        if item.is_air() || item.count == 0 {
            continue;
        }
        fill += item.count as f32 / max_stack(item) as f32;
        any = true;
    }
    let fill = fill / count as f32;
    Some((fill * 14.0).floor() as u8 + u8::from(any))
}

/// Ajoute `item` (une pile) dans l'inventaire `slots`, case par case dans l'ordre de `allowed` : une case vide
/// le reçoit, une case du même item se complète (vanilla `HopperBlockEntity::addItem`, Allay
/// `insertIntoContainer`). Rend le reste qui n'a pas trouvé de place.
pub fn insert(
    slots: &mut [ItemStack],
    allowed: impl Iterator<Item = usize>,
    mut item: ItemStack,
) -> ItemStack {
    let max = max_stack(&item);
    for i in allowed {
        if item.count == 0 {
            break;
        }
        let slot = &mut slots[i];
        if slot.is_air() || slot.count == 0 {
            let moved = item.count.min(max);
            *slot = ItemStack {
                count: moved,
                ..item.clone()
            };
            item.count -= moved;
        } else if same_item(slot, &item) && slot.count < max {
            let moved = (max - slot.count).min(item.count);
            slot.count += moved;
            item.count -= moved;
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

/// Verse une pièce dans le conteneur en `target` par un entonnoir, un dropper ou un crafteur (`from_above` : par
/// le dessus). `false` s'il n'y a pas de place. Les cases suivent `insert_slots`, le crafteur ses propres règles et
/// une boîte de Shulker refuse une autre boîte.
pub fn give(w: &mut BlockWorld, target: [i32; 3], from_above: bool, item: ItemStack) -> bool {
    let Some(kind) = kind_of(w.get(target)) else {
        return false;
    };
    match kind {
        BlockEntityKind::Crafter => return crate::station::crafter::give(w, target, item),
        BlockEntityKind::ShulkerBox if !crate::station::shulker::accepts(&item) => return false,
        _ => {}
    }
    let allowed = insert_slots(kind, from_above);
    let Some(slots) = inventory_mut(w, target) else {
        return false;
    };
    if !can_insert(slots, allowed.clone(), &item) {
        return false;
    }
    insert(slots, allowed, item);
    true
}

/// Items d'un conteneur cassé, à lâcher (vanilla `Containers::dropContents`).
pub fn take_all(w: &mut BlockWorld, pos: [i32; 3]) -> Vec<ItemStack> {
    let Some(be) = w.block_entity_mut(pos) else {
        return Vec::new();
    };
    be.unpack_loot();
    std::mem::take(&mut be.items)
        .into_iter()
        .filter(|item| !item.is_air() && item.count > 0)
        .collect()
}

/// Un joueur a changé une case du conteneur en `pos` (fenêtre ouverte).
pub fn set_slot(cache: &mut ChunkCache, pos: [i32; 3], slot: usize, item: ItemStack) {
    let mut w = BlockWorld::new(cache);
    if let Some(slots) = inventory_mut(&mut w, pos) {
        if let Some(target) = slots.get_mut(slot) {
            *target = item;
        }
    }
    w.update_around(pos);
}

/// Une position a changé d'état : un conteneur qui apparaît reçoit son block entity (pose par commande ou par
/// un piston), un conteneur qui disparaît sans casser perd le sien (pose d'un autre bloc par commande).
pub fn on_state_change(w: &mut BlockWorld, pos: [i32; 3], old: u32) {
    let new = w.get(pos);
    // Fourneau allumé ou éteint : même block entity.
    if kind_of(old) == kind_of(new) {
        return;
    }
    if let Some(kind) = kind_of(old) {
        if w.block_entity(pos).is_some_and(|be| be.kind == kind) {
            w.remove_block_entity(pos);
        }
    }
    if kind_of(new).is_some() {
        inventory_mut(w, pos);
    }
}

/// `/replaceitem block` : remplace la case `slot` du conteneur en `pos`. Erreur si le bloc n'est pas un conteneur ou
/// si la case n'existe pas.
pub fn replace_slot(
    cache: &mut ChunkCache,
    pos: [i32; 3],
    slot: usize,
    item: ItemStack,
) -> Result<(), String> {
    let mut w = BlockWorld::new(cache);
    let slots = inventory_mut(&mut w, pos).ok_or("pas de conteneur à cette position")?;
    let target = slots.get_mut(slot).ok_or("case hors du conteneur")?;
    *target = item;
    w.update_around(pos);
    Ok(())
}

/// Joueurs qui regardent le conteneur en `pos` (puissance du coffre piégé).
pub fn viewers(w: &mut BlockWorld, pos: [i32; 3]) -> u32 {
    w.redstone().viewers.get(&pos).copied().unwrap_or(0)
}

/// Un joueur de plus (`delta` 1) ou de moins (-1) regarde le bloc en `pos` (conteneur ou coffre de l'Ender) ;
/// rend le nombre d'avant (animation au premier et au dernier, PMMP `AnimatedBlockInventoryTrait`).
pub fn change_viewers(w: &mut BlockWorld, pos: [i32; 3], delta: i32) -> u32 {
    let viewers = &mut w.redstone().viewers;
    let before = viewers.get(&pos).copied().unwrap_or(0);
    let count = before as i32 + delta;
    if count > 0 {
        viewers.insert(pos, count as u32);
    } else {
        viewers.remove(&pos);
    }
    if state::short_name(w.get(pos)) == "trapped_chest" {
        crate::block::redstone::notify_source(w, pos);
    }
    before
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
    fn insert_goes_slot_by_slot() {
        let cobble = crate::item_registry::network_id("minecraft:cobblestone").unwrap();
        let mut slots = vec![stack(cobble, 60), ItemStack::AIR, stack(cobble, 1)];
        let rest = insert(&mut slots, 0..3, stack(cobble, 10));
        assert!(rest.is_air());
        assert_eq!(slots[0].count, 64);
        assert_eq!(slots[1].count, 6);
        assert_eq!(slots[2].count, 1);
    }
}

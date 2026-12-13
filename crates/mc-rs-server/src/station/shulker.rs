//! Boîtes de Shulker : port de PMMP `block\ShulkerBox` et `tile\ShulkerBox`. Le contenu reste dans la boîte cassée
//! (`onBlockDestroyedHook` vide) : l'objet lâché reçoit la NBT nettoyée de la block entity (liste `Items`, nom), et
//! la boîte posée la reprend (`copyDataFromItem`, lue à la racine de la NBT de l'objet). La face ouverte est la face
//! cliquée à la pose, gardée par la block entity (`facing`, Byte). Une boîte ne contient pas d'autre boîte
//! (`ShulkerBoxInventory::canAddItem`).

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::player::ItemStack;

use super::{item_name, nbt_int, BlockData};
use crate::block::facing::Facing;
use crate::block::state;
use crate::block::world::BlockWorld;
use crate::block_entities::{item_compound, item_from_compound, BlockEntity, BlockEntityKind};
use crate::item_extra_data::{edit_nbt, nbt_of};

pub fn is_shulker_box(name: &str) -> bool {
    name.strip_prefix("minecraft:")
        .unwrap_or(name)
        .ends_with("shulker_box")
}

/// PMMP `ShulkerBoxInventory::canAddItem`.
pub fn accepts(item: &ItemStack) -> bool {
    !item_name(item).is_some_and(is_shulker_box)
}

/// Objets lâchés par une boîte cassée : la boîte emporte son contenu et son nom (PMMP
/// `ShulkerBox::getDropsForCompatibleTool`, `addDataFromTile`).
pub fn fill_drops(be: Option<&BlockEntity>, block: u32, drops: &mut [ItemStack]) {
    let Some(be) = be.filter(|be| be.kind == BlockEntityKind::ShulkerBox) else {
        return;
    };
    if !is_shulker_box(state::name(block)) {
        return;
    }
    let items: Vec<NbtTag> = be
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| !item.is_air())
        .filter_map(|(slot, item)| item_compound(item, slot as u8))
        .map(|mut tag| {
            // BDS écrit `WasPickedUp` dans chaque objet de la liste (harnais `casse-conteneurs/boite-de-shulker`).
            tag.insert("WasPickedUp".into(), NbtTag::Byte(0));
            NbtTag::Compound(tag)
        })
        .collect();
    for drop in drops
        .iter_mut()
        .filter(|d| item_name(d).is_some_and(is_shulker_box))
    {
        // Boîte vide : objet sans NBT, empilable avec une boîte neuve.
        if !items.is_empty() {
            let items = items.clone();
            edit_nbt(drop, |nbt| {
                nbt.insert("Items".into(), NbtTag::List(items));
            });
        }
        if let Some(name) = &be.custom_name {
            super::item_nbt::set_custom_name(drop, name);
        }
    }
}

/// Boîte posée depuis un objet : face ouverte, contenu et nom (PMMP `ShulkerBox::place`, `copyDataFromItem`).
pub fn copy_from_item(w: &mut BlockWorld, pos: [i32; 3], item: &ItemStack, face: Facing) {
    if !is_shulker_box(state::name(w.get(pos))) {
        return;
    }
    let mut be = BlockEntity::new(BlockEntityKind::ShulkerBox, pos);
    be.data.facing = face.index();
    if let Some(nbt) = nbt_of(item) {
        if let Some(NbtTag::List(items)) = nbt.get("Items") {
            for tag in items {
                if let NbtTag::Compound(c) = tag {
                    if let Some((slot, stack)) = item_from_compound(c) {
                        if slot < be.items.len() {
                            be.items[slot] = stack;
                        }
                    }
                }
            }
        }
    }
    be.custom_name = super::item_nbt::custom_name(item);
    w.set_block_entity(be);
    w.send_block_entity(pos);
}

/// Face ouverte de la boîte en `pos` (vers le haut par défaut).
pub fn facing(w: &BlockWorld, pos: [i32; 3]) -> Facing {
    w.block_entity(pos)
        .and_then(|be| Facing::from_index(i32::from(be.data.facing)))
        .unwrap_or(Facing::Up)
}

/// `facing` (PMMP `tile\ShulkerBox::writeSaveData`, Byte).
pub fn write_nbt(data: &BlockData, c: &mut NbtCompound) {
    c.insert("facing".into(), NbtTag::Byte(data.facing as i8));
}

pub fn read_nbt(data: &mut BlockData, c: &NbtCompound) {
    data.facing = nbt_int(c, "facing").map_or(Facing::Up.index(), |f| f.clamp(0, 5) as u8);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{flat_cache, ground};
    use crate::station::stack;

    #[test]
    fn contents_travel_with_the_item() {
        let mut cache = flat_cache("shulker");
        let y = ground(&mut cache);
        let pos = [0, y, 0];
        let id = state::default_state("minecraft:red_shulker_box").unwrap();
        let mut w = BlockWorld::new(&mut cache);
        w.set(pos, id);
        let mut be = BlockEntity::new(BlockEntityKind::ShulkerBox, pos);
        be.items[4] = stack("minecraft:diamond", 7).unwrap();
        be.custom_name = Some("Butin".into());
        let mut drops = vec![stack("minecraft:red_shulker_box", 1).unwrap()];
        fill_drops(Some(&be), id, &mut drops);

        let other = [3, y, 0];
        w.set(other, id);
        copy_from_item(&mut w, other, &drops[0], Facing::North);
        let placed = w.block_entity(other).unwrap();
        assert_eq!(item_name(&placed.items[4]), Some("minecraft:diamond"));
        assert_eq!(placed.items[4].count, 7);
        assert_eq!(placed.custom_name.as_deref(), Some("Butin"));
        assert_eq!(facing(&w, other), Facing::North);
        assert!(!accepts(&drops[0]));
    }

    /// Une boîte posée par `/setblock` n'a pas de NBT : elle s'ouvre vers le haut, même posée sur un bloc plein.
    #[test]
    fn box_without_nbt_opens_upward() {
        let mut cache = flat_cache("shulker_setblock");
        let y = ground(&mut cache);
        let pos = [0, y, 0];
        let mut w = BlockWorld::new(&mut cache);
        w.set(
            pos,
            state::default_state("minecraft:red_shulker_box").unwrap(),
        );
        crate::block::container::inventory_mut(&mut w, pos).unwrap();
        assert_eq!(facing(&w, pos), Facing::Up);
        assert!(crate::station::chest::can_open(&w, pos));
    }
}

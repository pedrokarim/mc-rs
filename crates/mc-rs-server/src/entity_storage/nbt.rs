//! Lecture et écriture des champs NBT communs aux acteurs, aux noms de BDS 1.26.66.1.

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::player::ItemStack;

use crate::world::block_registry::BLOCKS;

pub fn byte(c: &NbtCompound, name: &str) -> Option<i8> {
    match c.get(name)? {
        NbtTag::Byte(v) => Some(*v),
        _ => None,
    }
}

pub fn flag(c: &NbtCompound, name: &str) -> bool {
    byte(c, name).is_some_and(|v| v != 0)
}

pub fn short(c: &NbtCompound, name: &str) -> Option<i16> {
    match c.get(name)? {
        NbtTag::Short(v) => Some(*v),
        _ => None,
    }
}

pub fn int(c: &NbtCompound, name: &str) -> Option<i32> {
    match c.get(name)? {
        NbtTag::Int(v) => Some(*v),
        _ => None,
    }
}

pub fn long(c: &NbtCompound, name: &str) -> Option<i64> {
    match c.get(name)? {
        NbtTag::Long(v) => Some(*v),
        _ => None,
    }
}

pub fn float(c: &NbtCompound, name: &str) -> Option<f32> {
    match c.get(name)? {
        NbtTag::Float(v) => Some(*v),
        _ => None,
    }
}

pub fn string<'a>(c: &'a NbtCompound, name: &str) -> Option<&'a str> {
    match c.get(name)? {
        NbtTag::String(v) => Some(v),
        _ => None,
    }
}

pub fn list<'a>(c: &'a NbtCompound, name: &str) -> &'a [NbtTag] {
    match c.get(name) {
        Some(NbtTag::List(v)) => v,
        _ => &[],
    }
}

pub fn compound<'a>(c: &'a NbtCompound, name: &str) -> Option<&'a NbtCompound> {
    match c.get(name)? {
        NbtTag::Compound(v) => Some(v),
        _ => None,
    }
}

/// Liste de flottants (`Pos`, `Motion`, `Rotation`) ; `None` si elle n'a pas `N` éléments.
pub fn floats<const N: usize>(c: &NbtCompound, name: &str) -> Option<[f32; N]> {
    let values: Vec<f32> = list(c, name)
        .iter()
        .filter_map(|t| match t {
            NbtTag::Float(v) => Some(*v),
            _ => None,
        })
        .collect();
    values.try_into().ok()
}

pub fn float_list(values: &[f32]) -> NbtTag {
    NbtTag::List(values.iter().map(|v| NbtTag::Float(*v)).collect())
}

pub fn put(c: &mut NbtCompound, name: &str, tag: NbtTag) {
    c.insert(name.to_string(), tag);
}

/// Champs que BDS écrit pour tout acteur : `identifier`, `UniqueID`, `Pos`, `Rotation` (nulle), `Tags` et
/// `OwnerNew` (−1).
pub fn actor(identifier: &str, unique: i64, pos: [f32; 3]) -> NbtCompound {
    let mut c = NbtCompound::new();
    put(&mut c, "identifier", NbtTag::String(identifier.to_string()));
    put(&mut c, "UniqueID", NbtTag::Long(unique));
    put(&mut c, "Pos", float_list(&pos));
    put(&mut c, "Rotation", float_list(&[0.0, 0.0]));
    put(&mut c, "Tags", NbtTag::List(Vec::new()));
    put(&mut c, "OwnerNew", NbtTag::Long(-1));
    c
}

/// Mouvement, sol et définitions d'une entité qui n'est pas un mob (orbe, flèche, TNT, bloc qui tombe), comme
/// BDS les écrit.
pub fn motion(c: &mut NbtCompound, motion: [f32; 3], on_ground: bool, definitions: &[&str]) {
    put(c, "Motion", float_list(&motion));
    put(c, "OnGround", NbtTag::Byte(i8::from(on_ground)));
    put(c, "Sitting", NbtTag::Byte(0));
    put(
        c,
        "definitions",
        NbtTag::List(
            definitions
                .iter()
                .map(|d| NbtTag::String(d.to_string()))
                .collect(),
        ),
    );
}

/// Objet au format de BDS : `Count`, `Damage`, `Name`, `WasPickedUp`, `tag` pour les données en plus et
/// `Block` (nom, états, version) pour un bloc. `None` pour une case vide, que BDS écrit `{}` dans `Armor`,
/// `Mainhand` et `Offhand`.
pub fn item(item: &ItemStack) -> Option<NbtCompound> {
    if item.is_air() {
        return None;
    }
    let mut c = crate::block_entities::item_compound(item, 0)?;
    c.remove("Slot");
    put(&mut c, "WasPickedUp", NbtTag::Byte(0));
    if let Some(rid) = crate::inventory::item_to_block(item.id) {
        let mut block = NbtCompound::new();
        let name = BLOCKS
            .name_for(rid)
            .or_else(|| crate::item_registry::item_name_by_id(item.id))
            .unwrap_or_default();
        put(&mut block, "name", NbtTag::String(name.to_string()));
        put(
            &mut block,
            "states",
            NbtTag::Compound(crate::world::block_state_lookup::states_nbt(rid)),
        );
        put(
            &mut block,
            "version",
            NbtTag::Int(crate::world::block_state_lookup::block_version()),
        );
        put(&mut c, "Block", NbtTag::Compound(block));
    }
    Some(c)
}

/// Case d'un emplacement d'équipement : l'objet, ou `{}`.
pub fn slot(stack: Option<&ItemStack>) -> NbtTag {
    NbtTag::Compound(stack.and_then(item).unwrap_or_default())
}

/// Case numérotée d'un coffre (`ChestItems`) ; une case vide s'écrit comme chez BDS (`Count` 0, `Name` vide).
pub fn chest_slot(index: usize, stack: &ItemStack) -> NbtTag {
    let mut c = item(stack).unwrap_or_else(|| {
        let mut empty = NbtCompound::new();
        put(&mut empty, "Count", NbtTag::Byte(0));
        put(&mut empty, "Damage", NbtTag::Short(0));
        put(&mut empty, "Name", NbtTag::String(String::new()));
        put(&mut empty, "WasPickedUp", NbtTag::Byte(0));
        empty
    });
    put(&mut c, "Slot", NbtTag::Byte(index as i8));
    NbtTag::Compound(c)
}

/// Objet lu dans un compound ; `None` pour une case vide ou un nom inconnu. Un bloc reprend son état
/// d'exécution, comme un objet donné au joueur.
pub fn read_item(c: &NbtCompound) -> Option<ItemStack> {
    let (_, mut stack) = crate::block_entities::item_from_compound(c)?;
    if stack.is_air() {
        return None;
    }
    if let Some(rid) = crate::inventory::item_to_block(stack.id) {
        stack.block_runtime_id = rid as i32;
    }
    Some(stack)
}

/// Objet d'une case de liste (`Armor`, `Mainhand`…).
pub fn read_slot(tag: Option<&NbtTag>) -> Option<ItemStack> {
    match tag? {
        NbtTag::Compound(c) => read_item(c),
        _ => None,
    }
}

/// Cases d'un `ChestItems`, rangées par `Slot`, sur `size` cases.
pub fn read_chest(c: &NbtCompound, size: usize, offset: usize) -> Vec<ItemStack> {
    let mut items = vec![ItemStack::AIR; size];
    for tag in list(c, "ChestItems") {
        let NbtTag::Compound(entry) = tag else {
            continue;
        };
        let Some(index) = byte(entry, "Slot").and_then(|s| (s as usize).checked_sub(offset)) else {
            continue;
        };
        if let (Some(cell), Some(stack)) = (items.get_mut(index), read_item(entry)) {
            *cell = stack;
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_items_carry_their_block_like_bds() {
        let wool = crate::item_registry::network_id("minecraft:red_wool").unwrap();
        let rid = crate::inventory::item_to_block(wool).unwrap();
        let stack = ItemStack::new(wool, 1, rid as i32);
        let c = item(&stack).unwrap();
        assert_eq!(string(&c, "Name"), Some("minecraft:red_wool"));
        assert_eq!(byte(&c, "Count"), Some(1));
        let block = compound(&c, "Block").unwrap();
        assert_eq!(string(block, "name"), Some("minecraft:red_wool"));
        let back = read_item(&c).unwrap();
        assert_eq!(
            (back.id, back.count, back.block_runtime_id),
            (wool, 1, rid as i32)
        );
        assert!(item(&ItemStack::AIR).is_none());
    }
}

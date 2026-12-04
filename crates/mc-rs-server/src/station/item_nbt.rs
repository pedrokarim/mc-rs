//! Champs de la NBT d'un objet touchés par les postes : nom personnalisé (`display.Name`, PMMP
//! `Item::TAG_DISPLAY_NAME`) et coût de réparation à l'enclume (`RepairCost`, dragonfly `nbtconv` et
//! `Stack::AnvilCost`).

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::player::ItemStack;

use crate::item_extra_data::{edit_nbt, nbt_of};

/// Nom donné à l'objet (enclume), `None` s'il n'en a pas.
pub fn custom_name(item: &ItemStack) -> Option<String> {
    let nbt = nbt_of(item)?;
    match nbt.get("display")? {
        NbtTag::Compound(display) => match display.get("Name")? {
            NbtTag::String(name) if !name.is_empty() => Some(name.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// Donne un nom à l'objet ; un nom vide le retire (PMMP `Item::setCustomName` / `clearCustomName`).
pub fn set_custom_name(item: &mut ItemStack, name: &str) {
    edit_nbt(item, |nbt| {
        let mut display = match nbt.remove("display") {
            Some(NbtTag::Compound(c)) => c,
            _ => NbtCompound::new(),
        };
        if name.is_empty() {
            display.remove("Name");
        } else {
            display.insert("Name".into(), NbtTag::String(name.to_string()));
        }
        if !display.is_empty() {
            nbt.insert("display".into(), NbtTag::Compound(display));
        }
    });
}

/// Coût de réparation accumulé (`RepairCost`), 0 par défaut.
pub fn repair_cost(item: &ItemStack) -> u32 {
    crate::item_extra_data::nbt_int(item, "RepairCost").map_or(0, |v| v.max(0) as u32)
}

/// Fixe le coût de réparation ; 0 retire la clé.
pub fn set_repair_cost(item: &mut ItemStack, cost: u32) {
    edit_nbt(item, |nbt| {
        if cost == 0 {
            nbt.remove("RepairCost");
        } else {
            nbt.insert("RepairCost".into(), NbtTag::Int(cost as i32));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_and_cost_round_trip() {
        let mut item = ItemStack::new(1, 1, 0);
        assert_eq!(custom_name(&item), None);
        set_custom_name(&mut item, "Épée");
        set_repair_cost(&mut item, 3);
        assert_eq!(custom_name(&item).as_deref(), Some("Épée"));
        assert_eq!(repair_cost(&item), 3);
        set_custom_name(&mut item, "");
        assert_eq!(custom_name(&item), None);
        assert_eq!(repair_cost(&item), 3);
    }
}

//! Lecture de l'inventaire d'un joueur pour les commandes : `hasitem` des sélecteurs, `/clear`.
//!
//! Emplacements (`location`) au sens de Bedrock : `slot.hotbar` (0 à 8), `slot.inventory` (0 à 26, soit
//! les cases 9 à 35), `slot.armor.head|chest|legs|feet`, `slot.weapon.mainhand`,
//! `slot.weapon.offhand`. Sans emplacement, tout l'inventaire est compté (cases, armure, main
//! secondaire).

use mc_rs_command::HasItemFilter;
use mc_rs_proto::packets::player::ItemStack;

use crate::inventory::PlayerInventory;

/// Identifiant réseau d'un nom d'item (`diamond`, `minecraft:diamond`).
pub fn item_network_id(name: &str) -> Option<i32> {
    let lower = name.to_ascii_lowercase();
    let full = if lower.contains(':') {
        lower
    } else {
        format!("minecraft:{lower}")
    };
    crate::item_registry::network_id(&full)
}

fn matches(stack: &ItemStack, id: i32, data: Option<i32>) -> bool {
    stack.id == id && stack.count > 0 && data.is_none_or(|d| d < 0 || stack.meta as i32 == d)
}

/// Cases visées par un emplacement : (case, objet).
fn slots<'a>(
    inventory: &'a PlayerInventory,
    location: Option<&str>,
) -> Option<Vec<(i32, &'a ItemStack)>> {
    let list = match location {
        None => {
            let mut all: Vec<(i32, &ItemStack)> = inventory
                .slots
                .iter()
                .enumerate()
                .map(|(i, s)| (i as i32, &s.item))
                .collect();
            all.extend(
                inventory
                    .armor
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (i as i32, &s.item)),
            );
            all.push((0, &inventory.offhand.item));
            all
        }
        Some("slot.hotbar") => inventory
            .slots
            .iter()
            .take(9)
            .enumerate()
            .map(|(i, s)| (i as i32, &s.item))
            .collect(),
        Some("slot.inventory") => inventory
            .slots
            .iter()
            .skip(9)
            .enumerate()
            .map(|(i, s)| (i as i32, &s.item))
            .collect(),
        Some("slot.armor.head") => vec![(0, &inventory.armor.first()?.item)],
        Some("slot.armor.chest") => vec![(0, &inventory.armor.get(1)?.item)],
        Some("slot.armor.legs") => vec![(0, &inventory.armor.get(2)?.item)],
        Some("slot.armor.feet") => vec![(0, &inventory.armor.get(3)?.item)],
        Some("slot.armor") => inventory
            .armor
            .iter()
            .enumerate()
            .map(|(i, s)| (i as i32, &s.item))
            .collect(),
        Some("slot.weapon.mainhand") => {
            vec![(0, &inventory.slots.get(inventory.held_slot as usize)?.item)]
        }
        Some("slot.weapon.offhand") => vec![(0, &inventory.offhand.item)],
        Some(_) => return None,
    };
    Some(list)
}

/// Nombre d'items du filtre `hasitem` (sans tenir compte de `quantity`).
pub fn count_items(inventory: &PlayerInventory, filter: &HasItemFilter) -> u32 {
    let Some(id) = item_network_id(&filter.item) else {
        return 0;
    };
    let Some(list) = slots(inventory, filter.location.as_deref()) else {
        return 0;
    };
    list.into_iter()
        .filter(|(slot, _)| filter.slot.is_none_or(|r| r.contains(*slot)))
        .filter(|(_, stack)| matches(stack, id, filter.data))
        .map(|(_, stack)| stack.count as u32)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_rs_command::IntRange;

    fn filter(item: &str) -> HasItemFilter {
        HasItemFilter {
            item: item.into(),
            data: None,
            quantity: None,
            location: None,
            slot: None,
        }
    }

    #[test]
    fn counts_by_location_and_slot() {
        let diamond = item_network_id("diamond").unwrap();
        let mut inventory = PlayerInventory::new();
        inventory.slots[2].item = ItemStack::new(diamond, 5, 0);
        inventory.slots[12].item = ItemStack::new(diamond, 7, 0);
        assert_eq!(count_items(&inventory, &filter("diamond")), 12);
        let mut f = filter("minecraft:diamond");
        f.location = Some("slot.hotbar".into());
        assert_eq!(count_items(&inventory, &f), 5);
        f.slot = Some(IntRange::exact(3));
        assert_eq!(count_items(&inventory, &f), 0);
        let mut f = filter("diamond");
        f.location = Some("slot.inventory".into());
        f.slot = Some(IntRange::exact(3));
        assert_eq!(count_items(&inventory, &f), 7);
        assert_eq!(count_items(&inventory, &filter("apple")), 0);
    }
}

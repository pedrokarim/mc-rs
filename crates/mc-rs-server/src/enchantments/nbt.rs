//! Enchantments in the NBT of a stack: the `ench` list, read and written in the order of BDS.

use mc_rs_nbt::{tag::NbtCompound, NbtTag};
use mc_rs_proto::packets::player::ItemStack;

use super::{EnchantmentInstance, EnchantmentKind};

/// Enchantements d'une pile (liste `ench` de compounds `{id: Short, lvl: Short}`), dans leur ordre.
pub fn enchantments_of(stack: &ItemStack) -> Vec<EnchantmentInstance> {
    let Some(nbt) = crate::item_extra_data::nbt_of(stack) else {
        return Vec::new();
    };
    read_list(&nbt)
}

fn read_list(nbt: &NbtCompound) -> Vec<EnchantmentInstance> {
    let Some(NbtTag::List(list)) = nbt.get("ench") else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|entry| {
            let NbtTag::Compound(c) = entry else {
                return None;
            };
            let id = match c.get("id")? {
                NbtTag::Short(v) => *v as i32,
                NbtTag::Int(v) => *v,
                _ => return None,
            };
            let level = match c.get("lvl")? {
                NbtTag::Short(v) => *v as i32,
                NbtTag::Int(v) => *v,
                _ => return None,
            };
            Some(EnchantmentInstance {
                kind: EnchantmentKind::from_id(u8::try_from(id).ok()?)?,
                level: u8::try_from(level).ok()?,
            })
        })
        .collect()
}

/// List of an enchantment in `ItemEnchants`, by activation type: worn (0), held (1), the rest (2). Split of the
/// vanilla server given by gophertunnel (`protocol/enchant.go`), confirmed on BDS 1.26.70.3 by the order of the
/// `ench` list on each item category and on enchanted books (suite `commandes-enchant`).
// shortcut: Density follows Breach, its family; check it on a book that gets mending, then density, when
// `commandes-enchant` is recorded again
pub fn activation_list(kind: EnchantmentKind) -> usize {
    use EnchantmentKind as E;
    match kind {
        E::Protection
        | E::FireProtection
        | E::FeatherFalling
        | E::BlastProtection
        | E::ProjectileProtection
        | E::Thorns
        | E::Respiration
        | E::DepthStrider
        | E::AquaAffinity
        | E::FrostWalker
        | E::SoulSpeed
        | E::SwiftSneak => 0,
        E::Sharpness
        | E::Smite
        | E::BaneOfArthropods
        | E::FireAspect
        | E::Looting
        | E::SilkTouch
        | E::Unbreaking
        | E::Fortune
        | E::Flame
        | E::LuckOfTheSea
        | E::Impaling
        | E::Density
        | E::Breach
        | E::WindBurst
        | E::Lunge => 1,
        _ => 2,
    }
}

/// Replaces the enchantments of a stack; an empty list removes the `ench` list. BDS writes its three activation
/// lists one after the other ([`activation_list`]).
pub fn set_enchantments(stack: &mut ItemStack, enchants: &[EnchantmentInstance]) {
    crate::item_extra_data::edit_nbt(stack, |nbt| {
        if enchants.is_empty() {
            nbt.remove("ench");
            return;
        }
        let mut ordered = enchants.to_vec();
        ordered.sort_by_key(|e| activation_list(e.kind));
        let list = ordered
            .iter()
            .map(|e| {
                let mut c = NbtCompound::new();
                c.insert("id".into(), NbtTag::Short(i16::from(e.kind.id())));
                c.insert("lvl".into(), NbtTag::Short(i16::from(e.level)));
                NbtTag::Compound(c)
            })
            .collect();
        nbt.insert("ench".into(), NbtTag::List(list));
    });
    if enchants.is_empty() {
        strip_empty_nbt(stack);
    }
}

/// Ajoute ou remplace un enchantement (PMMP `Item::addEnchantment`).
pub fn add_enchantment(stack: &mut ItemStack, enchant: EnchantmentInstance) {
    let mut list = enchantments_of(stack);
    match list.iter_mut().find(|e| e.kind == enchant.kind) {
        Some(e) => e.level = enchant.level,
        None => list.push(enchant),
    }
    set_enchantments(stack, &list);
}

/// La pile a-t-elle au moins un enchantement (PMMP `Item::hasEnchantments`).
pub fn has_enchantments(stack: &ItemStack) -> bool {
    !enchantments_of(stack).is_empty()
}

/// Données vides après un retrait : l'objet redevient empilable avec un objet neuf.
fn strip_empty_nbt(stack: &mut ItemStack) {
    if let Some(data) = crate::item_extra_data::ItemExtraData::parse(&stack.extra_data) {
        let empty = data.nbt.as_ref().is_none_or(|n| n.is_empty())
            && data.can_place_on.is_empty()
            && data.can_destroy.is_empty();
        if empty {
            stack.extra_data.clear();
        }
    }
}

/// Construit un `extra_data` Bedrock contenant un enchantement.
pub fn build_extra_data_with_enchant(enchant_id: u8, level: u8) -> Vec<u8> {
    let mut entry = NbtCompound::new();
    entry.insert("id".to_string(), NbtTag::Short(enchant_id as i16));
    entry.insert("lvl".to_string(), NbtTag::Short(level as i16));
    let mut root = NbtCompound::new();
    root.insert(
        "ench".to_string(),
        NbtTag::List(vec![NbtTag::Compound(entry)]),
    );
    crate::item_extra_data::with_nbt(&root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use EnchantmentKind as E;

    #[test]
    fn build_extra_data_starts_with_nbt_marker() {
        let bytes = build_extra_data_with_enchant(9, 5);
        assert_eq!(&bytes[0..3], &[0xFF, 0xFF, 0x01]);
    }

    #[test]
    fn enchantments_are_written_by_activation_list() {
        // BDS 1.26.70.3, suite `commandes-enchant`: a trident that gets 17, 26, 28, 29 then 30.
        let mut stack = ItemStack::new(1, 1, 0);
        for kind in [
            E::Unbreaking,
            E::Mending,
            E::VanishingCurse,
            E::Impaling,
            E::Riptide,
        ] {
            add_enchantment(&mut stack, EnchantmentInstance::new(kind, 1));
        }
        let ids: Vec<u8> = enchantments_of(&stack)
            .iter()
            .map(|e| e.kind.id())
            .collect();
        assert_eq!(ids, [17, 29, 26, 28, 30]);
    }

    #[test]
    fn enchant_list_round_trip() {
        let mut stack = ItemStack::new(1, 1, 0);
        add_enchantment(&mut stack, EnchantmentInstance::new(E::Sharpness, 3));
        add_enchantment(&mut stack, EnchantmentInstance::new(E::Unbreaking, 2));
        add_enchantment(&mut stack, EnchantmentInstance::new(E::Sharpness, 4));
        let list = enchantments_of(&stack);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0], EnchantmentInstance::new(E::Sharpness, 4));
        set_enchantments(&mut stack, &[]);
        assert!(stack.extra_data.is_empty());
    }
}

//! Sacs (`bundle` et ses seize teintes). Chaque sac reçoit à sa création un numéro de conteneur dynamique,
//! `bundle_id` (entier) dans sa NBT : BDS 1.26.70.3 numérote 0, 1, 2… les sacs donnés par `/give`, dans l'ordre, un
//! numéro par sac (suite `objets`, harnais `pile-*`).
// shortcut: compteur remis à zéro au démarrage, sacs du mode créatif et de l'établi sans numéro, contenu du sac
// (conteneur 63) et ContainerRegistryCleanup absents ; à reprendre avec l'inventaire tenu par le serveur, quand le
// paquet 317 est encodé dans mc-rs-proto.

use std::sync::atomic::{AtomicI32, Ordering};

use mc_rs_nbt::NbtTag;
use mc_rs_proto::packets::player::ItemStack;

static NEXT_ID: AtomicI32 = AtomicI32::new(0);

/// Sac de base ou teint.
pub fn is_bundle(name: &str) -> bool {
    name == "minecraft:bundle" || (name.starts_with("minecraft:") && name.ends_with("_bundle"))
}

/// Donne un numéro de conteneur à une pile qui est un sac ; ne touche pas aux autres objets.
pub fn assign_id(stack: &mut ItemStack) {
    if !crate::item_registry::item_name_by_id(stack.id).is_some_and(is_bundle) {
        return;
    }
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    crate::item_extra_data::edit_nbt(stack, |nbt| {
        nbt.insert("bundle_id".to_string(), NbtTag::Int(id));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_dyed_bundle_is_a_bundle() {
        assert!(is_bundle("minecraft:bundle"));
        assert!(is_bundle("minecraft:light_blue_bundle"));
        assert!(!is_bundle("minecraft:bone"));
    }
}

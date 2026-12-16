//! Sacs (`bundle` et ses seize teintes). Chaque sac reçoit à sa création un numéro de conteneur dynamique,
//! `bundle_id` (entier) dans sa NBT : BDS 1.26.70.3 numérote 0, 1, 2… les sacs donnés par `/give`, dans l'ordre, un
//! numéro par sac (suite `objets`, harnais `pile-*`).
//!
//! Le serveur tient la liste des sacs vivants. Toutes les 300 ticks de jeu, ceux qui ont disparu partent dans un
//! `ContainerRegistryCleanup` (conteneur 63, numéro du sac), comme chez BDS : relevé toutes les 15,05 s environ dans
//! les harnais `pile-*` et `ramassage-02`, avec les sacs du harnais précédent effacés par `/clear`, et rien quand
//! aucun sac n'a disparu.
// shortcut: compteur remis à zéro au démarrage (un sac gardé dans une sauvegarde peut partager son numéro avec un
// sac neuf), sacs du mode créatif et de l'établi sans numéro, contenu du sac absent ; à reprendre avec le contenu des
// sacs, en relevant sur BDS un sac gardé d'une session à l'autre.
// shortcut: un sac rangé dans un bloc (coffre, tonneau…) ou porté par un joueur déconnecté compte comme disparu, et le nettoyage part
// à tous les joueurs (BDS relevé avec un seul joueur et des sacs effacés par `/clear`) ; à relever avec un sac mis
// dans un coffre et deux joueurs.

use std::collections::{BTreeSet, HashSet};
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::sync::Mutex;

use mc_rs_nbt::NbtTag;
use mc_rs_proto::packets::player::{ContainerRegistryCleanup, FullContainerName, ItemStack};

/// Conteneur des sacs dans `FullContainerName` (`ContainerEnumName::DynamicContainer`).
const BUNDLE_CONTAINER: u8 = 63;

/// Ticks de jeu entre deux nettoyages.
const CLEANUP_INTERVAL: u32 = 300;

static NEXT_ID: AtomicI32 = AtomicI32::new(0);
static LIVE: Mutex<BTreeSet<i32>> = Mutex::new(BTreeSet::new());
static TICKS: AtomicU32 = AtomicU32::new(0);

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
    if let Ok(mut live) = LIVE.lock() {
        live.insert(id);
    }
    crate::item_extra_data::edit_nbt(stack, |nbt| {
        nbt.insert("bundle_id".to_string(), NbtTag::Int(id));
    });
}

/// Numéro de conteneur d'un sac.
fn id_of(stack: &ItemStack) -> Option<i32> {
    if !crate::item_registry::item_name_by_id(stack.id).is_some_and(is_bundle) {
        return None;
    }
    crate::item_extra_data::nbt_int(stack, "bundle_id")
}

/// Un tick de jeu : tous les 300 ticks, `ContainerRegistryCleanup` (charge du paquet) avec les sacs qui ne sont plus
/// dans `present`, retirés de la liste ; rien si aucun n'a disparu.
pub fn cleanup_tick<'a>(present: impl Iterator<Item = &'a ItemStack>) -> Option<Vec<u8>> {
    if !TICKS
        .fetch_add(1, Ordering::Relaxed)
        .wrapping_add(1)
        .is_multiple_of(CLEANUP_INTERVAL)
    {
        return None;
    }
    let present: HashSet<i32> = present.filter_map(id_of).collect();
    let removed = take_missing(&mut *LIVE.lock().ok()?, &present);
    (!removed.is_empty()).then(|| cleanup_payload(&removed))
}

fn take_missing(live: &mut BTreeSet<i32>, present: &HashSet<i32>) -> Vec<i32> {
    let removed: Vec<i32> = live
        .iter()
        .copied()
        .filter(|id| !present.contains(id))
        .collect();
    for id in &removed {
        live.remove(id);
    }
    removed
}

fn cleanup_payload(removed: &[i32]) -> Vec<u8> {
    ContainerRegistryCleanup {
        removed: removed
            .iter()
            .map(|&id| FullContainerName {
                container_id: BUNDLE_CONTAINER,
                dynamic_id: Some(id as u32),
            })
            .collect(),
    }
    .encode()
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

    #[test]
    fn only_missing_bundles_are_cleaned_up() {
        let mut live = BTreeSet::from([0, 1, 2]);
        let removed = take_missing(&mut live, &HashSet::from([1]));
        assert_eq!(removed, vec![0, 2]);
        assert_eq!(live, BTreeSet::from([1]));
        assert!(take_missing(&mut live, &HashSet::from([1])).is_empty());
    }

    /// Sacs 0 et 1 effacés : le paquet se relit comme celui de BDS 1.26.70.3 (`objets/pile-03`), dont les octets
    /// sont vérifiés par le test de `ContainerRegistryCleanup` dans mc-rs-proto.
    #[test]
    fn payload_lists_the_removed_bundles() {
        let decoded = ContainerRegistryCleanup::decode(&mut mc_rs_proto::io::ProtoReader::new(
            &cleanup_payload(&[0, 1]),
        ))
        .unwrap();
        let bundle = |id| FullContainerName {
            container_id: 63,
            dynamic_id: Some(id),
        };
        assert_eq!(decoded.removed, vec![bundle(0), bundle(1)]);
    }
}

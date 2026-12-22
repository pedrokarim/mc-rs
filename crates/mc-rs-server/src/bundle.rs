//! Bundles (`bundle` and its sixteen dyes), as BDS 1.26.70.3 handles them (suites `objets` and `sacs`).
//!
//! A bundle held in an inventory is "live": its NBT carries only `bundle_id`, the number of its dynamic container
//! (container 63, window 125), and its 64 slots live in the registry below. BDS numbers 0, 1, 2… the bundles it
//! gives out, one number per bundle, and gives a new number to a bundle that comes back into an inventory (picked
//! up, or read from the player's save at login).
//!
//! Out of an inventory (item on the ground, save), the bundle is "stored": its NBT carries
//! `storage_item_component_content` (its 64 slots, empty ones included, written like chest slots) and
//! `bundle_weight` (4, the bundle's own weight, plus the weight of its content), without `bundle_id`. BDS writes
//! `bundle_weight` 4 on a bundle thrown to the ground whatever it holds, and the real weight in the save (suite
//! `sacs`, harnesses `jeter` and `reconnexion`).
//!
//! The weight of a stack is its count times 64 / its maximum stack size (`minecraft:storage_weight_limit` 64): a
//! bundle holds 64 blocks, 16 ender pearls, one sword. A bundle inside a bundle weighs 4 plus its content
//! (`minecraft:storage_weight_modifier`).
//!
//! The server keeps the list of live bundles. Every 300 game ticks, the ones that are gone leave in a
//! `ContainerRegistryCleanup` (container 63, bundle number), as at BDS: seen every 15.05 s or so in the
//! harnesses `pile-*` and `ramassage-02`, with the bundles of the previous harness erased by `/clear`, and nothing
//! when no bundle is gone.
// shortcut: bundles from the creative inventory and the crafting table get no number; to measure on BDS with a
// bundle taken from the creative inventory and one crafted.
// shortcut: a bundle put in a block (chest, barrel…) or carried by a disconnected player counts as gone, and the
// cleanup goes to every player (BDS measured with one player and bundles erased by `/clear`); to measure with a
// bundle put in a chest and two players.
// shortcut: a live bundle in a chest keeps its content in the registry while the server runs and in the chest's
// save, but the content is not sent to a player who opens the chest; to measure on BDS with a filled bundle in a
// chest.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::sync::Mutex;

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::player::{ContainerRegistryCleanup, FullContainerName, ItemStack};

/// Container of the bundles in `FullContainerName` (`ContainerEnumName::DynamicContainer`).
pub const BUNDLE_CONTAINER: u8 = 63;

/// Window of a bundle's content in `InventoryContent` and `InventorySlot` (BDS 1.26.70.3, suite `sacs`).
pub const BUNDLE_WINDOW: u32 = 125;

/// Slots of a bundle (`minecraft:storage_item`, `max_slots`).
pub const SLOTS: usize = 64;

/// Weight a bundle holds (`minecraft:storage_weight_limit`).
pub const WEIGHT_LIMIT: u32 = 64;

/// Weight of an empty bundle inside another (`minecraft:storage_weight_modifier`).
const OWN_WEIGHT: u32 = 4;

/// Items a bundle refuses (`minecraft:storage_item`, `banned_items`).
const BANNED: [&str; 2] = ["minecraft:shulker_box", "minecraft:undyed_shulker_box"];

/// NBT keys of a stored bundle.
const CONTENT_KEY: &str = "storage_item_component_content";
const WEIGHT_KEY: &str = "bundle_weight";
const ID_KEY: &str = "bundle_id";

/// Content of the live bundles, by number.
static CONTENTS: Mutex<Option<HashMap<i32, Vec<ItemStack>>>> = Mutex::new(None);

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
    set_contents(id, Vec::new());
    crate::item_extra_data::edit_nbt(stack, |nbt| {
        nbt.insert(ID_KEY.to_string(), NbtTag::Int(id));
    });
}

/// Number of a live bundle.
pub fn id_of(stack: &ItemStack) -> Option<i32> {
    if !crate::item_registry::item_name_by_id(stack.id).is_some_and(is_bundle) {
        return None;
    }
    crate::item_extra_data::nbt_int(stack, ID_KEY)
}

fn with_contents<R>(f: impl FnOnce(&mut HashMap<i32, Vec<ItemStack>>) -> R) -> R {
    let mut guard = CONTENTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    f(guard.get_or_insert_with(HashMap::new))
}

/// The 64 slots of a live bundle (empty for an unknown number).
pub fn contents(id: i32) -> Vec<ItemStack> {
    with_contents(|all| all.get(&id).cloned()).unwrap_or_else(|| vec![ItemStack::AIR; SLOTS])
}

/// Replaces the slots of a live bundle.
pub fn set_contents(id: i32, mut slots: Vec<ItemStack>) {
    slots.resize(SLOTS, ItemStack::AIR);
    with_contents(|all| all.insert(id, slots));
}

/// Can a bundle hold this item at all (`banned_items`)?
pub fn accepts(item: &ItemStack) -> bool {
    !crate::item_registry::item_name_by_id(item.id).is_some_and(|name| BANNED.contains(&name))
}

/// Weight of one item of this stack inside a bundle: 64 / its maximum stack size, or 4 plus the content for a
/// bundle.
pub fn unit_weight(item: &ItemStack) -> u32 {
    if let Some(id) = id_of(item) {
        return OWN_WEIGHT + content_weight(&contents(id));
    }
    if crate::item_registry::item_name_by_id(item.id).is_some_and(is_bundle) {
        return OWN_WEIGHT + stored_slots(item).iter().map(stack_weight).sum::<u32>();
    }
    let max = u32::from(crate::block::container::max_stack(item).max(1));
    WEIGHT_LIMIT / max
}

/// Weight of a whole stack.
pub fn stack_weight(item: &ItemStack) -> u32 {
    if item.is_air() {
        return 0;
    }
    unit_weight(item) * u32::from(item.count)
}

/// Weight of a bundle's slots.
pub fn content_weight(slots: &[ItemStack]) -> u32 {
    slots.iter().map(stack_weight).sum()
}

/// Which `bundle_weight` a stored bundle carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoredWeight {
    /// Thrown to the ground: 4 whatever the content (BDS 1.26.70.3, harness `sacs/jeter`).
    Thrown,
    /// Saved: 4 plus the content (harness `sacs/reconnexion`).
    Real,
}

/// The stored form of a live bundle (content in its NBT, no number); other items unchanged. The registry keeps the
/// content: `forget` removes it.
pub fn to_stored(stack: &ItemStack, weight: StoredWeight) -> ItemStack {
    let Some(id) = id_of(stack) else {
        return stack.clone();
    };
    let slots = contents(id);
    let weight = match weight {
        StoredWeight::Thrown => OWN_WEIGHT,
        StoredWeight::Real => OWN_WEIGHT + content_weight(&slots),
    };
    let content: Vec<NbtTag> = slots
        .iter()
        .enumerate()
        .map(|(slot, item)| {
            crate::entity_storage::nbt::chest_slot(slot, &to_stored(item, StoredWeight::Real))
        })
        .collect();
    let mut stored = stack.clone();
    crate::item_extra_data::edit_nbt(&mut stored, |nbt| {
        nbt.remove(ID_KEY);
        nbt.insert(WEIGHT_KEY.to_string(), NbtTag::Int(weight as i32));
        nbt.insert(CONTENT_KEY.to_string(), NbtTag::List(content));
    });
    stored
}

/// An item that becomes an item on the ground: a live bundle takes its stored form (`bundle_weight` 4) and leaves the
/// registry; other items unchanged.
pub fn into_ground_item(item: ItemStack) -> ItemStack {
    match id_of(&item) {
        Some(id) => {
            let stored = to_stored(&item, StoredWeight::Thrown);
            forget(id);
            stored
        }
        None => item,
    }
}

/// Removes a live bundle's content from the registry (the bundle left the inventories in its stored form).
pub fn forget(id: i32) {
    with_contents(|all| all.remove(&id));
}

/// Slots written in a stored bundle's NBT.
fn stored_slots(stack: &ItemStack) -> Vec<ItemStack> {
    let mut slots = vec![ItemStack::AIR; SLOTS];
    let Some(NbtTag::List(list)) =
        crate::item_extra_data::nbt_of(stack).and_then(|nbt| nbt.get(CONTENT_KEY).cloned())
    else {
        return slots;
    };
    for entry in list {
        let NbtTag::Compound(c) = entry else {
            continue;
        };
        let slot = match c.get("Slot") {
            Some(NbtTag::Byte(b)) => *b as usize,
            _ => continue,
        };
        if let (Some(target), Some(item)) = (
            slots.get_mut(slot),
            crate::entity_storage::nbt::read_item(&c),
        ) {
            *target = item;
        }
    }
    slots
}

/// Stacks a stored bundle holds, none for another item: what is left when it burns (`item_entities::burning`).
pub fn stored_content(stack: &ItemStack) -> Vec<ItemStack> {
    if !crate::item_registry::item_name_by_id(stack.id).is_some_and(is_bundle) {
        return Vec::new();
    }
    let mut slots = stored_slots(stack);
    slots.retain(|item| !item.is_air());
    slots
}

/// Brings a bundle back into an inventory: a stored bundle, or one without a number, gets a new number and its
/// content goes to the registry, bundles inside it included. `true` if the stack is a bundle that got a number.
pub fn make_live(stack: &mut ItemStack) -> bool {
    if !crate::item_registry::item_name_by_id(stack.id).is_some_and(is_bundle)
        || id_of(stack).is_some()
    {
        return false;
    }
    let mut slots = stored_slots(stack);
    for item in &mut slots {
        make_live(item);
    }
    crate::item_extra_data::edit_nbt(stack, |nbt: &mut NbtCompound| {
        nbt.remove(CONTENT_KEY);
        nbt.remove(WEIGHT_KEY);
    });
    assign_id(stack);
    if let Some(id) = id_of(stack) {
        set_contents(id, slots);
    }
    true
}

/// Highest occupied slot of a live bundle: the stack a click in the air throws out (harnesses `sacs/vider*`).
pub fn last_occupied(id: i32) -> Option<usize> {
    contents(id).iter().rposition(|item| !item.is_air())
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

    fn item(name: &str, count: u16) -> ItemStack {
        ItemStack::new(crate::item_registry::network_id(name).unwrap(), count, 0)
    }

    fn bundle() -> ItemStack {
        let mut stack = item("minecraft:bundle", 1);
        assign_id(&mut stack);
        stack
    }

    /// Weights measured on BDS 1.26.70.3 (suite `sacs`): 16 ender pearls fill a bundle, a bundle inside another
    /// weighs 4 plus its content.
    #[test]
    fn weights_follow_the_stack_size() {
        assert_eq!(stack_weight(&item("minecraft:apple", 3)), 3);
        assert_eq!(
            stack_weight(&item("minecraft:ender_pearl", 16)),
            WEIGHT_LIMIT
        );
        assert_eq!(
            unit_weight(&item("minecraft:diamond_sword", 1)),
            WEIGHT_LIMIT
        );
        let inner = bundle();
        let id = id_of(&inner).unwrap();
        set_contents(id, vec![item("minecraft:apple", 5)]);
        assert_eq!(stack_weight(&inner), OWN_WEIGHT + 5);
        assert!(!accepts(&item("minecraft:shulker_box", 1)));
        assert!(accepts(&inner));
    }

    /// Saved then read back: the content comes back under a new number, as at BDS after a reconnection.
    #[test]
    fn stored_form_round_trip() {
        let live = bundle();
        let id = id_of(&live).unwrap();
        set_contents(
            id,
            vec![
                item("minecraft:apple", 3),
                ItemStack::AIR,
                item("minecraft:ender_pearl", 2),
            ],
        );
        assert_eq!(last_occupied(id), Some(2));

        let mut stored = to_stored(&live, StoredWeight::Real);
        let nbt = crate::item_extra_data::nbt_of(&stored).unwrap();
        assert!(!nbt.contains_key(ID_KEY));
        assert_eq!(nbt.get(WEIGHT_KEY), Some(&NbtTag::Int(4 + 3 + 8)));
        assert!(matches!(nbt.get(CONTENT_KEY), Some(NbtTag::List(l)) if l.len() == SLOTS));
        let thrown = to_stored(&live, StoredWeight::Thrown);
        assert_eq!(
            crate::item_extra_data::nbt_int(&thrown, WEIGHT_KEY),
            Some(OWN_WEIGHT as i32)
        );

        assert!(make_live(&mut stored));
        let new_id = id_of(&stored).unwrap();
        assert_ne!(new_id, id);
        let back = contents(new_id);
        assert_eq!(
            (back[0].id, back[0].count),
            (item("minecraft:apple", 1).id, 3)
        );
        assert!(back[1].is_air());
        assert_eq!(back[2].count, 2);
        assert!(crate::item_extra_data::nbt_of(&stored)
            .is_some_and(|nbt| !nbt.contains_key(CONTENT_KEY) && !nbt.contains_key(WEIGHT_KEY)));
        // A live bundle stays as it is.
        assert!(!make_live(&mut stored));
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

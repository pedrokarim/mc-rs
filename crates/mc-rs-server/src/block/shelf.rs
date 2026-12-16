//! Étagère (1.21.9+) : trois cases sur la face avant, échange avec l'objet tenu, mode alimenté où une chaîne de une à
//! trois étagères s'échange avec la barre du joueur. PMMP s'arrête avant l'étagère : port d'Allay
//! (`BlockShelfBaseComponentImpl`, `BlockEntityShelfContainerHolderComponentImpl`), mesuré contre BDS 1.26.70.3 par la
//! suite `etageres` du banc de parité :
//!
//! - posée face au joueur, tuile `Shelf` sans `Items` tant que les trois cases sont vides ;
//! - n'importe quel objet se pose, bloc compris, sur la bande utile de la face avant (hauteur 0,25 à 0,75) ;
//! - sons au coin du bloc, avec l'état du bloc d'avant le changement : `place_item` (pose ou reprise),
//!   `single_swap` (échange de deux objets), `multi_swap`, `activate`, `deactivate` ;
//! - chaque changement d'état (alimentation, type de chaîne) renvoie la tuile, comme BDS.

use super::behavior::{Behavior, InteractContext, ItemChange, PlaceContext, Transaction};
use super::facing::Facing;
use super::families::oriented;
use super::redstone::is_powered;
use super::state;
use super::world::BlockWorld;
use crate::block_entities::{BlockEntity, BlockEntityKind};
use mc_rs_proto::packets::player::ItemStack;

/// Cases d'une étagère (Allay `ContainerTypes.SHELF`).
pub const SLOTS: usize = 3;
/// Étagères au plus dans une chaîne : neuf cases pour neuf cases de barre.
const MAX_CHAIN: usize = 3;

const SOUND_PLACE_ITEM: &str = "place_item";
const SOUND_SINGLE_SWAP: &str = "single_swap";
const SOUND_MULTI_SWAP: &str = "multi_swap";
const SOUND_ACTIVATE: &str = "activate";
const SOUND_DEACTIVATE: &str = "deactivate";

const POWERED: &str = "powered_bit";
const CHAIN_TYPE: &str = "powered_shelf_type";

/// `<essence>_shelf` (la bibliothèque, `bookshelf`, n'en est pas une).
pub fn is_shelf_name(short: &str) -> bool {
    short.ends_with("_shelf")
}

pub fn is_shelf(id: u32) -> bool {
    is_shelf_name(state::short_name(id))
}

fn powered(id: u32) -> bool {
    state::get_bool(id, POWERED).unwrap_or(false)
}

/// Case visée sur la face avant : position le long de la face, de gauche à droite pour qui la regarde, en tiers
/// (Allay `calculateSlot`).
fn slot_at(facing: Facing, click: [f32; 3]) -> usize {
    let along = facing.rotate_y(false);
    let (dx, dz) = match along {
        Facing::East => (1.0, 0.0),
        Facing::West => (-1.0, 0.0),
        Facing::South => (0.0, 1.0),
        _ => (0.0, -1.0),
    };
    let mut distance = click[0] * dx + click[2] * dz;
    if distance < 0.0 {
        distance += 1.0;
    }
    if distance < 1.0 / 3.0 {
        0
    } else if distance < 2.0 / 3.0 {
        1
    } else {
        2
    }
}

/// Étagère alimentée de même orientation en `pos` : elle rejoint la chaîne (Allay `isConnectableShelf`).
fn connectable(w: &BlockWorld, pos: [i32; 3], facing: Facing) -> bool {
    let id = w.get(pos);
    is_shelf(id) && powered(id) && oriented::read_horizontal(id) == Some(facing)
}

/// Chaîne de `origin`, de gauche à droite : deux étagères au plus à sa gauche, puis elle, puis la droite jusqu'à trois
/// (Allay `collectChain`).
fn chain(w: &BlockWorld, origin: [i32; 3], facing: Facing) -> Vec<[i32; 3]> {
    let left = facing.rotate_y(true);
    let right = facing.rotate_y(false);
    let mut chain = Vec::with_capacity(MAX_CHAIN);
    let mut current = left.side(origin);
    while chain.len() < MAX_CHAIN - 1 && connectable(w, current, facing) {
        chain.insert(0, current);
        current = left.side(current);
    }
    chain.push(origin);
    current = right.side(origin);
    while chain.len() < MAX_CHAIN && connectable(w, current, facing) {
        chain.push(current);
        current = right.side(current);
    }
    chain
}

/// Écrit l'état `id` de l'étagère en `pos` s'il change, et renvoie sa tuile comme BDS. Rend `true` si l'état a changé.
fn set_state(w: &mut BlockWorld, pos: [i32; 3], id: u32) -> bool {
    if w.get(pos) == id {
        return false;
    }
    w.set(pos, id);
    w.send_block_entity(pos);
    true
}

/// Types de la chaîne de `pos` : 0 seule, 3 à gauche, 2 au milieu, 1 à droite (Allay `updateChainConnections`).
/// Rend `true` si l'étagère `pos` elle-même a changé.
fn update_chain(w: &mut BlockWorld, pos: [i32; 3]) -> bool {
    let Some(facing) = oriented::read_horizontal(w.get(pos)) else {
        return false;
    };
    let mut origin_changed = false;
    let members = chain(w, pos, facing);
    let last = members.len() - 1;
    for (i, &member) in members.iter().enumerate() {
        let kind = match i {
            _ if last == 0 => 0,
            0 => 3,
            i if i == last => 1,
            _ => 2,
        };
        if let Some(next) = state::with_int(w.get(member), CHAIN_TYPE, kind) {
            let changed = set_state(w, member, next);
            origin_changed |= changed && member == pos;
        }
    }
    origin_changed
}

/// Suit la puissance reçue (Allay `onNeighborUpdate`) : alimentée, la chaîne se reforme ; coupée, l'étagère redevient
/// seule et les chaînes voisines se reforment.
fn update_power(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    let should = is_powered(w, pos);
    if should == powered(id) {
        return;
    }
    let corner = [pos[0] as f32, pos[1] as f32, pos[2] as f32];
    if should {
        // Un seul changement d'état chez BDS (alimentation et type de chaîne ensemble) : une seule tuile renvoyée.
        if let Some(next) = state::with_bool(id, POWERED, true) {
            w.set(pos, next);
            if !update_chain(w, pos) {
                w.send_block_entity(pos);
            }
        }
        w.world_sound_with_data(SOUND_ACTIVATE, corner, id as i32);
        return;
    }
    let next = state::with_bool(id, POWERED, false).and_then(|n| state::with_int(n, CHAIN_TYPE, 0));
    if let Some(next) = next {
        set_state(w, pos, next);
    }
    if let Some(facing) = oriented::read_horizontal(id) {
        for side in [facing.rotate_y(true), facing.rotate_y(false)] {
            let neighbour = side.side(pos);
            if connectable(w, neighbour, facing) {
                update_chain(w, neighbour);
            }
        }
    }
    w.world_sound_with_data(SOUND_DEACTIVATE, corner, id as i32);
}

/// Tuile de l'étagère en `pos`, créée si elle manque.
fn tile_mut<'a>(w: &'a mut BlockWorld, pos: [i32; 3]) -> &'a mut BlockEntity {
    if !w
        .block_entity(pos)
        .is_some_and(|be| be.kind == BlockEntityKind::Shelf)
    {
        w.set_block_entity(BlockEntity::new(BlockEntityKind::Shelf, pos));
    }
    w.block_entity_mut(pos).expect("tuile posée juste avant")
}

/// Valeur que lit un comparateur sur l'étagère en `pos` : un bit par case occupée, 1 à gauche, 2 au milieu, 4 à
/// droite pour qui regarde la face avant. Relevé sur BDS 1.26.70.3 (sonde de la suite `etageres`, sept
/// combinaisons) : la taille de la pile, l'objet et le mode alimenté ne comptent pas.
pub fn comparator_value(w: &BlockWorld, pos: [i32; 3]) -> u8 {
    let Some(be) = w
        .block_entity(pos)
        .filter(|be| be.kind == BlockEntityKind::Shelf)
    else {
        return 0;
    };
    be.items
        .iter()
        .take(SLOTS)
        .enumerate()
        .filter(|(_, item)| !item.is_air() && item.count > 0)
        .fold(0, |bits, (slot, _)| bits | (1 << slot))
}

/// Une position a changé d'état : une étagère remplacée par un autre bloc perd sa tuile (voir
/// [`crate::block::sign::on_state_change`]).
pub fn on_state_change(w: &mut BlockWorld, pos: [i32; 3], old: u32) {
    if !is_shelf(old) || is_shelf(w.get(pos)) {
        return;
    }
    if w.block_entity(pos)
        .is_some_and(|be| be.kind == BlockEntityKind::Shelf)
    {
        w.remove_block_entity(pos);
    }
}

/// Étagère posée par commande : tuile neuve, envoyée avec le bloc puis renvoyée au tick suivant avec un UpdateBlock
/// aux drapeaux 19, comme BDS après `/setblock` (suites `etageres` et `blocs-tuiles`).
pub fn on_command_set(w: &mut BlockWorld, pos: [i32; 3]) {
    if !is_shelf(w.get(pos)) {
        return;
    }
    w.set_block_entity(BlockEntity::new(BlockEntityKind::Shelf, pos));
    w.send_block_entity(pos);
    w.resend_with_tile_next_tick(pos);
}

/// Échange les cases de la chaîne `members` avec la barre (Allay `performMultiSwap`) : une étagère prend les cases 6
/// à 8, deux les cases 3 à 8, trois toute la barre. Rend les objets de barre retirés, case par case, et envoie la
/// tuile de chaque étagère.
pub fn swap_with_hotbar(w: &mut BlockWorld, members: &[[i32; 3]], hotbar: &mut [ItemStack; 9]) {
    let offset = (MAX_CHAIN - members.len().min(MAX_CHAIN)) * SLOTS;
    for (i, &pos) in members.iter().enumerate() {
        if !is_shelf(w.get(pos)) {
            continue;
        }
        let be = tile_mut(w, pos);
        // La chaîne s'arrête au bout de la barre : `zip` coupe là où l'ancien `break` coupait.
        let bar = hotbar.iter_mut().skip(offset + i * SLOTS);
        for (item, held) in be.items.iter_mut().take(SLOTS).zip(bar) {
            std::mem::swap(item, held);
        }
        w.send_block_entity(pos);
        w.update_around(pos);
    }
}

/// Allay `BlockShelfBaseComponentImpl`.
pub struct Shelf;

pub static SHELF: Shelf = Shelf;

impl Behavior for Shelf {
    /// Face avant tournée vers le joueur (`pose-orientations`).
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        oriented::place_facing_opposite(ctx, tx)
    }

    /// Posée alimentée : BDS la pose éteinte puis l'allume au tick suivant (`pose-alimentee`).
    fn on_post_place(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if is_powered(w, pos) {
            w.schedule(pos, 1);
        }
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        update_power(w, pos, id);
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        update_power(w, pos, id);
    }

    /// Allay `onInteract` : face avant, bande utile. Alimentée, la chaîne s'échange avec la barre ; sinon la case
    /// visée s'échange avec la pile tenue, ou en reçoit une copie en créatif. En se baissant, BDS 1.26.70.3 reprend
    /// l'objet d'une main vide et ignore le clic d'un objet tenu (sonde de la suite `etageres`) : la règle
    /// commune de [`crate::block::interact::interact`].
    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        let Some(player) = ctx.player else {
            return false;
        };
        let Some(facing) = oriented::read_horizontal(id) else {
            return false;
        };
        if ctx.face != facing || !(0.25..=0.75).contains(&ctx.click[1]) {
            return false;
        }
        let corner = [pos[0] as f32, pos[1] as f32, pos[2] as f32];
        if powered(id) {
            ctx.hotbar_swap = Some(chain(w, pos, facing));
            w.world_sound_with_data(SOUND_MULTI_SWAP, corner, id as i32);
            return true;
        }
        let slot = slot_at(facing, ctx.click);
        let held = if ctx.item.is_air() || ctx.item.count == 0 {
            ItemStack::AIR
        } else {
            ctx.item.clone()
        };
        // Main vide sur une case vide : rien, ni son ni tuile (BDS 1.26.70.3, harnais `main-vide-case-vide`).
        let slot_empty = w
            .block_entity(pos)
            .and_then(|be| be.items.get(slot))
            .is_none_or(|item| item.is_air() || item.count == 0);
        if held.is_air() && slot_empty {
            return true;
        }
        let be = tile_mut(w, pos);
        let previous = std::mem::replace(&mut be.items[slot], held.clone());
        let sound = if !held.is_air() && !previous.is_air() && !player.creative {
            SOUND_SINGLE_SWAP
        } else {
            SOUND_PLACE_ITEM
        };
        if !player.creative {
            ctx.item_change = ItemChange::Replace(previous);
        }
        w.world_sound_with_data(sound, corner, id as i32);
        w.send_block_entity(pos);
        w.update_around(pos);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::facing::Axis;
    use crate::world::chunk_cache::ChunkCache;

    #[test]
    fn slots_follow_bds_clicks() {
        // `cases-trois` : face au sud, x = 0,17 / 0,5 / 0,83 → cases 0, 1, 2 ; `cases-est` : face à l'ouest,
        // z = 0,17 → 0, z = 0,83 → 2.
        assert_eq!(slot_at(Facing::South, [0.17, 0.5, 1.0]), 0);
        assert_eq!(slot_at(Facing::South, [0.5, 0.5, 1.0]), 1);
        assert_eq!(slot_at(Facing::South, [0.83, 0.5, 1.0]), 2);
        assert_eq!(slot_at(Facing::West, [0.0, 0.5, 0.17]), 0);
        assert_eq!(slot_at(Facing::West, [0.0, 0.5, 0.83]), 2);
    }

    #[test]
    fn two_shelves_swap_the_last_six_hotbar_slots() {
        // Allay `performMultiSwap` : deux étagères en chaîne prennent les cases 3 à 8, la première les cases 3 à 5.
        use crate::block::testing::{flat_cache, ground};
        use crate::world::block_registry::BLOCKS;
        let mut cache = flat_cache("shelf-hotbar-swap");
        let y = ground(&mut cache);
        let shelf = BLOCKS.get("minecraft:oak_shelf");
        let members = [[0, y, -2], [1, y, -2]];
        for pos in members {
            cache.set_block(pos[0], pos[1], pos[2], shelf);
        }
        let mut hotbar: [ItemStack; 9] =
            std::array::from_fn(|slot| ItemStack::new(slot as i32 + 1, 1, 0));
        let mut world = BlockWorld::new(&mut cache);
        swap_with_hotbar(&mut world, &members, &mut hotbar);
        let ids = |items: &[ItemStack]| items.iter().map(|item| item.id).collect::<Vec<_>>();
        assert_eq!(ids(&hotbar), [1, 2, 3, 0, 0, 0, 0, 0, 0]);
        assert_eq!(ids(&tile_mut(&mut world, members[0]).items), [4, 5, 6]);
        assert_eq!(ids(&tile_mut(&mut world, members[1]).items), [7, 8, 9]);
    }

    #[test]
    fn comparator_reads_occupied_slots() {
        // Sonde de la suite `etageres` sur BDS 1.26.70.3 : un bit par case occupée (gauche 1, milieu 2, droite 4),
        // lu par un comparateur derrière l'étagère et transmis au fil.
        use crate::block::testing::{block, flat_cache, ground, run, use_item};
        use crate::world::block_registry::BLOCKS;
        let mut cache = flat_cache("shelf-comparator");
        let y = ground(&mut cache);
        let shelf = state::with_str(
            BLOCKS.get("minecraft:oak_shelf"),
            "minecraft:cardinal_direction",
            "south",
        )
        .unwrap();
        let comparator = state::with_str(
            BLOCKS.get("minecraft:unpowered_comparator"),
            "minecraft:cardinal_direction",
            "south",
        )
        .unwrap();
        cache.set_block(0, y, -2, shelf);
        cache.set_block(0, y, -3, comparator);
        cache.set_block(0, y, -4, BLOCKS.get("minecraft:redstone_wire"));
        run(&mut cache, 4);
        let signal =
            |cache: &ChunkCache| state::get_int(block(cache, [0, y, -4]), "redstone_signal");
        assert_eq!(signal(&cache), Some(0));
        for (x, expected) in [(0.17, 1), (0.83, 5), (0.5, 7)] {
            use_item(
                &mut cache,
                "minecraft:diamond",
                [0, y, -2],
                Facing::South,
                [x, 0.5, 1.0],
                180.0,
            )
            .expect("case remplie");
            run(&mut cache, 4);
            assert_eq!(signal(&cache), Some(expected), "clic à x = {x}");
        }
    }

    #[test]
    fn shelf_names() {
        assert!(is_shelf_name("oak_shelf"));
        assert!(is_shelf_name("poplar_shelf"));
        assert!(!is_shelf_name("bookshelf"));
        assert!(!is_shelf_name("chiseled_bookshelf"));
    }

    #[test]
    fn rotation_axis_matches_allay() {
        // Allay `BlockFace::rotateYCCW` : sud → est ; `rotateY` : sud → ouest (gauche de qui regarde la face).
        assert_eq!(Facing::South.rotate_y(false), Facing::East);
        assert_eq!(Facing::South.rotate_y(true), Facing::West);
        assert_eq!(Facing::South.rotate_y(true).axis(), Axis::X);
    }
}

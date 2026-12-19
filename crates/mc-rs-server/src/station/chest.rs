//! Coffres, tonneaux, boîtes de Shulker et coffre de l'Ender : appariement des coffres doubles (PMMP
//! `block\Chest::onPostPlace`, `tile\Chest` : `pairx`, `pairz`, inventaire double rangé par `x + (z << 15)`),
//! condition d'ouverture (bloc transparent au-dessus), animation et son d'ouverture (PMMP
//! `AnimatedBlockInventoryTrait` : `BlockEvent` de type 1 pour les coffres et les boîtes, `open_bit` pour le
//! tonneau).

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::station::BlockEvent;

use super::BlockData;
use crate::block::facing::Facing;
use crate::block::families::oriented;
use crate::block::physics;
use crate::block::state;
use crate::block::world::{center, BlockWorld};
use crate::block_entities::{BlockEntity, BlockEntityKind};

/// Cases du coffre de l'Ender (PMMP `EnderChestInventory`, 27).
pub const ENDER_CHEST_SIZE: usize = 27;

/// Coffre simple ou piégé.
fn is_chest(short: &str) -> bool {
    matches!(short, "chest" | "trapped_chest")
}

/// PMMP `Chest::onPostPlace` : un coffre posé s'apparie au premier coffre du même type, de même orientation et
/// libre, à sa gauche puis à sa droite.
pub fn pair_on_place(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    let Some(facing) = oriented::read_horizontal(id) else {
        return;
    };
    ensure_entity(w, pos, id);
    for clockwise in [false, true] {
        let side = facing.rotate_y(clockwise).side(pos);
        let other = w.get(side);
        if !state::same_type(other, id) || oriented::read_horizontal(other) != Some(facing) {
            continue;
        }
        ensure_entity(w, side, other);
        if pair_of(w, side).is_some() || pair_of(w, pos).is_some() {
            continue;
        }
        set_pair(w, pos, Some([side[0], side[2]]));
        set_pair(w, side, Some([pos[0], pos[2]]));
        w.send_block_entity(pos);
        w.send_block_entity(side);
        break;
    }
}

/// PMMP `tile\Chest::onBlockDestroyedHook` : l'autre moitié redevient un coffre simple.
pub fn unpair(w: &mut BlockWorld, pos: [i32; 3]) {
    let Some(other) = pair_of(w, pos) else {
        return;
    };
    set_pair(w, pos, None);
    if w.block_entity(other).is_some() {
        set_pair(w, other, None);
        w.send_block_entity(other);
    }
}

fn ensure_entity(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    if crate::block::container::kind_of(id).is_some() {
        crate::block::container::inventory_mut(w, pos);
    }
}

fn set_pair(w: &mut BlockWorld, pos: [i32; 3], pair: Option<[i32; 2]>) {
    if let Some(be) = w.block_entity_mut(pos) {
        be.data.pair = pair;
    }
}

/// Position de l'autre moitié d'un coffre double, si elle existe encore (PMMP `getPair`).
pub fn pair_of(w: &BlockWorld, pos: [i32; 3]) -> Option<[i32; 3]> {
    let [x, z] = w.block_entity(pos)?.data.pair?;
    let other = [x, pos[1], z];
    let be = w.block_entity(other)?;
    (matches!(
        be.kind,
        BlockEntityKind::Chest | BlockEntityKind::TrappedChest
    ) && state::same_type(w.get(other), w.get(pos)))
    .then_some(other)
}

/// Blocs portant l'inventaire d'un conteneur : deux pour un coffre double, dans l'ordre de PMMP
/// (`DoubleChestInventory(gauche, droite)`, la plus petite clé `x + (z << 15)` d'abord).
pub fn parts(w: &BlockWorld, pos: [i32; 3]) -> Vec<[i32; 3]> {
    if !is_chest(state::short_name(w.get(pos))) {
        return vec![pos];
    }
    match pair_of(w, pos) {
        Some(other) => {
            let key = |p: [i32; 3]| i64::from(p[0]) + (i64::from(p[2]) << 15);
            if key(other) > key(pos) {
                vec![pos, other]
            } else {
                vec![other, pos]
            }
        }
        None => vec![pos],
    }
}

/// PMMP `Chest::onInteract` : un coffre (et sa moitié) ne s'ouvre que sous un bloc transparent ; une boîte de
/// Shulker que si le bloc devant sa face ouverte n'est pas solide.
pub fn can_open(w: &BlockWorld, pos: [i32; 3]) -> bool {
    let id = w.get(pos);
    let short = state::short_name(id);
    let clear_above = |p: [i32; 3]| physics::is_transparent(w.get(Facing::Up.side(p)));
    if is_chest(short) || short == "ender_chest" {
        return clear_above(pos) && pair_of(w, pos).is_none_or(clear_above);
    }
    if short.ends_with("shulker_box") {
        // PMMP `ShulkerBox::onInteract` : fermée si le bloc devant la face ouverte est solide.
        let front = super::shulker::facing(w, pos).side(pos);
        return !physics::is_solid(w.get(front));
    }
    true
}

/// Un joueur de plus (`delta` 1) ou de moins (-1) regarde le conteneur : au premier qui ouvre et au dernier qui
/// ferme, animation et son (PMMP `AnimatedBlockInventoryTrait::onOpen` / `onClose`).
pub fn animate(w: &mut BlockWorld, pos: [i32; 3], viewers_before: u32, opening: bool) {
    let first_or_last = if opening {
        viewers_before == 0
    } else {
        viewers_before == 1
    };
    if !first_or_last {
        return;
    }
    let id = w.get(pos);
    let short = state::short_name(id);
    let sound = match (short, opening) {
        ("barrel", true) => "block.barrel.open",
        ("barrel", false) => "block.barrel.close",
        ("ender_chest", true) => "enderchest.open",
        ("ender_chest", false) => "enderchest.closed",
        (s, true) if s.ends_with("shulker_box") => "shulkerbox.open",
        (s, false) if s.ends_with("shulker_box") => "shulkerbox.closed",
        (s, true) if is_chest(s) => "chest.open",
        (s, false) if is_chest(s) => "chest.closed",
        _ => return,
    };
    if short == "barrel" {
        // PMMP `BarrelInventory::animateBlock`.
        if let Some(next) = state::with_bool(id, "open_bit", opening) {
            w.set(pos, next);
        }
    }
    // BDS envoie aussi le `BlockEvent` pour le tonneau (`postes/tonneau-ouvre`), PMMP seulement l'état ouvert.
    let targets = if is_chest(short) {
        parts(w, pos)
    } else {
        vec![pos]
    };
    for target in targets {
        let payload = BlockEvent {
            position: target,
            event_type: BlockEvent::TYPE_CHEST,
            event_data: i32::from(opening),
        }
        .encode();
        w.packet(packet_id::BLOCK_EVENT, payload);
    }
    // The sound carries the state after the change: an opened barrel is already open (`postes/tonneau-ouvre`).
    let state = w.get(pos);
    w.world_sound_with_data(sound, center(pos), state as i32);
}

/// `pairx`, `pairz` (PMMP `tile\Chest::writeSaveData`).
pub fn write_nbt(data: &BlockData, c: &mut NbtCompound) {
    if let Some([x, z]) = data.pair {
        c.insert("pairx".into(), NbtTag::Int(x));
        c.insert("pairz".into(), NbtTag::Int(z));
    }
}

/// PMMP `tile\Chest::readSaveData` : la paire n'est gardée que si elle touche le coffre.
pub fn read_nbt(be: &mut BlockEntity, c: &NbtCompound) {
    if let (Some(NbtTag::Int(x)), Some(NbtTag::Int(z))) = (c.get("pairx"), c.get("pairz")) {
        let [px, _, pz] = be.position;
        if (px == *x && (pz - z).abs() == 1) || (pz == *z && (px - x).abs() == 1) {
            be.data.pair = Some([*x, *z]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, use_item};

    #[test]
    fn two_chests_side_by_side_pair() {
        let mut cache = flat_cache("chest_pair");
        let y = ground(&mut cache);
        // Joueur tourné vers le nord (yaw 180) : les deux coffres regardent le sud, posés en x = 0 et x = 1.
        for x in [0, 1] {
            use_item(
                &mut cache,
                "minecraft:chest",
                [x, y - 1, 0],
                Facing::Up,
                [0.5, 1.0, 0.5],
                180.0,
            );
        }
        assert_eq!(state::short_name(block(&cache, [1, y, 0])), "chest");
        let w = BlockWorld::new(&mut cache);
        assert_eq!(pair_of(&w, [0, y, 0]), Some([1, y, 0]));
        assert_eq!(parts(&w, [1, y, 0]), vec![[0, y, 0], [1, y, 0]]);
    }
}

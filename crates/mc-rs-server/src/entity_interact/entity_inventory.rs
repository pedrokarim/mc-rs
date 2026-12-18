//! Inventaire des entités : montures (cheval, âne, mulet, lama), bateau et wagonnet à coffre. Selle,
//! armure de cheval, tapis de lama et coffre, posés d'un clic ou dans la fenêtre de l'entité.
//!
//! Relevé sur BDS 1.26.66.1 (`horseinv.json`, `horseinv2.json`, `llamainv.json`) :
//! - le joueur monté envoie Interact 6 avec l'identifiant de sa monture ; BDS répond UpdateEquip
//!   (fenêtre suivante, type 12, taille 0, cases d'équipement en NBT) puis InventoryContent de la
//!   fenêtre, sans ContainerOpen : 2 cases pour le cheval (selle, armure), 16 pour l'âne et le lama
//!   (selle ou tapis, puis 15 cases de coffre) ;
//! - les cases d'équipement se visent par le conteneur 27 (`HorseEquipContainer`), celles du coffre
//!   par le conteneur 7 (`LevelEntityContainer`), au même numéro que dans la fenêtre ; une pomme
//!   refusée sur la selle ;
//! - armure ou tapis posé : MobArmourEquipment (case du corps) et son `armor` à mi-hauteur ; retiré :
//!   MobArmourEquipment seul ; selle retirée : drapeaux de la monture ;
//! - clic avec une armure de cheval ou un tapis : MobArmourEquipment, Animate, sons `armor` et
//!   `armor.equip_generic` ;
//! - mort : selle, armure, tapis, coffre et son contenu lâchés.
//!
//! Bateau et wagonnet à coffre (`chestents.json`, `chestents2.json`, `chestents3.json`) : 27 cases,
//! visées par le conteneur 7. Le passager du bateau l'ouvre par Interact 6 ou d'un clic ; le wagonnet
//! s'ouvre d'un clic sans y monter. BDS envoie ContainerOpen (type 0, identifiant de l'entité, bloc
//! de ses pieds), InventoryContent, puis Animate pour un clic. `kill` lâche le contenu.

use std::net::SocketAddr;

use mc_rs_nbt::{NbtCompound, NbtRoot, NbtTag};
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{entity_flags, ItemStack};
use mc_rs_proto::packets::world::LevelSoundEvent;

use super::state::keys;
use super::Ctx;
use crate::mob_entities::{MobEntity, MobKind};

/// Cases du coffre d'un âne, d'un mulet ou d'un lama (`inventory_size` 16 moins la case
/// d'équipement).
pub const CHEST_SLOTS: usize = 15;
/// Cases du coffre d'un bateau ou d'un wagonnet (index 45 de BDS).
pub const ENTITY_CHEST_SLOTS: usize = 27;
/// Hauteur des sons `armor`, en fraction de la taille de la monture (BDS : 0,8 bloc pour le cheval
/// de 1,6, 0,935 pour le lama de 1,87).
const ARMOR_SOUND_HEIGHT: f32 = 0.5;
/// `Aux` des objets de l'UpdateEquip : toutes les variantes.
const ANY_AUX: i16 = 32767;

/// Armures de cheval acceptées, dans l'ordre de l'UpdateEquip de BDS (`horseinv2.json`).
const HORSE_ARMORS: [&str; 6] = [
    "minecraft:leather_horse_armor",
    "minecraft:iron_horse_armor",
    "minecraft:golden_horse_armor",
    "minecraft:diamond_horse_armor",
    "minecraft:copper_horse_armor",
    "minecraft:netherite_horse_armor",
];

/// Rôle d'une case de la fenêtre d'une monture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Saddle,
    /// Armure de cheval ou tapis de lama : case du corps de l'équipement.
    Body,
    /// Case `n` du coffre.
    Chest(usize),
}

/// Monture qui a un inventaire.
pub fn has_inventory(kind: MobKind) -> bool {
    matches!(
        kind,
        MobKind::Horse | MobKind::Donkey | MobKind::Mule | MobKind::Llama
    )
}

/// Bateau ou wagonnet à coffre.
pub fn is_chest_entity(kind: MobKind) -> bool {
    matches!(kind, MobKind::ChestBoat | MobKind::ChestMinecart)
}

/// Type de la fenêtre : 12 (cheval) pour une monture, 0 (conteneur) pour un coffre.
pub fn window_type(kind: MobKind) -> u8 {
    if has_inventory(kind) {
        mc_rs_proto::packets::entity::UpdateEquip::WINDOW_TYPE_HORSE
    } else {
        crate::station::window_type::CONTAINER
    }
}

/// Paquet d'ouverture : UpdateEquip pour une monture (sans ContainerOpen), ContainerOpen qui nomme
/// l'entité et le bloc de ses pieds pour un coffre.
pub fn open_packet(kind: MobKind, window_id: u8, pos: [i32; 3], unique_id: i64) -> (u32, Vec<u8>) {
    if has_inventory(kind) {
        let packet = mc_rs_proto::packets::entity::UpdateEquip {
            window_id,
            window_type: window_type(kind),
            size: 0,
            entity_unique_id: unique_id,
            equip_nbt: equip_nbt(kind),
        };
        return (packet_id::UPDATE_EQUIP, packet.encode());
    }
    let packet = mc_rs_proto::packets::world::ContainerOpen {
        window_id,
        window_type: window_type(kind),
        position: pos,
        actor_unique_id: unique_id,
    };
    (packet_id::CONTAINER_OPEN, packet.encode())
}

fn is_llama(kind: MobKind) -> bool {
    kind == MobKind::Llama
}

/// Nombre de cases de la fenêtre.
// shortcut: un lama a 15 cases de coffre quelle que soit sa force (BDS envoie 16 cases et la force 0
// dans les index 75 et 76 du lama relevé) ; à revoir avec un lama de force connue.
pub fn window_size(kind: MobKind, chested: bool) -> usize {
    match kind {
        MobKind::Horse => 2,
        k if is_chest_entity(k) => ENTITY_CHEST_SLOTS,
        _ if chested => 1 + CHEST_SLOTS,
        _ => 1,
    }
}

/// Rôle de la case `slot` de la fenêtre.
pub fn role(kind: MobKind, slot: usize) -> Option<Role> {
    match (kind, slot) {
        (k, n) if is_chest_entity(k) => (n < ENTITY_CHEST_SLOTS).then_some(Role::Chest(n)),
        (MobKind::Horse, 0) => Some(Role::Saddle),
        (MobKind::Horse, 1) => Some(Role::Body),
        (MobKind::Horse, _) => None,
        (k, 0) if is_llama(k) => Some(Role::Body),
        (_, 0) => Some(Role::Saddle),
        (_, n) if n <= CHEST_SLOTS => Some(Role::Chest(n - 1)),
        _ => None,
    }
}

fn is_carpet(name: &str) -> bool {
    name.ends_with("_carpet") && !name.ends_with("moss_carpet")
}

/// Conteneur par lequel le client vise la case : 27 (`HorseEquipContainer`) pour l'équipement,
/// 7 (`LevelEntityContainer`) pour le coffre. BDS refuse l'autre (`horseinv2.json`).
pub fn container_matches(kind: MobKind, slot: usize, container_id: u8) -> bool {
    use crate::inventory_manager::ui_id::{HORSE_EQUIP, LEVEL_ENTITY};
    match role(kind, slot) {
        Some(Role::Chest(_)) => container_id == LEVEL_ENTITY,
        Some(_) => container_id == HORSE_EQUIP,
        None => false,
    }
}

/// Ce que la case accepte (`minecraft:equippable` de la monture).
pub fn accepts(kind: MobKind, slot: usize, item: &ItemStack) -> bool {
    if item.is_air() {
        return true;
    }
    let Some(name) = crate::item_registry::item_name_by_id(item.id) else {
        return false;
    };
    match role(kind, slot) {
        Some(Role::Saddle) => name == "minecraft:saddle",
        Some(Role::Body) if is_llama(kind) => is_carpet(name),
        Some(Role::Body) => HORSE_ARMORS.contains(&name),
        Some(Role::Chest(_)) => true,
        None => false,
    }
}

/// Armure de cheval tenue, qu'un clic pose sur le cheval.
pub fn is_horse_armor(name: &str) -> bool {
    HORSE_ARMORS.contains(&name)
}

/// Harnais tenu, qu'un clic pose sur le happy ghast.
pub fn is_harness(name: &str) -> bool {
    name.starts_with("minecraft:") && name.ends_with("_harness")
}

/// Tapis tenu, qu'un clic pose sur le lama.
pub fn is_llama_carpet(name: &str) -> bool {
    is_carpet(name)
}

fn slot_item(name: &str) -> NbtTag {
    let mut c = NbtCompound::new();
    c.insert("Aux".into(), NbtTag::Short(ANY_AUX));
    c.insert("Name".into(), NbtTag::String(name.into()));
    NbtTag::Compound(c)
}

fn equip_slot(number: i32, item: &str, accepted: &[&str]) -> NbtTag {
    let mut c = NbtCompound::new();
    let list = accepted
        .iter()
        .map(|name| {
            let mut entry = NbtCompound::new();
            entry.insert("slotItem".into(), slot_item(name));
            NbtTag::Compound(entry)
        })
        .collect();
    c.insert("acceptedItems".into(), NbtTag::List(list));
    c.insert("item".into(), slot_item(item));
    c.insert("slotNumber".into(), NbtTag::Int(number));
    NbtTag::Compound(c)
}

/// Cases d'équipement de l'UpdateEquip, en NBT réseau : celles de `minecraft:equippable`, avec les
/// noms qu'envoie BDS 1.26.66.1 (l'icône de l'armure garde l'ancien nom `horsearmoriron`).
pub fn equip_nbt(kind: MobKind) -> Vec<u8> {
    let slots = match kind {
        MobKind::Horse => vec![
            equip_slot(0, "minecraft:saddle", &["minecraft:saddle"]),
            equip_slot(1, "minecraft:horsearmoriron", &HORSE_ARMORS),
        ],
        k if is_llama(k) => vec![equip_slot(1, "minecraft:carpet", &["minecraft:carpet"])],
        _ => vec![equip_slot(0, "minecraft:saddle", &["minecraft:saddle"])],
    };
    let mut root = NbtCompound::new();
    root.insert("slots".into(), NbtTag::List(slots));
    let mut out = Vec::new();
    mc_rs_nbt::write_nbt_network(&mut out, &NbtRoot::new("", root));
    out
}

fn saddle() -> Option<ItemStack> {
    super::animals::stack("minecraft:saddle", 1)
}

/// Contenu de la fenêtre, case par case.
pub fn window_items(mob: &MobEntity) -> Vec<ItemStack> {
    let size = window_size(mob.kind, mob.state.chested);
    (0..size)
        .map(|slot| {
            let item = match role(mob.kind, slot) {
                Some(Role::Saddle) if mob.state.saddled => saddle(),
                Some(Role::Body) => mob.equipment.body.clone(),
                Some(Role::Chest(n)) => mob.state.chest_items.get(n).cloned(),
                _ => None,
            };
            item.unwrap_or(ItemStack::AIR)
        })
        .collect()
}

/// Le joueur peut ouvrir l'inventaire de `mob` : sa monture apprivoisée, son bateau à coffre, ou un
/// wagonnet à coffre.
pub fn can_open(mob: &MobEntity, player: i64) -> bool {
    let riding = mob.state.riders.contains(&player);
    match mob.kind {
        MobKind::ChestMinecart => true,
        MobKind::ChestBoat => riding,
        k => has_inventory(k) && riding && mob.state.owner.is_some(),
    }
}

/// Ouvre l'inventaire de l'entité `target` (Interact 6 ou clic).
pub fn open(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let Some(conn) = ctx.connections.get(&addr) else {
        return;
    };
    let player = conn.entity_unique_id;
    let Some(mob) = ctx.mobs.get(target) else {
        return;
    };
    if !can_open(mob, player) {
        return;
    }
    if let Some(mob) = ctx.mobs.get_mut(target) {
        unpack_loot(mob);
    }
    let Some(mob) = ctx.mobs.get(target) else {
        return;
    };
    // Bloc de la position réseau de l'entité (BDS : wagonnet à y réseau −59,65 → bloc −60).
    let pos = mob.base.network_position().map(|v| v.floor() as i32);
    let source = crate::station::WindowSource::Entity {
        runtime_id: target,
        unique_id: mob.base.entity_unique_id,
        kind: mob.kind,
        size: window_size(mob.kind, mob.state.chested),
    };
    let items = window_items(mob);
    let Some(conn) = ctx.connections.get_mut(&addr) else {
        return;
    };
    let packets = conn.open_entity_window(source, pos, items);
    for (id, payload) in packets {
        ctx.send(addr, id, &payload);
    }
}

fn armor_sound(ctx: &mut Ctx, runtime_id: u64, sound: &'static str) {
    let Some(mob) = ctx.mobs.get(runtime_id) else {
        return;
    };
    let feet = mob.base.position;
    let at = [
        feet[0],
        feet[1] + ARMOR_SOUND_HEIGHT * mob.kind.size().1,
        feet[2],
    ];
    let bytes = LevelSoundEvent::actor_sound(
        sound,
        at,
        mob.kind.actor_type(),
        mob.base.entity_unique_id,
        mob.baby,
    )
    .encode();
    let dimension = mob.base.dimension;
    ctx.send_dimension(dimension, packet_id::LEVEL_SOUND_EVENT, &bytes);
}

/// Montre la case du corps aux joueurs qui voient la monture.
fn show_body(ctx: &mut Ctx, runtime_id: u64) {
    let Some(mob) = ctx.mobs.get(runtime_id) else {
        return;
    };
    let (unique, bytes) = (
        mob.base.entity_unique_id,
        mob.equipment.armor_packet(runtime_id),
    );
    ctx.send_viewers(unique, packet_id::MOB_ARMOR_EQUIPMENT, &bytes);
}

fn set_saddled(ctx: &mut Ctx, runtime_id: u64, saddled: bool) {
    let Some(mob) = ctx.mobs.get_mut(runtime_id) else {
        return;
    };
    mob.state.saddled = saddled;
    mob.base.set_entity_flag(entity_flags::SADDLED, saddled);
    ctx.sync_mob(runtime_id, keys::FLAG_KEYS);
}

/// Cases changées par le joueur dans la fenêtre de la monture `runtime_id`.
pub fn apply_writes(ctx: &mut Ctx, runtime_id: u64, writes: Vec<(usize, ItemStack)>) {
    let Some(kind) = ctx.mobs.get(runtime_id).map(|m| m.kind) else {
        return;
    };
    for (slot, item) in writes {
        match role(kind, slot) {
            Some(Role::Saddle) => set_saddled(ctx, runtime_id, !item.is_air()),
            Some(Role::Body) => {
                let placed = !item.is_air();
                if let Some(mob) = ctx.mobs.get_mut(runtime_id) {
                    mob.equipment.body = placed.then_some(item);
                }
                show_body(ctx, runtime_id);
                if placed {
                    armor_sound(ctx, runtime_id, "armor");
                }
            }
            Some(Role::Chest(n)) => {
                if let Some(mob) = ctx.mobs.get_mut(runtime_id) {
                    if mob.state.chest_items.len() <= n {
                        mob.state.chest_items.resize(n + 1, ItemStack::AIR);
                    }
                    mob.state.chest_items[n] = item;
                }
            }
            None => {}
        }
    }
}

/// Clic avec une armure de cheval ou un tapis : la pièce tenue va sur le corps.
pub fn on_equip_body(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let held = ctx.held(addr);
    let mut one = held.clone();
    one.count = 1;
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    mob.equipment.body = Some(one);
    // shortcut: seule la case tenue est renvoyée ; BDS renvoie tout l'inventaire après le clic (`llamainv.json`), comme pour le porte-armure, à reprendre avec lui.
    let kind = mob.kind;
    if kind == MobKind::HappyGhast {
        // Harnais : le happy ghast se dirige au clavier dans l'air, descend du joueur sur ordre du serveur et
        // monte ou descend sur commande (drapeaux 122, 123 et 125 de la clé 92, BDS 1.26.70.3).
        // shortcut: le happy ghast harnaché ne se monte pas encore (BDS propose « action.interact.ride.horse », quatre places) ; à reprendre avec un relevé de vol sur un happy ghast.
        for flag in HARNESS_FLAGS {
            mob.base.set_flag_two(flag, true);
        }
        ctx.sync_mob(target, keys::FLAG_KEYS);
    }
    ctx.consume_held(addr, 1);
    show_body(ctx, target);
    // BDS 1.26.70.3 sends an Equipping statistic between the equipment and the arm swing for a harness
    // (`succes/harnais-ghast`).
    // shortcut: no statistic for horse armour, a carpet or wolf armour, not measured on BDS; to measure with them.
    if kind == MobKind::HappyGhast {
        ctx.send_interaction(
            addr,
            target,
            mc_rs_proto::packets::telemetry::interaction_type::EQUIPPING,
        );
    }
    ctx.swing_interact(addr, target);
    // Un seul son pour le harnais et l'armure de loup (BDS 1.26.70.3), deux pour le cheval et le lama (1.26.66.1).
    match kind {
        MobKind::HappyGhast => armor_sound(ctx, target, "armor.equip_generic"),
        MobKind::Wolf => armor_sound(ctx, target, "armor.equip_wolf"),
        _ => {
            armor_sound(ctx, target, "armor");
            armor_sound(ctx, target, "armor.equip_generic");
        }
    }
}

/// Drapeaux levés par le harnais : `WASDAirControlled`, `DoesServerAuthOnlyDismount`,
/// `CanUseVerticalMovementAction` (gophertunnel).
const HARNESS_FLAGS: [u32; 3] = [122, 123, 125];

/// Tire le contenu du coffre de l'entité depuis sa table de butin, s'il ne l'a pas encore été (BDS 1.26.66.1 : le
/// wagonnet à coffre des mines garde `LootTable` et `LootTableSeed` et un `ChestItems` vide jusqu'à
/// l'ouverture ; détruit sans avoir été ouvert, il lâche ce butin).
pub fn unpack_loot(mob: &mut MobEntity) {
    let Some(loot) = mob.state.loot.take() else {
        return;
    };
    mob.state
        .chest_items
        .resize(ENTITY_CHEST_SLOTS, ItemStack::AIR);
    let origin = Some([
        mob.base.position[0].floor() as i32,
        mob.base.position[2].floor() as i32,
    ]);
    crate::loot_table::fill_container(
        &mut mob.state.chest_items,
        &loot.table,
        loot.seed as u32,
        origin,
    );
}

/// Objets que lâche la monture à sa mort : selle, corps, coffre et son contenu. Les retire de la
/// monture.
pub fn take_on_death(mob: &mut MobEntity) -> Vec<ItemStack> {
    if mob.kind == MobKind::Allay {
        // Relevé `volants_allay2` (BDS 1.26.70.3) : l'allay lâche sa réserve en une pile, et l'objet en main
        // quand un joueur le lui a donné ; un objet mis en main par `/replaceitem` reste.
        let mut drops: Vec<ItemStack> = std::mem::take(&mut mob.state.chest_items)
            .into_iter()
            .filter(|item| !item.is_air())
            .collect();
        if mob.state.owner.is_some() {
            drops.extend(mob.equipment.mainhand.take().filter(|item| !item.is_air()));
        }
        return drops;
    }
    if mob.kind == MobKind::HopperMinecart {
        return std::mem::take(&mut mob.state.chest_items)
            .into_iter()
            .filter(|item| !item.is_air())
            .collect();
    }
    if is_chest_entity(mob.kind) {
        unpack_loot(mob);
        return std::mem::take(&mut mob.state.chest_items)
            .into_iter()
            .filter(|item| !item.is_air())
            .collect();
    }
    if !has_inventory(mob.kind) {
        return Vec::new();
    }
    let mut drops = Vec::new();
    if std::mem::take(&mut mob.state.saddled) {
        drops.extend(saddle());
    }
    drops.extend(mob.equipment.body.take());
    if std::mem::take(&mut mob.state.chested) {
        drops.extend(super::animals::stack("minecraft:chest", 1));
        drops.extend(
            std::mem::take(&mut mob.state.chest_items)
                .into_iter()
                .filter(|item| !item.is_air()),
        );
    }
    drops
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> ItemStack {
        super::super::animals::stack(name, 1).expect(name)
    }

    #[test]
    fn slots_follow_bds_windows() {
        assert_eq!(window_size(MobKind::Horse, false), 2);
        assert_eq!(window_size(MobKind::Donkey, true), 16);
        assert_eq!(window_size(MobKind::Llama, true), 16);
        assert_eq!(role(MobKind::Horse, 1), Some(Role::Body));
        assert_eq!(role(MobKind::Donkey, 0), Some(Role::Saddle));
        assert_eq!(role(MobKind::Donkey, 3), Some(Role::Chest(2)));
        assert_eq!(role(MobKind::Llama, 0), Some(Role::Body));
    }

    #[test]
    fn saddle_slot_refuses_an_apple() {
        assert!(!accepts(MobKind::Horse, 0, &named("minecraft:apple")));
        assert!(accepts(MobKind::Horse, 0, &named("minecraft:saddle")));
        assert!(accepts(
            MobKind::Horse,
            1,
            &named("minecraft:iron_horse_armor")
        ));
        assert!(accepts(MobKind::Llama, 0, &named("minecraft:red_carpet")));
        assert!(!accepts(MobKind::Llama, 0, &named("minecraft:moss_carpet")));
        assert!(accepts(MobKind::Donkey, 5, &named("minecraft:apple")));
    }

    #[test]
    fn donkey_equip_nbt_matches_bds() {
        // UpdateEquip de l'âne de `horseinv2.json` (BDS 1.26.66.1) ; mêmes balises, l'ordre des clés
        // d'un compound n'est pas fixé par mc-rs-nbt.
        let bds = "0a000905736c6f74730a02090d61636365707465644974656d730a020a08736c6f744974656d020341                   7578ff7f08044e616d65106d696e6563726166743a736164646c6500000a046974656d0203417578                   ff7f08044e616d65106d696e6563726166743a736164646c6500030a736c6f744e756d6265720000                   00";
        let hex: String = bds.split_whitespace().collect();
        let expected: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect();
        let ours = equip_nbt(MobKind::Donkey);
        assert_eq!(ours.len(), expected.len());
        assert_eq!(
            mc_rs_nbt::read_nbt_network(&mut ours.as_slice()).unwrap(),
            mc_rs_nbt::read_nbt_network(&mut expected.as_slice()).unwrap()
        );
    }

    #[test]
    fn equip_nbt_lists_the_slots_of_bds() {
        let bytes = equip_nbt(MobKind::Horse);
        let root = mc_rs_nbt::read_nbt_network(&mut bytes.as_slice()).unwrap();
        let slots = root
            .compound
            .get("slots")
            .and_then(NbtTag::as_list)
            .unwrap();
        assert_eq!(slots.len(), 2);
        let armor = slots[1].as_compound().unwrap();
        assert_eq!(armor.get("slotNumber").and_then(NbtTag::as_int), Some(1));
        let accepted = armor
            .get("acceptedItems")
            .and_then(NbtTag::as_list)
            .unwrap();
        assert_eq!(accepted.len(), 6);
    }
}

//! Objets posés : bateaux, bateaux à coffre, wagonnets, porte-armures. Pose depuis l'objet
//! tenu, coups qui les abîment et les cassent, objet rendu à la casse.
//!
//! BDS 1.26.52.3 : un coup fait baisser l'intégrité (clé 1, 40 au départ) de 10, secoue l'objet
//! (clé 11, 9 puis 0 tick après tick ; clé 12, sens ±1). L'intégrité remonte de 1 par tick de
//! jeu ; il faut donc des coups rapprochés pour casser en survie, un seul suffit en créatif.

use std::net::SocketAddr;

use mc_rs_proto::packets::player::{ItemStack, MetadataValue};

use super::state::{keys, set_meta, types, VEHICLE_INTEGRITY};
use super::Ctx;
use crate::mob_entities::{MobEntity, MobKind};

/// Bois des bateaux, dans l'ordre de leur variante (clé 2) ; peuplier en 10 sur BDS 1.26.70.3 (suite `objets`,
/// `pose-d-entite-poplar_boat`).
const BOAT_WOODS: [&str; 11] = [
    "oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "bamboo", "cherry",
    "pale_oak", "poplar",
];
/// Perte d'intégrité par coup de poing (BDS : 40 → 30). Casse sous zéro, comme Java
/// (`Boat.hurt` : dégâts cumulés au-delà de 40).
const HIT_DAMAGE: i32 = 10;
/// Durée de la secousse après un coup (ticks de jeu).
pub const HURT_TICKS: i32 = 10;

/// Objet posable : espèce et variante (bois du bateau).
pub fn placeable(item: &str) -> Option<(MobKind, i32)> {
    let name = item.strip_prefix("minecraft:")?;
    match name {
        "minecart" => return Some((MobKind::Minecart, 0)),
        "chest_minecart" => return Some((MobKind::ChestMinecart, 0)),
        // Posés sur un rail par BDS 1.26.70.3 comme le wagonnet (suite `objets`, `pose-d-entite-*_minecart`).
        "tnt_minecart" => return Some((MobKind::TntMinecart, 0)),
        "hopper_minecart" => return Some((MobKind::HopperMinecart, 0)),
        "command_block_minecart" => return Some((MobKind::CommandBlockMinecart, 0)),
        "armor_stand" => return Some((MobKind::ArmorStand, 0)),
        _ => {}
    }
    // Coussin : variante de la couleur de teinture de Bedrock (noir 0, rouge 1… blanc 15), relevée sur BDS 1.26.70.3
    // (`objets/pose-d-entite-*_cushion`).
    if let Some(color) = name.strip_suffix("_cushion") {
        let index = super::plan::COLOR_NAMES.iter().position(|c| *c == color)?;
        return Some((MobKind::Cushion, 15 - index as i32));
    }
    for (variant, wood) in BOAT_WOODS.iter().enumerate() {
        let (boat, chest) = if *wood == "bamboo" {
            ("bamboo_raft".to_string(), "bamboo_chest_raft".to_string())
        } else {
            (format!("{wood}_boat"), format!("{wood}_chest_boat"))
        };
        if name == boat {
            return Some((MobKind::Boat, variant as i32));
        }
        if name == chest {
            return Some((MobKind::ChestBoat, variant as i32));
        }
    }
    None
}

/// Bateau ou wagonnet, détruit sans animation de mort.
pub fn is_vehicle(kind: MobKind) -> bool {
    matches!(
        kind,
        MobKind::Boat
            | MobKind::ChestBoat
            | MobKind::Minecart
            | MobKind::ChestMinecart
            | MobKind::TntMinecart
            | MobKind::HopperMinecart
            | MobKind::CommandBlockMinecart
    )
}

/// Ce que lâche un véhicule détruit par des dégâts (`/kill`, `/damage`) : son objet, sauf un bateau
/// tué par `/kill`, puis le contenu de son coffre (BDS 1.26.66.1, `killveh.json`,
/// `chestents5.json`).
pub fn death_drops(
    mob: &mut MobEntity,
    cause: crate::event::entity::DamageCause,
) -> Vec<ItemStack> {
    let boat = matches!(mob.kind, MobKind::Boat | MobKind::ChestBoat);
    let mut drops = Vec::new();
    if !(boat && cause == crate::event::entity::DamageCause::Suicide) {
        drops.extend(item_of(mob).and_then(|n| super::animals::stack(n, 1)));
    }
    drops.extend(super::entity_inventory::take_on_death(mob));
    drops
}

/// Objet rendu quand l'entité casse.
pub fn item_of(mob: &MobEntity) -> Option<&'static str> {
    let variant = super::state::meta_int(&mob.base, keys::VARIANT).unwrap_or(0) as usize;
    let wood = BOAT_WOODS.get(variant).copied().unwrap_or("oak");
    let name = match mob.kind {
        MobKind::Minecart => "minecraft:minecart".to_string(),
        MobKind::ChestMinecart => "minecraft:chest_minecart".to_string(),
        // `/kill` sur BDS 1.26.66.1 : le wagonnet à TNT et celui à entonnoir rendent leur objet, celui à bloc de
        // commande un wagonnet vide (son objet n'existe qu'en créatif).
        MobKind::TntMinecart => "minecraft:tnt_minecart".to_string(),
        MobKind::HopperMinecart => "minecraft:hopper_minecart".to_string(),
        MobKind::CommandBlockMinecart => "minecraft:minecart".to_string(),
        MobKind::ArmorStand => "minecraft:armor_stand".to_string(),
        MobKind::Boat if wood == "bamboo" => "minecraft:bamboo_raft".to_string(),
        MobKind::ChestBoat if wood == "bamboo" => "minecraft:bamboo_chest_raft".to_string(),
        MobKind::Boat => format!("minecraft:{wood}_boat"),
        MobKind::ChestBoat => format!("minecraft:{wood}_chest_boat"),
        _ => return None,
    };
    crate::item_registry::network_id(&name).and_then(crate::item_registry::item_name_by_id)
}

/// Clic sur un bloc avec un objet posable (`movement.rs`) : calcule où poser l'entité.
/// `None` si l'objet tenu n'est pas posable ou si l'endroit ne convient pas (wagonnet hors rail).
pub fn place_request(
    cache: &std::sync::Mutex<crate::world::chunk_cache::ChunkCache>,
    block: [i32; 3],
    face: i32,
    held_id: i32,
    slot: usize,
    player_yaw: f32,
) -> Option<super::PlayerRequest> {
    use crate::world::block_registry::BLOCKS;
    let name = crate::item_registry::item_name_by_id(held_id)?;
    let (kind, _) = placeable(name)?;
    let (dx, dy, dz) = match face {
        0 => (0, -1, 0),
        1 => (0, 1, 0),
        2 => (0, 0, -1),
        3 => (0, 0, 1),
        4 => (-1, 0, 0),
        5 => (1, 0, 0),
        _ => (0, 1, 0),
    };
    let mut cache = cache.lock().ok()?;
    let clicked = BLOCKS
        .name_for(cache.get_block(block[0], block[1], block[2]))
        .unwrap_or("");
    let center = |x: i32, y: i32, z: i32| [x as f32 + 0.5, y as f32, z as f32 + 0.5];
    let position = match kind {
        MobKind::Minecart
        | MobKind::ChestMinecart
        | MobKind::TntMinecart
        | MobKind::HopperMinecart
        | MobKind::CommandBlockMinecart => {
            if !clicked.ends_with("rail") {
                return None;
            }
            center(block[0], block[1], block[2])
        }
        // Sur l'eau, le bateau se pose à la surface du bloc visé.
        MobKind::Boat | MobKind::ChestBoat if clicked.ends_with("water") => {
            center(block[0], block[1] + 1, block[2])
        }
        _ => center(block[0] + dx, block[1] + dy, block[2] + dz),
    };
    // Le bateau regarde dans le sens du joueur, le porte-armure et le coussin lui font face (pas de 45°).
    let yaw = if matches!(kind, MobKind::ArmorStand | MobKind::Cushion) {
        ((player_yaw + 180.0) / 45.0).round() * 45.0
    } else {
        player_yaw
    };
    Some(super::PlayerRequest::PlaceObject {
        item: crate::item_registry::item_name_by_id(held_id)?,
        position,
        yaw,
        slot,
    })
}

/// Pose l'objet tenu (demande venue de `movement.rs`).
pub fn place(
    ctx: &mut Ctx,
    addr: SocketAddr,
    item: &'static str,
    position: [f32; 3],
    yaw: f32,
    slot: usize,
) {
    let Some((kind, variant)) = placeable(item) else {
        return;
    };
    let Some(conn) = ctx.connections.get(&addr) else {
        return;
    };
    // La main a pu changer entre la pose et le traitement.
    if conn.inventory.held_slot as usize != slot {
        return;
    }
    let dimension = conn.current_dimension;
    let mut mob = MobEntity::spawn(kind, position);
    mob.base.dimension = dimension;
    mob.base.yaw = yaw;
    mob.base.head_yaw = yaw;
    mob.base.body_yaw = yaw;
    set_meta(
        &mut mob.base,
        keys::VARIANT,
        types::INT,
        MetadataValue::Int(variant),
    );
    if matches!(kind, MobKind::ArmorStand | MobKind::Cushion) {
        // BDS 1.26.66.1 (`objects2.json`) : LevelEvent 1063 aux pieds pour le porte-armure, puis AddActor et son
        // « spawn », tous deux envoyés par `announce_spawn` (le coussin n'a que ces deux-là, BDS 1.26.70.3).
        if kind == MobKind::ArmorStand {
            let place = mc_rs_proto::packets::world::LevelEvent {
                event_id: mc_rs_proto::packets::world::LevelEvent::SOUND_ARMOR_STAND_PLACE,
                position,
                event_data: 0,
            }
            .encode();
            ctx.send_dimension(
                dimension,
                mc_rs_proto::packets::packet_id::LEVEL_EVENT,
                &place,
            );
        }
        let (targets, packets) = crate::mob_network::announce_spawn(ctx.connections, &mob);
        ctx.mobs.insert(mob);
        for target in targets {
            for (id, bytes) in &packets {
                ctx.send(target, *id, bytes);
            }
        }
    } else {
        ctx.mobs.insert(mob);
    }
    ctx.consume_held(addr, 1);
}

/// Clic gauche sur un objet : secousse, perte d'intégrité, casse. Les métadonnées partent au
/// tick suivant, après la première remontée (BDS : 40 → 31, secousse 9).
pub fn hit(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let creative = !ctx.survival(addr);
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    if mob.kind == MobKind::ArmorStand {
        super::armor_stand::hit(ctx, addr, target);
        return;
    }
    mob.state.integrity -= HIT_DAMAGE;
    mob.state.hurt_ticks = HURT_TICKS;
    // Le sens de la secousse alterne d'un coup à l'autre (BDS : −1 au premier).
    mob.state.hurt_direction = if mob.state.hurt_direction == 1 { -1 } else { 1 };
    if creative || mob.state.integrity < 0 {
        destroy(ctx, target, !creative);
    }
}

/// Retire l'objet : passagers descendus, entité retirée, objet lâché si `drop`.
pub fn destroy(ctx: &mut Ctx, target: u64, drop: bool) {
    let riders: Vec<i64> = ctx
        .mobs
        .get(target)
        .map(|m| m.state.riders.clone())
        .unwrap_or_default();
    for rider in riders {
        if let Some(a) = ctx.player_addr(rider) {
            super::riding::dismount(ctx, a);
        }
    }
    let Some(mut mob) = ctx.mobs.remove(target) else {
        return;
    };
    crate::broadcast_entity_remove_culled(
        ctx.connections,
        ctx.raknet,
        mob.base.entity_unique_id,
        &mob.remove_packet(),
    );
    if !ctx.rule("doEntityDrops") {
        return;
    }
    // Cassé en créatif, le wagonnet à coffre rend quand même son objet, pas le bateau à coffre ; le
    // coffre se vide dans les deux cas, après l'objet (BDS 1.26.66.1, `chestents4.json`).
    if drop || mob.kind == MobKind::ChestMinecart {
        if let Some(stack) = item_of(&mob).and_then(|n| super::animals::stack(n, 1)) {
            ctx.drop_item(mob.base.dimension, mob.base.position, stack);
        }
    }
    for stack in super::entity_inventory::take_on_death(&mut mob) {
        ctx.drop_item(mob.base.dimension, mob.base.position, stack);
    }
}

/// Secousse qui s'arrête et intégrité qui remonte, un pas par tick de jeu ; seules les clés
/// modifiées partent, comme BDS.
pub fn tick(ctx: &mut Ctx) {
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if !COUNTER
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        .is_multiple_of(5)
    {
        return;
    }
    let mut changed: Vec<(u64, Vec<u32>)> = Vec::new();
    for mob in ctx.mobs.all_mut() {
        if mob.kind.category() != crate::mob_entities::MobCategory::Object {
            continue;
        }
        let stand = mob.kind == MobKind::ArmorStand;
        let s = &mut mob.state;
        if s.hurt_ticks == 0 && (stand || s.integrity >= VEHICLE_INTEGRITY) {
            continue;
        }
        let just_hit = s.hurt_ticks == HURT_TICKS;
        s.hurt_ticks = (s.hurt_ticks - 1).max(0);
        // L'intégrité du porte-armure ne remonte pas (clé 1 laissée à −10 par BDS).
        if !stand {
            s.integrity = (s.integrity + 1).min(VEHICLE_INTEGRITY);
        }
        let (integrity, hurt, dir) = (s.integrity, s.hurt_ticks, s.hurt_direction);
        let mut keys_out = Vec::new();
        if set_meta(
            &mut mob.base,
            keys::HURT_TICKS,
            types::INT,
            MetadataValue::Int(hurt),
        ) {
            keys_out.push(keys::HURT_TICKS);
        }
        if set_meta(
            &mut mob.base,
            keys::STRUCTURAL_INTEGRITY,
            types::INT,
            MetadataValue::Int(integrity),
        ) {
            keys_out.insert(0, keys::STRUCTURAL_INTEGRITY);
        }
        if just_hit {
            set_meta(
                &mut mob.base,
                keys::HURT_DIRECTION,
                types::INT,
                MetadataValue::Int(dir),
            );
            keys_out.push(keys::HURT_DIRECTION);
        }
        if !keys_out.is_empty() {
            changed.push((mob.base.entity_runtime_id, keys_out));
        }
    }
    for (id, keys_out) in changed {
        ctx.sync_mob(id, &keys_out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boat_items_round_trip() {
        assert_eq!(placeable("minecraft:birch_boat"), Some((MobKind::Boat, 2)));
        assert_eq!(
            placeable("minecraft:bamboo_chest_raft"),
            Some((MobKind::ChestBoat, 7))
        );
        assert_eq!(
            placeable("minecraft:minecart"),
            Some((MobKind::Minecart, 0))
        );
        assert_eq!(placeable("minecraft:stone"), None);
        let mut boat = MobEntity::spawn(MobKind::Boat, [0.0; 3]);
        set_meta(
            &mut boat.base,
            keys::VARIANT,
            types::INT,
            MetadataValue::Int(2),
        );
        assert_eq!(item_of(&boat), Some("minecraft:birch_boat"));
    }

    #[test]
    fn boat_metadata_matches_bds() {
        let boat = MobEntity::spawn(MobKind::Boat, [0.0; 3]);
        assert_eq!(
            super::super::state::meta_int(&boat.base, keys::STRUCTURAL_INTEGRITY),
            Some(40)
        );
        assert!(boat.base.attributes.is_empty());
        assert_eq!(boat.base.network_position()[1], 0.375);
    }

    #[test]
    fn killed_vehicles_drop_like_bds() {
        use crate::event::entity::DamageCause;
        let apple = super::super::animals::stack("minecraft:apple", 2).unwrap();
        let mut cart = MobEntity::spawn(MobKind::ChestMinecart, [0.0; 3]);
        cart.state.chest_items = vec![ItemStack::AIR, apple.clone()];
        let drops = death_drops(&mut cart, DamageCause::Suicide);
        let names: Vec<_> = drops
            .iter()
            .filter_map(|s| crate::item_registry::item_name_by_id(s.id))
            .collect();
        assert_eq!(names, ["minecraft:chest_minecart", "minecraft:apple"]);

        let mut boat = MobEntity::spawn(MobKind::ChestBoat, [0.0; 3]);
        boat.state.chest_items = vec![apple];
        assert_eq!(death_drops(&mut boat, DamageCause::Suicide).len(), 1);
        let mut boat = MobEntity::spawn(MobKind::Boat, [0.0; 3]);
        assert!(death_drops(&mut boat, DamageCause::Suicide).is_empty());
        assert_eq!(death_drops(&mut boat, DamageCause::EntityAttack).len(), 1);
    }

    #[test]
    fn chest_vehicles_announce_their_container() {
        for (kind, container) in [(MobKind::ChestBoat, 34), (MobKind::ChestMinecart, 10)] {
            let mob = MobEntity::spawn(kind, [0.0; 3]);
            let meta = |key| {
                mob.base
                    .metadata
                    .iter()
                    .find(|(k, _, _)| *k == key)
                    .map(|e| e.2.clone())
            };
            assert_eq!(
                meta(keys::CONTAINER_TYPE),
                Some(MetadataValue::Byte(container))
            );
            assert_eq!(meta(keys::CONTAINER_SIZE), Some(MetadataValue::Int(27)));
        }
    }
}

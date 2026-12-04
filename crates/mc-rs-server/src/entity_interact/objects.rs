//! Objets posés : bateaux, bateaux à coffre, wagonnets, porte-armures. Pose depuis l'objet
//! tenu, coups qui les abîment et les cassent, objet rendu à la casse.
//!
//! BDS 1.26.52.3 : un coup fait baisser l'intégrité (clé 1, 40 au départ), secoue l'objet
//! (clé 11, 9 puis 0 tick après tick ; clé 12, sens ±1) ; trois coups cassent un bateau en
//! survie, un seul en créatif. L'intégrité remonte de 1 par tick de jeu.

use std::net::SocketAddr;

use mc_rs_proto::packets::player::MetadataValue;

use super::state::{keys, set_meta, types, VEHICLE_INTEGRITY};
use super::Ctx;
use crate::mob_entities::{MobEntity, MobKind};

/// Bois des bateaux, dans l'ordre de leur variante (clé 2).
const BOAT_WOODS: [&str; 10] = [
    "oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "bamboo", "cherry",
    "pale_oak",
];
/// Perte d'intégrité par coup : trois coups cassent un bateau neuf (BDS).
const HIT_DAMAGE: i32 = 15;
/// Durée de la secousse après un coup (ticks de jeu).
const HURT_TICKS: i32 = 10;

/// Objet posable : espèce et variante (bois du bateau).
pub fn placeable(item: &str) -> Option<(MobKind, i32)> {
    let name = item.strip_prefix("minecraft:")?;
    match name {
        "minecart" => return Some((MobKind::Minecart, 0)),
        "armor_stand" => return Some((MobKind::ArmorStand, 0)),
        _ => {}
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

/// Objet rendu quand l'entité casse.
pub fn item_of(mob: &MobEntity) -> Option<&'static str> {
    let variant = super::state::meta_int(&mob.base, keys::VARIANT).unwrap_or(0) as usize;
    let wood = BOAT_WOODS.get(variant).copied().unwrap_or("oak");
    let name = match mob.kind {
        MobKind::Minecart => "minecraft:minecart".to_string(),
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
        MobKind::Minecart => {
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
    // Le bateau regarde dans le sens du joueur, le porte-armure lui fait face (pas de 45°).
    let yaw = if kind == MobKind::ArmorStand {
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
    let id = mob.base.entity_runtime_id;
    ctx.mobs.insert(mob);
    ctx.consume_held(addr, 1);
    if kind == MobKind::ArmorStand {
        ctx.mob_sound(id, "mob.armor_stand.place");
    }
}

/// Clic gauche sur un objet : secousse, perte d'intégrité, casse.
pub fn hit(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let creative = !ctx.survival(addr);
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    mob.state.integrity -= HIT_DAMAGE;
    mob.state.hurt_ticks = HURT_TICKS;
    // Le sens de la secousse alterne d'un coup à l'autre.
    mob.state.hurt_direction = if mob.state.hurt_direction == 1 { -1 } else { 1 };
    // Le porte-armure casse en deux coups (6 PV, 3 par coup de poing).
    let broken = creative
        || mob.state.integrity <= 0
        || (mob.kind == MobKind::ArmorStand && mob.state.integrity < -HIT_DAMAGE);
    let (integrity, hurt, dir) = (
        mob.state.integrity,
        mob.state.hurt_ticks,
        mob.state.hurt_direction,
    );
    if !broken {
        set_meta(
            &mut mob.base,
            keys::STRUCTURAL_INTEGRITY,
            types::INT,
            MetadataValue::Int(integrity.max(0)),
        );
        set_meta(
            &mut mob.base,
            keys::HURT_TICKS,
            types::INT,
            MetadataValue::Int(hurt),
        );
        set_meta(
            &mut mob.base,
            keys::HURT_DIRECTION,
            types::INT,
            MetadataValue::Int(dir),
        );
        ctx.sync_mob(target);
        return;
    }
    destroy(ctx, target, !creative);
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
    let Some(mob) = ctx.mobs.remove(target) else {
        return;
    };
    crate::broadcast_entity_remove_culled(
        ctx.connections,
        ctx.raknet,
        mob.base.entity_unique_id,
        &mob.remove_packet(),
    );
    if drop && ctx.rule("doEntityDrops") {
        if let Some(stack) = item_of(&mob).and_then(|n| super::animals::stack(n, 1)) {
            ctx.drop_item(mob.base.position, stack);
        }
    }
}

/// Secousse qui s'arrête et intégrité qui remonte, un pas par tick de jeu.
pub fn tick(ctx: &mut Ctx) {
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if !COUNTER
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        .is_multiple_of(5)
    {
        return;
    }
    let mut changed = Vec::new();
    for mob in ctx.mobs.all_mut() {
        if mob.kind.category() != crate::mob_entities::MobCategory::Object {
            continue;
        }
        let s = &mut mob.state;
        if s.hurt_ticks == 0 && s.integrity >= VEHICLE_INTEGRITY {
            continue;
        }
        s.hurt_ticks = (s.hurt_ticks - 1).max(0);
        s.integrity = (s.integrity + 1).min(VEHICLE_INTEGRITY);
        let (integrity, hurt) = (s.integrity, s.hurt_ticks);
        let mut dirty = set_meta(
            &mut mob.base,
            keys::HURT_TICKS,
            types::INT,
            MetadataValue::Int(hurt),
        );
        if mob.kind != MobKind::ArmorStand {
            dirty |= set_meta(
                &mut mob.base,
                keys::STRUCTURAL_INTEGRITY,
                types::INT,
                MetadataValue::Int(integrity),
            );
        }
        if dirty {
            changed.push(mob.base.entity_runtime_id);
        }
    }
    for id in changed {
        ctx.sync_mob(id);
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
}

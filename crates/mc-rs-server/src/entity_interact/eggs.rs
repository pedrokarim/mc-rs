//! Œufs d'apparition : clic sur un bloc avec un œuf tenu (PMMP `SpawnEgg::onInteractBlock`).
//!
//! Relevé sur BDS 1.26.66.1 (`egg.json` : œufs de vache et de zombie posés sur le sol d'un monde plat, en
//! survie puis en créatif) :
//! - le mob apparaît au centre du bloc voisin de la face cliquée (bloc remplacé + 0,5 ; 0 ; 0,5), regard
//!   tiré au hasard, tangage nul ;
//! - le joueur reçoit un ActorEvent 67 (`ENTITY_SPAWN`, origine 1), puis l'AddActor part avec le son
//!   « spawn » ;
//! - l'œuf est consommé en survie, pas en créatif ;
//! - l'équipement et les propriétés de la définition s'appliquent comme pour `/summon` (zombie armé possible).

use std::net::SocketAddr;

use mc_rs_proto::packets::packet_id;
use rand::Rng;

use super::Ctx;
use crate::mob_entities::{MobEntity, MobKind, SpawnOrigin};

/// Espèce qui sort de l'œuf `item` (`minecraft:cow_spawn_egg` → vache).
pub fn kind_of(item: &str) -> Option<MobKind> {
    crate::spawn_egg_list::entity_for_egg(item).and_then(MobKind::parse)
}

/// Clic sur un bloc avec un œuf (`block_use.rs`) : demande d'apparition au centre du bloc voisin de la face
/// cliquée. `None` si l'objet tenu n'est pas un œuf d'une espèce connue.
// shortcut: œuf sur une cage à monstres (change l'espèce de la cage) et œuf lancé dans l'eau ou dans l'air non traités, à reprendre avec les cages à monstres.
pub fn request(
    block: [i32; 3],
    face: i32,
    held_id: i32,
    slot: usize,
) -> Option<super::PlayerRequest> {
    let kind = kind_of(crate::item_registry::item_name_by_id(held_id)?)?;
    let [dx, dy, dz] = match face {
        0 => [0, -1, 0],
        2 => [0, 0, -1],
        3 => [0, 0, 1],
        4 => [-1, 0, 0],
        5 => [1, 0, 0],
        _ => [0, 1, 0],
    };
    let position = [
        (block[0] + dx) as f32 + 0.5,
        (block[1] + dy) as f32,
        (block[2] + dz) as f32 + 0.5,
    ];
    Some(super::PlayerRequest::SpawnEgg {
        kind,
        position,
        slot,
    })
}

/// Fait sortir le mob de l'œuf tenu (demande venue de `block_use.rs`).
pub fn spawn(ctx: &mut Ctx, addr: SocketAddr, kind: MobKind, position: [f32; 3], slot: usize) {
    let Some(conn) = ctx.connections.get(&addr) else {
        return;
    };
    // La main a pu changer entre le clic et le traitement.
    if conn.inventory.held_slot as usize != slot {
        return;
    }
    let name = crate::station::item_nbt::custom_name(&conn.inventory.slots[slot].item);
    let (dimension, player, cache) = (
        conn.current_dimension,
        conn.entity_runtime_id,
        conn.chunk_cache_handle(),
    );
    // An egg plays `minecraft:entity_spawned`, like `/summon` without an event: BDS 1.26.70.3 gives the villager and
    // the zombie villager from an egg a drawn trade, skin and trade tier (`entites/oeuf-villager`), as summoned ones.
    let mut rng = rand::thread_rng();
    let mut mob = if super::spawn_rolls::summoned_baby(kind, None, &mut rng) {
        MobEntity::spawn_baby(kind, position)
    } else {
        MobEntity::spawn(kind, position)
    };
    mob.base.dimension = dimension;
    if let Ok(cache) = cache.lock() {
        let [x, y, z] = position.map(|v| v.floor() as i32);
        let tags = crate::entity_properties::biome_tags_at(&cache, x, y, z);
        super::villager_life::apply_spawn_event(&mut mob, None, tags, &mut rng);
        mob.spawned_in_world(tags, ctx.server_state.effective_difficulty());
    }
    mob.roll_health();
    let yaw = rng.gen_range(0.0..360.0);
    mob.base.yaw = yaw;
    mob.base.head_yaw = yaw;
    mob.base.body_yaw = yaw;
    if let Some(name) = name {
        // Clé 4 (`NAMETAG`), comme `/summon` avec un nom.
        mob.base.set_metadata(
            4,
            4,
            mc_rs_proto::packets::player::MetadataValue::String(name),
        );
    }
    if let Some(event) = mob.entity_spawn_event(player, SpawnOrigin::SpawnEgg) {
        ctx.send(addr, packet_id::ACTOR_EVENT, &event);
    }
    let (targets, packets) = crate::mob_network::announce_spawn(ctx.connections, &mob);
    ctx.mobs.insert(mob);
    for target in targets {
        for (id, bytes) in &packets {
            ctx.send(target, *id, bytes);
        }
    }
    ctx.consume_held(addr, 1);
}

/// Créature sortie d'un seau (demande venue de `connection/buckets.rs`) : regard à 0 et sans ActorEvent, comme
/// chez BDS 1.26.70.3 (suite `objets`, `seau-*`) ; le cube de soufre arrive sans « spawn ».
pub fn spawn_from_bucket(
    ctx: &mut Ctx,
    addr: SocketAddr,
    kind: MobKind,
    position: [f32; 3],
    spawn_sound: bool,
) {
    let Some(conn) = ctx.connections.get(&addr) else {
        return;
    };
    let (dimension, cache) = (conn.current_dimension, conn.chunk_cache_handle());
    let mut mob = MobEntity::spawn(kind, position);
    mob.base.dimension = dimension;
    if let Ok(cache) = cache.lock() {
        let [x, y, z] = position.map(|v| v.floor() as i32);
        let tags = crate::entity_properties::biome_tags_at(&cache, x, y, z);
        mob.spawned_in_world(tags, ctx.server_state.effective_difficulty());
    }
    mob.roll_health();
    let (targets, mut packets) = crate::mob_network::announce_spawn(ctx.connections, &mob);
    if !spawn_sound {
        packets.retain(|(id, _)| *id != packet_id::LEVEL_SOUND_EVENT);
    }
    ctx.mobs.insert(mob);
    for target in targets {
        for (id, bytes) in &packets {
            ctx.send(target, *id, bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eggs_name_their_species() {
        assert_eq!(kind_of("minecraft:cow_spawn_egg"), Some(MobKind::Cow));
        assert_eq!(kind_of("minecraft:zombie_spawn_egg"), Some(MobKind::Zombie));
        assert_eq!(kind_of("minecraft:cow"), None);
    }

    #[test]
    fn egg_spawns_above_the_clicked_top_face() {
        let held = crate::item_registry::network_id("minecraft:cow_spawn_egg").unwrap();
        let Some(super::super::PlayerRequest::SpawnEgg { position, kind, .. }) =
            request([502, -61, 0], 1, held, 0)
        else {
            panic!("pas de demande");
        };
        assert_eq!(kind, MobKind::Cow);
        assert_eq!(position, [502.5, -60.0, 0.5]);
    }
}

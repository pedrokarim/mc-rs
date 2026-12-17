//! Mob d'un générateur d'épreuve, créé par la boucle principale (`EntityRequest::TrialMob`) : `AddActor` et son
//! `spawn`, puis `trial_spawner.spawn_mob` à sa position, dans cet ordre chez BDS 1.26.70.3. Son identifiant unique
//! entre dans `current_mobs` de la tuile, qui suit sa mort.

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::{packet_id, world::LevelSoundEvent};
use rand::Rng;

use crate::block::world::BlockWorld;
use crate::mob_entities::{MobEntity, MobKind};
use crate::player::world::World;
use crate::world::worlds::Worlds;

/// Mob demandé par un générateur.
#[derive(Debug, Clone)]
pub struct TrialMob {
    pub dimension: i32,
    pub spawner: [i32; 3],
    pub entity: String,
    pub position: [f32; 3],
    pub baby: bool,
}

pub fn spawn(world: &mut World<'_>, worlds: &Worlds, request: TrialMob, difficulty: i32) {
    let Some(kind) = MobKind::parse(&request.entity) else {
        return;
    };
    let mut mob = if request.baby {
        MobEntity::spawn_baby(kind, request.position)
    } else {
        MobEntity::spawn(kind, request.position)
    };
    mob.base.dimension = request.dimension;
    let Ok(mut cache) = worlds.get(request.dimension).lock() else {
        return;
    };
    let [x, y, z] = request.position.map(|v| v.floor() as i32);
    let tags = crate::entity_properties::biome_tags_at(&cache, x, y, z);
    mob.spawned_in_world(tags, difficulty);
    mob.roll_health();
    let yaw = rand::thread_rng().gen_range(0.0..360.0);
    mob.base.yaw = yaw;
    mob.base.head_yaw = yaw;
    mob.base.body_yaw = yaw;
    let unique = mob.base.entity_unique_id;
    let mut w = BlockWorld::new(&mut cache);
    if let Some(be) = w.block_entity_mut(request.spawner) {
        let mut list = match be.extra_nbt.get("current_mobs") {
            Some(NbtTag::List(l)) => l.clone(),
            _ => Vec::new(),
        };
        let mut entry = NbtCompound::new();
        entry.insert("uuid".into(), NbtTag::Long(unique));
        list.push(NbtTag::Compound(entry));
        be.extra_nbt
            .insert("current_mobs".into(), NbtTag::List(list));
    }
    drop(cache);
    let (_, packets) = crate::mob_network::announce_spawn(world.connections, &mob);
    world.mob_entities.insert(mob);
    let sound = LevelSoundEvent::world_sound("trial_spawner.spawn_mob", request.position).encode();
    for (id, bytes) in packets
        .iter()
        .map(|(id, bytes)| (*id, bytes.as_slice()))
        .chain(std::iter::once((
            packet_id::LEVEL_SOUND_EVENT,
            sound.as_slice(),
        )))
    {
        crate::broadcast_entity_packet_culled(world.connections, world.raknet, unique, id, bytes);
    }
}

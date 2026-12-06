//! Effets du combat du dragon (`dragon_fight_manager::DragonFightEffect`) appliqués au monde et aux joueurs :
//! entités, explosions, blocs et paquets. Appelé par la boucle de jeu (tick du combat) et par l'attaque d'un
//! cristal.

use std::collections::HashMap;
use std::net::SocketAddr;

use mc_rs_proto::packets::packet_id;
use mc_rs_raknet::RakNetServer;

use crate::connection::Connection;
use crate::item_entities::ItemEntityManager;
use crate::world::chunk_cache::ChunkCache;
use crate::{
    apply_explosion, apply_mob_damage_broadcast, apply_mob_explosion,
    broadcast_entity_packet_culled, broadcast_entity_remove_culled, broadcast_packet_dim,
};

/// Applique les effets du combat du dragon (`dragon_fight_manager::DragonFightEffect`). `worlds` : le monde de
/// chaque dimension.
#[allow(clippy::too_many_arguments)]
pub fn apply(
    effects: Vec<crate::dragon_fight_manager::DragonFightEffect>,
    dragon_fight: &mut crate::dragon_fight_manager::DragonFightManager,
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut ItemEntityManager,
    passive_entities: &mut crate::passive_entities::PassiveEntityManager,
    mob_entities: &mut crate::mob_entities::MobEntityManager,
    worlds: &dyn Fn(i32) -> std::sync::Arc<std::sync::Mutex<ChunkCache>>,
) {
    for effect in effects {
        use crate::dragon_fight_manager::DragonFightEffect as DE;
        match effect {
            DE::SpawnDragon { position } => {
                let e = mob_entities.spawn(crate::mob_entities::MobKind::EnderDragon, position);
                let rid = e.base.entity_runtime_id;
                mob_entities.set_dimension(rid, 2);
                dragon_fight.on_dragon_spawned(rid, e.base.entity_unique_id);
            }
            DE::SpawnCrystal(crystal) => {
                let rid = crate::player_registry::next_entity_id() as u64;
                dragon_fight.on_crystal_spawned(rid, crystal);
            }
            DE::RemoveCrystal { runtime_id } => {
                let uid = runtime_id as i64;
                let remove = mc_rs_proto::packets::player::RemoveEntity {
                    entity_unique_id: uid,
                }
                .encode();
                broadcast_entity_remove_culled(connections, raknet, uid, &remove);
            }
            DE::Beams(beams) => {
                for (runtime_id, target) in beams {
                    let data = mc_rs_proto::packets::player::SetActorData {
                        runtime_entity_id: runtime_id,
                        metadata: vec![crate::dragon_fight_manager::beam_metadata(target)],
                        tick: 0,
                    }
                    .encode();
                    broadcast_entity_packet_culled(
                        connections,
                        raknet,
                        runtime_id as i64,
                        packet_id::SET_ACTOR_DATA,
                        &data,
                    );
                }
            }
            DE::Explode {
                position,
                power,
                crystal,
                break_blocks,
            } => {
                let explosion = crate::explosion::Explosion {
                    radius: power,
                    break_blocks,
                    ..crate::explosion::Explosion::new(
                        crate::explosion::ExplosionSource::EndCrystal,
                        position,
                    )
                };
                apply_explosion(
                    connections,
                    raknet,
                    item_entities,
                    passive_entities,
                    mob_entities,
                    &worlds(2),
                    explosion,
                    crystal.unwrap_or(0),
                );
            }
            DE::Packet { id, payload } => {
                broadcast_packet_dim(connections, raknet, 2, id, &payload);
            }
            DE::HealDragon { runtime_id } => {
                if let Some(update) = mob_entities.heal(runtime_id, 1.0) {
                    broadcast_packet_dim(
                        connections,
                        raknet,
                        2,
                        packet_id::UPDATE_ATTRIBUTES,
                        &update,
                    );
                }
            }
            DE::DestroyCrystal { runtime_id } => {
                destroy_end_crystal(
                    runtime_id,
                    dragon_fight,
                    connections,
                    raknet,
                    item_entities,
                    passive_entities,
                    mob_entities,
                    worlds,
                );
            }
            DE::Blocks(blocks) => {
                for (position, runtime_id) in blocks {
                    let update = mc_rs_proto::packets::world::UpdateBlock {
                        position,
                        runtime_id,
                        flags: 3,
                        layer: 0,
                    }
                    .encode();
                    broadcast_packet_dim(connections, raknet, 2, packet_id::UPDATE_BLOCK, &update);
                }
            }
        }
    }
}

/// Cristal de l'End détruit par un coup ou par l'explosion d'un autre cristal (`EntityEnderCrystal::attackEntityFrom`
/// de Java 1.12) : celui qui soignait le dragon lui retire 10 points avant l'explosion (BDS 1.26.66.1 : de 200 à
/// 190 points, cause 10), l'interruption éventuelle de la réapparition passe avant l'explosion (portail rallumé),
/// puis le cristal disparaît dans une explosion de puissance 6 qui emporte les cristaux proches au tick suivant.
/// `false` pour un cristal inconnu ou indestructible.
#[allow(clippy::too_many_arguments)]
pub fn destroy_end_crystal(
    runtime_id: u64,
    dragon_fight: &mut crate::dragon_fight_manager::DragonFightManager,
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut ItemEntityManager,
    passive_entities: &mut crate::passive_entities::PassiveEntityManager,
    mob_entities: &mut crate::mob_entities::MobEntityManager,
    worlds: &dyn Fn(i32) -> std::sync::Arc<std::sync::Mutex<ChunkCache>>,
) -> bool {
    let healing = dragon_fight.is_healing_crystal(runtime_id);
    let Some(crystal) = dragon_fight.on_crystal_destroyed(runtime_id) else {
        return false;
    };
    let pending = dragon_fight.take_pending();
    apply(
        pending,
        dragon_fight,
        connections,
        raknet,
        item_entities,
        passive_entities,
        mob_entities,
        worlds,
    );
    if let (true, Some(dragon)) = (healing, dragon_fight.dragon_runtime_id()) {
        apply_mob_damage_broadcast(
            mob_entities,
            connections,
            raknet,
            item_entities,
            dragon,
            crate::dragon_fight_manager::HEALING_CRYSTAL_DAMAGE,
            None,
            crate::event::entity::DamageCause::BlockExplosion,
        );
    }
    let uid = crystal.runtime_id as i64;
    let remove = mc_rs_proto::packets::player::RemoveEntity {
        entity_unique_id: uid,
    }
    .encode();
    broadcast_entity_remove_culled(connections, raknet, uid, &remove);
    // shortcut: l'explosion ne blesse pas les mobs (dragon compris), à brancher avec les dégâts d'explosion des
    // mobs de l'agent `mobs`
    apply_mob_explosion(
        connections,
        raknet,
        item_entities,
        passive_entities,
        mob_entities,
        &worlds(crystal.dimension),
        crate::explosion::ExplosionSource::EndCrystal,
        crystal.runtime_id,
        crystal.position,
    );
    dragon_fight.on_crystal_explosion(
        crystal.position,
        crate::dragon_fight_manager::CRYSTAL_EXPLOSION_POWER,
        crystal.dimension,
    );
    true
}

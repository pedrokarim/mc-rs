//! What the blocks produced during a tick, sent to the players.

use super::*;

/// Ce que `send_block_effects` laisse à la boucle : explosions des entités de blocs (dimension, centre, rayon),
/// blocs musicaux joués (dimension, position), que les allays entendent, et orbes d'XP des blocs cassés
/// (dimension, position, valeur).
pub(crate) struct BlockEffects {
    pub(crate) explosions: Vec<(i32, [f32; 3], f32)>,
    pub(crate) notes: Vec<(i32, [i32; 3])>,
    /// Poissons d'argent sortis des blocs infestés cassés (dimension, bloc).
    pub(crate) silverfish: Vec<(i32, [i32; 3])>,
    /// Mobs des générateurs d'épreuve.
    pub(crate) trial_mobs: Vec<crate::block::trial_spawner::mobs::TrialMob>,
    /// Mobs removed without dying (trial spawner turning ominous).
    pub(crate) discarded_mobs: Vec<i64>,
    /// Ominous item spawners of trial spawners.
    pub(crate) item_spawners: Vec<crate::ominous_item_spawner::Release>,
    pub(crate) orbs: Vec<(i32, [f32; 3], u32)>,
}

/// Envoie aux joueurs de chaque dimension ce que les blocs ont produit (blocs changés, sons, particules) et
/// fait apparaître les drops.
pub(crate) fn send_block_effects(
    worlds: &crate::world::worlds::Worlds,
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut ItemEntityManager,
    projectiles: &mut crate::projectile::ProjectileManager,
    block_entities: &mut crate::block::entities::BlockEntities,
    game_tick: bool,
) -> BlockEffects {
    let mut explosions = Vec::new();
    let mut notes = Vec::new();
    let mut silverfish = Vec::new();
    let mut trial_mobs = Vec::new();
    let mut discarded_mobs = Vec::new();
    let mut item_spawners = Vec::new();
    let mut orbs = Vec::new();
    // Entités de blocs (TNT amorcée, bloc qui tombe) : un pas par tick de jeu, avant l'envoi des effets que leur
    // explosion ou leur arrivée a produits.
    if game_tick {
        let out = block_entities.tick(worlds);
        for b in &out.broadcasts {
            send_to_dimension(connections, raknet, b.dimension, &b.packets);
        }
        // Dégâts aux joueurs : `Connection::take_block_entity_hit` (`connection/health.rs`).
        for hit in &out.hits {
            for conn in connections.values_mut() {
                conn.take_block_entity_hit(hit);
            }
            if let crate::block::entities::Damage::Explosion { center, size, .. } = hit.damage {
                explosions.push((hit.dimension, center, size / 2.0));
            }
        }
    }
    for out in crate::block::server::drain(worlds, game_tick) {
        send_to_dimension_except(connections, raknet, out.dimension, &out.packets, &out.skip);
        for request in out.entities {
            use crate::block::world::EntityRequest;
            // Vitesses des blocs en blocs par tick de jeu, comme celles des objets au sol et des projectiles.
            match request {
                EntityRequest::TakeItem { entity, count } => {
                    if let Some((removed, rest)) = item_entities.take(entity, count) {
                        let remove = removed.remove_packet();
                        broadcast_entity_remove_culled(
                            connections,
                            raknet,
                            removed.entity_unique_id,
                            &remove,
                        );
                        if let Some(rest) = rest {
                            spawn_and_broadcast_item_entity(
                                "hopper",
                                connections,
                                raknet,
                                item_entities,
                                rest,
                            );
                        }
                    }
                }
                EntityRequest::ThrowItem {
                    position,
                    item,
                    motion,
                } => {
                    let spawn = PendingItemEntitySpawn {
                        item,
                        position,
                        velocity: motion,
                        dimension: out.dimension,
                        pickup_delay: crate::item_entities::DEFAULT_PICKUP_DELAY,
                        owner: crate::item_entities::NO_OWNER,
                    };
                    spawn_and_broadcast_item_entity(
                        "dispenser",
                        connections,
                        raknet,
                        item_entities,
                        spawn,
                    );
                }
                EntityRequest::Projectile {
                    kind,
                    position,
                    motion,
                } => {
                    projectiles.launch(crate::projectile::Projectile::from_dispenser(
                        kind,
                        position,
                        motion,
                        out.dimension,
                    ));
                }
                EntityRequest::NoteHeard { position } => notes.push((out.dimension, position)),
                EntityRequest::Silverfish { position } => {
                    silverfish.push((out.dimension, position))
                }
                EntityRequest::TrialMob {
                    spawner,
                    entity,
                    position,
                    baby,
                } => trial_mobs.push(crate::block::trial_spawner::mobs::TrialMob {
                    dimension: out.dimension,
                    spawner,
                    entity,
                    position,
                    baby,
                }),
                EntityRequest::TrialOmen { player, duration } => {
                    if let Some(conn) = connections
                        .values_mut()
                        .find(|c| c.entity_unique_id == player)
                    {
                        conn.receive_trial_omen(duration);
                    }
                }
                EntityRequest::DiscardMob { unique_id } => discarded_mobs.push(unique_id),
                EntityRequest::OminousItemSpawner { position, item } => {
                    item_spawners.push(crate::ominous_item_spawner::Release {
                        unique_id: 0,
                        dimension: out.dimension,
                        position,
                        item,
                    })
                }
                EntityRequest::BeaconEffects {
                    position,
                    radius,
                    effects,
                } => {
                    for conn in connections.values_mut() {
                        conn.receive_beacon_effects(out.dimension, position, radius, &effects);
                    }
                }
                EntityRequest::Explosion(hit) => {
                    for conn in connections.values_mut() {
                        conn.take_block_entity_hit(&hit);
                    }
                    if let crate::block::entities::Damage::Explosion { center, size, .. } =
                        hit.damage
                    {
                        explosions.push((hit.dimension, center, size / 2.0));
                    }
                }
                request => {
                    let spawned = block_entities.spawn(out.dimension, request);
                    send_to_dimension(connections, raknet, spawned.dimension, &spawned.packets);
                }
            }
        }
        for (center, drop) in out.drops {
            spawn_and_broadcast_item_entity(
                "blocks",
                connections,
                raknet,
                item_entities,
                PendingItemEntitySpawn::with_scatter(drop, center).with_dimension(out.dimension),
            );
        }
        for (pos, drop) in out.block_drops {
            spawn_and_broadcast_item_entity(
                "blocks",
                connections,
                raknet,
                item_entities,
                PendingItemEntitySpawn::from_block(drop, pos).with_dimension(out.dimension),
            );
        }
        // XP d'un bloc cassé par un joueur : PMMP `World::dropExperience`, une orbe par part de
        // `ExperienceOrb::splitIntoOrbSizes`, en (x − 0,125 ; y ; z) du bloc chez BDS 1.26.70.3 (`blocs-masse`).
        for (pos, xp) in out.block_xp {
            let position = [pos[0] as f32 - 0.125, pos[1] as f32, pos[2] as f32];
            for size in crate::passive_entities::split_into_orb_sizes(xp) {
                orbs.push((out.dimension, position, size));
            }
        }
    }
    BlockEffects {
        explosions,
        notes,
        silverfish,
        trial_mobs,
        discarded_mobs,
        item_spawners,
        orbs,
    }
}

//! Entities shown to and hidden from each player, and the chunks they keep loaded.

use super::*;

/// Shared batch encoding : les 3 paquets potentiels (Add/Move/Motion) sont
/// encodés UNE SEULE FOIS via `encode_shared_batch` avec Zlib, puis clonés
/// par recipient avant `prepare_for_send` (qui applique l'encryption par-conn).
/// Économise N appels à zlib pour un broadcast à N joueurs.
/// Montre les cristaux de l'End aux joueurs de l'End qui ne les voient pas encore (arrivée, connexion).
pub(crate) fn show_end_crystals(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    crystals: &[crate::dragon_fight_manager::Crystal],
) {
    for crystal in crystals {
        let uid = crystal.runtime_id as i64;
        let mut add = None;
        for (addr, conn) in connections.iter_mut() {
            if !conn.is_in_game()
                || conn.current_dimension != crystal.dimension
                || conn.visible_entities.contains(&uid)
            {
                continue;
            }
            let payload = add.get_or_insert_with(|| {
                mc_rs_proto::packets::player::AddActor {
                    entity_unique_id: uid,
                    entity_runtime_id: crystal.runtime_id,
                    actor_type: "minecraft:ender_crystal".to_string(),
                    position: crystal.position,
                    velocity: [0.0, 0.0, 0.0],
                    pitch: 0.0,
                    yaw: 0.0,
                    head_yaw: 0.0,
                    body_yaw: 0.0,
                    attributes: Vec::new(),
                    metadata: crystal.metadata(),
                    properties: Default::default(),
                    links: Vec::new(),
                }
                .encode()
            });
            conn.visible_entities.insert(uid);
            let pkt = conn.encode_compressed_packet(packet_id::ADD_ACTOR, payload);
            let prep = conn.prepare_for_send(pkt);
            raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, true);
        }
    }
}

/// Dimensions à ticker ce tick : l'overworld (toujours, pour la persistance et le
/// comportement existant) + toute dimension où se trouve au moins un joueur en jeu.
pub(crate) fn active_dimensions(connections: &HashMap<SocketAddr, Connection>) -> Vec<i32> {
    let mut dims = vec![0];
    for c in connections.values() {
        if c.is_in_game() && !dims.contains(&c.current_dimension) {
            dims.push(c.current_dimension);
        }
    }
    dims
}

/// Mouvement d'une entité (MoveActorAbsolute ou MoveActorDelta, identifiant et charge), suivi ou non d'un
/// SetActorMotion.
pub(crate) struct EntityMovementPackets<'a> {
    pub(crate) movement: (u32, &'a [u8]),
    pub(crate) motion: Option<&'a [u8]>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn broadcast_entity_movement_culled(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    add_packet: &[u8],
    add_packet_id: u32,
    packets: EntityMovementPackets,
    entity_unique_id: i64,
    entity_position: [f32; 3],
    entity_dimension: i32,
) {
    // Lots compressés à la demande : la plupart des entités ne sont vues par personne, et l'AddActor ne sert
    // qu'à l'entrée dans la vue.
    let zlib = mc_rs_proto::batch::CompressionAlgorithm::Zlib;
    let mut shared_add: Option<Vec<u8>> = None;
    let mut shared_move: Option<Vec<u8>> = None;
    let mut shared_motion: Option<Vec<u8>> = None;
    // Remove batch encodé en lazy : cas JustLeft est rare.
    let mut shared_remove: Option<Vec<u8>> = None;

    for (addr, conn) in connections.iter_mut() {
        if !conn.is_in_game() {
            continue;
        }
        // Pas de fuite inter-dimension : un joueur ne voit que les entités de SA
        // dimension. Si l'entité est ailleurs, on la retire de sa vue le cas échéant.
        if conn.current_dimension != entity_dimension {
            if conn.visible_entities.remove(&entity_unique_id) {
                let remove_batch = shared_remove.get_or_insert_with(|| {
                    let remove_bytes =
                        mc_rs_proto::packets::player::RemoveEntity { entity_unique_id }.encode();
                    crate::connection::encode_shared_batch(
                        packet_id::REMOVE_ACTOR,
                        &remove_bytes,
                        mc_rs_proto::batch::CompressionAlgorithm::Zlib,
                    )
                });
                let prepared = conn.prepare_for_send(remove_batch.clone());
                raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
            }
            continue;
        }
        let trans = entity_culling::classify_transition(
            &mut conn.visible_entities,
            entity_unique_id,
            entity_position,
            conn.position,
            conn.view_distance,
        );
        match trans {
            entity_culling::VisibilityTransition::StillHidden => continue,
            entity_culling::VisibilityTransition::JustLeft => {
                let remove_batch = shared_remove.get_or_insert_with(|| {
                    let remove_bytes =
                        mc_rs_proto::packets::player::RemoveEntity { entity_unique_id }.encode();
                    crate::connection::encode_shared_batch(
                        packet_id::REMOVE_ACTOR,
                        &remove_bytes,
                        mc_rs_proto::batch::CompressionAlgorithm::Zlib,
                    )
                });
                let prepared = conn.prepare_for_send(remove_batch.clone());
                raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
                continue;
            }
            entity_culling::VisibilityTransition::JustEntered => {
                let add = shared_add
                    .get_or_insert_with(|| {
                        crate::connection::encode_shared_batch(add_packet_id, add_packet, zlib)
                    })
                    .clone();
                let prepared = conn.prepare_for_send(add);
                raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
            }
            entity_culling::VisibilityTransition::StillVisible => {}
        }
        let mv = shared_move
            .get_or_insert_with(|| {
                crate::connection::encode_shared_batch(packets.movement.0, packets.movement.1, zlib)
            })
            .clone();
        let move_prepared = conn.prepare_for_send(mv);
        raknet.send_to_session(addr, move_prepared, Reliability::ReliableOrdered, false);
        if let Some(motion_packet) = packets.motion {
            let motion = shared_motion
                .get_or_insert_with(|| {
                    crate::connection::encode_shared_batch(
                        packet_id::SET_ACTOR_MOTION,
                        motion_packet,
                        zlib,
                    )
                })
                .clone();
            let motion_prepared = conn.prepare_for_send(motion);
            raknet.send_to_session(addr, motion_prepared, Reliability::ReliableOrdered, false);
        }
    }
}

/// Broadcast RemoveActor à tous les joueurs qui voyaient l'entité. Les autres
/// n'ont jamais reçu d'Add, donc le Remove serait un no-op côté client.
///
/// Shared batch encoding : encode une seule fois avec Zlib, clone par recipient.
pub(crate) fn broadcast_entity_remove_culled(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    entity_unique_id: i64,
    remove_bytes: &[u8],
) {
    let shared = crate::connection::encode_shared_batch(
        packet_id::REMOVE_ACTOR,
        remove_bytes,
        mc_rs_proto::batch::CompressionAlgorithm::Zlib,
    );
    for (addr, conn) in connections.iter_mut() {
        if !conn.is_in_game() {
            continue;
        }
        if !conn.visible_entities.remove(&entity_unique_id) {
            continue;
        }
        let prepared = conn.prepare_for_send(shared.clone());
        raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
    }
}

/// Chunks to keep in memory, per dimension: those a player has around them (view distance + 2, the margin
/// beyond which `Connection::order_chunks` forgets them), the 3 × 3 chunks of the Overworld spawn point
/// (PMMP `World::isSpawnChunk`), those holding an entity that does not leave with its chunk (`others`:
/// projectiles other than arrows, primed TNT, falling blocks), and the neighbours of those as of each
/// mob left in the kept chunks (its physics and AI read the blocks around it). Other entities
/// leave with their chunk, written to disk as in BDS (`entity_storage::unload_chunks`).
// A mob whose 3 × 3 neighbouring chunks are not all in memory does nothing (`MobEntityManager::tick`): one
// on the last kept ring no longer loads a chunk on the loop.
pub(crate) fn chunks_in_use(
    connections: &HashMap<SocketAddr, Connection>,
    mobs: &MobEntityManager,
    items: &ItemEntityManager,
    passive: &crate::passive_entities::PassiveEntityManager,
    others: impl Iterator<Item = (i32, [f32; 3])>,
    world_spawn: Option<[f32; 3]>,
) -> [std::collections::HashSet<(i32, i32)>; 3] {
    type InUse = [std::collections::HashSet<(i32, i32)>; 3];
    fn keep(in_use: &mut InUse, dimension: i32, center: (i32, i32), radius: i32) {
        let Some(set) = usize::try_from(dimension)
            .ok()
            .and_then(|d| in_use.get_mut(d))
        else {
            return;
        };
        for cx in center.0 - radius..=center.0 + radius {
            for cz in center.1 - radius..=center.1 + radius {
                set.insert((cx, cz));
            }
        }
    }
    let mut in_use: InUse = Default::default();
    let chunk_of = |p: [f32; 3]| ((p[0].floor() as i32) >> 4, (p[2].floor() as i32) >> 4);
    for c in connections.values() {
        keep(
            &mut in_use,
            c.current_dimension,
            (c.last_chunk_x, c.last_chunk_z),
            c.view_distance + 2,
        );
    }
    let spawn = world_spawn.unwrap_or([0.0; 3]);
    keep(&mut in_use, 0, chunk_of(spawn), 1);
    // Dragon arena, kept while a player is in the End (`dragon_fight_manager::ARENA_RADIUS`).
    if connections.values().any(|c| c.current_dimension == 2) {
        keep(
            &mut in_use,
            2,
            (0, 0),
            crate::dragon_fight_manager::ARENA_RADIUS,
        );
    }
    for mob in mobs.all().filter(|m| !m.saved_with_world()) {
        keep(
            &mut in_use,
            mob.base.dimension,
            chunk_of(mob.base.position),
            1,
        );
    }
    for item in items
        .all()
        .filter(|i| !crate::entity_storage::item_saved_with_world(i))
    {
        keep(&mut in_use, item.dimension, chunk_of(item.position), 1);
    }
    // Projectiles (stuck arrows included), primed TNT and falling blocks from `block::entities`.
    for (dimension, position) in others {
        keep(&mut in_use, dimension, chunk_of(position), 1);
    }
    // Primed TNT and falling blocks have no dimension: kept in all three.
    let unplaced = passive
        .tnt
        .values()
        .map(|t| t.position)
        .chain(passive.falling_blocks.values().map(|f| f.position));
    for position in unplaced {
        for dimension in 0..3 {
            keep(&mut in_use, dimension, chunk_of(position), 1);
        }
    }
    // Neighbours of the mobs in the chunks kept so far, without spreading from one mob to the next.
    let kept: Vec<(i32, (i32, i32))> = mobs
        .all()
        .filter(|m| m.saved_with_world())
        .map(|m| (m.base.dimension, chunk_of(m.base.position)))
        .filter(|(dim, chunk)| {
            usize::try_from(*dim)
                .ok()
                .and_then(|d| in_use.get(d))
                .is_some_and(|set| set.contains(chunk))
        })
        .collect();
    for (dim, chunk) in kept {
        keep(&mut in_use, dim, chunk, 1);
    }
    in_use
}

/// Scan périodique de visibilité des items. Capture les transitions
/// entrée/sortie de vue pour les items immobiles quand un joueur se
/// déplace (les mobs sont suivis à chaque tick de jeu par `mob_network`).
///
/// Pour chaque (joueur, entité), `classify_transition` met à jour
/// `visible_entities` et indique si on doit envoyer Add (JustEntered) ou
/// Remove (JustLeft). Les autres cas (StillHidden, StillVisible) ne génèrent
/// aucun trafic — c'est tout l'intérêt du culling.
pub(crate) fn entity_visibility_scan(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &crate::item_entities::ItemEntityManager,
) {
    // Snapshot des (id, position, shared_add_batch). Le shared_add_batch est
    // le résultat de `encode_shared_batch` — pré-compressé une seule fois pour
    // tous les joueurs qui le recevront via prepare_for_send (qui n'applique
    // que l'encryption par-conn).
    let item_snapshot: Vec<(i64, [f32; 3], i32, Vec<u8>)> = item_entities
        .all()
        .map(|e| {
            let add = e.add_actor_packet();
            let shared = crate::connection::encode_shared_batch(
                packet_id::ADD_ITEM_ACTOR,
                &add,
                mc_rs_proto::batch::CompressionAlgorithm::Zlib,
            );
            (e.entity_unique_id, e.position, e.dimension, shared)
        })
        .collect();
    for (addr, conn) in connections.iter_mut() {
        if !conn.is_in_game() {
            continue;
        }
        scan_for_player(raknet, addr, conn, &item_snapshot);
    }
}

pub(crate) fn scan_for_player(
    raknet: &mut RakNetServer,
    addr: &SocketAddr,
    conn: &mut Connection,
    entities: &[(i64, [f32; 3], i32, Vec<u8>)],
) {
    for (entity_id, entity_pos, entity_dim, shared_add) in entities {
        // Pas de fuite inter-dimension : on ignore les entités d'une autre
        // dimension (et on les retire de la vue si elles y étaient).
        if conn.current_dimension != *entity_dim {
            if conn.visible_entities.remove(entity_id) {
                let remove_bytes = mc_rs_proto::packets::player::RemoveEntity {
                    entity_unique_id: *entity_id,
                }
                .encode();
                let pkt = conn.encode_compressed_packet(packet_id::REMOVE_ACTOR, &remove_bytes);
                let prepared = conn.prepare_for_send(pkt);
                raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
            }
            continue;
        }
        let trans = entity_culling::classify_transition(
            &mut conn.visible_entities,
            *entity_id,
            *entity_pos,
            conn.position,
            conn.view_distance,
        );
        match trans {
            entity_culling::VisibilityTransition::StillHidden
            | entity_culling::VisibilityTransition::StillVisible => continue,
            entity_culling::VisibilityTransition::JustEntered => {
                let prepared = conn.prepare_for_send(shared_add.clone());
                raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
            }
            entity_culling::VisibilityTransition::JustLeft => {
                let remove_bytes = mc_rs_proto::packets::player::RemoveEntity {
                    entity_unique_id: *entity_id,
                }
                .encode();
                let pkt = conn.encode_compressed_packet(packet_id::REMOVE_ACTOR, &remove_bytes);
                let prepared = conn.prepare_for_send(pkt);
                raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
            }
        }
    }
}

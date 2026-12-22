//! Packets sent to the players of a dimension or to those who see an entity.

use super::*;

/// Fait apparaître une orbe d'XP et diffuse son `AddActor` aux joueurs à portée
/// de vue. Utilisé quand un mob est tué par un joueur.
pub(crate) fn spawn_and_broadcast_xp_orb(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    passive_entities: &mut crate::passive_entities::PassiveEntityManager,
    dimension: i32,
    position: [f32; 3],
    xp: u32,
) {
    let uid = crate::player_registry::next_entity_id();
    let mut orb = crate::passive_entities::ExperienceOrbEntity::new(uid, uid as u64, position, xp);
    orb.dimension = dimension;
    broadcast_xp_orb(connections, raknet, passive_entities, orb);
}

/// Orbe de `/summon xp_orb`, sous un identifiant déjà réservé, avec l'élan de départ que lui donne BDS.
pub(crate) fn summon_xp_orb(
    uid: i64,
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    passive_entities: &mut crate::passive_entities::PassiveEntityManager,
    dimension: i32,
    position: [f32; 3],
    xp: u32,
) {
    let mut orb = crate::passive_entities::ExperienceOrbEntity::new(uid, uid as u64, position, xp);
    orb.dimension = dimension;
    orb.motion =
        crate::passive_entities::ExperienceOrbEntity::summon_motion(&mut rand::thread_rng());
    broadcast_xp_orb(connections, raknet, passive_entities, orb);
}

/// Ajoute une orbe d'XP et diffuse son `AddActor` aux joueurs de sa dimension à portée de vue.
pub(crate) fn broadcast_xp_orb(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    passive_entities: &mut crate::passive_entities::PassiveEntityManager,
    orb: crate::passive_entities::ExperienceOrbEntity,
) {
    let (uid, dimension, position) = (orb.entity_unique_id, orb.dimension, orb.position);
    let add_bytes = orb.add_actor_packet();
    passive_entities.spawn_xp_orb(orb);
    for (addr, conn) in connections.iter_mut() {
        if !conn.is_in_game()
            || conn.current_dimension != dimension
            || !entity_culling::is_within_view_for(conn, position)
        {
            continue;
        }
        conn.visible_entities.insert(uid);
        let pkt = conn.encode_compressed_packet(packet_id::ADD_ACTOR, &add_bytes);
        let prepared = conn.prepare_for_send(pkt);
        raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
    }
}

/// Envoie des paquets à tous les joueurs en jeu d'une dimension.
pub(crate) fn send_to_dimension(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    dimension: i32,
    packets: &[(u32, Vec<u8>)],
) {
    for (id, payload) in packets {
        for (addr, conn) in connections.iter_mut() {
            if conn.is_in_game() && conn.current_dimension == dimension {
                let pkt = conn.encode_compressed_packet(*id, payload);
                let prepared = conn.prepare_for_send(pkt);
                raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
            }
        }
    }
}

/// `send_to_dimension`, sauf les paquets (par indice) qu'un joueur a prédits (`block::server::Outgoing::skip`).
pub(crate) fn send_to_dimension_except(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    dimension: i32,
    packets: &[(u32, Vec<u8>)],
    skip: &[(usize, SocketAddr)],
) {
    for (index, (id, payload)) in packets.iter().enumerate() {
        for (addr, conn) in connections.iter_mut() {
            if conn.is_in_game()
                && conn.current_dimension == dimension
                && !skip.contains(&(index, *addr))
            {
                let pkt = conn.encode_compressed_packet(*id, payload);
                let prepared = conn.prepare_for_send(pkt);
                raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
            }
        }
    }
}

pub(crate) fn spawn_and_broadcast_item_entity(
    log_context: &str,
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut ItemEntityManager,
    spawn: PendingItemEntitySpawn,
) {
    let entity = item_entities.spawn(spawn);
    broadcast_new_item_entity(log_context, connections, raknet, &entity);
}

/// AddItemActor of an item that has just appeared, to the players who see it.
pub(crate) fn broadcast_new_item_entity(
    log_context: &str,
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    entity: &crate::item_entities::ItemEntity,
) {
    let add_item_bytes = entity.add_actor_packet();
    info!(
        "[{}] AddItemActor entity prepared: {}",
        log_context,
        entity.debug_summary()
    );
    info!(
        "[{}] AddItemActor body: len={} hex={}",
        log_context,
        add_item_bytes.len(),
        hex_preview(&add_item_bytes, 96)
    );

    let entity_unique_id = entity.entity_unique_id;
    let entity_position = entity.position;
    let entity_dimension = entity.dimension;
    for (other_addr, other_conn) in connections.iter_mut() {
        if !other_conn.is_in_game() || other_conn.current_dimension != entity_dimension {
            continue;
        }
        // Culling : on n'envoie l'AddItemActor qu'aux joueurs qui ont l'entité
        // dans leur rayon de vue. Si hors vue, on ne marque rien — un scan
        // périodique fera entrer l'entité dans la vue plus tard si le joueur
        // s'en approche.
        if !entity_culling::is_within_view_for(other_conn, entity_position) {
            continue;
        }
        other_conn.visible_entities.insert(entity_unique_id);
        let pkt = other_conn.encode_compressed_packet(packet_id::ADD_ITEM_ACTOR, &add_item_bytes);
        info!(
            "[{}] Sending ADD_ITEM_ACTOR to {}: compressed_len={} body_len={}",
            log_context,
            other_addr,
            pkt.len(),
            add_item_bytes.len()
        );
        let prepared = other_conn.prepare_for_send(pkt);
        raknet.send_to_session(other_addr, prepared, Reliability::ReliableOrdered, true);
    }
}

/// Broadcast Move+Motion d'une entité aux joueurs in_game, avec culling :
///
/// - StillHidden : skip
/// - JustEntered : envoie Add (avec `add_packet_id`) puis Move+Motion
/// - StillVisible : envoie Move+Motion
/// - JustLeft : envoie RemoveActor (entity sortie du rayon de vue)
///
/// Diffuse un paquet (déjà encodé en payload) à tous les joueurs en jeu.
/// Utilisé pour les événements globaux (sons, particules d'explosion).
pub(crate) fn broadcast_packet_all(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    packet_id: u32,
    payload: &[u8],
) {
    for (addr, conn) in connections.iter_mut() {
        if conn.is_in_game() {
            let pkt = conn.encode_compressed_packet(packet_id, payload);
            let prep = conn.prepare_for_send(pkt);
            raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, false);
        }
    }
}

/// Diffuse un paquet aux joueurs en jeu d'une dimension (sons, particules, gestes des entités qui y vivent).
pub(crate) fn broadcast_packet_dim(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    dimension: i32,
    packet_id: u32,
    payload: &[u8],
) {
    for (addr, conn) in connections.iter_mut() {
        if conn.is_in_game() && conn.current_dimension == dimension {
            let pkt = conn.encode_compressed_packet(packet_id, payload);
            let prep = conn.prepare_for_send(pkt);
            raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, false);
        }
    }
}

/// Envoie un paquet aux seuls joueurs qui voient l'entité `unique`.
pub(crate) fn broadcast_entity_packet_culled(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    unique: i64,
    id: u32,
    bytes: &[u8],
) {
    for (addr, conn) in connections.iter_mut() {
        if conn.is_in_game() && conn.visible_entities.contains(&unique) {
            let pkt = conn.encode_compressed_packet(id, bytes);
            let prep = conn.prepare_for_send(pkt);
            raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, true);
        }
    }
}

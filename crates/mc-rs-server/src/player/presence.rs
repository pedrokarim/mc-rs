//! Présence des joueurs les uns pour les autres : liste des joueurs (PlayerList) et entité du joueur
//! (AddPlayer, RemoveActor).
//!
//! PMMP : la liste est envoyée en entier à l'arrivée (`NetworkSession::syncPlayerList`), puis tenue à jour
//! (`onPlayerAdded`, `onPlayerRemoved`) ; l'entité d'un joueur est montrée à chaque joueur qui doit la voir
//! (`Player::spawnTo` : vivant, pas spectateur, même monde ; `Human::sendSpawnPacket` : AddPlayer, métadonnées,
//! armure et main secondaire) et retirée quand il ne doit plus la voir (`Entity::despawnFrom`).
//!
//! Avant, l'AddPlayer d'un joueur ne partait qu'aux joueurs déjà présents à son arrivée : un nouvel arrivant
//! ne voyait personne. Ici, chaque joueur garde l'ensemble des joueurs dont il a reçu l'entité
//! ([`SeenPlayers`]) et [`sync`] le rapproche, à chaque tick de jeu, de ceux qu'il doit voir : arrivée, mort,
//! réapparition, spectateur, changement de dimension passent tous par là.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{PlayerList, PlayerListAdd, RemoveEntity};
use mc_rs_proto::packets::tracking::PlayerLocation;
use mc_rs_raknet::protocol::datagram::Reliability;
use mc_rs_raknet::RakNetServer;

use crate::connection::Connection;

/// Entités de joueurs qu'un joueur a reçues.
#[derive(Debug, Default)]
pub struct SeenPlayers {
    /// Identifiants d'entité des joueurs montrés.
    ids: HashSet<u64>,
    /// Dimension du joueur lors du dernier rapprochement : le client oublie les entités en changeant de
    /// dimension.
    dimension: Option<i32>,
}

impl SeenPlayers {
    pub fn sees(&self, entity_runtime_id: u64) -> bool {
        self.ids.contains(&entity_runtime_id)
    }
}

/// Le joueur `subject` doit-il être montré à `viewer` ? PMMP `Player::spawnTo` et `Entity::spawnTo`.
fn should_see(viewer: &Connection, subject: &Connection) -> bool {
    subject.is_in_game()
        && viewer.is_in_game()
        && subject.entity_runtime_id != viewer.entity_runtime_id
        && subject.gamemode != 3
        && !subject.player.despawned_for_viewers
        && subject.current_dimension == viewer.current_dimension
}

/// Entrée de liste d'un joueur (PMMP `PlayerListEntry::createAdditionEntry`), avec sa plateforme et sa couleur
/// comme BDS 1.26.70.3.
pub(crate) fn list_entry(conn: &Connection) -> PlayerListAdd {
    PlayerListAdd {
        uuid: conn.uuid.map(|u| *u.as_bytes()).unwrap_or([0u8; 16]),
        entity_id: conn.entity_unique_id,
        username: conn.display_name.clone().unwrap_or_default(),
        xuid: conn.xuid.clone().unwrap_or_default(),
        platform_chat_id: String::new(),
        build_platform: conn.build_platform,
        skin: conn
            .skin
            .as_ref()
            .map(|s| s.to_serialized())
            .unwrap_or_default(),
        is_teacher: false,
        is_host: false,
        is_subclient: false,
        colour: conn.list_colour,
    }
}

/// Paquets qui montrent un joueur à un autre (PMMP `Human::sendSpawnPacket`).
fn spawn_packets(subject: &Connection) -> Vec<(u32, Vec<u8>)> {
    let mut packets = vec![
        (packet_id::ADD_PLAYER, subject.add_player_packet()),
        (packet_id::SET_ACTOR_DATA, subject.metadata_packet()),
    ];
    // BDS 1.26.70.3 n'envoie pas l'armure d'un joueur qui n'en porte pas (harnais `survie-regles/armure-visible`).
    let bare = subject
        .inventory
        .armor
        .iter()
        .all(|slot| slot.item.is_air());
    packets.extend(
        subject
            .equipment_packets()
            .into_iter()
            .filter(|(id, _)| !(bare && *id == packet_id::MOB_ARMOR_EQUIPMENT)),
    );
    packets
}

fn send(
    raknet: &mut RakNetServer,
    addr: &SocketAddr,
    conn: &mut Connection,
    id: u32,
    payload: &[u8],
) {
    let pkt = conn.encode_compressed_packet(id, payload);
    let prepared = conn.prepare_for_send(pkt);
    raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
}

/// Hauteur des yeux d'un joueur que BDS 1.26.70.3 n'a pas encore placé (32768 + 1,62), celle de son StartGame.
const UNPLACED_EYE_Y: f32 = 32_769.62;

fn player_location(subject: &Connection, position: [f32; 3]) -> Vec<u8> {
    PlayerLocation {
        target_unique_id: subject.entity_unique_id,
        position: Some(position),
    }
    .encode()
}

/// Arrivée d'un joueur : il reçoit la liste des joueurs déjà en jeu (PMMP `syncPlayerList`, sa propre entrée
/// est partie avant l'apparition) et les autres reçoivent son entrée (`onPlayerAdded`). Les entités suivent au
/// prochain [`sync`].
///
/// `PlayerLocation` comme BDS 1.26.70.3 (`paquets-du-client/couleurs-des-joueurs`, huit arrivées) : chaque joueur
/// déjà là reçoit la position du nouveau, pas encore placé (son x et son z, y à 32769,62), et le nouveau reçoit
/// la position des yeux de chacun des autres.
// shortcut: PlayerLocation envoyé à l'arrivée seulement ; BDS en envoie aussi en jeu (position, puis « caché »
// quand un joueur passe dans le Nether, `survie-regles`), règle à relever avec un harnais qui éloigne le
// second joueur et le fait changer de dimension
pub fn on_join(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    addr: SocketAddr,
) {
    let Some(joined) = connections.get(&addr) else {
        return;
    };
    let joined_entry = PlayerList {
        action: 0,
        entries: vec![list_entry(joined)],
    }
    .encode();
    let joined_location = player_location(
        joined,
        [joined.position[0], UNPLACED_EYE_Y, joined.position[2]],
    );
    let others: Vec<PlayerListAdd> = connections
        .iter()
        .filter(|(a, c)| **a != addr && c.is_in_game())
        .map(|(_, c)| list_entry(c))
        .collect();
    let other_locations: Vec<Vec<u8>> = connections
        .iter()
        .filter(|(a, c)| **a != addr && c.is_in_game())
        .map(|(_, c)| player_location(c, c.position))
        .collect();
    if !others.is_empty() {
        let list = PlayerList {
            action: 0,
            entries: others,
        }
        .encode();
        if let Some(conn) = connections.get_mut(&addr) {
            send(raknet, &addr, conn, packet_id::PLAYER_LIST, &list);
            for location in &other_locations {
                send(raknet, &addr, conn, packet_id::PLAYER_LOCATION, location);
            }
        }
    }
    for (other_addr, other) in connections.iter_mut() {
        if *other_addr != addr && other.is_in_game() {
            send(
                raknet,
                other_addr,
                other,
                packet_id::PLAYER_LIST,
                &joined_entry,
            );
            send(
                raknet,
                other_addr,
                other,
                packet_id::PLAYER_LOCATION,
                &joined_location,
            );
        }
    }
}

/// Départ d'un joueur : son entité disparaît tout de suite pour ceux qui la voyaient, et son entrée de la liste
/// pour tous (PMMP `Player::onPostDisconnect` : `despawnFromAll`, `onPlayerRemoved`). À appeler avant de retirer
/// la connexion.
pub fn on_leave(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    addr: SocketAddr,
) {
    let Some(left) = connections.get(&addr) else {
        return;
    };
    if !left.is_in_game() {
        return;
    }
    let runtime_id = left.entity_runtime_id;
    let mut entry = list_entry(left);
    // Retrait : seul l'UUID est écrit (PMMP `PlayerListEntry::createRemovalEntry`).
    entry.skin = Default::default();
    let remove_entry = PlayerList {
        action: 1,
        entries: vec![entry],
    }
    .encode();
    let remove_actor = RemoveEntity {
        entity_unique_id: left.entity_unique_id,
    }
    .encode();
    for (other_addr, other) in connections.iter_mut() {
        if *other_addr == addr || !other.is_in_game() {
            continue;
        }
        if other.seen_players.ids.remove(&runtime_id) {
            send(
                raknet,
                other_addr,
                other,
                packet_id::REMOVE_ACTOR,
                &remove_actor,
            );
        }
        send(
            raknet,
            other_addr,
            other,
            packet_id::PLAYER_LIST,
            &remove_entry,
        );
    }
}

/// Rapproche ce que chaque joueur voit des joueurs qu'il doit voir : AddPlayer (avec métadonnées et équipement)
/// pour ceux qui manquent, RemoveActor pour ceux qui ne doivent plus être vus. Une fois par tick de jeu.
pub fn sync(connections: &mut HashMap<SocketAddr, Connection>, raknet: &mut RakNetServer) {
    // Changement de dimension du spectateur : le client a oublié les entités de l'ancienne.
    for conn in connections.values_mut() {
        if !conn.is_in_game() {
            continue;
        }
        if conn.seen_players.dimension != Some(conn.current_dimension) {
            conn.seen_players.dimension = Some(conn.current_dimension);
            conn.seen_players.ids.clear();
        }
    }
    let addrs: Vec<SocketAddr> = connections.keys().copied().collect();
    let mut to_show: Vec<(SocketAddr, SocketAddr)> = Vec::new();
    let mut to_hide: Vec<(SocketAddr, u64)> = Vec::new();
    for viewer_addr in &addrs {
        let viewer = &connections[viewer_addr];
        if !viewer.is_in_game() {
            continue;
        }
        let mut expected = HashSet::new();
        for subject_addr in &addrs {
            let subject = &connections[subject_addr];
            if should_see(viewer, subject) {
                expected.insert(subject.entity_runtime_id);
                if !viewer.seen_players.sees(subject.entity_runtime_id) {
                    to_show.push((*viewer_addr, *subject_addr));
                }
            }
        }
        for id in &viewer.seen_players.ids {
            if !expected.contains(id) {
                to_hide.push((*viewer_addr, *id));
            }
        }
    }
    for (viewer_addr, id) in to_hide {
        if let Some(viewer) = connections.get_mut(&viewer_addr) {
            viewer.seen_players.ids.remove(&id);
            let remove = RemoveEntity {
                entity_unique_id: crate::player_registry::unique_id_of(id),
            }
            .encode();
            send(
                raknet,
                &viewer_addr,
                viewer,
                packet_id::REMOVE_ACTOR,
                &remove,
            );
        }
    }
    for (viewer_addr, subject_addr) in to_show {
        let Some(subject) = connections.get(&subject_addr) else {
            continue;
        };
        let subject_id = subject.entity_runtime_id;
        let packets = spawn_packets(subject);
        if let Some(viewer) = connections.get_mut(&viewer_addr) {
            viewer.seen_players.ids.insert(subject_id);
            for (id, payload) in &packets {
                send(raknet, &viewer_addr, viewer, *id, payload);
            }
        }
    }
}

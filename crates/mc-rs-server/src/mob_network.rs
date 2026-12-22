//! Mouvement des mobs envoyé aux joueurs, une fois par tick de jeu, comme BDS.
//!
//! Relevé sur BDS 1.26.66.1 (vaches, zombies et creepers invoqués, joueur immobile puis éloigné) :
//! - un seul paquet, MoveActorDelta, qui ne porte que les composantes changées depuis le dernier envoi
//!   (position en flottants, angles en octets) ; aucun SetActorMotion pour un mob ;
//! - un mob immobile n'envoie rien ;
//! - l'intervalle entre deux envois grandit avec la distance au joueur : un tick sous 16 blocs, deux
//!   jusqu'à 32, trois jusqu'à 40, quatre jusqu'à 48, cinq au-delà ; le champ `Ticks` annonce cet
//!   intervalle au client, qui interpole sur cette durée.
//!
//! Tous les mouvements destinés à un joueur partent dans un seul lot compressé par tick, au lieu d'un lot
//! compressé par mob et par paquet.

use std::collections::HashMap;
use std::net::SocketAddr;

use mc_rs_proto::batch;
use mc_rs_proto::codec;
use mc_rs_proto::packets::entity::{EntityLink, SetActorLink};
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{angle_byte, MoveActorDelta, RemoveEntity};
use mc_rs_raknet::protocol::datagram::Reliability;
use mc_rs_raknet::RakNetServer;

use crate::connection::Connection;
use crate::entity::EntityBase;
use crate::entity_culling::{classify_transition, VisibilityTransition};
use crate::entity_interact::mob_riding::announces_pair;
use crate::mob_entities::{MobEntity, MobEntityManager, MobKind};

/// Mob qui vient d'apparaître (`/summon`, œuf d'apparition) : joueurs de sa dimension qui l'ont à portée,
/// qui le comptent désormais parmi leurs entités visibles, et paquets à leur envoyer dans l'ordre de BDS :
/// AddActor, son « spawn », puis attributs et équipement.
pub fn announce_spawn(
    connections: &mut HashMap<SocketAddr, Connection>,
    mob: &MobEntity,
) -> (Vec<SocketAddr>, Vec<(u32, Vec<u8>)>) {
    let unique_id = mob.base.entity_unique_id;
    let targets = connections
        .iter_mut()
        .filter(|(_, conn)| {
            conn.is_in_game()
                && conn.current_dimension == mob.base.dimension
                && crate::entity_culling::is_within_view_for(conn, mob.base.position)
        })
        .map(|(addr, conn)| {
            conn.visible_entities.insert(unique_id);
            *addr
        })
        .collect();
    let mut packets = vec![
        (packet_id::ADD_ACTOR, mob.add_actor_packet()),
        (packet_id::LEVEL_SOUND_EVENT, mob.spawn_sound_packet()),
    ];
    packets.extend(mob.show_packets());
    (targets, packets)
}

/// Écart de position sous lequel une composante n'est pas renvoyée.
const POSITION_EPSILON: f32 = 1.0e-4;

/// Dernier état envoyé d'un mob, et demandes en attente.
#[derive(Debug, Default, Clone)]
pub struct NetState {
    sent: Option<Sent>,
    /// Ticks de jeu depuis le dernier envoi.
    since_sent: u32,
    /// Le prochain envoi est un saut (téléportation de l'enderman) : le client n'interpole pas.
    pub force_move: bool,
}

#[derive(Debug, Clone, Copy)]
struct Sent {
    position: [f32; 3],
    pitch: u8,
    yaw: u8,
    head_yaw: u8,
}

impl Sent {
    fn from_base(base: &EntityBase) -> Self {
        Self {
            position: base.network_position(),
            pitch: angle_byte(base.pitch),
            yaw: angle_byte(base.yaw),
            head_yaw: angle_byte(base.head_yaw),
        }
    }
}

impl NetState {
    /// La position de départ est déjà annoncée par AddActor, même si le mob reste immobile.
    pub fn initialize(&mut self, base: &EntityBase) {
        self.sent.get_or_insert_with(|| Sent::from_base(base));
    }
}

/// Intervalle d'envoi, en ticks de jeu, d'un mob à `distance` blocs du joueur le plus proche.
pub fn update_interval(distance: f32) -> u32 {
    match distance {
        d if d < 16.0 => 1,
        d if d < 32.0 => 2,
        d if d < 40.0 => 3,
        d if d < 48.0 => 4,
        _ => 5,
    }
}

/// Paquet à envoyer pour ce mob à ce tick, ou rien s'il n'a pas bougé ou si son intervalle n'est pas
/// écoulé. Met à jour l'état envoyé.
pub fn next_delta(
    base: &EntityBase,
    state: &mut NetState,
    interval: u32,
) -> Option<MoveActorDelta> {
    state.since_sent = state.since_sent.saturating_add(1);
    if state.sent.is_some() && state.since_sent < interval && !state.force_move {
        return None;
    }
    let now = Sent::from_base(base);
    let position = now.position;
    let changed = |i: usize| match state.sent {
        Some(s) => (s.position[i] - position[i]).abs() > POSITION_EPSILON,
        None => true,
    };
    let (x, y, z) = (changed(0), changed(1), changed(2));
    let (pitch, yaw, head_yaw) = match state.sent {
        Some(s) => (
            s.pitch != now.pitch,
            s.yaw != now.yaw,
            s.head_yaw != now.head_yaw,
        ),
        None => (true, true, true),
    };
    if !(x || y || z || pitch || yaw || head_yaw || state.force_move) {
        return None;
    }
    let force_move = std::mem::take(&mut state.force_move);
    state.sent = Some(now);
    state.since_sent = 0;
    Some(MoveActorDelta {
        runtime_entity_id: base.entity_runtime_id,
        position: [
            x.then_some(position[0]),
            y.then_some(position[1]),
            z.then_some(position[2]),
        ],
        rotation: [
            pitch.then_some(base.pitch),
            yaw.then_some(base.yaw),
            head_yaw.then_some(base.head_yaw),
        ],
        on_ground: base.on_ground,
        force_move,
        force_move_local_entity: false,
        force_completion: false,
        ticks: if force_move { 0 } else { u64::from(interval) },
    })
}

/// Paquets d'un tick pour un joueur, envoyés dans un seul lot.
#[derive(Default)]
struct Outbox {
    packets: Vec<Vec<u8>>,
    mounts: HashMap<i64, MountReveal>,
}

/// Acteurs de la paire qui entrent dans la vue d'un joueur à ce tick.
struct MountReveal {
    links: Vec<EntityLink>,
    horse: Vec<(u32, Vec<u8>)>,
    rider: Vec<(u32, Vec<u8>)>,
}

impl Outbox {
    fn push(&mut self, id: u32, payload: &[u8]) {
        crate::connection::dump_outgoing_packet(id, payload);
        self.packets.push(codec::encode_packet(id, payload));
    }

    fn reveal_mount_actor(&mut self, mob: &MobEntity, add: Vec<u8>, link: &EntityLink) {
        let mount = self
            .mounts
            .entry(link.ridden_unique_id)
            .or_insert_with(|| MountReveal {
                links: Vec::new(),
                horse: Vec::new(),
                rider: Vec::new(),
            });
        if !mount
            .links
            .iter()
            .any(|known| known.rider_unique_id == link.rider_unique_id)
        {
            mount.links.push(link.clone());
        }
        let packets = if mob.base.entity_unique_id == link.ridden_unique_id {
            &mut mount.horse
        } else {
            &mut mount.rider
        };
        packets.push((packet_id::ADD_ACTOR, add));
        packets.extend(mob.show_packets());
    }

    fn publish_mounts(&mut self, visible: &std::collections::HashSet<i64>) {
        for mount in std::mem::take(&mut self.mounts).into_values() {
            // cx-rythme-nuit-base-bds-01 : le cheval précède le zombie, puis le client reçoit le lien.
            for (id, payload) in mount.horse.into_iter().chain(mount.rider) {
                self.push(id, &payload);
            }
            for link in mount.links {
                if visible.contains(&link.ridden_unique_id)
                    && visible.contains(&link.rider_unique_id)
                {
                    self.push(packet_id::SET_ACTOR_LINK, &SetActorLink { link }.encode());
                }
            }
        }
    }
}

/// Envoie le mouvement des mobs de la dimension `dimension` (entrées et sorties de vue comprises), à
/// appeler une fois par tick de jeu.
pub fn broadcast(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    mobs: &mut MobEntityManager,
    dimension: i32,
) {
    let mut outboxes: HashMap<SocketAddr, Outbox> = HashMap::new();
    let mut mount_links = HashMap::new();
    for horse in mobs
        .all()
        .filter(|mob| announces_pair(mob.kind) && mob.base.dimension == dimension)
    {
        for link in &horse.base.links {
            let Ok(rider) = u64::try_from(link.rider_unique_id) else {
                continue;
            };
            if mobs
                .get(rider)
                .is_some_and(|mob| mob.state.vehicle == Some(horse.base.entity_runtime_id))
            {
                mount_links.insert(link.ridden_unique_id, link.clone());
                mount_links.insert(link.rider_unique_id, link.clone());
            }
        }
    }
    for mob in mobs.all_mut() {
        if mob.base.dimension != dimension {
            continue;
        }
        let id = mob.base.entity_unique_id;
        let mount_link = mount_links.get(&id);
        let mut add: Option<Vec<u8>> = None;
        let mut nearest = f32::MAX;
        let mut viewers: Vec<SocketAddr> = Vec::new();
        for (addr, conn) in connections.iter_mut() {
            if !conn.is_in_game() {
                continue;
            }
            if conn.current_dimension != dimension {
                if conn.visible_entities.remove(&id) {
                    let remove = RemoveEntity {
                        entity_unique_id: id,
                    }
                    .encode();
                    outboxes
                        .entry(*addr)
                        .or_default()
                        .push(packet_id::REMOVE_ACTOR, &remove);
                }
                continue;
            }
            match classify_transition(
                &mut conn.visible_entities,
                id,
                mob.base.position,
                conn.position,
                conn.view_distance,
            ) {
                VisibilityTransition::StillHidden => continue,
                VisibilityTransition::JustLeft => {
                    let remove = RemoveEntity {
                        entity_unique_id: id,
                    }
                    .encode();
                    outboxes
                        .entry(*addr)
                        .or_default()
                        .push(packet_id::REMOVE_ACTOR, &remove);
                    continue;
                }
                VisibilityTransition::JustEntered => {
                    let bytes = add.get_or_insert_with(|| mob.add_actor_packet());
                    let outbox = outboxes.entry(*addr).or_default();
                    if let Some(link) = mount_link {
                        outbox.reveal_mount_actor(mob, bytes.clone(), link);
                        continue;
                    }
                    outbox.push(packet_id::ADD_ACTOR, bytes);
                    for (id, payload) in mob.show_packets() {
                        outbox.push(id, &payload);
                    }
                }
                VisibilityTransition::StillVisible => {}
            }
            let feet = conn.feet_position();
            let d = (0..3)
                .map(|i| (feet[i] - mob.base.position[i]).powi(2))
                .sum::<f32>()
                .sqrt();
            nearest = nearest.min(d);
            viewers.push(*addr);
        }
        // Annoncé une fois : les joueurs qui le découvriront ensuite ont ses attributs dans l'AddActor.
        if !viewers.is_empty() {
            mob.fresh = false;
        }
        if viewers.is_empty() {
            continue;
        }
        // shortcut: un seul intervalle par mob, celui du joueur le plus proche ; les joueurs plus loin
        // reçoivent donc plus de paquets que chez BDS, à séparer par joueur si un serveur peuplé le montre.
        // The ender dragon goes out every tick it moves, at any distance, with `Ticks` at 0: 1451 of its 1478
        // MoveActorDelta on BDS 1.26.70.3 (`dragon/vol`), one per tick.
        let dragon = mob.kind == MobKind::EnderDragon;
        let interval = if dragon { 1 } else { update_interval(nearest) };
        let Some(mut delta) = next_delta(&mob.base, &mut mob.net, interval) else {
            continue;
        };
        if dragon {
            delta.ticks = 0;
        }
        // cx-mounted-zombie-ranges-bds-01 : champ Ticks nul près du joueur, sans saut de paquet.
        // shortcut: seuil pris entre 10,39 et 10,62 blocs observés, à affiner par paliers.
        if (mob.kind == MobKind::ZombieHorse || mob.zombie_rider) && nearest < 10.5 {
            delta.ticks = 0;
        }
        let bytes = delta.encode();
        for addr in viewers {
            outboxes
                .entry(addr)
                .or_default()
                .push(packet_id::MOVE_ACTOR_DELTA, &bytes);
        }
    }
    for (addr, mut outbox) in outboxes {
        let Some(conn) = connections.get_mut(&addr) else {
            continue;
        };
        outbox.publish_mounts(&conn.visible_entities);
        let payload = batch::encode_batch(&outbox.packets, conn.compression_algo(), 1);
        let mut raw = Vec::with_capacity(1 + payload.len());
        raw.push(0xFE);
        raw.extend_from_slice(&payload);
        let prepared = conn.prepare_for_send(raw);
        raknet.send_to_session(&addr, prepared, Reliability::ReliableOrdered, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cow() -> EntityBase {
        let mut base = crate::mob_entities::MobEntity::spawn(
            crate::mob_entities::MobKind::Cow,
            [0.5, 64.0, 0.5],
        )
        .base;
        base.on_ground = true;
        base
    }

    #[test]
    fn interval_grows_with_distance_like_bds() {
        assert_eq!(update_interval(5.0), 1);
        assert_eq!(update_interval(20.0), 2);
        assert_eq!(update_interval(35.0), 3);
        assert_eq!(update_interval(45.0), 4);
        assert_eq!(update_interval(60.0), 5);
    }

    #[test]
    fn sends_only_what_changed() {
        let mut base = cow();
        let mut state = NetState::default();
        let first = next_delta(&base, &mut state, 1).expect("premier envoi complet");
        assert!(
            first.position[0].is_some()
                && first.position[1].is_some()
                && first.rotation[2].is_some()
        );
        // Immobile : rien.
        assert!(next_delta(&base, &mut state, 1).is_none());
        // Avance en X seulement.
        base.position[0] += 0.1;
        let d = next_delta(&base, &mut state, 1).expect("mouvement");
        assert!(d.position[0].is_some() && d.position[1].is_none() && d.position[2].is_none());
        assert!(d.rotation[1].is_none());
        assert_eq!(d.ticks, 1);
    }

    #[test]
    fn far_mobs_wait_for_their_interval() {
        let mut base = cow();
        let mut state = NetState::default();
        next_delta(&base, &mut state, 3);
        base.position[0] += 0.1;
        assert!(next_delta(&base, &mut state, 3).is_none());
        assert!(next_delta(&base, &mut state, 3).is_none());
        let d = next_delta(&base, &mut state, 3).expect("troisième tick");
        assert_eq!(d.ticks, 3);
    }

    #[test]
    fn teleport_is_sent_at_once_without_interpolation() {
        let mut base = cow();
        let mut state = NetState::default();
        next_delta(&base, &mut state, 4);
        base.position[0] += 8.0;
        state.force_move = true;
        let d = next_delta(&base, &mut state, 4).expect("saut");
        assert!(d.force_move);
        assert_eq!(d.ticks, 0);
        assert!(!state.force_move);
    }
}

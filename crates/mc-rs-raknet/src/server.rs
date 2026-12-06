use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};

use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tracing::{debug, info, trace};

use crate::consts::*;
use crate::motd::Motd;
use crate::protocol::datagram::Reliability;
use crate::protocol::{id, offline};
use crate::session::{RakNetSession, SessionEvent};
use crate::udp_io::UdpIo;

/// Datagrammes traités d'affilée par `recv_and_process` (RakLib `Server::tickProcessor` : 100).
const RECV_BATCH: usize = 100;

/// Désactive `SIO_UDP_CONNRESET` sur le socket UDP (Windows uniquement).
///
/// Sans ça, recevoir un ICMP "port unreachable" (client fermé/en pause)
/// transforme tous les `recv_from` suivants en `Err(WSAECONNRESET)` →
/// busy-spin du main-loop. Référence : MSDN `SIO_UDP_CONNRESET`, comportement
/// connu de Winsock pour les sockets UDP. No-op sur les autres OS.
#[cfg(windows)]
fn disable_udp_conn_reset(socket: &UdpSocket) {
    use std::os::windows::io::AsRawSocket;

    // SIO_UDP_CONNRESET = _WSAIOW(IOC_VENDOR, 12) = 0x9800000C
    const SIO_UDP_CONNRESET: u32 = 0x9800_000C;

    #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
    type SOCKET = usize;

    extern "system" {
        fn WSAIoctl(
            s: SOCKET,
            dw_io_control_code: u32,
            lpv_in_buffer: *const std::ffi::c_void,
            cb_in_buffer: u32,
            lpv_out_buffer: *mut std::ffi::c_void,
            cb_out_buffer: u32,
            lpcb_bytes_returned: *mut u32,
            lp_overlapped: *mut std::ffi::c_void,
            lp_completion_routine: *mut std::ffi::c_void,
        ) -> i32;
    }

    let handle = socket.as_raw_socket() as SOCKET;
    let mut enable: i32 = 0; // FALSE → désactive le comportement CONNRESET
    let mut bytes_returned: u32 = 0;
    // SAFETY : appel Winsock standard ; `enable` vit toute la durée de l'appel,
    // les pointeurs out sont valides, le socket est ouvert (créé juste avant).
    let ret = unsafe {
        WSAIoctl(
            handle,
            SIO_UDP_CONNRESET,
            &mut enable as *mut i32 as *const std::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
            std::ptr::null_mut(),
            0,
            &mut bytes_returned as *mut u32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ret != 0 {
        tracing::warn!(
            "SIO_UDP_CONNRESET désactivation échouée (WSAIoctl ret={ret}); \
             le serveur reste vulnérable au spin si un client ferme brutalement"
        );
    } else {
        tracing::info!("SIO_UDP_CONNRESET désactivé (anti-spin Windows UDP)");
    }
}

#[cfg(not(windows))]
fn disable_udp_conn_reset(_socket: &UdpSocket) {}

/// Transport par lequel un pair est arrivé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeerTransport {
    RakNet,
    /// NetherNet (WebRTC, sous DTLS) : comme BDS, le serveur envoie `ServerToClientHandshake` sans
    /// chiffrer ensuite les batchs. `identity_key` est la clé publique (DER, base64) qui a signé les
    /// empreintes DTLS de l'offre : le Login doit porter la même (gophertunnel `publicKeyConn`).
    NetherNet {
        identity_key: String,
    },
}

/// A connected peer that the consumer can interact with.
pub struct RakNetPeer {
    pub addr: SocketAddr,
    pub event_rx: mpsc::UnboundedReceiver<SessionEvent>,
    pub transport: PeerTransport,
}

impl RakNetPeer {
    /// Receive the next event from this peer (connected, packet, disconnected).
    pub async fn recv(&mut self) -> Option<SessionEvent> {
        self.event_rx.recv().await
    }
}

/// Paquet qui n'est pas du RakNet, reçu d'une adresse sans session (RakLib `rawPacketFilters`, par
/// lequel PocketMine-MP sert Query sur le port du jeu) : la réponse rendue part par le même socket.
pub type RawPacketHandler = Arc<dyn Fn(&[u8], SocketAddr) -> Option<Vec<u8>> + Send + Sync>;

/// The RakNet server — manages UDP socket and all sessions.
pub struct RakNetServer {
    io: UdpIo,
    server_guid: i64,
    /// Partagé avec la signalisation NetherNet, qui répond `GET /v1/join` avec les mêmes valeurs.
    motd: Arc<RwLock<Motd>>,
    sessions: HashMap<SocketAddr, RakNetSession>,
    /// Pairs d'un autre transport (NetherNet) : leurs paquets partent dans ce canal au lieu d'une
    /// session RakNet. Retirés quand le transport ferme le canal.
    external: HashMap<SocketAddr, mpsc::UnboundedSender<Vec<u8>>>,
    pending_peers: Vec<RakNetPeer>,
    raw_handler: Option<RawPacketHandler>,
}

impl RakNetServer {
    /// Bind the RakNet server to the given address.
    pub async fn bind(addr: SocketAddr, motd: Motd, server_guid: i64) -> std::io::Result<Self> {
        let socket = UdpSocket::bind(addr).await?;
        // Fix Windows critique : sans ceci, quand un client se met en pause
        // ou ferme brutalement, le `send_to` suivant vers son port mort
        // déclenche un ICMP "port unreachable" qui fait échouer TOUS les
        // `recv_from` suivants avec WSAECONNRESET (os error 10054), en
        // boucle → `recv_and_process` spin → le `tick_timer` est affamé →
        // serveur figé à 100 % CPU (process vivant, plus aucun tick). On
        // désactive ce comportement via SIO_UDP_CONNRESET = false.
        disable_udp_conn_reset(&socket);
        info!("RakNet server listening on {}", addr);
        Ok(Self {
            io: UdpIo::start(socket),
            server_guid,
            motd: Arc::new(RwLock::new(motd)),
            sessions: HashMap::new(),
            external: HashMap::new(),
            pending_peers: Vec::new(),
            raw_handler: None,
        })
    }

    /// Branche le traitement des paquets qui ne sont pas du RakNet (voir [`RawPacketHandler`]).
    pub fn set_raw_handler(&mut self, handler: RawPacketHandler) {
        self.raw_handler = Some(handler);
    }

    /// Take a newly connected peer (if any).
    pub fn accept(&mut self) -> Option<RakNetPeer> {
        self.pending_peers.pop()
    }

    /// Attend un datagramme puis traite aussi ceux déjà arrivés, jusqu'à 100 d'affilée, comme RakLib
    /// (`Server::tickProcessor`). Faux si la tâche de lecture du socket s'est arrêtée.
    pub async fn recv_and_process(&mut self) -> bool {
        let Some((data, addr)) = self.io.recv().await else {
            tracing::error!("Lecture du socket UDP arrêtée : plus aucun datagramme reçu");
            return std::future::pending().await;
        };
        self.handle_packet(&data, addr);
        for _ in 1..RECV_BATCH {
            let Some((data, addr)) = self.io.try_recv() else {
                break;
            };
            self.handle_packet(&data, addr);
        }
        true
    }

    /// Tick all sessions (flush ACKs, send pending, check timeouts).
    pub fn tick_sessions(&mut self) {
        let mut disconnected = Vec::new();

        for (addr, session) in &mut self.sessions {
            session.tick();
            if session.is_disconnected() {
                disconnected.push(*addr);
            }
        }

        for addr in disconnected {
            self.sessions.remove(&addr);
            debug!("Session removed: {}", addr);
        }
        self.external.retain(|_, outbound| !outbound.is_closed());
    }

    /// Ajoute un pair arrivé par un autre transport : il sort ensuite de `accept` comme un pair
    /// RakNet, et `send_to_session` lui envoie ses paquets par `outbound`. Refusé (`false`) si
    /// l'adresse est déjà celle d'un pair.
    pub fn attach_peer(
        &mut self,
        addr: SocketAddr,
        outbound: mpsc::UnboundedSender<Vec<u8>>,
        event_rx: mpsc::UnboundedReceiver<SessionEvent>,
        transport: PeerTransport,
    ) -> bool {
        if self.sessions.contains_key(&addr) || self.external.contains_key(&addr) {
            return false;
        }
        self.external.insert(addr, outbound);
        self.pending_peers.push(RakNetPeer {
            addr,
            event_rx,
            transport,
        });
        true
    }

    /// Send a payload to a specific session.
    pub fn send_to_session(
        &mut self,
        addr: &SocketAddr,
        payload: Vec<u8>,
        reliability: Reliability,
        immediate: bool,
    ) {
        if let Some(session) = self.sessions.get_mut(addr) {
            session.send_payload(payload, reliability, immediate);
        } else if let Some(outbound) = self.external.get(addr) {
            let _ = outbound.send(payload);
        }
    }

    fn handle_packet(&mut self, packet: &[u8], addr: SocketAddr) {
        let packet_id = packet[0];
        trace!(
            "Received 0x{:02X} ({} bytes) from {}",
            packet_id,
            packet.len(),
            addr
        );

        match packet_id {
            id::UNCONNECTED_PING | id::UNCONNECTED_PING_OPEN => {
                self.handle_unconnected_ping(packet, addr);
            }
            id::OPEN_CONNECTION_REQUEST_1 => {
                self.handle_open_connection_request_1(packet, addr);
            }
            id::OPEN_CONNECTION_REQUEST_2 => {
                self.handle_open_connection_request_2(packet, addr);
            }
            _ if id::is_ack(packet_id) || id::is_nack(packet_id) || id::is_datagram(packet_id) => {
                if let Some(session) = self.sessions.get_mut(&addr) {
                    session.handle_raw_packet(packet);
                } else {
                    self.handle_raw(packet, addr);
                }
            }
            _ => self.handle_raw(packet, addr),
        }
    }

    /// Comme RakLib : un paquet d'une adresse sans session, qui n'est pas un paquet hors connexion de
    /// RakNet, va au traitement brut (Query commence par `FE FD`, que RakNet lirait comme un ACK).
    fn handle_raw(&self, packet: &[u8], addr: SocketAddr) {
        let reply = self.raw_handler.as_ref().and_then(|h| h(packet, addr));
        match reply {
            Some(reply) => self.io.send(reply, addr),
            None => trace!("Unknown packet 0x{:02X} from {}", packet[0], addr),
        }
    }

    fn handle_unconnected_ping(&self, packet: &[u8], addr: SocketAddr) {
        let Some((send_time, _)) = offline::decode_unconnected_ping(packet) else {
            return;
        };
        let motd_string = self.motd().to_string_payload();
        // Ping broadcast fire 1/s/interface → trop bruyant même en debug. Muted.
        let pong = offline::encode_unconnected_pong(send_time, self.server_guid, &motd_string);
        self.io.send(pong, addr);
    }

    fn handle_open_connection_request_1(&self, packet: &[u8], addr: SocketAddr) {
        let Some((protocol, mtu_size)) = offline::decode_open_connection_request_1(packet) else {
            return;
        };

        debug!(
            "OpenConnectionRequest1 from {}: protocol={}, mtu={}",
            addr, protocol, mtu_size
        );

        if protocol != RAKNET_PROTOCOL_VERSION {
            let reply = offline::encode_incompatible_protocol(self.server_guid);
            self.io.send(reply, addr);
            return;
        }

        let reply_mtu = mtu_size.min(MAX_MTU_SIZE);
        let reply = offline::encode_open_connection_reply_1(self.server_guid, reply_mtu);
        self.io.send(reply, addr);
    }

    fn handle_open_connection_request_2(&mut self, packet: &[u8], addr: SocketAddr) {
        let Some((_, mtu_size, client_guid)) = offline::decode_open_connection_request_2(packet)
        else {
            return;
        };

        let mtu = mtu_size.clamp(MIN_MTU_SIZE, MAX_MTU_SIZE);

        debug!(
            "OpenConnectionRequest2 from {}: mtu={}, guid={}",
            addr, mtu, client_guid
        );

        let reply = offline::encode_open_connection_reply_2(self.server_guid, &addr, mtu);
        self.io.send(reply, addr);

        // Create session with event channel
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let session =
            RakNetSession::new(addr, client_guid, mtu, self.io.outbound.clone(), event_tx);

        info!(
            "Session created for {} (guid={}, mtu={})",
            addr, client_guid, mtu
        );
        self.sessions.insert(addr, session);

        // Create peer for the consumer
        self.pending_peers.push(RakNetPeer {
            addr,
            event_rx,
            transport: PeerTransport::RakNet,
        });
    }

    /// Update the MOTD.
    pub fn set_motd(&mut self, motd: Motd) {
        *self.motd.write().unwrap_or_else(|e| e.into_inner()) = motd;
    }

    /// MOTD courant (réponse aux pings).
    pub fn motd(&self) -> Motd {
        self.motd.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// MOTD partagé, pour un autre transport qui annonce le serveur (NetherNet `GET /v1/join`).
    pub fn motd_handle(&self) -> Arc<RwLock<Motd>> {
        Arc::clone(&self.motd)
    }

    /// Nombre de pairs actifs, tous transports confondus.
    pub fn session_count(&self) -> usize {
        self.sessions.len() + self.external.len()
    }
}

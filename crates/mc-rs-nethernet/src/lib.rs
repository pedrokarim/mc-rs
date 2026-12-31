//! NetherNet : transport WebRTC du jeu depuis Bedrock 1.26.50 (seul transport de BDS 1.26.66).
//!
//! Spécification : `NetherNetOnboardingGuide.md` des docs Mojang (tag v1.26.65). Implémentations de
//! référence : go-nethernet (paquets racine et `endpoint`) et dragonfly (`server/listener.go`).
//!
//! - Signalisation HTTP sur le port TCP du serveur, comme BDS : `GET /v1/join` dit que NetherNet est
//!   servi, `POST /v1/join/{networkId}` reçoit l'offre SDP complète et rend la réponse complète
//!   (candidats compris, sans trickle ICE).
//! - Une connexion WebRTC par joueur : le client ouvre `ReliableDataChannel` (ordonné, fiable) et
//!   `UnreliableDataChannel` (non ordonné, sans retransmission).
//! - Les messages portent l'octet de découpage du § 6.1 ([`framing`]). Dessous, les mêmes batchs de
//!   jeu qu'en RakNet, sans l'octet `0xFE` (go-nethernet `BatchHeader` vide) et sans chiffrement du
//!   jeu : BDS 1.26.66.1 envoie bien `ServerToClientHandshake`, puis n'applique pas la clé (le bot
//!   gophertunnel, qui ne chiffre ni ne déchiffre en NetherNet, joue avec lui). Ce crate rend au
//!   serveur des batchs préfixés de `0xFE`, comme RakNet, et retire cet octet à l'envoi.
//! - L'assertion d'identité de l'offre est exigée (go-nethernet `AllowAnonymous` faux par défaut) :
//!   sa clé doit être celle du Login, faute de chiffrement du jeu pour lier les deux.

pub mod discovery;
pub mod framing;
pub mod identity;
mod interfaces;
pub mod sdp;

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use bytes::Bytes;
use mc_rs_raknet::motd::Motd;
use mc_rs_raknet::SessionEvent;
use tokio::sync::{mpsc, Notify};
use tracing::{debug, info, warn};
use webrtc::api::setting_engine::{SctpMaxMessageSize, SettingEngine};
use webrtc::api::{APIBuilder, API};
use webrtc::data_channel::data_channel_message::DataChannelMessage;
use webrtc::data_channel::RTCDataChannel;
use webrtc::ice::mdns::MulticastDnsMode;
use webrtc::ice::network_type::NetworkType;
use webrtc::ice::udp_mux::{UDPMuxDefault, UDPMuxParams};
use webrtc::ice::udp_network::UDPNetwork;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState;
use webrtc::peer_connection::policy::bundle_policy::RTCBundlePolicy;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::peer_connection::RTCPeerConnection;

use crate::framing::{Reassembler, MAX_MESSAGE_SIZE};
use crate::identity::OperatorIdentity;
pub use crate::sdp::PublicAddress;

/// Délai pour réunir les candidats ICE de la réponse (go-nethernet : 15 s pour toute la négociation).
const GATHER_TIMEOUT: Duration = Duration::from_secs(10);
/// Délai entre la réponse et l'ouverture des deux canaux par le client (go-nethernet `ConnContext`).
const CHANNELS_TIMEOUT: Duration = Duration::from_secs(15);
/// Taille de message SCTP supposée quand l'offre n'annonce pas `a=max-message-size` (RFC 8841).
const DEFAULT_MAX_MESSAGE_SIZE: usize = 65_536;

/// Cibles de journal des bibliothèques WebRTC : elles écrivent chaque changement d'état d'une
/// connexion (`info`) et des avertissements à chaque fermeture normale (`warn`).
pub const LOG_TARGETS: &[&str] = &[
    "webrtc",
    "webrtc_ice",
    "webrtc_sctp",
    "webrtc_data",
    "webrtc_srtp",
    "webrtc_mdns",
    "webrtc_util",
    "dtls",
    "sdp",
    "interceptor",
];

const RELIABLE_LABEL: &str = "ReliableDataChannel";
const UNRELIABLE_LABEL: &str = "UnreliableDataChannel";

/// Réglages de la section `[nethernet]` de `server.toml`.
#[derive(Debug, Clone)]
pub struct NetherNetConfig {
    /// Adresse TCP de la signalisation HTTP : le port du serveur, comme BDS.
    pub http_addr: SocketAddr,
    /// Port UDP partagé par toutes les connexions WebRTC ; `0` laisse le système choisir un port par
    /// connexion (BDS sans `server-udp-ports`).
    pub udp_port: u16,
    /// Adresse publique redirigée vers `udp_port` par un NAT, annoncée à la place des adresses de
    /// l'hôte (BDS : `server-udp-ports` en `public:local` ou `IP:public:local`). Exige `udp_port`.
    pub public_address: Option<PublicAddress>,
    /// Clé d'opérateur (PEM), créée au premier démarrage.
    pub key_file: PathBuf,
    /// Domaine montré au joueur à la première connexion en HTTP clair (`self` chez BDS).
    pub domain: String,
}

/// Connexion WebRTC établie, prête à devenir un pair du serveur.
pub struct NetherNetPeer {
    /// Adresse UDP du client sur la paire de candidats choisie par ICE.
    pub addr: SocketAddr,
    /// `NetworkID` du client (chemin de `POST /v1/join/{networkId}`).
    pub network_id: String,
    /// Clé publique (DER, base64) qui a signé les empreintes DTLS de l'offre.
    pub identity_key: String,
    /// Batchs à envoyer, préfixés de `0xFE`.
    pub outbound: mpsc::UnboundedSender<Vec<u8>>,
    /// Batchs reçus (préfixés de `0xFE`) et fin de connexion.
    pub events: mpsc::UnboundedReceiver<SessionEvent>,
}

/// Serveur NetherNet : signalisation HTTP et connexions WebRTC.
pub struct NetherNetServer {
    incoming: mpsc::UnboundedReceiver<NetherNetPeer>,
    saved: identity::SavedIdentity,
    identity_fingerprint: String,
    key_created: bool,
}

struct Shared {
    /// Réglages WebRTC communs ; chaque connexion y ajoute les adresses de la machine.
    settings: SettingEngine,
    identity: Arc<OperatorIdentity>,
    public_address: Option<PublicAddress>,
    motd: Arc<RwLock<Motd>>,
    incoming: mpsc::UnboundedSender<NetherNetPeer>,
}

impl Shared {
    /// API WebRTC d'une connexion : les réglages communs et les adresses de la machine relevées à
    /// cet instant.
    fn api(&self) -> API {
        let mut settings = self.settings.clone();
        if let Some(net) = interfaces::local_network() {
            settings.set_vnet(Some(Arc::new(net)));
        }
        APIBuilder::new().with_setting_engine(settings).build()
    }
}

impl NetherNetServer {
    /// Ouvre la signalisation HTTP et, si `udp_port` n'est pas nul, le port UDP partagé.
    /// `motd` est celui du serveur RakNet : `GET /v1/join` en rend les mêmes valeurs.
    pub async fn start(config: NetherNetConfig, motd: Arc<RwLock<Motd>>) -> std::io::Result<Self> {
        if config.public_address.is_some() && config.udp_port == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "une adresse publique exige un port UDP fixe (udp_port)",
            ));
        }
        let (identity, key_created) =
            OperatorIdentity::load_or_create(&config.key_file, &config.domain)?;
        let identity = Arc::new(identity);
        let saved = identity::SavedIdentity::new(config.key_file.clone(), identity.clone());
        let identity_fingerprint = identity.public_key_sha256();

        // DTLS (rustls) a besoin d'un fournisseur de cryptographie pour tout le processus : le
        // panel web en active un autre (aws-lc-rs), rustls ne choisit alors plus seul. Sans effet si
        // un fournisseur est déjà installé.
        let _ = rustls::crypto::ring::default_provider().install_default();

        let mut settings = SettingEngine::default();
        settings.set_ice_multicast_dns_mode(MulticastDnsMode::Disabled);
        // IPv4 et IPv6, comme BDS 1.26.66.1 qui annonce aussi les adresses IPv6 globales de la
        // machine (adresses IPv6 lues par [`interfaces::local_network`] sous Windows).
        // shortcut: port UDP partagé (udp_port) en IPv4 seulement ; le multiplexeur de webrtc-ice
        // 0.17.3 donne une seule Conn à tous les candidats, un paquet IPv6 y est attribué à un candidat
        // IPv4 et la poignée de main DTLS échoue (essai du 2026-12-05, socket double pile comme deux
        // sockets). À reprendre quand webrtc-rs aura un multiplexeur par famille (webrtc 0.21, `rtc`).
        settings.set_network_types(if config.udp_port == 0 {
            vec![NetworkType::Udp4, NetworkType::Udp6]
        } else {
            vec![NetworkType::Udp4]
        });
        // Adresses locales au lien (169.254.0.0/16, fe80::/10) : pas de socket sans numéro
        // d'interface, juste un avertissement par connexion. BDS ne les annonce pas non plus.
        settings.set_ip_filter(Box::new(|ip: IpAddr| match ip {
            IpAddr::V4(v4) => !v4.is_link_local(),
            IpAddr::V6(v6) => !v6.is_unicast_link_local(),
        }));
        settings.set_sctp_max_message_size_can_receive(MAX_MESSAGE_SIZE as u32);
        settings.set_sctp_max_message_size_can_send(SctpMaxMessageSize::Bounded(
            MAX_MESSAGE_SIZE as u32,
        ));
        // Ni STUN ni TURN, comme BDS 1.26.66.1 et le guide Mojang (§ 2, § 6) : derrière un NAT,
        // l'adresse publique vient de la configuration (`public_address`) et remplace les candidats
        // de l'hôte dans la réponse ([`sdp::publish_candidates`]).
        if config.udp_port != 0 {
            let socket =
                tokio::net::UdpSocket::bind((IpAddr::from([0, 0, 0, 0]), config.udp_port)).await?;
            settings.set_udp_network(UDPNetwork::Muxed(UDPMuxDefault::new(UDPMuxParams::new(
                socket,
            ))));
        }

        let listener = tokio::net::TcpListener::bind(config.http_addr).await?;
        let (incoming_tx, incoming) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared {
            settings,
            identity,
            public_address: config.public_address,
            motd,
            incoming: incoming_tx,
        });
        let app = Router::new()
            .route("/v1/join", get(join_status))
            .route("/v1/join/:network_id", post(join_offer))
            .with_state(shared);
        tokio::spawn(async move {
            if let Err(e) = axum::serve(listener, app).await {
                warn!("Signalisation NetherNet arrêtée : {e}");
            }
        });
        Ok(Self {
            incoming,
            saved,
            identity_fingerprint,
            key_created,
        })
    }

    /// Prochaine connexion établie.
    pub async fn accept(&mut self) -> Option<NetherNetPeer> {
        self.incoming.recv().await
    }

    pub fn saved_identity(&self) -> identity::SavedIdentity {
        self.saved.clone()
    }

    /// Empreinte SHA-256 de la clé d'opérateur, que le client montre au joueur à la première
    /// connexion en HTTP clair.
    pub fn identity_fingerprint(&self) -> &str {
        &self.identity_fingerprint
    }

    /// Vrai si la clé d'opérateur vient d'être créée (premier démarrage).
    pub fn key_created(&self) -> bool {
        self.key_created
    }
}

/// `GET /v1/join` : statut 200 et description du serveur (guide Mojang § 4).
async fn join_status(State(shared): State<Arc<Shared>>) -> Response {
    let motd = shared
        .motd
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let body = serde_json::json!({
        "name": motd.name,
        "protocol": motd.protocol_version,
        "version": motd.version_string,
        "level": motd.world_name,
        "players": motd.online_players,
        "maxPlayers": motd.max_players,
        "gameType": motd.game_type(),
    });
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CONNECTION, "close"),
        ],
        body.to_string(),
    )
        .into_response()
}

/// `POST /v1/join/{networkId}` : offre SDP complète, réponse SDP complète (guide Mojang § 4).
/// Le client n'envoie qu'une requête et ne réessaie pas : un refus de l'assertion d'identité se
/// répond par un code NetherNet, tout autre échec par un statut d'erreur avec le motif en texte.
async fn join_offer(
    State(shared): State<Arc<Shared>>,
    Path(network_id): Path<String>,
    offer: String,
) -> Response {
    match negotiate(&shared, network_id.clone(), offer).await {
        Ok(answer) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/sdp"),
                (header::CONNECTION, "close"),
            ],
            answer,
        )
            .into_response(),
        Err(Refusal::Code(code, reason)) => {
            warn!("NetherNet : offre de {network_id} refusée (code {code}) : {reason}");
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "application/sdp"),
                    (header::CONNECTION, "close"),
                ],
                code.to_string(),
            )
                .into_response()
        }
        Err(Refusal::Status(status, reason)) => {
            warn!("NetherNet : offre de {network_id} refusée : {reason}");
            (
                status,
                [
                    (header::CONTENT_TYPE, "text/plain"),
                    (header::CONNECTION, "close"),
                ],
                reason,
            )
                .into_response()
        }
    }
}

/// Code d'erreur NetherNet d'une assertion d'identité refusée (go-nethernet
/// `ErrorCodeIdentityNotAllowed`).
const ERROR_CODE_IDENTITY_NOT_ALLOWED: u32 = 37;

/// Refus d'une offre, et le motif écrit au journal.
enum Refusal {
    /// Statut 200, `application/sdp`, corps : le code en décimal. BDS 1.26.66.1 répond ainsi `37`
    /// à une offre sans `a=identity`, illisible, ou dont les empreintes signées ne correspondent
    /// pas (go-nethernet lit ce corps comme un code d'erreur).
    Code(u32, String),
    /// Statut d'erreur HTTP, motif en texte.
    Status(StatusCode, String),
}

async fn negotiate(
    shared: &Arc<Shared>,
    network_id: String,
    offer: String,
) -> Result<String, Refusal> {
    let bad = |m: String| Refusal::Status(StatusCode::BAD_REQUEST, m);
    let internal = |m: String| Refusal::Status(StatusCode::INTERNAL_SERVER_ERROR, m);
    // Corps vide : même statut et même texte que BDS 1.26.66.1.
    if offer.trim().is_empty() {
        return Err(bad("Missing SDP offer in request body".into()));
    }

    // Politique du serveur pour une offre sans assertion (guide Mojang § 5.1, « Missing
    // Assertions ») : refusée, comme BDS et go-nethernet par défaut.
    let not_allowed = |m: String| Refusal::Code(ERROR_CODE_IDENTITY_NOT_ALLOWED, m);
    let identity_key = sdp::session_attribute(&offer, "identity")
        .ok_or_else(|| not_allowed("missing a=identity".to_string()))
        .and_then(|value| {
            identity::verify_offer(value, &sdp::fingerprints(&offer))
                .map_err(|e| not_allowed(format!("identity: {e}")))
        })?;
    let max_message_size = sdp::attribute(&offer, "max-message-size")
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(DEFAULT_MAX_MESSAGE_SIZE)
        .min(MAX_MESSAGE_SIZE);

    let pc = Arc::new(
        shared
            .api()
            .new_peer_connection(RTCConfiguration {
                bundle_policy: RTCBundlePolicy::MaxBundle,
                ..Default::default()
            })
            .await
            .map_err(|e| internal(format!("peer connection: {e}")))?,
    );
    let link = Link::new();
    register_channels(&pc, &link);
    trace_states(&pc, &network_id);

    let result = async {
        let remote = RTCSessionDescription::offer(sdp::strip_identity(&offer))
            .map_err(|e| bad(format!("offer: {e}")))?;
        pc.set_remote_description(remote)
            .await
            .map_err(|e| bad(format!("offer: {e}")))?;
        let answer = pc
            .create_answer(None)
            .await
            .map_err(|e| internal(format!("answer: {e}")))?;
        let mut gathered = pc.gathering_complete_promise().await;
        pc.set_local_description(answer)
            .await
            .map_err(|e| internal(format!("answer: {e}")))?;
        tokio::time::timeout(GATHER_TIMEOUT, gathered.recv())
            .await
            .map_err(|_| internal("ICE gathering timed out".into()))?;
        let local = pc
            .local_description()
            .await
            .ok_or_else(|| internal("no local description".into()))?;
        let mut answer = sdp::uppercase_fingerprints(&local.sdp);
        if let Some(public) = shared.public_address {
            answer = sdp::publish_candidates(&answer, public);
        }
        let attribute = shared
            .identity
            .answer_attribute(&sdp::fingerprints(&answer));
        debug!(
            "NetherNet : {network_id}, candidats de l'offre [{}], de la réponse [{}]",
            sdp::candidates(&offer).join(" | "),
            sdp::candidates(&answer).join(" | ")
        );
        Ok::<_, Refusal>(sdp::insert_identity(&answer, &attribute))
    }
    .await;

    match result {
        Ok(answer) => {
            let shared = Arc::clone(shared);
            tokio::spawn(establish(
                shared,
                pc,
                link,
                network_id,
                identity_key,
                max_message_size,
            ));
            Ok(answer)
        }
        Err(e) => {
            let _ = pc.close().await;
            Err(e)
        }
    }
}

/// État partagé entre les rappels WebRTC d'une connexion.
struct Link {
    reliable: Mutex<Option<Arc<RTCDataChannel>>>,
    opened: AtomicU8,
    channels_ready: Notify,
    /// Fin de connexion, signalée une seule fois au serveur.
    closed: AtomicBool,
    closed_notify: Notify,
    events: mpsc::UnboundedSender<SessionEvent>,
    events_rx: Mutex<Option<mpsc::UnboundedReceiver<SessionEvent>>>,
}

impl Link {
    fn new() -> Arc<Self> {
        let (events, events_rx) = mpsc::unbounded_channel();
        Arc::new(Self {
            reliable: Mutex::new(None),
            opened: AtomicU8::new(0),
            channels_ready: Notify::new(),
            closed: AtomicBool::new(false),
            closed_notify: Notify::new(),
            events,
            events_rx: Mutex::new(Some(events_rx)),
        })
    }

    fn close(&self, reason: &str) {
        if !self.closed.swap(true, Ordering::SeqCst) {
            debug!("NetherNet : connexion fermée ({reason})");
            let _ = self.events.send(SessionEvent::Disconnected);
            self.closed_notify.notify_waiters();
            self.channels_ready.notify_waiters();
        }
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }
}

/// Journal (`debug`) des états ICE et DTLS et de la paire de candidats choisie : sans eux, une connexion
/// qui n'ouvre pas ses canaux ne dit pas où elle s'est arrêtée (39-NETHERNET.md).
fn trace_states(pc: &Arc<RTCPeerConnection>, network_id: &str) {
    let id = network_id.to_string();
    pc.on_ice_connection_state_change(Box::new(move |state| {
        debug!("NetherNet : {id}, ICE {state}");
        Box::pin(async {})
    }));
    let id = network_id.to_string();
    pc.dtls_transport().on_state_change(Box::new(move |state| {
        debug!("NetherNet : {id}, DTLS {state}");
        Box::pin(async {})
    }));
    let id = network_id.to_string();
    pc.sctp()
        .transport()
        .ice_transport()
        .on_selected_candidate_pair_change(Box::new(move |pair| {
            debug!("NetherNet : {id}, paire ICE {pair}");
            Box::pin(async {})
        }));
}

/// Accepte les deux canaux ouverts par le client (go-nethernet `MessageReliability.Valid`) et
/// branche leurs messages sur le réassemblage.
fn register_channels(pc: &Arc<RTCPeerConnection>, link: &Arc<Link>) {
    let state_link = Arc::clone(link);
    pc.on_peer_connection_state_change(Box::new(move |state| {
        if matches!(
            state,
            RTCPeerConnectionState::Failed | RTCPeerConnectionState::Closed
        ) {
            state_link.close(&format!("état {state}"));
        }
        Box::pin(async {})
    }));

    let link = Arc::clone(link);
    pc.on_data_channel(Box::new(move |channel: Arc<RTCDataChannel>| {
        let link = Arc::clone(&link);
        Box::pin(async move {
            let reliable = match channel.label() {
                RELIABLE_LABEL if channel.ordered() && channel.max_retransmits().is_none() => true,
                UNRELIABLE_LABEL if !channel.ordered() && channel.max_retransmits() == Some(0) => {
                    false
                }
                other => {
                    link.close(&format!("canal inattendu « {other} »"));
                    return;
                }
            };
            if reliable {
                *link.reliable.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some(Arc::clone(&channel));
            }

            let open_link = Arc::clone(&link);
            channel.on_open(Box::new(move || {
                if open_link.opened.fetch_add(1, Ordering::SeqCst) + 1 == 2 {
                    open_link.channels_ready.notify_waiters();
                }
                Box::pin(async {})
            }));

            let close_link = Arc::clone(&link);
            let label = channel.label().to_string();
            channel.on_close(Box::new(move || {
                close_link.close(&format!("canal {label} fermé"));
                Box::pin(async {})
            }));

            let message_link = Arc::clone(&link);
            let reassembler = Mutex::new(Reassembler::default());
            channel.on_message(Box::new(move |message: DataChannelMessage| {
                let done = reassembler
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(&message.data, reliable);
                match done {
                    Ok(Some(batch)) => {
                        let mut packet = Vec::with_capacity(batch.len() + 1);
                        packet.push(0xFE);
                        packet.extend_from_slice(&batch);
                        let _ = message_link.events.send(SessionEvent::Packet(packet));
                    }
                    Ok(None) => {}
                    Err(e) => message_link.close(&format!("message invalide : {e:?}")),
                }
                Box::pin(async {})
            }));
        })
    }));
}

/// Attend l'ouverture des deux canaux, puis remet la connexion au serveur et envoie ses batchs.
async fn establish(
    shared: Arc<Shared>,
    pc: Arc<RTCPeerConnection>,
    link: Arc<Link>,
    network_id: String,
    identity_key: String,
    max_message_size: usize,
) {
    let ready = async {
        loop {
            let notified = link.channels_ready.notified();
            if link.opened.load(Ordering::SeqCst) >= 2 || link.is_closed() {
                break;
            }
            notified.await;
        }
    };
    if tokio::time::timeout(CHANNELS_TIMEOUT, ready).await.is_err() || link.is_closed() {
        warn!("NetherNet : {network_id} n'a pas ouvert ses canaux de données");
        let _ = pc.close().await;
        return;
    }
    let reliable = link
        .reliable
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let Some(reliable) = reliable else {
        let _ = pc.close().await;
        return;
    };
    let addr = pc
        .sctp()
        .transport()
        .ice_transport()
        .get_selected_candidate_pair()
        .await
        .and_then(|pair| {
            let ip: IpAddr = pair.remote.address.parse().ok()?;
            Some(SocketAddr::new(ip, pair.remote.port))
        });
    let Some(addr) = addr else {
        warn!("NetherNet : {network_id} sans paire de candidats ICE");
        let _ = pc.close().await;
        return;
    };
    let Some(events) = link
        .events_rx
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
    else {
        return;
    };
    info!("NetherNet : {network_id} connecté depuis {addr}");
    let (outbound, mut outbound_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    if shared
        .incoming
        .send(NetherNetPeer {
            addr,
            network_id,
            identity_key,
            outbound,
            events,
        })
        .is_err()
    {
        let _ = pc.close().await;
        return;
    }

    loop {
        // Le `Notified` créé avant le test reçoit une fermeture survenue entre les deux.
        let closed = link.closed_notify.notified();
        if link.is_closed() {
            break;
        }
        let batch = tokio::select! {
            batch = outbound_rx.recv() => batch,
            _ = closed => None,
        };
        let Some(batch) = batch else { break };
        // Le serveur écrit des batchs RakNet : NetherNet n'a pas l'octet 0xFE.
        let payload = batch.strip_prefix(&[0xFE]).unwrap_or(&batch);
        let Some(messages) = framing::segment(payload, max_message_size) else {
            warn!(
                "NetherNet : batch de {} octets trop grand pour 255 fragments",
                payload.len()
            );
            continue;
        };
        let mut failed = false;
        for message in messages {
            if let Err(e) = reliable.send(&Bytes::from(message)).await {
                link.close(&format!("envoi : {e}"));
                failed = true;
                break;
            }
        }
        if failed {
            break;
        }
    }
    link.close("fin de l'envoi");
    let _ = pc.close().await;
}

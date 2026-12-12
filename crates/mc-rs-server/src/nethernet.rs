//! Branchement du transport NetherNet (crate `mc-rs-nethernet`) sur la boucle du serveur.
//!
//! Une connexion WebRTC établie devient un pair comme un autre : `RakNetServer::attach_peer` lui
//! donne une place dans la table des pairs, la boucle l'accepte avec les pairs RakNet et tous les
//! envois (`send_to_session`) passent par son canal.

use std::net::SocketAddr;

use mc_rs_nethernet::{NetherNetConfig, NetherNetPeer, NetherNetServer, PublicAddress};
use mc_rs_raknet::{PeerTransport, RakNetServer};
use tracing::{info, warn};

use crate::config::ServerConfig;

/// Démarre la signalisation sur le port TCP du serveur. Un échec (port pris, clé illisible) laisse
/// le serveur en RakNet seul.
pub async fn start(config: &ServerConfig, raknet: &RakNetServer) -> Option<NetherNetServer> {
    let section = &config.nethernet;
    if !section.enabled {
        return None;
    }
    let public_address =
        (section.public_ip.is_some() || section.public_port != 0).then_some(PublicAddress {
            ip: section.public_ip,
            port: if section.public_port != 0 {
                section.public_port
            } else {
                section.udp_port
            },
        });
    let settings = NetherNetConfig {
        http_addr: SocketAddr::from(([0, 0, 0, 0], config.server.port)),
        udp_port: section.udp_port,
        public_address,
        key_file: section.key_file.clone().into(),
        domain: section.domain.clone(),
    };
    if section.lan_visibility {
        let port = section.lan_discovery_port;
        let accepts_self_signed_auth = !config.server.online_mode;
        match mc_rs_nethernet::discovery::serve(
            port,
            raknet.motd_handle(),
            accepts_self_signed_auth,
        )
        .await
        {
            Ok(()) => info!("NetherNet : découverte LAN sur le port UDP {port}"),
            Err(e) => warn!("NetherNet : découverte LAN sur le port UDP {port} impossible : {e}"),
        }
    }
    match NetherNetServer::start(settings, raknet.motd_handle()).await {
        Ok(server) => {
            if server.key_created() {
                info!(
                    "NetherNet : clé d'opérateur créée dans {}",
                    section.key_file
                );
            }
            info!(
                "NetherNet : signalisation HTTP sur le port TCP {}, UDP {} ; empreinte de la clé \
                 d'opérateur (SHA-256) {}",
                config.server.port,
                match (section.udp_port, public_address) {
                    (0, _) => "éphémère".to_string(),
                    (port, None) => port.to_string(),
                    (
                        port,
                        Some(PublicAddress {
                            ip: Some(ip),
                            port: public,
                        }),
                    ) => {
                        format!("{port} (annoncé en {})", SocketAddr::new(ip, public))
                    }
                    (
                        port,
                        Some(PublicAddress {
                            ip: None,
                            port: public,
                        }),
                    ) => {
                        format!("{port} (annoncé en port {public})")
                    }
                },
                server.identity_fingerprint()
            );
            Some(server)
        }
        Err(e) => {
            warn!("NetherNet désactivé : {e}");
            None
        }
    }
}

/// Prochaine connexion établie ; ne rend jamais la main sans serveur NetherNet.
pub async fn accept(server: &mut Option<NetherNetServer>) -> Option<NetherNetPeer> {
    match server.as_mut() {
        Some(server) => server.accept().await,
        None => std::future::pending().await,
    }
}

/// Inscrit la connexion parmi les pairs ; la boucle l'accepte au tour suivant.
pub fn attach(raknet: &mut RakNetServer, peer: NetherNetPeer) {
    let addr = peer.addr;
    let transport = PeerTransport::NetherNet {
        identity_key: peer.identity_key,
    };
    if !raknet.attach_peer(addr, peer.outbound, peer.events, transport) {
        warn!(
            "NetherNet : {} refusé, l'adresse {addr} est déjà celle d'un pair",
            peer.network_id
        );
    }
}

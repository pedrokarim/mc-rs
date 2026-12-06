//! Query (GameSpy 4), porté de PocketMine-MP (`network/query/QueryHandler.php`, `QueryInfo.php`).
//!
//! Comme PocketMine-MP, Query répond sur le port du jeu : RakNet passe à [`QueryHandler::handle`] les paquets
//! `FE FD` des adresses sans session. Un port distinct ouvre un socket à part
//! (`DedicatedQueryNetworkInterface`). BDS n'a pas de Query.
//!
//! Format :
//!   client → serveur : `FE FD` + type (u8) + session (u32 BE) + [jeton (i32 BE) + [4 octets : stat longue]]
//!   serveur → client : type (u8) + session (u32 BE) + charge
//!
//! Type 9 : poignée de main, le serveur rend un jeton (entier en ASCII, terminé par un zéro).
//! Type 0 : statistiques, courtes, ou longues si quatre octets suivent le jeton.

use std::collections::HashMap;
use std::net::{SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const MAGIC_HEADER: [u8; 2] = [0xfe, 0xfd];
const HANDSHAKE: u8 = 9;
const STATISTICS: u8 = 0;

/// Durée de vie d'un jeton. PocketMine-MP dérive le jeton de l'adresse et d'un secret qu'il ne renouvelle
/// jamais (`regenerateToken` n'a pas d'appelant) ; mc-rs tire un jeton par adresse et l'oublie au bout d'une
/// minute.
const TOKEN_TTL: Duration = Duration::from_secs(60);

/// Ce que Query annonce, lu à chaque demande (`QueryInfo`).
#[derive(Clone)]
pub struct QueryStatus {
    pub motd: String,
    /// `SMP` en survie ou en aventure, `CMP` sinon.
    pub gametype: String,
    pub map: String,
    pub num_players: u32,
    pub max_players: u32,
    pub host_port: u16,
    pub host_ip: String,
    pub player_names: Vec<String>,
    pub plugins: String,
    pub server_engine: String,
    pub whitelist: bool,
    pub version: String,
}

/// Type de partie annoncé pour un mode de jeu (`QueryInfo::__construct`).
pub fn gametype(gamemode: i32) -> &'static str {
    if gamemode == 0 || gamemode == 2 {
        "SMP"
    } else {
        "CMP"
    }
}

type StatusFn = Box<dyn Fn() -> QueryStatus + Send + Sync>;

/// Réponses Query, partagées entre RakNet et un éventuel socket à part.
pub struct QueryHandler {
    tokens: Mutex<HashMap<SocketAddr, (i32, Instant)>>,
    status: StatusFn,
}

impl QueryHandler {
    pub fn new(status: impl Fn() -> QueryStatus + Send + Sync + 'static) -> Self {
        Self {
            tokens: Mutex::new(HashMap::new()),
            status: Box::new(status),
        }
    }

    /// Réponse à un paquet reçu de `peer`, ou `None` s'il n'est pas pour Query ou porte un mauvais jeton.
    pub fn handle(&self, packet: &[u8], peer: SocketAddr) -> Option<Vec<u8>> {
        if packet.len() < 7 || packet[0..2] != MAGIC_HEADER {
            return None;
        }
        let packet_type = packet[2];
        let session = &packet[3..7];
        match packet_type {
            HANDSHAKE => {
                let token = (rand::random::<i32>() & 0x7FFF_FFFF).max(1);
                let now = Instant::now();
                let mut tokens = self.tokens.lock().ok()?;
                tokens.retain(|_, (_, issued)| now.duration_since(*issued) < TOKEN_TTL);
                tokens.insert(peer, (token, now));
                let mut reply = vec![HANDSHAKE];
                reply.extend_from_slice(session);
                reply.extend_from_slice(token.to_string().as_bytes());
                reply.push(0);
                Some(reply)
            }
            STATISTICS => {
                let token = i32::from_be_bytes(packet.get(7..11)?.try_into().ok()?);
                let valid = self
                    .tokens
                    .lock()
                    .ok()?
                    .get(&peer)
                    .is_some_and(|(t, issued)| *t == token && issued.elapsed() < TOKEN_TTL);
                if !valid {
                    return None;
                }
                let status = (self.status)();
                let mut reply = vec![STATISTICS];
                reply.extend_from_slice(session);
                // Quatre octets après le jeton : statistiques longues (`QueryHandler::handle`).
                if packet.len() - 11 == 4 {
                    reply.extend_from_slice(&long_query(&status));
                } else {
                    reply.extend_from_slice(&short_query(&status));
                }
                Some(reply)
            }
            _ => None,
        }
    }
}

/// `QueryInfo::getLongQuery`.
fn long_query(st: &QueryStatus) -> Vec<u8> {
    let plugins = if st.plugins.is_empty() {
        st.server_engine.clone()
    } else {
        format!("{}: {}", st.server_engine, st.plugins)
    };
    let num_players = st.num_players.to_string();
    let max_players = st.max_players.to_string();
    let host_port = st.host_port.to_string();
    let pairs: [(&str, &[u8]); 13] = [
        ("splitnum", &[0x80]),
        ("hostname", st.motd.as_bytes()),
        ("gametype", st.gametype.as_bytes()),
        ("game_id", b"MINECRAFTPE"),
        ("version", st.version.as_bytes()),
        ("server_engine", st.server_engine.as_bytes()),
        ("plugins", plugins.as_bytes()),
        ("map", st.map.as_bytes()),
        ("numplayers", num_players.as_bytes()),
        ("maxplayers", max_players.as_bytes()),
        ("whitelist", if st.whitelist { b"on" } else { b"off" }),
        ("hostip", st.host_ip.as_bytes()),
        ("hostport", host_port.as_bytes()),
    ];
    let mut out = Vec::with_capacity(256);
    for (key, value) in pairs {
        out.extend_from_slice(key.as_bytes());
        out.push(0);
        out.extend_from_slice(value);
        out.push(0);
    }
    out.extend_from_slice(b"\x00\x01player_\x00\x00");
    for name in &st.player_names {
        out.extend_from_slice(name.as_bytes());
        out.push(0);
    }
    out.push(0);
    out
}

/// `QueryInfo::getShortQuery`.
fn short_query(st: &QueryStatus) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    for field in [
        st.motd.as_str(),
        st.gametype.as_str(),
        st.map.as_str(),
        &st.num_players.to_string(),
        &st.max_players.to_string(),
    ] {
        out.extend_from_slice(field.as_bytes());
        out.push(0);
    }
    out.extend_from_slice(&st.host_port.to_le_bytes());
    out.extend_from_slice(st.host_ip.as_bytes());
    out.push(0);
    out
}

/// Socket à part, pour un port Query différent de celui du jeu (`DedicatedQueryNetworkInterface`).
pub fn start_dedicated(bind_addr: &str, handler: Arc<QueryHandler>) -> std::io::Result<()> {
    let socket = UdpSocket::bind(bind_addr)?;
    std::thread::spawn(move || {
        let mut buf = [0u8; 1500];
        loop {
            let Ok((n, peer)) = socket.recv_from(&mut buf) else {
                continue;
            };
            if let Some(reply) = handler.handle(&buf[..n], peer) {
                let _ = socket.send_to(&reply, peer);
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status() -> QueryStatus {
        QueryStatus {
            motd: "MC-RS".into(),
            gametype: "SMP".into(),
            map: "world".into(),
            num_players: 1,
            max_players: 20,
            host_port: 19132,
            host_ip: "0.0.0.0".into(),
            player_names: vec!["Steve".into()],
            plugins: String::new(),
            server_engine: "MC-RS".into(),
            whitelist: false,
            version: "1.26.60".into(),
        }
    }

    fn handshake(handler: &QueryHandler, peer: SocketAddr) -> i32 {
        let reply = handler
            .handle(&[0xfe, 0xfd, 9, 0, 0, 0, 7], peer)
            .expect("poignée de main");
        assert_eq!(&reply[..5], &[9, 0, 0, 0, 7]);
        let text = std::str::from_utf8(&reply[5..reply.len() - 1]).unwrap();
        text.parse().unwrap()
    }

    #[test]
    fn short_and_long_statistics_follow_pmmp() {
        let handler = QueryHandler::new(status);
        let peer: SocketAddr = "127.0.0.1:5000".parse().unwrap();
        let token = handshake(&handler, peer);
        let mut request = vec![0xfe, 0xfd, 0, 0, 0, 0, 7];
        request.extend_from_slice(&token.to_be_bytes());
        let short = handler.handle(&request, peer).unwrap();
        let mut expected = vec![0, 0, 0, 0, 7];
        expected.extend_from_slice(b"MC-RS\0SMP\0world\x001\x0020\0");
        expected.extend_from_slice(&19132u16.to_le_bytes());
        expected.extend_from_slice(b"0.0.0.0\0");
        assert_eq!(short, expected);

        request.extend_from_slice(&[0xff, 0xff, 0xff, 0x01]);
        let long = handler.handle(&request, peer).unwrap();
        let body = &long[5..];
        assert!(body.starts_with(b"splitnum\0\x80\0hostname\0MC-RS\0"));
        assert!(body.ends_with(b"hostport\x0019132\0\0\x01player_\0\0Steve\0\0"));
    }

    #[test]
    fn statistics_need_the_peer_token() {
        let handler = QueryHandler::new(status);
        let peer: SocketAddr = "127.0.0.1:5000".parse().unwrap();
        let token = handshake(&handler, peer);
        let mut request = vec![0xfe, 0xfd, 0, 0, 0, 0, 7];
        request.extend_from_slice(&token.wrapping_add(1).to_be_bytes());
        assert!(handler.handle(&request, peer).is_none());
        let other: SocketAddr = "127.0.0.1:5001".parse().unwrap();
        let mut request = vec![0xfe, 0xfd, 0, 0, 0, 0, 7];
        request.extend_from_slice(&token.to_be_bytes());
        assert!(handler.handle(&request, other).is_none());
        assert!(handler.handle(&[0x01, 0, 0], peer).is_none());
    }
}

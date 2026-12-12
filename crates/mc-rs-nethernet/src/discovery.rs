//! Découverte LAN NetherNet (port UDP 7551) : réponse aux clients qui cherchent les parties du réseau
//! local. Depuis 1.26.70, BDS n'annonce plus son nom ni ses joueurs par le ping RakNet mais par cette
//! réponse.
//!
//! Format de go-nethernet (`discovery`), réponse relevée sur BDS 1.26.70.3 (banc de parité,
//! `refus-plein/ping-plein`, 2026-12-12). Paquet : HMAC-SHA256 du clair, puis le clair chiffré en
//! AES-256-ECB avec bourrage PKCS#7 ; la clé est le SHA-256 de 0xdeadbeef écrit en u64 little-endian.
//! Clair : longueur totale (u16), identifiant du paquet (u16 : 0 demande, 1 réponse, 2 message),
//! identifiant réseau de l'émetteur (u64), 8 octets nuls, corps. La réponse part à l'adresse de la
//! demande.

use std::net::SocketAddr;
use std::sync::{Arc, RwLock};

use aes::cipher::{generic_array::GenericArray, BlockDecrypt, BlockEncrypt, KeyInit};
use aes::Aes256;
use mc_rs_raknet::motd::Motd;
use rand::Rng;
use sha2::{Digest, Sha256};
use tracing::{debug, warn};

/// Port de découverte du jeu.
pub const DEFAULT_PORT: u16 = 7551;

const REQUEST: u16 = 0;
const RESPONSE: u16 = 1;
/// Version du format de `ServerData` (BDS 1.26.70.3, go-nethernet).
const SERVER_DATA_VERSION: u8 = 7;
/// Type de connexion annoncé par BDS 1.26.70.3 : NetherNet signalé par le réseau local.
const CONNECTION_TYPE_LAN_SIGNALING: i32 = 4;
const BLOCK: usize = 16;

fn key() -> [u8; 32] {
    Sha256::digest(0xdead_beef_u64.to_le_bytes()).into()
}

fn hmac_sha256(key: &[u8; 32], data: &[u8]) -> [u8; 32] {
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for (i, b) in key.iter().enumerate() {
        ipad[i] ^= b;
        opad[i] ^= b;
    }
    let inner = Sha256::new()
        .chain_update(ipad)
        .chain_update(data)
        .finalize();
    Sha256::new()
        .chain_update(opad)
        .chain_update(inner)
        .finalize()
        .into()
}

/// Paquet complet (somme de contrôle et chiffré) à partir de son identifiant et de son corps.
pub fn encode(packet_id: u16, sender_id: u64, body: &[u8]) -> Vec<u8> {
    let key = key();
    let mut plain = Vec::with_capacity(20 + body.len());
    plain.extend_from_slice(&((20 + body.len()) as u16).to_le_bytes());
    plain.extend_from_slice(&packet_id.to_le_bytes());
    plain.extend_from_slice(&sender_id.to_le_bytes());
    plain.extend_from_slice(&[0; 8]);
    plain.extend_from_slice(body);
    let mut out = hmac_sha256(&key, &plain).to_vec();
    let pad = BLOCK - plain.len() % BLOCK;
    let mut padded = plain;
    padded.resize(padded.len() + pad, pad as u8);
    let cipher = Aes256::new(GenericArray::from_slice(&key));
    for chunk in padded.as_chunks_mut::<BLOCK>().0 {
        cipher.encrypt_block(GenericArray::from_mut_slice(chunk));
    }
    out.extend_from_slice(&padded);
    out
}

/// Identifiant du paquet, émetteur et corps ; `None` si le paquet est illisible ou mal signé.
pub fn decode(data: &[u8]) -> Option<(u16, u64, Vec<u8>)> {
    if data.len() < 32 + BLOCK || !(data.len() - 32).is_multiple_of(BLOCK) {
        return None;
    }
    let key = key();
    let cipher = Aes256::new(GenericArray::from_slice(&key));
    let mut plain = data[32..].to_vec();
    for chunk in plain.as_chunks_mut::<BLOCK>().0 {
        cipher.decrypt_block(GenericArray::from_mut_slice(chunk));
    }
    let pad = *plain.last()? as usize;
    if pad == 0
        || pad > BLOCK
        || plain[plain.len() - pad..]
            .iter()
            .any(|&b| b as usize != pad)
    {
        return None;
    }
    plain.truncate(plain.len() - pad);
    if hmac_sha256(&key, &plain) != data[..32] || plain.len() < 20 {
        return None;
    }
    let packet_id = u16::from_le_bytes([plain[2], plain[3]]);
    let sender = u64::from_le_bytes(plain[4..12].try_into().ok()?);
    Some((packet_id, sender, plain[20..].to_vec()))
}

fn write_varuint(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn write_varint(out: &mut Vec<u8>, v: i32) {
    write_varuint(out, ((v << 1) ^ (v >> 31)) as u32);
}

fn write_string(out: &mut Vec<u8>, s: &str) {
    write_varuint(out, s.len() as u32);
    out.extend_from_slice(s.as_bytes());
}

/// `ServerData` dans l'ordre de go-nethernet. Valeurs de BDS 1.26.70.3 : nom du serveur
/// (`server-name`), protocole, version courte, monde, joueurs, maximum, mode de jeu, monde de
/// l'éditeur et hardcore à faux, comptes Xbox acceptés, identité auto-signée acceptée hors ligne
/// seulement (`online-mode`), nonce, type de connexion 4.
pub fn server_data(motd: &Motd, accepts_self_signed_auth: bool, nonce: &str) -> Vec<u8> {
    let mut out = vec![SERVER_DATA_VERSION];
    write_string(&mut out, &motd.name);
    write_varint(&mut out, motd.protocol_version as i32);
    write_string(&mut out, &motd.version_string);
    write_string(&mut out, &motd.world_name);
    write_varint(&mut out, motd.online_players as i32);
    write_varint(&mut out, motd.max_players as i32);
    write_varint(&mut out, motd.game_type());
    out.push(0);
    out.push(0);
    out.push(1);
    out.push(u8::from(accepts_self_signed_auth));
    write_string(&mut out, nonce);
    write_varint(&mut out, CONNECTION_TYPE_LAN_SIGNALING);
    out
}

/// Corps de la réponse : longueur (u32, ignorée par le jeu) puis `ServerData` en hexadécimal.
pub fn response_body(server_data: &[u8]) -> Vec<u8> {
    let hex: String = server_data.iter().map(|b| format!("{b:02x}")).collect();
    let mut body = (hex.len() as u32).to_le_bytes().to_vec();
    body.extend_from_slice(hex.as_bytes());
    body
}

/// Écoute les demandes de découverte sur `port` et y répond tant que le serveur tourne. Identifiant
/// réseau et nonce tirés au démarrage, comme BDS (seize chiffres hexadécimaux).
pub async fn serve(
    port: u16,
    motd: Arc<RwLock<Motd>>,
    accepts_self_signed_auth: bool,
) -> std::io::Result<()> {
    let socket = tokio::net::UdpSocket::bind(SocketAddr::from(([0, 0, 0, 0], port))).await?;
    socket.set_broadcast(true)?;
    let mut rng = rand::thread_rng();
    let network_id: u64 = rng.gen();
    let nonce = format!("{:016x}", rng.gen::<u64>());
    tokio::spawn(async move {
        let mut buf = vec![0u8; 2048];
        loop {
            let (n, from) = match socket.recv_from(&mut buf).await {
                Ok(received) => received,
                Err(e) => {
                    // Windows signale par une erreur de lecture l'ICMP d'un envoi précédent.
                    debug!("Découverte LAN : {e}");
                    continue;
                }
            };
            let Some((packet_id, _sender, _)) = decode(&buf[..n]) else {
                continue;
            };
            if packet_id != REQUEST {
                continue;
            }
            let data = {
                let motd = motd.read().unwrap_or_else(|e| e.into_inner());
                server_data(&motd, accepts_self_signed_auth, &nonce)
            };
            let reply = encode(RESPONSE, network_id, &response_body(&data));
            if let Err(e) = socket.send_to(&reply, from).await {
                warn!("Découverte LAN : réponse à {from} : {e}");
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Paquet de demande de go-nethernet (`discovery.Marshal(&RequestPacket{}, 1)`), recalculé ici :
    /// le décodage rend l'identifiant et l'émetteur, et un octet modifié fait échouer la somme.
    #[test]
    fn request_round_trip_and_checksum() {
        let packet = encode(REQUEST, 0x0102_0304_0506_0708, &[]);
        assert_eq!(packet.len(), 32 + 32);
        assert_eq!(
            decode(&packet),
            Some((REQUEST, 0x0102_0304_0506_0708, Vec::new()))
        );
        let mut broken = packet.clone();
        broken[40] ^= 1;
        assert_eq!(decode(&broken), None);
    }

    /// `ServerData` de BDS 1.26.70.3 relevé au banc : nom, protocole, version, monde, 1 joueur sur 1,
    /// survie, identité auto-signée acceptée (hors ligne), nonce, type 4.
    #[test]
    fn server_data_layout_matches_bds() {
        let motd = Motd {
            name: "Dedicated Server".into(),
            protocol_version: 2259,
            version_string: "1.26.70".into(),
            online_players: 1,
            max_players: 1,
            server_guid: 0,
            world_name: "parity".into(),
            gamemode: "Survival".into(),
            port_v4: 19132,
            port_v6: 19133,
        };
        let data = server_data(&motd, true, "5880b4d94c3651fa");
        let mut expected = vec![7, 16];
        expected.extend_from_slice(b"Dedicated Server");
        expected.extend_from_slice(&[0xa6, 0x23, 7]);
        expected.extend_from_slice(b"1.26.70");
        expected.push(6);
        expected.extend_from_slice(b"parity");
        expected.extend_from_slice(&[2, 2, 0, 0, 0, 1, 1, 16]);
        expected.extend_from_slice(b"5880b4d94c3651fa");
        expected.push(8);
        assert_eq!(data, expected);
        let body = response_body(&data);
        assert_eq!(
            u32::from_le_bytes(body[..4].try_into().unwrap()) as usize,
            data.len() * 2
        );
    }
}

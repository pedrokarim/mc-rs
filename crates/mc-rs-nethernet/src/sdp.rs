//! Lecture et retouche des descriptions SDP échangées à la signalisation.
//!
//! Le PeerConnection ne connaît pas `a=identity` (guide Mojang § 5.1, étape 7) : la ligne est lue et
//! retirée de l'offre avant `setRemoteDescription`, puis ajoutée à la réponse produite par WebRTC.

use std::net::IpAddr;

/// Lignes d'une description, sans fin de ligne (le SDP sépare par CRLF, on accepte aussi LF).
fn lines(sdp: &str) -> impl Iterator<Item = &str> {
    sdp.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .filter(|l| !l.is_empty())
}

/// Reconstruit une description à partir de ses lignes, en CRLF.
fn join(lines: impl IntoIterator<Item = String>) -> String {
    let mut out = String::new();
    for line in lines {
        out.push_str(&line);
        out.push_str("\r\n");
    }
    out
}

/// Valeur d'un attribut de session (`a=<name>:…` avant la première ligne `m=`).
pub fn session_attribute<'a>(sdp: &'a str, name: &str) -> Option<&'a str> {
    let prefix = format!("a={name}:");
    lines(sdp)
        .take_while(|l| !l.starts_with("m="))
        .find_map(|l| l.strip_prefix(prefix.as_str()))
}

/// Valeur du premier attribut `a=<name>:…` de toute la description.
pub fn attribute<'a>(sdp: &'a str, name: &str) -> Option<&'a str> {
    let prefix = format!("a={name}:");
    lines(sdp).find_map(|l| l.strip_prefix(prefix.as_str()))
}

/// Toutes les empreintes DTLS (`a=fingerprint:<algorithme> <empreinte>`), dans l'ordre du SDP.
pub fn fingerprints(sdp: &str) -> Vec<(String, String)> {
    lines(sdp)
        .filter_map(|l| l.strip_prefix("a=fingerprint:"))
        .filter_map(|v| {
            let (algorithm, digest) = v.split_once(' ')?;
            Some((algorithm.to_string(), digest.trim().to_string()))
        })
        .collect()
}

/// Les candidats ICE (`a=candidate:…`, sans le préfixe), dans l'ordre du SDP.
pub fn candidates(sdp: &str) -> Vec<&str> {
    lines(sdp)
        .filter_map(|l| l.strip_prefix("a=candidate:"))
        .collect()
}

/// La description sans sa ligne `a=identity`.
pub fn strip_identity(sdp: &str) -> String {
    join(
        lines(sdp)
            .filter(|l| !l.starts_with("a=identity:"))
            .map(str::to_string),
    )
}

/// Ajoute `a=identity:<value>` au niveau session, juste avant la première ligne `m=`
/// (guide Mojang § 5.2, même place que dans l'offre du client et la réponse de BDS).
pub fn insert_identity(sdp: &str, value: &str) -> String {
    let mut out = Vec::new();
    let mut inserted = false;
    for line in lines(sdp) {
        if !inserted && line.starts_with("m=") {
            out.push(format!("a=identity:{value}"));
            inserted = true;
        }
        out.push(line.to_string());
    }
    if !inserted {
        out.push(format!("a=identity:{value}"));
    }
    join(out)
}

/// Empreintes en hexadécimal majuscule, comme BDS et go-nethernet : le client peut reconstruire la
/// charge signée depuis l'empreinte qu'il a lue, et l'hexadécimal minuscule de webrtc-rs ne
/// correspondrait plus.
pub fn uppercase_fingerprints(sdp: &str) -> String {
    join(lines(sdp).map(|l| match l.strip_prefix("a=fingerprint:") {
        Some(v) => match v.split_once(' ') {
            Some((algorithm, digest)) => {
                format!("a=fingerprint:{algorithm} {}", digest.to_ascii_uppercase())
            }
            None => l.to_string(),
        },
        None => l.to_string(),
    }))
}

/// Adresse publique annoncée à la place des adresses de l'hôte, quand le port UDP du serveur est
/// atteint à travers un NAT (BDS : `server-udp-ports` en `public:local` ou `IP:public:local`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublicAddress {
    /// Adresse IP publique ; absente, chaque candidat garde l'adresse de son interface.
    pub ip: Option<IpAddr>,
    /// Port public redirigé vers le port UDP local.
    pub port: u16,
}

/// Remplace chaque candidat `typ host` par un candidat `typ srflx` à l'adresse publique, avec
/// l'adresse de l'hôte en `raddr`/`rport`, comme la réponse de BDS 1.26.66.1 : avec une adresse
/// publique configurée, elle ne contient plus aucun candidat de l'hôte. La priorité garde la
/// préférence locale du candidat de l'hôte et prend la préférence de type 100 (RFC 8445 § 5.1.2.1),
/// comme chez BDS pour une interface IPv4 (pour une interface IPv6 et une adresse publique IPv4, BDS
/// retire encore 10 à la préférence locale ; mc-rs n'annonce pas d'IPv6 sur le port partagé, seul
/// cas où une adresse publique est permise).
/// L'agent ICE n'a pas besoin de connaître ces candidats : le client les vise, le NAT renvoie ses
/// tests sur le port local, et l'agent apprend son adresse comme candidat pair-réflexif.
pub fn publish_candidates(sdp: &str, public: PublicAddress) -> String {
    join(lines(sdp).map(|line| public_candidate(line, public).unwrap_or_else(|| line.to_string())))
}

/// Ligne `a=candidate:` d'un candidat de l'hôte réécrite pour l'adresse publique, `None` pour toute
/// autre ligne.
fn public_candidate(line: &str, public: PublicAddress) -> Option<String> {
    let value = line.strip_prefix("a=candidate:")?;
    let fields: Vec<&str> = value.split(' ').collect();
    // <foundation> <composant> <transport> <priorité> <adresse> <port> typ host [extensions…]
    if fields.len() < 8 || fields[6] != "typ" || fields[7] != "host" {
        return None;
    }
    let component: u32 = fields[1].parse().ok()?;
    let priority: u32 = fields[3].parse().ok()?;
    let local_preference = (priority >> 8) & 0xFFFF;
    let srflx_priority = (100 << 24) | (local_preference << 8) | (256 - component.min(256));
    let address = public
        .ip
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| fields[4].to_string());
    let mut out = format!(
        "a=candidate:{} {} {} {} {} {} typ srflx raddr {} rport {}",
        fields[0], fields[1], fields[2], srflx_priority, address, public.port, fields[4], fields[5]
    );
    for extension in &fields[8..] {
        out.push(' ');
        out.push_str(extension);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFFER: &str = "v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\na=group:BUNDLE 0\r\n\
a=identity:abc\r\nm=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\n\
a=fingerprint:sha-256 aa:bb\r\na=max-message-size:262144\r\n";

    #[test]
    fn reads_session_and_media_attributes() {
        assert_eq!(session_attribute(OFFER, "identity"), Some("abc"));
        assert_eq!(session_attribute(OFFER, "max-message-size"), None);
        assert_eq!(attribute(OFFER, "max-message-size"), Some("262144"));
        assert_eq!(
            fingerprints(OFFER),
            vec![("sha-256".to_string(), "aa:bb".to_string())]
        );
    }

    #[test]
    fn identity_is_stripped_then_inserted_before_media() {
        let stripped = strip_identity(OFFER);
        assert!(!stripped.contains("a=identity"));
        let answer = insert_identity(&uppercase_fingerprints(&stripped), "xyz");
        let pos_identity = answer.find("a=identity:xyz\r\n").unwrap();
        let pos_media = answer.find("m=application").unwrap();
        assert!(pos_identity < pos_media);
        assert!(answer.contains("a=fingerprint:sha-256 AA:BB\r\n"));
    }

    /// Réponse de BDS 1.26.66.1 avec `server-udp-ports=203.0.113.7:29489:19159` : chaque candidat de
    /// l'hôte devient `203.0.113.7 29489 typ srflx raddr <hôte> rport 19159`. Les deux premiers
    /// candidats sont ceux de BDS, priorités comprises.
    #[test]
    fn host_candidates_become_public_like_bds() {
        let answer = join(
            [
                "v=0",
                "m=application 9 UDP/DTLS/SCTP webrtc-datachannel",
                "a=candidate:3709708170 1 udp 2122260223 192.168.240.1 19159 typ host",
                "a=candidate:909849362 1 udp 2122063615 192.168.1.83 19159 typ host generation 0",
                "a=candidate:1 1 udp 1694498815 198.51.100.4 5000 typ srflx raddr 10.0.0.2 rport 5000",
                "a=end-of-candidates",
            ]
            .map(String::from),
        );
        let public = PublicAddress {
            ip: Some(IpAddr::from([203, 0, 113, 7])),
            port: 29489,
        };
        let expected = join(
            [
                "v=0",
                "m=application 9 UDP/DTLS/SCTP webrtc-datachannel",
                "a=candidate:3709708170 1 udp 1686052607 203.0.113.7 29489 typ srflx raddr 192.168.240.1 rport 19159",
                "a=candidate:909849362 1 udp 1685855999 203.0.113.7 29489 typ srflx raddr 192.168.1.83 rport 19159 generation 0",
                "a=candidate:1 1 udp 1694498815 198.51.100.4 5000 typ srflx raddr 10.0.0.2 rport 5000",
                "a=end-of-candidates",
            ]
            .map(String::from),
        );
        assert_eq!(publish_candidates(&answer, public), expected);
    }

    /// `server-udp-ports=29489:19159` (port public sans adresse) : chaque candidat garde l'adresse de
    /// son interface, avec le port public.
    #[test]
    fn public_port_alone_keeps_interface_addresses() {
        let public = PublicAddress {
            ip: None,
            port: 29489,
        };
        assert_eq!(
            publish_candidates(
                "a=candidate:7 1 udp 2122063615 192.168.1.83 19159 typ host\r\n",
                public
            ),
            "a=candidate:7 1 udp 1685855999 192.168.1.83 29489 typ srflx raddr 192.168.1.83 rport 19159\r\n"
        );
    }
}

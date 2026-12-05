//! Lecture et retouche des descriptions SDP échangées à la signalisation.
//!
//! Le PeerConnection ne connaît pas `a=identity` (guide Mojang § 5.1, étape 7) : la ligne est lue et
//! retirée de l'offre avant `setRemoteDescription`, puis ajoutée à la réponse produite par WebRTC.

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
}

//! Découpage des messages NetherNet (guide Mojang § 6.1, go-nethernet `conn.go` `Send` et
//! `message.go` `handleMessage`).
//!
//! Chaque message d'un canal de données commence par un octet : le nombre de fragments qui suivent
//! encore. `0` marque un message complet ou le dernier fragment ; un message découpé en trois part
//! en `2`, `1`, `0`. Seul `ReliableDataChannel` découpe ; sur `UnreliableDataChannel` l'octet vaut
//! toujours `0`.

/// Taille maximale d'un message SCTP annoncée par le client et par BDS (`a=max-message-size:262144`).
pub const MAX_MESSAGE_SIZE: usize = 262_144;

/// Au plus 255 fragments : le compteur tient sur un octet (go-nethernet `Send`).
const MAX_SEGMENTS: usize = u8::MAX as usize;

/// Découpe `payload` en messages d'au plus `max_message_size` octets, en-tête compris.
/// `None` si le message demanderait plus de 255 fragments.
pub fn segment(payload: &[u8], max_message_size: usize) -> Option<Vec<Vec<u8>>> {
    let chunk = max_message_size.saturating_sub(1).max(1);
    // Un message vide ne produit aucun envoi, comme dans go-nethernet.
    let total = payload.len().div_ceil(chunk);
    if total > MAX_SEGMENTS {
        return None;
    }
    let mut out = Vec::with_capacity(total);
    let mut remaining = total.saturating_sub(1);
    for part in payload.chunks(chunk) {
        let mut message = Vec::with_capacity(part.len() + 1);
        message.push(remaining as u8);
        message.extend_from_slice(part);
        out.push(message);
        remaining = remaining.saturating_sub(1);
    }
    Some(out)
}

/// Erreur de réassemblage : le canal n'est plus utilisable (go-nethernet ferme la connexion).
#[derive(Debug, PartialEq, Eq)]
pub enum FramingError {
    /// Message de moins de deux octets (en-tête sans contenu).
    TooShort,
    /// Fragment annoncé sur `UnreliableDataChannel`, qui ne découpe pas.
    FragmentOnUnreliable(u8),
    /// Compteur qui ne descend pas de un en un.
    UnexpectedSegment { expected: u8, got: u8 },
}

/// Réassemble les fragments reçus sur un canal.
#[derive(Debug, Default)]
pub struct Reassembler {
    /// Compteur du dernier fragment reçu ; `0` hors d'un message découpé.
    segments: u8,
    data: Vec<u8>,
}

impl Reassembler {
    /// Ajoute un message reçu ; rend le message applicatif quand il est complet.
    pub fn push(
        &mut self,
        message: &[u8],
        reliable: bool,
    ) -> Result<Option<Vec<u8>>, FramingError> {
        // go-nethernet `parseMessage` : un message de moins de deux octets est refusé.
        if message.len() < 2 {
            return Err(FramingError::TooShort);
        }
        let segments = message[0];
        if !reliable && segments > 0 {
            return Err(FramingError::FragmentOnUnreliable(segments));
        }
        if self.segments > 0 && self.segments - 1 != segments {
            return Err(FramingError::UnexpectedSegment {
                expected: self.segments - 1,
                got: segments,
            });
        }
        self.segments = segments;
        self.data.extend_from_slice(&message[1..]);
        if segments > 0 {
            return Ok(None);
        }
        Ok(Some(std::mem::take(&mut self.data)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_message_is_one_segment_with_zero_header() {
        let out = segment(&[1, 2, 3], MAX_MESSAGE_SIZE).unwrap();
        assert_eq!(out, vec![vec![0, 1, 2, 3]]);
    }

    #[test]
    fn large_message_counts_down_to_zero() {
        let payload: Vec<u8> = (0..10u8).collect();
        // 4 octets par message : 3 de contenu + l'en-tête.
        let out = segment(&payload, 4).unwrap();
        assert_eq!(
            out,
            vec![
                vec![3, 0, 1, 2],
                vec![2, 3, 4, 5],
                vec![1, 6, 7, 8],
                vec![0, 9]
            ]
        );
        let mut r = Reassembler::default();
        let mut done = None;
        for m in &out {
            done = r.push(m, true).unwrap();
        }
        assert_eq!(done, Some(payload));
    }

    #[test]
    fn exact_multiple_has_no_empty_tail() {
        let out = segment(&[1, 2, 3, 4], 3).unwrap();
        assert_eq!(out, vec![vec![1, 1, 2], vec![0, 3, 4]]);
    }

    #[test]
    fn too_many_segments_is_refused() {
        assert!(segment(&[0u8; 256], 2).is_none());
        assert!(segment(&[0u8; 255], 2).is_some());
    }

    #[test]
    fn reassembler_rejects_bad_sequences() {
        let mut r = Reassembler::default();
        assert_eq!(r.push(&[0], true), Err(FramingError::TooShort));
        assert_eq!(
            r.push(&[1, 9], false),
            Err(FramingError::FragmentOnUnreliable(1))
        );
        assert_eq!(r.push(&[2, 9], true), Ok(None));
        assert_eq!(
            r.push(&[0, 9], true),
            Err(FramingError::UnexpectedSegment {
                expected: 1,
                got: 0
            })
        );
    }
}

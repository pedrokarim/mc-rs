//! Positions que le client affiche sans voir leur source : magnétite d'une boussole liée
//! (`PositionTrackingDBServerBroadcast`, 153, et la demande du client, 154) et joueurs de la barre de
//! localisation (`PlayerLocation`, 326).
//!
//! Formats : schémas Mojang 1.26.70 (`PositionTrackingDBServerBroadcastPacketPayload.json`,
//! `PositionTrackingDBClientRequestPacketPayload.json`, `PositionTrackingId.json` : VarInt signé,
//! `PlayerLocationPacketPayload.json`), gophertunnel (`position_tracking_db_server_broadcast.go`,
//! `player_location.go`) et CloudburstProtocol (`PlayerLocationSerializer_v2168` : depuis 2168, l'index de la
//! variante, VarUInt32, précède le type, comme dans les octets de BDS 1.26.70.3).

use crate::io::{ProtoReadError, ProtoReader, ProtoWriter};

/// Action de `PositionTrackingDBServerBroadcast` (`PositionTrackingDBServerBroadcastPacketPayload__Action`).
pub mod tracking_action {
    pub const UPDATE: u8 = 0;
    pub const DESTROY: u8 = 1;
    pub const NOT_FOUND: u8 = 2;
}

/// Une entrée de la base des positions suivies, telle que BDS 1.26.70.3 l'envoie (suite `objets`,
/// `sur-bloc-compass`) : composé NBT `dim`, `id` (« 0x00000001 »), `pos`, `status`, `version`, dans cet ordre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackedPosition {
    pub dimension: i32,
    pub position: [i32; 3],
    /// 0 tant que la magnétite est là, 2 une fois détruite (relevé sur BDS 1.26.70.3).
    pub status: i8,
}

/// `PositionTrackingDBServerBroadcast` (S→C, 153).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PositionTrackingDbServerBroadcast {
    pub action: u8,
    pub tracking_id: i32,
    /// `None` : composé vide (réponse « introuvable »).
    pub entry: Option<TrackedPosition>,
}

/// Version des entrées que BDS 1.26.70.3 écrit (`version: 1`).
const ENTRY_VERSION: i8 = 1;

impl PositionTrackingDbServerBroadcast {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(64);
        w.write_u8(self.action);
        w.write_var_i32(self.tracking_id);
        // NBT réseau : composé racine au nom vide.
        w.write_u8(nbt::COMPOUND);
        w.write_var_u32(0);
        if let Some(entry) = &self.entry {
            nbt_name(&mut w, nbt::INT, "dim");
            w.write_var_i32(entry.dimension);
            nbt_name(&mut w, nbt::STRING, "id");
            w.write_string(&format!("0x{:08x}", self.tracking_id));
            nbt_name(&mut w, nbt::LIST, "pos");
            w.write_u8(nbt::INT);
            w.write_var_i32(3);
            for coordinate in entry.position {
                w.write_var_i32(coordinate);
            }
            nbt_name(&mut w, nbt::BYTE, "status");
            w.write_i8(entry.status);
            nbt_name(&mut w, nbt::BYTE, "version");
            w.write_i8(ENTRY_VERSION);
        }
        w.write_u8(nbt::END);
        w.into_bytes()
    }
}

/// Types de balise NBT employés par l'entrée.
mod nbt {
    pub const END: u8 = 0;
    pub const BYTE: u8 = 1;
    pub const INT: u8 = 3;
    pub const STRING: u8 = 8;
    pub const LIST: u8 = 9;
    pub const COMPOUND: u8 = 10;
}

fn nbt_name(w: &mut ProtoWriter, tag: u8, name: &str) {
    w.write_u8(tag);
    w.write_string(name);
}

/// `PositionTrackingDBClientRequest` (C→S, 154) : le client demande la position d'une boussole liée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PositionTrackingDbClientRequest {
    /// 0 : `Query`, seule action du schéma.
    pub action: u8,
    pub tracking_id: i32,
}

impl PositionTrackingDbClientRequest {
    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        Ok(Self {
            action: r.read_u8()?,
            tracking_id: r.read_var_i32()?,
        })
    }
}

/// `PlayerLocation` (S→C, 326) : position d'un joueur pour la barre de localisation, ou son retrait.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerLocation {
    pub target_unique_id: i64,
    /// `Some` : coordonnées (aux yeux), `None` : joueur caché.
    pub position: Option<[f32; 3]>,
}

impl PlayerLocation {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(24);
        w.write_var_i64(self.target_unique_id);
        // Variante (0 coordonnées, 1 caché), puis le type, même valeur, VarInt signé.
        let kind: i32 = if self.position.is_some() { 0 } else { 1 };
        w.write_var_u32(kind as u32);
        w.write_var_i32(kind);
        if let Some(position) = self.position {
            for coordinate in position {
                w.write_f32_le(coordinate);
            }
        }
        w.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    /// Octets de BDS 1.26.70.3 (suite `objets`) : boussole liée à la magnétite (2, 200, 0), puis magnétite
    /// recouverte par `/fill`.
    #[test]
    fn tracking_broadcast_matches_bds_bytes() {
        let mut entry = TrackedPosition {
            dimension: 0,
            position: [2, 200, 0],
            status: 0,
        };
        let update = PositionTrackingDbServerBroadcast {
            action: tracking_action::UPDATE,
            tracking_id: 1,
            entry: Some(entry),
        };
        assert_eq!(
            update.encode(),
            hex("00020a00030364696d00080269640a307830303030303030310903706f73030604900300010673746174757300010776657273696f6e0100")
        );
        entry.status = 2;
        let destroy = PositionTrackingDbServerBroadcast {
            action: tracking_action::DESTROY,
            tracking_id: 1,
            entry: Some(entry),
        };
        assert_eq!(
            destroy.encode(),
            hex("01020a00030364696d00080269640a307830303030303030310903706f73030604900300010673746174757302010776657273696f6e0100")
        );
    }

    /// Octets de BDS 1.26.70.3 : position d'un autre joueur (suite `administration`) et joueur caché parti dans
    /// une autre dimension (suite `survie-regles`, `lit-nether`).
    #[test]
    fn player_location_matches_bds_bytes() {
        let shown = PlayerLocation {
            target_unique_id: -4_294_967_295,
            position: Some([0.5, f32::from_bits(0x4349_9eb9), 0.5]),
        };
        assert_eq!(
            shown.encode(),
            hex("fdffffff1f00000000003fb99e49430000003f")
        );
        let hidden = PlayerLocation {
            target_unique_id: -4_294_967_290,
            position: None,
        };
        assert_eq!(hidden.encode(), hex("f3ffffff1f0102"));
    }

    #[test]
    fn client_request_reads_the_tracking_id() {
        let request =
            PositionTrackingDbClientRequest::decode(&mut ProtoReader::new(&[0x00, 0x02])).unwrap();
        assert_eq!(request.tracking_id, 1);
    }
}

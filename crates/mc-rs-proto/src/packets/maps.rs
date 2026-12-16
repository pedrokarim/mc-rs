//! Paquets des cartes : données d'une carte (`ClientboundMapItemData`), demande de son image par le client
//! (`MapInfoRequest`), copie verrouillée faite à la table de cartographie (`MapCreateLockedCopy`).
//!
//! Formats du protocole 2168 et suivants (optionnels précédés d'un booléen) : schémas Mojang 1.26.70
//! (`ClientboundMapItemDataPacketPayload.json`, `MapInfoRequestPacketPayload.json`,
//! `MapCreateLockedCopyPacketPayload.json`), gophertunnel v1.64.0 (`packet/client_bound_map_item_data.go`,
//! `protocol/map.go`), CloudburstProtocol `ClientboundMapItemDataSerializer_v2168`. Les deux codes concordent.

use crate::io::reader::ProtoReadError;
use crate::io::{ProtoReader, ProtoWriter};

/// Objet suivi sur une carte : une entité (le joueur qui la tient) ou un bloc (le cadre qui la porte).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapTrackedObject {
    Entity(i64),
    Block([i32; 3]),
}

/// Marqueur dessiné sur la carte (`MapDecoration`) : type d'icône, orientation (0 à 15), position en demi-pixels
/// depuis le centre décalée de 128, texte, couleur ARGB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapDecoration {
    pub kind: u8,
    pub rotation: u8,
    pub x: u8,
    pub y: u8,
    pub label: String,
    pub color: u32,
}

/// Région de pixels envoyée (`TextureUpdate`) : largeur, hauteur, décalage, couleurs ARGB ligne par ligne.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapTexture {
    pub width: i32,
    pub height: i32,
    pub x_offset: i32,
    pub y_offset: i32,
    pub pixels: Vec<u32>,
}

/// `ClientboundMapItemData` (0x43). Les parties absentes ne sont pas envoyées : création (identifiants de la carte
/// et de ses agrandissements), marqueurs, texture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientboundMapItemData {
    pub map_id: i64,
    pub dimension: u8,
    pub locked: bool,
    pub origin: [i32; 3],
    pub included_in: Option<Vec<i64>>,
    pub scale: Option<u8>,
    pub tracked: Option<Vec<MapTrackedObject>>,
    pub decorations: Option<Vec<MapDecoration>>,
    pub texture: Option<MapTexture>,
}

/// Type d'objet suivi (`MapItemTrackedActor::Type`).
const TRACKED_ENTITY: i32 = 0;
const TRACKED_BLOCK: i32 = 1;

/// Couleur ARGB écrite en entier 32 bits big-endian dont les octets sont B, G, R, A (gophertunnel `BEARGB`,
/// Cloudburst `writeIntLE` de l'entier ARGB).
fn write_argb(w: &mut ProtoWriter, argb: u32) {
    w.write_u32_le(argb);
}

impl ClientboundMapItemData {
    pub fn encode(&self) -> Vec<u8> {
        let pixels = self.texture.as_ref().map_or(0, |t| t.pixels.len());
        let mut w = ProtoWriter::with_capacity(32 + pixels * 4);
        w.write_var_i64(self.map_id);
        w.write_u8(self.dimension);
        w.write_bool(self.locked);
        for v in self.origin {
            w.write_var_i32(v);
        }
        w.write_bool(self.included_in.is_some());
        if let Some(ids) = &self.included_in {
            w.write_var_u32(ids.len() as u32);
            for id in ids {
                w.write_var_i64(*id);
            }
        }
        w.write_bool(self.scale.is_some());
        if let Some(scale) = self.scale {
            w.write_u8(scale);
        }
        w.write_bool(self.tracked.is_some());
        if let Some(tracked) = &self.tracked {
            w.write_var_u32(tracked.len() as u32);
            for object in tracked {
                match object {
                    MapTrackedObject::Entity(id) => {
                        w.write_i32_le(TRACKED_ENTITY);
                        w.write_bool(true);
                        w.write_var_i64(*id);
                        w.write_bool(false);
                    }
                    MapTrackedObject::Block(pos) => {
                        w.write_i32_le(TRACKED_BLOCK);
                        w.write_bool(false);
                        w.write_bool(true);
                        for v in pos {
                            w.write_var_i32(*v);
                        }
                    }
                }
            }
        }
        w.write_bool(self.decorations.is_some());
        if let Some(decorations) = &self.decorations {
            w.write_var_u32(decorations.len() as u32);
            for d in decorations {
                w.write_u8(d.kind);
                w.write_u8(d.rotation);
                w.write_u8(d.x);
                w.write_u8(d.y);
                w.write_string(&d.label);
                write_argb(&mut w, d.color);
            }
        }
        let texture = self.texture.as_ref();
        for value in [
            texture.map(|t| t.width),
            texture.map(|t| t.height),
            texture.map(|t| t.x_offset),
            texture.map(|t| t.y_offset),
        ] {
            w.write_bool(value.is_some());
            if let Some(v) = value {
                w.write_var_i32(v);
            }
        }
        w.write_bool(texture.is_some());
        if let Some(t) = texture {
            w.write_var_u32(t.pixels.len() as u32);
            for argb in &t.pixels {
                write_argb(&mut w, *argb);
            }
        }
        w.into_bytes()
    }
}

/// `MapInfoRequest` (0x44, client vers serveur) : identifiant de la carte affichée, puis les pixels que le client
/// a lui-même calculés (couleur RGBA et index), que le serveur peut ignorer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapInfoRequest {
    pub map_id: i64,
}

impl MapInfoRequest {
    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let map_id = r.read_var_i64()?;
        // Pixels du client : longueur en uint32 little-endian, puis couleur (uint32) et index (uint16) chacun.
        let count = r.read_u32_le()?;
        for _ in 0..count {
            r.read_u32_le()?;
            r.read_u16_le()?;
        }
        Ok(Self { map_id })
    }
}

/// `MapCreateLockedCopy` (0x83, client vers serveur) : carte verrouillée à la table de cartographie, avec
/// l'identifiant que le client a choisi pour la copie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapCreateLockedCopy {
    pub original_map_id: i64,
    pub new_map_id: i64,
}

impl MapCreateLockedCopy {
    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        Ok(Self {
            original_map_id: r.read_var_i64()?,
            new_map_id: r.read_var_i64()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creation_sends_only_ids_and_scale() {
        let bytes = ClientboundMapItemData {
            map_id: -1,
            dimension: 0,
            locked: false,
            origin: [0, 0, 0],
            included_in: Some(vec![-1]),
            scale: Some(0),
            tracked: None,
            decorations: None,
            texture: None,
        }
        .encode();
        // id -1 (zigzag 1), dimension, verrou, origine (3 × 0), création (1, compte 1, id), échelle (1, 0), puis
        // sept absents.
        assert_eq!(
            bytes,
            [1, 0, 0, 0, 0, 0, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn decoration_color_is_written_b_g_r_a() {
        let bytes = ClientboundMapItemData {
            map_id: 0,
            dimension: 0,
            locked: false,
            origin: [0, 0, 0],
            included_in: None,
            scale: None,
            tracked: None,
            decorations: Some(vec![MapDecoration {
                kind: 0,
                rotation: 0,
                x: 2,
                y: 2,
                label: String::new(),
                color: 0xFF11_2233,
            }]),
            texture: None,
        }
        .encode();
        assert_eq!(
            &bytes[bytes.len() - 9..bytes.len() - 5],
            [0x33, 0x22, 0x11, 0xFF]
        );
    }

    #[test]
    fn map_info_request_skips_client_pixels() {
        let mut w = ProtoWriter::new();
        w.write_var_i64(-4_294_967_294);
        w.write_u32_le(1);
        w.write_u32_le(0xFFFF_FFFF);
        w.write_u16_le(7);
        let bytes = w.into_bytes();
        let mut r = ProtoReader::new(&bytes);
        let request = MapInfoRequest::decode(&mut r).unwrap();
        assert_eq!(request.map_id, -4_294_967_294);
        assert_eq!(r.remaining(), 0);
    }
}

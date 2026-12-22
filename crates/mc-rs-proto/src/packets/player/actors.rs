//! Actors added, moved and removed: RemoveEntity, AddPainting, AddActor, AddItemActor, TakeItemActor, MoveActorAbsolute, MoveActorDelta, SetActorMotion.

use super::*;

// ── RemoveEntity (S→C, 0x0E) ──

pub struct RemoveEntity {
    pub entity_unique_id: i64,
}

impl RemoveEntity {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(8);
        w.write_var_i64(self.entity_unique_id);
        w.into_bytes()
    }
}

// ── AddPainting (S→C, 0x16) ──

/// Peinture : identifiants, centre de sa boîte, direction (0 sud, 1 ouest, 2 nord, 3 est) et motif.
/// PMMP `AddPaintingPacket` (direction en VarInt32), schéma Mojang `AddPaintingPacketPayload.json`
/// (`Direction` int32 compressé, `Motif`), gophertunnel `packet/add_painting.go`, CloudburstProtocol
/// `AddPaintingSerializer_v361`.
pub struct AddPainting {
    pub entity_unique_id: i64,
    pub entity_runtime_id: u64,
    pub position: [f32; 3],
    pub direction: i32,
    pub motive: String,
}

impl AddPainting {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(48);
        w.write_var_i64(self.entity_unique_id);
        w.write_var_u64(self.entity_runtime_id);
        for v in self.position {
            w.write_f32_le(v);
        }
        w.write_var_i32(self.direction);
        w.write_string(&self.motive);
        w.into_bytes()
    }
}

// ── AddItemActor (S→C, 0x0F) ──

#[derive(Clone, Debug)]
pub struct AddActorAttribute {
    pub name: String,
    pub min: f32,
    pub current: f32,
    pub max: f32,
}

/// Angle of an AddActor. The field is a float (Mojang schema `AddActorPacketPayload.json`, gophertunnel `AddActor`),
/// but BDS 1.26.70.3 fills it from the byte it keeps: the angles of the 1,959 recorded packets are all multiples of
/// 360/256. Cut towards zero, from the written angles of `/summon` (10 gives 9.84375, 40 gives 39.375). AddPlayer,
/// MovePlayer and StartGame carry the exact angle.
pub(super) fn byte_angle(degrees: f32) -> f32 {
    f32::from((degrees * 256.0 / 360.0) as i32 as i8) * 360.0 / 256.0
}

pub struct AddActor {
    pub entity_unique_id: i64,
    pub entity_runtime_id: u64,
    pub actor_type: String,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub pitch: f32,
    pub yaw: f32,
    pub head_yaw: f32,
    pub body_yaw: f32,
    pub attributes: Vec<AddActorAttribute>,
    pub metadata: Vec<(u32, u32, MetadataValue)>,
    /// Valeurs des propriétés d'entité (vache : variante de climat et de cri).
    pub properties: super::super::entity::ActorProperties,
    /// Montures et passagers de l'entité, pour qu'un joueur qui la découvre la
    /// voie déjà attelée (BDS les envoie dans AddActor, pas en SetActorLink).
    pub links: Vec<super::super::entity::EntityLink>,
}

impl AddActor {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(192);
        w.write_var_i64(self.entity_unique_id);
        w.write_var_u64(self.entity_runtime_id);
        w.write_string(&self.actor_type);
        w.write_f32_le(self.position[0]);
        w.write_f32_le(self.position[1]);
        w.write_f32_le(self.position[2]);
        w.write_f32_le(self.velocity[0]);
        w.write_f32_le(self.velocity[1]);
        w.write_f32_le(self.velocity[2]);
        w.write_f32_le(byte_angle(self.pitch));
        w.write_f32_le(byte_angle(self.yaw));
        w.write_f32_le(byte_angle(self.head_yaw));
        w.write_f32_le(byte_angle(self.body_yaw));
        w.write_var_u32(self.attributes.len() as u32);
        for attr in &self.attributes {
            w.write_string(&attr.name);
            w.write_f32_le(attr.min);
            w.write_f32_le(attr.current);
            w.write_f32_le(attr.max);
        }
        write_actor_metadata(&mut w, &self.metadata);
        self.properties.write(&mut w);
        w.write_var_u32(self.links.len() as u32);
        for link in &self.links {
            link.write(&mut w);
        }
        // Protocole 2225 : « Passenger Block Data » optionnel, absent. Schéma
        // `AddActorPacketPayload.json` (ordinal 12), gophertunnel
        // `PassengerOfBlock`, CloudburstProtocol `AddEntitySerializer_v2225`.
        w.write_bool(false);
        w.into_bytes()
    }
}

pub struct AddItemActor {
    pub entity_unique_id: i64,
    pub entity_runtime_id: u64,
    pub item: ItemStackWrapper,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub metadata: Vec<(u32, u32, MetadataValue)>,
    pub is_from_fishing: bool,
}

impl AddItemActor {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(128);
        w.write_var_i64(self.entity_unique_id);
        w.write_var_u64(self.entity_runtime_id);
        // Protocole 2168 : NetworkItemStackDescriptor (schéma
        // `AddItemActorPacketPayload.json`).
        self.item.encode_descriptor(&mut w);
        w.write_f32_le(self.position[0]);
        w.write_f32_le(self.position[1]);
        w.write_f32_le(self.position[2]);
        w.write_f32_le(self.velocity[0]);
        w.write_f32_le(self.velocity[1]);
        w.write_f32_le(self.velocity[2]);
        write_actor_metadata(&mut w, &self.metadata);
        w.write_bool(self.is_from_fishing);
        w.into_bytes()
    }
}

// ── TakeItemActor (S→C, 0x11) ──

pub struct TakeItemActor {
    pub item_actor_runtime_id: u64,
    pub taker_actor_runtime_id: u64,
}

impl TakeItemActor {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16);
        w.write_var_u64(self.item_actor_runtime_id);
        w.write_var_u64(self.taker_actor_runtime_id);
        w.into_bytes()
    }
}

pub struct MoveActorAbsolute {
    pub runtime_entity_id: u64,
    pub position: [f32; 3],
    pub pitch: f32,
    pub yaw: f32,
    pub head_yaw: f32,
    pub flags: u8,
}

impl MoveActorAbsolute {
    pub const FLAG_GROUND: u8 = 1 << 0;
    pub const FLAG_TELEPORT: u8 = 1 << 1;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(32);
        w.write_var_u64(self.runtime_entity_id);
        w.write_u8(self.flags);
        w.write_f32_le(self.position[0]);
        w.write_f32_le(self.position[1]);
        w.write_f32_le(self.position[2]);
        w.write_u8(angle_to_byte(self.pitch));
        w.write_u8(angle_to_byte(self.yaw));
        w.write_u8(angle_to_byte(self.head_yaw));
        w.into_bytes()
    }
}

/// MoveActorDelta (0x6F), forme « Cereal » du protocole 2225 : chaque coordonnée et chaque angle est un
/// optionnel (booléen puis valeur), absent quand il n'a pas changé. Schéma Mojang
/// `MoveActorDeltaData.json` (positions en float, angles en int8, `Ticks` en VarUInt64) ; gophertunnel
/// `packet/move_actor_delta.go`. C'est le paquet de mouvement des entités de BDS.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MoveActorDelta {
    pub runtime_entity_id: u64,
    pub position: [Option<f32>; 3],
    /// Tangage, lacet, lacet de la tête, en degrés.
    pub rotation: [Option<f32>; 3],
    pub on_ground: bool,
    pub force_move: bool,
    pub force_move_local_entity: bool,
    pub force_completion: bool,
    /// Nombre de ticks d'interpolation attendus avant la prochaine mise à jour.
    pub ticks: u64,
}

impl MoveActorDelta {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(32);
        w.write_var_u64(self.runtime_entity_id);
        for value in self.position {
            w.write_bool(value.is_some());
            if let Some(v) = value {
                w.write_f32_le(v);
            }
        }
        for value in self.rotation {
            w.write_bool(value.is_some());
            if let Some(v) = value {
                w.write_u8(angle_to_byte(v));
            }
        }
        w.write_bool(self.on_ground);
        w.write_bool(self.force_move);
        w.write_bool(self.force_move_local_entity);
        w.write_bool(self.force_completion);
        w.write_var_u64(self.ticks);
        w.into_bytes()
    }
}

/// Angle réseau sur un octet (256 pas pour 360°), comme MoveActorAbsolute et MoveActorDelta.
pub fn angle_byte(angle: f32) -> u8 {
    angle_to_byte(angle)
}

pub struct SetActorMotion {
    pub runtime_entity_id: u64,
    pub motion: [f32; 3],
    /// `PlayerInputTick`, required since protocol 419. Built as 0: mc-rs-server puts the player's input tick
    /// when the packet is about its recipient (`connection/input_tick.rs`), 0 stays for any other entity.
    pub tick: u64,
}

impl SetActorMotion {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(32);
        w.write_var_u64(self.runtime_entity_id);
        w.write_f32_le(self.motion[0]);
        w.write_f32_le(self.motion[1]);
        w.write_f32_le(self.motion[2]);
        w.write_var_u64(self.tick);
        w.into_bytes()
    }
}

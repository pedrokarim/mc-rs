//! Containers, lectern, books, signs and stack responses.

use crate::io::reader::ProtoReadError;
use crate::io::{ProtoReader, ProtoWriter};

// ── LecternUpdate (C→S, 0x7D) ──

/// Page tournée dans le livre d'un pupitre (PMMP `LecternUpdatePacket`, gophertunnel `LecternUpdate`) : page
/// (u8), nombre de pages (u8), position du bloc (`BlockPosition` : VarInt, VarUInt, VarInt).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LecternUpdate {
    pub page: u8,
    pub page_count: u8,
    pub position: [i32; 3],
}

impl LecternUpdate {
    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let page = r.read_u8()?;
        let page_count = r.read_u8()?;
        // `BlockPos` du schéma Mojang : trois VarInt signés (pas la `NetworkBlockPosition` à Y non signé).
        let x = r.read_var_i32()?;
        let y = r.read_var_i32()?;
        let z = r.read_var_i32()?;
        Ok(Self {
            page,
            page_count,
            position: [x, y, z],
        })
    }
}

/// Modification du livre et plume d'un emplacement (PMMP `BookEditPacket`, gophertunnel `BookEdit`, schéma
/// Mojang `BookEditPacketPayload`) : emplacement (VarInt), action (variante, index VarUInt32), puis ses champs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookEdit {
    pub slot: i32,
    pub action: BookEditAction,
}

/// Action de `BookEdit`, dans l'ordre des variantes du schéma Mojang.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookEditAction {
    ReplacePage {
        page: i32,
        text: String,
        photo: String,
    },
    AddPage {
        page: i32,
        text: String,
        photo: String,
    },
    DeletePage {
        page: i32,
    },
    SwapPages {
        page: i32,
        other: i32,
    },
    Sign {
        title: String,
        author: String,
        xuid: String,
    },
}

impl BookEdit {
    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let slot = r.read_var_i32()?;
        let action = match r.read_var_u32()? {
            0 => BookEditAction::ReplacePage {
                page: r.read_var_i32()?,
                text: r.read_string()?,
                photo: r.read_string()?,
            },
            1 => BookEditAction::AddPage {
                page: r.read_var_i32()?,
                text: r.read_string()?,
                photo: r.read_string()?,
            },
            2 => BookEditAction::DeletePage {
                page: r.read_var_i32()?,
            },
            3 => BookEditAction::SwapPages {
                page: r.read_var_i32()?,
                other: r.read_var_i32()?,
            },
            4 => BookEditAction::Sign {
                title: r.read_string()?,
                author: r.read_string()?,
                xuid: r.read_string()?,
            },
            other => {
                return Err(ProtoReadError::InvalidValue {
                    what: "BookEdit action",
                    value: i64::from(other),
                })
            }
        };
        Ok(Self { slot, action })
    }
}

// ── ContainerOpen (S→C, 0x2E) ──

pub struct ContainerOpen {
    pub window_id: u8,
    pub window_type: u8, // -1 (0xFF) = player inventory
    pub position: [i32; 3],
    pub actor_unique_id: i64,
}

impl ContainerOpen {
    /// Open an entity-backed inventory window, like PocketMine does for the main inventory.
    pub fn entity_inventory(window_id: u8, actor_unique_id: i64) -> Self {
        Self {
            window_id,
            window_type: 0xFF, // WindowTypes::INVENTORY = -1 as u8
            position: [0, 0, 0],
            actor_unique_id,
        }
    }

    /// Open the player's own inventory UI.
    pub fn player_inventory(actor_unique_id: i64) -> Self {
        Self::entity_inventory(1, actor_unique_id)
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16);
        w.write_u8(self.window_id);
        w.write_u8(self.window_type);
        // BlockPos protocol 944 (gophertunnel writer.go:99) : X, Y, Z sont
        // TOUS des Varint32 signés (zigzag). PMMP 924 utilise VarU32 pour Y
        // sur certains paquets ; ici pour ContainerOpen c'est SIGNED pour les 3.
        // Si Y est écrit en VarU32 (par ex. 69 = 0x45, 1 byte) au lieu de
        // VarI32 (69 → zigzag 138 = 0x8A 0x01, 2 bytes) le wire est décalé
        // et le client crash.
        w.write_var_i32(self.position[0]);
        w.write_var_i32(self.position[1]);
        w.write_var_i32(self.position[2]);
        w.write_var_i64(self.actor_unique_id); // ActorUniqueId = VarI64
        w.into_bytes()
    }
}

// ── ContainerClose (S→C / C→S, 0x2F) ──

pub struct ContainerClose {
    pub window_id: u8,
    pub window_type: u8,
    pub server: bool,
}

impl ContainerClose {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(4);
        w.write_u8(self.window_id);
        w.write_u8(self.window_type);
        w.write_bool(self.server);
        w.into_bytes()
    }
}

// ── OpenSign (S→C, 0x12F) ──

/// Ouvre l'éditeur du panneau en `position`, recto ou verso (PMMP `OpenSignPacket`, gophertunnel `OpenSign` :
/// position en trois VarInt32 signés, puis un booléen ; schéma Mojang `OpenSignPacketPayload`).
pub struct OpenSign {
    pub position: [i32; 3],
    pub front: bool,
}

impl OpenSign {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16);
        for v in self.position {
            w.write_var_i32(v);
        }
        w.write_bool(self.front);
        w.into_bytes()
    }
}

// ── ItemStackResponse (S→C, 0x94) ──

pub struct ItemStackResponseSlot {
    pub slot: u8,
    pub hotbar_slot: u8,
    pub count: u8,
    pub stack_id: i32,
    pub custom_name: String,
    /// Nom filtré (optionnel depuis 2168).
    pub filtered_custom_name: Option<String>,
    pub durability_correction: i32,
}

pub struct ItemStackResponseContainer {
    pub container_id: u8,
    /// Dynamic container number: the `bundle_id` of a bundle (container 63).
    pub dynamic_id: Option<u32>,
    pub slots: Vec<ItemStackResponseSlot>,
}

pub struct ItemStackResponseEntry {
    pub result: u8, // 0 = OK, 1+ = error
    pub request_id: i32,
    pub containers: Vec<ItemStackResponseContainer>,
}

pub struct ItemStackResponse {
    pub entries: Vec<ItemStackResponseEntry>,
}

impl ItemStackResponse {
    pub const RESULT_OK: u8 = 0;
    pub const RESULT_ERROR: u8 = 1;
    /// `FailedToValidateSrcSlot` (schéma Mojang `ItemStackNetResult`).
    pub const RESULT_INVALID_SOURCE: u8 = 49;
    /// `CannotDestroyItem`.
    pub const RESULT_CANNOT_DESTROY_ITEM: u8 = 60;
    /// `ItemStackNetResult::CannotRemoveItem`, schéma Mojang `ItemStackNetResult.json`.
    pub const RESULT_CANNOT_REMOVE_ITEM: u8 = 65;
    /// `ItemStackNetResult::CannotPlaceItem`.
    pub const RESULT_CANNOT_PLACE_ITEM: u8 = 55;

    /// Layout 2193 (schémas `ItemStackResponseInfo.json`,
    /// `ItemStackResponseSlotInfo.json` ; gophertunnel `item_stack.go`,
    /// CloudburstProtocol `ItemStackResponseSerializer_v2193` et
    /// `BedrockCodecHelper_v2193::writeItemEntry`). Les optionnels « doubles »
    /// de 2168 redeviennent de simples booléens de présence :
    /// - conteneurs présents ssi le résultat est un succès (invariant Mojang),
    ///   même quand la liste est vide ;
    /// - net id de slot présent ssi la quantité est non nulle (invariant
    ///   Mojang) ;
    /// - nom filtré optionnel.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(128);
        w.write_var_u32(self.entries.len() as u32);
        for entry in &self.entries {
            w.write_u8(entry.result);
            w.write_var_i32(entry.request_id);
            let success = entry.result == Self::RESULT_OK;
            w.write_bool(success);
            if !success {
                continue;
            }
            w.write_var_u32(entry.containers.len() as u32);
            for container in &entry.containers {
                // FullContainerName
                w.write_u8(container.container_id);
                w.write_bool(container.dynamic_id.is_some());
                if let Some(dynamic_id) = container.dynamic_id {
                    w.write_u32_le(dynamic_id);
                }
                w.write_var_u32(container.slots.len() as u32);
                for slot in &container.slots {
                    w.write_u8(slot.slot);
                    w.write_u8(slot.hotbar_slot);
                    w.write_u8(slot.count);
                    w.write_bool(slot.count > 0);
                    if slot.count > 0 {
                        w.write_var_i32(slot.stack_id);
                    }
                    w.write_string(&slot.custom_name);
                    match &slot.filtered_custom_name {
                        Some(filtered) => {
                            w.write_bool(true);
                            w.write_string(filtered);
                        }
                        None => w.write_bool(false),
                    }
                    w.write_var_i32(slot.durability_correction);
                }
            }
        }
        w.into_bytes()
    }

    /// Create a simple OK response for a request.
    pub fn ok(request_id: i32, containers: Vec<ItemStackResponseContainer>) -> Self {
        Self {
            entries: vec![ItemStackResponseEntry {
                result: Self::RESULT_OK,
                request_id,
                containers,
            }],
        }
    }

    /// Create an error response for a request (`ItemStackNetResult::Error`).
    pub fn error(request_id: i32) -> Self {
        Self::failure(request_id, Self::RESULT_ERROR)
    }

    pub fn failure(request_id: i32, result: u8) -> Self {
        Self {
            entries: vec![ItemStackResponseEntry {
                result,
                request_id,
                containers: Vec::new(),
            }],
        }
    }
}

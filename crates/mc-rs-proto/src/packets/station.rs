//! Paquets des postes de travail et des conteneurs : données d'une fenêtre (`ContainerSetData`), animation d'un
//! bloc (`BlockEvent`), options de la table d'enchantement (`PlayerEnchantOptions`), case du crafteur activée ou
//! désactivée par le joueur (`PlayerToggleCrafterSlotRequest`).
//!
//! Formats : schémas Mojang 2225 (`ContainerSetDataPacketPayload.json`, `BlockEventPacketPayload.json`,
//! `PlayerEnchantOptionsPacketPayload.json`, `ItemEnchantOption.json`, `ItemEnchants.json`,
//! `EnchantmentInstance.json`), gophertunnel `packet/container_set_data.go`, `packet/block_event.go`,
//! `protocol/enchant.go`.

use crate::io::reader::ProtoReadError;
use crate::io::{ProtoReader, ProtoWriter};

/// `PlayerToggleCrafterSlotRequest` (0x132, client vers serveur) : position en trois int32 little-endian, case
/// (uint8), désactivée (booléen). Schéma Mojang `PlayerToggleCrafterSlotRequestPacketPayload.json`, PMMP
/// `PlayerToggleCrafterSlotRequestPacket`, gophertunnel `player_toggle_crafter_slot_request.go`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerToggleCrafterSlotRequest {
    pub position: [i32; 3],
    pub slot: u8,
    pub disabled: bool,
}

impl PlayerToggleCrafterSlotRequest {
    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let position = [r.read_i32_le()?, r.read_i32_le()?, r.read_i32_le()?];
        Ok(Self {
            position,
            slot: r.read_u8()?,
            disabled: r.read_bool()?,
        })
    }
}

/// `ContainerSetData` (0x33) : une propriété d'une fenêtre ouverte (progression du four, carburant de l'alambic…).
pub struct ContainerSetData {
    pub window_id: u8,
    pub property: i32,
    pub value: i32,
}

impl ContainerSetData {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(12);
        w.write_u8(self.window_id);
        w.write_var_i32(self.property);
        w.write_var_i32(self.value);
        w.into_bytes()
    }
}

/// `BlockEvent` (0x1A) : animation d'un bloc, ici le couvercle d'un coffre (type 1, nombre de joueurs qui le
/// regardent).
pub struct BlockEvent {
    pub position: [i32; 3],
    pub event_type: i32,
    pub event_data: i32,
}

impl BlockEvent {
    /// `BlockEventPacket::TYPE_CHEST` (PMMP `ChestOpenSound`/`ChestCloseSound` passent par `BlockEventPacket`).
    pub const TYPE_CHEST: i32 = 1;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(20);
        for v in self.position {
            w.write_var_i32(v);
        }
        w.write_var_i32(self.event_type);
        w.write_var_i32(self.event_data);
        w.into_bytes()
    }
}

/// Un enchantement d'une option (`EnchantmentInstance` : type puis niveau, un octet chacun).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnchantEntry {
    pub id: u8,
    pub level: u8,
}

/// Une option de la table d'enchantement (`ItemEnchantOption`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnchantOption {
    /// Niveau d'expérience requis.
    pub cost: u8,
    /// `ItemEnchants::Slot` (int32 little-endian).
    pub slot: i32,
    /// Les trois listes de `ItemEnchants` (enchantements activés à l'équipement, en main, par soi-même).
    pub enchants: [Vec<EnchantEntry>; 3],
    /// Nom affiché (lettres de la table, 1 à 256 caractères).
    pub name: String,
    /// Identifiant réseau désigné par le `CraftRecipe` du client.
    pub recipe_net_id: u32,
}

/// `PlayerEnchantOptions` (0x92) : au plus trois options.
pub struct PlayerEnchantOptions {
    pub options: Vec<EnchantOption>,
}

impl PlayerEnchantOptions {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(64);
        w.write_var_u32(self.options.len() as u32);
        for option in &self.options {
            w.write_u8(option.cost);
            w.write_i32_le(option.slot);
            for list in &option.enchants {
                w.write_var_u32(list.len() as u32);
                for e in list {
                    w.write_u8(e.id);
                    w.write_u8(e.level);
                }
            }
            w.write_string(&option.name);
            w.write_var_u32(option.recipe_net_id);
        }
        w.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enchant_options_layout() {
        let pk = PlayerEnchantOptions {
            options: vec![EnchantOption {
                cost: 3,
                slot: 0,
                enchants: [vec![EnchantEntry { id: 9, level: 1 }], vec![], vec![]],
                name: "abc".into(),
                recipe_net_id: 100000,
            }],
        };
        let bytes = pk.encode();
        // 1 option, coût 3, slot 0 (i32 LE), [1: (9,1)], [], [], "abc", 100000 en VarUInt32.
        assert_eq!(
            bytes,
            vec![1, 3, 0, 0, 0, 0, 1, 9, 1, 0, 0, 3, b'a', b'b', b'c', 0xA0, 0x8D, 0x06]
        );
    }

    #[test]
    fn container_set_data_layout() {
        let pk = ContainerSetData {
            window_id: 2,
            property: 0,
            value: 100,
        };
        assert_eq!(pk.encode(), vec![2, 0, 0xC8, 0x01]);
    }

    #[test]
    fn toggle_crafter_slot_layout() {
        let bytes = [5, 0, 0, 0, 0xC4, 0xFF, 0xFF, 0xFF, 2, 0, 0, 0, 4, 1];
        let pk = PlayerToggleCrafterSlotRequest::decode(&mut ProtoReader::new(&bytes)).unwrap();
        assert_eq!(
            pk,
            PlayerToggleCrafterSlotRequest {
                position: [5, -60, 2],
                slot: 4,
                disabled: true,
            }
        );
    }
}

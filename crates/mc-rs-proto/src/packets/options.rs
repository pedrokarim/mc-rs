//! Options d'affichage gardées par le serveur pour chaque joueur : onglets et disposition de l'inventaire
//! (`SetPlayerInventoryOptions`, 307) et des fours (`SetPlayerFurnaceOptions`, 351). Le client les envoie quand le
//! joueur les change ; BDS 1.26.70.3 les renvoie à un joueur qui revient, juste après `AvailableCommands`.
//!
//! Formats : schémas Mojang 1.26.70 (`SetPlayerInventoryOptionsPacketPayload.json`, `InventoryOptions.json`,
//! `SetPlayerFurnaceOptionsPacketPayload.json`, `FurnaceOptions.json` : entiers « Compression », donc VarInt
//! signés), gophertunnel (`set_player_inventory_options.go`) et CloudburstProtocol
//! (`SetPlayerFurnaceOptionsSerializer_v2193`).

use crate::io::{ProtoReadError, ProtoReader, ProtoWriter};

/// `SetPlayerInventoryOptions` (307, dans les deux sens).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetPlayerInventoryOptions {
    /// `InventoryLeftTabIndex` : 0 aucun, 1 à 4 catégories du livre de recettes, 5 recherche, 6 survie.
    pub left_tab: i32,
    /// `InventoryRightTabIndex` : 0 aucun, 1 plein écran, 2 fabrication, 3 armure.
    pub right_tab: i32,
    pub filtering: bool,
    /// `InventoryLayout` : 0 aucune, 1 inventaire seul, 2 par défaut, 3 livre de recettes seul.
    pub inventory_layout: i32,
    pub crafting_layout: i32,
}

impl SetPlayerInventoryOptions {
    /// Valeurs que BDS 1.26.70.3 renvoie à un joueur qui ne les a jamais changées : onglet de recherche à gauche,
    /// fabrication à droite, sans filtre, dispositions 0 (`0a 04 00 00 00`, suites `survie-sauvegarde`,
    /// `redemarrage`, `administration`).
    pub const BDS_DEFAULT: Self = Self {
        left_tab: 5,
        right_tab: 2,
        filtering: false,
        inventory_layout: 0,
        crafting_layout: 0,
    };

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(8);
        w.write_var_i32(self.left_tab);
        w.write_var_i32(self.right_tab);
        w.write_bool(self.filtering);
        w.write_var_i32(self.inventory_layout);
        w.write_var_i32(self.crafting_layout);
        w.into_bytes()
    }

    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        Ok(Self {
            left_tab: r.read_var_i32()?,
            right_tab: r.read_var_i32()?,
            filtering: r.read_bool()?,
            inventory_layout: r.read_var_i32()?,
            crafting_layout: r.read_var_i32()?,
        })
    }
}

/// Four concerné par `SetPlayerFurnaceOptions` (`SetPlayerFurnaceOptionsPacketPayload_FurnaceType`).
pub mod furnace_type {
    pub const FURNACE: u8 = 1;
    pub const BLAST_FURNACE: u8 = 2;
    pub const SMOKER: u8 = 3;
    pub const ALL: [u8; 3] = [FURNACE, BLAST_FURNACE, SMOKER];
}

/// `SetPlayerFurnaceOptions` (351, dans les deux sens) : options d'un type de four.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetPlayerFurnaceOptions {
    pub furnace_type: u8,
    /// `FurnaceLeftTabIndex`.
    pub left_tab: i32,
    pub filtering: bool,
    /// `FurnaceLayout`.
    pub layout: i32,
}

impl SetPlayerFurnaceOptions {
    /// Options que BDS 1.26.70.3 renvoie pour chaque four à un joueur qui ne les a jamais changées : onglet 4,
    /// sans filtre, disposition 0 (`01 08 00 00`, `02 08 00 00`, `03 08 00 00`).
    pub fn bds_default(furnace_type: u8) -> Self {
        Self {
            furnace_type,
            left_tab: 4,
            filtering: false,
            layout: 0,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(6);
        w.write_u8(self.furnace_type);
        w.write_var_i32(self.left_tab);
        w.write_bool(self.filtering);
        w.write_var_i32(self.layout);
        w.into_bytes()
    }

    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        Ok(Self {
            furnace_type: r.read_u8()?,
            left_tab: r.read_var_i32()?,
            filtering: r.read_bool()?,
            layout: r.read_var_i32()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_options_match_bds_bytes() {
        let bytes = SetPlayerInventoryOptions::BDS_DEFAULT.encode();
        assert_eq!(bytes, [0x0a, 0x04, 0x00, 0x00, 0x00]);
        let decoded = SetPlayerInventoryOptions::decode(&mut ProtoReader::new(&bytes)).unwrap();
        assert_eq!(decoded, SetPlayerInventoryOptions::BDS_DEFAULT);
    }

    #[test]
    fn furnace_options_match_bds_bytes() {
        let bytes = SetPlayerFurnaceOptions::bds_default(furnace_type::SMOKER).encode();
        assert_eq!(bytes, [0x03, 0x08, 0x00, 0x00]);
        let decoded = SetPlayerFurnaceOptions::decode(&mut ProtoReader::new(&bytes)).unwrap();
        assert_eq!(decoded, SetPlayerFurnaceOptions::bds_default(3));
    }
}

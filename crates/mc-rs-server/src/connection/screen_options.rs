//! Options d'affichage de l'inventaire et des fours, gardées avec le joueur.
//!
//! Relevé sur BDS 1.26.70.3 (suites `survie-sauvegarde`, `redemarrage`, `administration`, `panneaux`) : un joueur
//! qui revient (sa sauvegarde existe) reçoit, juste après `AvailableCommands`, un `SetPlayerInventoryOptions` puis
//! un `SetPlayerFurnaceOptions` par type de four (four, haut fourneau, fumoir). Un joueur qui vient pour la
//! première fois n'en reçoit aucun. Le client envoie ces paquets quand le joueur change d'onglet ou de
//! disposition ; BDS garde ses choix, et les valeurs de BDS valent pour celui qui n'a rien changé.

use mc_rs_proto::io::ProtoReader;
use mc_rs_proto::packets::options::{
    furnace_type, SetPlayerFurnaceOptions, SetPlayerInventoryOptions,
};
use mc_rs_proto::packets::packet_id;
use tracing::debug;

use super::Connection;
use crate::player_data::{SavedFurnaceOptions, SavedInventoryOptions};

/// Options de l'inventaire et des trois fours d'un joueur, et si sa sauvegarde existait à la connexion.
#[derive(Debug, Clone)]
pub(crate) struct ScreenOptions {
    returning: bool,
    inventory: SetPlayerInventoryOptions,
    furnaces: Vec<SetPlayerFurnaceOptions>,
}

impl Default for ScreenOptions {
    fn default() -> Self {
        Self {
            returning: false,
            inventory: SetPlayerInventoryOptions::BDS_DEFAULT,
            furnaces: furnace_type::ALL
                .iter()
                .map(|&kind| SetPlayerFurnaceOptions::bds_default(kind))
                .collect(),
        }
    }
}

impl ScreenOptions {
    /// Options d'un joueur qui revient, lues dans sa sauvegarde (valeurs de BDS pour ce qui manque).
    pub(crate) fn from_save(
        inventory: Option<SavedInventoryOptions>,
        furnaces: &[SavedFurnaceOptions],
    ) -> Self {
        let mut options = Self {
            returning: true,
            ..Self::default()
        };
        if let Some(saved) = inventory {
            options.inventory = SetPlayerInventoryOptions {
                left_tab: saved.left_tab,
                right_tab: saved.right_tab,
                filtering: saved.filtering,
                inventory_layout: saved.inventory_layout,
                crafting_layout: saved.crafting_layout,
            };
        }
        for saved in furnaces {
            options.set_furnace(SetPlayerFurnaceOptions {
                furnace_type: saved.furnace_type,
                left_tab: saved.left_tab,
                filtering: saved.filtering,
                layout: saved.layout,
            });
        }
        options
    }

    fn set_furnace(&mut self, options: SetPlayerFurnaceOptions) {
        if let Some(slot) = self
            .furnaces
            .iter_mut()
            .find(|f| f.furnace_type == options.furnace_type)
        {
            *slot = options;
        }
    }

    pub(crate) fn saved_inventory(&self) -> SavedInventoryOptions {
        SavedInventoryOptions {
            left_tab: self.inventory.left_tab,
            right_tab: self.inventory.right_tab,
            filtering: self.inventory.filtering,
            inventory_layout: self.inventory.inventory_layout,
            crafting_layout: self.inventory.crafting_layout,
        }
    }

    pub(crate) fn saved_furnaces(&self) -> Vec<SavedFurnaceOptions> {
        self.furnaces
            .iter()
            .map(|f| SavedFurnaceOptions {
                furnace_type: f.furnace_type,
                left_tab: f.left_tab,
                filtering: f.filtering,
                layout: f.layout,
            })
            .collect()
    }

    /// Paquets envoyés après `AvailableCommands` : aucun pour un joueur nouveau.
    pub(crate) fn packets_after_commands(&self) -> Vec<(u32, Vec<u8>)> {
        if !self.returning {
            return Vec::new();
        }
        let mut packets = vec![(
            packet_id::SET_PLAYER_INVENTORY_OPTIONS,
            self.inventory.encode(),
        )];
        packets.extend(
            self.furnaces
                .iter()
                .map(|f| (packet_id::SET_PLAYER_FURNACE_OPTIONS, f.encode())),
        );
        packets
    }
}

impl Connection {
    /// `SetPlayerInventoryOptions` du client : le joueur a changé d'onglet ou de disposition.
    pub(super) fn handle_set_player_inventory_options(
        &mut self,
        reader: &mut ProtoReader,
    ) -> Vec<Vec<u8>> {
        match SetPlayerInventoryOptions::decode(reader) {
            Ok(options) => self.screen_options.inventory = options,
            Err(e) => debug!("[{}] SetPlayerInventoryOptions illisible : {e}", self.addr),
        }
        Vec::new()
    }

    /// `SetPlayerFurnaceOptions` du client : options d'un type de four.
    pub(super) fn handle_set_player_furnace_options(
        &mut self,
        reader: &mut ProtoReader,
    ) -> Vec<Vec<u8>> {
        match SetPlayerFurnaceOptions::decode(reader) {
            Ok(options) => self.screen_options.set_furnace(options),
            Err(e) => debug!("[{}] SetPlayerFurnaceOptions illisible : {e}", self.addr),
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_player_gets_no_options() {
        assert!(ScreenOptions::default().packets_after_commands().is_empty());
    }

    /// BDS 1.26.70.3 : un joueur qui revient reçoit ses options d'inventaire, puis celles des trois fours.
    #[test]
    fn a_returning_player_gets_inventory_then_furnace_options() {
        let options = ScreenOptions::from_save(None, &[]);
        let packets = options.packets_after_commands();
        let ids: Vec<u32> = packets.iter().map(|(id, _)| *id).collect();
        assert_eq!(
            ids,
            vec![
                packet_id::SET_PLAYER_INVENTORY_OPTIONS,
                packet_id::SET_PLAYER_FURNACE_OPTIONS,
                packet_id::SET_PLAYER_FURNACE_OPTIONS,
                packet_id::SET_PLAYER_FURNACE_OPTIONS,
            ]
        );
        assert_eq!(packets[0].1, [0x0a, 0x04, 0x00, 0x00, 0x00]);
        assert_eq!(packets[1].1, [0x01, 0x08, 0x00, 0x00]);
    }

    #[test]
    fn saved_choices_come_back() {
        let mut options = ScreenOptions::default();
        options.set_furnace(SetPlayerFurnaceOptions {
            furnace_type: furnace_type::SMOKER,
            left_tab: 1,
            filtering: true,
            layout: 2,
        });
        let restored =
            ScreenOptions::from_save(Some(options.saved_inventory()), &options.saved_furnaces());
        assert_eq!(restored.furnaces[2].left_tab, 1);
        assert!(restored.furnaces[2].filtering);
    }
}

//! Choix d'un bloc ou d'une entité par le joueur (bouton du milieu) : `BlockPickRequest` et `ActorPickRequest`.
//!
//! Logique de PMMP (`Player::pickBlock`, `Player::pickEntity`, `equipOrAddPickedItem`) ; réponse de BDS 1.26.70.3
//! (suite `paquets-du-client`, harnais `choix-de-bloc-*` et `choix-d-entite-creatif`) : le nom de l'objet
//! (`GuiDataPickItem`), tout l'inventaire (fenêtre 0) puis `PlayerHotbar` qui sélectionne la case tenue. La case de barre envoyée par le client n'est pas
//! lue, ni par PMMP ni par BDS.

use mc_rs_proto::io::ProtoReader;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::ItemStack;
use mc_rs_proto::packets::requests::{BlockPickRequest, GuiDataPickItem, PlayerHotbar};

use crate::inventory_manager::InvKey;

use super::Connection;

/// Cases de la barre (PMMP `getHotbarSize`).
const HOTBAR_SIZE: usize = 9;

impl Connection {
    pub(super) fn handle_block_pick_request(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        let Ok(request) = BlockPickRequest::decode(reader) else {
            return Vec::new();
        };
        let [x, y, z] = request.position;
        let block = match self.chunk_cache.lock() {
            Ok(mut cache) => cache.get_block(x, y, z),
            Err(_) => return Vec::new(),
        };
        let Some(item) = crate::block::interact::picked_item(block) else {
            return Vec::new();
        };
        // Survie et aventure : seulement un objet déjà dans l'inventaire.
        let may_create = !self.has_finite_resources();
        let name = crate::item_registry::item_name_by_id(item.id).unwrap_or_default();
        let key = crate::commands::names::block_key(name);
        self.equip_picked_item(item, may_create, key.trim_start_matches('%'))
    }

    /// Entité choisie : son œuf d'apparition, trouvé par la boucle principale qui connaît les entités. Sans œuf
    /// déjà dans l'inventaire, rien en survie, en aventure ni en spectateur (PMMP `pickEntity`).
    pub fn pick_entity_item(&mut self, entity_type: &str) -> Vec<Vec<u8>> {
        let egg = format!("{entity_type}_spawn_egg");
        if crate::spawn_egg_list::entity_for_egg(&egg).is_none() {
            return Vec::new();
        }
        let Some(id) = crate::item_registry::network_id(&egg) else {
            return Vec::new();
        };
        let may_create = !self.has_finite_resources() && self.gamemode != 3;
        let key = format!(
            "item.spawn_egg.entity.{}.name",
            entity_type.trim_start_matches("minecraft:")
        );
        let responses = self.equip_picked_item(ItemStack::new(id, 1, 0), may_create, &key);
        responses
            .into_iter()
            .map(|response| self.prepare_for_send(response))
            .collect()
    }

    /// PMMP `equipOrAddPickedItem` : objet déjà dans la barre, sélectionné ; ailleurs dans l'inventaire, échangé
    /// avec la case tenue ; absent (et permis), posé dans la première case vide de la barre, ou dans la case
    /// tenue après avoir envoyé son contenu dans la première case vide de l'inventaire, ou à sa place si
    /// l'inventaire est plein.
    /// `name_key` : clé de traduction du nom de l'objet, renvoyée par `GuiDataPickItem`.
    fn equip_picked_item(
        &mut self,
        item: ItemStack,
        may_create: bool,
        name_key: &str,
    ) -> Vec<Vec<u8>> {
        let slots = &self.inventory.slots;
        let existing = slots.iter().position(|slot| {
            slot.item.id == item.id
                && slot.item.meta == item.meta
                && slot.item.block_runtime_id == item.block_runtime_id
        });
        let held = usize::from(self.inventory.held_slot);
        match existing {
            Some(slot) if slot < HOTBAR_SIZE => self.select_held_slot(slot),
            Some(slot) => self.inventory.slots.swap(held, slot),
            None if !may_create => return Vec::new(),
            None => match slots.iter().position(|slot| slot.item.is_air()) {
                None => self.inventory.slots[held].item = item,
                Some(empty) if empty < HOTBAR_SIZE => {
                    self.inventory.slots[empty].item = item;
                    self.select_held_slot(empty);
                }
                Some(empty) => {
                    self.inventory.slots.swap(held, empty);
                    self.inventory.slots[held].item = item;
                }
            },
        }
        let pick = GuiDataPickItem {
            item_name: name_key.to_string(),
            item_effects: String::new(),
            slot: i32::from(self.inventory.held_slot),
        };
        let mut responses =
            vec![self.encode_compressed_packet(packet_id::GUI_DATA_PICK_ITEM, &pick.encode())];
        let mut out = Vec::new();
        self.inventory_manager
            .sync_contents(&self.inventory, InvKey::Main, &mut out);
        responses.extend(
            out.into_iter()
                .map(|(id, payload)| self.encode_compressed_packet(id, &payload)),
        );
        let hotbar = PlayerHotbar {
            selected_slot: u32::from(self.inventory.held_slot),
            window_id: 0,
            select: true,
        };
        responses.push(self.encode_compressed_packet(packet_id::PLAYER_HOTBAR, &hotbar.encode()));
        responses
    }

    /// Nouvelle case tenue, connue du gestionnaire d'inventaire pour qu'il ne la renvoie pas par MobEquipment.
    fn select_held_slot(&mut self, slot: usize) {
        if slot != usize::from(self.inventory.held_slot) {
            self.set_using_item(false);
        }
        self.inventory.held_slot = slot as u8;
        self.inventory_manager
            .on_client_select_hotbar_slot(slot as i32);
    }
}

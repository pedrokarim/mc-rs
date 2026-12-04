//! Clic droit sur un bloc (PMMP `World::useItemOn`) : branche le joueur sur le système de blocs
//! (`crate::block::interact`). Les blocs changés, sons et particules partent par la boucle principale
//! (`send_block_effects`), y compris vers ce joueur.

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{ItemInteractionData, ItemStack};
use tracing::{debug, info};

use crate::block::behavior::{InteractContext, ItemChange, PlayerView, UiRequest};
use crate::block::facing::Facing;
use crate::block::interact::{self, UseContext};
use crate::block::world::BlockWorld;
use crate::item_entities::PendingItemEntitySpawn;

use super::Connection;

impl Connection {
    /// PMMP `World::useItemOn` : interaction du bloc cliqué, usage de l'item sur le bloc, puis pose. Appelé pour
    /// `ACTION_CLICK_BLOCK`, que l'action arrive par `PlayerAuthInput` ou par `InventoryTransaction`.
    pub(super) fn use_item_on(
        &mut self,
        interaction: &ItemInteractionData,
        responses: &mut Vec<Vec<u8>>,
    ) {
        let Some(face) = Facing::from_index(interaction.face) else {
            return;
        };
        let clicked = interaction.block_position;
        // PMMP : `PlayerInteractEvent` annulé pour un spectateur.
        if self.gamemode == 3 {
            self.sync_blocks_nearby(clicked, Some(interaction.face), responses);
            return;
        }
        // PMMP `handleUseItemTransaction` : `selectHotbarSlot` avec l'emplacement annoncé par le client.
        if (0..=8).contains(&interaction.hotbar_slot) {
            self.inventory.held_slot = interaction.hotbar_slot as u8;
        }
        let slot = self.inventory.held_slot as usize;
        let item = self.inventory.slots[slot].item.clone();
        let item_name = crate::item_registry::item_name_by_id(item.id)
            .unwrap_or("minecraft:air")
            .to_string();
        let use_ctx = UseContext {
            clicked,
            face,
            click: interaction.click_position,
            item: item.clone(),
            item_name: item_name.clone(),
            player: self.player_view(),
        };

        // 1. `Block::onInteract`.
        let outcome = {
            let Ok(mut cache) = self.chunk_cache.lock() else {
                return;
            };
            let mut world = BlockWorld::new(&mut cache);
            interact::interact(&mut world, &use_ctx)
        };
        if outcome.handled {
            self.apply_interaction(clicked, outcome.ctx, responses);
            return;
        }
        if item.is_air() {
            return;
        }

        // 2. `Item::onInteractBlock` : ce que fait l'item lui-même.
        match item_name.as_str() {
            "minecraft:flint_and_steel" => {
                self.try_light_nether_portal(interaction, responses);
                return;
            }
            "minecraft:ender_eye" => {
                self.try_form_end_portal_frame(interaction, responses);
                return;
            }
            _ => {}
        }
        if self.try_use_bucket(interaction, responses) {
            return;
        }
        // Bateau, wagonnet, porte-armure : entités posées par `entity_interact`.
        if let Some(request) = crate::entity_interact::objects::place_request(
            &self.chunk_cache,
            clicked,
            interaction.face,
            item.id,
            slot,
            self.yaw,
        ) {
            self.entity_link.requests.push(request);
            return;
        }

        // 3. Pose.
        let Some(block) = interact::block_for_item(&item_name) else {
            return;
        };
        let placement = {
            let Ok(mut cache) = self.chunk_cache.lock() else {
                return;
            };
            let world = BlockWorld::new(&mut cache);
            interact::placement_transaction(&world, &use_ctx, block)
        };
        let Some((ctx, tx)) = placement else {
            debug!(
                "[{}] pose de {item_name} refusée en {clicked:?} face {face:?}",
                self.addr
            );
            self.sync_blocks_nearby(clicked, Some(interaction.face), responses);
            return;
        };
        // shortcut: pas de refus quand une entité occupe la place du bloc (PMMP `collidesWithBB`), à faire quand les entités auront des boîtes de collision communes
        let main = tx.blocks[0];
        let mut ev = crate::event::block::BlockPlaceEvent {
            player_addr: self.addr,
            position: main.0,
            block_runtime_id: main.1,
            replaced_block_runtime_id: ctx.replace_id,
            cancelled: false,
        };
        if let Ok(mut events) = self.events.lock() {
            events.call(&mut ev);
        }
        if ev.cancelled {
            self.sync_blocks_nearby(clicked, Some(interaction.face), responses);
            return;
        }
        let placed = {
            let Ok(mut cache) = self.chunk_cache.lock() else {
                return;
            };
            let mut world = BlockWorld::new(&mut cache);
            interact::apply_placement(&mut world, &tx, block)
        };
        // `Item::pop` : survie et aventure.
        if self.gamemode != 1 {
            self.consume_held_item(1);
        }
        for &(pos, id) in &placed.blocks {
            if let Some(kind) = crate::furnace::FurnaceKind::from_block_id(id) {
                self.pending_furnace_events
                    .push(super::PendingFurnaceEvent::Register {
                        pos: (pos[0], pos[1], pos[2]),
                        kind,
                    });
            }
        }
        // Citrouille sur un corps de neige ou de fer : golem (`entity_interact::golems`).
        let golem = self.chunk_cache.lock().ok().and_then(|mut cache| {
            crate::entity_interact::golems::on_block_placed(&mut cache, main.0)
        });
        if let Some((packets, request)) = golem {
            for (id, payload) in packets {
                responses.push(self.encode_compressed_packet(id, &payload));
                self.broadcasts.push((id, payload));
            }
            self.entity_link.requests.push(request);
        }
        info!(
            "[{}] bloc posé en {:?} : {} (remplace {})",
            self.addr,
            main.0,
            crate::block::state::name(main.1),
            crate::block::state::name(placed.replaced)
        );
    }

    /// Joueur vu par les comportements de blocs.
    pub(super) fn player_view(&self) -> PlayerView {
        PlayerView {
            yaw: self.yaw,
            pitch: self.pitch,
            eyes: self.position,
            sneaking: self.is_sneaking,
            creative: self.gamemode == 1,
            hungry: self
                .attributes
                .must_get(crate::attribute::ids::HUNGER)
                .current_value
                < 20.0,
        }
    }

    /// Applique ce qu'une interaction demande au joueur : fenêtre à ouvrir, point de réapparition, item tenu
    /// consommé, usé ou remplacé, items rendus.
    fn apply_interaction(
        &mut self,
        pos: [i32; 3],
        ctx: InteractContext,
        responses: &mut Vec<Vec<u8>>,
    ) {
        let (bx, by, bz) = (pos[0], pos[1], pos[2]);
        match ctx.ui {
            Some(UiRequest::Chest) => self.pending_chest_open = Some((bx, by, bz)),
            Some(UiRequest::CraftingTable) => {
                self.pending_block_ui_open =
                    Some(super::PendingBlockUiOpen::CraftingTable { pos: (bx, by, bz) })
            }
            Some(UiRequest::Anvil) => {
                self.pending_block_ui_open =
                    Some(super::PendingBlockUiOpen::Anvil { pos: (bx, by, bz) })
            }
            Some(UiRequest::Enchanting) => {
                self.pending_block_ui_open =
                    Some(super::PendingBlockUiOpen::Enchanting { pos: (bx, by, bz) })
            }
            Some(UiRequest::Furnace) => {
                self.pending_block_ui_open =
                    Some(super::PendingBlockUiOpen::Furnace { pos: (bx, by, bz) })
            }
            None => {}
        }
        if ctx.set_spawn {
            self.spawn_position = [bx as f32 + 0.5, by as f32 + 1.0, bz as f32 + 0.5];
            let msg = mc_rs_proto::packets::player::Text::system("§eRespawn point set");
            responses.push(self.encode_compressed_packet(packet_id::TEXT, &msg));
        }
        let creative = self.gamemode == 1;
        match ctx.item_change {
            ItemChange::None => {}
            ItemChange::Consume(n) => {
                if !creative {
                    self.consume_held_item(n as u16);
                }
            }
            ItemChange::Damage(amount) => {
                if !creative {
                    let unbreaking = self.held_tool().unbreaking;
                    self.wear_held_tool(amount, unbreaking);
                }
            }
            ItemChange::Replace(stack) => {
                if !creative {
                    self.set_held_item(stack);
                }
            }
        }
        // PMMP `Human::applyConsumptionResults` : faim et saturation (attributs plafonnés).
        if let Some((food, saturation)) = ctx.food {
            for (id, amount) in [
                (crate::attribute::ids::HUNGER, food as f32),
                (crate::attribute::ids::SATURATION, saturation),
            ] {
                let attr = self.attributes.must_get_mut(id);
                let value = (attr.current_value + amount).min(attr.max_value);
                attr.set_value(value, true);
            }
        }
        for item in ctx.returned {
            self.give_or_drop(item);
        }
    }

    /// Retire `n` items de la pile tenue.
    fn consume_held_item(&mut self, n: u16) {
        let slot = self.inventory.held_slot as usize;
        let current = &self.inventory.slots[slot].item;
        if current.is_air() {
            return;
        }
        let new_item = if current.count <= n {
            ItemStack::AIR
        } else {
            let mut item = current.clone();
            item.count -= n;
            item
        };
        self.set_held_item(new_item);
    }

    fn set_held_item(&mut self, item: ItemStack) {
        let slot = self.inventory.held_slot as usize;
        self.inventory_manager.set_slot(
            &mut self.inventory,
            crate::inventory_manager::InvKey::Main,
            slot,
            item,
        );
    }

    /// Donne un item au joueur, ou le fait tomber à ses pieds si l'inventaire est plein.
    // shortcut: une pile ajoutée en partie puis refusée tombe en entier (doublon possible), à corriger quand l'inventaire saura dire ce qu'il a pris
    fn give_or_drop(&mut self, item: ItemStack) {
        if item.is_air() {
            return;
        }
        if !self
            .inventory_manager
            .add_item_to_main(&mut self.inventory, item.clone())
        {
            let feet = [self.position[0], self.position[1] - 1.0, self.position[2]];
            self.pending_item_spawns
                .push(PendingItemEntitySpawn::with_scatter(item, feet));
        }
    }
}

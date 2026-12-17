use tracing::{debug, info, warn};

use mc_rs_proto::io::ProtoReader;
use mc_rs_proto::packets::player::*;

use super::Connection;

/// `HandSlot::Mainhand` (schéma Mojang `HandSlot.json`).
const HAND_SLOT_MAIN: u8 = 0;

impl Connection {
    pub(super) fn handle_item_stack_request(
        &mut self,
        request: &ItemStackRequest,
        responses: &mut Vec<Vec<u8>>,
    ) {
        debug!(
            "[{}] ItemStackRequest id={} actions={}",
            self.addr,
            request.request_id,
            request.actions.len()
        );

        // Délégué au manager (port complet ItemStackRequestExecutor + ResponseBuilder) ; les postes de travail
        // reçoivent ce qu'ils savent du joueur, leurs effets sont appliqués ensuite (`connection::windows`).
        let mut ctx = self.station_context();
        let outcome = self.inventory_manager.process_item_stack_request(
            &mut self.inventory,
            request,
            &mut ctx,
        );

        // Items à drop physiquement → spawn item entities.
        let mut emptied_bundles = Vec::new();
        for dropped in outcome.drops {
            info!(
                "[{}] Drop via ItemStackRequest: {} x item_id={}",
                self.addr, dropped.count, dropped.id
            );
            // A thrown bundle takes its content along: BDS 1.26.70.3 sends each of its occupied slots back empty
            // (harness `sacs/jeter`).
            if let Some(id) = crate::bundle::id_of(&dropped) {
                for (slot, item) in crate::bundle::contents(id).iter().enumerate() {
                    if !item.is_air() {
                        emptied_bundles.push(self.inventory_manager.bundle_slot_sync_as(
                            id,
                            slot,
                            &dropped,
                            ItemStack::AIR,
                        ));
                    }
                }
            }
            self.throw_item(dropped);
        }

        for (pkt_id, payload) in outcome.packets.into_iter().chain(emptied_bundles) {
            responses.push(self.encode_compressed_packet(pkt_id, &payload));
        }
        self.after_item_stack_request(
            outcome.accepted,
            outcome.station_touched,
            ctx.effects,
            responses,
        );
    }

    /// Paquet ItemStackRequest (PMMP `InGamePacketHandler::handleItemStackRequest`) : chaque demande
    /// passe par le même exécuteur que celle portée par PlayerAuthInput.
    pub(super) fn handle_item_stack_request_packet(
        &mut self,
        reader: &mut ProtoReader,
    ) -> Vec<Vec<u8>> {
        let mut responses = Vec::new();
        match mc_rs_proto::packets::player::ItemStackRequestPacket::decode(reader) {
            Ok(packet) => {
                // shortcut: une réponse par demande là où PMMP les regroupe dans un seul paquet, à
                // regrouper si un client envoie plusieurs demandes par paquet.
                for request in &packet.requests {
                    self.handle_item_stack_request(request, &mut responses);
                }
            }
            Err(e) => warn!("[{}] ItemStackRequest illisible : {e:?}", self.addr),
        }
        responses
    }

    pub(super) fn inventory_screen_container_name(&self) -> FullContainerName {
        FullContainerName::new(self.inventory_manager.last_inventory_network_id)
    }

    /// Tout l'inventaire renvoyé au client (`InventoryManager::sync_all`, ordre et forme de BDS 1.26.70.3). Bundles
    /// read from the save go out once as saved, then the inventory again with the bundles live and the content of
    /// each bundle, as BDS does at login (harness `sacs/reconnexion`).
    pub(super) fn push_inventory_sync(&mut self, responses: &mut Vec<Vec<u8>>) {
        let mut out: Vec<(u32, Vec<u8>)> = Vec::new();
        self.inventory_manager.sync_all(&self.inventory, &mut out);
        let bundles = self
            .inventory_manager
            .make_bundles_live(&mut self.inventory);
        if !bundles.is_empty() {
            self.inventory_manager.sync_all(&self.inventory, &mut out);
            for id in bundles {
                if let Some(holder) = crate::inventory_manager::bundle_holder(&self.inventory, id) {
                    out.push(self.inventory_manager.bundle_content_packet(id, &holder));
                }
            }
        }
        self.inventory_manager
            .flush_bundle_contents(&self.inventory, &mut out);
        for (pkt_id, payload) in out {
            // DEBUG spawn dump
            let preview: String = payload
                .iter()
                .take(48)
                .map(|b| format!("{:02X}", b))
                .collect::<Vec<_>>()
                .join(" ");
            info!(
                "[{}] spawn inv pkt 0x{:03X} len={} hex={}{}",
                self.addr,
                pkt_id,
                payload.len(),
                preview,
                if payload.len() > 48 { " ..." } else { "" },
            );
            responses.push(self.encode_compressed_packet(pkt_id, &payload));
        }
    }

    pub fn prepared_inventory_sync_packets(&mut self) -> Vec<Vec<u8>> {
        let mut responses = Vec::new();
        self.push_inventory_sync(&mut responses);
        responses
            .into_iter()
            .map(|response| self.prepare_for_send(response))
            .collect()
    }

    /// Synchronisation après `/clear` : le curseur (fenêtre 124, case 0) et chaque case d'armure vidée partent
    /// d'abord seuls (`InventorySlot`), puis tout l'inventaire. BDS 1.26.70.3 renvoie ainsi le curseur, le casque
    /// et le plastron retirés (harnais `commandes/clear` et `commandes/clear-armure`) ; PMMP ne renvoyait que
    /// l'inventaire entier.
    pub fn prepared_clear_sync_packets(&mut self, emptied_armor: &[usize]) -> Vec<Vec<u8>> {
        let mut responses = Vec::new();
        for (id, payload) in self.inventory_manager.sync_slot(
            &self.inventory,
            crate::inventory_manager::InvKey::Cursor,
            0,
        ) {
            responses.push(self.encode_compressed_packet(id, &payload));
        }
        for &slot in emptied_armor {
            for (id, payload) in self.inventory_manager.sync_slot(
                &self.inventory,
                crate::inventory_manager::InvKey::Armor,
                slot,
            ) {
                responses.push(self.encode_compressed_packet(id, &payload));
            }
        }
        self.push_inventory_sync(&mut responses);
        responses
            .into_iter()
            .map(|response| self.prepare_for_send(response))
            .collect()
    }

    #[allow(dead_code)]
    fn push_open_inventory_window_sync(&mut self, responses: &mut Vec<Vec<u8>>) {
        self.push_inventory_sync(responses);
    }

    pub(super) fn handle_inventory_transaction(
        &mut self,
        reader: &mut ProtoReader,
    ) -> Vec<Vec<u8>> {
        use mc_rs_proto::packets::player::InventoryTransactionData;

        let Ok(transaction) = InventoryTransaction::decode(reader) else {
            warn!("[{}] Failed to decode InventoryTransaction", self.addr);
            let mut responses = Vec::new();
            self.push_inventory_sync(&mut responses);
            return responses;
        };
        let InventoryTransaction {
            request_id,
            changed_slots,
            data,
        } = transaction;
        info!(
            "[{}] InventoryTransaction id={} variant={} changed_slots_count={}",
            self.addr,
            request_id,
            match &data {
                InventoryTransactionData::Normal { .. } => "Normal",
                InventoryTransactionData::Mismatch { .. } => "Mismatch",
                InventoryTransactionData::UseItem { .. } => "UseItem",
                InventoryTransactionData::ReleaseItem { .. } => "ReleaseItem",
                InventoryTransactionData::UseItemOnEntity { .. } => "UseItemOnEntity",
                InventoryTransactionData::Unknown { .. } => "Unknown",
            },
            changed_slots.len(),
        );

        let mut responses = Vec::new();

        // PMMP : `setCurrentItemStackRequestId` + `addRawPredictedSlotChanges`
        // doivent encadrer toute transaction legacy. Sans ça, les set_slot
        // server-side fired pendant le handle ne sont pas associés au requestId
        // et provoquent des resync inutiles.
        self.inventory_manager
            .set_current_item_stack_request_id(Some(request_id));
        let actions_for_pred: Vec<_> = match &data {
            InventoryTransactionData::Normal { actions }
            | InventoryTransactionData::Mismatch { actions }
            | InventoryTransactionData::UseItem { actions, .. }
            | InventoryTransactionData::ReleaseItem { actions, .. }
            | InventoryTransactionData::UseItemOnEntity { actions, .. }
            | InventoryTransactionData::Unknown { actions, .. } => actions.clone(),
        };
        self.inventory_manager
            .add_raw_predicted_slot_changes(&actions_for_pred);

        match data {
            InventoryTransactionData::Normal { actions } => {
                // Legacy drop flow. PMMP: a drop transaction is a pair of
                // NetworkInventoryAction — one with source_type=SOURCE_CONTAINER
                // (the inventory change) and one with source_type=SOURCE_WORLD
                // whose new_item carries the dropped stack. We trust the world
                // entry, apply the container-side change authoritatively, then
                // spawn the item entity server-side.
                let mut dropped_any = false;
                for action in &actions {
                    if action.source_type != 2 || action.source_flags != Some(0) {
                        continue;
                    }
                    let dropped = action.new_item.item.clone();
                    if dropped.is_air() || dropped.count == 0 {
                        continue;
                    }
                    dropped_any = true;

                    // Remove the corresponding stack from the authoritative
                    // inventory. We match the first container action whose
                    // old_item equals the dropped item; if not found, we fall
                    // back to decrementing the held slot.
                    let consumed = actions.iter().find(|a| {
                        a.source_type == 0
                            && !a.old_item.item.is_air()
                            && a.old_item.item.id == dropped.id
                            && a.old_item.item.count >= dropped.count
                    });
                    let slot_idx = if let Some(container_action) = consumed {
                        let idx = container_action.inventory_slot as usize;
                        (idx < 36).then_some(idx)
                    } else {
                        Some(self.inventory.held_slot as usize)
                    };
                    if let Some(idx) = slot_idx {
                        if idx < self.inventory.slots.len()
                            && !self.inventory.slots[idx].item.is_air()
                        {
                            let remaining = self.inventory.slots[idx]
                                .item
                                .count
                                .saturating_sub(dropped.count);
                            let new_item = if remaining == 0 {
                                mc_rs_proto::packets::player::ItemStack::AIR
                            } else {
                                let mut n = self.inventory.slots[idx].item.clone();
                                n.count = remaining;
                                n
                            };
                            // Via manager : track + listener (matchera la prédiction
                            // posée plus haut, donc pas de pending_sync).
                            self.inventory_manager.set_slot(
                                &mut self.inventory,
                                crate::inventory_manager::InvKey::Main,
                                idx,
                                new_item,
                            );
                        }
                    }

                    self.throw_item(dropped);
                    info!(
                        "[{}] Legacy drop: {} x item_id={}",
                        self.addr, action.new_item.item.count, action.new_item.item.id
                    );
                }
                if dropped_any {
                    // Le manager queue les pending_syncs ; le flush a lieu en
                    // fin de tick. Pas besoin d'un push_inventory_sync explicite.
                }
            }
            InventoryTransactionData::Mismatch { .. } => {
                self.inventory_manager.request_sync_all();
            }
            InventoryTransactionData::UseItem { data, .. } => {
                // PMMP handleUseItemTransaction — placement de bloc arrive ici
                // avec data.action_type = 0 (ACTION_CLICK_BLOCK). C'est le
                // SEUL endroit où le client envoie l'info placement en proto
                // 944 (le bit 34 de PlayerAuthInput n'est jamais set).
                info!(
                    "[{}] UseItem action_type={} block_pos=({},{},{}) face={} hotbar={}",
                    self.addr,
                    data.action_type,
                    data.block_position[0],
                    data.block_position[1],
                    data.block_position[2],
                    data.face,
                    data.hotbar_slot,
                );
                match data.action_type {
                    super::item_use::ACTION_CLICK_BLOCK => {
                        // ACTION_CLICK_BLOCK : placement ou right-click sur bloc
                        // (bed, crafting table, coffre, etc.). `Player::interactBlock`
                        // arrête l'usage de l'objet tenu.
                        self.select_hotbar_slot(data.hotbar_slot);
                        self.set_using_item(false);
                        self.use_item_on(&data, &mut responses);
                    }
                    super::item_use::ACTION_CLICK_AIR => {
                        self.handle_click_air(data.hotbar_slot, &mut responses);
                    }
                    2 => {
                        // ACTION_BREAK_BLOCK : legacy break (avant server-auth
                        // block breaking). Normalement passe par PREDICT_DESTROY_BLOCK
                        // en proto 944. On ignore ici.
                    }
                    _ => {}
                }
            }
            InventoryTransactionData::ReleaseItem { hand, .. }
            | InventoryTransactionData::UseItemOnEntity { hand, .. }
                if hand != HAND_SLOT_MAIN =>
            {
                // Main secondaire (2225) : aucune action serveur, l'inventaire
                // du client est resynchronisé (dragonfly
                // `handler_inventory_transaction.go`, 1.26.60).
                debug!(
                    "[{}] transaction main secondaire (hand={}) ignorée, resync",
                    self.addr, hand
                );
                self.inventory_manager.request_sync_all();
            }
            InventoryTransactionData::ReleaseItem {
                action_type,
                hotbar_slot,
                ..
            } => {
                // PMMP `handleReleaseItemTransaction` : seul RELEASE (0) agit ; la fin d'un
                // repas arrive par un second ACTION_CLICK_AIR.
                self.handle_release_item(hotbar_slot, action_type);
            }
            InventoryTransactionData::Unknown { .. } => {}
            InventoryTransactionData::UseItemOnEntity {
                actor_runtime_id,
                action_type,
                hotbar_slot,
                click_position,
                ..
            } => {
                self.select_hotbar_slot(hotbar_slot);
                // Clic droit (action 0) : `entity_interact` ; clic gauche (1) : combat.
                if action_type == 0 {
                    self.entity_link.requests.push(
                        crate::entity_interact::PlayerRequest::UseEntity {
                            target: actor_runtime_id,
                            click: click_position,
                        },
                    );
                } else {
                    self.pending_entity_attacks
                        .push(super::PendingEntityAttack {
                            target_runtime_id: actor_runtime_id,
                            action_type,
                        });
                }
                debug!(
                    "[{}] Queued entity interaction: target_runtime_id={} action_type={}",
                    self.addr, actor_runtime_id, action_type
                );
            }
        }

        // PMMP : pour chaque requestChangedSlots, force resync du slot.
        for cs in &changed_slots {
            for net_slot in &cs.changed_slots {
                if let Some((key, core)) = self
                    .inventory_manager
                    .locate_window_and_slot(cs.container_id, *net_slot as u32)
                {
                    if let Some(item) = self.inventory.slot_ref(key, core).cloned() {
                        if let Some(entry) = self.inventory_manager.inventories.get_mut(&key) {
                            entry.pending_syncs.insert(core, item.item);
                        }
                    }
                }
            }
        }

        // PMMP : finalisation transaction.
        self.inventory_manager
            .sync_mismatched_predicted_slot_changes(&self.inventory);
        self.inventory_manager
            .set_current_item_stack_request_id(None);

        responses
    }

    pub(super) fn handle_interact(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        let Ok(action) = reader.read_u8() else {
            return Vec::new();
        };
        let actor_runtime_id = reader.read_var_u64().unwrap_or(0);
        // Survol d'une entité et sortie de monture : `entity_interact`.
        if action == mc_rs_proto::packets::entity::interact_action::MOUSE_OVER_ENTITY
            || action == mc_rs_proto::packets::entity::interact_action::LEAVE_VEHICLE
        {
            self.entity_link
                .requests
                .push(crate::entity_interact::PlayerRequest::Interact {
                    action,
                    target: actor_runtime_id,
                });
            return Vec::new();
        }

        debug!("[{}] InteractPacket action={}", self.addr, action);

        // Interact 6 visant le véhicule du joueur : l'inventaire de sa monture ou de son bateau à coffre
        // (BDS 1.26.66.1, `horseinv.json`, `chestents.json`). Sur une autre entité (wagonnet à coffre
        // non monté), BDS ouvre l'inventaire du joueur, comme PMMP.
        if action == 6 && self.entity_link.vehicle == Some(actor_runtime_id) {
            self.entity_link
                .requests
                .push(crate::entity_interact::PlayerRequest::OpenInventory {
                    target: actor_runtime_id,
                });
            return Vec::new();
        }
        if action == 6 {
            // PMMP 5.42.1 `InventoryManager::onClientOpenMainInventory`, ContainerOpen
            // comme BDS (sans entité, au bloc des yeux du joueur), avec garde
            // `player_inventory_open` (dragonfly confirme que double ContainerOpen crashe
            // le client).
            if self.player_inventory_open {
                return Vec::new();
            }
            self.player_inventory_open = true;

            let mut out: Vec<(u32, Vec<u8>)> = Vec::new();
            let eye_block = self.position.map(|v| v.floor() as i32);
            self.inventory_manager
                .on_client_open_main_inventory(eye_block, &mut out);
            info!(
                "[{}] on_client_open_main_inventory: {} packet(s)",
                self.addr,
                out.len(),
            );
            for (pkt_id, payload) in &out {
                let preview: String = payload
                    .iter()
                    .map(|b| format!("{:02X}", b))
                    .collect::<Vec<_>>()
                    .join(" ");
                info!(
                    "[{}] E-key pkt 0x{:03X} len={} hex={}",
                    self.addr,
                    pkt_id,
                    payload.len(),
                    preview
                );
            }
            return out
                .into_iter()
                .map(|(id, p)| self.encode_compressed_packet(id, &p))
                .collect();
        }

        Vec::new()
    }

    pub(super) fn handle_container_close(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        let raw_window_id = reader.read_u8().unwrap_or(0);
        let _window_type = reader.read_u8().unwrap_or(0);
        let _server = reader.read_bool().unwrap_or(false);

        info!(
            "[{}] ContainerClose raw_window_id={}",
            self.addr, raw_window_id
        );

        let mut out: Vec<(u32, Vec<u8>)> = Vec::new();
        self.inventory_manager
            .on_client_remove_window(raw_window_id, &mut out);
        // Fenêtre de bloc fermée (cases du poste rendues, spectateurs), puis ouverture différée.
        self.finish_closed_windows();
        self.inventory_manager
            .run_pending_open(&self.inventory, &mut out);
        // Écran de commerce : entrées rendues, fin de session traitée par `entity_interact`.
        if self.inventory_manager.trade.window_id == Some(raw_window_id)
            || raw_window_id as i8 == -1
        {
            self.inventory_manager.close_trade(&mut self.inventory);
        }
        self.player_inventory_open = false;

        out.into_iter()
            .map(|(id, p)| self.encode_compressed_packet(id, &p))
            .collect()
    }

    pub(super) fn handle_mob_equipment(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        use mc_rs_proto::packets::player::MobEquipment;

        let _runtime_entity_id = reader.read_var_u64().unwrap_or(0);
        let _item_id = reader.read_var_i32().unwrap_or(0);
        let remaining = reader.read_remaining();
        if remaining.len() >= 3 {
            let hotbar_slot = remaining[remaining.len() - 2];
            let window_id = remaining[remaining.len() - 1];
            // PMMP: ignorer le windowId=OFFHAND (119), c'est juste un placement offhand.
            if window_id == 119 {
                return Vec::new();
            }
            if hotbar_slot < 9 {
                if hotbar_slot != self.inventory.held_slot {
                    // `Player::selectHotbarSlot` : changer d'emplacement arrête l'usage.
                    self.set_using_item(false);
                }
                self.inventory.held_slot = hotbar_slot;
                self.inventory_manager
                    .on_client_select_hotbar_slot(hotbar_slot as i32);
                debug!("[{}] Held slot changed to {}", self.addr, hotbar_slot);

                // Broadcast aux autres viewers : ils doivent voir l'item tenu.
                let stack_id = self
                    .inventory_manager
                    .stack_id_of(crate::inventory_manager::InvKey::Main, hotbar_slot as usize);
                let wrapper = mc_rs_proto::packets::player::ItemStackWrapper {
                    stack_id,
                    item: self.inventory.slots[hotbar_slot as usize].item.clone(),
                };
                let bcast =
                    MobEquipment::encode_item(self.entity_runtime_id, &wrapper, hotbar_slot);
                self.broadcasts
                    .push((mc_rs_proto::packets::packet_id::MOB_EQUIPMENT, bcast));
            }
        }

        Vec::new()
    }

    /// Vide les pending sync slots du manager. À appeler à chaque fin de tick
    /// pour propager au client toute mutation server-side (pickup, block place,
    /// command /give, etc.). PMMP `flushPendingUpdates`.
    /// An item on the ground picked up by the player: a bundle gets a new number and its content back, and the whole
    /// inventory then the bundle's content go out, as BDS 1.26.70.3 (harness `sacs/ramasser`). `false` if the
    /// inventory has no room for all of it.
    pub fn pick_up_item(&mut self, mut item: ItemStack) -> bool {
        let bundle = crate::bundle::make_live(&mut item)
            .then(|| crate::bundle::id_of(&item))
            .flatten();
        let added = self
            .inventory_manager
            .add_item_to_main(&mut self.inventory, item);
        match bundle {
            Some(id) if added => {
                self.inventory_manager.request_sync_all();
                self.inventory_manager.request_bundle_content(id);
            }
            Some(id) => crate::bundle::forget(id),
            None => {}
        }
        added
    }

    pub fn tick_inventory_flush(&mut self) -> Vec<Vec<u8>> {
        let out = self
            .inventory_manager
            .flush_pending_updates(&self.inventory);
        out.into_iter()
            .map(|(id, p)| self.encode_compressed_packet(id, &p))
            .collect()
    }

    /// Renvois de la fenêtre ouverte prévus pour ce tick de jeu (`InventoryManager::tick_window_resends`).
    pub fn tick_window_resends(&mut self) -> Vec<Vec<u8>> {
        let out = self.inventory_manager.tick_window_resends(&self.inventory);
        out.into_iter()
            .map(|(id, p)| self.encode_compressed_packet(id, &p))
            .collect()
    }

    /// Un tick de jeu (20 TPS = 1 tick / 5 ticks serveur) : santé, effets, faim et dégâts de
    /// l'environnement (`connection/health.rs`), cassage en cours, puis attributs désynchronisés.
    /// Retourne les paquets pour le joueur ; ceux des autres partent par `player.out`.
    pub fn tick_game_state(&mut self) -> Vec<Vec<u8>> {
        use mc_rs_proto::packets::packet_id;

        if self.pending_portal_arrival.is_some() {
            if self.is_alive() {
                return self.tick_portal_arrival();
            }
            self.pending_portal_arrival = None;
        }
        self.tick_health();

        let mut out = Vec::new();
        // Cassage en cours (PMMP `Player::onUpdate` → `SurvivalBlockBreakHandler::update`).
        if self.is_alive() {
            self.tick_block_break();
            // Animation de consommation (`Player::onUpdate`).
            self.tick_item_use(&mut out);
            self.tick_maps();
            self.update_blocking_flag();
            self.tick_gliding();
        }

        // Fenêtre de bloc ouverte : cases et valeurs recopiées depuis le bloc.
        out.extend(self.tick_window());

        // Livre de recettes : objets arrivés dans l'inventaire et joueur dans l'eau (`recipe_unlocks.rs`). BDS
        // 1.26.70.3 envoie les recettes au tick où l'objet arrive (`survie-outils/buche-main-nue`).
        if self.state == super::ConnectionState::InGame && self.is_alive() {
            let index = crate::recipe_unlocks::index();
            let in_water = self.recipe_unlocks.awaits_water(index) && self.touches_water();
            let inventory = &self.inventory;
            let stacks = inventory
                .slots
                .iter()
                .chain(&inventory.armor)
                .chain([&inventory.offhand, &inventory.cursor])
                .map(|wrapper| &wrapper.item);
            let limited = self.game_rules.bool("doLimitedCrafting");
            if let Some(payload) = self.recipe_unlocks.update(index, stacks, in_water, limited) {
                out.push(self.encode_compressed_packet(packet_id::UNLOCKED_RECIPES, &payload));
            }
        }

        // Drain désync → UpdateAttributesPacket si non-vide.
        let desync = self.attributes.drain_desync();
        if !desync.is_empty() {
            let payload = encode_update_attributes(self.entity_runtime_id, &desync);
            out.push(self.encode_compressed_packet(packet_id::UPDATE_ATTRIBUTES, &payload));
        }
        out
    }
}

/// Helper : encode un `UpdateAttributesPacket` à partir d'une liste d'attributs
/// désynchronisés. PMMP `UpdateAttributesPacket` format :
/// VarU64 actorRuntimeId, VarU32 count, { f32 min, f32 max, f32 current, f32 default,
/// string id, VarU32 modCount (=0) } × count, VarU64 tick.
pub(super) fn encode_update_attributes(
    entity_runtime_id: u64,
    attrs: &[crate::attribute::Attribute],
) -> Vec<u8> {
    use mc_rs_proto::io::ProtoWriter;
    let mut w = ProtoWriter::with_capacity(128);
    w.write_var_u64(entity_runtime_id);
    w.write_var_u32(attrs.len() as u32);
    for a in attrs {
        // Protocol 944 : 6 float32 par attribut (Min, Max, Value,
        // DefaultMin, DefaultMax, Default). PMMP 924 n'avait que 4.
        w.write_f32_le(a.min_value);
        w.write_f32_le(a.max_value);
        w.write_f32_le(a.current_value);
        w.write_f32_le(a.min_value); // DefaultMin
        w.write_f32_le(a.max_value); // DefaultMax
        w.write_f32_le(a.default_value);
        w.write_string(&a.id);
        w.write_var_u32(a.modifiers.len() as u32);
        for m in &a.modifiers {
            w.write_string(&m.id);
            w.write_string(&m.name);
            w.write_f32_le(m.amount);
            w.write_i32_le(m.operation);
            w.write_i32_le(m.operand);
            w.write_bool(m.serializable);
        }
    }
    w.write_var_u64(0); // tick
    w.into_bytes()
}

//! Slot changes, client predictions and the pending syncs they leave.

use super::*;

impl InventoryManager {
    // ── Listener / predictions / pending sync (PMMP: InventoryListener +
    //    onSlotChange + addPredictedSlotChange + flushPendingUpdates) ─────

    /// Mutation server-side d'un slot. Met à jour l'inventaire ET déclenche
    /// la logique `onSlotChange` PMMP : si une prédiction client matche on
    /// associe au requestId courant, sinon on queue un `pending_sync` qui sera
    /// envoyé lors du prochain `flush_pending_updates`.
    pub fn set_slot(
        &mut self,
        inv: &mut PlayerInventory,
        key: InvKey,
        core_slot: usize,
        new_item: ItemStack,
    ) {
        if let Some(slot) = inv.slot_mut(key, core_slot) {
            slot.item = new_item.clone();
            // Le stack_id réel sera réécrit par on_slot_change/track_item_stack.
        }
        // Cases de la fenêtre ouverte, recopiées dans leur block entity par `connection::windows`.
        if key == InvKey::Window {
            self.pending_window_writes
                .push((core_slot, new_item.clone()));
        }
        self.on_slot_change(inv, key, core_slot, new_item);
    }

    /// Une case de la fenêtre ouverte a changé côté bloc (entonnoir, four) : recopiée chez le joueur sans être
    /// réécrite dans le bloc.
    pub fn mirror_window_slot(&mut self, inv: &mut PlayerInventory, slot: usize, item: ItemStack) {
        if let Some(target) = inv.slot_mut(InvKey::Window, slot) {
            target.item = item.clone();
        }
        self.on_slot_change(inv, InvKey::Window, slot, item);
    }

    /// Cases de la fenêtre ouverte changées depuis le dernier appel.
    pub fn drain_window_writes(&mut self) -> Vec<(usize, ItemStack)> {
        std::mem::take(&mut self.pending_window_writes)
    }

    /// Prédit un changement client. Quand `set_slot` arrive ensuite avec le
    /// même item, on associe au requestId courant (pas de pending_sync). Sinon
    /// on resync. PMMP `addPredictedSlotChange`.
    pub fn add_predicted_slot_change(&mut self, key: InvKey, core_slot: usize, item: ItemStack) {
        self.inventories
            .entry(key)
            .or_default()
            .predictions
            .insert(core_slot, item);
    }

    fn on_slot_change(
        &mut self,
        _inv: &PlayerInventory,
        key: InvKey,
        core_slot: usize,
        current_item: ItemStack,
    ) {
        let current_request = self.current_item_stack_request_id;
        let entry = self.inventories.entry(key).or_default();

        let predicted = entry.predictions.remove(&core_slot);
        let matches = predicted
            .as_ref()
            .map(|p| item_stack_equals(p, &current_item))
            .unwrap_or(false);

        let request_id = if matches { current_request } else { None };
        let stack_id = self.stack_id_for(key, core_slot, &current_item);
        let info = ItemStackInfo {
            request_id,
            stack_id,
        };
        let entry = self.inventories.get_mut(&key).unwrap();
        entry.item_stack_infos.insert(core_slot, info);
        if !matches {
            entry.pending_syncs.insert(core_slot, current_item);
        }
    }

    /// PMMP `flushPendingUpdates()` — à appeler à chaque fin de tick. Si un
    /// `request_sync_all` est en attente → full sync. Sinon → envoie chaque
    /// `pending_sync` slot par slot.
    pub fn flush_pending_updates(&mut self, inv: &PlayerInventory) -> PacketOut {
        let mut out = PacketOut::new();
        if self.full_sync_requested {
            self.full_sync_requested = false;
            self.contents_sync_requested.clear();
            self.sync_all(inv, &mut out);
            self.flush_bundle_contents(inv, &mut out);
            return out;
        }
        for key in std::mem::take(&mut self.contents_sync_requested) {
            self.sync_contents(inv, key, &mut out);
        }

        // Snapshot keys+slots à flush avant emprunt mutable.
        let mut to_flush: Vec<(InvKey, usize)> = Vec::new();
        for (key, entry) in &self.inventories {
            for slot in entry.pending_syncs.keys() {
                to_flush.push((*key, *slot));
            }
        }

        for (key, core_slot) in to_flush {
            // Re-écrit le stack_id sur le wrapper inv pour cohérence.
            let stack_id = self
                .inventories
                .get(&key)
                .and_then(|e| e.item_stack_infos.get(&core_slot))
                .map(|i| i.stack_id)
                .unwrap_or(0);
            let wrapper = inv
                .slot_ref(key, core_slot)
                .cloned()
                .map(|w| ItemStackWrapper {
                    stack_id,
                    item: w.item,
                })
                .unwrap_or_else(ItemStackWrapper::air);
            self.emit_slot_sync(key, core_slot, &wrapper, &mut out);
            // Mise à jour mémorisée du stack_id côté inv (read-only ici, on le
            // retouche dans `set_slot` quand l'appelant a un &mut).
            // On vide pending_syncs après émission.
            if let Some(entry) = self.inventories.get_mut(&key) {
                entry.pending_syncs.remove(&core_slot);
            }
        }
        out
    }

    /// Une case renvoyée seule, comme `flush_pending_updates` la renverrait.
    pub fn sync_slot(&self, inv: &PlayerInventory, key: InvKey, core_slot: usize) -> PacketOut {
        let mut out = PacketOut::new();
        let stack_id = self
            .inventories
            .get(&key)
            .and_then(|e| e.item_stack_infos.get(&core_slot))
            .map_or(0, |i| i.stack_id);
        let wrapper = inv
            .slot_ref(key, core_slot)
            .filter(|w| !w.item.is_air())
            .map(|w| ItemStackWrapper {
                stack_id,
                item: w.item.clone(),
            })
            .unwrap_or_else(ItemStackWrapper::air);
        self.emit_slot_sync(key, core_slot, &wrapper, &mut out);
        out
    }

    pub fn request_sync_all(&mut self) {
        self.full_sync_requested = true;
    }

    /// The whole content of a live bundle, sent at the next flush after the inventory.
    pub fn request_bundle_content(&mut self, id: i32) {
        if !self.bundle_contents_requested.contains(&id) {
            self.bundle_contents_requested.push(id);
        }
    }

    /// Content of the bundles waiting for it (`request_bundle_content`), after the inventory.
    pub fn flush_bundle_contents(&mut self, inv: &PlayerInventory, out: &mut PacketOut) {
        for id in std::mem::take(&mut self.bundle_contents_requested) {
            if let Some(holder) = bundle_holder(inv, id) {
                out.push(self.bundle_content_packet(id, &holder));
            }
        }
    }

    /// Bundles of the inventory in their stored form (read from the save) become live, as BDS 1.26.70.3 does at
    /// login after sending the inventory once as saved (harness `sacs/reconnexion`). Returns the new numbers.
    pub fn make_bundles_live(&mut self, inv: &mut PlayerInventory) -> Vec<i32> {
        let mut ids = Vec::new();
        for wrapper in inv
            .slots
            .iter_mut()
            .chain([&mut inv.offhand, &mut inv.cursor])
        {
            if crate::bundle::make_live(&mut wrapper.item) {
                ids.extend(crate::bundle::id_of(&wrapper.item));
            }
        }
        ids
    }

    /// Un inventaire renvoyé en entier au prochain flush, ses cases en attente comprises : ce que fait BDS quand
    /// un objet utilisé se transforme (carte vide).
    pub fn request_sync_contents(&mut self, key: InvKey) {
        if !self.contents_sync_requested.contains(&key) {
            self.contents_sync_requested.push(key);
        }
    }

    /// PMMP `addRawPredictedSlotChanges` : pour chaque action legacy avec
    /// `source_type == SOURCE_CONTAINER` (0), enregistre la prédiction
    /// `new_item` côté manager, ce qui permet à `on_slot_change` ultérieur de
    /// matcher et éviter un re-sync inutile.
    pub fn add_raw_predicted_slot_changes(
        &mut self,
        actions: &[mc_rs_proto::packets::player::NetworkInventoryAction],
    ) {
        for action in actions {
            if action.source_type != 0 {
                continue;
            }
            let Some(window_id) = action.window_id else {
                continue;
            };
            // Seules INVENTORY/OFFHAND/ARMOR sont autorisées en legacy (PMMP).
            let key = match window_id {
                0 => InvKey::Main,
                119 => InvKey::Offhand,
                120 => InvKey::Armor,
                _ => continue,
            };
            let core_slot = action.inventory_slot as usize;
            self.add_predicted_slot_change(key, core_slot, action.new_item.item.clone());
        }
    }

    /// PMMP `syncMismatchedPredictedSlotChanges` : à appeler après l'exécution
    /// d'une transaction legacy. Toute prédiction restante (donc non matchée
    /// par on_slot_change) est marquée pending_sync pour resync.
    pub fn sync_mismatched_predicted_slot_changes(&mut self, inv: &PlayerInventory) {
        let mut to_resync: Vec<(InvKey, usize)> = Vec::new();
        for (key, entry) in &self.inventories {
            for slot in entry.predictions.keys() {
                to_resync.push((*key, *slot));
            }
        }
        for (key, slot) in to_resync {
            if let Some(entry) = self.inventories.get_mut(&key) {
                entry.predictions.remove(&slot);
                if let Some(item) = inv.slot_ref(key, slot) {
                    entry.pending_syncs.insert(slot, item.item.clone());
                }
            }
        }
    }

    /// Fermeture de l'écran de commerce : les objets posés en entrée reviennent dans
    /// l'inventaire, ce qui n'y tient pas est remonté pour être lâché au sol.
    pub fn close_trade(&mut self, inv: &mut PlayerInventory) {
        if self.trade.window_id.is_none() {
            return;
        }
        let mut leftovers = Vec::new();
        for slot in 0..2 {
            let item = inv.trade_input[slot].item.clone();
            if item.is_air() {
                continue;
            }
            self.set_slot(inv, InvKey::TradeInput, slot, ItemStack::AIR);
            let room: u16 = inv
                .slots
                .iter()
                .map(|s| {
                    if s.item.is_air() {
                        64
                    } else if s.item.id == item.id
                        && s.item.meta == item.meta
                        && s.item.block_runtime_id == item.block_runtime_id
                    {
                        64u16.saturating_sub(s.item.count)
                    } else {
                        0
                    }
                })
                .sum();
            if room >= item.count {
                self.add_item_to_main(inv, item);
            } else {
                leftovers.push(item);
            }
        }
        self.trade.close(leftovers);
    }

    /// Helper haut-niveau type PMMP `Inventory::addItem`. Tente de stacker sur
    /// un slot existant compatible, sinon premier slot vide. Retourne true si
    /// l'item a été ajouté entièrement. Met à jour le tracking.
    pub fn add_item_to_main(&mut self, inv: &mut PlayerInventory, item: ItemStack) -> bool {
        if item.is_air() || item.count == 0 {
            return false;
        }
        self.add_item_or_rest(inv, item).is_none()
    }

    /// PMMP `Inventory::addItem` : complète les piles du même objet, puis remplit les cases vides ; rend ce qui n'a
    /// pas trouvé de place.
    pub fn add_item_or_rest(
        &mut self,
        inv: &mut PlayerInventory,
        mut item: ItemStack,
    ) -> Option<ItemStack> {
        if item.is_air() || item.count == 0 {
            return None;
        }
        let max_stack = crate::block::container::max_stack(&item);
        for pass in 0..2 {
            for i in 0..36 {
                let slot = &inv.slots[i].item;
                let fits = if pass == 0 {
                    !slot.is_air()
                        && crate::block::container::same_item(slot, &item)
                        && slot.count < max_stack
                } else {
                    slot.is_air()
                };
                if !fits {
                    continue;
                }
                let existing = if slot.is_air() { 0 } else { slot.count };
                let add = item.count.min(max_stack - existing);
                let mut placed = item.clone();
                placed.count = existing + add;
                self.set_slot(inv, InvKey::Main, i, placed);
                item.count -= add;
                if item.count == 0 {
                    return None;
                }
            }
        }
        Some(item)
    }

    /// Localise un couple (windowId, netSlot) dans un (key, coreSlot) logique.
    /// PMMP `locateWindowAndSlot()`.
    pub fn locate_window_and_slot(&self, window_id: u8, net_slot: u32) -> Option<(InvKey, usize)> {
        if window_id == container_ids::UI {
            let key = *self.complex_slot_to_key.get(&net_slot)?;
            let (net_to_core, _) = self.inventories.get(&key)?.complex_slot_map.as_ref()?;
            let core = *net_to_core.get(&net_slot)?;
            Some((key, core))
        } else {
            let key = *self.network_id_to_key.get(&window_id)?;
            Some((key, net_slot as usize))
        }
    }
}

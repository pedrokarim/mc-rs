//! The actions of an item stack request, slot by slot, and the bundle and station helpers.

use super::*;

impl InventoryManager {
    pub(super) fn process_action(
        &mut self,
        inv: &mut PlayerInventory,
        request: &ItemStackRequest,
        action: &StackRequestAction,
        ex: &mut Executor,
        ctx: &mut crate::station::CraftContext,
    ) -> Result<(), String> {
        use crate::station::CraftAction;
        match action {
            StackRequestAction::Take {
                count,
                source,
                destination,
            }
            | StackRequestAction::Place {
                count,
                source,
                destination,
            } => {
                let removed = self.remove_from_slot(inv, source, *count as u16, ex)?;
                let moved = removed.count;
                self.add_to_slot(inv, destination, removed, moved, ex)
            }
            StackRequestAction::Swap {
                source,
                destination,
            } => self.swap(inv, source, destination, ex),
            StackRequestAction::Drop { count, source } => {
                let dropped = self.remove_from_slot(inv, source, *count as u16, ex)?;
                ex.drops.push(dropped);
                Ok(())
            }
            StackRequestAction::Destroy { count, source } => {
                // Paiement de la balise : déjà retiré par le poste (dragonfly `ignoreDestroy`).
                if ex.station_craft {
                    let (key, core) = self.slot_for(source)?;
                    ex.record(source, key, core);
                    return Ok(());
                }
                // BDS 1.26.70.3 ne détruit qu'en créatif (suite `demandes-de-pile`, `detruire-survie`).
                if !ctx.creative {
                    ex.failure_status = ItemStackResponse::RESULT_CANNOT_DESTROY_ITEM;
                    return Err("destruction hors du créatif".into());
                }
                self.remove_from_slot(inv, source, *count as u16, ex)?;
                Ok(())
            }
            StackRequestAction::MineBlock {
                hotbar_slot,
                predicted_durability,
                network_stack_id: _,
            } => self.mine_block(inv, hotbar_slot, predicted_durability, ex),
            StackRequestAction::CraftCreative {
                creative_item_network_id,
            } => {
                // L'identifiant envoyé est celui de l'entrée de CreativeContent (indice + 1, comme BDS), pas un ID
                // d'item : plusieurs entrées partagent un même item (variantes de meta, livres enchantés…).
                let stack =
                    crate::creative_content::item_stack_by_entry_id(*creative_item_network_id, 64)
                        .ok_or_else(|| {
                            format!("No such creative item index: {creative_item_network_id}")
                        })?;
                ex.set_next_created(Some(stack), true)
            }
            StackRequestAction::CraftRecipe { recipe_id, times }
            | StackRequestAction::CraftRecipeAuto { recipe_id, times } => {
                self.craft_recipe(inv, recipe_id, times, ex, ctx)
            }
            StackRequestAction::CraftRecipeOptional {
                recipe_id,
                filter_string_index,
            } => {
                let station = self.open_station()?;
                let text = usize::try_from(*filter_string_index)
                    .ok()
                    .and_then(|i| request.filter_strings.get(i))
                    .map(String::as_str);
                let craft = CraftAction::Optional {
                    id: *recipe_id,
                    text,
                };
                self.station_craft(inv, station, craft, ex, ctx)
            }
            StackRequestAction::CraftGrindstone { .. } => {
                let station = self.open_station()?;
                self.station_craft(inv, station, CraftAction::Grindstone, ex, ctx)
            }
            StackRequestAction::CraftLoom { pattern, times } => {
                let station = self.open_station()?;
                let craft = CraftAction::Loom {
                    pattern,
                    times: *times,
                };
                self.station_craft(inv, station, craft, ex, ctx)
            }
            StackRequestAction::BeaconPayment { primary, secondary } => {
                let station = self.open_station()?;
                let craft = CraftAction::BeaconPayment {
                    primary: *primary,
                    secondary: *secondary,
                };
                self.station_craft(inv, station, craft, ex, ctx)
            }
            StackRequestAction::Consume { count, source } => self.consume(inv, count, source, ex),
            StackRequestAction::Create { .. } => {
                // PMMP `CraftingCreateSpecificResultStackRequestAction` : choisit le résultat d'une recette à
                // sorties multiples. Nos recettes n'ont qu'un résultat, déjà posé par CraftRecipe.
                Ok(())
            }
            StackRequestAction::CraftResultsDeprecated => {
                // PMMP : « no obvious use », le serveur ne fait pas confiance aux résultats annoncés par le client.
                Ok(())
            }
            StackRequestAction::Unknown(code) => {
                Err(format!("Unhandled item stack request action {code}"))
            }
        }
    }

    /// Swap: both slots change places, each checked against the window that takes the other's item.
    fn swap(
        &mut self,
        inv: &mut PlayerInventory,
        source: &SlotInfo,
        destination: &SlotInfo,
        ex: &mut Executor,
    ) -> Result<(), String> {
        let a = self.slot_for(source)?;
        self.match_stack(source, a, ex, ItemStackResponse::RESULT_INVALID_SOURCE)?;
        let b = self.slot_for(destination)?;
        ex.record(source, a.0, a.1);
        ex.record(destination, b.0, b.1);
        let item_of = |(k, c): (InvKey, usize)| {
            inv.slot_ref(k, c)
                .map(|w| w.item.clone())
                .unwrap_or(ItemStack::AIR)
        };
        self.check_window_accepts(a.0, a.1, &item_of(b))?;
        self.check_window_accepts(b.0, b.1, &item_of(a))?;
        self.swap_items(inv, a, b);
        Ok(())
    }

    /// MineBlock: the durability the client predicts for the held tool.
    fn mine_block(
        &mut self,
        inv: &mut PlayerInventory,
        hotbar_slot: &i32,
        predicted_durability: &i32,
        ex: &mut Executor,
    ) -> Result<(), String> {
        // PMMP `ItemStackRequestExecutor` (MineBlockStackRequestAction) : la durabilité prédite par le
        // client, dans [0, maxDurability], est appliquée à l'item tenu ; la prédiction enregistrée évite un
        // renvoi du slot (sinon « snap-back » de la durabilité).
        let info = SlotInfo {
            container_id: ui_id::HOTBAR,
            slot_id: *hotbar_slot as u8,
            stack_id: 0,
            dynamic_id: None,
        };
        if let Some((key, core_slot)) = self.resolve_slot_info(&info) {
            if let Some(item) = inv.slot_ref(key, core_slot).map(|w| w.item.clone()) {
                if let Some(max) = crate::durability::max_durability(&item) {
                    let pred = *predicted_durability;
                    if pred >= 0 && pred <= max as i32 {
                        let mut new_item = item.clone();
                        crate::durability::set_damage(&mut new_item, pred as u32);
                        self.add_predicted_slot_change(key, core_slot, new_item.clone());
                        self.set_slot(inv, key, core_slot, new_item);
                    }
                }
            }
            ex.record(&info, key, core_slot);
        }
        Ok(())
    }

    /// CraftRecipe and CraftRecipeAuto: a trade, a station recipe or a crafting grid recipe.
    fn craft_recipe(
        &mut self,
        inv: &mut PlayerInventory,
        recipe_id: &u32,
        times: &u8,
        ex: &mut Executor,
        ctx: &mut crate::station::CraftContext,
    ) -> Result<(), String> {
        use crate::station::CraftAction;
        // Échange avec un villageois : le serveur retire le prix de l'offre affichée.
        let inputs = [&inv.trade_input[0].item, &inv.trade_input[1].item];
        if let Some(result) = self.trade.craft(inputs, *recipe_id, *times) {
            let payment = result.map_err(|()| "trade refused".to_string())?;
            for (slot, count) in payment.counts.into_iter().enumerate() {
                if count == 0 {
                    continue;
                }
                let source = SlotInfo {
                    container_id: [ui_id::TRADE2_INGREDIENT1, ui_id::TRADE2_INGREDIENT2][slot],
                    slot_id: ui_slot::TRADE2_INGREDIENT_START as u8 + slot as u8,
                    stack_id: inv.trade_input[slot].stack_id,
                    dynamic_id: None,
                };
                self.remove_from_slot(inv, &source, count, ex)?;
            }
            ex.set_next_created(Some(payment.output), false)?;
            ex.trade_events.push(payment.event);
            return Ok(());
        }
        // Postes : table d'enchantement (option choisie), tailleur de pierre, table de forgeron.
        if let Ok(station) = self.open_station() {
            if station != crate::station::Station::Workbench {
                let craft = CraftAction::Recipe {
                    id: *recipe_id,
                    times: *times,
                };
                return self.station_craft(inv, station, craft, ex, ctx);
            }
        }
        // PMMP `beginCrafting` : recette désignée par son identifiant réseau, vérifiée contre la grille.
        if *times < 1 {
            return Err("Cannot craft a recipe less than 1 time".into());
        }
        let (output, restored) = self
            .match_recipe_by_net_id(inv, *recipe_id)
            .ok_or_else(|| format!("no matching crafting recipe {recipe_id}"))?;
        ctx.effects.careful_restoration |= restored;
        let mut item = output.clone();
        item.count = output.count * (*times as u16);
        ex.crafting = true;
        ex.set_next_created(Some(item), false)
    }

    /// Consume: an ingredient of the recipe the request crafts.
    fn consume(
        &mut self,
        inv: &mut PlayerInventory,
        count: &u8,
        source: &SlotInfo,
        ex: &mut Executor,
    ) -> Result<(), String> {
        // PMMP `CraftingConsumeInputStackRequestAction` : retire l'ingrédient (l'équilibre est vérifié par
        // la recette). Après une recette de poste, les entrées sont déjà prises : la case est seulement
        // reprise dans la réponse.
        if !ex.trade_events.is_empty() && self.slot_for(source)?.0 == InvKey::TradeInput {
            return Ok(());
        }
        if ex.station_craft {
            let (key, core) = self.slot_for(source)?;
            ex.record(source, key, core);
            return Ok(());
        }
        if !ex.crafting {
            return Err(
                "Expected CraftRecipe or CraftRecipeAuto action to precede this action".into(),
            );
        }
        self.remove_from_slot(inv, source, *count as u16, ex)?;
        Ok(())
    }

    /// Recette d'un poste : résultat posé dans la sortie, entrées retirées de ses cases.
    fn station_craft(
        &mut self,
        inv: &mut PlayerInventory,
        station: crate::station::Station,
        action: crate::station::CraftAction,
        ex: &mut Executor,
        ctx: &mut crate::station::CraftContext,
    ) -> Result<(), String> {
        let slots: Vec<ItemStack> = inv.station.iter().map(|w| w.item.clone()).collect();
        let craft = crate::station::craft(station, action, &slots, &self.enchant_offer, ctx)?;
        for (slot, count) in craft.consume {
            let current = inv
                .slot_ref(InvKey::Station, slot)
                .map(|w| w.item.clone())
                .unwrap_or(ItemStack::AIR);
            if current.is_air() || current.count < count {
                return Err(format!("station slot {slot} has fewer than {count} items"));
            }
            let mut rest = current;
            rest.count -= count;
            if let Some(s) = inv.slot_mut(InvKey::Station, slot) {
                s.item = if rest.count == 0 {
                    ItemStack::AIR
                } else {
                    rest
                };
            }
            let net = station
                .slot_map()
                .iter()
                .find(|(_, core)| *core == slot)
                .map(|(net, _)| *net as u8)
                .unwrap_or(0);
            let info = SlotInfo {
                container_id: station_container_id(station, slot),
                slot_id: net,
                stack_id: 0,
                dynamic_id: None,
            };
            ex.record(&info, InvKey::Station, slot);
        }
        ex.station_craft = true;
        ex.set_next_created(Some(craft.output), false)
    }

    /// Poste ouvert, pour une action qui n'a de sens que dans un poste.
    fn open_station(&self) -> Result<crate::station::Station, String> {
        self.window
            .as_ref()
            .and_then(|w| w.station())
            .ok_or_else(|| "no station open".to_string())
    }

    fn resolve_slot_info(&self, info: &SlotInfo) -> Option<(InvKey, usize)> {
        if info.container_id == ui_id::DYNAMIC_CONTAINER {
            let id = i32::try_from(info.dynamic_id?).ok()?;
            let core = usize::from(info.slot_id);
            return (core < crate::bundle::SLOTS).then_some((InvKey::Bundle(id), core));
        }
        let (window_id, net_slot) = translate_container_ui(
            info.container_id,
            self.last_inventory_network_id,
            info.slot_id,
        )?;
        let (key, core) = self.locate_window_and_slot(window_id, net_slot)?;
        if let Some(crate::station::WindowSource::Entity { kind, .. }) =
            self.window.as_ref().map(|w| &w.source)
        {
            if key == InvKey::Window
                && !crate::entity_interact::entity_inventory::container_matches(
                    *kind,
                    core,
                    info.container_id,
                )
            {
                return None;
            }
        }
        // PMMP `slotExists`.
        (core < self.slot_count(key)).then_some((key, core))
    }

    fn slot_count(&self, key: InvKey) -> usize {
        match key {
            InvKey::Main => 36,
            InvKey::Offhand | InvKey::Cursor => 1,
            InvKey::Armor | InvKey::Craft2x2 => 4,
            InvKey::TradeInput => 2,
            InvKey::Bundle(_) => crate::bundle::SLOTS,
            InvKey::Window | InvKey::Station => self
                .window
                .as_ref()
                .map_or(0, crate::station::OpenWindow::size),
        }
    }

    /// PMMP `getBuilderInventoryAndSlot`.
    fn slot_for(&self, info: &SlotInfo) -> Result<(InvKey, usize), String> {
        self.resolve_slot_info(info).ok_or_else(|| {
            format!(
                "No open inventory matches container UI ID: {}, slot ID: {}",
                info.container_id, info.slot_id
            )
        })
    }

    /// PMMP `matchItemStack` : l'identifiant de pile envoyé par le client doit être celui de la case, sauf pour une
    /// case déjà changée par la même demande (désignée par l'identifiant de la demande). BDS 1.26.70.3 refuse un
    /// identifiant de source faux par `status` 49 (harnais `demandes-de-pile/refus-identifiant`) ; il accepte une
    /// destination dont l'identifiant diffère (suite `postes`, `enchantement`), que mc-rs ne vérifie donc pas.
    fn match_stack(
        &self,
        info: &SlotInfo,
        (key, core): (InvKey, usize),
        ex: &mut Executor,
        status: u8,
    ) -> Result<(), String> {
        if info.stack_id == ex.request_id {
            return Ok(());
        }
        let tracked = self
            .inventories
            .get(&key)
            .and_then(|e| e.item_stack_infos.get(&core))
            .copied();
        let matches = match tracked {
            Some(tracked) if info.stack_id < 0 => tracked.request_id == Some(info.stack_id),
            Some(tracked) => tracked.stack_id == info.stack_id,
            None => info.stack_id == 0,
        };
        if matches {
            return Ok(());
        }
        ex.failure_status = status;
        Err(format!(
            "identifiant de pile {} différent de celui de la case ({:?})",
            info.stack_id,
            tracked.map(|t| t.stack_id)
        ))
    }

    /// PMMP `removeItemFromSlot` : la sortie des fabrications (`CREATED_OUTPUT`, case 50) rend l'objet créé.
    fn remove_from_slot(
        &mut self,
        inv: &mut PlayerInventory,
        info: &SlotInfo,
        count: u16,
        ex: &mut Executor,
    ) -> Result<ItemStack, String> {
        if info.container_id == ui_id::CREATED_OUTPUT
            && info.slot_id == ui_slot::CREATED_ITEM_OUTPUT
        {
            return ex.take_created(count);
        }
        let (key, core) = self.slot_for(info)?;
        self.match_stack(
            info,
            (key, core),
            ex,
            ItemStackResponse::RESULT_INVALID_SOURCE,
        )?;
        ex.record(info, key, core);
        if count < 1 {
            return Err("Cannot take less than 1 items from a stack".into());
        }
        let slot = inv.slot_mut(key, core).ok_or("no such slot")?;
        if slot.item.is_air() {
            return Err("Cannot take items from an empty slot".into());
        }
        // BDS 1.26.70.3 prend ce que la pile a quand la demande en veut plus (`refus-quantite` : 32 demandés sur
        // une pile de 16, les 16 déplacés).
        let count = count.min(slot.item.count);
        let mut removed = slot.item.clone();
        removed.count = count;
        if slot.item.count == count {
            *slot = ItemStackWrapper::air();
        } else {
            slot.item.count -= count;
        }
        Ok(removed)
    }

    /// PMMP `addItemToSlot` : case vide, ou même objet (dans la limite de sa pile, comme dragonfly).
    fn add_to_slot(
        &mut self,
        inv: &mut PlayerInventory,
        info: &SlotInfo,
        item: ItemStack,
        count: u16,
        ex: &mut Executor,
    ) -> Result<(), String> {
        let (key, core) = self.slot_for(info)?;
        ex.record(info, key, core);
        if count < 1 {
            return Err("Cannot add less than 1 items to a stack".into());
        }
        self.check_window_accepts(key, core, &item)?;
        let result = self.place_in_slot(inv, key, core, item, count);
        // BDS 1.26.70.3 refuses with `CannotPlaceItem` (55) another item on an occupied bundle slot and a stack
        // that takes the bundle's content past 64 (suite `sacs`).
        if result.is_err() && matches!(key, InvKey::Bundle(_)) {
            ex.failure_status = ItemStackResponse::RESULT_CANNOT_PLACE_ITEM;
        }
        result
    }

    /// Puts `count` items of `item` in a slot: empty, or holding the same item within its stack size.
    fn place_in_slot(
        &self,
        inv: &mut PlayerInventory,
        key: InvKey,
        core: usize,
        item: ItemStack,
        count: u16,
    ) -> Result<(), String> {
        if let InvKey::Bundle(id) = key {
            check_bundle_accepts(inv, id, &item, count)?;
        }
        let slot = inv.slot_mut(key, core).ok_or("no such slot")?;
        let existing = if slot.item.is_air() {
            0
        } else {
            slot.item.count
        };
        if existing > 0 && !crate::block::container::same_item(&slot.item, &item) {
            return Err(
                "Can only add items to an empty slot, or a slot containing the same item".into(),
            );
        }
        if existing + count > crate::block::container::max_stack(&item) {
            return Err("stack would exceed its maximum size".into());
        }
        let mut new_item = item;
        new_item.count = existing + count;
        slot.item = new_item;
        Ok(())
    }

    pub(super) fn emit_slot_sync(
        &self,
        key: InvKey,
        core_slot: usize,
        wrapper: &ItemStackWrapper,
        out: &mut PacketOut,
    ) {
        // Détermine windowId + netSlot pour le sync.
        let entry = match self.inventories.get(&key) {
            Some(e) => e,
            None => return,
        };
        if key == InvKey::Station && self.station_has_own_window() {
            if let Some(window_id) = self.window_id_for(key) {
                self.send_inventory_slot_packets(window_id as u32, core_slot as u32, wrapper, out);
            }
        } else if let Some((_, core_to_net)) = &entry.complex_slot_map {
            if let Some(&net_slot) = core_to_net.get(&core_slot) {
                self.send_inventory_slot_packets(container_ids::UI as u32, net_slot, wrapper, out);
            }
        } else if let Some(window_id) = self.window_id_for(key) {
            if key == InvKey::Offhand {
                // Main secondaire : sa fenêtre entière, une case, comme BDS (`/replaceitem` du bouclier, du totem
                // et des flèches dans `survie-combat/armure-pose`).
                self.send_inventory_content_packets(
                    window_id as u32,
                    std::slice::from_ref(wrapper),
                    out,
                );
            } else {
                self.send_inventory_slot_packets(window_id as u32, core_slot as u32, wrapper, out);
            }
        }
    }

    /// PMMP `ItemStackResponseBuilder::build` : nom personnalisé et usure de chaque case reprise.
    pub(super) fn build_response(
        &self,
        inv: &PlayerInventory,
        request_id: i32,
        touched: &[(u8, Option<u32>, u8)],
    ) -> ItemStackResponse {
        let mut by_container: Vec<ItemStackResponseContainer> = Vec::new();
        for (interface_id, dynamic_id, slot_id) in touched {
            if *interface_id == ui_id::CREATED_OUTPUT {
                continue;
            }
            let located = if *interface_id == ui_id::DYNAMIC_CONTAINER {
                self.resolve_slot_info(&SlotInfo {
                    container_id: *interface_id,
                    dynamic_id: *dynamic_id,
                    slot_id: *slot_id,
                    stack_id: 0,
                })
            } else {
                translate_container_ui(*interface_id, self.last_inventory_network_id, *slot_id)
                    .and_then(|(window_id, net_slot)| {
                        self.locate_window_and_slot(window_id, net_slot)
                    })
            };
            let Some((key, core_slot)) = located else {
                continue;
            };
            let Some(wrapper) = inv.slot_ref(key, core_slot) else {
                continue;
            };
            let stack_id = self.stack_id_of(key, core_slot);
            let custom_name =
                crate::station::item_nbt::custom_name(&wrapper.item).unwrap_or_default();
            let resp_slot = ItemStackResponseSlot {
                slot: *slot_id,
                hotbar_slot: *slot_id,
                count: wrapper.item.count as u8,
                stack_id,
                // Nom filtré absent chez BDS 1.26.66.1 après un renommage à l'enclume (aucun filtre de texte).
                filtered_custom_name: None,
                custom_name,
                durability_correction: crate::durability::max_durability(&wrapper.item)
                    .map_or(0, |_| crate::durability::damage_of(&wrapper.item) as i32),
            };
            if let Some(c) = by_container
                .iter_mut()
                .find(|c| c.container_id == *interface_id && c.dynamic_id == *dynamic_id)
            {
                c.slots.push(resp_slot);
            } else {
                by_container.push(ItemStackResponseContainer {
                    container_id: *interface_id,
                    dynamic_id: *dynamic_id,
                    slots: vec![resp_slot],
                });
            }
        }
        ItemStackResponse::ok(request_id, by_container)
    }

    /// Une boîte de Shulker refuse une autre boîte (PMMP `ShulkerBoxInventory::canAddItem`), une case désactivée
    /// du crafteur reste vide, une case de monture ne prend que ce qu'elle accepte (selle, armure, tapis).
    fn check_window_accepts(
        &self,
        key: InvKey,
        core: usize,
        item: &ItemStack,
    ) -> Result<(), String> {
        if key != InvKey::Window || item.is_air() {
            return Ok(());
        }
        let kind = match self.window.as_ref().map(|w| &w.source) {
            Some(crate::station::WindowSource::Block { kind, .. }) => kind,
            Some(crate::station::WindowSource::Entity { kind, .. }) => {
                return if crate::entity_interact::entity_inventory::accepts(*kind, core, item) {
                    Ok(())
                } else {
                    Err("the mount slot does not accept this item".into())
                };
            }
            _ => return Ok(()),
        };
        match kind {
            crate::block_entities::BlockEntityKind::ShulkerBox
                if !crate::station::shulker::accepts(item) =>
            {
                Err("a shulker box cannot hold another shulker box".into())
            }
            crate::block_entities::BlockEntityKind::Crafter
                if core < 16 && self.crafter_disabled & (1 << core) != 0 =>
            {
                Err("crafter slot is disabled".into())
            }
            _ => Ok(()),
        }
    }

    fn swap_items(&self, inv: &mut PlayerInventory, a: (InvKey, usize), b: (InvKey, usize)) {
        let item_a = inv
            .slot_ref(a.0, a.1)
            .cloned()
            .unwrap_or_else(ItemStackWrapper::air);
        let item_b = inv
            .slot_ref(b.0, b.1)
            .cloned()
            .unwrap_or_else(ItemStackWrapper::air);
        if let Some(s) = inv.slot_mut(a.0, a.1) {
            *s = item_b;
        }
        if let Some(s) = inv.slot_mut(b.0, b.1) {
            *s = item_a;
        }
    }
}

/// `FullContainerName` of a bundle's content.
pub(super) fn bundle_container(id: i32) -> FullContainerName {
    FullContainerName {
        container_id: ui_id::DYNAMIC_CONTAINER,
        dynamic_id: Some(id as u32),
    }
}

/// `InventorySlot` of one bundle slot (window 125, the bundle as storage item with stack id 0, as BDS 1.26.70.3).
pub(super) fn bundle_slot_packet(
    id: i32,
    slot: usize,
    holder: &ItemStack,
    item: &ItemStackWrapper,
) -> (u32, Vec<u8>) {
    (
        packet_id::INVENTORY_SLOT,
        InventorySlot::encode_storage(
            crate::bundle::BUNDLE_WINDOW,
            slot as u32,
            &bundle_container(id),
            &ItemStackWrapper {
                stack_id: 0,
                item: holder.clone(),
            },
            item,
        ),
    )
}

/// The live bundle numbered `id` that the player holds (inventory, cursor, off hand, open window).
pub fn bundle_holder(inv: &PlayerInventory, id: i32) -> Option<ItemStack> {
    inv.slots
        .iter()
        .chain([&inv.cursor, &inv.offhand])
        .chain(inv.window.iter())
        .map(|w| &w.item)
        .find(|item| crate::bundle::id_of(item) == Some(id))
        .cloned()
}

/// Can `count` items of `item` go into the bundle `id` lent to `inv`? Not a banned item, not the bundle itself,
/// and the content stays within 64 (BDS 1.26.70.3: 5 + 60 refused, 5 + 56 accepted, suite `sacs`).
pub(super) fn check_bundle_accepts(
    inv: &PlayerInventory,
    id: i32,
    item: &ItemStack,
    count: u16,
) -> Result<(), String> {
    if !crate::bundle::accepts(item) || crate::bundle::id_of(item) == Some(id) {
        return Err("a bundle cannot hold this item".into());
    }
    let held: Vec<ItemStack> = inv
        .bundles
        .get(&id)
        .map(|slots| slots.iter().map(|w| w.item.clone()).collect())
        .unwrap_or_default();
    let added = crate::bundle::unit_weight(item) * u32::from(count);
    if crate::bundle::content_weight(&held) + added > crate::bundle::WEIGHT_LIMIT {
        return Err("the bundle would weigh more than 64".into());
    }
    Ok(())
}

/// Identifiant de conteneur (`ContainerUIIds`) d'une case de poste, pour la réponse.
pub(super) fn station_container_id(station: crate::station::Station, slot: usize) -> u8 {
    use crate::station::Station;
    match (station, slot) {
        (Station::Anvil, 0) => ui_id::ANVIL_INPUT,
        (Station::Anvil, _) => ui_id::ANVIL_MATERIAL,
        (Station::Enchanting, 0) => ui_id::ENCHANTING_INPUT,
        (Station::Enchanting, _) => ui_id::ENCHANTING_MATERIAL,
        (Station::Grindstone, 0) => ui_id::GRINDSTONE_INPUT,
        (Station::Grindstone, _) => ui_id::GRINDSTONE_ADDITIONAL,
        (Station::Stonecutter, _) => ui_id::STONECUTTER_INPUT,
        (Station::Loom, 0) => ui_id::LOOM_INPUT,
        (Station::Loom, 1) => ui_id::LOOM_DYE,
        (Station::Loom, _) => ui_id::LOOM_MATERIAL,
        (Station::Cartography, 0) => ui_id::CARTOGRAPHY_INPUT,
        (Station::Cartography, _) => ui_id::CARTOGRAPHY_ADDITIONAL,
        (Station::Smithing, 0) => ui_id::SMITHING_TABLE_INPUT,
        (Station::Smithing, 1) => ui_id::SMITHING_TABLE_MATERIAL,
        (Station::Smithing, _) => ui_id::SMITHING_TABLE_TEMPLATE,
        (Station::Beacon, _) => ui_id::BEACON_PAYMENT,
        (Station::Workbench, _) => ui_id::CRAFTING_INPUT,
    }
}

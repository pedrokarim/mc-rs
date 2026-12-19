//! Item stack requests: container ids, the executor and its response, bundles.

use super::*;

// ────────────────────────────────────────────────────────────────────────────
// ItemStackContainerIdTranslator + ItemStackRequestExecutor + ResponseBuilder
// ────────────────────────────────────────────────────────────────────────────

/// Port de `ItemStackContainerIdTranslator::translate()`.
/// (containerInterfaceId, currentWindowId, slotId) → (windowId, slotId). Les aperçus de résultat ne sont jamais
/// modifiés par le client : refusés.
pub(super) fn translate_container_ui(
    interface_id: u8,
    current_window_id: u8,
    slot_id: u8,
) -> Option<(u8, u32)> {
    use ui_id::*;
    Some(match interface_id {
        ARMOR => (container_ids::ARMOR, slot_id as u32),
        HOTBAR | INVENTORY | COMBINED_HOTBAR_AND_INVENTORY => {
            (container_ids::INVENTORY, slot_id as u32)
        }
        // PMMP HACK : le client envoie un mauvais slotId pour offhand → on force 0.
        OFFHAND => (container_ids::OFFHAND, 0),
        ANVIL_INPUT
        | ANVIL_MATERIAL
        | BEACON_PAYMENT
        | CARTOGRAPHY_ADDITIONAL
        | CARTOGRAPHY_INPUT
        | COMPOUND_CREATOR_INPUT
        | CRAFTING_INPUT
        | CREATED_OUTPUT
        | CURSOR
        | ENCHANTING_INPUT
        | ENCHANTING_MATERIAL
        | GRINDSTONE_ADDITIONAL
        | GRINDSTONE_INPUT
        | LAB_TABLE_INPUT
        | LOOM_DYE
        | LOOM_INPUT
        | LOOM_MATERIAL
        | MATERIAL_REDUCER_INPUT
        | MATERIAL_REDUCER_OUTPUT
        | SMITHING_TABLE_INPUT
        | SMITHING_TABLE_MATERIAL
        | SMITHING_TABLE_TEMPLATE
        | STONECUTTER_INPUT
        | TRADE2_INGREDIENT1
        | TRADE2_INGREDIENT2
        | TRADE_INGREDIENT1
        | TRADE_INGREDIENT2 => (container_ids::UI, slot_id as u32),
        // Le crafteur (absent de PMMP) est un conteneur de bloc comme les autres.
        BARREL
        | BLAST_FURNACE_INGREDIENT
        | BREWING_STAND_FUEL
        | BREWING_STAND_INPUT
        | BREWING_STAND_RESULT
        | FURNACE_FUEL
        | FURNACE_INGREDIENT
        | FURNACE_RESULT
        | HORSE_EQUIP
        | LEVEL_ENTITY
        | SHULKER_BOX
        | SMOKER_INGREDIENT
        | CRAFTER => (current_window_id, slot_id as u32),
        _ => return None,
    })
}

/// Résultat d'un `process_item_stack_request` : paquets à envoyer + items à
/// faire spawner dans le monde.
pub struct ProcessOutcome {
    pub packets: PacketOut,
    pub drops: Vec<ItemStack>,
    /// La demande a été acceptée (les effets du poste sont à appliquer).
    pub accepted: bool,
    /// Cases du poste touchées (pour recalculer les options de la table d'enchantement).
    pub station_touched: bool,
}

/// Objet fabriqué en attente d'être pris (PMMP `nextCreatedItem`, `createdItemFromCreativeInventory`,
/// `createdItemsTakenCount`).
pub(super) struct CreatedItem {
    item: ItemStack,
    creative: bool,
    taken: u16,
}

/// État d'une demande en cours de traitement.
pub(super) struct Executor {
    /// Slots named by the request: container, dynamic number (a bundle's), slot.
    touched: Vec<(u8, Option<u32>, u8)>,
    touched_logical: Vec<(InvKey, usize)>,
    created: Option<CreatedItem>,
    pub(super) drops: Vec<ItemStack>,
    /// Échanges payés à publier seulement si la demande entière est acceptée.
    pub(super) trade_events: Vec<crate::entity_interact::trading::TradeEvent>,
    /// Une recette de poste (enclume, meule…) a été faite : les `Consume` du client ne retirent rien, le poste a
    /// déjà pris ses entrées (dragonfly `handleCraftRecipeOptional`, etc.).
    pub(super) station_craft: bool,
    /// Recette d'établi ou de grille 2x2 en cours (PMMP `CraftingTransaction`).
    pub(super) crafting: bool,
    /// Identifiant de la demande : une case changée plus tôt dans la même demande est désignée par lui.
    pub(super) request_id: i32,
    /// Code de refus de BDS pour l'action qui échoue (`ItemStackNetResult`), 1 (`Error`) par défaut.
    pub(super) failure_status: u8,
}

impl Executor {
    pub(super) fn record(&mut self, info: &SlotInfo, key: InvKey, core: usize) {
        let named = (info.container_id, info.dynamic_id, info.slot_id);
        if !self.touched.contains(&named) {
            self.touched.push(named);
        }
        if !self.touched_logical.contains(&(key, core)) {
            self.touched_logical.push((key, core));
        }
    }

    /// PMMP `setNextCreatedItem` : l'objet précédent doit avoir été pris en entier (sauf en créatif).
    pub(super) fn set_next_created(
        &mut self,
        item: Option<ItemStack>,
        creative: bool,
    ) -> Result<(), String> {
        if let Some(prev) = &self.created {
            if !prev.creative && prev.taken < prev.item.count {
                return Err("Not all of the previous created item was taken".into());
            }
        }
        self.created = item
            .filter(|i| !i.is_air() && i.count > 0)
            .map(|item| CreatedItem {
                item,
                creative,
                taken: 0,
            });
        Ok(())
    }

    /// PMMP `takeCreatedItem`.
    pub(super) fn take_created(&mut self, count: u16) -> Result<ItemStack, String> {
        if count < 1 {
            return Err("Cannot take less than 1 created item".into());
        }
        let created = self
            .created
            .as_mut()
            .ok_or("No created item is waiting to be taken")?;
        if !created.creative && count > created.item.count - created.taken {
            return Err(format!(
                "Not enough created items available to be taken (have {}, tried to take {count})",
                created.item.count - created.taken
            ));
        }
        created.taken += count;
        let mut taken = created.item.clone();
        taken.count = count;
        if !created.creative && created.taken >= created.item.count {
            self.created = None;
        }
        Ok(taken)
    }
}

impl InventoryManager {
    /// Recette d'établi désignée par le client (`CraftRecipe`), vérifiée
    /// contre la grille : celle de l'établi ouvert, sinon la grille 2x2. Refusée si l'identifiant est inconnu, si
    /// la recette n'est pas une recette d'établi (four, tailleur de pierre…), ou si c'est une recette à données :
    /// son résultat doit reprendre le NBT de l'entrée (contenu d'une boîte de Shulker…), ce que le serveur ne sait
    /// pas faire.
    pub(super) fn match_recipe_by_net_id(
        &self,
        inv: &PlayerInventory,
        net_id: u32,
    ) -> Option<(ItemStack, bool)> {
        use crate::crafting::{CraftingRecipeRef, CRAFTING_TABLE};
        let db = crate::crafting::RECIPE_DB.get()?;
        let workbench = self.window.as_ref().and_then(|w| w.station())
            == Some(crate::station::Station::Workbench);
        let (grid, size): (Vec<ItemStack>, usize) = if workbench {
            (inv.station.iter().map(|w| w.item.clone()).collect(), 3)
        } else {
            (inv.craft_grid.iter().map(|w| w.item.clone()).collect(), 2)
        };
        if grid.iter().all(|s| s.is_air()) {
            return None;
        }
        if db.multi.iter().any(|m| {
            m.net_id == net_id
                && crate::recipes_bds::parse_uuid(crate::block::tiles::DECORATED_POT_RECIPE).ok()
                    == Some(m.uuid)
        }) {
            let restored = crate::block::tiles::all_sherds(&grid);
            return (size == 3)
                .then(|| crate::block::tiles::decorated_pot_craft(&grid))
                .flatten()
                .map(|pot| (pot, restored));
        }
        let output = match db.recipe_by_net_id(net_id)? {
            CraftingRecipeRef::Shaped(r) if r.info.block == CRAFTING_TABLE => {
                r.matches(&grid, size).then_some(&r.output)?
            }
            CraftingRecipeRef::Shapeless(r) if r.info.block == CRAFTING_TABLE => {
                r.matches(&grid).then_some(&r.output)?
            }
            _ => return None,
        };
        output.first().cloned().map(|item| (item, false))
    }

    pub fn new_item_stack_id_pub(&mut self) -> i32 {
        self.new_item_stack_id()
    }

    /// Port de `ItemStackRequestExecutor::generateInventoryTransaction()` +
    /// `ItemStackResponseBuilder::build()`. Applique chaque action sur
    /// `inv` ; une action refusée annule toute la demande (inventaire remis dans son état d'avant, comme PMMP qui
    /// n'exécute la transaction qu'une fois toutes les actions validées). Les recettes des postes passent par
    /// `station::craft`, qui consigne ses effets (niveaux dépensés, enclume usée…) dans `ctx`.
    pub fn process_item_stack_request(
        &mut self,
        inv: &mut PlayerInventory,
        request: &ItemStackRequest,
        ctx: &mut crate::station::CraftContext,
    ) -> ProcessOutcome {
        self.set_current_item_stack_request_id(Some(request.request_id));
        self.lend_bundles(inv, request);
        let snapshot = inv.clone();
        let mut ex = Executor {
            touched: Vec::new(),
            touched_logical: Vec::new(),
            created: None,
            drops: Vec::new(),
            trade_events: Vec::new(),
            station_craft: false,
            crafting: false,
            request_id: request.request_id,
            failure_status: ItemStackResponse::RESULT_ERROR,
        };

        let mut result = Ok(());
        for (index, action) in request.actions.iter().enumerate() {
            if let Err(e) = self.process_action(inv, request, action, &mut ex, ctx) {
                result = Err(format!("action {index} : {e}"));
                break;
            }
        }
        if result.is_ok() {
            result = ex.set_next_created(None, false);
        }
        // Réponse BDS 65 si l'une des actions retire une pièce maudite de l'armure en survie.
        let removed_bound_armor = result.is_ok()
            && !ctx.creative
            && snapshot
                .armor
                .iter()
                .zip(&inv.armor)
                .any(|(before, after)| {
                    !item_stack_equals(&before.item, &after.item) && has_binding_curse(&before.item)
                });
        if removed_bound_armor {
            result = Err("retrait d'une pièce liée".to_owned());
        }

        let mut outcome = ProcessOutcome {
            packets: Vec::new(),
            drops: Vec::new(),
            accepted: result.is_ok(),
            station_touched: ex
                .touched_logical
                .iter()
                .any(|(k, _)| *k == InvKey::Station),
        };
        if let Err(e) = result {
            tracing::debug!("ItemStackRequest {} refusée : {e}", request.request_id);
            *inv = snapshot;
            ctx.effects = Default::default();
            outcome.station_touched = false;
            outcome.packets.push((
                packet_id::ITEM_STACK_RESPONSE,
                ItemStackResponse::failure(
                    request.request_id,
                    if removed_bound_armor {
                        ItemStackResponse::RESULT_CANNOT_REMOVE_ITEM
                    } else {
                        ex.failure_status
                    },
                )
                .encode(),
            ));
            self.set_current_item_stack_request_id(None);
            inv.bundles.clear();
            return outcome;
        }
        outcome.drops = std::mem::take(&mut ex.drops);
        self.trade.commit_payments(ex.trade_events);

        // Re-track les slots modifiés (assigne de nouveaux stackIds liés à ce
        // requestId) avant de construire la réponse, comme PMMP fait via le
        // listener `onSlotChange` qui passe par `trackItemStack`. Aucun
        // InventorySlot : PMMP enregistre la prédiction de chaque case avant
        // `execute()` (`addTransactionPredictedSlotChanges`), la case changée
        // n'entre donc pas dans `pendingSyncs` ; BDS 1.26.66.1 n'en envoie pas
        // non plus (suite inventaire du banc).
        let mut bundle_slots: PacketOut = Vec::new();
        for (key, core) in &ex.touched_logical {
            let item = inv
                .slot_ref(*key, *core)
                .map(|w| w.item.clone())
                .unwrap_or(ItemStack::AIR);
            let item_air = item.is_air();
            let info = self.track_item_stack(*key, *core, &item, Some(request.request_id));
            if *key == InvKey::Window {
                if let Some(wrapper) = inv.slot_ref(*key, *core) {
                    self.pending_window_writes
                        .push((*core, wrapper.item.clone()));
                }
            }
            if let Some(slot) = inv.slot_mut(*key, *core) {
                slot.stack_id = info.stack_id;
            }
            // Case de la fenêtre ouverte changée par la demande : BDS 1.26.70.3 la renvoie au tick suivant (suite
            // `postes`, balise), et aussitôt, avant la réponse, pour un bloc conteneur (`demandes-de-pile/coffre`).
            if *key == InvKey::Window {
                outcome.packets.extend(self.sync_slot(inv, *key, *core));
            }
            // shortcut: renvoi au tick suivant relevé pour la balise seule ; les autres postes n'en ont pas chez BDS
            // (suites `postes` et `cartes`), le four en a d'autres, liés à la cuisson, à mesurer à part
            if *key == InvKey::Window || (*key == InvKey::Station && self.window_is_beacon()) {
                self.window_slot_resends.push((*key, *core));
            }
            // BDS 1.26.66.1 renvoie pourtant la pièce d'armure posée par la demande, en un seul InventorySlot
            // (fenêtre 120), sans la case vidée qui précède chez PMMP (`survie-combat/armure`).
            // shortcut: seule la pose d'une pièce est mesurée, relever le retrait d'une pièce s'il diffère
            // A bundle slot changed by the request: BDS 1.26.70.3 sends it back right after the response, in window
            // 125 with the bundle as storage item (suite `sacs`).
            if let InvKey::Bundle(id) = *key {
                if let (Some(holder), Some(slot)) =
                    (bundle_holder(inv, id), inv.slot_ref(*key, *core))
                {
                    bundle_slots.push(bundle_slot_packet(id, *core, &holder, slot));
                }
            }
            if *key == InvKey::Armor && !item_air {
                if let (Some(window_id), Some(slot)) =
                    (self.window_id_for(*key), inv.slot_ref(*key, *core))
                {
                    outcome.packets.push((
                        packet_id::INVENTORY_SLOT,
                        InventorySlot::encode(window_id as u32, *core as u32, slot),
                    ));
                }
            }
        }

        let response = self.build_response(inv, request.request_id, &ex.touched);
        outcome
            .packets
            .push((packet_id::ITEM_STACK_RESPONSE, response.encode()));
        outcome.packets.extend(bundle_slots);
        self.set_current_item_stack_request_id(None);
        for (id, slots) in std::mem::take(&mut inv.bundles) {
            crate::bundle::set_contents(id, slots.into_iter().map(|w| w.item).collect());
        }
        outcome
    }

    /// Lends to `inv.bundles` the slots of the bundles the request names (container 63), if the player holds them.
    fn lend_bundles(&mut self, inv: &mut PlayerInventory, request: &ItemStackRequest) {
        inv.bundles.clear();
        for action in &request.actions {
            let infos: Vec<&SlotInfo> = match action {
                StackRequestAction::Take {
                    source,
                    destination,
                    ..
                }
                | StackRequestAction::Place {
                    source,
                    destination,
                    ..
                }
                | StackRequestAction::Swap {
                    source,
                    destination,
                } => vec![source, destination],
                StackRequestAction::Drop { source, .. }
                | StackRequestAction::Destroy { source, .. } => vec![source],
                _ => Vec::new(),
            };
            for info in infos {
                let Some(id) = info
                    .dynamic_id
                    .filter(|_| info.container_id == ui_id::DYNAMIC_CONTAINER)
                    .and_then(|id| i32::try_from(id).ok())
                else {
                    continue;
                };
                if inv.bundles.contains_key(&id) || bundle_holder(inv, id).is_none() {
                    continue;
                }
                let slots = crate::bundle::contents(id)
                    .into_iter()
                    .enumerate()
                    .map(|(slot, item)| ItemStackWrapper {
                        stack_id: self.stack_id_of(InvKey::Bundle(id), slot),
                        item,
                    })
                    .collect();
                inv.bundles.insert(id, slots);
            }
        }
    }

    /// Whole content of a live bundle held by the player (window 125, container 63 with its number, the bundle as
    /// storage item), as BDS 1.26.70.3 sends it after the inventory at login and after the bundle is picked up
    /// (suite `sacs`).
    pub fn bundle_content_packet(&mut self, id: i32, holder: &ItemStack) -> (u32, Vec<u8>) {
        let wrappers: Vec<ItemStackWrapper> = crate::bundle::contents(id)
            .into_iter()
            .enumerate()
            .map(|(slot, item)| {
                let info = self.track_item_stack(InvKey::Bundle(id), slot, &item, None);
                ItemStackWrapper {
                    stack_id: info.stack_id,
                    item,
                }
            })
            .collect();
        (
            packet_id::INVENTORY_CONTENT,
            InventoryContent::encode_storage(
                crate::bundle::BUNDLE_WINDOW,
                &wrappers,
                &bundle_container(id),
                &ItemStackWrapper {
                    stack_id: 0,
                    item: holder.clone(),
                },
            ),
        )
    }

    /// One slot of a live bundle sent again after the server changed it (click in the air).
    pub fn bundle_slot_sync(&mut self, id: i32, slot: usize, holder: &ItemStack) -> (u32, Vec<u8>) {
        let item = crate::bundle::contents(id)
            .get(slot)
            .cloned()
            .unwrap_or(ItemStack::AIR);
        self.bundle_slot_sync_as(id, slot, holder, item)
    }

    /// One slot of a live bundle sent as holding `item` (the bundle thrown: its slots sent back empty).
    pub fn bundle_slot_sync_as(
        &mut self,
        id: i32,
        slot: usize,
        holder: &ItemStack,
        item: ItemStack,
    ) -> (u32, Vec<u8>) {
        let info = self.track_item_stack(InvKey::Bundle(id), slot, &item, None);
        bundle_slot_packet(
            id,
            slot,
            holder,
            &ItemStackWrapper {
                stack_id: info.stack_id,
                item,
            },
        )
    }
}

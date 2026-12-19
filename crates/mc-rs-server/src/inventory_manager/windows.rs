//! Ids, windows opened and closed, and the contents sent with them.

use super::*;

impl InventoryManager {
    pub fn new() -> Self {
        let mut mgr = Self {
            inventories: HashMap::new(),
            network_id_to_key: HashMap::new(),
            complex_slot_to_key: HashMap::new(),
            last_inventory_network_id: container_ids::FIRST,
            current_window_type: window_types::CONTAINER,
            next_item_stack_id: 1,
            current_item_stack_request_id: None,
            pending_close_window_id: None,
            pending_open: None,
            window: None,
            client_selected_hotbar_slot: -1,
            full_sync_requested: false,
            contents_sync_requested: Vec::new(),
            trade: Default::default(),
            pending_window_writes: Vec::new(),
            enchant_offer: Default::default(),
            next_enchanting_option_id: 100_000,
            closed_windows: Vec::new(),
            window_data_sent: Vec::new(),
            crafter_disabled: 0,
            window_content_resend: false,
            window_slot_resends: Vec::new(),
            bundle_contents_requested: Vec::new(),
        };
        // PMMP `__construct` :
        //   add(INVENTORY, main); add(OFFHAND, offhand); add(ARMOR, armor);
        //   addComplex(UIInventorySlotOffset::CURSOR, cursor);
        //   addComplex(UIInventorySlotOffset::CRAFTING2X2_INPUT, craftGrid);
        mgr.add(container_ids::INVENTORY, InvKey::Main);
        mgr.add(container_ids::OFFHAND, InvKey::Offhand);
        mgr.add(container_ids::ARMOR, InvKey::Armor);
        mgr.add_complex(vec![(ui_slot::CURSOR, 0)], InvKey::Cursor);
        mgr.add_complex(
            (0..4)
                .map(|i| (ui_slot::CRAFTING2X2_INPUT_START + i, i as usize))
                .collect(),
            InvKey::Craft2x2,
        );
        mgr.add_complex(
            (0..2)
                .map(|i| (ui_slot::TRADE2_INGREDIENT_START + i, i as usize))
                .collect(),
            InvKey::TradeInput,
        );
        mgr
    }

    pub(super) fn new_item_stack_id(&mut self) -> i32 {
        let id = self.next_item_stack_id;
        self.next_item_stack_id += 1;
        id
    }

    fn associate_id_with_key(&mut self, id: u8, key: InvKey) {
        self.network_id_to_key.insert(id, key);
    }

    fn add(&mut self, id: u8, key: InvKey) {
        self.inventories.entry(key).or_default();
        self.associate_id_with_key(id, key);
    }

    fn add_complex(&mut self, slot_map_pairs: Vec<(u32, usize)>, key: InvKey) {
        let mut net_to_core = HashMap::new();
        let mut core_to_net = HashMap::new();
        for (net, core) in &slot_map_pairs {
            net_to_core.insert(*net, *core);
            core_to_net.insert(*core, *net);
            self.complex_slot_to_key.insert(*net, key);
        }
        let entry = InvEntry {
            complex_slot_map: Some((net_to_core, core_to_net)),
            ..Default::default()
        };
        self.inventories.insert(key, entry);
    }

    /// PMMP `getNewWindowId()` : `max(FIRST, (last + 1) % LAST)`.
    fn get_new_window_id(&mut self) -> u8 {
        let next = (self.last_inventory_network_id as u16 + 1) % container_ids::LAST as u16;
        self.last_inventory_network_id = (next as u8).max(container_ids::FIRST);
        self.last_inventory_network_id
    }

    /// Ouvre une fenêtre de commerce (UpdateTrade, type 15) et renvoie son identifiant.
    pub fn open_trade_window(&mut self) -> u8 {
        let window_id = self.get_new_window_id();
        self.associate_id_with_key(window_id, InvKey::TradeInput);
        self.current_window_type = 15;
        self.trade.window_id = Some(window_id);
        window_id
    }

    /// Nom de conteneur des InventoryContent : BDS 1.26.70.3 envoie toujours le conteneur 0, sans identifiant
    /// dynamique, pour toutes les fenêtres (PMMP y mettait `lastInventoryNetworkId`).
    fn full_container_name(&self) -> FullContainerName {
        FullContainerName::new(0)
    }

    /// Contenu d'une fenêtre en un seul InventoryContent, comme BDS 1.26.70.3. PMMP l'envoyait vidé d'abord,
    /// parce que le client ignore un nouvel identifiant de pile sur un objet inchangé ; BDS garde l'identifiant
    /// tant que l'objet ne change pas (`stack_id_for`), le vidage n'a plus d'objet.
    pub(super) fn send_inventory_content_packets(
        &self,
        window_id: u32,
        wrappers: &[ItemStackWrapper],
        out: &mut PacketOut,
    ) {
        out.push((
            packet_id::INVENTORY_CONTENT,
            InventoryContent::encode_items(window_id, wrappers, &self.full_container_name()),
        ));
    }

    /// Une case en un seul InventorySlot, sans nom de conteneur, comme BDS 1.26.70.3.
    pub(super) fn send_inventory_slot_packets(
        &self,
        window_id: u32,
        net_slot: u32,
        wrapper: &ItemStackWrapper,
        out: &mut PacketOut,
    ) {
        out.push((
            packet_id::INVENTORY_SLOT,
            InventorySlot::encode(window_id, net_slot, wrapper),
        ));
    }

    /// Identifiant de pile d'une case qui porte `item` : le même tant que la case garde le même objet, un
    /// nouveau sinon, 0 pour une case vide.
    pub(super) fn stack_id_for(&mut self, key: InvKey, slot: usize, item: &ItemStack) -> i32 {
        if item.is_air() {
            if let Some(entry) = self.inventories.get_mut(&key) {
                entry.tracked_items.remove(&slot);
            }
            return 0;
        }
        let kept = self.inventories.get(&key).and_then(|entry| {
            let info = entry.item_stack_infos.get(&slot)?;
            let tracked = entry.tracked_items.get(&slot)?;
            (info.stack_id != 0 && item_stack_equals(tracked, item)).then_some(info.stack_id)
        });
        let stack_id = match kept {
            Some(id) => id,
            None => self.new_item_stack_id(),
        };
        self.inventories
            .entry(key)
            .or_default()
            .tracked_items
            .insert(slot, item.clone());
        stack_id
    }

    pub(super) fn track_item_stack(
        &mut self,
        key: InvKey,
        slot: usize,
        item: &ItemStack,
        request_id: Option<i32>,
    ) -> ItemStackInfo {
        let stack_id = self.stack_id_for(key, slot, item);
        let info = ItemStackInfo {
            request_id,
            stack_id,
        };
        self.inventories
            .entry(key)
            .or_default()
            .item_stack_infos
            .insert(slot, info);
        info
    }

    /// Cases d'un inventaire avec leurs identifiants de pile (`size` cases, vides au-delà de l'inventaire).
    fn tracked_contents(
        &mut self,
        inv: &PlayerInventory,
        key: InvKey,
        size: usize,
    ) -> Vec<ItemStackWrapper> {
        // Prédictions et cases en attente oubliées avant de renvoyer l'inventaire (PMMP `syncContents`).
        if let Some(e) = self.inventories.get_mut(&key) {
            e.predictions.clear();
            e.pending_syncs.clear();
        }
        let real_size = inv.inventory_size(key);
        (0..size)
            .map(|slot| {
                let item = if slot < real_size {
                    inv.slot_ref(key, slot)
                        .map(|w| w.item.clone())
                        .unwrap_or(ItemStack::AIR)
                } else {
                    ItemStack::AIR
                };
                let info = self.track_item_stack(key, slot, &item, None);
                ItemStackWrapper {
                    stack_id: info.stack_id,
                    item,
                }
            })
            .collect()
    }

    /// Fenêtre d'interface (124) entière, comme BDS 1.26.70.3 : 57 cases où chaque inventaire branché sur
    /// l'interface (curseur, grille 2 × 2, commerce, poste ouvert) pose ses cases.
    fn sync_ui_window(&mut self, inv: &PlayerInventory, out: &mut PacketOut) {
        let mut contents = vec![ItemStackWrapper::air(); UI_WINDOW_SIZE];
        let keys: Vec<InvKey> = self
            .inventories
            .iter()
            .filter(|(_, e)| e.complex_slot_map.is_some())
            .map(|(k, _)| *k)
            .collect();
        for key in keys {
            let size = inv.inventory_size(key);
            let wrappers = self.tracked_contents(inv, key, size);
            let Some((_, core_to_net)) = self
                .inventories
                .get(&key)
                .and_then(|e| e.complex_slot_map.as_ref())
            else {
                continue;
            };
            for (core, wrapper) in wrappers.into_iter().enumerate() {
                if let Some(&net) = core_to_net.get(&core) {
                    if let Some(target) = contents.get_mut(net as usize) {
                        *target = wrapper;
                    }
                }
            }
        }
        self.send_inventory_content_packets(container_ids::UI as u32, &contents, out);
    }

    /// Équivalent de `syncContents()` : le contenu complet d'un inventaire, en un InventoryContent. Un inventaire
    /// branché sur l'interface renvoie toute la fenêtre 124, comme BDS.
    pub fn sync_contents(&mut self, inv: &PlayerInventory, key: InvKey, out: &mut PacketOut) {
        if key == InvKey::Station {
            self.sync_station_window(inv, out);
            return;
        }
        let is_complex = self
            .inventories
            .get(&key)
            .is_some_and(|e| e.complex_slot_map.is_some());
        if is_complex {
            self.sync_ui_window(inv, out);
            return;
        }
        let size = match key {
            InvKey::Armor => ARMOR_WINDOW_SIZE,
            _ => inv.inventory_size(key),
        };
        let contents = self.tracked_contents(inv, key, size);
        if let Some(window_id) = self.window_id_for(key) {
            self.send_inventory_content_packets(window_id as u32, &contents, out);
        }
    }

    /// Poste ouvert (enclume, enchantement, balise…) : ses cases dans sa propre fenêtre, comme BDS 1.26.70.3
    /// (suite `postes` : fenêtre de la balise à 1 case, de l'enchantement à 2, de la forge à 3). L'établi n'en a
    /// pas : sa grille est dans l'interface, et BDS n'envoie que l'inventaire du joueur à son ouverture.
    fn sync_station_window(&mut self, inv: &PlayerInventory, out: &mut PacketOut) {
        let Some(station) = self
            .window
            .as_ref()
            .and_then(crate::station::OpenWindow::station)
        else {
            return;
        };
        if station != crate::station::Station::Workbench {
            let size = inv.inventory_size(InvKey::Station);
            let mut contents = self.tracked_contents(inv, InvKey::Station, size);
            contents.resize(station.bds_window_size().max(size), ItemStackWrapper::air());
            if let Some(window_id) = self.window_id_for(InvKey::Station) {
                self.send_inventory_content_packets(window_id as u32, &contents, out);
            }
        }
    }

    pub(super) fn window_is_beacon(&self) -> bool {
        self.window
            .as_ref()
            .and_then(crate::station::OpenWindow::station)
            == Some(crate::station::Station::Beacon)
    }

    pub(super) fn station_has_own_window(&self) -> bool {
        self.window
            .as_ref()
            .and_then(crate::station::OpenWindow::station)
            .is_some_and(|station| station != crate::station::Station::Workbench)
    }

    /// Window of an inventory. The player's inventory is also reachable through the window of its open screen: the
    /// lowest number wins, 0, the window of BDS 1.26.70.3's `InventoryContent`. The `HashMap` order picked one of the
    /// two at random, and `/give` with the inventory open sent it to window 2 (suite `sacs`).
    pub(super) fn window_id_for(&self, key: InvKey) -> Option<u8> {
        self.network_id_to_key
            .iter()
            .filter(|(_, k)| **k == key)
            .map(|(id, _)| *id)
            .min()
    }

    /// `syncAll()` : tout l'inventaire renvoyé dans l'ordre de BDS 1.26.70.3 (à la connexion, après `/give`,
    /// `/clear` ou `/replaceitem`) : fenêtres 0, 120, 124 et 119, puis `PlayerHotbar` qui sélectionne la case
    /// tenue.
    pub fn sync_all(&mut self, inv: &PlayerInventory, out: &mut PacketOut) {
        self.sync_contents(inv, InvKey::Main, out);
        self.sync_contents(inv, InvKey::Armor, out);
        self.sync_ui_window(inv, out);
        self.sync_contents(inv, InvKey::Offhand, out);
        let hotbar = PlayerHotbar {
            selected_slot: u32::from(inv.held_slot),
            window_id: container_ids::INVENTORY,
            select: true,
        };
        out.push((packet_id::PLAYER_HOTBAR, hotbar.encode()));
    }

    /// `syncSelectedHotbarSlot()` — MobEquipment avec le stackId tracké du slot main.
    pub fn sync_selected_hotbar_slot(
        &mut self,
        inv: &PlayerInventory,
        entity_runtime_id: u64,
        out: &mut PacketOut,
    ) {
        let selected = inv.held_slot as i32;
        if selected == self.client_selected_hotbar_slot {
            return;
        }
        let stack_id = self
            .inventories
            .get(&InvKey::Main)
            .and_then(|e| e.item_stack_infos.get(&(selected as usize)))
            .map(|i| i.stack_id)
            .unwrap_or(0);
        let held = inv
            .slot_ref(InvKey::Main, selected as usize)
            .cloned()
            .unwrap_or_else(ItemStackWrapper::air);
        let wrapper = ItemStackWrapper {
            stack_id,
            item: held.item,
        };
        out.push((
            packet_id::MOB_EQUIPMENT,
            MobEquipment::encode_item(entity_runtime_id, &wrapper, selected as u8),
        ));
        self.client_selected_hotbar_slot = selected;
    }

    /// `onClientSelectHotbarSlot()` — le client vient de sélectionner un slot hotbar.
    pub fn on_client_select_hotbar_slot(&mut self, slot: i32) {
        self.client_selected_hotbar_slot = slot;
    }

    /// `onClientOpenMainInventory()` — touche E côté client.
    ///
    /// Port fidèle `InventoryManager.php:394-408` :
    ///   1. `onCurrentWindowRemove()` — si une window dynamique tracké, envoyer
    ///      ContainerClose + poser `pendingCloseWindowId`
    ///   2. `openWindowDeferred` — si close pending, store callback et attendre
    ///      le ACK client via `onClientRemoveWindow`
    ///   3. Quand exécuté : `windowId = getNewWindowId()` (dynamique !),
    ///      `associateIdWithInventory(windowId, mainInv)`, puis ContainerOpen.
    ///
    /// Le ContainerOpen suit BDS 1.26.66.1 et pas PMMP (`entityInv` : entité du
    /// joueur, position 0, 0, 0) : aucune entité (-1) et le bloc des yeux du
    /// joueur, `eye_block` (relevé debout sur une dalle : yeux en y = 202,12,
    /// position y = 202).
    pub fn on_client_open_main_inventory(&mut self, eye_block: [i32; 3], out: &mut PacketOut) {
        self.on_current_window_remove(out);
        if self.pending_close_window_id.is_some() {
            self.pending_open = Some(PendingOpen::MainInventory(eye_block));
            return;
        }
        self.do_open_main_inventory(eye_block, out);
    }

    /// Partie callback de `onClientOpenMainInventory` (exécutée immédiatement
    /// ou après ACK client selon l'état de pending_close).
    fn do_open_main_inventory(&mut self, eye_block: [i32; 3], out: &mut PacketOut) {
        let window_id = self.get_new_window_id();
        self.associate_id_with_key(window_id, InvKey::Main);
        self.current_window_type = window_types::INVENTORY;
        out.push((
            packet_id::CONTAINER_OPEN,
            ContainerOpen {
                window_id,
                window_type: 0xFF, // -1 = INVENTORY
                position: eye_block,
                actor_unique_id: -1,
            }
            .encode(),
        ));
    }

    /// PMMP `onCurrentWindowChange` : ferme la fenêtre courante, puis ouvre `window` (tout de suite, ou après
    /// l'accusé de fermeture du client). Les cases (`PlayerInventory::window` ou `station`) sont déjà remplies.
    pub fn on_current_window_change(
        &mut self,
        inv: &PlayerInventory,
        window: crate::station::OpenWindow,
        out: &mut PacketOut,
    ) {
        self.on_current_window_remove(out);
        if self.pending_close_window_id.is_some() {
            self.pending_open = Some(PendingOpen::Window(window));
            return;
        }
        self.do_open_window(inv, window, out);
    }

    /// PMMP `onCurrentWindowChange`, partie différée : numéro de fenêtre, cases branchées (sur la fenêtre UI pour
    /// un poste, `addComplexDynamic`), `ContainerOpen` (`ContainerOpenPacket::blockInv`), puis contenu.
    fn do_open_window(
        &mut self,
        inv: &PlayerInventory,
        mut window: crate::station::OpenWindow,
        out: &mut PacketOut,
    ) {
        let key = match window.station() {
            Some(station) => {
                self.add_complex(station.slot_map().to_vec(), InvKey::Station);
                InvKey::Station
            }
            None => {
                self.inventories.insert(InvKey::Window, InvEntry::default());
                InvKey::Window
            }
        };
        let window_id = self.get_new_window_id();
        self.associate_id_with_key(window_id, key);
        window.window_id = window_id;
        let window_type = window.window_type();
        // BDS 1.26.70.3 (suites `alambic` et `survie-outils`) : toutes les propriétés du four ou de l'alambic
        // avant `ContainerOpen`, puis au tick suivant celles qui diffèrent de zéro, comme si rien n'avait été
        // envoyé.
        for &(property, value) in &window.data {
            out.push((
                packet_id::CONTAINER_SET_DATA,
                mc_rs_proto::packets::station::ContainerSetData {
                    window_id,
                    property,
                    value,
                }
                .encode(),
            ));
        }
        self.window_data_sent = window.data.iter().map(|&(p, _)| (p, 0)).collect();
        out.push(match window.source {
            crate::station::WindowSource::Entity {
                unique_id, kind, ..
            } => crate::entity_interact::entity_inventory::open_packet(
                kind, window_id, window.pos, unique_id,
            ),
            _ => (
                packet_id::CONTAINER_OPEN,
                ContainerOpen {
                    window_id,
                    window_type,
                    position: window.pos,
                    actor_unique_id: -1,
                }
                .encode(),
            ),
        });
        self.current_window_type = window_type as i8;
        // BDS 1.26.70.3 (suite `postes`) : contenu de la fenêtre, tout l'inventaire du joueur et PlayerHotbar, puis
        // le contenu de la fenêtre à nouveau ; une troisième fois au tick suivant pour les conteneurs de rangement
        // et la balise.
        // shortcut: entonnoir, distributeur, dropper et montures non relevés, traités comme le four (pas de
        // troisième envoi) ; à mesurer avec une suite qui les ouvre
        self.window_content_resend = match &window.source {
            crate::station::WindowSource::Block { kind, .. } => matches!(
                kind,
                crate::block_entities::BlockEntityKind::Chest
                    | crate::block_entities::BlockEntityKind::TrappedChest
                    | crate::block_entities::BlockEntityKind::DoubleChest
                    | crate::block_entities::BlockEntityKind::Barrel
                    | crate::block_entities::BlockEntityKind::ShulkerBox
                    | crate::block_entities::BlockEntityKind::Crafter
            ),
            crate::station::WindowSource::EnderChest => true,
            crate::station::WindowSource::Station(station) => {
                *station == crate::station::Station::Beacon
            }
            crate::station::WindowSource::Entity { .. } => false,
        };
        self.window_slot_resends.clear();
        self.window = Some(window);
        self.sync_contents(inv, key, out);
        self.sync_all(inv, out);
        self.sync_contents(inv, key, out);
    }

    /// Renvois du tick de jeu qui suit : contenu de la fenêtre ouverte (`window_content_resend`), puis chaque case
    /// changée par une demande au tick d'avant.
    pub fn tick_window_resends(&mut self, inv: &PlayerInventory) -> PacketOut {
        let mut out = PacketOut::new();
        if self.window.is_none() {
            self.window_content_resend = false;
            self.window_slot_resends.clear();
            return out;
        }
        if std::mem::take(&mut self.window_content_resend) {
            let key = if self.window.as_ref().and_then(|w| w.station()).is_some() {
                InvKey::Station
            } else {
                InvKey::Window
            };
            self.sync_contents(inv, key, &mut out);
        }
        for (key, core) in std::mem::take(&mut self.window_slot_resends) {
            out.extend(self.sync_slot(inv, key, core));
        }
        out
    }

    /// PMMP `remove($id)` : la fenêtre n'est plus suivie ; un poste perd ses cases de la fenêtre UI.
    fn remove_window_id(&mut self, id: u8) {
        let Some(key) = self.network_id_to_key.remove(&id) else {
            return;
        };
        if self.network_id_to_key.values().any(|k| *k == key)
            || matches!(
                key,
                InvKey::Main
                    | InvKey::Offhand
                    | InvKey::Armor
                    | InvKey::Cursor
                    | InvKey::Craft2x2
                    | InvKey::TradeInput
            )
        {
            return;
        }
        self.inventories.remove(&key);
        self.complex_slot_to_key.retain(|_, k| *k != key);
    }

    /// `onCurrentWindowRemove()` — le serveur ferme la fenêtre courante.
    /// Si une fenêtre dynamique était ouverte, émet ContainerClose server-initiated
    /// et passe en attente du ack client.
    pub fn on_current_window_remove(&mut self, out: &mut PacketOut) {
        let id = self.last_inventory_network_id;
        // PMMP check: "si networkIdToInventoryMap[last] existe". On reproduit :
        // uniquement si `id` correspond à une fenêtre dynamique (≥ FIRST, ≤ LAST)
        // distincte des windowIds permanents (0/119/120/124).
        if (container_ids::FIRST..=container_ids::LAST).contains(&id)
            && self.network_id_to_key.contains_key(&id)
        {
            self.remove_window_id(id);
            self.closed_windows.extend(self.window.take());
            self.enchant_offer = Default::default();
            self.window_data_sent.clear();
            out.push((
                packet_id::CONTAINER_CLOSE,
                ContainerClose {
                    window_id: id,
                    window_type: self.current_window_type as u8,
                    server: true,
                }
                .encode(),
            ));
            self.pending_close_window_id = Some(id);
        }
    }

    /// `onClientRemoveWindow()` — le client a fermé une fenêtre (ou ACK une fermeture serveur). Rend la fenêtre
    /// fermée à la demande du client (PMMP y appelle `Player::removeCurrentWindow`) ; une ouverture différée part
    /// ensuite (`pending_open` exécuté par l'appelant via [`Self::run_pending_open`]).
    pub fn on_client_remove_window(
        &mut self,
        raw_id: u8,
        out: &mut PacketOut,
    ) -> Option<ClosedWindow> {
        // HACK PMMP (1.21.100+): le client envoie parfois -1 (0xFF) pour rejeter l'ouverture
        // d'une fenêtre. Dans ce cas on considère que c'est `lastInventoryNetworkId`.
        let id = if raw_id as i8 == container_ids::NONE {
            self.last_inventory_network_id
        } else {
            raw_id
        };

        let mut closed = None;
        if id == self.last_inventory_network_id
            && self.network_id_to_key.contains_key(&id)
            && Some(id) != self.pending_close_window_id
        {
            let key = self.network_id_to_key.get(&id).copied();
            self.remove_window_id(id);
            closed = match (key, self.window.take()) {
                (Some(InvKey::Main), _) => Some(ClosedWindow::MainInventory),
                (_, Some(window)) => {
                    self.closed_windows.push(window.clone());
                    Some(ClosedWindow::Window(window))
                }
                _ => None,
            };
            self.enchant_offer = Default::default();
            self.window_data_sent.clear();
        }

        // Toujours renvoyer un ContainerClose (echo, server=false). PMMP y met le type de la fenêtre ; BDS
        // 1.26.66.1 répond `NONE` (-9) quel que soit le poste (banc `postes`, coffre, crafteur, enclume).
        out.push((
            packet_id::CONTAINER_CLOSE,
            ContainerClose {
                window_id: id,
                window_type: window_types::NONE as u8,
                server: false,
            }
            .encode(),
        ));

        if self.pending_close_window_id == Some(id) {
            self.pending_close_window_id = None;
        }
        closed
    }

    /// Ouverture différée (PMMP `pendingOpenWindowCallback`) : à appeler après `on_client_remove_window`, une fois
    /// la fenêtre fermée vidée (cases du poste rendues).
    pub fn run_pending_open(&mut self, inv: &PlayerInventory, out: &mut PacketOut) {
        if self.pending_close_window_id.is_some() {
            return;
        }
        match self.pending_open.take() {
            Some(PendingOpen::MainInventory(eye_block)) => {
                self.do_open_main_inventory(eye_block, out)
            }
            Some(PendingOpen::Window(window)) => self.do_open_window(inv, window, out),
            None => {}
        }
    }

    /// Envoie les options de la table d'enchantement (PMMP `syncEnchantingTableOptions`) : chaque option reçoit un
    /// identifiant réseau, que le client renvoie dans son `CraftRecipe`.
    pub fn sync_enchanting_options(
        &mut self,
        options: Vec<crate::station::enchanting::EnchantingOption>,
        input: &ItemStack,
        out: &mut PacketOut,
    ) {
        let mut ids = Vec::with_capacity(options.len());
        for _ in &options {
            ids.push(self.next_enchanting_option_id);
            self.next_enchanting_option_id += 1;
        }
        out.push((
            packet_id::PLAYER_ENCHANT_OPTIONS,
            crate::station::enchanting::options_packet(&options, &ids, input).encode(),
        ));
        self.enchant_offer = crate::station::enchanting::Offer {
            options,
            ids,
            input: None,
        };
    }

    pub fn set_current_item_stack_request_id(&mut self, id: Option<i32>) {
        self.current_item_stack_request_id = id;
    }

    /// Retourne le `stackId` tracké pour `(key, slot)`, 0 si non tracké ou air.
    pub fn stack_id_of(&self, key: InvKey, slot: usize) -> i32 {
        self.inventories
            .get(&key)
            .and_then(|e| e.item_stack_infos.get(&slot))
            .map(|i| i.stack_id)
            .unwrap_or(0)
    }
}

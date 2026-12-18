//! Port fidèle de `PocketMine-MP/src/network/mcpe/InventoryManager.php`.
//!
//! Tracking par-session des inventaires permanents (main, offhand, armor, UI cursor,
//! UI crafting 2x2) plus les fenêtres dynamiquement ouvertes. Gère :
//! - l'attribution des stackId uniques (`next_item_stack_id`) indispensables aux
//!   ItemStackRequest côté client,
//! - le two-phase sync (clear-all-in-air puis vrai contenu) requis depuis Bedrock
//!   1.20.12 sinon le client ignore les changements de stackId → crash à l'ouverture,
//! - le handshake d'ouverture/fermeture (`pending_close_window_id` + callback différé)
//!   obligatoire sinon ouvrir une nouvelle fenêtre pendant qu'une autre se ferme
//!   provoque des bugs client.
//!
//! Les méthodes n'envoient rien directement : elles poussent des paires
//! `(packet_id, payload_non_compressé)` dans un `Vec` que la `Connection`
//! compresse avant envoi. Ça évite les conflits d'emprunt avec `Connection`.

use std::collections::HashMap;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{
    FullContainerName, InventoryContent, InventorySlot, ItemStack, ItemStackRequest,
    ItemStackWrapper, MobEquipment, SlotInfo, StackRequestAction,
};
use mc_rs_proto::packets::requests::PlayerHotbar;
use mc_rs_proto::packets::world::{
    ContainerClose, ContainerOpen, ItemStackResponse, ItemStackResponseContainer,
    ItemStackResponseSlot,
};

use crate::enchantments::EnchantmentKind;
use crate::inventory::PlayerInventory;
use crate::item_extra_data::enchantment_level;

pub(crate) fn has_binding_curse(item: &ItemStack) -> bool {
    enchantment_level(item, EnchantmentKind::BindingCurse) > 0
}

// ── Constantes PMMP ──────────────────────────────────────────────────────────
// `vendor/pocketmine/bedrock-protocol/src/types/inventory/ContainerIds.php`
pub mod container_ids {
    pub const NONE: i8 = -1;
    pub const INVENTORY: u8 = 0;
    pub const FIRST: u8 = 1;
    pub const LAST: u8 = 100;
    pub const OFFHAND: u8 = 119;
    pub const ARMOR: u8 = 120;
    pub const UI: u8 = 124;
}

// `vendor/pocketmine/bedrock-protocol/src/types/inventory/WindowTypes.php`
pub mod window_types {
    pub const NONE: i8 = -9;
    pub const INVENTORY: i8 = -1;
    pub const CONTAINER: i8 = 0;
}

// `src/network/mcpe/handler/UIInventorySlotOffset.php`
pub mod ui_slot {
    pub const CURSOR: u32 = 0;
    // CRAFTING2X2_INPUT = [28 => 0, 29 => 1, 30 => 2, 31 => 3]
    pub const CRAFTING2X2_INPUT_START: u32 = 28;
    /// `CREATED_ITEM_OUTPUT` : objet fabriqué en attente d'être pris.
    pub const CREATED_ITEM_OUTPUT: u8 = 50;
    // TRADE2_INGREDIENT = [4 => 0, 5 => 1] (PMMP UIInventorySlotOffset)
    pub const TRADE2_INGREDIENT_START: u32 = 4;
}

/// `ContainerUIIds` (schéma Mojang `ContainerEnumName.json`, PMMP `ContainerUIIds`) : identifiants envoyés par le
/// client dans `ItemStackRequestSlotInfo.containerName.containerId`.
pub mod ui_id {
    pub const ANVIL_INPUT: u8 = 0;
    pub const ANVIL_MATERIAL: u8 = 1;
    pub const SMITHING_TABLE_INPUT: u8 = 3;
    pub const SMITHING_TABLE_MATERIAL: u8 = 4;
    pub const ARMOR: u8 = 6;
    pub const LEVEL_ENTITY: u8 = 7;
    pub const BEACON_PAYMENT: u8 = 8;
    pub const BREWING_STAND_INPUT: u8 = 9;
    pub const BREWING_STAND_RESULT: u8 = 10;
    pub const BREWING_STAND_FUEL: u8 = 11;
    pub const COMBINED_HOTBAR_AND_INVENTORY: u8 = 12;
    pub const CRAFTING_INPUT: u8 = 13;
    pub const ENCHANTING_INPUT: u8 = 22;
    pub const ENCHANTING_MATERIAL: u8 = 23;
    pub const FURNACE_FUEL: u8 = 24;
    pub const FURNACE_INGREDIENT: u8 = 25;
    pub const FURNACE_RESULT: u8 = 26;
    pub const HORSE_EQUIP: u8 = 27;
    pub const HOTBAR: u8 = 28;
    pub const INVENTORY: u8 = 29;
    pub const SHULKER_BOX: u8 = 30;
    pub const TRADE_INGREDIENT1: u8 = 31;
    pub const TRADE_INGREDIENT2: u8 = 32;
    pub const OFFHAND: u8 = 34;
    pub const COMPOUND_CREATOR_INPUT: u8 = 35;
    pub const MATERIAL_REDUCER_INPUT: u8 = 38;
    pub const MATERIAL_REDUCER_OUTPUT: u8 = 39;
    pub const LAB_TABLE_INPUT: u8 = 40;
    pub const LOOM_INPUT: u8 = 41;
    pub const LOOM_DYE: u8 = 42;
    pub const LOOM_MATERIAL: u8 = 43;
    pub const BLAST_FURNACE_INGREDIENT: u8 = 45;
    pub const SMOKER_INGREDIENT: u8 = 46;
    pub const TRADE2_INGREDIENT1: u8 = 47;
    pub const TRADE2_INGREDIENT2: u8 = 48;
    pub const GRINDSTONE_INPUT: u8 = 50;
    pub const GRINDSTONE_ADDITIONAL: u8 = 51;
    pub const STONECUTTER_INPUT: u8 = 53;
    pub const CARTOGRAPHY_INPUT: u8 = 55;
    pub const CARTOGRAPHY_ADDITIONAL: u8 = 56;
    pub const BARREL: u8 = 58;
    pub const CURSOR: u8 = 59;
    pub const CREATED_OUTPUT: u8 = 60;
    pub const SMITHING_TABLE_TEMPLATE: u8 = 61;
    pub const CRAFTER: u8 = 62;
    /// `DynamicContainer`: a bundle, with its `bundle_id` as dynamic number.
    pub const DYNAMIC_CONTAINER: u8 = 63;
}

// ── Types internes ───────────────────────────────────────────────────────────

/// Identifie chaque inventaire logique trackable. Remplace le `spl_object_id` PHP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InvKey {
    Main,
    Offhand,
    Armor,
    Cursor,
    Craft2x2,
    /// Fenêtre ouverte adossée à un bloc (coffre, four…) ou au coffre de l'Ender : `PlayerInventory::window`.
    Window,
    /// Cases temporaires du poste ouvert (établi, enclume…), branchées sur la fenêtre UI : `PlayerInventory::station`.
    Station,
    /// Entrées de l'écran de commerce (UI 4 et 5, conteneurs 47 et 48).
    TradeInput,
    /// Slots of a live bundle (container 63 with its `bundle_id`), lent to `PlayerInventory::bundles` for a stack
    /// request.
    Bundle(i32),
}

/// Équivalent de `ItemStackInfo` PMMP — lie un slot à un stackId unique et au
/// `requestId` qui a causé la modification (si applicable).
#[derive(Debug, Clone, Copy)]
pub struct ItemStackInfo {
    pub request_id: Option<i32>,
    pub stack_id: i32,
}

/// Équivalent de `InventoryManagerEntry` PMMP.
#[derive(Default)]
pub struct InvEntry {
    pub item_stack_infos: HashMap<usize, ItemStackInfo>,
    pub predictions: HashMap<usize, ItemStack>,
    pub pending_syncs: HashMap<usize, ItemStack>,
    /// `Some((net→core, core→net))` si l'inventaire est branché sur l'UI(124).
    pub complex_slot_map: Option<(HashMap<u32, usize>, HashMap<usize, u32>)>,
    /// Objet de chaque case au moment où son identifiant de pile lui a été donné : tant que la case garde cet
    /// objet, l'identifiant ne change pas, comme chez BDS 1.26.70.3 (harnais `commandes/clear-armure` : armure
    /// et seconde main renvoyées avec les mêmes identifiants d'une resynchronisation à l'autre).
    pub tracked_items: HashMap<usize, ItemStack>,
}

/// Cases de la fenêtre d'interface (124) envoyées par BDS 1.26.70.3 dans son InventoryContent (suite `connexion`).
pub const UI_WINDOW_SIZE: usize = 57;

/// Cases d'armure envoyées par BDS 1.26.70.3 (fenêtre 120) : tête, torse, jambes, pieds et corps, ce dernier
/// toujours vide pour un joueur.
pub const ARMOR_WINDOW_SIZE: usize = 5;

pub type PacketOut = Vec<(u32, Vec<u8>)>;

pub struct InventoryManager {
    pub inventories: HashMap<InvKey, InvEntry>,
    pub network_id_to_key: HashMap<u8, InvKey>,
    pub complex_slot_to_key: HashMap<u32, InvKey>,

    pub last_inventory_network_id: u8,
    pub current_window_type: i8,

    pub next_item_stack_id: i32,
    pub current_item_stack_request_id: Option<i32>,

    pub pending_close_window_id: Option<u8>,
    /// Ouverture différée jusqu'à l'accusé de fermeture de la fenêtre précédente (PMMP
    /// `pendingOpenWindowCallback`).
    pub pending_open: Option<PendingOpen>,
    /// Fenêtre de bloc ou de poste ouverte (PMMP `Player::$currentWindow`).
    pub window: Option<crate::station::OpenWindow>,

    pub client_selected_hotbar_slot: i32,
    pub full_sync_requested: bool,
    /// Inventaires à renvoyer en entier au prochain flush (InventoryContent), sans le reste de `sync_all`.
    contents_sync_requested: Vec<InvKey>,
    /// Écran de commerce ouvert (`entity_interact::trading`).
    pub trade: crate::entity_interact::trading::TradeState,
    /// Cases de la fenêtre ouverte modifiées par le joueur, à recopier dans leur block entity ou dans le coffre
    /// de l'Ender (`connection::windows`).
    pub pending_window_writes: Vec<(usize, ItemStack)>,
    /// Options proposées par la table d'enchantement ouverte (PMMP `enchantingTableOptions`).
    pub enchant_offer: crate::station::enchanting::Offer,
    /// Prochain identifiant réseau d'option d'enchantement (PMMP `nextEnchantingTableOptionId`).
    pub next_enchanting_option_id: u32,
    /// Fenêtres fermées dont la fermeture reste à faire côté monde (cases du poste rendues, spectateurs, animation) :
    /// `connection::windows`.
    pub closed_windows: Vec<crate::station::OpenWindow>,
    /// Dernières valeurs de `ContainerSetData` envoyées pour la fenêtre ouverte (four, alambic).
    pub window_data_sent: Vec<(i32, i32)>,
    /// Cases désactivées du crafteur ouvert (bit par case), recopiées du bloc à chaque tick.
    pub crafter_disabled: u16,
    /// Contenu de la fenêtre ouverte à renvoyer au prochain tick de jeu (coffre, tonneau, coffre de l'Ender,
    /// shulker, crafteur, balise : BDS 1.26.70.3 le renvoie une troisième fois, suite `postes`).
    window_content_resend: bool,
    /// Cases de la fenêtre ouverte changées par une demande, renvoyées au prochain tick de jeu comme BDS.
    window_slot_resends: Vec<(InvKey, usize)>,
    /// Live bundles whose whole content goes out at the next flush, after the inventory (bundle picked up).
    bundle_contents_requested: Vec<i32>,
}

/// Ouverture en attente de l'accusé de fermeture de la fenêtre précédente.
#[derive(Debug, Clone)]
pub enum PendingOpen {
    /// Inventaire du joueur (touche E), bloc où se trouvent ses yeux.
    MainInventory([i32; 3]),
    Window(crate::station::OpenWindow),
}

/// Fenêtre que le client vient de fermer (`on_client_remove_window`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClosedWindow {
    MainInventory,
    Window(crate::station::OpenWindow),
}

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

    fn new_item_stack_id(&mut self) -> i32 {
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
    fn send_inventory_content_packets(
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
    fn send_inventory_slot_packets(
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
    fn stack_id_for(&mut self, key: InvKey, slot: usize, item: &ItemStack) -> i32 {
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

    fn track_item_stack(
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

    fn window_is_beacon(&self) -> bool {
        self.window
            .as_ref()
            .and_then(crate::station::OpenWindow::station)
            == Some(crate::station::Station::Beacon)
    }

    fn station_has_own_window(&self) -> bool {
        self.window
            .as_ref()
            .and_then(crate::station::OpenWindow::station)
            .is_some_and(|station| station != crate::station::Station::Workbench)
    }

    /// Window of an inventory. The player's inventory is also reachable through the window of its open screen: the
    /// lowest number wins, 0, the window of BDS 1.26.70.3's `InventoryContent`. The `HashMap` order picked one of the
    /// two at random, and `/give` with the inventory open sent it to window 2 (suite `sacs`).
    fn window_id_for(&self, key: InvKey) -> Option<u8> {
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

impl Default for InventoryManager {
    fn default() -> Self {
        Self::new()
    }
}

// ────────────────────────────────────────────────────────────────────────────
// Item equality (PMMP `itemStacksEqual`) — pour matcher prédiction vs réalité.
// ────────────────────────────────────────────────────────────────────────────

fn item_stack_equals(a: &ItemStack, b: &ItemStack) -> bool {
    a.id == b.id
        && a.meta == b.meta
        && a.block_runtime_id == b.block_runtime_id
        && a.count == b.count
        && a.extra_data == b.extra_data
}

// ────────────────────────────────────────────────────────────────────────────
// ItemStackContainerIdTranslator + ItemStackRequestExecutor + ResponseBuilder
// ────────────────────────────────────────────────────────────────────────────

/// Port de `ItemStackContainerIdTranslator::translate()`.
/// (containerInterfaceId, currentWindowId, slotId) → (windowId, slotId). Les aperçus de résultat ne sont jamais
/// modifiés par le client : refusés.
fn translate_container_ui(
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
struct CreatedItem {
    item: ItemStack,
    creative: bool,
    taken: u16,
}

/// État d'une demande en cours de traitement.
struct Executor {
    /// Slots named by the request: container, dynamic number (a bundle's), slot.
    touched: Vec<(u8, Option<u32>, u8)>,
    touched_logical: Vec<(InvKey, usize)>,
    created: Option<CreatedItem>,
    drops: Vec<ItemStack>,
    /// Échanges payés à publier seulement si la demande entière est acceptée.
    trade_events: Vec<crate::entity_interact::trading::TradeEvent>,
    /// Une recette de poste (enclume, meule…) a été faite : les `Consume` du client ne retirent rien, le poste a
    /// déjà pris ses entrées (dragonfly `handleCraftRecipeOptional`, etc.).
    station_craft: bool,
    /// Recette d'établi ou de grille 2x2 en cours (PMMP `CraftingTransaction`).
    crafting: bool,
    /// Identifiant de la demande : une case changée plus tôt dans la même demande est désignée par lui.
    request_id: i32,
    /// Code de refus de BDS pour l'action qui échoue (`ItemStackNetResult`), 1 (`Error`) par défaut.
    failure_status: u8,
}

impl Executor {
    fn record(&mut self, info: &SlotInfo, key: InvKey, core: usize) {
        let named = (info.container_id, info.dynamic_id, info.slot_id);
        if !self.touched.contains(&named) {
            self.touched.push(named);
        }
        if !self.touched_logical.contains(&(key, core)) {
            self.touched_logical.push((key, core));
        }
    }

    /// PMMP `setNextCreatedItem` : l'objet précédent doit avoir été pris en entier (sauf en créatif).
    fn set_next_created(&mut self, item: Option<ItemStack>, creative: bool) -> Result<(), String> {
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
    fn take_created(&mut self, count: u16) -> Result<ItemStack, String> {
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
    fn match_recipe_by_net_id(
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

    fn process_action(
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
            } => {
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
            } => {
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
                // Échange avec un villageois : le serveur retire le prix de l'offre affichée.
                let inputs = [&inv.trade_input[0].item, &inv.trade_input[1].item];
                if let Some(result) = self.trade.craft(inputs, *recipe_id, *times) {
                    let payment = result.map_err(|()| "trade refused".to_string())?;
                    for (slot, count) in payment.counts.into_iter().enumerate() {
                        if count == 0 {
                            continue;
                        }
                        let source = SlotInfo {
                            container_id: [ui_id::TRADE2_INGREDIENT1, ui_id::TRADE2_INGREDIENT2]
                                [slot],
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
            StackRequestAction::Consume { count, source } => {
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
                        "Expected CraftRecipe or CraftRecipeAuto action to precede this action"
                            .into(),
                    );
                }
                self.remove_from_slot(inv, source, *count as u16, ex)?;
                Ok(())
            }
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

    fn emit_slot_sync(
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
    fn build_response(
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
fn bundle_container(id: i32) -> FullContainerName {
    FullContainerName {
        container_id: ui_id::DYNAMIC_CONTAINER,
        dynamic_id: Some(id as u32),
    }
}

/// `InventorySlot` of one bundle slot (window 125, the bundle as storage item with stack id 0, as BDS 1.26.70.3).
fn bundle_slot_packet(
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
fn check_bundle_accepts(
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
fn station_container_id(station: crate::station::Station, slot: usize) -> u8 {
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

#[cfg(test)]
mod tests {
    use super::*;
    use mc_rs_proto::io::ProtoReader;

    /// PMMP `InventoryManager.php:394-408` : WindowID = getNewWindowId() (FIRST+1=2 au premier
    /// appel). Entité et position comme BDS 1.26.66.1 : -1 et le bloc des yeux du joueur.
    #[test]
    fn e_key_emits_container_open_like_bds() {
        let mut mgr = InventoryManager::new();
        let mut out = PacketOut::new();

        mgr.on_client_open_main_inventory([0, 202, 0], &mut out);

        let opens: Vec<_> = out
            .iter()
            .filter(|(pid, _)| *pid == packet_id::CONTAINER_OPEN)
            .collect();
        assert_eq!(opens.len(), 1, "expected exactly one CONTAINER_OPEN");

        let payload = &opens[0].1;
        let mut r = ProtoReader::new(payload);
        let window_id = r.read_u8().unwrap();
        let window_type = r.read_u8().unwrap();
        let bx = r.read_var_i32().unwrap();
        let by = r.read_var_i32().unwrap();
        let bz = r.read_var_i32().unwrap();
        let actor_id = r.read_var_i64().unwrap();

        assert_eq!(
            window_id, 2,
            "PMMP getNewWindowId() = FIRST+1 = 2 au 1er appel"
        );
        assert_eq!(window_type, 0xFF, "INVENTORY window type = -1");
        assert_eq!((bx, by, bz), (0, 202, 0), "bloc des yeux, comme BDS");
        assert_eq!(actor_id, -1, "aucune entité, comme BDS");
    }

    #[test]
    fn sync_all_sends_the_windows_of_bds() {
        let mut mgr = InventoryManager::new();
        let inv = crate::inventory::PlayerInventory::new();
        let mut out = PacketOut::new();
        mgr.sync_all(&inv, &mut out);
        // BDS 1.26.70.3 (suite `connexion`) : fenêtres 0 (36 cases), 120 (5), 124 (57) et 119 (1), une seule fois
        // chacune, puis PlayerHotbar.
        let ids: Vec<u32> = out.iter().map(|(id, _)| *id).collect();
        assert_eq!(
            ids,
            [
                packet_id::INVENTORY_CONTENT,
                packet_id::INVENTORY_CONTENT,
                packet_id::INVENTORY_CONTENT,
                packet_id::INVENTORY_CONTENT,
                packet_id::PLAYER_HOTBAR,
            ]
        );
        let windows: Vec<(u32, u32)> = out[..4]
            .iter()
            .map(|(_, payload)| {
                let mut reader = mc_rs_proto::io::ProtoReader::new(payload);
                (
                    reader.read_var_u32().unwrap(),
                    reader.read_var_u32().unwrap(),
                )
            })
            .collect();
        assert_eq!(windows, [(0, 36), (120, 5), (124, 57), (119, 1)]);
    }

    /// BDS 1.26.70.3 garde l'identifiant de pile d'une case tant qu'elle garde le même objet (harnais
    /// `commandes/clear-armure`), et en donne un nouveau quand l'objet change.
    #[test]
    fn stack_id_is_kept_while_the_item_is_unchanged() {
        let mut mgr = InventoryManager::new();
        let mut inv = crate::inventory::PlayerInventory::new();
        inv.slots[0].item = ItemStack::new(5, 3, 0);
        let mut out = PacketOut::new();
        mgr.sync_all(&inv, &mut out);
        let first = mgr.stack_id_of(InvKey::Main, 0);
        assert_ne!(first, 0);
        mgr.sync_all(&inv, &mut out);
        assert_eq!(mgr.stack_id_of(InvKey::Main, 0), first);
        inv.slots[0].item.count = 4;
        mgr.sync_all(&inv, &mut out);
        assert_ne!(mgr.stack_id_of(InvKey::Main, 0), first);
    }

    /// PMMP `executeInventoryTransaction` : les cases changées par une demande acceptée sont prédites par le
    /// client et ne lui sont pas renvoyées ; seule part la réponse (BDS 1.26.66.1 fait de même).
    #[test]
    fn accepted_stack_request_sends_only_its_response() {
        let mut mgr = InventoryManager::new();
        let mut inv = crate::inventory::PlayerInventory::new();
        mgr.set_slot(&mut inv, InvKey::Main, 1, ItemStack::new(3, 16, 0));
        let _ = mgr.flush_pending_updates(&inv);
        let stack_id = mgr.stack_id_of(InvKey::Main, 1);
        let request = ItemStackRequest {
            request_id: -1,
            actions: vec![StackRequestAction::Place {
                count: 16,
                source: SlotInfo {
                    container_id: ui_id::HOTBAR,
                    slot_id: 1,
                    stack_id,
                    dynamic_id: None,
                },
                destination: SlotInfo {
                    container_id: ui_id::INVENTORY,
                    slot_id: 9,
                    stack_id: 0,
                    dynamic_id: None,
                },
            }],
            filter_strings: Vec::new(),
        };
        let outcome = mgr.process_item_stack_request(
            &mut inv,
            &request,
            &mut crate::station::CraftContext::default(),
        );
        assert!(outcome.accepted);
        assert_eq!(inv.slots[9].item.count, 16);
        let ids: Vec<u32> = outcome.packets.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, vec![packet_id::ITEM_STACK_RESPONSE]);
        assert!(mgr.flush_pending_updates(&inv).is_empty());
    }

    /// Demande d'une action sur 16 blocs de terre en case 1, désignés par `stack_id`, et son statut de réponse.
    fn run_single_action(
        action: impl FnOnce(i32) -> StackRequestAction,
        creative: bool,
    ) -> (ProcessOutcome, crate::inventory::PlayerInventory, u8) {
        let mut mgr = InventoryManager::new();
        let mut inv = crate::inventory::PlayerInventory::new();
        mgr.set_slot(&mut inv, InvKey::Main, 1, ItemStack::new(3, 16, 0));
        let _ = mgr.flush_pending_updates(&inv);
        let stack_id = mgr.stack_id_of(InvKey::Main, 1);
        let request = ItemStackRequest {
            request_id: -1,
            actions: vec![action(stack_id)],
            filter_strings: Vec::new(),
        };
        let mut ctx = crate::station::CraftContext {
            creative,
            ..Default::default()
        };
        let outcome = mgr.process_item_stack_request(&mut inv, &request, &mut ctx);
        let (_, response) = outcome
            .packets
            .iter()
            .find(|(id, _)| *id == packet_id::ITEM_STACK_RESPONSE)
            .expect("réponse");
        // Nombre de réponses (VarUInt32, 1), puis le statut.
        let status = response[1];
        (outcome, inv, status)
    }

    fn hotbar(slot: u8, stack_id: i32) -> SlotInfo {
        SlotInfo {
            container_id: ui_id::HOTBAR,
            slot_id: slot,
            stack_id,
            dynamic_id: None,
        }
    }

    fn inventory(slot: u8) -> SlotInfo {
        SlotInfo {
            container_id: ui_id::INVENTORY,
            slot_id: slot,
            stack_id: 0,
            dynamic_id: None,
        }
    }

    /// BDS 1.26.70.3 (`demandes-de-pile/refus-identifiant`) : identifiant de pile de la source faux, statut 49 et
    /// inventaire inchangé.
    #[test]
    fn wrong_source_stack_id_is_refused_like_bds() {
        let (outcome, inv, status) = run_single_action(
            |stack_id| StackRequestAction::Place {
                count: 4,
                source: hotbar(1, stack_id + 999),
                destination: inventory(9),
            },
            false,
        );
        assert!(!outcome.accepted);
        assert_eq!(status, ItemStackResponse::RESULT_INVALID_SOURCE);
        assert_eq!(inv.slots[1].item.count, 16);
        assert!(inv.slots[9].item.is_air());
    }

    /// BDS 1.26.70.3 (`demandes-de-pile/refus-quantite`) : 32 objets demandés sur une pile de 16, les 16 déplacés.
    #[test]
    fn oversized_move_takes_the_whole_stack_like_bds() {
        let (outcome, inv, status) = run_single_action(
            |stack_id| StackRequestAction::Place {
                count: 32,
                source: hotbar(1, stack_id),
                destination: inventory(9),
            },
            false,
        );
        assert!(outcome.accepted);
        assert_eq!(status, ItemStackResponse::RESULT_OK);
        assert!(inv.slots[1].item.is_air());
        assert_eq!(inv.slots[9].item.count, 16);
    }

    /// BDS 1.26.70.3 (`demandes-de-pile/detruire-*`) : Destroy refusé en survie (statut 60), accepté en créatif.
    #[test]
    fn destroy_is_creative_only_like_bds() {
        let destroy = |stack_id| StackRequestAction::Destroy {
            count: 16,
            source: hotbar(1, stack_id),
        };
        let (outcome, inv, status) = run_single_action(destroy, false);
        assert!(!outcome.accepted);
        assert_eq!(status, ItemStackResponse::RESULT_CANNOT_DESTROY_ITEM);
        assert_eq!(inv.slots[1].item.count, 16);
        let (outcome, inv, _) = run_single_action(destroy, true);
        assert!(outcome.accepted);
        assert!(inv.slots[1].item.is_air());
    }

    /// BDS 1.26.66.1 (suite survie-combat, harnais armure) : un plastron enfilé par une demande de pile
    /// repart dans un InventorySlot de la fenêtre 120 (case 1), avant la réponse.
    /// BDS 1.26.66.1 renvoie une case d'armure posée par `/replaceitem` en un seul InventorySlot.
    #[test]
    fn armor_slot_set_by_the_server_is_sent_once() {
        let mut mgr = InventoryManager::new();
        let mut inv = crate::inventory::PlayerInventory::new();
        let helmet = crate::item_registry::network_id("minecraft:iron_helmet").unwrap();
        mgr.set_slot(&mut inv, InvKey::Armor, 0, ItemStack::new(helmet, 1, 0));
        let out = mgr.flush_pending_updates(&inv);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].0, packet_id::INVENTORY_SLOT);
    }

    #[test]
    fn taking_bound_armor_requires_creative() {
        use crate::enchantments::{add_enchantment, EnchantmentInstance};

        let mut manager = InventoryManager::new();
        let mut inventory = PlayerInventory::new();
        let helmet_id = crate::item_registry::required_item_id("minecraft:iron_helmet");
        let mut helmet = ItemStack::new(helmet_id, 1, 0);
        add_enchantment(
            &mut helmet,
            EnchantmentInstance::new(EnchantmentKind::BindingCurse, 1),
        );
        manager.set_slot(&mut inventory, InvKey::Armor, 0, helmet);
        let _ = manager.flush_pending_updates(&inventory);
        let request = ItemStackRequest {
            request_id: -1,
            actions: vec![StackRequestAction::Take {
                count: 1,
                source: SlotInfo {
                    container_id: ui_id::ARMOR,
                    slot_id: 0,
                    stack_id: manager.stack_id_of(InvKey::Armor, 0),
                    dynamic_id: None,
                },
                destination: SlotInfo {
                    container_id: ui_id::HOTBAR,
                    slot_id: 2,
                    stack_id: 0,
                    dynamic_id: None,
                },
            }],
            filter_strings: Vec::new(),
        };
        let mut context = crate::station::CraftContext::default();
        let outcome = manager.process_item_stack_request(&mut inventory, &request, &mut context);
        assert!(!outcome.accepted);
        assert_eq!(
            outcome.packets[0].1[1],
            ItemStackResponse::RESULT_CANNOT_REMOVE_ITEM
        );
        assert_eq!(inventory.armor[0].item.id, helmet_id);
        assert!(inventory.slots[2].item.is_air());

        context.creative = true;
        let outcome = manager.process_item_stack_request(&mut inventory, &request, &mut context);
        assert!(outcome.accepted);
        assert!(inventory.armor[0].item.is_air());
        assert_eq!(inventory.slots[2].item.id, helmet_id);
    }

    #[test]
    fn armor_slot_changed_by_a_request_is_sent_back() {
        let mut mgr = InventoryManager::new();
        let mut inv = crate::inventory::PlayerInventory::new();
        let chestplate = crate::item_registry::network_id("minecraft:iron_chestplate").unwrap();
        mgr.set_slot(&mut inv, InvKey::Main, 1, ItemStack::new(chestplate, 1, 0));
        let _ = mgr.flush_pending_updates(&inv);
        let stack_id = mgr.stack_id_of(InvKey::Main, 1);
        let request = ItemStackRequest {
            request_id: -1,
            actions: vec![StackRequestAction::Place {
                count: 1,
                source: SlotInfo {
                    container_id: ui_id::HOTBAR,
                    slot_id: 1,
                    stack_id,
                    dynamic_id: None,
                },
                destination: SlotInfo {
                    container_id: ui_id::ARMOR,
                    slot_id: 1,
                    stack_id: 0,
                    dynamic_id: None,
                },
            }],
            filter_strings: Vec::new(),
        };
        let outcome = mgr.process_item_stack_request(
            &mut inv,
            &request,
            &mut crate::station::CraftContext::default(),
        );
        assert!(outcome.accepted);
        assert_eq!(inv.armor[1].item.id, chestplate);
        let ids: Vec<u32> = outcome.packets.iter().map(|(id, _)| *id).collect();
        assert_eq!(
            ids,
            vec![packet_id::INVENTORY_SLOT, packet_id::ITEM_STACK_RESPONSE]
        );
        let mut reader = mc_rs_proto::io::ProtoReader::new(&outcome.packets[0].1);
        assert_eq!(reader.read_var_u32().unwrap(), container_ids::ARMOR as u32);
        assert_eq!(reader.read_var_u32().unwrap(), 1);
    }

    /// PMMP `openWindowDeferred` : un second E-key pendant que le premier a
    /// enregistré son windowId dynamique déclenche un close + re-ouverture.
    /// Le second ContainerOpen est différé jusqu'au ACK du close.
    #[test]
    fn second_e_key_triggers_close_and_defers_open() {
        let mut mgr = InventoryManager::new();
        let mut out = PacketOut::new();
        mgr.on_client_open_main_inventory([0, 201, 0], &mut out);
        let open_count_1 = out
            .iter()
            .filter(|(pid, _)| *pid == packet_id::CONTAINER_OPEN)
            .count();
        assert_eq!(open_count_1, 1);

        out.clear();
        mgr.on_client_open_main_inventory([0, 201, 0], &mut out);
        // Ici PMMP envoie un ContainerClose (pour la window précédente), et diffère l'open
        let close_count = out
            .iter()
            .filter(|(pid, _)| *pid == packet_id::CONTAINER_CLOSE)
            .count();
        let open_count_2 = out
            .iter()
            .filter(|(pid, _)| *pid == packet_id::CONTAINER_OPEN)
            .count();
        assert_eq!(
            close_count, 1,
            "should emit ContainerClose for previous window"
        );
        assert_eq!(open_count_2, 0, "second open is deferred until close ack");
        assert!(matches!(
            mgr.pending_open,
            Some(PendingOpen::MainInventory(_))
        ));
    }
}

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

mod actions;
mod stack_request;
mod sync;
mod windows;

pub use actions::*;
pub use stack_request::*;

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

#[cfg(test)]
mod tests;

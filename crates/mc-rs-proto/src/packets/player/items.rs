//! Item stacks and the inventory packets: InventoryContent, InventorySlot, MobEquipment, container names and unlocked recipes.

use super::*;

// ── ItemStack / ItemStackWrapper ──

/// An item stack with network encoding.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemStack {
    pub id: i32, // network item ID (0 = air/empty)
    pub count: u16,
    pub meta: u32,
    pub block_runtime_id: i32, // for block items, the block runtime ID
    pub extra_data: Vec<u8>,   // raw extra data (empty for basic items)
}

impl ItemStack {
    pub const AIR: Self = Self {
        id: 0,
        count: 0,
        meta: 0,
        block_runtime_id: 0,
        extra_data: Vec::new(),
    };

    pub fn new(id: i32, count: u16, block_runtime_id: i32) -> Self {
        Self {
            id,
            count,
            meta: 0,
            block_runtime_id,
            extra_data: Vec::new(),
        }
    }

    pub fn is_air(&self) -> bool {
        self.id == 0 || self.count == 0
    }
}

/// ItemStackWrapper adds a server-assigned stack ID for inventory tracking.
#[derive(Clone, Debug)]
pub struct ItemStackWrapper {
    pub stack_id: i32,
    pub item: ItemStack,
}

impl ItemStackWrapper {
    pub fn air() -> Self {
        Self {
            stack_id: 0,
            item: ItemStack::AIR,
        }
    }

    pub fn legacy(item: ItemStack) -> Self {
        let stack_id = if item.is_air() { 0 } else { 1 };
        Self { stack_id, item }
    }

    pub fn new(item: ItemStack, stack_id: i32) -> Self {
        Self { stack_id, item }
    }

    /// Encode as `NetworkItemStackDescriptor` (protocole 2168+) : `i16` id,
    /// `u16` count, VarUInt32 aux, net id optionnel (booléen + VarInt32, plus
    /// d'index de variante), VarUInt32 block runtime id, user data. L'air est
    /// entièrement à zéro (« Send fixed Id of 0 for invalid item »).
    /// Réf : gophertunnel `writer.go` `ItemInstance`, CloudburstProtocol
    /// `BedrockCodecHelper_v2168` `writeNetworkItemStackDescriptor`.
    pub fn encode_descriptor(&self, w: &mut ProtoWriter) {
        if self.item.is_air() {
            w.write_i16_le(0);
            w.write_u16_le(0);
            w.write_var_u32(0);
            w.write_bool(false);
            w.write_var_u32(0);
            w.write_byte_array(&[]);
            return;
        }
        w.write_i16_le(self.item.id as i16);
        w.write_u16_le(self.item.count);
        w.write_var_u32(self.item.meta);
        w.write_bool(self.stack_id != 0);
        if self.stack_id != 0 {
            w.write_var_i32(self.stack_id);
        }
        w.write_var_u32(self.item.block_runtime_id as u32);
        if self.item.extra_data.is_empty() {
            w.write_byte_array(&minimal_item_extra_data(self.item.id));
        } else {
            w.write_byte_array(&self.item.extra_data);
        }
    }
}

/// Identifiant réseau du bouclier, posé au démarrage par le serveur depuis son registre d'objets
/// (gophertunnel le lit de la même façon dans la liste d'objets de StartGame) ; 0 tant qu'inconnu.
pub(super) static SHIELD_NETWORK_ID: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(0);

/// Déclare l'identifiant réseau du bouclier, dont les données d'objet finissent par un horodatage
/// de blocage (PMMP `ItemStackExtraDataShield`, gophertunnel `ItemStack` : `blockingTick` i64).
pub fn set_shield_network_id(id: i32) {
    SHIELD_NETWORK_ID.store(id, std::sync::atomic::Ordering::Relaxed);
}

pub(super) fn minimal_item_extra_data(item_id: i32) -> Vec<u8> {
    // PMMP `ItemStackExtraData::write` / gophertunnel `ItemInstance` pour un objet sans NBT ni
    // listes canPlaceOn / canDestroy ; nombres en largeur fixe LE, pas en VarInt.
    let mut extra = ProtoWriter::with_capacity(18);
    extra.write_i16_le(0); // NBT length (0 = no NBT compound tag)
    extra.write_i32_le(0); // canPlaceOn count
    extra.write_i32_le(0); // canDestroy count
    let shield = SHIELD_NETWORK_ID.load(std::sync::atomic::Ordering::Relaxed);
    if shield != 0 && item_id == shield {
        extra.write_i64_le(0); // blockingTick
    }
    extra.into_bytes()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FullContainerName {
    pub container_id: u8,
    pub dynamic_id: Option<u32>,
}

impl FullContainerName {
    pub fn new(container_id: u8) -> Self {
        Self {
            container_id,
            dynamic_id: None,
        }
    }

    pub fn encode(&self, w: &mut ProtoWriter) {
        w.write_u8(self.container_id);
        w.write_bool(self.dynamic_id.is_some());
        if let Some(dynamic_id) = self.dynamic_id {
            w.write_u32_le(dynamic_id);
        }
    }
}

/// `ContainerRegistryCleanup` (S→C, 317) : conteneurs dynamiques que le serveur a retirés. BDS 1.26.70.3 l'envoie
/// toutes les 300 ticks environ avec les conteneurs des sacs disparus (conteneur 63, identifiant dynamique), et
/// rien quand la liste est vide (suite `objets`, harnais `pile-*`). Schéma Mojang
/// `ContainerRegistryCleanupPacketPayload.json` (liste de `FullContainerName`, 1 000 au plus), gophertunnel
/// `container_registry_cleanup.go`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerRegistryCleanup {
    pub removed: Vec<FullContainerName>,
}

impl ContainerRegistryCleanup {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(1 + self.removed.len() * 6);
        w.write_var_u32(self.removed.len() as u32);
        for name in &self.removed {
            name.encode(&mut w);
        }
        w.into_bytes()
    }

    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let count = r.read_var_u32()?;
        let mut removed = Vec::with_capacity(count.min(1000) as usize);
        for _ in 0..count {
            let container_id = r.read_u8()?;
            let dynamic_id = if r.read_bool()? {
                Some(r.read_u32_le()?)
            } else {
                None
            };
            removed.push(FullContainerName {
                container_id,
                dynamic_id,
            });
        }
        Ok(Self { removed })
    }
}

/// `UnlockedRecipes` (S→C, 199) : recettes débloquées du livre de recettes. Schéma Mojang
/// `UnlockedRecipesPacketPayload.json` (`Packet Type` uint32 « Enum-as-Value », puis la liste des noms),
/// gophertunnel `unlocked_recipes.go`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlockedRecipes {
    pub unlock_type: u32,
    pub recipes: Vec<String>,
}

/// Valeurs de `UnlockedRecipes::unlock_type`.
pub mod unlocked_recipes_type {
    pub const EMPTY: u32 = 0;
    /// À la connexion : toutes les recettes déjà débloquées.
    pub const INITIALLY_UNLOCKED: u32 = 1;
    /// En jeu : les recettes que le joueur vient de débloquer.
    pub const NEWLY_UNLOCKED: u32 = 2;
    pub const REMOVE_UNLOCKED: u32 = 3;
    pub const REMOVE_ALL_UNLOCKED: u32 = 4;
}

impl UnlockedRecipes {
    pub fn encode(&self) -> Vec<u8> {
        let mut w =
            ProtoWriter::with_capacity(8 + self.recipes.iter().map(|r| r.len() + 2).sum::<usize>());
        w.write_u32_le(self.unlock_type);
        w.write_var_u32(self.recipes.len() as u32);
        for recipe in &self.recipes {
            w.write_string(recipe);
        }
        w.into_bytes()
    }

    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let unlock_type = r.read_u32_le()?;
        let count = r.read_var_u32()?;
        let mut recipes = Vec::with_capacity(count.min(8192) as usize);
        for _ in 0..count {
            recipes.push(r.read_string()?);
        }
        Ok(Self {
            unlock_type,
            recipes,
        })
    }
}

// ── InventoryContent (S→C, 0x31) ──

pub struct InventoryContent;

impl InventoryContent {
    /// Encode an empty inventory for a window (all air items).
    pub fn encode_empty(
        window_id: u32,
        slot_count: u32,
        full_container_name: &FullContainerName,
    ) -> Vec<u8> {
        let air = vec![ItemStackWrapper::air(); slot_count as usize];
        Self::encode_items(window_id, &air, full_container_name)
    }

    /// Encode inventory with actual items.
    ///
    /// Layout (PMMP `InventoryContentPacket::encodePayload` 1001 = gophertunnel
    /// `packet/inventory_content.go` 1.26.45) : VarUInt32 windowId, VarUInt32
    /// count + NetworkItemStackDescriptor par slot, FullContainerName, puis
    /// descripteur de l'item de stockage (air).
    pub fn encode_items(
        window_id: u32,
        items: &[ItemStackWrapper],
        full_container_name: &FullContainerName,
    ) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(256);
        w.write_var_u32(window_id);
        w.write_var_u32(items.len() as u32);
        for item in items {
            item.encode_descriptor(&mut w);
        }
        full_container_name.encode(&mut w);
        ItemStackWrapper::air().encode_descriptor(&mut w);
        w.into_bytes()
    }

    /// Content of a dynamic container (a bundle: window 125, container 63 with the `bundle_id`), with the item
    /// that holds it as the storage item, as BDS 1.26.70.3 sends it (suite `sacs`).
    pub fn encode_storage(
        window_id: u32,
        items: &[ItemStackWrapper],
        full_container_name: &FullContainerName,
        storage: &ItemStackWrapper,
    ) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(256);
        w.write_var_u32(window_id);
        w.write_var_u32(items.len() as u32);
        for item in items {
            item.encode_descriptor(&mut w);
        }
        full_container_name.encode(&mut w);
        storage.encode_descriptor(&mut w);
        w.into_bytes()
    }
}

// ── InventorySlot (S→C, 0x32) ──

pub struct InventorySlot;

impl InventorySlot {
    /// Encode a single slot update.
    pub fn encode(window_id: u32, slot: u32, item: &ItemStackWrapper) -> Vec<u8> {
        // Layout (PMMP `InventorySlotPacket::encodePayload`, gophertunnel
        // `packet/inventory_slot.go`) :
        //   VarU32 windowId + VarU32 inventorySlot
        //   writeOptional(containerName)  → bool + FullContainerName::write
        //   writeOptional(storage)        → bool (+ descriptor si présent)
        //   NetworkItemStackDescriptor item
        let mut w = ProtoWriter::with_capacity(64);
        w.write_var_u32(window_id);
        w.write_var_u32(slot);
        // containerName : absent chez BDS 1.26.70.3 pour toutes les fenêtres du joueur et des blocs (suites du
        // banc), présent seulement pour un sac (fenêtre 125, conteneur dynamique).
        w.write_bool(false);
        // storage : non utilisé (slots non-bundle) → Optional(false).
        w.write_bool(false);
        item.encode_descriptor(&mut w);
        w.into_bytes()
    }

    /// One slot of a dynamic container (a bundle: window 125, container 63 with the `bundle_id`), with the item
    /// that holds it as the storage item, as BDS 1.26.70.3 sends it (suite `sacs`).
    pub fn encode_storage(
        window_id: u32,
        slot: u32,
        container: &FullContainerName,
        storage: &ItemStackWrapper,
        item: &ItemStackWrapper,
    ) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(64);
        w.write_var_u32(window_id);
        w.write_var_u32(slot);
        w.write_bool(true);
        container.encode(&mut w);
        w.write_bool(true);
        storage.encode_descriptor(&mut w);
        item.encode_descriptor(&mut w);
        w.into_bytes()
    }
}

// ── MobEquipment (S→C, 0x1F) ──

pub struct MobEquipment;

impl MobEquipment {
    /// Encode empty hand (air item).
    ///
    /// Layout (PMMP `MobEquipmentPacket::encodePayload`) : `actorRuntimeId` +
    /// `NetworkItemStackDescriptor item` + `Byte inventorySlot` + `Byte
    /// hotbarSlot` + `Byte windowId`.
    pub fn encode_empty(runtime_entity_id: u64) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16);
        w.write_var_u64(runtime_entity_id);
        ItemStackWrapper::air().encode_descriptor(&mut w);
        w.write_u8(0); // inventory_slot
        w.write_u8(0); // hotbar_slot
        w.write_u8(0); // container_id (inventory)
        w.into_bytes()
    }

    /// Encode with actual held item.
    pub fn encode_item(
        runtime_entity_id: u64,
        item: &ItemStackWrapper,
        hotbar_slot: u8,
    ) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(64);
        w.write_var_u64(runtime_entity_id);
        item.encode_descriptor(&mut w);
        w.write_u8(hotbar_slot); // inventory_slot
        w.write_u8(hotbar_slot); // hotbar_slot
        w.write_u8(0); // container_id (inventory)
        w.into_bytes()
    }
}

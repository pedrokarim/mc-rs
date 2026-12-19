use crate::item_registry;
use crate::world::block_registry::BLOCKS;
use mc_rs_proto::packets::player::{ItemStack, ItemStackWrapper};

fn required_item_id(name: &str) -> i32 {
    item_registry::required_item_id(name)
}

/// Block runtime ID → (item network ID, item block runtime ID) mapping.
///
/// Generic : on récupère le nom du block via `BLOCKS.name_for`, puis on
/// demande l'item_id correspondant via `required_item_id`. Couvre donc
/// automatiquement tous les blocs du registry qui ont un item avec le
/// MÊME nom (ce qui est le cas de la plupart : stone/dirt/oak_log/etc.).
pub fn block_to_item(block_runtime_id: u32) -> Option<(i32, i32)> {
    let name = BLOCKS.name_for(block_runtime_id)?;
    let item_id = item_registry::network_id(name).unwrap_or(0);
    if item_id == 0 {
        return None;
    }
    Some((item_id, block_runtime_id as i32))
}

/// Get the drop item for a broken block.
///
/// Règles :
/// - `bedrock` → None (incassable, ne devrait jamais être appelé)
/// - `stone` → cobblestone
/// - `grass_block` → dirt
/// - `coal_ore` → coal, `diamond_ore` → diamond, `lapis_ore` → lapis, `redstone_ore` → redstone (PMMP-like)
/// - `short_grass`/`tall_grass`/`fern`/`large_fern` → None sans shears (hand drop rien)
/// - `oak_leaves`/autres leaves → None sans shears (PMMP : drop rare sapling/apple avec proba)
/// - fleurs (dandelion, poppy, blue_orchid, etc.) → **se droppent elles-mêmes**
/// - Tous les autres blocs → se droppent eux-mêmes (logs, planks, sand, etc.)
pub fn block_drop(block_runtime_id: u32) -> Option<ItemStack> {
    let b = &*BLOCKS;

    // 1. Blocs incassables / spéciaux — pas de drop.
    if block_runtime_id == b.bedrock {
        return None;
    }

    // 2. Remplacements — bloc → autre item.
    if block_runtime_id == b.stone {
        return Some(ItemStack::new(
            required_item_id("minecraft:cobblestone"),
            1,
            b.cobblestone as i32,
        ));
    }
    if block_runtime_id == b.grass_block {
        return Some(ItemStack::new(
            required_item_id("minecraft:dirt"),
            1,
            b.dirt as i32,
        ));
    }
    if block_runtime_id == b.coal_ore {
        return Some(ItemStack::new(required_item_id("minecraft:coal"), 1, 0));
    }
    if block_runtime_id == b.diamond_ore {
        return Some(ItemStack::new(required_item_id("minecraft:diamond"), 1, 0));
    }
    if block_runtime_id == b.lapis_ore {
        // 4..8 lapis en vanilla ; on met 4 constant (simplification).
        return Some(ItemStack::new(
            required_item_id("minecraft:lapis_lazuli"),
            4,
            0,
        ));
    }
    if block_runtime_id == b.redstone_ore {
        return Some(ItemStack::new(required_item_id("minecraft:redstone"), 4, 0));
    }

    // 3. Feuilles / herbes / plantes fragiles : rien à la main (hand-break).
    // Pour être plus fidèle à PMMP, il faudrait vérifier l'outil (shears,
    // épée) et retourner selon l'outil. Pour l'instant simplification : hand
    // → rien sur ces blocs.
    let leaves = [
        b.oak_leaves,
        b.birch_leaves,
        b.spruce_leaves,
        b.acacia_leaves,
        b.dark_oak_leaves,
        b.jungle_leaves,
    ];
    if leaves.contains(&block_runtime_id) {
        return None;
    }
    // short_grass / tall_grass / fern / large_fern : 1/8 chance de wheat_seeds
    // à la main (PMMP TallGrassTrait::getDropsForIncompatibleTool +
    // FortuneDropHelper::bonusChanceDivisor(8, 2)).
    if block_runtime_id == b.short_grass
        || block_runtime_id == b.tall_grass
        || block_runtime_id == b.fern
        || block_runtime_id == b.large_fern
    {
        use rand::Rng;
        let mut rng = rand::thread_rng();
        if rng.gen_range(0..8) == 0 {
            return Some(ItemStack::new(
                required_item_id("minecraft:wheat_seeds"),
                1,
                0,
            ));
        }
        return None;
    }
    // deadbush : 0..2 sticks à la main (PMMP `DeadBush::getDropsForIncompatibleTool`).
    if block_runtime_id == b.deadbush {
        use rand::Rng;
        let mut rng = rand::thread_rng();
        let n = rng.gen_range(0..=2);
        if n == 0 {
            return None;
        }
        return Some(ItemStack::new(required_item_id("minecraft:stick"), n, 0));
    }
    // seagrass : rien à la main.
    if block_runtime_id == b.seagrass {
        return None;
    }

    // 4. Défaut : le bloc se drop lui-même via block_to_item.
    block_to_item(block_runtime_id).map(|(item_id, brid)| ItemStack::new(item_id, 1, brid))
}

/// Objet-bloc au sens de BDS : seule une pile de ces objets porte un état de bloc. Le registre d'objets de BDS
/// 1.26.66.1 ne donne un bloc à aucun objet d'identifiant 256 ou plus (lit, porte en bois, chaudron…), ni aux
/// portes et panneaux suspendus d'identifiant négatif (contenu créatif relevé par le banc, harnais
/// `survie-blocs/coffre` de dev-docs/38-PARITE-BDS.md), même quand un bloc porte leur nom.
pub fn is_block_item(item_id: i32, item_name: &str) -> bool {
    item_id < 256 && !item_name.ends_with("_door") && !item_name.ends_with("_hanging_sign")
}

/// Item network ID → block runtime ID mapping for placement.
///
/// Générique : pour un item_id, on récupère son nom via item_registry, puis on
/// lookup le block correspondant dans BLOCKS. Couvre tous les items placables
/// dont le nom item == nom block (cas vanilla de la plupart des items).
pub fn item_to_block(item_id: i32) -> Option<u32> {
    let item_name = item_registry::item_name_by_id(item_id)?;
    if !is_block_item(item_id, item_name) {
        return None;
    }
    let block_id = BLOCKS.get(item_name);
    // BLOCKS.get retourne air (0) si non trouvé ; on exclut ce cas sauf si
    // item_name == "minecraft:air" (hypothèse invraisemblable pour un place).
    if block_id == BLOCKS.air && item_name != "minecraft:air" {
        return None;
    }
    Some(block_id)
}

/// Player inventory: 36 main slots + 4 armor + 1 offhand + cursor + 2x2 craft grid.
///
/// Mirrors PMMP split across PlayerInventory, ArmorInventory, PlayerOffHandInventory,
/// PlayerCursorInventory and PlayerCraftingInventory. Bundled here because Rust lacks
/// `spl_object_id` — InventoryManager identifies them via `InvKey` instead.
#[derive(Clone)]
pub struct PlayerInventory {
    pub slots: Vec<ItemStackWrapper>, // 36 slots (hotbar 0-8, main 9-35)
    pub armor: Vec<ItemStackWrapper>, // 4 slots
    pub offhand: ItemStackWrapper,
    pub cursor: ItemStackWrapper,          // 1 slot (UI slot 0)
    pub craft_grid: [ItemStackWrapper; 4], // 2x2 (UI slots 28..32)
    /// Cases de la fenêtre ouverte adossée à un bloc ou au coffre de l'Ender (`InvKey::Window`) : copie tenue à
    /// jour avec le block entity par `connection::windows`.
    pub window: Vec<ItemStackWrapper>,
    /// Cases temporaires du poste ouvert (`InvKey::Station` : établi, enclume, table d'enchantement…).
    pub station: Vec<ItemStackWrapper>,
    /// Coffre de l'Ender du joueur (27 cases), sauvegardé avec lui.
    pub ender_chest: Vec<ItemStack>,
    /// Graine des options de la table d'enchantement (PMMP `Human::$xpSeed`), 0 tant qu'elle n'est pas tirée.
    pub enchantment_seed: i32,
    /// Deux emplacements d'entrée de l'écran de commerce (UI 4 et 5).
    pub trade_input: [ItemStackWrapper; 2],
    pub held_slot: u8, // 0-8 hotbar index
    next_stack_id: i32,
    /// Cases d'armure ouvertes en écriture depuis la dernière fin de tick, dans l'ordre : BDS envoie un
    /// MobArmourEquipment par pièce changée, dans l'ordre des changements.
    armor_writes: Vec<usize>,
    /// Slots of the bundles a stack request reaches (`InvKey::Bundle`), lent by the bundle registry for the request
    /// and given back after it (`InventoryManager::process_item_stack_request`).
    pub bundles: std::collections::BTreeMap<i32, Vec<ItemStackWrapper>>,
}

impl Default for PlayerInventory {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayerInventory {
    /// The item in a slot of the main inventory, the armor or the offhand (`None` for any other inventory).
    pub fn slot_item(
        &self,
        key: crate::inventory_manager::InvKey,
        slot: usize,
    ) -> Option<ItemStack> {
        use crate::inventory_manager::InvKey;
        let wrapper = match key {
            InvKey::Main => self.slots.get(slot)?,
            InvKey::Armor => self.armor.get(slot)?,
            InvKey::Offhand if slot == 0 => &self.offhand,
            _ => return None,
        };
        Some(wrapper.item.clone())
    }

    /// A slot of the ender chest: puts `item` there when given, and returns what the slot held.
    pub fn ender_chest_slot(&mut self, slot: usize, item: Option<ItemStack>) -> Option<ItemStack> {
        let stored = self.ender_chest.get_mut(slot)?;
        Some(match item {
            Some(item) => std::mem::replace(stored, item),
            None => stored.clone(),
        })
    }

    pub fn new() -> Self {
        Self {
            slots: vec![ItemStackWrapper::air(); 36],
            armor: vec![ItemStackWrapper::air(); 4],
            offhand: ItemStackWrapper::air(),
            cursor: ItemStackWrapper::air(),
            craft_grid: [
                ItemStackWrapper::air(),
                ItemStackWrapper::air(),
                ItemStackWrapper::air(),
                ItemStackWrapper::air(),
            ],
            window: Vec::new(),
            station: Vec::new(),
            ender_chest: vec![ItemStack::AIR; crate::station::chest::ENDER_CHEST_SIZE],
            enchantment_seed: rand::random(),
            trade_input: std::array::from_fn(|_| ItemStackWrapper::air()),
            held_slot: 0,
            next_stack_id: 1,
            armor_writes: Vec::new(),
            bundles: Default::default(),
        }
    }

    pub fn from_parts(
        mut slots: Vec<ItemStackWrapper>,
        mut armor: Vec<ItemStackWrapper>,
        offhand: ItemStackWrapper,
        held_slot: u8,
    ) -> Self {
        slots.resize(36, ItemStackWrapper::air());
        armor.resize(4, ItemStackWrapper::air());

        let max_stack_id = slots
            .iter()
            .chain(armor.iter())
            .chain(std::iter::once(&offhand))
            .map(|slot| slot.stack_id)
            .max()
            .unwrap_or(0);

        Self {
            slots,
            armor,
            offhand,
            cursor: ItemStackWrapper::air(),
            craft_grid: [
                ItemStackWrapper::air(),
                ItemStackWrapper::air(),
                ItemStackWrapper::air(),
                ItemStackWrapper::air(),
            ],
            window: Vec::new(),
            station: Vec::new(),
            ender_chest: vec![ItemStack::AIR; crate::station::chest::ENDER_CHEST_SIZE],
            enchantment_seed: 0,
            trade_input: std::array::from_fn(|_| ItemStackWrapper::air()),
            held_slot: held_slot.min(8),
            next_stack_id: max_stack_id.max(0) + 1,
            armor_writes: Vec::new(),
            bundles: Default::default(),
        }
    }

    /// Get the next unique stack ID.
    pub fn next_stack_id(&mut self) -> i32 {
        let id = self.next_stack_id;
        self.next_stack_id += 1;
        id
    }

    /// Get a mutable reference to a slot inside the logical inventory identified by `key`.
    /// Returns None if the slot is out of range for that inventory.
    pub fn slot_mut(
        &mut self,
        key: crate::inventory_manager::InvKey,
        core_slot: usize,
    ) -> Option<&mut ItemStackWrapper> {
        use crate::inventory_manager::InvKey;
        match key {
            InvKey::Main => self.slots.get_mut(core_slot),
            InvKey::Offhand => (core_slot == 0).then_some(&mut self.offhand),
            InvKey::Armor => {
                if core_slot < self.armor.len() && !self.armor_writes.contains(&core_slot) {
                    self.armor_writes.push(core_slot);
                }
                self.armor.get_mut(core_slot)
            }
            InvKey::Cursor => (core_slot == 0).then_some(&mut self.cursor),
            InvKey::Craft2x2 => self.craft_grid.get_mut(core_slot),
            InvKey::Window => self.window.get_mut(core_slot),
            InvKey::Station => self.station.get_mut(core_slot),
            InvKey::TradeInput => self.trade_input.get_mut(core_slot),
            InvKey::Bundle(id) => self.bundles.get_mut(&id)?.get_mut(core_slot),
        }
    }

    /// Cases d'armure écrites depuis le dernier appel, dans l'ordre de leur première écriture.
    pub fn take_armor_writes(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.armor_writes)
    }

    pub fn slot_ref(
        &self,
        key: crate::inventory_manager::InvKey,
        core_slot: usize,
    ) -> Option<&ItemStackWrapper> {
        use crate::inventory_manager::InvKey;
        match key {
            InvKey::Main => self.slots.get(core_slot),
            InvKey::Offhand => (core_slot == 0).then_some(&self.offhand),
            InvKey::Armor => self.armor.get(core_slot),
            InvKey::Cursor => (core_slot == 0).then_some(&self.cursor),
            InvKey::Craft2x2 => self.craft_grid.get(core_slot),
            InvKey::Window => self.window.get(core_slot),
            InvKey::Station => self.station.get(core_slot),
            InvKey::TradeInput => self.trade_input.get(core_slot),
            InvKey::Bundle(id) => self.bundles.get(&id)?.get(core_slot),
        }
    }

    pub fn inventory_size(&self, key: crate::inventory_manager::InvKey) -> usize {
        use crate::inventory_manager::InvKey;
        match key {
            InvKey::Main => 36,
            InvKey::Offhand => 1,
            InvKey::Armor => 4,
            InvKey::Cursor => 1,
            InvKey::Craft2x2 => 4,
            InvKey::Window => self.window.len(),
            InvKey::Station => self.station.len(),
            InvKey::TradeInput => 2,
            InvKey::Bundle(_) => crate::bundle::SLOTS,
        }
    }

    /// Get the item in the currently held hotbar slot.
    pub fn held_item(&self) -> &ItemStackWrapper {
        &self.slots[self.held_slot as usize]
    }

    /// Nombre d'items portés (inventaire, armure, seconde main), compté par `/clear`.
    pub fn item_count(&self) -> u32 {
        self.slots
            .iter()
            .chain(self.armor.iter())
            .chain(std::iter::once(&self.offhand))
            .filter(|slot| slot.item.id != 0)
            .map(|slot| u32::from(slot.item.count))
            .sum()
    }

    pub fn clear(&mut self) {
        self.slots.fill(ItemStackWrapper::air());
        self.armor.fill(ItemStackWrapper::air());
        self.offhand = ItemStackWrapper::air();
        self.cursor = ItemStackWrapper::air();
        for s in &mut self.craft_grid {
            *s = ItemStackWrapper::air();
        }
        self.held_slot = 0;
        self.next_stack_id = 1;
    }

    /// Add an item to the first available slot.
    /// Returns the slot index if successful, None if inventory is full.
    /// Ajoute un item et renvoie le nombre qui n'a pas trouvé de place (PMMP
    /// `BaseInventory::internalAddItem`) : d'abord les piles identiques non pleines, puis les slots vides,
    /// chaque pile bornée à la taille maximale de l'item (épée 1, perle de l'Ender 16, pierre 64).
    pub fn add_item(&mut self, item: ItemStack) -> u16 {
        let max_stack = crate::item_registry::item_name_by_id(item.id)
            .map(crate::stack_sizes::max_stack_size)
            .unwrap_or(64);
        let mut remaining = item.count;
        let mut empty_slots = Vec::new();
        for (i, entry) in self.slots.iter_mut().enumerate().take(36) {
            let slot = &mut entry.item;
            if slot.is_air() {
                empty_slots.push(i);
                continue;
            }
            let same = slot.id == item.id
                && slot.meta == item.meta
                && slot.block_runtime_id == item.block_runtime_id
                && slot.extra_data == item.extra_data;
            if same && slot.count < max_stack {
                let add = remaining.min(max_stack - slot.count);
                slot.count += add;
                remaining -= add;
                if remaining == 0 {
                    return 0;
                }
            }
        }
        for i in empty_slots {
            let add = remaining.min(max_stack);
            let stack_id = self.next_stack_id();
            self.slots[i] = ItemStackWrapper::new(
                ItemStack {
                    count: add,
                    ..item.clone()
                },
                stack_id,
            );
            remaining -= add;
            if remaining == 0 {
                return 0;
            }
        }
        remaining
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(name: &str, count: u16) -> ItemStack {
        ItemStack {
            id: crate::item_registry::network_id(name).expect("item connu"),
            count,
            ..ItemStack::AIR
        }
    }

    #[test]
    fn add_item_splits_into_max_stacks() {
        // /give @s diamond 5 puis /give @s diamond 70 : BDS 1.26.66.1 donne 64 + 11.
        let mut inventory = PlayerInventory::new();
        assert_eq!(inventory.add_item(stack("minecraft:diamond", 5)), 0);
        assert_eq!(inventory.add_item(stack("minecraft:diamond", 70)), 0);
        assert_eq!(inventory.slots[0].item.count, 64);
        assert_eq!(inventory.slots[1].item.count, 11);
        assert_eq!(inventory.item_count(), 75);
    }

    #[test]
    fn add_item_returns_what_does_not_fit() {
        let mut inventory = PlayerInventory::new();
        assert_eq!(
            inventory.add_item(stack("minecraft:diamond", 64 * 36 + 3)),
            3
        );
    }
}

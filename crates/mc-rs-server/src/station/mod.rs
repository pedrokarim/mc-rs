//! Postes de travail et conteneurs : fenêtre ouverte par un joueur, logique de chaque poste (table d'enchantement,
//! enclume, meule, tailleur de pierre, métier à tisser, table de forgeron, table de cartographie, balise) et
//! fonctionnement des blocs qui travaillent seuls (fours, alambic, feu de camp, balise, crafteur).
//!
//! Une fenêtre est soit l'inventaire d'un bloc gardé dans son block entity (coffre simple ou double, tonneau,
//! boîte de Shulker, entonnoir, distributeur, dropper, fours, alambic, crafteur), soit le coffre de l'Ender du
//! joueur, soit un poste dont les cases sont temporaires (PMMP `TemporaryInventory` : rendues au joueur à la
//! fermeture). Ouverture, numéros de fenêtre et cases réseau : PMMP `InventoryManager` (`onCurrentWindowChange`,
//! `createComplexSlotMapping`, `createContainerOpen`).

pub mod anvil;
pub mod beacon;
pub mod brewing;
pub mod campfire;
pub mod cartography;
pub mod chest;
pub mod crafter;
pub mod data;
pub mod enchanting;
pub mod furnace;
pub mod grindstone;
pub mod item_nbt;
pub mod loom;
pub mod shulker;
pub mod smithing;
pub mod stonecutter;

use mc_rs_proto::packets::player::ItemStack;

use crate::block_entities::BlockEntityKind;
use crate::world::chunk_cache::ChunkCache;

/// `ContainerType` du schéma Mojang (`WindowTypes` de PMMP).
pub mod window_type {
    pub const CONTAINER: u8 = 0;
    pub const WORKBENCH: u8 = 1;
    pub const FURNACE: u8 = 2;
    pub const ENCHANTMENT: u8 = 3;
    pub const BREWING_STAND: u8 = 4;
    pub const ANVIL: u8 = 5;
    pub const DISPENSER: u8 = 6;
    pub const DROPPER: u8 = 7;
    pub const HOPPER: u8 = 8;
    pub const BEACON: u8 = 13;
    pub const LOOM: u8 = 24;
    pub const GRINDSTONE: u8 = 26;
    pub const BLAST_FURNACE: u8 = 27;
    pub const SMOKER: u8 = 28;
    pub const STONECUTTER: u8 = 29;
    pub const CARTOGRAPHY: u8 = 30;
    pub const SMITHING_TABLE: u8 = 33;
    pub const CRAFTER: u8 = 36;
}

/// Poste dont les cases sont temporaires, branchées sur la fenêtre UI (124) du client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Station {
    Workbench,
    Anvil,
    Enchanting,
    Grindstone,
    Stonecutter,
    Loom,
    Cartography,
    Smithing,
    Beacon,
}

impl Station {
    /// Cases réseau de la fenêtre UI → cases du poste (PMMP `UIInventorySlotOffset`).
    pub fn slot_map(self) -> &'static [(u32, usize)] {
        match self {
            Station::Workbench => &[
                (32, 0),
                (33, 1),
                (34, 2),
                (35, 3),
                (36, 4),
                (37, 5),
                (38, 6),
                (39, 7),
                (40, 8),
            ],
            Station::Anvil => &[(1, 0), (2, 1)],
            Station::Stonecutter => &[(3, 0)],
            Station::Loom => &[(9, 0), (10, 1), (11, 2)],
            Station::Cartography => &[(12, 0), (13, 1)],
            Station::Enchanting => &[(14, 0), (15, 1)],
            Station::Grindstone => &[(16, 0), (17, 1)],
            Station::Beacon => &[(27, 0)],
            Station::Smithing => &[(51, 0), (52, 1), (53, 2)],
        }
    }

    pub fn size(self) -> usize {
        self.slot_map().len()
    }

    /// Nombre de cases de la fenêtre propre au poste, envoyée par `InventoryContent` à l'ouverture : mesuré sur
    /// BDS 1.26.70.3 (suites `postes` et `cartes`). Les postes qui ont un résultat y ajoutent une case vide après
    /// leurs entrées (enclume, meule, tailleur, métier, cartographie) ; l'établi n'a pas de fenêtre propre.
    pub fn bds_window_size(self) -> usize {
        match self {
            Station::Workbench => 0,
            Station::Beacon => 1,
            Station::Enchanting | Station::Stonecutter => 2,
            Station::Anvil | Station::Grindstone | Station::Cartography | Station::Smithing => 3,
            Station::Loom => 4,
        }
    }

    /// Type de fenêtre envoyé dans `ContainerOpen` (PMMP `createContainerOpen`).
    pub fn window_type(self) -> u8 {
        match self {
            Station::Workbench => window_type::WORKBENCH,
            Station::Anvil => window_type::ANVIL,
            Station::Enchanting => window_type::ENCHANTMENT,
            Station::Grindstone => window_type::GRINDSTONE,
            Station::Stonecutter => window_type::STONECUTTER,
            Station::Loom => window_type::LOOM,
            Station::Cartography => window_type::CARTOGRAPHY,
            Station::Smithing => window_type::SMITHING_TABLE,
            Station::Beacon => window_type::BEACON,
        }
    }

    /// Poste ouvert par un bloc (nom court de la palette).
    pub fn of_block(short: &str) -> Option<Self> {
        Some(match short {
            "crafting_table" => Station::Workbench,
            "anvil" | "chipped_anvil" | "damaged_anvil" => Station::Anvil,
            "enchanting_table" => Station::Enchanting,
            "grindstone" => Station::Grindstone,
            "stonecutter_block" => Station::Stonecutter,
            "loom" => Station::Loom,
            "cartography_table" => Station::Cartography,
            "smithing_table" => Station::Smithing,
            "beacon" => Station::Beacon,
            _ => return None,
        })
    }
}

/// Origine des cases d'une fenêtre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowSource {
    /// Block entity d'un conteneur ; deux positions pour un coffre double (27 cases chacune, la première d'abord).
    Block {
        kind: BlockEntityKind,
        parts: Vec<[i32; 3]>,
    },
    /// Coffre de l'Ender du joueur (27 cases gardées avec le joueur).
    EnderChest,
    /// Poste aux cases temporaires.
    Station(Station),
    /// Inventaire d'une entité (`entity_interact::entity_inventory`) : monture, bateau ou wagonnet à
    /// coffre.
    Entity {
        runtime_id: u64,
        unique_id: i64,
        kind: crate::mob_entities::MobKind,
        size: usize,
    },
}

/// Fenêtre ouverte par un joueur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenWindow {
    pub source: WindowSource,
    /// Bloc cliqué (envoyé dans `ContainerOpen`).
    pub pos: [i32; 3],
    pub window_id: u8,
    /// Propriétés du four ou de l'alambic (`ContainerSetData`), envoyées juste avant `ContainerOpen`.
    pub data: Vec<(i32, i32)>,
}

/// Propriétés de la fenêtre d'un bloc à tuile (`ContainerSetData`) : four, haut fourneau, fumoir, alambic.
pub fn window_data(kind: BlockEntityKind, data: &BlockData) -> Vec<(i32, i32)> {
    match kind {
        BlockEntityKind::Furnace | BlockEntityKind::BlastFurnace | BlockEntityKind::Smoker => {
            furnace::window_data(data)
        }
        BlockEntityKind::BrewingStand => brewing::window_data(data),
        _ => Vec::new(),
    }
}

impl OpenWindow {
    pub fn station(&self) -> Option<Station> {
        match self.source {
            WindowSource::Station(s) => Some(s),
            _ => None,
        }
    }

    /// Nombre de cases de la fenêtre.
    pub fn size(&self) -> usize {
        match &self.source {
            WindowSource::Block { kind, parts } => {
                crate::block::container::size(*kind) * parts.len()
            }
            WindowSource::EnderChest => crate::station::chest::ENDER_CHEST_SIZE,
            WindowSource::Station(s) => s.size(),
            WindowSource::Entity { size, .. } => *size,
        }
    }

    pub fn window_type(&self) -> u8 {
        match &self.source {
            WindowSource::Block { kind, .. } => block_window_type(*kind),
            WindowSource::EnderChest => window_type::CONTAINER,
            WindowSource::Station(s) => s.window_type(),
            WindowSource::Entity { kind, .. } => {
                crate::entity_interact::entity_inventory::window_type(*kind)
            }
        }
    }

    /// Position et case du block entity qui porte la case `slot` de la fenêtre.
    pub fn block_slot(&self, slot: usize) -> Option<([i32; 3], usize)> {
        let WindowSource::Block { kind, parts } = &self.source else {
            return None;
        };
        let per_part = crate::block::container::size(*kind);
        let pos = *parts.get(slot / per_part)?;
        Some((pos, slot % per_part))
    }
}

/// Type de fenêtre de l'inventaire d'un bloc (PMMP `createContainerOpen`, crafteur : `ContainerType::CRAFTER`).
pub fn block_window_type(kind: BlockEntityKind) -> u8 {
    match kind {
        BlockEntityKind::Furnace => window_type::FURNACE,
        BlockEntityKind::BlastFurnace => window_type::BLAST_FURNACE,
        BlockEntityKind::Smoker => window_type::SMOKER,
        BlockEntityKind::BrewingStand => window_type::BREWING_STAND,
        BlockEntityKind::Hopper => window_type::HOPPER,
        BlockEntityKind::Dispenser => window_type::DISPENSER,
        BlockEntityKind::Dropper => window_type::DROPPER,
        BlockEntityKind::Crafter => window_type::CRAFTER,
        _ => window_type::CONTAINER,
    }
}

/// Contenu actuel des cases d'une fenêtre adossée à des block entities (`None` si un bloc a disparu).
pub fn read_block_window(cache: &mut ChunkCache, window: &OpenWindow) -> Option<Vec<ItemStack>> {
    let WindowSource::Block { kind, parts } = &window.source else {
        return None;
    };
    let per_part = crate::block::container::size(*kind);
    let mut w = crate::block::world::BlockWorld::new(cache);
    let mut out = Vec::with_capacity(per_part * parts.len());
    for &pos in parts {
        if crate::block::container::kind_of(w.get(pos)) != Some(*kind) {
            return None;
        }
        let mut slots = crate::block::container::inventory_mut(&mut w, pos)?.clone();
        slots.resize(per_part, ItemStack::AIR);
        out.extend(slots);
    }
    Some(out)
}

/// Écrit une case d'une fenêtre adossée à des block entities.
pub fn write_block_window(
    cache: &mut ChunkCache,
    window: &OpenWindow,
    slot: usize,
    item: ItemStack,
) {
    if let Some((pos, inner)) = window.block_slot(slot) {
        crate::block::container::set_slot(cache, pos, inner, item);
    }
}

/// Bloc posé depuis un objet : une boîte de Shulker reprend son contenu et sa face ouverte, un conteneur nommé
/// garde le nom de l'objet (PMMP `ShulkerBox::copyDataFromItem`, `NameableTrait::copyDataFromItem`).
pub fn on_placed(
    w: &mut crate::block::world::BlockWorld,
    pos: [i32; 3],
    item: &ItemStack,
    face: crate::block::facing::Facing,
) {
    crate::block::tiles::on_placed(w, pos, item);
    let id = w.get(pos);
    if shulker::is_shulker_box(crate::block::state::name(id)) {
        shulker::copy_from_item(w, pos, item, face);
        return;
    }
    let Some(name) = item_nbt::custom_name(item) else {
        return;
    };
    if crate::block::container::kind_of(id).is_none() {
        return;
    }
    crate::block::container::inventory_mut(w, pos);
    if let Some(be) = w.block_entity_mut(pos) {
        be.custom_name = Some(name);
    }
    w.send_block_entity(pos);
}

/// Action d'une demande d'objets qui fabrique dans un poste.
#[derive(Debug, Clone, Copy)]
pub enum CraftAction<'a> {
    /// `CraftRecipe` : option de la table d'enchantement, recette du tailleur de pierre, de la table de forgeron ou
    /// de la table de cartographie.
    Recipe {
        id: u32,
        times: u8,
    },
    /// `CraftRecipeOptional` : enclume et table de cartographie, avec le nom saisi.
    Optional {
        id: u32,
        text: Option<&'a str>,
    },
    Grindstone,
    Loom {
        pattern: &'a str,
        times: u8,
    },
    BeaconPayment {
        primary: i32,
        secondary: i32,
    },
}

/// Résultat d'une recette de poste : objet créé (pris ensuite par le client dans la sortie) et entrées retirées
/// (case du poste, nombre).
#[derive(Debug, Clone, PartialEq)]
pub struct Craft {
    pub output: ItemStack,
    pub consume: Vec<(usize, u16)>,
}

/// Effets d'une recette de poste sur le joueur et le monde, appliqués une fois la demande acceptée.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Effects {
    /// Niveaux d'expérience retirés.
    pub xp_levels_spent: i32,
    /// Nouvelle graine d'enchantement (PMMP `regenerateEnchantmentSeed`).
    pub regenerate_seed: bool,
    /// L'enclume a servi : 12 % de chances de s'abîmer (dragonfly `handleCraftRecipeOptional`).
    pub anvil_used: bool,
    /// Effets choisis à la balise (primaire, secondaire).
    pub beacon: Option<(i32, i32)>,
    /// Points d'expérience rendus en orbes (meule).
    pub xp_orbs: u32,
    /// Decorated pot made of four pottery sherds: CarefulRestoration statistic for the player.
    pub careful_restoration: bool,
}

/// Ce qu'un poste sait du joueur et du bloc pendant une recette.
#[derive(Debug, Clone, Default)]
pub struct CraftContext {
    pub xp_level: i32,
    /// Ressources infinies (créatif) : ni niveaux ni lapis.
    pub creative: bool,
    /// Niveau de la pyramide de la balise ouverte.
    pub beacon_level: u8,
    /// Démarrage du compteur d'acteurs du monde : identifiants des cartes créées à la table de cartographie.
    pub actor_world_start: u32,
    pub effects: Effects,
}

/// Recette d'un poste (cases du poste dans `slots`).
pub fn craft(
    station: Station,
    action: CraftAction,
    slots: &[ItemStack],
    offer: &enchanting::Offer,
    ctx: &mut CraftContext,
) -> Result<Craft, String> {
    match (station, action) {
        (Station::Enchanting, CraftAction::Recipe { id, .. }) => {
            enchanting::craft(slots, offer, id, ctx)
        }
        (Station::Anvil, CraftAction::Optional { text, .. }) => anvil::craft(slots, text, ctx),
        (Station::Grindstone, CraftAction::Grindstone) => grindstone::craft(slots, ctx),
        (Station::Stonecutter, CraftAction::Recipe { id, times }) => {
            stonecutter::craft(slots, id, times)
        }
        (Station::Smithing, CraftAction::Recipe { id, .. }) => smithing::craft(slots, id),
        (Station::Loom, CraftAction::Loom { pattern, times }) => loom::craft(slots, pattern, times),
        (Station::Cartography, CraftAction::Recipe { id, .. }) => {
            cartography::craft(slots, id, None, ctx)
        }
        (Station::Cartography, CraftAction::Optional { id, text }) => {
            cartography::craft(slots, id, text, ctx)
        }
        (Station::Beacon, CraftAction::BeaconPayment { primary, secondary }) => {
            beacon::pay(slots, primary, secondary, ctx)
        }
        (station, action) => Err(format!("{action:?} is not valid in {station:?}")),
    }
}

/// État des blocs qui travaillent seuls, gardé dans leur block entity et sauvegardé avec lui.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlockData {
    /// Four : ticks de combustion restants (`BurnTime`), durée du combustible (`BurnDuration`), progression de la
    /// cuisson (`CookTime`), expérience en réserve, en millièmes de point (`StoredXPInt` en points entiers).
    pub burn_time: i32,
    pub burn_duration: i32,
    pub cook_time: i32,
    pub stored_xp_milli: i32,
    /// Alambic : progression (`CookTime`), charges de poudre restantes (`FuelAmount`) et totales (`FuelTotal`).
    pub brew_time: i32,
    pub fuel_amount: i32,
    pub fuel_total: i32,
    /// Feu de camp : temps de cuisson de chaque emplacement (`ItemTime1` à `ItemTime4`).
    pub campfire_times: [i32; 4],
    /// Balise : effets choisis (`primary`, `secondary`) et niveau de la pyramide (non sauvegardé, recalculé).
    pub beacon_primary: i32,
    pub beacon_secondary: i32,
    pub beacon_levels: i32,
    /// Coffre double : position (x, z) de l'autre moitié (`pairx`, `pairz`).
    pub pair: Option<[i32; 2]>,
    /// Boîte de Shulker : face ouverte (`facing`).
    pub facing: u8,
    /// Crafteur : cases désactivées (bit par case) et ticks avant la fin de l'animation de fabrication.
    pub disabled_slots: u16,
    pub crafting_ticks: i32,
}

impl BlockData {
    /// État d'un block entity créé sans NBT (pose, `/setblock`, ouverture). Une boîte de Shulker s'ouvre alors vers
    /// le haut, comme chez Allay (`BlockEntityShulkerBoxBaseComponentImpl`) et à la relecture d'une NBT sans
    /// `facing` ; PMMP prend le nord.
    pub fn for_kind(kind: BlockEntityKind) -> Self {
        let mut data = Self::default();
        if kind == BlockEntityKind::ShulkerBox {
            data.facing = crate::block::facing::Facing::Up.index();
        }
        data
    }
}

/// Blocs qui travaillent seuls, un tick de jeu : fours, alambics et balises des chunks actifs d'une dimension (le
/// feu de camp et le crafteur passent par les mises à jour programmées, comme chez PMMP et BDS).
pub fn tick(cache: &mut ChunkCache, players: &[(i32, i32)]) {
    let chunks = crate::block::redstone::ticking_chunks(cache, players);
    furnace::tick(cache, &chunks);
    brewing::tick(cache, &chunks);
    beacon::tick(cache, &chunks);
}

/// Pile d'un item de la palette par son nom (`minecraft:...`).
pub fn stack(name: &str, count: u16) -> Option<ItemStack> {
    crate::block::world::item_stack(name, count)
}

/// Nom complet d'un item (`minecraft:...`), `None` pour l'air.
pub fn item_name(item: &ItemStack) -> Option<&'static str> {
    crate::block::container::item_name(item)
}

/// Nom court d'un item (sans `minecraft:`).
pub fn short_name(item: &ItemStack) -> &'static str {
    item_name(item)
        .map(|n| n.strip_prefix("minecraft:").unwrap_or(n))
        .unwrap_or("")
}

/// Entier d'une NBT de block entity, quelle que soit sa largeur (Byte, Short, Int).
pub fn nbt_int(c: &mc_rs_nbt::NbtCompound, key: &str) -> Option<i32> {
    match c.get(key)? {
        mc_rs_nbt::NbtTag::Byte(v) => Some(i32::from(*v)),
        mc_rs_nbt::NbtTag::Short(v) => Some(i32::from(*v)),
        mc_rs_nbt::NbtTag::Int(v) => Some(*v),
        _ => None,
    }
}

/// Champs propres aux postes et conteneurs dans la NBT d'un block entity (disque et réseau).
pub fn write_nbt(be: &crate::block_entities::BlockEntity, c: &mut mc_rs_nbt::NbtCompound) {
    match be.kind {
        BlockEntityKind::Furnace | BlockEntityKind::BlastFurnace | BlockEntityKind::Smoker => {
            furnace::write_nbt(&be.data, c)
        }
        BlockEntityKind::BrewingStand => brewing::write_nbt(&be.data, c),
        BlockEntityKind::Campfire => campfire::write_nbt(be, c),
        BlockEntityKind::Beacon => beacon::write_nbt(&be.data, c),
        BlockEntityKind::Chest | BlockEntityKind::TrappedChest => chest::write_nbt(&be.data, c),
        BlockEntityKind::ShulkerBox => shulker::write_nbt(&be.data, c),
        BlockEntityKind::Crafter => crafter::write_nbt(&be.data, c),
        _ => {}
    }
}

/// Relit les champs écrits par `write_nbt`.
pub fn read_nbt(be: &mut crate::block_entities::BlockEntity, c: &mc_rs_nbt::NbtCompound) {
    match be.kind {
        BlockEntityKind::Furnace | BlockEntityKind::BlastFurnace | BlockEntityKind::Smoker => {
            furnace::read_nbt(&mut be.data, c)
        }
        BlockEntityKind::BrewingStand => brewing::read_nbt(&mut be.data, c),
        BlockEntityKind::Campfire => campfire::read_nbt(be, c),
        BlockEntityKind::Beacon => beacon::read_nbt(&mut be.data, c),
        BlockEntityKind::Chest | BlockEntityKind::TrappedChest => chest::read_nbt(be, c),
        BlockEntityKind::ShulkerBox => shulker::read_nbt(&mut be.data, c),
        BlockEntityKind::Crafter => crafter::read_nbt(&mut be.data, c),
        _ => {}
    }
}

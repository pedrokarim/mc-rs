//! Block entities — ports de `.reference/PocketMine-MP/src/block/tile/*`.
//!
//! Data model pour chest, furnace, sign, bed, etc. Les block entities sont
//! des blocs avec état persistant (inventaire, texte, recettes en cours...).
//! Ils sont stockés séparément dans le chunk (`BlockActor` en vanilla) et
//! syncés au client via `BlockActorDataPacket`.

use mc_rs_nbt::{NbtCompound, NbtRoot, NbtTag};
use mc_rs_proto::packets::player::ItemStack;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockEntityKind {
    Chest,
    TrappedChest,
    DoubleChest, // déduit par paire lors du chargement
    Furnace,
    BlastFurnace,
    Smoker,
    Barrel,
    Hopper,
    Dispenser,
    Dropper,
    BrewingStand,
    EnchantingTable,
    Sign,
    /// Panneau suspendu : même tuile que `Sign`, identifiant `HangingSign` chez BDS.
    HangingSign,
    Bed,
    Banner,
    MobSpawner,
    Jukebox,
    Skull,
    FlowerPot,
    EnderChest,
    ItemFrame,
    Lectern,
    EndGateway,
    ShulkerBox,
    Campfire,
    CommandBlock,
    StructureBlock,
    Beacon,
    Conduit,
    DaylightSensor,
    NoteBlock,
    PistonArm,
    /// Bloc poussé par un piston, le temps du mouvement (`moving_block`).
    MovingBlock,
    Cauldron,
    Bell,
    /// Comparateur : signal de sortie (`OutputSignal`).
    Comparator,
    /// Crafteur : grille de 3 x 3 (`Items`).
    Crafter,
    /// Générateur d'épreuves : configurations normale et sinistre, état des vagues (tags gardés dans `extra_nbt`).
    TrialSpawner,
    /// Coffre-fort : clé, table de butin, joueurs récompensés (tags `config` et `data` gardés dans `extra_nbt`).
    Vault,
    /// Pot décoré : tessons (`sherds`) et objet contenu (`items[0]`, tag `item`).
    DecoratedPot,
    /// Ruche ou nid d'abeilles : abeilles à l'intérieur (tags `Occupants` et `ShouldSpawnBees` gardés dans
    /// `extra_nbt`, `mob_beehive`).
    Beehive,
    /// Bibliothèque sculptée : six cases de livres (`Items`, cases vides comprises, rangées par indice).
    ChiseledBookshelf,
    /// Étagère : trois cases (`block::shelf`).
    Shelf,
    /// Suspicious sand or gravel: brush count and direction (`block::brushable`, tags kept in `extra_nbt`).
    BrushableBlock,
}

impl BlockEntityKind {
    /// Identifiant string PMMP `TileFactory::TILE_*`.
    /// Tuile de panneau, debout, mural ou suspendu (`block::sign`).
    pub fn is_sign(&self) -> bool {
        matches!(self, Self::Sign | Self::HangingSign)
    }

    pub fn identifier(&self) -> &'static str {
        match self {
            Self::Chest | Self::DoubleChest => "Chest",
            Self::TrappedChest => "TrappedChest",
            Self::Furnace => "Furnace",
            Self::BlastFurnace => "BlastFurnace",
            Self::Smoker => "Smoker",
            Self::Barrel => "Barrel",
            Self::Hopper => "Hopper",
            Self::Dispenser => "Dispenser",
            Self::Dropper => "Dropper",
            Self::BrewingStand => "BrewingStand",
            Self::EnchantingTable => "EnchantTable",
            Self::Sign => "Sign",
            Self::HangingSign => "HangingSign",
            Self::Bed => "Bed",
            Self::Banner => "Banner",
            Self::MobSpawner => "MobSpawner",
            Self::Jukebox => "Jukebox",
            Self::Skull => "Skull",
            Self::FlowerPot => "FlowerPot",
            Self::EnderChest => "EnderChest",
            Self::ItemFrame => "ItemFrame",
            Self::Lectern => "Lectern",
            Self::EndGateway => "EndGateway",
            Self::ShulkerBox => "ShulkerBox",
            Self::Campfire => "Campfire",
            Self::CommandBlock => "CommandBlock",
            Self::StructureBlock => "StructureBlock",
            Self::Beacon => "Beacon",
            Self::Conduit => "Conduit",
            Self::DaylightSensor => "DaylightDetector",
            Self::NoteBlock => "Music",
            Self::PistonArm => "PistonArm",
            Self::MovingBlock => "MovingBlock",
            Self::Cauldron => "Cauldron",
            Self::Bell => "Bell",
            Self::Comparator => "Comparator",
            Self::Crafter => "Crafter",
            Self::TrialSpawner => "TrialSpawner",
            Self::Vault => "Vault",
            Self::DecoratedPot => "DecoratedPot",
            Self::Beehive => "Beehive",
            Self::ChiseledBookshelf => "ChiseledBookshelf",
            Self::Shelf => "Shelf",
            Self::BrushableBlock => "BrushableBlock",
        }
    }

    /// Taille d'inventaire pour les block entities contenants.
    /// PMMP `Inventory::getDefaultSize()` de chaque block inventory.
    pub fn inventory_size(&self) -> Option<usize> {
        match self {
            Self::Chest | Self::TrappedChest | Self::Barrel | Self::ShulkerBox => Some(27),
            Self::DoubleChest => Some(54),
            Self::Furnace | Self::BlastFurnace | Self::Smoker => Some(3), // input, fuel, output
            Self::Hopper => Some(5),
            Self::Dispenser | Self::Dropper => Some(9),
            Self::BrewingStand => Some(5), // ingrédient, 3 fioles, poudre de blaze
            Self::Campfire => Some(4),
            Self::Crafter => Some(9),
            Self::ChiseledBookshelf => Some(6),
            Self::Shelf => Some(crate::block::shelf::SLOTS),
            _ => None,
        }
    }
}

/// Table de butin d'un conteneur pas encore ouvert (tags `LootTable` et `LootTableSeed` de BDS) : le contenu n'est
/// tiré qu'au premier accès ([`BlockEntity::unpack_loot`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingLoot {
    /// Chemin de BDS, `loot_tables/chests/simple_dungeon.json`.
    pub table: String,
    pub seed: i32,
}

/// État partagé d'un block entity.
#[derive(Debug, Clone)]
pub struct BlockEntity {
    pub kind: BlockEntityKind,
    pub position: [i32; 3],
    /// Items (si inventory-backed). Size = kind.inventory_size().unwrap_or(0).
    pub items: Vec<ItemStack>,
    /// Custom name (pour chest / furnace avec renaming anvil).
    pub custom_name: Option<String>,
    /// Fours, alambic, feu de camp, balise, coffre double, crafteur (`station::BlockData`).
    pub data: crate::station::BlockData,
    /// Juke-box : poignée du son du disque qui joue (non sauvegardée), le disque est `items[0]`.
    pub record_handle: Option<u64>,
    /// Pour MobSpawner : identifiant de l'entité à faire apparaître
    /// (`minecraft:blaze`…). Sert au rendu (mob qui tourne) et au tick de spawn.
    pub spawn_entity: Option<String>,
    /// Bloc de notes : hauteur de la note (0 à 24, PMMP `tile\Note`, tag `note`).
    pub note: u8,
    /// Comparateur : signal de sortie (tag `OutputSignal`).
    pub output_signal: u8,
    /// Entonnoir : ticks avant le prochain transfert (tag `TransferCooldown`).
    pub transfer_cooldown: u8,
    /// Pupitre : page ouverte (tag `page`) ; le livre est `items[0]`.
    pub page: u32,
    /// Piston : bras et mouvement en cours (block entity `PistonArm`).
    pub piston: Option<Box<crate::block::redstone::piston::Arm>>,
    /// Bloc en mouvement : bloc d'origine, block entity emporté, piston (block entity `MovingBlock`).
    pub moving: Option<Box<crate::block::redstone::piston::Moving>>,
    /// Portail de l'End : point de sortie (tag `ExitPortal`, `world::end_gateway_exit`).
    pub exit_portal: Option<[i32; 3]>,
    /// Portail de l'End : vérification de la sortie à faire, comme BDS au chargement d'un portail qui a une
    /// sortie (non sauvegardé).
    pub exit_check_pending: bool,
    /// Bannière, crâne : tags propres au bloc (`Base`, `Patterns`, `SkullType`, `Rotation`…), écrits tels quels.
    pub extra_nbt: NbtCompound,
    pub command_due: Option<u64>,
    /// Butin pas encore tiré (coffre, tonneau, distributeur ou pot décoré d'une structure).
    pub loot: Option<PendingLoot>,
    /// Coffre-fort : joueurs reliés et objet montré, gardés en mémoire seulement comme chez BDS.
    pub vault: Option<Box<crate::block::vault::Shared>>,
    /// Générateur d'épreuve : changement décidé, appliqué au tick suivant (non sauvegardé).
    pub trial_spawner: Option<Box<crate::block::trial_spawner::Runtime>>,
    /// Brushable block: cooldown and reset deadlines (not saved).
    pub brushing: crate::block::brushable::Timers,
}

impl BlockEntity {
    pub fn new(kind: BlockEntityKind, position: [i32; 3]) -> Self {
        let items = vec![ItemStack::AIR; kind.inventory_size().unwrap_or(0)];
        Self {
            kind,
            position,
            items,
            custom_name: None,
            data: crate::station::BlockData::for_kind(kind),
            record_handle: None,
            spawn_entity: None,
            note: 0,
            output_signal: 0,
            transfer_cooldown: 0,
            page: 0,
            piston: None,
            moving: None,
            exit_portal: None,
            exit_check_pending: false,
            extra_nbt: NbtCompound::new(),
            command_due: None,
            loot: None,
            vault: None,
            trial_spawner: None,
            brushing: Default::default(),
        }
    }

    /// Spawner de mobs pré-rempli avec l'entité à faire apparaître (`minecraft:blaze`).
    pub fn new_spawner(position: [i32; 3], entity: &str) -> Self {
        let mut be = Self::new(BlockEntityKind::MobSpawner, position);
        be.spawn_entity = Some(entity.to_string());
        be
    }

    /// Tire le butin en attente dans les cases, comme BDS au premier accès au contenu.
    pub fn unpack_loot(&mut self) {
        if let Some(loot) = self.loot.take() {
            let origin = Some([self.position[0], self.position[2]]);
            crate::loot_table::fill_container(
                &mut self.items,
                &loot.table,
                loot.seed as u32,
                origin,
            );
        }
    }

    /// NBT réseau de ce block entity, tel que l'envoie `BlockActorData`.
    pub fn network_nbt(&self) -> Vec<u8> {
        let compound = match self.kind {
            // BDS 1.26.70.3 envoie au coffre-fort sa seule part réseau, sans identifiant ni position.
            BlockEntityKind::Vault => crate::block::vault::network_compound(self),
            BlockEntityKind::TrialSpawner => crate::block::trial_spawner::network_compound(self),
            _ => self.to_compound(),
        };
        let mut buf = Vec::new();
        mc_rs_nbt::write_nbt_network(&mut buf, &NbtRoot::new("", compound));
        buf
    }

    /// Compound NBT vanilla de ce block entity (champs communs + spécifiques).
    pub fn to_compound(&self) -> NbtCompound {
        let mut c = NbtCompound::new();
        c.insert("id".into(), NbtTag::String(self.kind.identifier().into()));
        c.insert("x".into(), NbtTag::Int(self.position[0]));
        c.insert("y".into(), NbtTag::Int(self.position[1]));
        c.insert("z".into(), NbtTag::Int(self.position[2]));
        // These tiles omit isMovable on BDS.
        if !self.kind.is_sign()
            && !matches!(
                self.kind,
                BlockEntityKind::CommandBlock
                    | BlockEntityKind::Shelf
                    | BlockEntityKind::ItemFrame
                    | BlockEntityKind::Jukebox
                    | BlockEntityKind::BrushableBlock
            )
        {
            c.insert("isMovable".into(), NbtTag::Byte(1));
        }
        if let Some(name) = &self.custom_name {
            c.insert("CustomName".into(), NbtTag::String(name.clone()));
        }
        match self.kind {
            BlockEntityKind::MobSpawner => {
                // Champs vanilla (réf PMMP `MonsterSpawner.php`).
                if let Some(entity) = &self.spawn_entity {
                    c.insert("EntityIdentifier".into(), NbtTag::String(entity.clone()));
                }
                // `Delay` et dimensions affichées des générateurs posés par la génération, relevés dans les
                // sauvegardes de BDS 1.26.66.1 (donjons : zombie, araignée, squelette ; mines : araignée
                // venimeuse) : 20, puis 0,8 × 1,8 quel que soit le mob.
                //
                // shortcut: `Delay` reste à 20, le compte à rebours du générateur n'étant pas gardé
                // (`mob_spawner::tick_spawners`), à reprendre avec lui.
                c.insert("Delay".into(), NbtTag::Short(20));
                c.insert("MinSpawnDelay".into(), NbtTag::Short(200));
                c.insert("MaxSpawnDelay".into(), NbtTag::Short(800));
                c.insert("SpawnCount".into(), NbtTag::Short(4));
                c.insert("SpawnRange".into(), NbtTag::Short(4));
                c.insert("MaxNearbyEntities".into(), NbtTag::Short(6));
                c.insert("RequiredPlayerRange".into(), NbtTag::Short(16));
                // Dimensions de l'entité affichée (mob qui tourne dans le bloc) : sans elles le client ne rend pas
                // le mob.
                c.insert("DisplayEntityWidth".into(), NbtTag::Float(0.8));
                c.insert("DisplayEntityHeight".into(), NbtTag::Float(1.8));
                c.insert("DisplayEntityScale".into(), NbtTag::Float(1.0));
            }
            BlockEntityKind::NoteBlock => {
                c.insert("note".into(), NbtTag::Byte(self.note as i8));
            }
            BlockEntityKind::Comparator => {
                c.insert(
                    "OutputSignal".into(),
                    NbtTag::Int(self.output_signal as i32),
                );
            }
            BlockEntityKind::PistonArm => {
                crate::block::redstone::piston::write_arm(self.piston.as_deref(), &mut c);
            }
            BlockEntityKind::Lectern => {
                // PMMP `tile\Lectern::writeSaveData`, dragonfly `Lectern::EncodeNBT`.
                let book = self.items.first().filter(|b| !b.is_air());
                c.insert("hasBook".into(), NbtTag::Byte(book.is_some() as i8));
                c.insert("page".into(), NbtTag::Int(self.page as i32));
                if let Some(book) = book {
                    if let Some(mut tag) = item_compound(book, 0) {
                        tag.remove("Slot");
                        c.insert("book".into(), NbtTag::Compound(tag));
                    }
                    c.insert(
                        "totalPages".into(),
                        NbtTag::Int(crate::block::redstone::lectern::page_count(book) as i32),
                    );
                }
            }
            BlockEntityKind::MovingBlock => {
                if let Some(moving) = &self.moving {
                    crate::block::redstone::piston::write_moving(moving, &mut c);
                }
            }
            // `EndGatewayBlockActor::save` de BDS : `Age` (Int), `ExitPortal` (trois Int),
            // `EndGatewayBadPosChecked` (Byte).
            BlockEntityKind::EndGateway => {
                // shortcut: `Age` reste à 0 (pas de tick des portails), le client recompte de lui-même ;
                // à faire avec un tick des block entities de l'End.
                c.insert("Age".into(), NbtTag::Int(0));
                let exit = self.exit_portal.unwrap_or_default();
                c.insert(
                    "ExitPortal".into(),
                    NbtTag::List(exit.iter().map(|v| NbtTag::Int(*v)).collect()),
                );
                c.insert("EndGatewayBadPosChecked".into(), NbtTag::Byte(1));
            }
            // Feu de camp : `Item1` à `Item4` (PMMP `tile\Campfire`).
            BlockEntityKind::Campfire => {}
            // Pot décoré : l'objet contenu, compound vide (`Count` 0, `Name` vide) s'il n'y en a pas, comme BDS.
            BlockEntityKind::DecoratedPot => {
                let item = self.items.first().filter(|it| !it.is_air());
                let mut tag = item.and_then(|it| item_compound(it, 0)).unwrap_or_else(|| {
                    let mut tag = NbtCompound::new();
                    tag.insert("Count".into(), NbtTag::Byte(0));
                    tag.insert("Damage".into(), NbtTag::Short(0));
                    tag.insert("Name".into(), NbtTag::String(String::new()));
                    tag
                });
                tag.remove("Slot");
                tag.insert("WasPickedUp".into(), NbtTag::Byte(0));
                c.insert("item".into(), NbtTag::Compound(tag));
            }
            // Cadre (PMMP `tile\ItemFrame`, champs de BDS 1.26.70.3, suite `cartes`) : `BlockEntityVersion`, puis,
            // s'il porte un objet, l'objet (`WasPickedUp` 0), la chance de le lâcher et sa rotation en degrés.
            BlockEntityKind::ItemFrame => {
                c.insert("BlockEntityVersion".into(), NbtTag::Int(0));
                let item = self.items.first().filter(|it| !it.is_air());
                if let Some(mut tag) = item.and_then(|it| item_compound(it, 0)) {
                    tag.remove("Slot");
                    tag.insert("WasPickedUp".into(), NbtTag::Byte(0));
                    c.insert("Item".into(), NbtTag::Compound(tag));
                    c.insert("ItemDropChance".into(), NbtTag::Float(1.0));
                    let rotation = match self.extra_nbt.get("ItemRotation") {
                        Some(NbtTag::Float(r)) => *r,
                        _ => 0.0,
                    };
                    c.insert("ItemRotation".into(), NbtTag::Float(rotation));
                }
            }
            // Juke-box (BDS 1.26.70.3, suite `juke-box`) : sans `isMovable` ; avec un disque, `RecordItem`
            // (`WasPickedUp` 0), `TicksPlaying` et `FinishedRecording` 0 ; sans disque, `TicksPlaying` 0 et
            // `FinishedRecording` 1.
            // shortcut: `TicksPlaying` reste à 1 pendant la musique (BDS compte les ticks) et le morceau ne finit jamais ; à reprendre avec la durée des disques relevée sur BDS.
            BlockEntityKind::Jukebox => {
                c.insert("BlockEntityVersion".into(), NbtTag::Int(0));
                let item = self.items.first().filter(|it| !it.is_air());
                c.insert(
                    "FinishedRecording".into(),
                    NbtTag::Byte(item.is_none() as i8),
                );
                if let Some(mut tag) = item.and_then(|it| item_compound(it, 0)) {
                    tag.remove("Slot");
                    tag.insert("WasPickedUp".into(), NbtTag::Byte(0));
                    c.insert("RecordItem".into(), NbtTag::Compound(tag));
                }
                c.insert("TicksPlaying".into(), NbtTag::Long(item.is_some() as i64));
            }
            BlockEntityKind::ChiseledBookshelf => {
                c.insert(
                    "Items".into(),
                    crate::block::tiles::positional_items_nbt(self),
                );
            }
            // BDS : `Items` absent tant que les trois cases sont vides.
            BlockEntityKind::Shelf => {
                c.insert("BlockEntityVersion".into(), NbtTag::Int(0));
                if self.items.iter().any(|it| !it.is_air()) {
                    c.insert(
                        "Items".into(),
                        crate::block::tiles::positional_items_nbt(self),
                    );
                }
            }
            _ if self.kind.inventory_size().is_some() => {
                // Inventaire (coffres…). v1 : liste vide si pas d'items (butin = suite).
                let items: Vec<NbtTag> = self
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(_, it)| !it.is_air())
                    .filter_map(|(slot, it)| item_compound(it, slot as u8).map(NbtTag::Compound))
                    .collect();
                c.insert("Items".into(), NbtTag::List(items));
                if self.kind == BlockEntityKind::Hopper {
                    c.insert(
                        "TransferCooldown".into(),
                        NbtTag::Int(self.transfer_cooldown as i32),
                    );
                }
            }
            _ => {}
        }
        // Coffres et tonneaux : `Findable` à 0, comme BDS (`ChestBlockActor`), butin tiré ou non.
        if matches!(
            self.kind,
            BlockEntityKind::Chest | BlockEntityKind::TrappedChest | BlockEntityKind::Barrel
        ) {
            c.insert("Findable".into(), NbtTag::Byte(0));
        }
        if let Some(loot) = &self.loot {
            c.insert("LootTable".into(), NbtTag::String(loot.table.clone()));
            c.insert("LootTableSeed".into(), NbtTag::Int(loot.seed));
        }
        crate::station::write_nbt(self, &mut c);
        for (k, v) in &self.extra_nbt {
            c.entry(k.clone()).or_insert_with(|| v.clone());
        }
        c
    }

    /// Reconstruit un block entity depuis un compound NBT (chargement disque).
    pub fn from_compound(c: &NbtCompound) -> Option<Self> {
        let id = match c.get("id") {
            Some(NbtTag::String(s)) => s.as_str(),
            _ => return None,
        };
        let geti = |k: &str| match c.get(k) {
            Some(NbtTag::Int(v)) => *v,
            _ => 0,
        };
        let kind = kind_from_identifier(id)?;
        let mut be = BlockEntity::new(kind, [geti("x"), geti("y"), geti("z")]);
        if let Some(NbtTag::String(name)) = c.get("CustomName") {
            be.custom_name = Some(name.clone());
        }
        // PMMP `tile\Note::readSaveData` : hauteur gardée si elle est dans 1 à 24.
        if let Some(NbtTag::Byte(note)) = c.get("note") {
            if (1..=24).contains(note) {
                be.note = *note as u8;
            }
        }
        if let Some(NbtTag::Int(signal)) = c.get("OutputSignal") {
            be.output_signal = (*signal).clamp(0, 15) as u8;
        }
        if let Some(NbtTag::Int(cooldown)) = c.get("TransferCooldown") {
            be.transfer_cooldown = (*cooldown).clamp(0, 8) as u8;
        }
        if let Some(NbtTag::String(entity)) = c.get("EntityIdentifier") {
            be.spawn_entity = Some(entity.clone());
        }
        if let Some(NbtTag::String(table)) = c.get("LootTable") {
            be.loot = Some(PendingLoot {
                table: table.clone(),
                seed: geti("LootTableSeed"),
            });
        }
        if kind == BlockEntityKind::Lectern {
            be.page = geti("page").max(0) as u32;
            if let Some(NbtTag::Compound(book)) = c.get("book") {
                be.items = item_from_compound(book)
                    .map(|(_, b)| b)
                    .into_iter()
                    .collect();
            }
        }
        if let Some(NbtTag::List(exit)) = c.get("ExitPortal") {
            if let [NbtTag::Int(x), NbtTag::Int(y), NbtTag::Int(z)] = exit.as_slice() {
                be.exit_portal = Some([*x, *y, *z]);
                be.exit_check_pending = kind == BlockEntityKind::EndGateway;
            }
        }
        match kind {
            BlockEntityKind::PistonArm => {
                be.piston = Some(Box::new(crate::block::redstone::piston::read_arm(c)))
            }
            BlockEntityKind::MovingBlock => {
                be.moving = crate::block::redstone::piston::read_moving(c).map(Box::new)
            }
            _ => {}
        }
        crate::station::read_nbt(&mut be, c);
        if matches!(
            kind,
            BlockEntityKind::CommandBlock
                | BlockEntityKind::Banner
                | BlockEntityKind::Skull
                | BlockEntityKind::Bed
                | BlockEntityKind::FlowerPot
                | BlockEntityKind::TrialSpawner
                | BlockEntityKind::Vault
                | BlockEntityKind::BrushableBlock
                | BlockEntityKind::DecoratedPot
                | BlockEntityKind::Beehive
                | BlockEntityKind::Sign
                | BlockEntityKind::HangingSign
        ) {
            be.extra_nbt = c
                .iter()
                .filter(|(k, _)| {
                    !matches!(
                        k.as_str(),
                        "id" | "x"
                            | "y"
                            | "z"
                            | "isMovable"
                            | "CustomName"
                            | "item"
                            | "LootTable"
                            | "LootTableSeed"
                    )
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
        }
        if kind.is_sign() {
            crate::block::sign::complete(&mut be);
        }
        if let (BlockEntityKind::DecoratedPot, Some(NbtTag::Compound(ic))) = (kind, c.get("item")) {
            be.items = vec![item_from_compound(ic).map_or(ItemStack::AIR, |(_, it)| it)];
        }
        if let (BlockEntityKind::ItemFrame, Some(rotation @ NbtTag::Float(_))) =
            (kind, c.get("ItemRotation"))
        {
            be.extra_nbt.insert("ItemRotation".into(), rotation.clone());
        }
        if let (
            BlockEntityKind::ChiseledBookshelf | BlockEntityKind::Shelf,
            Some(NbtTag::List(books)),
        ) = (kind, c.get("Items"))
        {
            let slots = be.items.len();
            for (slot, tag) in books.iter().enumerate().take(slots) {
                if let NbtTag::Compound(ic) = tag {
                    be.items[slot] = item_from_compound(ic).map_or(ItemStack::AIR, |(_, it)| it);
                }
            }
            return Some(be);
        }
        if let (BlockEntityKind::Jukebox, Some(NbtTag::Compound(ic))) = (kind, c.get("RecordItem"))
        {
            be.items = item_from_compound(ic)
                .map(|(_, it)| vec![it])
                .unwrap_or_default();
        }
        if let (BlockEntityKind::ItemFrame, Some(NbtTag::Compound(ic))) = (kind, c.get("Item")) {
            be.items = item_from_compound(ic)
                .map(|(_, it)| vec![it])
                .unwrap_or_default();
        }
        // Inventaire (coffres…) : reconstruit les items depuis la liste `Items`.
        if let Some(NbtTag::List(items)) = c.get("Items") {
            for tag in items {
                if let NbtTag::Compound(ic) = tag {
                    if let Some((slot, item)) = item_from_compound(ic) {
                        if slot < be.items.len() {
                            be.items[slot] = item;
                        }
                    }
                }
            }
        }
        Some(be)
    }
}

/// Compound NBT d'un item d'inventaire (réf PMMP `Item::nbtSerialize`) : `Slot` (Byte),
/// `Name` (string vanilla), `Count` (Byte), `Damage` (Short). `None` si l'id réseau
/// n'a pas de nom connu.
pub fn item_compound(item: &ItemStack, slot: u8) -> Option<NbtCompound> {
    // A live bundle is written in its stored form, its content in its NBT (`bundle.rs`).
    let item = &crate::bundle::to_stored(item, crate::bundle::StoredWeight::Real);
    let name = crate::item_registry::item_name_by_id(item.id)?;
    let mut c = NbtCompound::new();
    c.insert("Slot".into(), NbtTag::Byte(slot as i8));
    c.insert("Name".into(), NbtTag::String(name.to_string()));
    c.insert("Count".into(), NbtTag::Byte(item.count as i8));
    c.insert("Damage".into(), NbtTag::Short(item.meta as i16));
    if let Some(tag) = crate::item_extra_data::nbt_of(item) {
        c.insert("tag".into(), NbtTag::Compound(tag));
    }
    Some(c)
}

/// Reconstruit un `ItemStack` depuis un compound item NBT (`Name`/`Count`/`Damage`).
/// Renvoie `(slot, item)`.
pub fn item_from_compound(c: &NbtCompound) -> Option<(usize, ItemStack)> {
    let name = match c.get("Name") {
        Some(NbtTag::String(s)) => s.as_str(),
        _ => return None,
    };
    let id = crate::item_registry::network_id(name)?;
    let slot = match c.get("Slot") {
        Some(NbtTag::Byte(b)) => *b as usize,
        _ => 0,
    };
    let count = match c.get("Count") {
        Some(NbtTag::Byte(b)) => *b as u16,
        _ => 1,
    };
    let meta = match c.get("Damage") {
        Some(NbtTag::Short(s)) => *s as u32,
        _ => 0,
    };
    let mut item = ItemStack::new(id, count, 0);
    item.meta = meta;
    if let Some(NbtTag::Compound(tag)) = c.get("tag") {
        item.extra_data = crate::item_extra_data::with_nbt(tag);
    }
    Some((slot, item))
}

/// Identifiant string vanilla -> `BlockEntityKind`.
fn kind_from_identifier(id: &str) -> Option<BlockEntityKind> {
    Some(match id {
        "Chest" => BlockEntityKind::Chest,
        "TrappedChest" => BlockEntityKind::TrappedChest,
        "MobSpawner" => BlockEntityKind::MobSpawner,
        "Furnace" => BlockEntityKind::Furnace,
        "BlastFurnace" => BlockEntityKind::BlastFurnace,
        "Smoker" => BlockEntityKind::Smoker,
        "BrewingStand" => BlockEntityKind::BrewingStand,
        "EnchantTable" => BlockEntityKind::EnchantingTable,
        "ShulkerBox" => BlockEntityKind::ShulkerBox,
        "Campfire" => BlockEntityKind::Campfire,
        "Beacon" => BlockEntityKind::Beacon,
        "Crafter" => BlockEntityKind::Crafter,
        "Sign" => BlockEntityKind::Sign,
        "HangingSign" => BlockEntityKind::HangingSign,
        "EnderChest" => BlockEntityKind::EnderChest,
        "Barrel" => BlockEntityKind::Barrel,
        "Music" => BlockEntityKind::NoteBlock,
        "Hopper" => BlockEntityKind::Hopper,
        "Dispenser" => BlockEntityKind::Dispenser,
        "Dropper" => BlockEntityKind::Dropper,
        "Comparator" => BlockEntityKind::Comparator,
        "DaylightDetector" => BlockEntityKind::DaylightSensor,
        "PistonArm" => BlockEntityKind::PistonArm,
        "MovingBlock" => BlockEntityKind::MovingBlock,
        "Lectern" => BlockEntityKind::Lectern,
        "CommandBlock" => BlockEntityKind::CommandBlock,
        "EndGateway" => BlockEntityKind::EndGateway,
        "ItemFrame" => BlockEntityKind::ItemFrame,
        "Bed" => BlockEntityKind::Bed,
        "FlowerPot" => BlockEntityKind::FlowerPot,
        "Banner" => BlockEntityKind::Banner,
        "Skull" => BlockEntityKind::Skull,
        "TrialSpawner" => BlockEntityKind::TrialSpawner,
        "Vault" => BlockEntityKind::Vault,
        "BrushableBlock" => BlockEntityKind::BrushableBlock,
        "DecoratedPot" => BlockEntityKind::DecoratedPot,
        "Beehive" => BlockEntityKind::Beehive,
        "ChiseledBookshelf" => BlockEntityKind::ChiseledBookshelf,
        "Shelf" => BlockEntityKind::Shelf,
        _ => return None,
    })
}

/// Sérialise une liste de block entities en NBT **réseau** concaténée (pour le payload
/// du LevelChunk : après le byte border-blocks, sans compteur — réf PMMP ChunkSerializer).
pub fn serialize_network(bes: &[BlockEntity]) -> Vec<u8> {
    let mut buf = Vec::new();
    for be in bes {
        mc_rs_nbt::write_nbt_network(&mut buf, &NbtRoot::new("", be.to_compound()));
    }
    buf
}

/// Sérialise une liste de block entities en NBT **little-endian** concaténée (clé
/// LevelDB '1' = prefix 49), une compound par block entity.
pub fn serialize_le(bes: &[BlockEntity]) -> Vec<u8> {
    let mut buf = Vec::new();
    for be in bes {
        mc_rs_nbt::write_nbt_le(&mut buf, &NbtRoot::new("", be.to_compound()));
    }
    buf
}

/// Parse une liste de block entities depuis le NBT little-endian concaténé (disque).
pub fn parse_le(data: &[u8]) -> Vec<BlockEntity> {
    let mut out = Vec::new();
    let mut buf: &[u8] = data;
    while !buf.is_empty() {
        match mc_rs_nbt::read_nbt_le(&mut buf) {
            Ok(root) => {
                if let Some(be) = BlockEntity::from_compound(&root.compound) {
                    out.push(be);
                }
            }
            Err(_) => break,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Coffre d'une structure jamais ouvert : table et graine dans le NBT, cases vides, comme BDS ; relu, il
    /// garde sa table, et le premier accès tire le contenu.
    #[test]
    fn pending_loot_is_saved_like_bds() {
        let mut be = BlockEntity::new(BlockEntityKind::Chest, [0, 64, 0]);
        be.loot = Some(PendingLoot {
            table: "loot_tables/chests/simple_dungeon.json".into(),
            seed: 2_126_110_050,
        });
        let c = be.to_compound();
        assert!(matches!(c.get("Items"), Some(NbtTag::List(l)) if l.is_empty()));
        assert!(matches!(
            c.get("LootTableSeed"),
            Some(NbtTag::Int(2_126_110_050))
        ));
        assert!(matches!(c.get("Findable"), Some(NbtTag::Byte(0))));
        let mut back = BlockEntity::from_compound(&c).unwrap();
        assert_eq!(back.loot, be.loot);
        back.unpack_loot();
        assert!(back.loot.is_none());
        assert!(back.items.iter().any(|i| !i.is_air()));
        assert!(!back.to_compound().contains_key("LootTable"));
    }

    #[test]
    fn chest_default_27_slots() {
        let be = BlockEntity::new(BlockEntityKind::Chest, [0, 64, 0]);
        assert_eq!(be.items.len(), 27);
    }

    #[test]
    fn furnace_has_3_slots() {
        let be = BlockEntity::new(BlockEntityKind::Furnace, [0, 64, 0]);
        assert_eq!(be.items.len(), 3);
    }

    #[test]
    fn sign_tile_matches_bds() {
        let be = crate::block::sign::new_tile(BlockEntityKind::Sign, [0, 64, 0], 7);
        assert_eq!(be.items.len(), 0);
        let c = be.to_compound();
        assert!(!c.contains_key("isMovable"));
        assert!(matches!(c.get("LockedForEditingBy"), Some(NbtTag::Long(7))));
        let loaded = BlockEntity::from_compound(&c).expect("tuile relue");
        assert!(matches!(
            loaded.extra_nbt.get("LockedForEditingBy"),
            Some(NbtTag::Long(-1))
        ));
        assert!(matches!(
            loaded.extra_nbt.get("FrontText"),
            Some(NbtTag::Compound(_))
        ));
    }

    #[test]
    fn identifier_matches_pmmp() {
        assert_eq!(BlockEntityKind::Chest.identifier(), "Chest");
        assert_eq!(BlockEntityKind::Furnace.identifier(), "Furnace");
        assert_eq!(BlockEntityKind::EnderChest.identifier(), "EnderChest");
    }

    #[test]
    fn le_roundtrip_chest_and_spawner() {
        let chest = BlockEntity::new(BlockEntityKind::Chest, [10, 64, -20]);
        let spawner = BlockEntity::new_spawner([11, 65, -20], "minecraft:blaze");
        let blob = serialize_le(&[chest, spawner]);
        let parsed = parse_le(&blob);
        assert_eq!(parsed.len(), 2, "2 block entities round-trip");
        assert_eq!(parsed[0].kind, BlockEntityKind::Chest);
        assert_eq!(parsed[0].position, [10, 64, -20]);
        assert_eq!(parsed[1].kind, BlockEntityKind::MobSpawner);
        assert_eq!(parsed[1].spawn_entity.as_deref(), Some("minecraft:blaze"));
    }

    #[test]
    fn network_serialization_non_empty() {
        let be = BlockEntity::new(BlockEntityKind::Chest, [0, 64, 0]);
        assert!(!serialize_network(&[be]).is_empty());
    }
}

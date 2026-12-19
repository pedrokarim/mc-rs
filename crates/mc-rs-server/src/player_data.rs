use crate::inventory::PlayerInventory;
use crate::item_registry;
use mc_rs_proto::packets::player::{ItemStack, ItemStackWrapper};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

use tracing::{info, warn};

/// Sous-dossier des joueurs dans le dossier d'un monde : chaque monde a ses propres positions, inventaires et
/// points de réapparition, comme BDS qui les range dans la base du monde.
const PLAYERS_DIR: &str = "players";

/// Ancien emplacement, commun à tous les mondes (à la racine du serveur), abandonné : un joueur reprenait dans un
/// monde neuf la position d'un autre monde, souvent dans la roche.
const LEGACY_PLAYERS_DIR: &str = "players";

/// Dossier des joueurs d'un monde.
pub fn players_dir(world_dir: &Path) -> PathBuf {
    world_dir.join(PLAYERS_DIR)
}

/// Signale l'ancien dossier commun s'il existe encore : il n'est plus lu, et le serveur ne devine pas à quel
/// monde il appartenait (le déplacer dans `worlds/<monde>/players/`).
pub fn warn_legacy_players_dir() {
    if Path::new(LEGACY_PLAYERS_DIR).is_dir() {
        warn!(
            "Dossier {LEGACY_PLAYERS_DIR}/ ignoré : les joueurs sont désormais enregistrés par monde, \
             dans worlds/<monde>/{PLAYERS_DIR}/. Le déplacer dans le monde auquel il appartient."
        );
    }
}

/// Version du format des IDs sauvegardés (items et blocs) :
/// - 0 (champ absent) : table d'items 1.26.0 + palette de blocs 1.26.20 ;
/// - 1 : table d'items et palette 1.26.40 (dragonfly v0.11.4) ;
/// - 2 : table d'items et palette 1.26.50 (dragonfly v0.11.5) ;
/// - 3 : table d'items et palette 1.26.60 (dragonfly v0.11.6) ;
/// - 4 : table d'items et palette 1.26.70 (relevées sur BDS 1.26.70.3 et CloudburstData).
pub const CURRENT_PLAYER_DATA_VERSION: u32 = 4;

/// Libellé de la palette de blocs (`PaletteMigration::label`) de chaque
/// version de sauvegarde antérieure.
fn legacy_palette_label(data_version: u32) -> Option<&'static str> {
    match data_version {
        0 => Some(crate::world::palette_migration::UNMARKED_WORLD_LABEL),
        1 => Some("1.26.40"),
        2 => Some("1.26.50"),
        3 => Some("1.26.60"),
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerSaveData {
    pub position: [f64; 3],
    pub rotation: [f32; 2], // yaw, pitch
    pub gamemode: i32,
    pub health: f32,
    pub hunger: f32,
    pub spawn_position: Option<[f64; 3]>,
    /// Dimension où le joueur s'est déconnecté (0=overworld, 1=nether, 2=end).
    #[serde(default)]
    pub dimension: i32,
    #[serde(default)]
    pub inventory: SavedPlayerInventory,
    /// Tags de `/tag`, triés.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Générique de fin déjà vu : BDS ne le montre qu'à la première sortie de l'End.
    #[serde(default)]
    pub seen_credits: bool,
    /// Voir [`CURRENT_PLAYER_DATA_VERSION`]. Absent des sauvegardes antérieures.
    #[serde(default)]
    pub data_version: u32,
    /// Ce que PMMP garde aussi dans la sauvegarde du joueur (`Human::saveNBT`, `Living::saveNBT`,
    /// `Entity::saveNBT`) : XP, saturation, épuisement, effets, feu et air. Absent des sauvegardes
    /// antérieures : le joueur garde alors les valeurs d'un nouveau joueur.
    #[serde(default)]
    pub survival: Option<SavedSurvivalState>,
    /// Identifiant unique d'entité du joueur (`UniqueID` de la sauvegarde de BDS, gardé d'une session à
    /// l'autre). Absent des sauvegardes antérieures : le joueur en reçoit un nouveau.
    #[serde(default)]
    pub unique_id: Option<i64>,
    /// Dimension du point de réapparition propre au joueur (0 dans les sauvegardes antérieures).
    #[serde(default)]
    pub spawn_dimension: i32,
    /// Ancre de réapparition qui porte ce point, s'il vient d'une ancre.
    #[serde(default)]
    pub spawn_anchor: Option<[i32; 3]>,
    /// Onglets et disposition de l'inventaire (`SetPlayerInventoryOptions`), absents des sauvegardes antérieures.
    #[serde(default)]
    pub inventory_options: Option<SavedInventoryOptions>,
    /// Options de chaque type de four (`SetPlayerFurnaceOptions`).
    #[serde(default)]
    pub furnace_options: Vec<SavedFurnaceOptions>,
    /// Recettes débloquées en jeu (`recipe_unlocks.rs`), absentes des sauvegardes antérieures.
    #[serde(default)]
    pub unlocked_recipes: Vec<String>,
}

/// Options de l'inventaire choisies par le joueur, champs de `SetPlayerInventoryOptions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedInventoryOptions {
    pub left_tab: i32,
    pub right_tab: i32,
    pub filtering: bool,
    pub inventory_layout: i32,
    pub crafting_layout: i32,
}

/// Options d'un type de four choisies par le joueur, champs de `SetPlayerFurnaceOptions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedFurnaceOptions {
    pub furnace_type: u8,
    pub left_tab: i32,
    pub filtering: bool,
    pub layout: i32,
}

/// XP, nourriture, effets, feu et air d'un joueur sauvegardé.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct SavedSurvivalState {
    /// `XpLevel` et `XpP` (progression dans le niveau, de 0 à 1).
    pub xp_level: f32,
    pub xp_progress: f32,
    /// `foodSaturationLevel` et `foodExhaustionLevel`.
    pub saturation: f32,
    pub exhaustion: f32,
    /// `ActiveEffects`.
    pub effects: Vec<SavedEffect>,
    /// `Fire` (ticks de feu restants) et `Air` (réserve d'air, en ticks).
    pub fire_ticks: i32,
    pub air_ticks: i32,
    /// BDS sauvegarde le compteur d'insomnie sous `TimeSinceRest`.
    #[serde(default)]
    pub time_since_rest: u32,
}

/// Un effet actif (`ActiveEffects` de PMMP : `Id`, `Duration`, `Amplifier`, `ShowParticles`, `Ambient`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SavedEffect {
    pub id: u8,
    /// Ticks restants, -1 pour un effet sans fin.
    pub duration_ticks: i32,
    pub amplifier: u8,
    pub visible: bool,
    pub ambient: bool,
}

impl Default for PlayerSaveData {
    fn default() -> Self {
        Self {
            position: [0.5, -58.379, 0.5],
            rotation: [0.0, 0.0],
            gamemode: 0,
            health: 20.0,
            hunger: 20.0,
            spawn_position: None,
            dimension: 0,
            inventory: SavedPlayerInventory::default(),
            tags: Vec::new(),
            seen_credits: false,
            data_version: CURRENT_PLAYER_DATA_VERSION,
            survival: None,
            unique_id: None,
            spawn_dimension: 0,
            spawn_anchor: None,
            inventory_options: None,
            furnace_options: Vec::new(),
            unlocked_recipes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SavedItemStackData {
    pub id: i32,
    pub count: u16,
    pub meta: u32,
    pub block_runtime_id: i32,
    #[serde(default)]
    pub extra_data: Vec<u8>,
}

impl From<&ItemStack> for SavedItemStackData {
    /// A live bundle is saved in its stored form, its content in its NBT (`bundle.rs`).
    fn from(item: &ItemStack) -> Self {
        let item = &crate::bundle::to_stored(item, crate::bundle::StoredWeight::Real);
        Self {
            id: item.id,
            count: item.count,
            meta: item.meta,
            block_runtime_id: item.block_runtime_id,
            extra_data: item.extra_data.clone(),
        }
    }
}

impl From<SavedItemStackData> for ItemStack {
    fn from(item: SavedItemStackData) -> Self {
        let id = item_registry::migrate_legacy_item_id(item.id);
        let block_runtime_id = if item.block_runtime_id != 0 {
            item.block_runtime_id
        } else {
            crate::inventory::item_to_block(id)
                .map(|runtime_id| runtime_id as i32)
                .unwrap_or(0)
        };

        Self {
            id,
            count: item.count,
            meta: item.meta,
            block_runtime_id,
            extra_data: item.extra_data,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SavedItemStackWrapperData {
    #[serde(default)]
    pub stack_id: i32,
    #[serde(default)]
    pub item: SavedItemStackData,
}

impl From<&ItemStackWrapper> for SavedItemStackWrapperData {
    fn from(slot: &ItemStackWrapper) -> Self {
        Self {
            stack_id: slot.stack_id,
            item: SavedItemStackData::from(&slot.item),
        }
    }
}

impl From<SavedItemStackWrapperData> for ItemStackWrapper {
    fn from(slot: SavedItemStackWrapperData) -> Self {
        Self {
            stack_id: slot.stack_id,
            item: slot.item.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedPlayerInventory {
    #[serde(default = "default_slots")]
    pub slots: Vec<SavedItemStackWrapperData>,
    #[serde(default = "default_armor")]
    pub armor: Vec<SavedItemStackWrapperData>,
    #[serde(default)]
    pub offhand: SavedItemStackWrapperData,
    #[serde(default)]
    pub held_slot: u8,
    /// Coffre de l'Ender (27 cases ; absent des sauvegardes antérieures).
    #[serde(default)]
    pub ender_chest: Vec<SavedItemStackWrapperData>,
    /// Graine des options de la table d'enchantement (PMMP `Human::$xpSeed`, tag `XpSeed`) ; 0 : à tirer.
    #[serde(default)]
    pub enchantment_seed: i32,
}

impl Default for SavedPlayerInventory {
    fn default() -> Self {
        Self {
            slots: default_slots(),
            armor: default_armor(),
            offhand: SavedItemStackWrapperData::default(),
            held_slot: 0,
            ender_chest: Vec::new(),
            enchantment_seed: 0,
        }
    }
}

fn default_slots() -> Vec<SavedItemStackWrapperData> {
    vec![SavedItemStackWrapperData::default(); 36]
}

fn default_armor() -> Vec<SavedItemStackWrapperData> {
    vec![SavedItemStackWrapperData::default(); 4]
}

impl SavedPlayerInventory {
    pub fn from_runtime(inventory: &PlayerInventory) -> Self {
        Self {
            slots: inventory
                .slots
                .iter()
                .map(SavedItemStackWrapperData::from)
                .collect(),
            armor: inventory
                .armor
                .iter()
                .map(SavedItemStackWrapperData::from)
                .collect(),
            offhand: SavedItemStackWrapperData::from(&inventory.offhand),
            held_slot: inventory.held_slot,
            ender_chest: inventory
                .ender_chest
                .iter()
                .map(|item| SavedItemStackWrapperData {
                    stack_id: 0,
                    item: SavedItemStackData::from(item),
                })
                .collect(),
            enchantment_seed: inventory.enchantment_seed,
        }
    }

    pub fn into_runtime(self) -> PlayerInventory {
        let mut inventory = PlayerInventory::from_parts(
            self.slots.into_iter().map(ItemStackWrapper::from).collect(),
            self.armor.into_iter().map(ItemStackWrapper::from).collect(),
            self.offhand.into(),
            self.held_slot,
        );
        for (slot, saved) in inventory.ender_chest.iter_mut().zip(self.ender_chest) {
            let item: ItemStack = saved.item.into();
            *slot = if item.id == 0 { ItemStack::AIR } else { item };
        }
        // A save without a seed gets one drawn, as PMMP `Human::initEntity` does without `XpSeed`.
        inventory.enchantment_seed = match self.enchantment_seed {
            0 => rand::random(),
            seed => seed,
        };
        inventory
    }
}

impl PlayerSaveData {
    #[allow(clippy::too_many_arguments)]
    pub fn from_runtime(
        position: [f32; 3],
        rotation: [f32; 2],
        gamemode: i32,
        health: f32,
        hunger: f32,
        spawn_position: Option<[f32; 3]>,
        dimension: i32,
        inventory: &PlayerInventory,
    ) -> Self {
        Self {
            position: [position[0] as f64, position[1] as f64, position[2] as f64],
            rotation,
            gamemode,
            health,
            hunger,
            spawn_position: spawn_position.map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]),
            dimension,
            inventory: SavedPlayerInventory::from_runtime(inventory),
            tags: Vec::new(),
            seen_credits: false,
            data_version: CURRENT_PLAYER_DATA_VERSION,
            survival: None,
            unique_id: None,
            spawn_dimension: 0,
            spawn_anchor: None,
            inventory_options: None,
            furnace_options: Vec::new(),
            unlocked_recipes: Vec::new(),
        }
    }

    /// Recettes débloquées en jeu.
    pub fn with_unlocked_recipes(mut self, recipes: Vec<String>) -> Self {
        self.unlocked_recipes = recipes;
        self
    }

    /// Options d'affichage de l'inventaire et des fours.
    pub fn with_screen_options(
        mut self,
        inventory: SavedInventoryOptions,
        furnaces: Vec<SavedFurnaceOptions>,
    ) -> Self {
        self.inventory_options = Some(inventory);
        self.furnace_options = furnaces;
        self
    }

    /// Ajoute l'XP, la nourriture, les effets, le feu et l'air.
    pub fn with_survival(mut self, survival: SavedSurvivalState) -> Self {
        self.survival = Some(survival);
        self
    }

    /// Ajoute les tags de `/tag` (triés, pour un fichier stable).
    pub fn with_tags<'a>(mut self, tags: impl IntoIterator<Item = &'a String>) -> Self {
        self.tags = tags.into_iter().cloned().collect();
        self.tags.sort();
        self
    }

    /// Dimension et ancre du point de réapparition propre au joueur.
    pub fn with_spawn_point(mut self, dimension: i32, anchor: Option<[i32; 3]>) -> Self {
        self.spawn_dimension = dimension;
        self.spawn_anchor = anchor;
        self
    }

    pub fn with_seen_credits(mut self, seen: bool) -> Self {
        self.seen_credits = seen;
        self
    }

    pub fn with_unique_id(mut self, unique: i64) -> Self {
        self.unique_id = Some(unique);
        self
    }

    /// Convertit les IDs d'une sauvegarde antérieure vers les tables courantes.
    fn migrate(&mut self) {
        if self.data_version >= CURRENT_PLAYER_DATA_VERSION {
            return;
        }
        let version = self.data_version;
        let palette = legacy_palette_label(version)
            .and_then(crate::world::palette_migration::migration_by_label);
        let inv = &mut self.inventory;
        for slot in inv
            .slots
            .iter_mut()
            .chain(inv.armor.iter_mut())
            .chain(std::iter::once(&mut inv.offhand))
            .chain(inv.ender_chest.iter_mut())
        {
            let item = &mut slot.item;
            (item.id, item.meta) = item_registry::migrate_saved_item(version, item.id, item.meta);
            item.block_runtime_id = match (item.block_runtime_id, palette) {
                (0, _) | (_, None) => 0,
                (rid, Some(m)) => m.remap(rid as u32) as i32,
            };
            if item.id == 0 {
                *slot = SavedItemStackWrapperData::default();
            }
        }
        self.data_version = CURRENT_PLAYER_DATA_VERSION;
    }
}

/// Key of a player's save, as BDS 1.26.70.3 keys its players: the XUID of an Xbox login, otherwise the
/// `SelfSignedId` the client sends in its client data, kept by the client from one connection to the next. BDS
/// records an offline player under `player_<SelfSignedId>`, and a reconnection with another `SelfSignedId` but
/// the same name and identity UUID is a new player there (`survie-sauvegarde/reconnexion`, bench player offline).
/// The key becomes a file name: a XUID other than digits, or a `SelfSignedId` that is not a UUID, gives no save.
pub fn save_key(authenticated: bool, xuid: Option<&str>, self_signed_id: &str) -> Option<String> {
    if authenticated {
        let xuid = xuid.filter(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit()))?;
        return Some(xuid.to_string());
    }
    uuid::Uuid::parse_str(self_signed_id)
        .ok()
        .map(|id| id.hyphenated().to_string())
}

/// Load player data from disk. Returns None if no save exists.
pub fn load_player(world_dir: &Path, xuid: &str) -> Option<PlayerSaveData> {
    let path = players_dir(world_dir).join(format!("{xuid}.json"));
    match fs::read_to_string(&path) {
        Ok(content) => match serde_json::from_str::<PlayerSaveData>(&content) {
            Ok(mut data) => {
                if data.data_version < CURRENT_PLAYER_DATA_VERSION {
                    info!(
                        "Migrating player data for XUID {} (v{} -> v{})",
                        xuid, data.data_version, CURRENT_PLAYER_DATA_VERSION
                    );
                    data.migrate();
                }
                info!("Loaded player data for XUID {}", xuid);
                Some(data)
            }
            Err(e) => {
                warn!("Failed to parse player data {}: {}", path.display(), e);
                None
            }
        },
        Err(_) => None,
    }
}

/// Save player data to disk.
pub fn save_player(world_dir: &Path, xuid: &str, data: &PlayerSaveData) -> std::io::Result<()> {
    let dir = players_dir(world_dir);
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{xuid}.json"));
    let json = serde_json::to_string_pretty(data)?;
    fs::write(&path, json)?;
    info!("Saved player data for XUID {}", xuid);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An Xbox login is saved under its XUID, an offline one under its `SelfSignedId`; anything that could leave
    /// the players folder gives no key.
    #[test]
    fn save_key_follows_the_login() {
        let id = "58c05a33-448c-4b03-8e03-ddee0173c970";
        assert_eq!(
            save_key(true, Some("2535428"), id).as_deref(),
            Some("2535428")
        );
        assert_eq!(save_key(false, Some("2535428"), id).as_deref(), Some(id));
        assert_eq!(
            save_key(false, None, &id.to_uppercase()).as_deref(),
            Some(id)
        );
        assert_eq!(save_key(true, Some("../x"), id), None);
        assert_eq!(save_key(true, None, id), None);
        assert_eq!(save_key(false, None, "../../level"), None);
        assert_eq!(save_key(false, None, ""), None);
    }

    /// Chaque monde a ses propres fiches : une fiche d'un monde n'est pas lue dans un autre.
    #[test]
    fn player_saves_are_per_world() {
        let root = std::env::temp_dir().join(format!("mc-rs-players-{}", std::process::id()));
        let (world_a, world_b) = (root.join("a"), root.join("b"));
        let save = PlayerSaveData::from_runtime(
            [20.5, 67.0, -35.5],
            [0.0, 0.0],
            1,
            20.0,
            20.0,
            Some([0.5, 65.0, 8.5]),
            0,
            &PlayerInventory::new(),
        );
        save_player(&world_a, "123", &save).unwrap();
        assert!(world_a.join("players").join("123.json").is_file());
        assert_eq!(
            load_player(&world_a, "123").unwrap().position,
            [20.5, 67.0, -35.5]
        );
        assert!(load_player(&world_b, "123").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn saved_inventory_round_trips_runtime_data() {
        let mut inventory = PlayerInventory::new();
        inventory.slots[0] = ItemStackWrapper::new(ItemStack::new(1, 32, 500), 11);
        inventory.armor[1] = ItemStackWrapper::new(ItemStack::new(307, 1, 0), 12);
        inventory.offhand = ItemStackWrapper::new(ItemStack::new(50, 5, 0), 13);
        inventory.held_slot = 2;

        let restored = SavedPlayerInventory::from_runtime(&inventory).into_runtime();

        assert_eq!(restored.slots[0].item.id, 1);
        assert_eq!(restored.slots[0].item.count, 32);
        assert_eq!(restored.slots[0].stack_id, 11);
        assert_eq!(restored.armor[1].item.id, 307);
        assert_eq!(restored.offhand.item.id, 50);
        assert_eq!(restored.held_slot, 2);
    }

    #[test]
    fn legacy_save_migrates_item_ids() {
        // Sauvegarde sans `data_version` : IDs de la table 1.26.0 (423 = compass).
        let json = r#"{"position":[0,0,0],"rotation":[0,0],"gamemode":0,"health":20,
            "hunger":20,"spawn_position":null,
            "inventory":{"slots":[{"stack_id":1,"item":{"id":423,"count":1,"meta":0,
            "block_runtime_id":0}}],"armor":[],"held_slot":0}}"#;
        let mut data: PlayerSaveData = serde_json::from_str(json).unwrap();
        assert_eq!(data.data_version, 0);
        data.migrate();
        assert_eq!(data.data_version, CURRENT_PLAYER_DATA_VERSION);
        assert_eq!(
            data.inventory.slots[0].item.id,
            item_registry::network_id("minecraft:compass").unwrap()
        );
    }

    #[test]
    fn v1_save_migrates_items_and_blocks_from_1_26_40() {
        use crate::item_migration_data::LEGACY_ITEM_TABLES;
        // Sauvegarde v1 : IDs de la table d'items et de la palette 1.26.40.
        let table = LEGACY_ITEM_TABLES
            .iter()
            .find(|t| t.data_version == 1)
            .unwrap();
        let &(apple, _) = table
            .ids
            .iter()
            .find(|&&(_, name)| name == "minecraft:apple")
            .unwrap();
        let palette = crate::world::palette_migration::migration_by_label("1.26.40").unwrap();
        let json = format!(
            r#"{{"position":[0,0,0],"rotation":[0,0],"gamemode":0,"health":20,
            "hunger":20,"spawn_position":null,"data_version":1,
            "inventory":{{"slots":[{{"stack_id":1,"item":{{"id":{apple},"count":3,"meta":0,
            "block_runtime_id":42}}}}],"armor":[],"held_slot":0}}}}"#
        );
        let mut data: PlayerSaveData = serde_json::from_str(&json).unwrap();
        data.migrate();
        assert_eq!(data.data_version, CURRENT_PLAYER_DATA_VERSION);
        let item = &data.inventory.slots[0].item;
        assert_eq!(
            item.id,
            item_registry::network_id("minecraft:apple").unwrap()
        );
        assert_eq!(item.count, 3);
        assert_eq!(item.block_runtime_id, palette.remap(42) as i32);
    }
}

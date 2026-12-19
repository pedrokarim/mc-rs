use crate::io::reader::ProtoReadError;
use crate::io::{ProtoReader, ProtoWriter};

// ── StartGame (S→C, 0x0B) ──
// Protocole 2169 : ordre des champs du schéma Mojang `StartGamePacketPayload.json`
// + `LevelSettings.json`, identique à gophertunnel `packet/start_game.go` et
// CloudburstProtocol `StartGameSerializer_v2168`.

pub struct StartGame {
    // ── Top-level fields ──
    pub actor_unique_id: i64,
    pub actor_runtime_id: u64,
    pub player_gamemode: i32,
    pub player_position: [f32; 3],
    pub pitch: f32,
    pub yaw: f32,

    // ── LevelSettings (inlined) ──
    pub seed: u64,
    pub spawn_biome_type: u16,
    pub custom_biome_name: String,
    pub dimension: i32,
    pub generator: i32,
    pub world_gamemode: i32,
    pub hardcore: bool,
    pub difficulty: i32,
    pub spawn_position: [i32; 3],
    pub achievements_disabled: bool,
    pub editor_world_type: i32,
    pub created_in_editor: bool,
    pub exported_from_editor: bool,
    /// Migrations d'éditeur appliquées au monde (2225). 0 = `Legacy`.
    pub editor_level_migration_version: i8,
    pub day_cycle_lock_time: i32,
    /// VarUInt32 depuis 2168 (Education Edition Offer).
    pub edu_offer: u32,
    pub edu_features: bool,
    pub edu_product_uuid: String,
    pub rain_level: f32,
    pub lightning_level: f32,
    pub confirmed_platform_locked: bool,
    pub multiplayer_game: bool,
    pub lan_broadcast: bool,
    pub xbox_live_broadcast_mode: i32,
    pub platform_broadcast_mode: i32,
    pub commands_enabled: bool,
    pub texture_packs_required: bool,
    pub game_rules: Vec<GameRule>,
    pub experiments: Vec<(String, bool)>,
    pub experiments_previously_toggled: bool,
    pub bonus_chest: bool,
    pub start_with_map: bool,
    /// Un octet brut depuis 2168 (1 = MEMBER).
    pub default_player_permission: u8,
    pub server_chunk_tick_radius: i32,
    pub has_locked_behavior_pack: bool,
    pub has_locked_resource_pack: bool,
    pub is_from_locked_world_template: bool,
    pub msa_gamertags_only: bool,
    pub is_from_world_template: bool,
    pub is_world_template_option_locked: bool,
    pub only_spawn_v1_villagers: bool,
    pub disable_persona: bool,
    pub disable_custom_skins: bool,
    pub mute_emote_announcements: bool,
    pub vanilla_version: String,
    pub limited_world_width: i32,
    pub limited_world_length: i32,
    pub is_new_nether: bool,
    pub edu_shared_uri_button: String,
    pub edu_shared_uri_link: String,
    pub experimental_gameplay_override: Option<bool>,
    pub chat_restriction_level: u8,
    pub disable_player_interactions: bool,
    /// Protocol 997 (bedrock 1.26.30) : politique de connexion éditeur serveur.
    pub server_editor_connection_policy: i32,
    /// Protocol 997 (bedrock 1.26.30) : drops de blocs anonymes en monde éditeur hybride.
    pub allow_anonymous_block_drops_in_editor_worlds: bool,
    // ── End LevelSettings ──
    pub level_id: String,
    pub world_name: String,
    pub premium_world_template_id: String,
    pub is_trial: bool,

    // ── PlayerMovementSettings ──
    pub rewind_history_size: i32,
    pub server_authoritative_block_breaking: bool,

    pub current_tick: u64,
    pub enchantment_seed: i32,

    // Block palette (empty when using hashes)
    // We write count=0
    pub multiplayer_correlation_id: String,
    pub enable_new_inventory_system: bool,
    pub server_software_version: String,

    /// Liste `Block Properties` encodée (VarUInt32 + nom et définition NBT
    /// réseau par bloc ; schéma Mojang `ServerBlockProperty.json`). Le
    /// serveur y place les blocs vanilla data-driven (1.26.50+).
    pub block_properties: Vec<u8>,

    // playerActorProperties: empty NBT CompoundTag
    pub player_actor_properties_nbt: Vec<u8>,

    pub block_palette_checksum: u64,

    // worldTemplateId: UUID (2x i64_le)
    pub world_template_id: [u8; 16],

    pub enable_client_side_chunk_generation: bool,
    pub block_network_ids_are_hashes: bool,

    // NetworkPermissions
    pub disable_client_sounds: bool,

    // ServerJoinInformation: Optional (we write false = not present)

    // ServerTelemetryData
    pub server_id: String,
    pub scenario_id: String,
    pub world_id: String,
    pub owner_id: String,
}

impl StartGame {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(2048);

        // ── Top-level ──
        w.write_var_i64(self.actor_unique_id);
        w.write_var_u64(self.actor_runtime_id);
        w.write_var_i32(self.player_gamemode);

        w.write_f32_le(self.player_position[0]);
        w.write_f32_le(self.player_position[1]);
        w.write_f32_le(self.player_position[2]);

        w.write_f32_le(self.pitch);
        w.write_f32_le(self.yaw);

        // ── LevelSettings ──
        w.write_u64_le(self.seed);

        // SpawnSettings
        w.write_u16_le(self.spawn_biome_type);
        w.write_string(&self.custom_biome_name);
        w.write_var_i32(self.dimension);

        w.write_var_i32(self.generator);
        w.write_var_i32(self.world_gamemode);
        w.write_bool(self.hardcore);
        w.write_var_i32(self.difficulty);

        // BlockPosition spawn — gophertunnel 944 `BlockPos`: Varint32 signed
        // sur les 3 axes (writer.go:99). L'ancien VarU32 sur Y désalignait
        // tous les champs suivants dans StartGame (400+ fields).
        w.write_var_i32(self.spawn_position[0]);
        w.write_var_i32(self.spawn_position[1]);
        w.write_var_i32(self.spawn_position[2]);

        w.write_bool(self.achievements_disabled);
        w.write_var_i32(self.editor_world_type);
        w.write_bool(self.created_in_editor);
        w.write_bool(self.exported_from_editor);
        // Protocole 2225 : `Editor Level Migration Version` (int8, énumération
        // `EditorLevelMigrationVersion` : 0 Legacy, 1 EditorAchievements).
        // « Compression » est sans effet sur un champ 8 bits : un octet brut,
        // comme gophertunnel (`Int8`) et CloudburstProtocol
        // (`StartGameSerializer_v2225`, `writeByte`).
        w.write_u8(self.editor_level_migration_version as u8);
        w.write_var_i32(self.day_cycle_lock_time);
        w.write_var_u32(self.edu_offer);
        w.write_bool(self.edu_features);
        w.write_string(&self.edu_product_uuid);
        w.write_f32_le(self.rain_level);
        w.write_f32_le(self.lightning_level);
        w.write_bool(self.confirmed_platform_locked);
        w.write_bool(self.multiplayer_game);
        w.write_bool(self.lan_broadcast);
        w.write_var_i32(self.xbox_live_broadcast_mode);
        w.write_var_i32(self.platform_broadcast_mode);
        w.write_bool(self.commands_enabled);
        w.write_bool(self.texture_packs_required);

        // Game rules
        w.write_var_u32(self.game_rules.len() as u32);
        for rule in &self.game_rules {
            rule.encode(&mut w);
        }

        // Experiments
        w.write_u32_le(self.experiments.len() as u32);
        for (name, enabled) in &self.experiments {
            w.write_string(name);
            w.write_bool(*enabled);
        }
        w.write_bool(self.experiments_previously_toggled);

        w.write_bool(self.bonus_chest);
        w.write_bool(self.start_with_map);
        w.write_u8(self.default_player_permission);
        w.write_i32_le(self.server_chunk_tick_radius);
        w.write_bool(self.has_locked_behavior_pack);
        w.write_bool(self.has_locked_resource_pack);
        w.write_bool(self.is_from_locked_world_template);
        w.write_bool(self.msa_gamertags_only);
        w.write_bool(self.is_from_world_template);
        w.write_bool(self.is_world_template_option_locked);
        w.write_bool(self.only_spawn_v1_villagers);
        w.write_bool(self.disable_persona);
        w.write_bool(self.disable_custom_skins);
        w.write_bool(self.mute_emote_announcements);
        w.write_string(&self.vanilla_version);
        w.write_i32_le(self.limited_world_width);
        w.write_i32_le(self.limited_world_length);
        w.write_bool(self.is_new_nether);

        // EducationUriResource
        w.write_string(&self.edu_shared_uri_button);
        w.write_string(&self.edu_shared_uri_link);

        // experimentalGameplayOverride: Optional<bool>
        match self.experimental_gameplay_override {
            Some(v) => {
                w.write_bool(true);
                w.write_bool(v);
            }
            None => {
                w.write_bool(false);
            }
        }

        w.write_u8(self.chat_restriction_level);
        w.write_bool(self.disable_player_interactions);
        // Protocol 997 (bedrock 1.26.30) : 2 champs ajoutés en fin de LevelSettings.
        w.write_var_i32(self.server_editor_connection_policy);
        w.write_bool(self.allow_anonymous_block_drops_in_editor_worlds);
        // ── End LevelSettings ──

        w.write_string(&self.level_id);
        w.write_string(&self.world_name);
        w.write_string(&self.premium_world_template_id);
        w.write_bool(self.is_trial);

        // PlayerMovementSettings
        w.write_var_i32(self.rewind_history_size);
        w.write_bool(self.server_authoritative_block_breaking);

        w.write_u64_le(self.current_tick);
        w.write_var_i32(self.enchantment_seed);

        // Block Properties : blocs définis par composants (personnalisés et,
        // depuis 1.26.50, vanilla data-driven).
        w.write_raw(&self.block_properties);

        w.write_string(&self.multiplayer_correlation_id);
        w.write_bool(self.enable_new_inventory_system);
        w.write_string(&self.server_software_version);

        // playerActorProperties NBT
        w.write_raw(&self.player_actor_properties_nbt);

        w.write_u64_le(self.block_palette_checksum);

        w.write_uuid(&self.world_template_id);

        w.write_bool(self.enable_client_side_chunk_generation);
        w.write_bool(self.block_network_ids_are_hashes);

        // NetworkPermissions
        w.write_bool(self.disable_client_sounds);

        // (isLoggingChat, ajouté en 995, a été retiré en 2168.)

        // ServerJoinInformation as BDS 1.26.70.3 sends it: present, its four optional parts absent.
        w.write_raw(&[1, 0, 0, 0, 0]);

        // ServerTelemetryData
        w.write_string(&self.server_id);
        w.write_string(&self.scenario_id);
        w.write_string(&self.world_id);
        w.write_string(&self.owner_id);

        w.into_bytes()
    }

    pub fn default_with_id(entity_id: i64, spawn_pos: [f32; 3]) -> Self {
        Self {
            actor_unique_id: entity_id,
            actor_runtime_id: entity_id as u64,
            player_gamemode: 0, // survival
            player_position: spawn_pos,
            pitch: 0.0,
            yaw: 0.0,
            seed: 0,
            spawn_biome_type: 0, // default
            // BDS 1.26.52.3 et 1.26.66.1, deux mondes de graines différentes : « minecraft:plains »
            // avec le type par défaut (PMMP laisse vide).
            custom_biome_name: "minecraft:plains".to_string(),
            dimension: 0,      // overworld
            generator: 2,      // flat
            world_gamemode: 0, // survival
            hardcore: false,
            difficulty: 1, // easy
            spawn_position: [0, -59, 0],
            achievements_disabled: true,
            editor_world_type: 0,
            created_in_editor: false,
            exported_from_editor: false,
            editor_level_migration_version: 0,
            day_cycle_lock_time: 0,
            edu_offer: 0,
            edu_features: false,
            edu_product_uuid: String::new(),
            rain_level: 0.0,
            lightning_level: 0.0,
            confirmed_platform_locked: false,
            multiplayer_game: true,
            lan_broadcast: true,
            // Diffusion Xbox et plateforme : 0 chez BDS 1.26.70.3 (harnais `connexion/startgame`), 4 chez PMMP.
            xbox_live_broadcast_mode: 0,
            platform_broadcast_mode: 0,
            commands_enabled: true,
            texture_packs_required: false,
            game_rules: Vec::new(),
            experiments: Vec::new(),
            experiments_previously_toggled: false,
            bonus_chest: false,
            start_with_map: false,
            default_player_permission: 1, // member
            server_chunk_tick_radius: 4,
            has_locked_behavior_pack: false,
            has_locked_resource_pack: false,
            is_from_locked_world_template: false,
            // Vrai chez BDS 1.26.52.3 et 1.26.66.1, même en `online-mode=false`.
            msa_gamertags_only: true,
            is_from_world_template: false,
            is_world_template_option_locked: false,
            only_spawn_v1_villagers: false,
            disable_persona: false,
            disable_custom_skins: false,
            mute_emote_announcements: false,
            // `*` : comportements de la dernière version, comme BDS 1.26.52.3.
            vanilla_version: crate::BASE_GAME_VERSION.to_string(),
            // Largeur et profondeur du monde limité (anciens mondes) et type de Nether : 16, 16 et
            // faux chez BDS 1.26.52.3 et 1.26.66.1 (PMMP : 0, 0 et vrai).
            limited_world_width: 16,
            limited_world_length: 16,
            is_new_nether: false,
            edu_shared_uri_button: String::new(),
            edu_shared_uri_link: String::new(),
            experimental_gameplay_override: None,
            chat_restriction_level: 0,
            disable_player_interactions: false,
            server_editor_connection_policy: 0,
            allow_anonymous_block_drops_in_editor_worlds: false,
            level_id: "mcrs".to_string(),
            world_name: "MC-RS World".to_string(),
            premium_world_template_id: "00000000-0000-0000-0000-000000000000".to_string(), // BDS 1.26.70.3
            is_trial: false,
            // Historique de mouvements gardé par le client pour les
            // corrections serveur : 40 ticks chez BDS 1.26.52.3.
            rewind_history_size: 40,
            server_authoritative_block_breaking: true,
            current_tick: 0,
            enchantment_seed: 0,
            multiplayer_correlation_id: String::new(),
            // We currently run Bedrock in the legacy/disabled ItemStackNetManager mode.
            // The client expects ContainerOpen + legacy InventoryContent/Slot semantics in this mode.
            // Inventaire tenu par le serveur (`ServerAuthoritativeInventory`), comme BDS 1.26.70.3 et PMMP.
            enable_new_inventory_system: true,
            server_software_version: crate::MINECRAFT_VERSION.to_string(),
            // Empty NBT compound tag (network LE format):
            // tag_type=10 (compound), name_length=0 (VarUInt=0x00), end_tag=0x00
            block_properties: vec![0x00],
            player_actor_properties_nbt: vec![0x0A, 0x00, 0x00],
            block_palette_checksum: 0,
            world_template_id: [0u8; 16],
            enable_client_side_chunk_generation: false,
            block_network_ids_are_hashes: false,
            disable_client_sounds: true,
            server_id: String::new(),
            scenario_id: String::new(),
            world_id: String::new(),
            owner_id: String::new(),
        }
    }
}

// ── Game Rule ──

pub enum GameRule {
    Bool(String, bool, bool),
    Int(String, bool, i32),
    Float(String, bool, f32),
}

impl GameRule {
    /// Encodage unique depuis 2168 (StartGame et GameRulesChanged) : nom,
    /// modifiable, index de variante (1 bool, 2 entier, 3 flottant), valeur ;
    /// l'entier est un `u32` LE fixe. Réf : schéma `GameRule.json`,
    /// gophertunnel `writer.go` `GameRule` (l'ancien `GameRuleLegacy` à
    /// VarUInt32 de StartGame a disparu).
    pub fn encode(&self, w: &mut ProtoWriter) {
        match self {
            Self::Bool(name, editable, value) => {
                w.write_string(name);
                w.write_bool(*editable);
                w.write_var_u32(1);
                w.write_bool(*value);
            }
            Self::Int(name, editable, value) => {
                w.write_string(name);
                w.write_bool(*editable);
                w.write_var_u32(2);
                w.write_u32_le(*value as u32);
            }
            Self::Float(name, editable, value) => {
                w.write_string(name);
                w.write_bool(*editable);
                w.write_var_u32(3);
                w.write_f32_le(*value);
            }
        }
    }
}

// ── GameRulesChanged (S→C, 0x48) ──

pub struct GameRulesChanged {
    pub rules: Vec<GameRule>,
}

impl GameRulesChanged {
    pub fn encode(&self) -> Vec<u8> {
        use crate::io::ProtoWriter;
        let mut w = ProtoWriter::with_capacity(64);
        w.write_var_u32(self.rules.len() as u32);
        for rule in &self.rules {
            rule.encode(&mut w);
        }
        w.into_bytes()
    }
}

// ── PlaySound (S→C, 0x56) ──
//
// PMMP `PlaySoundPacket.php` : position est encodée en BlockPosition (3 VarInt
// signés), où chaque coord = (coord_block * 8) pour donner une précision 1/8
// de bloc. Le serveur multiplie *8 au write, le client divise /8 au read.

pub struct PlaySound {
    pub sound_name: String,
    pub position: [f32; 3],
    pub volume: f32,
    pub pitch: f32,
    /// Nombre de répétitions (0 : une fois).
    pub loop_count: i32,
    /// Entendu sans limite de distance (musique du juke-box chez BDS 1.26.70.3).
    pub bypass_listener_range_check: bool,
    /// Poignée du son, reprise par `RecordStarted` et `ClientboundUpdateSoundData`.
    pub handle: Option<u64>,
    /// Position de départ de la lecture, en secondes.
    pub playback_position_seconds: Option<f32>,
}

impl PlaySound {
    /// Son simple : une lecture, à portée d'écoute, sans poignée.
    pub fn simple(sound_name: String, position: [f32; 3], volume: f32, pitch: f32) -> Self {
        Self {
            sound_name,
            position,
            volume,
            pitch,
            loop_count: 0,
            bypass_listener_range_check: false,
            handle: None,
            playback_position_seconds: None,
        }
    }
}

impl PlaySound {
    pub fn encode(&self) -> Vec<u8> {
        use crate::io::ProtoWriter;
        let mut w = ProtoWriter::with_capacity(64);
        w.write_string(&self.sound_name);
        w.write_var_i32((self.position[0] * 8.0) as i32);
        w.write_var_i32((self.position[1] * 8.0) as i32);
        w.write_var_i32((self.position[2] * 8.0) as i32);
        w.write_f32_le(self.volume);
        w.write_f32_le(self.pitch);
        // Protocole 2168 : nombre de boucles (VarInt32, 0 = jouer une fois ;
        // gophertunnel `play_sound.go`, schéma `PlaySoundPacketPayload.json`).
        // Protocole 2193 : contournement de la portée d'écoute (faux), puis
        // handle de son serveur (975) et position de lecture en secondes,
        // optionnels absents (CloudburstProtocol `PlaySoundSerializer_v2193`).
        // Protocole 2259 : délai avant la lecture (f32) et options d'attache à une
        // entité, optionnels absents (CloudburstProtocol `PlaySoundSerializer_v2259`).
        w.write_var_i32(self.loop_count);
        w.write_bool(self.bypass_listener_range_check);
        w.write_bool(self.handle.is_some());
        if let Some(handle) = self.handle {
            w.write_u64_le(handle);
        }
        w.write_bool(self.playback_position_seconds.is_some());
        if let Some(seconds) = self.playback_position_seconds {
            w.write_f32_le(seconds);
        }
        // Délai avant la lecture et attache à une entité : absents.
        w.write_bool(false);
        w.write_bool(false);
        w.into_bytes()
    }
}

/// RecordStarted (S→C, 352) : position du juke-box (`BlockPos`, trois VarInt signés) puis poignée du son (u64 LE).
/// Schéma Mojang `RecordStartedPacketPayload.json`, gophertunnel `packet/record_started.go`, CloudburstProtocol
/// `RecordStartedSerializer_v2193`.
pub struct RecordStarted {
    pub position: [i32; 3],
    pub handle: u64,
}

impl RecordStarted {
    pub fn encode(&self) -> Vec<u8> {
        use crate::io::ProtoWriter;
        let mut w = ProtoWriter::with_capacity(24);
        for v in self.position {
            w.write_var_i32(v);
        }
        w.write_u64_le(self.handle);
        w.into_bytes()
    }
}

/// ClientboundUpdateSoundData (S→C, 348) réduit à l'arrêt d'un son : poignée (u64 LE), indice de la variante
/// (VarUInt32), type (u8), sans charge pour `Stop` (0). Schéma Mojang `ClientboundUpdateSoundDataPacketPayload.json`
/// et `Stop.json`, gophertunnel `protocol/sound.go`, CloudburstProtocol `ClientboundUpdateSoundDataSerializer_v2225`.
pub fn stop_sound_handle(handle: u64) -> Vec<u8> {
    use crate::io::ProtoWriter;
    const STOP: u8 = 0;
    let mut w = ProtoWriter::with_capacity(12);
    w.write_u64_le(handle);
    w.write_var_u32(STOP as u32);
    w.write_u8(STOP);
    w.into_bytes()
}

// ── TrimData (S→C, 0x12E) ──

/// Motif de garniture d'armure : gabarit de forge et identifiant du motif.
pub struct TrimPattern {
    pub item: String,
    pub pattern: String,
}

/// Matériau de garniture : identifiant, code couleur de texte (`§h`…), item.
pub struct TrimMaterial {
    pub material: String,
    pub colour: String,
    pub item: String,
}

/// Garnitures d'armure connues du serveur, envoyées au pré-spawn.
///
/// Format (schéma Mojang `TrimDataPacketPayload.json`, gophertunnel
/// `packet/trim_data.go`) : VarUInt32 + motifs (item, identifiant), puis
/// VarUInt32 + matériaux (identifiant, couleur, item), chaînes VarUInt32.
pub struct TrimData {
    pub patterns: Vec<TrimPattern>,
    pub materials: Vec<TrimMaterial>,
}

impl TrimData {
    pub fn encode(&self) -> Vec<u8> {
        use crate::io::ProtoWriter;
        let mut w = ProtoWriter::with_capacity(1024);
        w.write_var_u32(self.patterns.len() as u32);
        for p in &self.patterns {
            w.write_string(&p.item);
            w.write_string(&p.pattern);
        }
        w.write_var_u32(self.materials.len() as u32);
        for m in &self.materials {
            w.write_string(&m.material);
            w.write_string(&m.colour);
            w.write_string(&m.item);
        }
        w.into_bytes()
    }
}

// ── StopSound (S→C, 0x57) ──

pub struct StopSound {
    pub sound_name: String,
    pub stop_all: bool,
    pub stop_legacy_music: bool,
}

impl StopSound {
    pub fn encode(&self) -> Vec<u8> {
        use crate::io::ProtoWriter;
        let mut w = ProtoWriter::with_capacity(32);
        w.write_string(&self.sound_name);
        w.write_bool(self.stop_all);
        w.write_bool(self.stop_legacy_music);
        w.into_bytes()
    }
}

// ── AvailableActorIdentifiers (S→C, 0x77) ──

pub struct AvailableActorIdentifiers {
    pub nbt_data: Vec<u8>,
}

impl AvailableActorIdentifiers {
    pub fn encode(&self) -> Vec<u8> {
        self.nbt_data.clone()
    }
}

// ── UpdateBlock (S→C, 0x15) ──

pub struct UpdateBlock {
    pub position: [i32; 3], // BlockPos gophertunnel 944 : VarInt32 signé X/Y/Z
    pub runtime_id: u32,    // VarUInt32
    pub flags: u32,         // VarUInt32 (FLAG_NETWORK=2 | FLAG_NEIGHBORS=1 = 3)
    pub layer: u32,         // VarUInt32 (0 = main)
}

impl UpdateBlock {
    pub fn encode(&self) -> Vec<u8> {
        use crate::io::ProtoWriter;
        let mut w = ProtoWriter::with_capacity(20);
        w.write_var_i32(self.position[0]);
        w.write_var_i32(self.position[1]);
        w.write_var_i32(self.position[2]);
        w.write_var_u32(self.runtime_id);
        w.write_var_u32(self.flags);
        w.write_var_u32(self.layer);
        w.into_bytes()
    }
}

// ── UpdateBlockSynced (S→C, 0x6E) ──

/// Bloc changé avec la transition bloc ↔ entité qui l'accompagne (Mojang `UpdateBlockSyncedPacket`, gophertunnel
/// `update_block_synced.go`) : BDS 1.26.70.3 l'envoie quand un bloc devient une entité qui tombe (échafaudage, banc
/// de parité, suite `echafaudage`).
pub struct UpdateBlockSynced {
    pub position: [i32; 3],
    pub runtime_id: u32,
    pub flags: u32,
    pub layer: u32,
    /// Entité qui tombe, d'où vient ou où va le bloc.
    pub entity_unique_id: u64,
    /// `BLOCK_TO_ENTITY` ou `ENTITY_TO_BLOCK`.
    pub transition: u64,
}

impl UpdateBlockSynced {
    /// Le bloc devient une entité qui tombe.
    pub const BLOCK_TO_ENTITY: u64 = 1;
    /// L'entité qui tombe redevient un bloc.
    pub const ENTITY_TO_BLOCK: u64 = 2;

    pub fn encode(&self) -> Vec<u8> {
        use crate::io::ProtoWriter;
        let mut w = ProtoWriter::with_capacity(32);
        w.write_var_i32(self.position[0]);
        w.write_var_i32(self.position[1]);
        w.write_var_i32(self.position[2]);
        w.write_var_u32(self.runtime_id);
        w.write_var_u32(self.flags);
        w.write_var_u32(self.layer);
        w.write_var_u64(self.entity_unique_id);
        w.write_var_u64(self.transition);
        w.into_bytes()
    }
}

// ── UpdateSubChunkBlocks (S→C, 172) ──

/// Un bloc changé dans un sous-chunk (Mojang `UpdateSubChunkNetworkBlockInfo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubChunkBlockChange {
    pub position: [i32; 3],
    pub runtime_id: u32,
    pub flags: u32,
    /// Entité de la transition bloc ↔ entité (bloc qui tombe), sinon `NO_SYNCED_ENTITY` comme BDS 1.26.66.1.
    pub synced_entity_unique_id: u64,
    pub synced_type: u32,
}

/// `synced_entity_unique_id` d'un changement sans entité : -1 (tous les bits à 1) chez BDS 1.26.66.1, banc de
/// parité, suite `survie-liquides`.
pub const NO_SYNCED_ENTITY: u64 = u64::MAX;

/// Blocs changés d'un même sous-chunk, en un paquet (Mojang `UpdateSubChunkBlocksPacket`, gophertunnel
/// `update_sub_chunk_blocks.go`) : origine du sous-chunk en coordonnées de bloc, puis les changements de
/// la couche principale et ceux de la seconde couche (eau des blocs immergés). BDS l'envoie pour
/// `/fill` et `/clone`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateSubChunkBlocks {
    pub sub_chunk_origin: [i32; 3],
    pub standard: Vec<SubChunkBlockChange>,
    pub extra: Vec<SubChunkBlockChange>,
}

impl UpdateSubChunkBlocks {
    pub fn encode(&self) -> Vec<u8> {
        use crate::io::ProtoWriter;
        let mut w = ProtoWriter::with_capacity(16 + self.standard.len() * 12);
        for v in self.sub_chunk_origin {
            w.write_var_i32(v);
        }
        for list in [&self.standard, &self.extra] {
            w.write_var_u32(list.len() as u32);
            for change in list {
                for v in change.position {
                    w.write_var_i32(v);
                }
                w.write_var_u32(change.runtime_id);
                w.write_var_u32(change.flags);
                w.write_var_u64(change.synced_entity_unique_id);
                w.write_var_u32(change.synced_type);
            }
        }
        w.into_bytes()
    }
}

// ── CraftingData (S→C, 0x34) — empty ──

pub struct CraftingData;

impl CraftingData {
    /// Nombre de vecteurs précédant `clearRecipes` en 2169 : 8 vecteurs de
    /// recettes typés (shaped, shapeless, multi, user-data shapeless,
    /// shapeless chemistry, shaped chemistry, smithing transform, smithing
    /// trim), puis potions, conteneurs de potion et material reducers
    /// (gophertunnel `packet/crafting_data.go` Marshal, Cloudburst
    /// `CraftingDataSerializer_v2168::serialize`).
    pub const VECTOR_COUNT: usize = 11;

    /// Paquet sans aucune recette : 11 compteurs `VarUInt32` à 0 puis
    /// `clearRecipes = true`.
    pub fn encode_empty() -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16);
        for _ in 0..Self::VECTOR_COUNT {
            w.write_var_u32(0);
        }
        w.write_bool(true); // clearRecipes
        w.into_bytes()
    }
}

// ── NetworkItemInstanceDescriptor (CraftingData, CreativeContent) ──

/// Écrit un item au format `NetworkItemInstanceDescriptor` 2169
/// (JSON Mojang `NetworkItemInstanceDescriptorData.json`, gophertunnel
/// `writer.go` `Item`, Cloudburst `BedrockCodecHelper_v2168::writeItemInstance`) :
/// ```text
/// id               VarInt32 (zigzag)
/// count            u16 LE
/// aux (meta)       VarUInt32
/// blockRuntimeId   VarInt32 (zigzag, contrairement au NetworkItemStackDescriptor)
/// userData         VarUInt32 longueur + octets
/// ```
/// Plus de court-circuit sur l'air depuis 2168 : l'air s'écrit en entier,
/// `00 00 00 00 00 00` (tous les champs à 0, blob vide), exactement comme
/// gophertunnel écrit un `ItemStack{}`.
///
/// `user_data` est le blob déjà construit (cf. [`item_user_data`]) ; vide pour
/// un item non-air = blob minimal sans NBT. Le blob d'un bouclier doit être
/// fourni par l'appelant (il porte un `blockingTick` en plus).
pub fn write_item_instance(
    w: &mut ProtoWriter,
    item_id: i32,
    count: u16,
    meta: u32,
    block_runtime_id: i32,
    user_data: &[u8],
) {
    if item_id == 0 {
        w.write_var_i32(0);
        w.write_u16_le(0);
        w.write_var_u32(0);
        w.write_var_i32(0);
        w.write_var_u32(0); // userData vide
        return;
    }
    w.write_var_i32(item_id);
    w.write_u16_le(count);
    w.write_var_u32(meta);
    w.write_var_i32(block_runtime_id);
    if user_data.is_empty() {
        w.write_byte_array(&item_user_data(None, false));
    } else {
        w.write_byte_array(user_data);
    }
}

/// Construit le blob `userData` d'un item non-air (inchangé 1001 → 2169 ;
/// PMMP `ItemStackExtraData::write`, gophertunnel `writer.go` `itemUserData`,
/// Cloudburst `writeItemInstance`) :
/// ```text
/// i16 LE  marqueur NBT : 0 = pas de NBT ; -1 = suivi de u8 version (1) puis
///         d'un compound NBT little-endian DISQUE (pas le format réseau)
/// u32 LE  nombre de canPlaceOn (toujours 0 ici)
/// u32 LE  nombre de canBreak (toujours 0 ici)
/// [bouclier uniquement] i64 LE blockingTick
/// ```
/// `nbt_le` = compound racine déjà sérialisé en NBT little-endian disque.
pub fn item_user_data(nbt_le: Option<&[u8]>, is_shield: bool) -> Vec<u8> {
    let nbt_len = nbt_le.map_or(0, <[u8]>::len);
    let mut w = ProtoWriter::with_capacity(19 + nbt_len);
    match nbt_le {
        Some(nbt) if !nbt.is_empty() => {
            w.write_i16_le(-1);
            w.write_u8(1); // version du format userData
            w.write_raw(nbt);
        }
        _ => w.write_i16_le(0),
    }
    w.write_u32_le(0); // canPlaceOn
    w.write_u32_le(0); // canBreak
    if is_shield {
        w.write_i64_le(0); // blockingTick
    }
    w.into_bytes()
}

// ── CreativeContent (S→C, 0x91) ──

/// Groupe de l'inventaire créatif (sous-groupe repliable d'un onglet).
pub struct CreativeGroupEntry<'a> {
    /// Onglet : 1 Construction, 2 Nature, 3 Equipment, 4 Items,
    /// 5 ItemCommandOnly (gophertunnel `creative.go`). Octet unique en 2169.
    pub category_id: u8,
    /// Clé de traduction du groupe ; vide pour un groupe anonyme.
    pub category_name: &'a str,
    /// Icône du groupe (0 = air, groupe anonyme).
    pub icon_item_id: i32,
    pub icon_meta: u32,
    pub icon_block_runtime_id: i32,
    /// Blob `userData` de l'icône (cf. [`item_user_data`]).
    pub icon_user_data: &'a [u8],
}

/// Item de l'inventaire créatif.
pub struct CreativeItemEntry<'a> {
    /// `creativeItemNetworkId`, renvoyé par le client dans l'action CraftCreative.
    pub entry_id: u32,
    pub item_id: i32,
    /// Aux value (variante : flèches à effet, bannières colorées…).
    pub meta: u32,
    pub block_runtime_id: i32,
    /// Blob `userData` (cf. [`item_user_data`]), NBT éventuelle comprise.
    pub user_data: &'a [u8],
    /// Index dans le tableau de groupes.
    pub group_id: u32,
}

pub struct CreativeContent;

impl CreativeContent {
    /// Paquet vide (pas d'items en créatif). Utilisé pour les modes non-créatifs.
    pub fn encode_empty() -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(8);
        w.write_var_u32(0); // groups count
        w.write_var_u32(0); // items count
        w.into_bytes()
    }

    /// Encode un CreativeContent avec groupes + items.
    ///
    /// Format 2169 (JSON Mojang `CreativeContentPacketPayload`,
    /// `CreativeGroupInfoPayload`, `CreativeItemEntryPayload` ; gophertunnel
    /// `creative.go` ; Cloudburst `CreativeContentSerializer_v2168`) :
    /// ```text
    /// groups_count (VarU32)
    /// for each group: category (u8) + name (string) + icon (NetworkItemInstanceDescriptor)
    /// items_count (VarU32)
    /// for each item: entry_id (VarU32) + item (NetworkItemInstanceDescriptor) + group_index (VarU32)
    /// ```
    /// La catégorie était un `i32 LE` jusqu'au protocole 1001.
    pub fn encode(groups: &[CreativeGroupEntry], items: &[CreativeItemEntry]) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16384);

        // Groupes.
        w.write_var_u32(groups.len() as u32);
        for g in groups {
            w.write_u8(g.category_id);
            w.write_string(g.category_name);
            write_item_instance(
                &mut w,
                g.icon_item_id,
                1,
                g.icon_meta,
                g.icon_block_runtime_id,
                g.icon_user_data,
            );
        }

        // Items.
        w.write_var_u32(items.len() as u32);
        for item in items {
            w.write_var_u32(item.entry_id);
            write_item_instance(
                &mut w,
                item.item_id,
                1,
                item.meta,
                item.block_runtime_id,
                item.user_data,
            );
            w.write_var_u32(item.group_id);
        }

        w.into_bytes()
    }
}

#[cfg(test)]
mod item_instance_tests {
    use super::*;

    const MINIMAL_BLOB: [u8; 10] = [0; 10];

    #[test]
    fn crafting_data_empty_has_eleven_vectors_then_clear_flag() {
        let mut expected = vec![0u8; CraftingData::VECTOR_COUNT];
        expected.push(1);
        assert_eq!(CraftingData::encode_empty(), expected);
    }

    /// Air 2169 : tous les champs écrits (plus de court-circuit après l'id).
    #[test]
    fn air_item_instance_is_written_in_full() {
        let mut w = ProtoWriter::new();
        write_item_instance(&mut w, 0, 1, 7, 42, &[1, 2, 3]);
        assert_eq!(w.into_bytes(), vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    }

    /// id 5 → zigzag 0x0A ; block runtime id -1 → zigzag 0x01 (VarInt32 signé).
    #[test]
    fn item_instance_uses_zigzag_block_runtime_id_and_minimal_blob() {
        let mut w = ProtoWriter::new();
        write_item_instance(&mut w, 5, 1, 3, -1, &[]);
        let mut expected = vec![0x0A, 0x01, 0x00, 0x03, 0x01, 0x0A];
        expected.extend_from_slice(&MINIMAL_BLOB);
        assert_eq!(w.into_bytes(), expected);
    }

    #[test]
    fn user_data_blob_layouts() {
        assert_eq!(item_user_data(None, false), MINIMAL_BLOB.to_vec());

        let shield = item_user_data(None, true);
        assert_eq!(shield.len(), 18);
        assert!(shield.iter().all(|&b| b == 0));

        let nbt = [0x0A, 0x00, 0x00, 0x00]; // compound racine vide, NBT LE disque
        let blob = item_user_data(Some(&nbt), false);
        assert_eq!(&blob[..3], &[0xFF, 0xFF, 0x01]);
        assert_eq!(&blob[3..7], &nbt);
        assert_eq!(&blob[7..], &[0u8; 8]);
    }

    #[test]
    fn creative_content_group_category_is_a_single_byte() {
        let groups = [CreativeGroupEntry {
            category_id: 3,
            category_name: "g",
            icon_item_id: 0,
            icon_meta: 0,
            icon_block_runtime_id: 0,
            icon_user_data: &[],
        }];
        let items = [CreativeItemEntry {
            entry_id: 0,
            item_id: 5,
            meta: 2,
            block_runtime_id: 0,
            user_data: &[],
            group_id: 0,
        }];
        let mut expected = vec![
            0x01, // 1 groupe
            0x03, // catégorie u8
            0x01, b'g', // nom
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // icône air complète
            0x01, // 1 item
            0x00, // entry id
            0x0A, 0x01, 0x00, 0x02, 0x00, 0x0A, // id, count, meta, brid, longueur blob
        ];
        expected.extend_from_slice(&MINIMAL_BLOB);
        expected.push(0x00); // group index
        assert_eq!(CreativeContent::encode(&groups, &items), expected);
    }
}

// ── ItemRegistry (S→C, 0x161) — empty ──

pub struct ItemRegistry;

impl ItemRegistry {
    pub fn encode_empty() -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(8);
        w.write_var_u32(0);
        w.into_bytes()
    }
}

// ── ResourcePack delivery (0x52, 0x53, 0x54) ──

/// ResourcePackDataInfo (S→C, 0x52). Annonce métadata d'un pack au client.
///
/// PMMP envoie `$sha256` via `hash_file("sha256", path, true)` → RAW bytes
/// (32 bytes), pas hex. Le `CommonTypes::putString` côté PMMP est juste un
/// `var_u32 length + raw bytes` (string Bedrock, pas UTF-8 contraint).
pub struct ResourcePackDataInfo {
    pub pack_id: String, // UUID
    pub max_chunk_size: u32,
    pub chunk_count: u32,
    pub compressed_pack_size: u64,
    pub sha256: [u8; 32], // RAW SHA-256 bytes
    pub is_premium: bool,
    pub pack_type: u8, // enum ResourcePackType : 4 = comportements, 6 = ressources (0 n'existe pas)
}

impl ResourcePackDataInfo {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(128);
        w.write_string(&self.pack_id);
        w.write_u32_le(self.max_chunk_size);
        w.write_u32_le(self.chunk_count);
        w.write_u64_le(self.compressed_pack_size);
        // var_u32 length + 32 raw bytes (PMMP CommonTypes::putString sur raw sha).
        w.write_byte_array(&self.sha256);
        w.write_bool(self.is_premium);
        w.write_u8(self.pack_type);
        w.into_bytes()
    }
}

/// ResourcePackChunkData (S→C, 0x53). Envoie un chunk d'un pack au client.
pub struct ResourcePackChunkData {
    pub pack_id: String,
    pub chunk_index: u32,
    pub offset: u64,
    pub data: Vec<u8>,
}

impl ResourcePackChunkData {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(self.data.len() + 32);
        w.write_string(&self.pack_id);
        w.write_u32_le(self.chunk_index);
        w.write_u64_le(self.offset);
        // PMMP utilise putString → le client attend une string PRECEDED par
        // VarUInt32 length puis raw bytes.
        w.write_byte_array(&self.data);
        w.into_bytes()
    }
}

/// ResourcePackChunkRequest (C→S, 0x54). Le client demande un chunk.
pub struct ResourcePackChunkRequest {
    pub pack_id: String,
    pub chunk_index: u32,
}

impl ResourcePackChunkRequest {
    pub fn decode(
        reader: &mut crate::io::ProtoReader,
    ) -> Result<Self, crate::io::reader::ProtoReadError> {
        let pack_id = reader.read_string()?;
        let chunk_index = reader.read_u32_le()?;
        Ok(Self {
            pack_id,
            chunk_index,
        })
    }
}

// ── MobEffect (S→C, 0x1C) ──
//
// PMMP MobEffectPacket : actor_runtime_id + event(u8) + effect_id(var_i32)
// + amplifier(var_i32) + particles(bool) + duration_ticks(var_i32)
// + tick(var_u64) + ambient(bool).
pub struct MobEffect {
    pub actor_runtime_id: u64,
    pub event_id: u8, // 1 ADD, 2 MODIFY, 3 REMOVE
    pub effect_id: i32,
    pub amplifier: i32,
    pub particles: bool,
    pub duration_ticks: i32,
    pub tick: u64,
    pub ambient: bool,
}

impl MobEffect {
    pub const EVENT_ADD: u8 = 1;
    pub const EVENT_MODIFY: u8 = 2;
    pub const EVENT_REMOVE: u8 = 3;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(24);
        w.write_var_u64(self.actor_runtime_id);
        w.write_u8(self.event_id);
        w.write_var_i32(self.effect_id);
        w.write_var_i32(self.amplifier);
        w.write_bool(self.particles);
        w.write_var_i32(self.duration_ticks);
        w.write_var_u64(self.tick);
        w.write_bool(self.ambient);
        w.into_bytes()
    }
}

// ── SetTime (S→C, 0x0A) ──

pub struct SetTime {
    pub time: i32,
}

impl SetTime {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(4);
        w.write_var_i32(self.time);
        w.into_bytes()
    }
}

// ── SyncWorldClocks (S→C, 0x158) ──
// Horloges du monde (protocole 944+), qui remplacent SetTime chez BDS. Format : gophertunnel 9a1b0b460a14
// `packet/sync_world_clocks.go` et `protocol/clock.go`, CloudburstProtocol `SyncWorldClocksSerializer_v944`.

/// Marqueur d'une horloge (`minecraft:noon`…) ; `period` est envoyé en int32 LE après un booléen de présence.
#[derive(Debug, Clone, PartialEq)]
pub struct TimeMarker {
    pub id: u64,
    pub name: String,
    pub time: i32,
    pub period: Option<i32>,
}

/// Horloge complète, envoyée à la connexion.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldClock {
    pub id: u64,
    pub name: String,
    pub time: i32,
    pub paused: bool,
    pub markers: Vec<TimeMarker>,
}

/// Charge de SyncWorldClocks : état des horloges (0) ou registre complet (1).
#[derive(Debug, Clone, PartialEq)]
pub enum SyncWorldClocks {
    /// (identifiant, heure, en pause).
    SyncState(Vec<(u64, i32, bool)>),
    InitializeRegistry(Vec<WorldClock>),
}

impl SyncWorldClocks {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(32);
        match self {
            Self::SyncState(states) => {
                w.write_var_u32(0);
                w.write_var_u32(states.len() as u32);
                for &(id, time, paused) in states {
                    w.write_var_u64(id);
                    w.write_var_i32(time);
                    w.write_bool(paused);
                }
            }
            Self::InitializeRegistry(clocks) => {
                w.write_var_u32(1);
                w.write_var_u32(clocks.len() as u32);
                for clock in clocks {
                    w.write_var_u64(clock.id);
                    w.write_string(&clock.name);
                    w.write_var_i32(clock.time);
                    w.write_bool(clock.paused);
                    w.write_var_u32(clock.markers.len() as u32);
                    for marker in &clock.markers {
                        w.write_var_u64(marker.id);
                        w.write_string(&marker.name);
                        w.write_var_i32(marker.time);
                        match marker.period {
                            Some(period) => {
                                w.write_bool(true);
                                w.write_i32_le(period);
                            }
                            None => w.write_bool(false),
                        }
                    }
                }
            }
        }
        w.into_bytes()
    }
}

// ── SetDifficulty (S→C, 0x3C) ──

pub struct SetDifficulty {
    pub difficulty: u32,
}

impl SetDifficulty {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(4);
        w.write_var_u32(self.difficulty);
        w.into_bytes()
    }
}

// ── SetSpawnPosition (S→C, 0x2B) ──

pub struct SetSpawnPosition {
    pub spawn_type: i32,
    pub position: [i32; 3],
    pub dimension: i32,
    pub spawn_position: [i32; 3],
}

impl SetSpawnPosition {
    pub fn encode(&self) -> Vec<u8> {
        // gophertunnel 944 SetSpawnPosition : 2 x BlockPos signés (packet/set_spawn_position.go).
        let mut w = ProtoWriter::with_capacity(32);
        w.write_var_i32(self.spawn_type);
        w.write_var_i32(self.position[0]);
        w.write_var_i32(self.position[1]);
        w.write_var_i32(self.position[2]);
        w.write_var_i32(self.dimension);
        w.write_var_i32(self.spawn_position[0]);
        w.write_var_i32(self.spawn_position[1]);
        w.write_var_i32(self.spawn_position[2]);
        w.into_bytes()
    }
}

// ── LecternUpdate (C→S, 0x7D) ──

/// Page tournée dans le livre d'un pupitre (PMMP `LecternUpdatePacket`, gophertunnel `LecternUpdate`) : page
/// (u8), nombre de pages (u8), position du bloc (`BlockPosition` : VarInt, VarUInt, VarInt).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LecternUpdate {
    pub page: u8,
    pub page_count: u8,
    pub position: [i32; 3],
}

impl LecternUpdate {
    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let page = r.read_u8()?;
        let page_count = r.read_u8()?;
        // `BlockPos` du schéma Mojang : trois VarInt signés (pas la `NetworkBlockPosition` à Y non signé).
        let x = r.read_var_i32()?;
        let y = r.read_var_i32()?;
        let z = r.read_var_i32()?;
        Ok(Self {
            page,
            page_count,
            position: [x, y, z],
        })
    }
}

/// Modification du livre et plume d'un emplacement (PMMP `BookEditPacket`, gophertunnel `BookEdit`, schéma
/// Mojang `BookEditPacketPayload`) : emplacement (VarInt), action (variante, index VarUInt32), puis ses champs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookEdit {
    pub slot: i32,
    pub action: BookEditAction,
}

/// Action de `BookEdit`, dans l'ordre des variantes du schéma Mojang.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookEditAction {
    ReplacePage {
        page: i32,
        text: String,
        photo: String,
    },
    AddPage {
        page: i32,
        text: String,
        photo: String,
    },
    DeletePage {
        page: i32,
    },
    SwapPages {
        page: i32,
        other: i32,
    },
    Sign {
        title: String,
        author: String,
        xuid: String,
    },
}

impl BookEdit {
    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let slot = r.read_var_i32()?;
        let action = match r.read_var_u32()? {
            0 => BookEditAction::ReplacePage {
                page: r.read_var_i32()?,
                text: r.read_string()?,
                photo: r.read_string()?,
            },
            1 => BookEditAction::AddPage {
                page: r.read_var_i32()?,
                text: r.read_string()?,
                photo: r.read_string()?,
            },
            2 => BookEditAction::DeletePage {
                page: r.read_var_i32()?,
            },
            3 => BookEditAction::SwapPages {
                page: r.read_var_i32()?,
                other: r.read_var_i32()?,
            },
            4 => BookEditAction::Sign {
                title: r.read_string()?,
                author: r.read_string()?,
                xuid: r.read_string()?,
            },
            other => {
                return Err(ProtoReadError::InvalidValue {
                    what: "BookEdit action",
                    value: i64::from(other),
                })
            }
        };
        Ok(Self { slot, action })
    }
}

// ── ContainerOpen (S→C, 0x2E) ──

pub struct ContainerOpen {
    pub window_id: u8,
    pub window_type: u8, // -1 (0xFF) = player inventory
    pub position: [i32; 3],
    pub actor_unique_id: i64,
}

impl ContainerOpen {
    /// Open an entity-backed inventory window, like PocketMine does for the main inventory.
    pub fn entity_inventory(window_id: u8, actor_unique_id: i64) -> Self {
        Self {
            window_id,
            window_type: 0xFF, // WindowTypes::INVENTORY = -1 as u8
            position: [0, 0, 0],
            actor_unique_id,
        }
    }

    /// Open the player's own inventory UI.
    pub fn player_inventory(actor_unique_id: i64) -> Self {
        Self::entity_inventory(1, actor_unique_id)
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16);
        w.write_u8(self.window_id);
        w.write_u8(self.window_type);
        // BlockPos protocol 944 (gophertunnel writer.go:99) : X, Y, Z sont
        // TOUS des Varint32 signés (zigzag). PMMP 924 utilise VarU32 pour Y
        // sur certains paquets ; ici pour ContainerOpen c'est SIGNED pour les 3.
        // Si Y est écrit en VarU32 (par ex. 69 = 0x45, 1 byte) au lieu de
        // VarI32 (69 → zigzag 138 = 0x8A 0x01, 2 bytes) le wire est décalé
        // et le client crash.
        w.write_var_i32(self.position[0]);
        w.write_var_i32(self.position[1]);
        w.write_var_i32(self.position[2]);
        w.write_var_i64(self.actor_unique_id); // ActorUniqueId = VarI64
        w.into_bytes()
    }
}

// ── ContainerClose (S→C / C→S, 0x2F) ──

pub struct ContainerClose {
    pub window_id: u8,
    pub window_type: u8,
    pub server: bool,
}

impl ContainerClose {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(4);
        w.write_u8(self.window_id);
        w.write_u8(self.window_type);
        w.write_bool(self.server);
        w.into_bytes()
    }
}

// ── LevelEvent (S→C, 0x19) ──

pub struct LevelEvent {
    pub event_id: i32,
    pub position: [f32; 3],
    pub event_data: i32,
}

impl LevelEvent {
    /// Block destroy particles.
    pub const PARTICLE_DESTROY: i32 = 2001;
    /// Sons et particules des objets (BedrockProtocol `types/LevelEvent.php`).
    pub const SOUND_SHOOT: i32 = 1002;
    pub const SOUND_FIZZ: i32 = 1004;
    pub const SOUND_ENDERMAN_TELEPORT: i32 = 1018;
    pub const SOUND_POP: i32 = 1030;
    pub const SOUND_TOTEM: i32 = 1052;
    /// Cadre et peinture (BedrockProtocol `SOUND_ITEMFRAME_ADD_ITEM`, `SOUND_ITEMFRAME_REMOVE`) :
    /// BDS 1.26.66.1 joue le premier à la pose d'une peinture, le second quand elle tombe.
    pub const SOUND_ITEMFRAME_ADD_ITEM: i32 = 1040;
    pub const SOUND_ITEMFRAME_REMOVE: i32 = 1041;
    /// Objet retiré d'un cadre par un coup, objet de cadre tourné (BedrockProtocol ; 1043 relevé sur BDS 1.26.70.3).
    pub const SOUND_ITEMFRAME_REMOVE_ITEM: i32 = 1043;
    pub const SOUND_ITEMFRAME_ROTATE_ITEM: i32 = 1044;
    /// Œuf de dragon téléporté (BedrockProtocol ; donnée : écart entre départ et arrivée, PMMP
    /// `DragonEggTeleportParticle`).
    pub const PARTICLE_DRAGON_EGG_TELEPORT: i32 = 2010;
    pub const SOUND_ARMOR_STAND_BREAK: i32 = 1060;
    pub const SOUND_ARMOR_STAND_HIT: i32 = 1061;
    pub const SOUND_ARMOR_STAND_PLACE: i32 = 1063;
    pub const PARTICLE_ARMOR_STAND_DESTROY: i32 = 2017;
    /// Particules de destruction d'un bloc sans son (data = état du bloc).
    pub const PARTICLE_DESTROY_NO_SOUND: i32 = 2021;
    pub const PARTICLE_SPLASH: i32 = 2002;
    pub const PARTICLE_EYE_DESPAWN: i32 = 2003;
    /// Impact d'un projectile (BedrockProtocol `PARTICLE_PROJECTILE_HIT`, gophertunnel
    /// `LevelEventParticleGenericSpawn`) : data = identifiant de particule (`ParticleIds`), avec
    /// l'objet en bits hauts pour `ITEM_BREAK` (`objet << 16 | 14`). Forme envoyée par BDS
    /// 1.26.66.1 pour la boule de neige, l'œuf et la potion jetable.
    pub const PARTICLE_PROJECTILE_HIT: i32 = 2009;
    pub const PARTICLE_ENDERMAN_TELEPORT: i32 = 2013;
    /// Particules de coup sur un bloc en cours de cassage (BedrockProtocol
    /// `LevelEvent::PARTICLE_PUNCH_BLOCK`) : data = runtime ID | face << 24.
    pub const PARTICLE_PUNCH_BLOCK: i32 = 2014;
    /// Particules d'explosion (BedrockProtocol `LevelEvent::PARTICLE_EXPLODE`).
    pub const PARTICLE_EXPLODE: i32 = 2025;
    /// Particule de rafale (`ParticlesWindExplosion`).
    pub const PARTICLE_WIND_EXPLOSION: i32 = 3614;
    /// Poussière du coup écrasant de la masse (`ParticleSmashAttackGroundDust`), aux pieds de la cible.
    pub const PARTICLE_SMASH_ATTACK_GROUND_DUST: i32 = 9815;
    /// Start block breaking crack animation (data = break speed * 65535).
    pub const BLOCK_START_BREAK: i32 = 3600;
    /// Stop/remove block breaking crack animation.
    pub const BLOCK_STOP_BREAK: i32 = 3601;
    /// Update block break speed mid-break.
    pub const BLOCK_BREAK_SPEED: i32 = 3602;
    /// Particules de fissure du bloc en cours de cassage, sur sa face basse (gophertunnel
    /// `LevelEventParticlesCrackBlockDown`) ; `+ face` pour les autres faces (3604 haut… 3608 est). Data = état
    /// du bloc, position = centre du bloc.
    pub const PARTICLE_CRACK_BLOCK_DOWN: i32 = 3603;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(20);
        w.write_var_i32(self.event_id);
        w.write_f32_le(self.position[0]);
        w.write_f32_le(self.position[1]);
        w.write_f32_le(self.position[2]);
        w.write_var_i32(self.event_data);
        w.into_bytes()
    }
}

// ── LevelEventGeneric (S→C, 124) ──
//
// VarInt32 identifiant de l'événement (`LevelEvent`)
// composé NBT réseau sans en-tête ni nom, puis TAG_End. BDS range les clés dans l'ordre des octets de leur
// nom (`std::map` du `CompoundTag`) : `pos10x` avant `pos1x`.

/// Valeur d'une clé du composé d'un `LevelEventGeneric`.
#[derive(Debug, Clone, PartialEq)]
pub enum GenericValue {
    Byte(u8),
    Int(i32),
    Float(f32),
    String(String),
}

/// Événement de niveau à données libres : identifiant et composé de clés.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LevelEventGeneric {
    pub event_id: i32,
    pub data: std::collections::BTreeMap<String, GenericValue>,
}

impl LevelEventGeneric {
    /// Particules d'une explosion (`ParticlesBlockExplosion`), jointes par BDS 1.26.66.1 à chaque explosion,
    /// après la particule 2025 : centre, rayon, nombre de blocs détruits et position de chacun.
    pub const BLOCK_EXPLOSION: i32 = 2026;
    /// Compte des joueurs endormis (`SleepingPlayers`).
    pub const SLEEPING_PLAYERS: i32 = 9801;

    pub fn new(event_id: i32) -> Self {
        Self {
            event_id,
            data: Default::default(),
        }
    }

    pub fn with(mut self, key: impl Into<String>, value: GenericValue) -> Self {
        self.data.insert(key.into(), value);
        self
    }

    /// Événement 2026 d'une explosion de centre `origin` et de rayon `radius` qui détruit `blocks`, dans l'ordre :
    /// `originX` à `originZ`, `pos<i>x` à `pos<i>z` en flottants, `radius`, `size` (relevé sur BDS 1.26.66.1,
    /// cristaux de l'End).
    pub fn block_explosion(origin: [f32; 3], radius: f32, blocks: &[[i32; 3]]) -> Self {
        let mut event = Self::new(Self::BLOCK_EXPLOSION)
            .with("originX", GenericValue::Float(origin[0]))
            .with("originY", GenericValue::Float(origin[1]))
            .with("originZ", GenericValue::Float(origin[2]))
            .with("radius", GenericValue::Float(radius))
            .with("size", GenericValue::Int(blocks.len() as i32));
        for (i, block) in blocks.iter().enumerate() {
            for (axis, value) in ["x", "y", "z"].iter().zip(block) {
                event
                    .data
                    .insert(format!("pos{i}{axis}"), GenericValue::Float(*value as f32));
            }
        }
        event
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16 + 16 * self.data.len());
        w.write_var_i32(self.event_id);
        for (name, value) in &self.data {
            let tag = match value {
                GenericValue::Byte(_) => 1,
                GenericValue::Int(_) => 3,
                GenericValue::Float(_) => 5,
                GenericValue::String(_) => 8,
            };
            w.write_u8(tag);
            w.write_string(name);
            match value {
                GenericValue::Byte(v) => w.write_u8(*v),
                GenericValue::Int(v) => w.write_var_i32(*v),
                GenericValue::Float(v) => w.write_f32_le(*v),
                GenericValue::String(v) => w.write_string(v),
            }
        }
        w.write_u8(0);
        w.into_bytes()
    }
}

// ── OpenSign (S→C, 0x12F) ──

/// Ouvre l'éditeur du panneau en `position`, recto ou verso (PMMP `OpenSignPacket`, gophertunnel `OpenSign` :
/// position en trois VarInt32 signés, puis un booléen ; schéma Mojang `OpenSignPacketPayload`).
pub struct OpenSign {
    pub position: [i32; 3],
    pub front: bool,
}

impl OpenSign {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16);
        for v in self.position {
            w.write_var_i32(v);
        }
        w.write_bool(self.front);
        w.into_bytes()
    }
}

// ── LevelSoundEvent (S→C, 0x7B) ──

pub struct LevelSoundEvent {
    /// Nom de l'événement sonore (`"break"`, `"place"`…). Chaîne sur le fil
    /// depuis le protocole 993 (PMMP `LevelSoundEventPacket`, gophertunnel
    /// `level_sound_event.go`) : l'ancien identifiant numérique n'existe plus.
    pub sound: &'static str,
    pub position: [f32; 3],
    pub extra_data: i32,
    pub entity_type: String,
    pub is_baby_mob: bool,
    pub disable_relative_volume: bool,
    pub actor_unique_id: i64,
}

impl LevelSoundEvent {
    // Noms autoritatifs : BedrockProtocol `types/LevelSoundEvent.php`.
    pub const HIT: &'static str = "hit";
    pub const BREAK: &'static str = "break";
    pub const PLACE: &'static str = "place";
    pub const LAND: &'static str = "land";
    pub const PUMPKIN_CARVE: &'static str = "pumpkin.carve";
    pub const AMBIENT: &'static str = "ambient";
    pub const DEATH: &'static str = "death";
    pub const HURT: &'static str = "hurt";
    pub const ATTACK: &'static str = "attack";
    pub const EXPLODE: &'static str = "explode";
    /// Tonnerre de l'éclair (BDS 1.26.66.1, `/summon lightning_bolt`).
    pub const THUNDER: &'static str = "thunder";
    /// Mèche du creeper (relevé sur BDS 1.26.66.1 ; PMMP `LevelSoundEvent::FUSE`).
    pub const FUSE: &'static str = "fuse";
    /// Apparition d'un mob (`/summon`, œuf d'apparition), relevé sur BDS 1.26.66.1.
    pub const SPAWN: &'static str = "spawn";
    /// Mob qui prend une cible, au tick suivant (relevé sur BDS 1.26.66.1 ; gophertunnel
    /// `SoundEventMobWarning`).
    pub const MOB_WARNING: &'static str = "mob.warning";
    /// Lama en colère prêt à cracher, une seconde avant le crachat (relevé sur BDS 1.26.70.3).
    pub const WARN: &'static str = "warn";
    /// `angry_sound` of `minecraft:angry` (hoglin, zoglin, piglin brute; BDS 1.26.70.3).
    pub const ANGRY: &'static str = "angry";
    /// Phantom qui pique sur sa cible (relevé sur BDS 1.26.70.3).
    pub const SWOOP: &'static str = "swoop";
    /// Ender dragon wing flap and growl (measured on BDS 1.26.70.3, suite `dragon`).
    pub const FLAP: &'static str = "flap";
    pub const MAD: &'static str = "mad";
    pub const SHOOT: &'static str = "shoot";
    /// Feu éteint (gophertunnel `SoundEventExtinguishFire`).
    pub const EXTINGUISH_FIRE: &'static str = "extinguish.fire";
    /// Seaux (CloudburstProtocol `SoundEvent`).
    pub const BUCKET_FILL_WATER: &'static str = "bucket.fill.water";
    pub const BUCKET_FILL_LAVA: &'static str = "bucket.fill.lava";
    pub const BUCKET_EMPTY_WATER: &'static str = "bucket.empty.water";
    pub const BUCKET_EMPTY_LAVA: &'static str = "bucket.empty.lava";
    /// Combat, objets utilisés, armure (noms de gophertunnel `level_sound_event.go`, v1.62.0 ;
    /// constantes PMMP de même nom dans `types/LevelSoundEvent.php`).
    pub const ATTACK_STRONG: &'static str = "attack.strong";
    pub const ATTACK_NODAMAGE: &'static str = "attack.nodamage";
    pub const BURP: &'static str = "burp";
    pub const BOTTLE_EMPTY: &'static str = "bottle.empty";
    pub const EAT: &'static str = "eat";
    pub const DRINK: &'static str = "drink";
    pub const DRINK_MILK: &'static str = "drink.milk";
    pub const DRINK_HONEY: &'static str = "drink.honey";
    pub const THROW: &'static str = "throw";
    pub const BOW: &'static str = "bow";
    pub const BOW_HIT: &'static str = "bow.hit";
    /// Tir d'une flèche par un squelette, relevé sur BDS 1.26.66.1 (noms de gophertunnel
    /// `SoundEventDisappeared`, `SoundEventReappeared`, `SoundEventUndefined`).
    pub const DISAPPEARED: &'static str = "disappeared";
    pub const REAPPEARED: &'static str = "reappeared";
    pub const UNDEFINED: &'static str = "undefined";
    pub const POP: &'static str = "pop";
    pub const GLASS: &'static str = "glass";
    pub const SPLASH: &'static str = "splash";
    pub const ITEM_FIZZ: &'static str = "item.fizz";
    pub const LAUNCH: &'static str = "launch";
    /// Présage et raid, relevés sur BDS 1.26.70.3 : effet reçu (au tick suivant l'ajout) et cor d'une vague.
    pub const APPLY_EFFECT_BAD_OMEN: &'static str = "apply_effect.bad_omen";
    pub const APPLY_EFFECT_RAID_OMEN: &'static str = "apply_effect.raid_omen";
    pub const RAID_HORN: &'static str = "raid.horn";
    pub const CELEBRATE: &'static str = "celebrate";
    pub const BLAST: &'static str = "blast";
    pub const LARGE_BLAST: &'static str = "large.blast";
    pub const TWINKLE: &'static str = "twinkle";
    pub const ITEM_SHIELD_BLOCK: &'static str = "item.shield.block";
    pub const ARMOR_EQUIP_GENERIC: &'static str = "armor.equip_generic";
    pub const ARMOR_EQUIP_CHAIN: &'static str = "armor.equip_chain";
    pub const ARMOR_EQUIP_DIAMOND: &'static str = "armor.equip_diamond";
    pub const ARMOR_EQUIP_GOLD: &'static str = "armor.equip_gold";
    pub const ARMOR_EQUIP_IRON: &'static str = "armor.equip_iron";
    pub const ARMOR_EQUIP_LEATHER: &'static str = "armor.equip_leather";
    pub const ARMOR_EQUIP_ELYTRA: &'static str = "armor.equip_elytra";
    pub const ARMOR_EQUIP_NETHERITE: &'static str = "armor.equip_netherite";
    pub const ARMOR_EQUIP_COPPER: &'static str = "armor.equip_copper";
    pub const ITEM_TRIDENT_THROW: &'static str = "item.trident.throw";
    pub const ITEM_TRIDENT_HIT: &'static str = "item.trident.hit";
    pub const ITEM_TRIDENT_HIT_GROUND: &'static str = "item.trident.hit_ground";
    pub const ITEM_TRIDENT_RETURN: &'static str = "item.trident.return";
    pub const ITEM_TRIDENT_RIPTIDE_1: &'static str = "item.trident.riptide_1";
    pub const ITEM_TRIDENT_RIPTIDE_2: &'static str = "item.trident.riptide_2";
    pub const ITEM_TRIDENT_RIPTIDE_3: &'static str = "item.trident.riptide_3";
    pub const ITEM_TRIDENT_THUNDER: &'static str = "item.trident.thunder";
    pub const CROSSBOW_LOADING_START: &'static str = "crossbow.loading.start";
    pub const CROSSBOW_LOADING_MIDDLE: &'static str = "crossbow.loading.middle";
    pub const CROSSBOW_LOADING_END: &'static str = "crossbow.loading.end";
    pub const CROSSBOW_QUICK_CHARGE_START: &'static str = "crossbow.quick_charge.start";
    pub const CROSSBOW_QUICK_CHARGE_MIDDLE: &'static str = "crossbow.quick_charge.middle";
    pub const CROSSBOW_QUICK_CHARGE_END: &'static str = "crossbow.quick_charge.end";
    pub const CROSSBOW_SHOOT: &'static str = "crossbow.shoot";

    /// Son sans acteur (PMMP `LevelSoundEventPacket::nonActorSound`).
    pub fn non_actor(sound: &'static str, position: [f32; 3]) -> Self {
        Self::block_sound(sound, position, -1)
    }

    /// Son émis « par un joueur » (PMMP `EntityAttackSound`, `ThrowSound` :
    /// type `minecraft:player`, pas d'identifiant d'acteur).
    pub fn player_sound(sound: &'static str, position: [f32; 3]) -> Self {
        Self::actor_sound(sound, position, "minecraft:player", -1, false)
    }

    /// Son de bloc, sans acteur. Type d'entité vide comme chez BDS 1.26.66.1 (`place`, `pop`, `bow`,
    /// `bow.hit` relevés le 4 décembre 2026) ; PMMP envoie `":"`.
    pub fn block_sound(sound: &'static str, position: [f32; 3], block_runtime_id: i32) -> Self {
        Self {
            sound,
            position,
            extra_data: block_runtime_id,
            entity_type: String::new(),
            is_baby_mob: false,
            disable_relative_volume: false,
            actor_unique_id: -1,
        }
    }

    /// Son « monde » non lié à une entité ni un bloc (ex explosion).
    pub fn world_sound(sound: &'static str, position: [f32; 3]) -> Self {
        Self {
            sound,
            position,
            extra_data: -1,
            entity_type: String::new(),
            is_baby_mob: false,
            disable_relative_volume: false,
            actor_unique_id: -1,
        }
    }

    /// Son émis par une entité (mob) : `entity_type` = identifiant réseau
    /// (ex `minecraft:zombie`), nécessaire pour que le client joue le bon son.
    pub fn actor_sound(
        sound: &'static str,
        position: [f32; 3],
        entity_type: impl Into<String>,
        actor_unique_id: i64,
        is_baby_mob: bool,
    ) -> Self {
        Self {
            sound,
            position,
            extra_data: -1,
            entity_type: entity_type.into(),
            is_baby_mob,
            disable_relative_volume: false,
            actor_unique_id,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(32);
        w.write_string(self.sound);
        w.write_f32_le(self.position[0]);
        w.write_f32_le(self.position[1]);
        w.write_f32_le(self.position[2]);
        w.write_var_i32(self.extra_data);
        w.write_string(&self.entity_type);
        w.write_bool(self.is_baby_mob);
        w.write_bool(self.disable_relative_volume);
        w.write_i64_le(self.actor_unique_id);
        // Protocole 975 : position de tir optionnelle
        // (`writeOptional(firePosition)`), jamais émise → absente.
        w.write_bool(false);
        w.into_bytes()
    }
}

// ── ItemStackResponse (S→C, 0x94) ──

pub struct ItemStackResponseSlot {
    pub slot: u8,
    pub hotbar_slot: u8,
    pub count: u8,
    pub stack_id: i32,
    pub custom_name: String,
    /// Nom filtré (optionnel depuis 2168).
    pub filtered_custom_name: Option<String>,
    pub durability_correction: i32,
}

pub struct ItemStackResponseContainer {
    pub container_id: u8,
    /// Dynamic container number: the `bundle_id` of a bundle (container 63).
    pub dynamic_id: Option<u32>,
    pub slots: Vec<ItemStackResponseSlot>,
}

pub struct ItemStackResponseEntry {
    pub result: u8, // 0 = OK, 1+ = error
    pub request_id: i32,
    pub containers: Vec<ItemStackResponseContainer>,
}

pub struct ItemStackResponse {
    pub entries: Vec<ItemStackResponseEntry>,
}

impl ItemStackResponse {
    pub const RESULT_OK: u8 = 0;
    pub const RESULT_ERROR: u8 = 1;
    /// `FailedToValidateSrcSlot` (schéma Mojang `ItemStackNetResult`).
    pub const RESULT_INVALID_SOURCE: u8 = 49;
    /// `CannotDestroyItem`.
    pub const RESULT_CANNOT_DESTROY_ITEM: u8 = 60;
    /// `ItemStackNetResult::CannotRemoveItem`, schéma Mojang `ItemStackNetResult.json`.
    pub const RESULT_CANNOT_REMOVE_ITEM: u8 = 65;
    /// `ItemStackNetResult::CannotPlaceItem`.
    pub const RESULT_CANNOT_PLACE_ITEM: u8 = 55;

    /// Layout 2193 (schémas `ItemStackResponseInfo.json`,
    /// `ItemStackResponseSlotInfo.json` ; gophertunnel `item_stack.go`,
    /// CloudburstProtocol `ItemStackResponseSerializer_v2193` et
    /// `BedrockCodecHelper_v2193::writeItemEntry`). Les optionnels « doubles »
    /// de 2168 redeviennent de simples booléens de présence :
    /// - conteneurs présents ssi le résultat est un succès (invariant Mojang),
    ///   même quand la liste est vide ;
    /// - net id de slot présent ssi la quantité est non nulle (invariant
    ///   Mojang) ;
    /// - nom filtré optionnel.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(128);
        w.write_var_u32(self.entries.len() as u32);
        for entry in &self.entries {
            w.write_u8(entry.result);
            w.write_var_i32(entry.request_id);
            let success = entry.result == Self::RESULT_OK;
            w.write_bool(success);
            if !success {
                continue;
            }
            w.write_var_u32(entry.containers.len() as u32);
            for container in &entry.containers {
                // FullContainerName
                w.write_u8(container.container_id);
                w.write_bool(container.dynamic_id.is_some());
                if let Some(dynamic_id) = container.dynamic_id {
                    w.write_u32_le(dynamic_id);
                }
                w.write_var_u32(container.slots.len() as u32);
                for slot in &container.slots {
                    w.write_u8(slot.slot);
                    w.write_u8(slot.hotbar_slot);
                    w.write_u8(slot.count);
                    w.write_bool(slot.count > 0);
                    if slot.count > 0 {
                        w.write_var_i32(slot.stack_id);
                    }
                    w.write_string(&slot.custom_name);
                    match &slot.filtered_custom_name {
                        Some(filtered) => {
                            w.write_bool(true);
                            w.write_string(filtered);
                        }
                        None => w.write_bool(false),
                    }
                    w.write_var_i32(slot.durability_correction);
                }
            }
        }
        w.into_bytes()
    }

    /// Create a simple OK response for a request.
    pub fn ok(request_id: i32, containers: Vec<ItemStackResponseContainer>) -> Self {
        Self {
            entries: vec![ItemStackResponseEntry {
                result: Self::RESULT_OK,
                request_id,
                containers,
            }],
        }
    }

    /// Create an error response for a request (`ItemStackNetResult::Error`).
    pub fn error(request_id: i32) -> Self {
        Self::failure(request_id, Self::RESULT_ERROR)
    }

    pub fn failure(request_id: i32, result: u8) -> Self {
        Self {
            entries: vec![ItemStackResponseEntry {
                result,
                request_id,
                containers: Vec::new(),
            }],
        }
    }
}

// ── OnScreenTextureAnimation (S→C, 130) ──

/// Animation d'écran d'un effet (schéma Mojang `OnScreenTextureAnimationPacketPayload` : `Effect Id` en uint32 sans
/// compression, gophertunnel `io.Uint32`). BDS 1.26.70.3 l'envoie avec l'identifiant de l'effet : 36 au présage de
/// raid, 29 au Héros du village.
pub struct OnScreenTextureAnimation {
    pub effect_id: u32,
}

impl OnScreenTextureAnimation {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(4);
        w.write_u32_le(self.effect_id);
        w.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_startgame_hex() {
        let sg = StartGame::default_with_id(1, [0.0, 64.0, 0.0]);
        let bytes = sg.encode();
        println!("\n=== StartGame: {} bytes ===", bytes.len());
        for (i, chunk) in bytes.chunks(32).enumerate() {
            print!("{:04X}: ", i * 32);
            for b in chunk {
                print!("{:02X} ", b);
            }
            println!();
        }
        println!("=== END ===\n");
    }

    /// Vérifie byte-par-byte que ContainerOpen match gophertunnel 944 pour
    /// WindowID=0, ContainerType=0xFF (-1), Position=[3, 69, 81], ActorUniqueID=-1.
    /// Expected:
    ///   0x00         WindowID u8 (0)
    ///   0xFF         ContainerType u8 (-1)
    ///   0x06         X VarInt32(3) zigzag=6
    ///   0x8A 0x01    Y VarInt32(69) zigzag=138 → LEB128 : 0x8A, 0x01
    ///   0xA2 0x01    Z VarInt32(81) zigzag=162 → LEB128 : 0xA2, 0x01
    ///   0x01         ActorUniqueID VarInt64(-1) zigzag=1 → 0x01
    #[test]
    fn container_open_bytes_match_gophertunnel_944() {
        let pkt = ContainerOpen {
            window_id: 0,
            window_type: 0xFF,
            position: [3, 69, 81],
            actor_unique_id: -1,
        };
        let bytes = pkt.encode();
        let expected = vec![0x00, 0xFF, 0x06, 0x8A, 0x01, 0xA2, 0x01, 0x01];
        assert_eq!(
            bytes, expected,
            "ContainerOpen bytes diverge : got {:02X?}, expected {:02X?}",
            bytes, expected
        );
    }

    #[test]
    fn item_stack_response_presence_follows_result() {
        let ok = ItemStackResponse::ok(-3, Vec::new()).encode();
        // 1 réponse, résultat 0, requête -3 (zigzag 5), conteneurs présents, 0 conteneur.
        assert_eq!(ok, vec![1, 0, 5, 1, 0]);
        let err = ItemStackResponse::error(-3).encode();
        assert_eq!(err, vec![1, 1, 5, 0]);
    }

    #[test]
    fn start_game_ends_with_join_info_and_telemetry() {
        // No isLoggingChat (removed in 2168): NetworkPermissions (1), join info present with its four parts
        // absent (5), four empty strings.
        let bytes = StartGame::default_with_id(1, [0.0, 64.0, 0.0]).encode();
        assert_eq!(&bytes[bytes.len() - 10..], &[1, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
    }

    /// Edge case : Y=0 (fond du monde). Avec VarU32 c'était `0x00`, avec VarI32 c'est aussi `0x00`.
    #[test]
    fn container_open_y_zero_same_byte() {
        let pkt = ContainerOpen {
            window_id: 0,
            window_type: 0xFF,
            position: [0, 0, 0],
            actor_unique_id: -1,
        };
        let bytes = pkt.encode();
        // 00 FF 00 00 00 01
        assert_eq!(bytes, vec![0x00, 0xFF, 0x00, 0x00, 0x00, 0x01]);
    }

    /// Explosion d'un cristal de l'End relevée sur BDS 1.26.66.1 : centre (3,5 ; 61 ; 0,5), rayon 6, deux blocs
    /// détruits (le feu en (0, 61, 3), une torche en (1, 62, 0)).
    #[test]
    fn block_explosion_matches_bds() {
        fn float(out: &mut Vec<u8>, name: &str, value: f32) {
            out.push(5);
            out.push(name.len() as u8);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&value.to_le_bytes());
        }
        let mut expected = vec![0xd4, 0x1f];
        for (name, value) in [
            ("originX", 3.5),
            ("originY", 61.0),
            ("originZ", 0.5),
            ("pos0x", 0.0),
            ("pos0y", 61.0),
            ("pos0z", 3.0),
            ("pos1x", 1.0),
            ("pos1y", 62.0),
            ("pos1z", 0.0),
            ("radius", 6.0),
        ] {
            float(&mut expected, name, value);
        }
        expected.extend_from_slice(b"\x03\x04size\x04\x00");
        let event =
            LevelEventGeneric::block_explosion([3.5, 61.0, 0.5], 6.0, &[[0, 61, 3], [1, 62, 0]]);
        assert_eq!(event.encode(), expected);
    }

    /// Au-delà de dix blocs, `pos10x` passe avant `pos1x`, comme dans le `CompoundTag` de BDS.
    #[test]
    fn block_explosion_keys_follow_byte_order() {
        let blocks: Vec<[i32; 3]> = (0..11).map(|i| [i, 0, 0]).collect();
        let event = LevelEventGeneric::block_explosion([0.0; 3], 4.0, &blocks);
        let keys: Vec<&str> = event.data.keys().map(String::as_str).collect();
        let first = keys.iter().position(|k| *k == "pos10x").unwrap();
        assert!(first < keys.iter().position(|k| *k == "pos1x").unwrap());
    }
}

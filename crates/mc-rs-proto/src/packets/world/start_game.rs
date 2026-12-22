//! StartGame packet: world settings sent at login.

use super::GameRule;
use crate::io::ProtoWriter;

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

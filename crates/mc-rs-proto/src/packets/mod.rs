pub mod chunks;
pub mod combat;
pub mod commands;
pub mod dimension;
pub mod entity;
pub mod forms;
pub mod login;
pub mod maps;
pub mod options;
pub mod player;
pub mod presentation;
pub mod requests;
pub mod station;
pub mod telemetry;
pub mod tracking;
pub mod world;

/// Packet IDs for Minecraft Bedrock protocol version 924.
pub mod packet_id {
    pub const LOGIN: u32 = 0x01;
    pub const PLAY_STATUS: u32 = 0x02;
    pub const SERVER_TO_CLIENT_HANDSHAKE: u32 = 0x03;
    pub const CLIENT_TO_SERVER_HANDSHAKE: u32 = 0x04;
    pub const DISCONNECT: u32 = 0x05;
    pub const RESOURCE_PACKS_INFO: u32 = 0x06;
    pub const RESOURCE_PACK_STACK: u32 = 0x07;
    pub const RESOURCE_PACK_CLIENT_RESPONSE: u32 = 0x08;
    pub const RESOURCE_PACK_DATA_INFO: u32 = 0x52;
    pub const RESOURCE_PACK_CHUNK_DATA: u32 = 0x53;
    pub const RESOURCE_PACK_CHUNK_REQUEST: u32 = 0x54;
    pub const MODAL_FORM_REQUEST: u32 = 0x64;
    pub const MODAL_FORM_RESPONSE: u32 = 0x65;
    pub const TEXT: u32 = 0x09;
    pub const SET_TIME: u32 = 0x0A;
    pub const START_GAME: u32 = 0x0B;
    pub const ADD_PLAYER: u32 = 0x0C;
    pub const ADD_ACTOR: u32 = 0x0D;
    pub const REMOVE_ACTOR: u32 = 0x0E;
    pub const ADD_ITEM_ACTOR: u32 = 0x0F;
    pub const TAKE_ITEM_ACTOR: u32 = 0x11;
    pub const MOVE_ACTOR_ABSOLUTE: u32 = 0x12;
    pub const MOVE_ACTOR_DELTA: u32 = 0x6F;
    pub const UPDATE_BLOCK_SYNCED: u32 = 0x6E;
    pub const MOVE_PLAYER: u32 = 0x13;
    pub const CORRECT_PLAYER_MOVE_PREDICTION: u32 = 161;
    pub const UPDATE_BLOCK: u32 = 0x15;
    pub const UPDATE_ATTRIBUTES: u32 = 0x1D;
    pub const MOB_EFFECT: u32 = 0x1C;
    pub const BLOCK_ACTOR_DATA: u32 = 0x38;
    pub const INVENTORY_TRANSACTION: u32 = 0x1E;
    pub const SET_ACTOR_DATA: u32 = 0x27;
    pub const SET_ACTOR_MOTION: u32 = 0x28;
    pub const SET_PLAYER_GAME_TYPE: u32 = 0x3E;
    pub const CHANGE_DIMENSION: u32 = 0x3D;
    pub const SHOW_CREDITS: u32 = 0x4B;
    pub const SET_SPAWN_POSITION: u32 = 0x2B;
    pub const CRAFTING_DATA: u32 = 0x34;
    pub const LEVEL_CHUNK: u32 = 0x3A;
    pub const SET_DIFFICULTY: u32 = 0x3C;
    /// gophertunnel `IDSetCommandsEnabled` = 59 (un booléen).
    pub const SET_COMMANDS_ENABLED: u32 = 0x3B;
    /// gophertunnel `IDSetHealth` = 42 (un VarInt32).
    pub const SET_HEALTH: u32 = 0x2A;
    pub const PLAYER_LIST: u32 = 0x3F;
    pub const CLIENTBOUND_MAP_ITEM_DATA: u32 = 0x43;
    pub const MAP_INFO_REQUEST: u32 = 0x44;
    pub const MAP_CREATE_LOCKED_COPY: u32 = 0x83;
    pub const REQUEST_CHUNK_RADIUS: u32 = 0x45;
    pub const CHUNK_RADIUS_UPDATED: u32 = 0x46;
    pub const AVAILABLE_ACTOR_IDENTIFIERS: u32 = 0x77;
    pub const NETWORK_CHUNK_PUBLISHER_UPDATE: u32 = 0x79;
    pub const BIOME_DEFINITION_LIST: u32 = 0x7A;
    pub const NETWORK_SETTINGS: u32 = 0x8F;
    pub const PLAYER_AUTH_INPUT: u32 = 0x90;
    pub const PLAYER_ACTION: u32 = 0x24;
    pub const CREATIVE_CONTENT: u32 = 0x91;
    pub const UPDATE_ABILITIES: u32 = 0xBB;
    pub const UPDATE_ADVENTURE_SETTINGS: u32 = 0xBC;
    pub const EMOTE_LIST: u32 = 0x98;
    pub const SET_LOCAL_PLAYER_AS_INITIALIZED: u32 = 0x71;
    pub const REQUEST_NETWORK_SETTINGS: u32 = 0xC1;
    pub const ITEM_REGISTRY: u32 = 0xA2;
    pub const SYNC_ACTOR_PROPERTY: u32 = 0xA5;
    pub const AVAILABLE_COMMANDS: u32 = 0x4C;
    pub const COMMAND_REQUEST: u32 = 0x4D;
    pub const COMMAND_BLOCK_UPDATE: u32 = 0x4E;
    pub const COMMAND_OUTPUT: u32 = 0x4F;
    pub const TRANSFER: u32 = 0x55;
    pub const SET_TITLE: u32 = 0x58;
    pub const MOB_EQUIPMENT: u32 = 0x1F;
    pub const MOB_ARMOR_EQUIPMENT: u32 = 0x20;
    pub const INVENTORY_CONTENT: u32 = 0x31;
    pub const INVENTORY_SLOT: u32 = 0x32;
    pub const LEVEL_EVENT: u32 = 0x19;
    pub const INTERACT: u32 = 0x21;
    pub const LEVEL_SOUND_EVENT: u32 = 0x7B;
    pub const LECTERN_UPDATE: u32 = 0x7D;
    pub const BOOK_EDIT: u32 = 0x61;
    pub const ANIMATE: u32 = 0x2C;
    pub const CONTAINER_OPEN: u32 = 0x2E;
    pub const CONTAINER_CLOSE: u32 = 0x2F;
    pub const CONTAINER_SET_DATA: u32 = 0x33;
    pub const BLOCK_EVENT: u32 = 0x1A;
    pub const PLAYER_ENCHANT_OPTIONS: u32 = 0x92;
    pub const PLAYER_TOGGLE_CRAFTER_SLOT_REQUEST: u32 = 0x132;
    pub const ITEM_STACK_REQUEST: u32 = 0x93;
    pub const ITEM_STACK_RESPONSE: u32 = 0x94;
    pub const PLAYER_ARMOR_DAMAGE: u32 = 0x95;
    pub const SERVERBOUND_LOADING_SCREEN: u32 = 0x138;
    // Visuels
    pub const SPAWN_PARTICLE_EFFECT: u32 = 0x76;
    pub const BOSS_EVENT: u32 = 0x4A;
    pub const SET_ACTOR_LINK: u32 = 0x29;
    // Entity events (hurt, death, etc.)
    pub const ACTOR_EVENT: u32 = 0x1B;
    pub const RESPAWN: u32 = 0x2D;
    pub const GAME_RULES_CHANGED: u32 = 0x48;
    pub const PLAY_SOUND: u32 = 0x56;
    pub const STOP_SOUND: u32 = 0x57;
    /// Changement d'un son lancé avec une poignée (arrêt, volume, fondu…) : 348 depuis 1001
    /// (`MinecraftPacketIds.json`, gophertunnel `IDClientboundUpdateSoundData`, CloudburstProtocol `Bedrock_v1001`).
    pub const CLIENTBOUND_UPDATE_SOUND_DATA: u32 = 0x15C;
    /// Disque qui commence dans un juke-box : 352 depuis 2193 (`MinecraftPacketIds.json`, gophertunnel
    /// `IDRecordStarted`, CloudburstProtocol `Bedrock_v2193`).
    pub const RECORD_STARTED: u32 = 0x160;
    /// Options d'affichage du four choisies par le joueur (2193, C→S et S→C ;
    /// gophertunnel `IDSetPlayerFurnaceOptions`, Cloudburst ID 351).
    pub const SET_PLAYER_FURNACE_OPTIONS: u32 = 0x15F;
    /// Paquets relevés chez BDS 1.26.70.3 et ajoutés avec le chantier « Paquets restants » (schéma
    /// `MinecraftPacketIds.json`, tag `v1.26.70`).
    pub const SET_LAST_HURT_BY: u32 = 0x60;
    pub const CLIENT_CACHE_STATUS: u32 = 0x81;
    pub const POSITION_TRACKING_DB_SERVER_BROADCAST: u32 = 0x99;
    pub const POSITION_TRACKING_DB_CLIENT_REQUEST: u32 = 0x9A;
    pub const SET_PLAYER_INVENTORY_OPTIONS: u32 = 0x133;
    pub const CONTAINER_REGISTRY_CLEANUP: u32 = 0x13D;
    pub const PLAYER_LOCATION: u32 = 0x146;
    /// Paquets C→S ajoutés en 2225 (schéma `MinecraftPacketIds.json`,
    /// gophertunnel `packet/id.go`, CloudburstProtocol `Bedrock_v2225`) :
    /// recette choisie dans le tailleur de pierre (354), annulation de
    /// matchmaking (356), début et fin de glisser-déposer du curseur (358),
    /// enregistrement de contenu audio signé (360).
    pub const SERVERBOUND_STONECUTTER_SET_RECIPE: u32 = 0x162;
    pub const SERVERBOUND_MATCHMAKING_CANCEL: u32 = 0x164;
    pub const SERVERBOUND_CURSOR_ITEM_DRAG: u32 = 0x166;
    pub const SERVERBOUND_REGISTER_AUDIO_CONTENT: u32 = 0x168;
    /// Paquets reçus du client ajoutés en 2259 (schéma `MinecraftPacketIds.json`,
    /// CloudburstProtocol `Bedrock_v2259`) : chat signé par le service de Mojang (361,
    /// seulement sur un serveur qui l'annonce dans StartGame), lecture de musique en ligne
    /// (362), armure masquée (364), fermeture d'un conteneur virtuel (367).
    pub const CHAT: u32 = 0x169;
    pub const SERVERBOUND_REQUEST_ONLINE_MUSIC_PLAYBACK: u32 = 0x16A;
    pub const PLAYER_TOGGLE_ARMOR_VISIBILITY_REQUEST: u32 = 0x16C;
    pub const VIRTUAL_CONTAINER_CLOSE: u32 = 0x16F;
    /// Garnitures d'armure (gophertunnel `IDTrimData` = 302).
    pub const TRIM_DATA: u32 = 0x12E;
    /// Ouverture de l'éditeur d'un panneau (PMMP `ProtocolInfo::OPEN_SIGN_PACKET`, gophertunnel `IDOpenSign` = 303).
    pub const OPEN_SIGN: u32 = 0x12F;
    /// Structures jigsaw (gophertunnel `IDJigsawStructureData` = 313).
    pub const JIGSAW_STRUCTURE_DATA: u32 = 0x139;
    /// Formes de blocs (gophertunnel `IDVoxelShapes` = 337).
    pub const VOXEL_SHAPES: u32 = 0x151;
    /// Écran de commerce d'un villageois (gophertunnel `IDUpdateTrade`).
    pub const UPDATE_TRADE: u32 = 0x50;
    pub const UPDATE_EQUIP: u32 = 0x51;
    /// Tableau (gophertunnel `IDAddPainting`).
    pub const ADD_PAINTING: u32 = 0x16;
    /// Message de l'écran de mort (gophertunnel `IDDeathInfo` = 189, PMMP `DeathInfoPacket`).
    pub const DEATH_INFO: u32 = 0xBD;
    /// Début du temps de recharge d'un objet (gophertunnel `IDClientStartItemCooldown` = 176,
    /// PMMP `PlayerStartItemCooldownPacket`).
    pub const PLAYER_START_ITEM_COOLDOWN: u32 = 0xB0;
    /// gophertunnel `IDCompletedUsingItem` = 142, PMMP `COMPLETED_USING_ITEM_PACKET`.
    pub const COMPLETED_USING_ITEM: u32 = 0x8E;
    pub const SYNC_WORLD_CLOCKS: u32 = 0x158;
    /// Paquets des commandes (identifiants `[cereal:packet]` des schémas Mojang 1.26.66) :
    /// réponse d'une commande (79), mise à jour d'une énumération dynamique (114), tableau des scores
    /// (106, 107, 108, 112), caméra (159 secousse, 300 instruction), animation d'entité (158),
    /// dialogue de PNJ (169), brouillard (160), interface (308), verrous d'entrée (196), schéma de
    /// contrôle (327), recettes débloquées (199), toast (186), offre de boutique (91), aide à la visée
    /// (316).
    pub const UPDATE_SOFT_ENUM: u32 = 114;
    pub const REMOVE_OBJECTIVE: u32 = 106;
    pub const SET_DISPLAY_OBJECTIVE: u32 = 107;
    pub const SET_SCORE: u32 = 108;
    pub const SET_SCOREBOARD_IDENTITY: u32 = 112;
    pub const CAMERA_SHAKE: u32 = 159;
    pub const CAMERA_INSTRUCTION: u32 = 300;
    pub const ANIMATE_ENTITY: u32 = 158;
    pub const NPC_DIALOGUE: u32 = 169;
    pub const PLAYER_FOG: u32 = 160;
    pub const SET_HUD: u32 = 308;
    pub const UPDATE_CLIENT_INPUT_LOCKS: u32 = 196;
    pub const CLIENTBOUND_CONTROL_SCHEME_SET: u32 = 327;
    pub const UNLOCKED_RECIPES: u32 = 199;
    pub const TOAST_REQUEST: u32 = 186;
    pub const SHOW_STORE_OFFER: u32 = 91;
    pub const CAMERA_AIM_ASSIST: u32 = 316;
    pub const UPDATE_PLAYER_GAME_TYPE: u32 = 151;
    pub const LEVEL_EVENT_GENERIC: u32 = 124;
    /// Mojang `LegacyTelemetryEventPacket` (`[cereal:packet]` 65), le paquet `Event` de gophertunnel.
    pub const LEGACY_TELEMETRY_EVENT: u32 = 65;
    /// Mojang `OnScreenTextureAnimationPacket` (`[cereal:packet]` 130).
    pub const ON_SCREEN_TEXTURE_ANIMATION: u32 = 130;
    /// Mojang `UpdateSubChunkBlocksPacket` (`[cereal:packet]` 172).
    pub const UPDATE_SUB_CHUNK_BLOCKS: u32 = 172;
    /// Mojang `SubChunkPacket` (`[cereal:packet]` 174).
    pub const SUB_CHUNK: u32 = 174;
    /// Mojang `SubChunkRequestPacket` (`[cereal:packet]` 175).
    pub const SUB_CHUNK_REQUEST: u32 = 175;
    pub const SET_DEFAULT_GAME_TYPE: u32 = 105;
    /// Mojang `CameraPresetsPacket` (`[cereal:packet]` 198).
    pub const CAMERA_PRESETS: u32 = 198;
    /// Demandes du client (`packets::requests`), identifiants de `MinecraftPacketIds.json` 1.26.70.
    pub const BLOCK_PICK_REQUEST: u32 = 34;
    pub const ACTOR_PICK_REQUEST: u32 = 35;
    pub const SETTINGS_COMMAND: u32 = 140;
    pub const EMOTE: u32 = 138;
    pub const GUI_DATA_PICK_ITEM: u32 = 54;
    pub const REQUEST_ABILITY: u32 = 184;
    pub const REQUEST_PERMISSIONS: u32 = 185;
    /// Mojang `PlayerHotbar` (48) : case de barre sélectionnée par le serveur.
    pub const PLAYER_HOTBAR: u32 = 48;
    /// Mojang `CameraAimAssistPresets` (320) : catégories de visée assistée vanilla.
    pub const CAMERA_AIM_ASSIST_PRESETS: u32 = 320;
    /// Mojang `CurrentStructureFeaturePacket` (314) : structure où se trouve le joueur (chaîne).
    pub const CURRENT_STRUCTURE_FEATURE: u32 = 314;
    /// `CameraSpline` (338) : absent de `MinecraftPacketIds.json` 1.26.70, identifiant de gophertunnel
    /// (`IDCameraSpline`) et des captures de BDS 1.26.70.3, qui l'envoie vide à la connexion.
    pub const CAMERA_SPLINE: u32 = 338;
}

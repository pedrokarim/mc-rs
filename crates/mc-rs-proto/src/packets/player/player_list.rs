//! PlayerList with the skins, and AddPlayer.

use super::*;

// ── PlayerList (S→C, 0x3F) ──

/// Skin sérialisé wire-format Bedrock (protocol 944+). Port partiel de PMMP
/// `SerializedSkin.php` — couvre les champs minimum nécessaires pour qu'un
/// client affiche correctement le joueur. Si `Default` est utilisé, le client
/// voit un Steve transparent (texture 64x64 RGBA tout-à-zéro).
#[derive(Debug, Clone)]
pub struct SerializedSkin {
    pub skin_id: String,
    /// Identifiant PlayFab du joueur. Hors du skin sur le réseau depuis 2225 :
    /// écrit par l'entrée de PlayerList, pas par `write_serialized_skin`.
    pub play_fab_id: String,
    pub skin_resource_patch: String,
    pub skin_width: u32,
    pub skin_height: u32,
    pub skin_data: Vec<u8>,
    pub cape_width: u32,
    pub cape_height: u32,
    pub cape_data: Vec<u8>,
    pub geometry_data: String,
    pub geometry_data_engine_version: String,
    pub animation_data: String,
    pub cape_id: String,
    pub full_skin_id: String,
    pub arm_size: String,
    pub skin_color: String,
    pub premium: bool,
    pub persona: bool,
    pub persona_cape_on_classic: bool,
    pub primary_user: bool,
    /// Hash d'apparence calculé par le client (claim `ProfileHash` du login,
    /// protocole 2168), clé de cache des images de profil.
    pub profile_hash: String,
}

impl Default for SerializedSkin {
    fn default() -> Self {
        Self {
            skin_id: "Custom".to_string(),
            play_fab_id: String::new(),
            skin_resource_patch: "{\"geometry\":{\"default\":\"geometry.humanoid.custom\"}}"
                .to_string(),
            skin_width: 64,
            skin_height: 64,
            skin_data: vec![0u8; 64 * 64 * 4],
            cape_width: 0,
            cape_height: 0,
            cape_data: Vec::new(),
            geometry_data: String::new(),
            geometry_data_engine_version: String::new(),
            animation_data: String::new(),
            cape_id: String::new(),
            full_skin_id: String::new(),
            arm_size: String::new(),
            skin_color: String::new(),
            premium: false,
            persona: false,
            persona_cape_on_classic: false,
            primary_user: false,
            profile_hash: String::new(),
        }
    }
}

pub struct PlayerListAdd {
    pub uuid: [u8; 16],
    pub entity_id: i64, // varint64 (actor unique ID)
    pub username: String,
    pub xuid: String,
    pub platform_chat_id: String,
    pub build_platform: i32, // i32_le
    pub skin: SerializedSkin,
    pub is_teacher: bool,
    pub is_host: bool,
    pub is_subclient: bool,
    /// Couleur du joueur dans la liste, ARGB.
    pub colour: u32,
}

pub struct PlayerList {
    pub action: u8, // 0 = add, 1 = remove
    pub entries: Vec<PlayerListAdd>,
}

impl PlayerListAdd {
    /// `BuildPlatform::Unknown`. Le champ est une énumération « Enum-as-Value »
    /// dont 0 ne fait pas partie (valeurs 1 à 15 et -1). Réf : schéma
    /// `BuildPlatform.json`, PMMP `PlayerListEntry::createAdditionEntry`,
    /// dragonfly `session_list.go` (`protocol.DeviceUnknown`).
    pub const BUILD_PLATFORM_UNKNOWN: i32 = -1;

    /// Plateforme annoncée à partir du `DeviceOS` du login : la valeur elle-même si l'énumération
    /// `BuildPlatform.json` 1.26.70 la contient, sinon `Unknown`. Le client refuse une valeur hors liste
    /// (écran « Block »), et `DeviceOS` en a d'autres (7 Windows 10 chez gophertunnel).
    pub fn build_platform(device_os: i64) -> i32 {
        match device_os {
            1..=4 | 8 | 9 | 11..=13 | 15 => device_os as i32,
            _ => Self::BUILD_PLATFORM_UNKNOWN,
        }
    }
}

impl PlayerList {
    pub const ACTION_ADD: u8 = 0;
    pub const ACTION_REMOVE: u8 = 1;

    /// Protocole 2168 : plus d'octet d'action global ni de liste finale de
    /// booléens « skin vérifiée ». Chaque entrée est une variante taguée :
    /// index de variante (VarUInt32, Remove = 0, Add = 1) puis octet d'action
    /// legacy (Add = 0, Remove = 1), les deux numérotations sont inversées.
    /// Réf : gophertunnel `player.go` `playerListAction`, CloudburstProtocol
    /// `PlayerListSerializer_v2168`, schéma `PlayerListPacketPayload.json`.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(256);
        w.write_var_u32(self.entries.len() as u32);
        for entry in &self.entries {
            if self.action == Self::ACTION_ADD {
                w.write_var_u32(1); // variante Add
                w.write_u8(Self::ACTION_ADD);
                w.write_uuid(&entry.uuid);
                w.write_var_i64(entry.entity_id);
                w.write_string(&entry.username);
                w.write_string(&entry.xuid);
                // Protocole 2225 : l'identifiant PlayFab passe du skin à
                // l'entrée, après le XUID (schéma `PlayerListAddEntry.json`,
                // ordinal 5 ; gophertunnel `PlayerListEntry.PlayFabID` ;
                // CloudburstProtocol `PlayerListSerializer_v2225`).
                w.write_string(&entry.skin.play_fab_id);
                w.write_string(&entry.platform_chat_id);
                w.write_i32_le(entry.build_platform);
                write_serialized_skin(&mut w, &entry.skin);
                w.write_bool(entry.is_teacher);
                w.write_bool(entry.is_host);
                w.write_bool(entry.is_subclient);
                // Couleur du joueur, ARGB.
                w.write_u32_le(entry.colour);
            } else {
                w.write_var_u32(0); // variante Remove
                w.write_u8(Self::ACTION_REMOVE);
                w.write_uuid(&entry.uuid);
            }
        }
        w.into_bytes()
    }
}

/// Couleur de peau du claim de login (`"#rrggbb"` ou `"#aarrggbb"`) vers
/// l'entier ARGB du protocole 2168. CloudburstProtocol écrit
/// `Color.getRGB()` (0xAARRGGBB) en little-endian ; toute valeur illisible
/// (le défaut Steve `"#0"`) donne 0.
pub(super) fn skin_color_argb(color: &str) -> i32 {
    let hex = color.strip_prefix('#').unwrap_or(color);
    let value = match hex.len() {
        6 => u32::from_str_radix(hex, 16).map(|rgb| 0xFF00_0000 | rgb),
        8 => u32::from_str_radix(hex, 16),
        _ => return 0,
    };
    value.map(|argb| argb as i32).unwrap_or(0)
}

/// Largest side of a skin image: `Width` and `Height` of `SkinImage.json` are at most 4096.
pub const SKIN_IMAGE_MAX_SIDE: u32 = 4096;

/// Whether an RGBA image may go out in a skin: `ImageBytes` holds exactly `Width` × `Height` × 4 bytes, each side at
/// most 4096. The size rule is the runtime constraint of the skin, the cape and each animation frame in the Mojang
/// schemas of 1.26.71 (`SerializedSkin.json`, `AnimatedImageData.json`); the real client enforces it and shows the
/// « Block » screen otherwise. The empty 0 × 0 image fits.
pub fn skin_image_fits(width: u32, height: u32, bytes: &[u8]) -> bool {
    width <= SKIN_IMAGE_MAX_SIDE
        && height <= SKIN_IMAGE_MAX_SIDE
        && u64::from(width) * u64::from(height) * 4 == bytes.len() as u64
}

/// Writes a `SkinImage`. An image that does not fit goes out as the empty 0 × 0 image, the one BDS 1.26.70.3 sends
/// for a player under `disable-custom-skins` (`reglages-serveur/skins`), so the packet stays acceptable to the client.
pub(super) fn write_skin_image(w: &mut ProtoWriter, width: u32, height: u32, bytes: &[u8]) {
    if skin_image_fits(width, height, bytes) {
        w.write_u32_le(width);
        w.write_u32_le(height);
        w.write_byte_array(bytes);
    } else {
        w.write_u32_le(0);
        w.write_u32_le(0);
        w.write_byte_array(&[]);
    }
}

/// SerializedSkin, protocole 2169 : compteurs d'animations, de pièces persona
/// et de teintes en VarUInt32, taille de bras en u8, couleur en i32 ARGB, puis
/// drapeau de confiance (chaîne `"true"`/`"false"`, déplacé depuis PlayerList)
/// et hash de profil. Réf : schéma `SerializedSkin.json` (ordinaux 0 à 21),
/// CloudburstProtocol `BedrockCodecHelper_v2168` `writeSkin`, gophertunnel
/// `skin.go`.
pub(super) fn write_serialized_skin(w: &mut ProtoWriter, skin: &SerializedSkin) {
    w.write_string(&skin.skin_id);
    // Plus d'identifiant PlayFab ici depuis 2225 : il est écrit par l'entrée
    // de PlayerList (CloudburstProtocol `BedrockCodecHelper_v2225::writeSkin`).
    w.write_string(&skin.skin_resource_patch);
    write_skin_image(w, skin.skin_width, skin.skin_height, &skin.skin_data);

    // Animations: none. Their frames would follow the same image rule (`AnimatedImageData.json`).
    w.write_var_u32(0);

    write_skin_image(w, skin.cape_width, skin.cape_height, &skin.cape_data);

    // GeometryData est un `Json::Value` : le client rejette le paquet si la
    // chaîne n'est pas du JSON valide, et la chaîne vide n'en est pas.
    // dragonfly `skinToProtocol` envoie `{}` dans ce cas, et la version
    // courante du jeu comme version moteur de la géométrie.
    w.write_string(if skin.geometry_data.is_empty() {
        "{}"
    } else {
        &skin.geometry_data
    });
    w.write_string(if skin.geometry_data_engine_version.is_empty() {
        crate::MINECRAFT_VERSION
    } else {
        &skin.geometry_data_engine_version
    });
    w.write_string(&skin.animation_data);

    w.write_string(&skin.cape_id);
    w.write_string(&skin.full_skin_id);
    // persona::ArmSize : 0 = Slim, 1 = Wide.
    w.write_u8(if skin.arm_size.eq_ignore_ascii_case("slim") {
        0
    } else {
        1
    });
    w.write_i32_le(skin_color_argb(&skin.skin_color));

    // Pièces persona et teintes : aucune.
    w.write_var_u32(0);
    w.write_var_u32(0);

    w.write_bool(skin.premium);
    w.write_bool(skin.persona);
    w.write_bool(skin.persona_cape_on_classic);
    w.write_bool(skin.primary_user);
    w.write_bool(false); // overrides player appearance

    // TrustedSkinFlag : énumération écrite en chaîne (schéma
    // `TrustedSkinFlag.json` : « Unset », « False », « True »). BDS 1.26.66.1
    // l'écrit en minuscules (`false` relevé dans son PlayerList, capture du
    // 2026-12-04), contrairement à gophertunnel (`True`) : on suit BDS.
    w.write_string("true");
    w.write_string(&skin.profile_hash);
}

// ── AddPlayer (S→C, 0x0C) ──

pub struct AddPlayer {
    pub uuid: [u8; 16],
    pub username: String,
    pub runtime_entity_id: u64,
    pub platform_chat_id: String,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub pitch: f32,
    pub yaw: f32,
    pub head_yaw: f32,
    pub gamemode: i32,
    pub entity_unique_id: i64,
    pub permission_level: u8,
    pub command_permission: u8,
    /// Plateforme du joueur, même énumération que dans PlayerList.
    pub build_platform: i32,
    /// `player_metadata` à l'état du joueur, plus `add_player_extra_metadata`.
    pub metadata: Vec<(u32, u32, MetadataValue)>,
}

impl AddPlayer {
    /// Réf : schéma `AddPlayerPacketPayload.json`, gophertunnel
    /// `packet/add_player.go`, PMMP `AddPlayerPacket` + `Human::sendSpawnPacket`.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(512);
        w.write_uuid(&self.uuid);
        w.write_string(&self.username);
        w.write_var_u64(self.runtime_entity_id);
        w.write_string(&self.platform_chat_id);
        // Position
        w.write_f32_le(self.position[0]);
        w.write_f32_le(self.position[1]);
        w.write_f32_le(self.position[2]);
        // Velocity
        w.write_f32_le(self.velocity[0]);
        w.write_f32_le(self.velocity[1]);
        w.write_f32_le(self.velocity[2]);
        // Rotation
        w.write_f32_le(self.pitch);
        w.write_f32_le(self.yaw);
        w.write_f32_le(self.head_yaw);
        // Item tenu : NetworkItemStackDescriptor depuis 2168, sans net id
        // (changelog Mojang 2168, `getStrippedNetworkItem`).
        ItemStackWrapper::air().encode_descriptor(&mut w);
        w.write_var_i32(self.gamemode);
        // Métadonnées complètes, comme BDS et PMMP `Human::sendSpawnPacket` : sans drapeaux, le client
        // n'affichait ni nom ni gravité pour les autres joueurs.
        write_actor_metadata(&mut w, &self.metadata);
        // PropertySyncData (entiers, flottants) : vide.
        w.write_var_u32(0);
        w.write_var_u32(0);
        // AbilitiesData : identifiant, permissions joueur puis commandes.
        w.write_i64_le(self.entity_unique_id);
        w.write_u8(self.permission_level);
        w.write_u8(self.command_permission);
        // Une couche de base, capacités toutes définies et fausses, vitesses
        // nulles, comme PMMP `Human::sendSpawnPacket`.
        w.write_var_u32(1);
        w.write_u16_le(1); // layer type = Base
        w.write_u32_le(ability::ALL);
        w.write_u32_le(0);
        w.write_f32_le(0.0); // fly speed
        w.write_f32_le(0.0); // vertical fly speed
        w.write_f32_le(0.0); // walk speed
        w.write_var_u32(0); // entity links : aucun
                            // Protocole 2225 : « Passenger Block Data » optionnel (joueur assis sur
                            // un bloc), absent. Schéma `AddPlayerPacketPayload.json` (ordinal 14),
                            // gophertunnel `PassengerOfBlock`, CloudburstProtocol
                            // `AddPlayerSerializer_v2225`.
        w.write_bool(false);
        w.write_string(""); // device_id
                            // Build Platform : même énumération que dans PlayerList.
        w.write_i32_le(self.build_platform);
        w.into_bytes()
    }
}

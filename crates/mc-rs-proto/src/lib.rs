pub mod batch;
pub mod codec;
pub mod io;
pub mod packets;

/// Version du protocole réseau Bedrock supportée (Bedrock 1.26.60 à 1.26.66, r/26_u6).
///
/// Source : `.reference/bedrock-protocol-docs`, tags `v1.26.60` à `v1.26.66`
/// (`x-protocol-version` des schémas JSON, identiques entre ces tags).
/// Seule source de vérité côté serveur et simulateur : ne jamais recopier la valeur en dur.
pub const CURRENT_PROTOCOL: i32 = 2225;

/// Version Minecraft correspondant à [`CURRENT_PROTOCOL`] (MOTD, version du serveur dans StartGame) :
/// la dernière release de ce protocole, celle qu'annonce BDS 1.26.66.1 dans son StartGame.
pub const MINECRAFT_VERSION: &str = "1.26.66";

/// Version de base du jeu annoncée dans StartGame et ResourcePackStack : `*`
/// demande au client les comportements de sa propre version, comme BDS
/// 1.26.52.3 (`dev-docs/34-BDS-RETRO-INGENIERIE.md`).
pub const BASE_GAME_VERSION: &str = "*";

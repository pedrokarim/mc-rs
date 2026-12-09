pub mod batch;
pub mod codec;
pub mod io;
pub mod packets;

/// Version du protocole réseau Bedrock supportée (Bedrock 1.26.70, r/26_u7).
///
/// Source : `.reference/bedrock-protocol-docs`, tag `v1.26.70` (`x-protocol-version` des schémas
/// JSON), recoupé avec gophertunnel `v1.64.0` et CloudburstProtocol `Bedrock_v2259`.
/// Seule source de vérité côté serveur et simulateur : ne jamais recopier la valeur en dur.
pub const CURRENT_PROTOCOL: i32 = 2259;

/// Version Minecraft correspondant à [`CURRENT_PROTOCOL`] (MOTD, version du serveur dans StartGame) :
/// la dernière release de ce protocole, celle qu'annonce BDS 1.26.70.3 dans son StartGame.
pub const MINECRAFT_VERSION: &str = "1.26.70";

/// Version de base du jeu annoncée dans StartGame et ResourcePackStack : `*`
/// demande au client les comportements de sa propre version, comme BDS
/// 1.26.52.3 (`dev-docs/34-BDS-RETRO-INGENIERIE.md`).
pub const BASE_GAME_VERSION: &str = "*";

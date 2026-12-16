//! Paquets de pure donnée repris tels quels de BDS 1.26.70.3
//! (`data/bds_packets/`, extraits de sa capture par
//! `scripts/import_bds_packets.py` ; provenance et SHA-256 dans
//! `manifest.json` ; méthode : `dev-docs/34-BDS-RETRO-INGENIERIE.md`).
//!
//! Ils ne contiennent que des définitions du jeu, sans identifiant propre au
//! serveur. Le client 1.26.50+ exige JigsawStructureData : sans lui, il se
//! déconnecte avec `MissingStructureData` (écran « Boat »,
//! `InitialConnection-148`). BDS les envoie juste avant StartGame.

/// Structures jigsaw du jeu (camps abandonnés, villages…), NBT réseau.
pub const JIGSAW_STRUCTURE_DATA: &[u8] =
    include_bytes!("../data/bds_packets/jigsaw_structure_data.bin");

/// Catégories de visée assistée vanilla (seau, main vide, outils…), envoyées par BDS entre CameraPresets et
/// CameraSpline.
pub const CAMERA_AIM_ASSIST_PRESETS: &[u8] =
    include_bytes!("../data/bds_packets/camera_aim_assist_presets.bin");

/// Registre des objets (2 109 objets, leurs identifiants et composants), dans l'ordre de BDS, identique dans
/// toutes ses captures.
pub const ITEM_REGISTRY: &[u8] = include_bytes!("../data/bds_packets/item_registry.bin");

/// Table des formes de blocs vanilla (dalles, murets, escaliers…).
pub const VOXEL_SHAPES: &[u8] = include_bytes!("../data/bds_packets/voxel_shapes.bin");

/// Définitions des biomes vanilla (BiomeDefinitionList complète, 7 667 octets), envoyées par BDS
/// entre GameRulesChanged et AvailableActorIdentifiers. Une liste vide fait refuser les chunks au
/// client (écran « Block ») ; la liste de BDS est celle que le client accepte de lui.
pub const BIOME_DEFINITION_LIST: &[u8] =
    include_bytes!("../data/bds_packets/biome_definition_list.bin");

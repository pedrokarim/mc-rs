//! SetActorData, its metadata values and the entity flags.

use super::*;

// ── SetActorData (S→C, 0x27) ──

pub struct SetActorData {
    pub runtime_entity_id: u64,
    pub metadata: Vec<(u32, u32, MetadataValue)>, // (key, type, value)
    pub tick: u64, // PlayerInputTick: a 0 is set at send time (mc-rs-server connection/input_tick.rs)
}

#[derive(Clone, Debug, PartialEq)]
pub enum MetadataValue {
    Byte(u8),
    Short(i16),
    Int(i32),
    Float(f32),
    String(String),
    Long(i64),
    /// Vecteur (type 8, trois f32 LE) : décalage de siège (gophertunnel
    /// `EntityDataTypeVec3`, BDS 1.26.52.3 `SeatOffset`).
    Vec3([f32; 3]),
    /// Position de bloc (type 6 `Pos` du schéma `DataItemPosPayload` : 3 × VarInt32).
    Pos([i32; 3]),
    /// Compound NBT (type 5), déjà encodé en NBT réseau, racine comprise (gophertunnel `EntityMetadata` :
    /// `NBT(&v, nbt.NetworkLittleEndian)`).
    Compound(Vec<u8>),
}

pub(super) fn write_actor_metadata(w: &mut ProtoWriter, metadata: &[(u32, u32, MetadataValue)]) {
    w.write_var_u32(metadata.len() as u32);
    let mut ordered = metadata.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|(key, _, _)| *key);
    for (key, data_type, value) in ordered {
        w.write_var_u32(*key);
        // Protocole 2168 : index de variante Cereal puis champ `Type` de la
        // charge utile, même valeur sur un octet (gophertunnel `writer.go`
        // `EntityMetadata`, CloudburstProtocol `BedrockCodecHelper_v2168`).
        w.write_var_u32(*data_type);
        w.write_u8(*data_type as u8);
        match value {
            MetadataValue::Byte(v) => w.write_u8(*v),
            MetadataValue::Short(v) => w.write_i16_le(*v),
            MetadataValue::Int(v) => w.write_var_i32(*v),
            MetadataValue::Float(v) => w.write_f32_le(*v),
            MetadataValue::String(v) => w.write_string(v),
            MetadataValue::Long(v) => w.write_var_i64(*v),
            MetadataValue::Vec3(v) => {
                w.write_f32_le(v[0]);
                w.write_f32_le(v[1]);
                w.write_f32_le(v[2]);
            }
            MetadataValue::Pos(p) => {
                w.write_var_i32(p[0]);
                w.write_var_i32(p[1]);
                w.write_var_i32(p[2]);
            }
            MetadataValue::Compound(nbt) => w.write_raw(nbt),
        }
    }
}

pub(super) fn angle_to_byte(angle: f32) -> u8 {
    let wrapped = angle.rem_euclid(360.0);
    ((wrapped * 256.0 / 360.0).round() as i32 & 0xFF) as u8
}

/// Entity metadata flag bits (from PMMP EntityMetadataFlags.php)
#[allow(dead_code)]
/// Entity metadata flag bits (from PMMP EntityMetadataFlags.php)
pub mod entity_flags {
    pub const ONFIRE: i64 = 1 << 0;
    pub const SNEAKING: i64 = 1 << 1;
    pub const RIDING: i64 = 1 << 2;
    pub const SPRINTING: i64 = 1 << 3;
    pub const USING_ITEM: i64 = 1 << 4;
    pub const INVISIBLE: i64 = 1 << 5; // PMMP INVISIBLE = 5
                                       // Animaux et montures : indices gophertunnel `EntityDataFlag*`, relevés sur
                                       // BDS 1.26.52.3 (laisse 30, apprivoisé 28, assis 24, sellé 8).
    pub const TEMPTED: i64 = 1 << 6;
    pub const IN_LOVE: i64 = 1 << 7;
    pub const SADDLED: i64 = 1 << 8;
    /// Creeper chargé (PMMP `EntityMetadataFlags::POWERED` = 9).
    pub const POWERED: i64 = 1 << 9;
    /// Creeper amorcé (PMMP `EntityMetadataFlags::IGNITED` = 10).
    pub const IGNITED: i64 = 1 << 10;
    pub const BABY: i64 = 1 << 11; // PMMP EntityMetadataFlags::BABY = 11
    pub const SITTING: i64 = 1 << 24;
    pub const ANGRY: i64 = 1 << 25;
    pub const INTERESTED: i64 = 1 << 26;
    /// Arbalète chargée (gophertunnel `EntityDataFlagCharged`).
    pub const CHARGED: i64 = 1 << 27;
    pub const TAMED: i64 = 1 << 28;
    pub const LEASHED: i64 = 1 << 30;
    pub const CHESTED: i64 = 1 << 36;
    pub const STANDING: i64 = 1 << 39;
    /// Sort en cours (évocateur), gophertunnel `EntityDataFlagCasting`.
    pub const CASTING: i64 = 1 << 42;
    /// Charge du vex (gophertunnel `EntityDataFlagCharging`, relevé sur BDS 1.26.70.3).
    pub const CHARGING: i64 = 1 << 43;
    pub const SHEARED: i64 = 1 << 31; // PMMP EntityMetadataFlags::SHEARED = 31
    pub const CAN_SHOW_NAMETAG: i64 = 1 << 14; // PMMP = 14 (was wrongly at bit 5!)
    pub const NO_AI: i64 = 1 << 16; // aka IMMOBILE — disables client physics
    pub const SILENT: i64 = 1 << 17; // no footstep/ambient sounds
    /// Araignée qui grimpe à un mur (relevé sur BDS 1.26.66.1 : levé au contact du mur, baissé au sommet).
    pub const WALLCLIMBING: i64 = 1 << 18;
    pub const CAN_CLIMB: i64 = 1 << 19;
    pub const CAN_FLY: i64 = 1 << 21;
    pub const RESTING: i64 = 1 << 23;
    pub const MOVING: i64 = 1 << 34; // PMMP EntityMetadataFlags::MOVING
    pub const BREATHING: i64 = 1 << 35; // NOT in water
    pub const HAS_COLLISION: i64 = 1 << 48;
    pub const HAS_GRAVITY: i64 = 1 << 49; // AFFECTED_BY_GRAVITY
    pub const FIRE_IMMUNE: i64 = 1 << 50;

    /// Drapeaux d'un joueur en jeu. `CAN_CLIMB` est indispensable : sans lui,
    /// le client ne grimpe pas aux échelles ni aux lianes (PMMP
    /// `Entity::syncNetworkData`, BDS 1.26.52.3). Pas de `CAN_SHOW_NAMETAG` :
    /// PMMP le pose, BDS 1.26.66.1 ne l'envoie ni au joueur lui-même ni aux
    /// autres (bits 19, 35, 48 et 49 seulement, après l'apparition).
    pub const PLAYER_BASE: i64 = BREATHING | HAS_GRAVITY | HAS_COLLISION | CAN_CLIMB;
    /// Seconde série de drapeaux d'un joueur (clé 92) : bits 25 et 45, toujours posés par BDS 1.26.70.3.
    pub const PLAYER_BASE_2: i64 = (1 << 25) | (1 << 45);
}

/// Métadonnées complètes d'un joueur, clé par clé comme le premier SetActorData que BDS 1.26.70.3 envoie au joueur
/// (74 clés, types et valeurs relevés dans ses octets, harnais `connexion/metadonnees-joueur`). Le serveur remplace
/// ensuite les clés qui suivent l'état du joueur (air, sommeil, mort, effets…). `player_index` (clé 27) : rang du
/// joueur dans la liste des joueurs, à partir de 1.
pub fn player_metadata(
    name: &str,
    flags: i64,
    player_index: i32,
) -> Vec<(u32, u32, MetadataValue)> {
    use MetadataValue::{Byte, Compound, Float, Int, Long, Pos, Short, String as Text, Vec3};
    /// Réserve d'air d'un joueur, en ticks (PMMP `Living::maxBreathTicks`, BDS).
    const MAX_AIR_TICKS: i16 = 300;
    let empty = || Text(String::new());
    vec![
        (0, 7, Long(flags)),
        (1, 2, Int(1)),
        (2, 2, Int(0)),
        (3, 0, Byte(0)), // couleur
        (4, 4, Text(name.to_string())),
        (5, 7, Long(-1)), // propriétaire
        (6, 7, Long(0)),  // cible
        (7, 1, Short(MAX_AIR_TICKS)),
        (22, 0, Byte(0)),
        (26, 0, Byte(0)), // drapeaux du joueur (sommeil)
        (27, 2, Int(player_index)),
        (28, 6, Pos([0; 3])), // lit
        (37, 7, Long(0)),
        (39, 0, Byte(0)),
        (42, 1, Short(MAX_AIR_TICKS)),
        (43, 2, Int(0)),
        (44, 0, Byte(0)),
        (45, 2, Int(0)),
        (46, 2, Int(0)),
        (55, 2, Int(-1)),
        (57, 0, Byte(0)),
        (58, 3, Float(0.0)),
        (59, 0, Byte(0)),
        (60, 3, Float(0.0)),
        (70, 0, Byte(0)),
        (71, 4, empty()),
        (72, 4, empty()),
        (73, 0, Byte(1)),
        (75, 2, Int(0)),
        (76, 2, Int(0)),
        (77, 2, Int(0)),
        (78, 2, Int(-1)),
        (81, 0, Byte(1)), // nom toujours affiché
        (82, 0, Byte(0)),
        (84, 4, empty()), // score
        (88, 7, Long(-1)),
        (91, 2, Int(0)),
        (92, 7, Long(entity_flags::PLAYER_BASE_2)),
        (100, 4, empty()),
        (101, 2, Int(0)),
        (102, 2, Int(0)),
        (103, 2, Int(0)),
        (104, 2, Int(0)),
        (106, 2, Int(3)),
        (107, 0, Byte(1)),
        (108, 3, Float(8.0)),
        (109, 3, Float(16.0)),
        (110, 4, Text("ambient".to_string())),
        (111, 3, Float(1.0)),
        (114, 2, Int(0)),
        (115, 2, Int(0)),
        (116, 2, Int(0)),
        (117, 2, Int(0)),
        // Compound vide en NBT réseau : type 10, nom vide, fin.
        (118, 5, Compound(vec![0x0a, 0x00, 0x00])),
        (119, 0, Byte(0)),
        (120, 3, Float(0.0)), // gel
        (124, 3, Float(1.0)),
        (125, 2, Int(20)),
        (126, 2, Int(620)),
        (127, 6, Pos([0; 3])),           // lieu de la dernière mort
        (128, 2, Int(0)),                // sa dimension
        (129, 0, Byte(0)),               // déjà mort
        (130, 8, Vec3([0.6, 1.8, 0.0])), // boîte de collision
        (131, 7, Long(0)),               // effets visibles
        (132, 4, empty()),
        (133, 8, Vec3([0.0; 3])),
        (134, 3, Float(0.0)),
        (135, 3, Float(0.0)),
        (136, 2, Int(-1)),
        (137, 2, Int(-1)),
        (138, 2, Int(-1)),
        (140, 3, Float(64.0)),
        (141, 0, Byte(2)),
        (142, 0, Byte(0)),
    ]
}

/// Clés que BDS 1.26.70.3 ajoute dans l'AddPlayer d'un joueur vu par les autres (81 clés au lieu de 74, harnais
/// `panneaux/texte-autre-joueur` et `paquets-du-client/couleurs-des-joueurs`) : échelle, largeur, hauteur et quatre
/// clés à zéro.
pub fn add_player_extra_metadata() -> [(u32, u32, MetadataValue); 7] {
    [
        (10, 0, MetadataValue::Byte(0)),
        (38, 3, MetadataValue::Float(1.0)),
        (53, 3, MetadataValue::Float(0.6)),
        (54, 3, MetadataValue::Float(1.8)),
        (56, 8, MetadataValue::Vec3([0.0; 3])),
        (74, 0, MetadataValue::Byte(0)),
        (139, 7, MetadataValue::Long(0)),
    ]
}

impl SetActorData {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(128);
        w.write_var_u64(self.runtime_entity_id);
        write_actor_metadata(&mut w, &self.metadata);
        // PropertySyncData (PMMP) — BEFORE tick!
        w.write_var_u32(0); // property_int_count
        w.write_var_u32(0); // property_float_count
        w.write_var_u64(self.tick);
        w.into_bytes()
    }

    /// SetActorData qui porte aussi les propriétés d'entité : BDS 1.26.70.3 envoie la liste entière quand une
    /// propriété change (abeille qui prend le nectar, `minecraft:has_nectar`).
    pub fn encode_with_properties(
        &self,
        properties: &super::super::entity::ActorProperties,
    ) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(128);
        w.write_var_u64(self.runtime_entity_id);
        write_actor_metadata(&mut w, &self.metadata);
        properties.write(&mut w);
        w.write_var_u64(self.tick);
        w.into_bytes()
    }

    /// Player metadata for pre-spawn (NO_AI=true to freeze during chunk loading)
    pub fn player_pre_spawn(runtime_entity_id: u64, name: &str) -> Self {
        // NO_AI fige le joueur pendant le chargement des chunks.
        let flags = entity_flags::PLAYER_BASE | entity_flags::NO_AI;
        Self {
            runtime_entity_id,
            metadata: player_metadata(name, flags, 1),
            tick: 0,
        }
    }

    /// Player metadata for in-game (NO_AI=false, gravity active)
    pub fn player_in_game(runtime_entity_id: u64, name: &str) -> Self {
        // Sans NO_AI : le client applique sa physique.
        Self {
            runtime_entity_id,
            metadata: player_metadata(name, entity_flags::PLAYER_BASE, 1),
            tick: 0,
        }
    }

    /// Drapeaux du joueur seuls (clé 0), comme BDS 1.26.70.3 quand le mode de jeu passe au
    /// spectateur ou en sort (harnais `commandes/gamemode-spectator`) : en spectateur, ceux du
    /// joueur en jeu sans `HAS_COLLISION`.
    pub fn player_game_mode_flags(runtime_entity_id: u64, spectator: bool, tick: u64) -> Self {
        let flags = if spectator {
            entity_flags::PLAYER_BASE & !entity_flags::HAS_COLLISION
        } else {
            entity_flags::PLAYER_BASE
        };
        Self {
            runtime_entity_id,
            metadata: vec![(0, 7, MetadataValue::Long(flags))],
            tick,
        }
    }
}

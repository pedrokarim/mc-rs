use mc_rs_proto::packets::player::{
    entity_flags, AddActor, AddActorAttribute, MetadataValue, MoveActorAbsolute, RemoveEntity,
    SetActorData, SetActorMotion,
};

use crate::player_registry;

#[derive(Clone)]
pub struct EntityBase {
    pub entity_unique_id: i64,
    pub entity_runtime_id: u64,
    pub actor_type: String,
    pub selector_type: String,
    pub display_name: String,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub pitch: f32,
    pub yaw: f32,
    pub head_yaw: f32,
    pub body_yaw: f32,
    /// Au sol au dernier tick de physique (lu par le `WalkController` pour le saut).
    pub on_ground: bool,
    pub attributes: Vec<AddActorAttribute>,
    pub metadata: Vec<(u32, u32, MetadataValue)>,
    /// Valeurs des propriétés d'entité envoyées dans AddActor (`entity_properties.rs`).
    pub properties: mc_rs_proto::packets::entity::ActorProperties,
    /// Dimension de l'entité (0=overworld, 1=nether, 2=end). Filtre le tick (contre
    /// le bon cache) et la diffusion (visible seulement par les joueurs de la même
    /// dimension). Voir le refactor « entités par dimension ».
    pub dimension: i32,
    /// Montures et passagers, envoyés dans AddActor à qui découvre l'entité.
    pub links: Vec<mc_rs_proto::packets::entity::EntityLink>,
    /// Hauteur ajoutée aux pieds dans la position réseau : BDS place un bateau à
    /// pieds + 0,375 et un wagonnet à pieds + 0,35 (AddActor, MoveActorAbsolute).
    pub network_y_offset: f32,
    /// Étiquettes posées par `/tag` (sélecteur `tag=`).
    pub tags: Vec<String>,
}

impl EntityBase {
    pub fn new(
        actor_type: impl Into<String>,
        selector_type: impl Into<String>,
        display_name: impl Into<String>,
        position: [f32; 3],
        attributes: Vec<AddActorAttribute>,
        metadata: Vec<(u32, u32, MetadataValue)>,
    ) -> Self {
        let entity_unique_id = player_registry::next_entity_id();
        Self {
            entity_unique_id,
            entity_runtime_id: entity_unique_id as u64,
            actor_type: actor_type.into(),
            selector_type: selector_type.into(),
            display_name: display_name.into(),
            position,
            velocity: [0.0, 0.0, 0.0],
            pitch: 0.0,
            yaw: 0.0,
            head_yaw: 0.0,
            body_yaw: 0.0,
            on_ground: false,
            attributes,
            metadata,
            properties: Default::default(),
            dimension: 0,
            links: Vec::new(),
            network_y_offset: 0.0,
            tags: Vec::new(),
        }
    }

    /// Position envoyée au client (pieds + décalage réseau du type d'entité).
    pub fn network_position(&self) -> [f32; 3] {
        [
            self.position[0],
            self.position[1] + self.network_y_offset,
            self.position[2],
        ]
    }

    pub fn add_actor_packet(&self) -> Vec<u8> {
        AddActor {
            entity_unique_id: self.entity_unique_id,
            entity_runtime_id: self.entity_runtime_id,
            actor_type: self.actor_type.clone(),
            position: self.network_position(),
            velocity: self.velocity,
            pitch: self.pitch,
            yaw: self.yaw,
            head_yaw: self.head_yaw,
            body_yaw: self.body_yaw,
            attributes: self.attributes.clone(),
            metadata: self.metadata.clone(),
            properties: self.properties.clone(),
            links: self.links.clone(),
        }
        .encode()
    }

    pub fn remove_packet(&self) -> Vec<u8> {
        RemoveEntity {
            entity_unique_id: self.entity_unique_id,
        }
        .encode()
    }

    /// Active/désactive un flag d'entité (ex `entity_flags::ONFIRE`) dans le
    /// champ de flags (clé 0, type Long) des métadonnées. Renvoie `true` si la
    /// valeur a changé (→ il faut broadcast un `SetActorData`).
    pub fn set_entity_flag(&mut self, bit: i64, on: bool) -> bool {
        for (key, _ty, value) in self.metadata.iter_mut() {
            if *key == 0 {
                if let MetadataValue::Long(flags) = value {
                    let new = if on { *flags | bit } else { *flags & !bit };
                    if new != *flags {
                        *flags = new;
                        return true;
                    }
                    return false;
                }
            }
        }
        false
    }

    /// Lève ou baisse le drapeau d'entité numéro `flag` (64 et plus) dans le second mot de drapeaux (clé 92, Long),
    /// ajouté s'il manque. Renvoie `true` si la valeur a changé.
    pub fn set_flag_two(&mut self, flag: u32, on: bool) -> bool {
        let bit = 1_i64 << (flag - 64);
        let current = self
            .metadata
            .iter()
            .find_map(|(k, _, v)| match (k, v) {
                (92, MetadataValue::Long(f)) => Some(*f),
                _ => None,
            })
            .unwrap_or(0);
        let new = if on { current | bit } else { current & !bit };
        self.set_metadata(92, 7, MetadataValue::Long(new))
    }

    /// Le flag d'entité `bit` est-il levé (clé 0) ?
    pub fn has_entity_flag(&self, bit: i64) -> bool {
        self.metadata.iter().any(|(key, _, value)| {
            *key == 0 && matches!(value, MetadataValue::Long(flags) if flags & bit != 0)
        })
    }

    /// Pose la métadonnée `key` (ajoutée si absente). Vrai si la valeur a changé.
    pub fn set_metadata(&mut self, key: u32, ty: u32, value: MetadataValue) -> bool {
        match self.metadata.iter_mut().find(|(k, _, _)| *k == key) {
            Some((_, _, current)) if *current == value => false,
            Some((_, _, current)) => {
                *current = value;
                true
            }
            None => {
                self.metadata.push((key, ty, value));
                true
            }
        }
    }

    /// SetActorData qui ne porte que les clés `keys`, comme ceux que BDS envoie à chaque changement.
    pub fn metadata_delta_packet(&self, keys: &[u32]) -> Vec<u8> {
        SetActorData {
            runtime_entity_id: self.entity_runtime_id,
            metadata: self
                .metadata
                .iter()
                .filter(|(k, _, _)| keys.contains(k))
                .cloned()
                .collect(),
            tick: 0,
        }
        .encode()
    }

    /// Comme [`Self::metadata_delta_packet`], avec toutes les propriétés d'entité : BDS les joint au SetActorData
    /// du changement d'une propriété.
    pub fn metadata_properties_packet(&self, keys: &[u32]) -> Vec<u8> {
        SetActorData {
            runtime_entity_id: self.entity_runtime_id,
            metadata: self
                .metadata
                .iter()
                .filter(|(k, _, _)| keys.contains(k))
                .cloned()
                .collect(),
            tick: 0,
        }
        .encode_with_properties(&self.properties)
    }

    /// Met à l'échelle l'entité (clé métadonnée 38, Float). Pour les bébés (0.5)
    /// et le retour à l'adulte (1.0).
    pub fn set_scale(&mut self, scale: f32) {
        for (key, _ty, value) in self.metadata.iter_mut() {
            if *key == 38 {
                *value = MetadataValue::Float(scale);
                return;
            }
        }
    }

    pub fn actor_data_packet(&self) -> Vec<u8> {
        SetActorData {
            runtime_entity_id: self.entity_runtime_id,
            metadata: self.metadata.clone(),
            tick: 0,
        }
        .encode()
    }

    pub fn move_absolute_packet(&self, on_ground: bool, teleport: bool) -> Vec<u8> {
        let mut flags = 0;
        if on_ground {
            flags |= MoveActorAbsolute::FLAG_GROUND;
        }
        if teleport {
            flags |= MoveActorAbsolute::FLAG_TELEPORT;
        }
        MoveActorAbsolute {
            runtime_entity_id: self.entity_runtime_id,
            position: self.network_position(),
            pitch: self.pitch,
            yaw: self.yaw,
            head_yaw: self.head_yaw,
            flags,
        }
        .encode()
    }

    pub fn motion_packet(&self) -> Vec<u8> {
        SetActorMotion {
            runtime_entity_id: self.entity_runtime_id,
            motion: self.velocity,
            tick: 0,
        }
        .encode()
    }
}

/// Attributs de l'AddActor d'un mob, dans l'ordre de BDS 1.26.66.1 (relevé sur la vache, le cochon, le
/// zombie, le squelette, le creeper, l'araignée, le noyé, la chauve-souris…) : santé, vitesses au sol,
/// sous l'eau et dans la lave, absorption, chance, frottement, rebond, traînée dans l'air. Seules la santé
/// et les vitesses changent d'une espèce à l'autre ; une vitesse absente de la définition vaut 0,02 sous
/// l'eau et dans la lave, comme chez BDS.
pub fn mob_attributes(
    max_health: f32,
    movement: f32,
    underwater_movement: Option<f32>,
    lava_movement: Option<f32>,
) -> Vec<AddActorAttribute> {
    let attribute = |name: &str, min: f32, current: f32, max: f32| AddActorAttribute {
        name: name.to_string(),
        min,
        current,
        max,
    };
    vec![
        attribute("minecraft:health", 0.0, max_health, max_health),
        attribute("minecraft:movement", 0.0, movement, f32::MAX),
        attribute(
            "minecraft:underwater_movement",
            0.0,
            underwater_movement.unwrap_or(0.02),
            f32::MAX,
        ),
        attribute(
            "minecraft:lava_movement",
            0.0,
            lava_movement.unwrap_or(0.02),
            f32::MAX,
        ),
        attribute("minecraft:absorption", 0.0, 0.0, 16.0),
        attribute("minecraft:luck", -1024.0, 0.0, 1024.0),
        attribute("minecraft:friction_modifier", 0.0, 1.0, 256.0),
        attribute("minecraft:bounciness", 0.0, 0.0, 1.0),
        attribute("minecraft:air_drag_modifier", 0.0, 1.0, 256.0),
    ]
}

pub fn health_attributes(max_health: f32) -> Vec<AddActorAttribute> {
    vec![AddActorAttribute {
        name: "minecraft:health".to_string(),
        min: 0.0,
        current: max_health,
        max: max_health,
    }]
}

pub fn living_metadata(
    width: f32,
    height: f32,
    name_tag: Option<&str>,
) -> Vec<(u32, u32, MetadataValue)> {
    let name_tag = name_tag.unwrap_or_default();
    // NO_AI (alias IMMOBILE) : DÉSACTIVE l'IA/physique CÔTÉ CLIENT. Nos mobs
    // sont 100 % pilotés serveur (IA + physique + position streamée). Sans ce
    // flag, le client Bedrock exécute SA PROPRE IA de mob en parallèle et
    // déplace l'entité tout seul → elle « bouge dans tous les sens » en se
    // battant contre les positions qu'on envoie. C'est le hack documenté de
    // PMMP (« client-side AI interference », Entity::setNoClientPredictions
    // → EntityMetadataFlags::NO_AI). L'animation de marche suit le flux de
    // positions, donc elle reste correcte.
    let mut flags = entity_flags::BREATHING
        | entity_flags::HAS_GRAVITY
        | entity_flags::HAS_COLLISION
        | entity_flags::NO_AI;
    if !name_tag.is_empty() {
        flags |= entity_flags::CAN_SHOW_NAMETAG;
    }

    vec![
        (0, 7, MetadataValue::Long(flags)),
        (4, 4, MetadataValue::String(name_tag.to_string())),
        (5, 7, MetadataValue::Long(-1)),
        (6, 7, MetadataValue::Long(0)),
        (37, 7, MetadataValue::Long(-1)),
        (38, 3, MetadataValue::Float(1.0)),
        (53, 3, MetadataValue::Float(width)),
        (54, 3, MetadataValue::Float(height)),
        (81, 0, MetadataValue::Byte(0)),
        (84, 4, MetadataValue::String(String::new())),
    ]
}

/// Métadonnées d'un objet au sol, clé par clé comme l'AddItemActor de BDS 1.26.70.3 (65 clés, types et valeurs
/// relevés dans ses octets, identiques sur les 373 objets des relevés du banc). `owner` (clé 5) : identifiant unique
/// du joueur qui a jeté l'objet, `item_entities::NO_OWNER` sinon.
// shortcut: gravité toujours posée ; BDS la retire à un objet apparu dans l'eau (4 relevés de la suite `appui`), à
// reprendre avec la flottaison des objets
pub fn item_metadata(owner: i64) -> Vec<(u32, u32, MetadataValue)> {
    plain_actor_metadata(
        entity_flags::HAS_COLLISION | entity_flags::HAS_GRAVITY,
        owner,
        [0.25, 0.25],
        0,
    )
}

/// The 65 keys BDS 1.26.70.3 sends for an actor without a mob body: the dropped item above, and the area effect
/// cloud (`projectile::cloud`), which differs only by `flags`, `owner`, its box `size` (width, height) and `flags2`
/// (key 92).
pub fn plain_actor_metadata(
    flags: i64,
    owner: i64,
    size: [f32; 2],
    flags2: i64,
) -> Vec<(u32, u32, MetadataValue)> {
    use MetadataValue::{Byte, Compound, Float, Int, Long, Short, String as Text, Vec3};
    /// Air supply, in ticks.
    const MAX_AIR_TICKS: i16 = 300;
    let empty = || Text(String::new());
    vec![
        (0, 7, Long(flags)),
        (1, 2, Int(1)),
        (2, 2, Int(0)),
        (3, 0, Byte(0)), // couleur
        (4, 4, empty()), // nom
        (5, 7, Long(owner)),
        (7, 1, Short(MAX_AIR_TICKS)),
        (22, 0, Byte(0)),
        (37, 7, Long(0)),
        (38, 3, Float(1.0)), // échelle
        (39, 0, Byte(0)),
        (42, 1, Short(MAX_AIR_TICKS)),
        (43, 2, Int(0)),
        (44, 0, Byte(0)),
        (45, 2, Int(0)),
        (46, 2, Int(0)),
        (53, 3, Float(size[0])), // width
        (54, 3, Float(size[1])), // height
        (55, 2, Int(-1)),
        (56, 8, Vec3([0.0; 3])),
        (57, 0, Byte(0)),
        (58, 3, Float(0.0)),
        (59, 0, Byte(0)),
        (60, 3, Float(0.0)),
        (70, 0, Byte(0)),
        (71, 4, empty()),
        (72, 4, empty()),
        (73, 0, Byte(1)),
        (74, 0, Byte(0)),
        (75, 2, Int(0)),
        (76, 2, Int(0)),
        (77, 2, Int(0)),
        (78, 2, Int(-1)),
        (81, 0, Byte(255)),
        (82, 0, Byte(0)),
        (92, 7, Long(flags2)),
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
        // Compound vide en NBT réseau : type 10, nom vide, fin.
        (118, 5, Compound(vec![0x0a, 0x00, 0x00])),
        (119, 0, Byte(0)),
        (120, 3, Float(0.0)),
        (124, 3, Float(1.0)),
        (125, 2, Int(20)),
        (126, 2, Int(620)),
        (132, 4, empty()),
        (134, 3, Float(0.0)),
        (135, 3, Float(0.0)),
        (136, 2, Int(-1)),
        (137, 2, Int(-1)),
        (138, 2, Int(-1)),
        (139, 7, Long(0)),
        (140, 3, Float(64.0)),
        (142, 0, Byte(0)),
    ]
}

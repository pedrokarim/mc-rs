//! État d'un mob lié aux joueurs (propriétaire, selle, passagers, laisse, commerce)
//! et métadonnées initiales par espèce.
//!
//! Clés de métadonnées : index de gophertunnel `protocol/entity_metadata.go`, types de
//! CloudburstProtocol `EntityDataTypes`. Valeurs initiales relevées sur BDS 1.26.52.3
//! (AddActor du bateau, du wagonnet, du villageois et du cheval).

use mc_rs_proto::packets::player::{entity_flags, AddActorAttribute, MetadataValue};
use rand::Rng;

use crate::entity::EntityBase;
use crate::mob_entities::MobKind;

/// Clés de métadonnées d'entité utilisées par les interactions.
pub mod keys {
    pub const FLAGS: u32 = 0;
    pub const STRUCTURAL_INTEGRITY: u32 = 1;
    pub const VARIANT: u32 = 2;
    pub const COLOR: u32 = 3;
    pub const NAME: u32 = 4;
    pub const OWNER: u32 = 5;
    pub const HURT_TICKS: u32 = 11;
    pub const HURT_DIRECTION: u32 = 12;
    pub const ROW_TIME_LEFT: u32 = 13;
    pub const ROW_TIME_RIGHT: u32 = 14;
    pub const DISPLAY_BLOCK: u32 = 16;
    pub const DISPLAY_OFFSET: u32 = 17;
    pub const CUSTOM_DISPLAY: u32 = 18;
    pub const LEASH_HOLDER: u32 = 37;
    pub const MARK_VARIANT: u32 = 43;
    pub const CONTAINER_TYPE: u32 = 44;
    pub const CONTAINER_SIZE: u32 = 45;
    pub const SEAT_OFFSET: u32 = 56;
    pub const SEAT_LOCK_ROTATION: u32 = 57;
    pub const SEAT_LOCK_ROTATION_DEGREES: u32 = 58;
    pub const SEAT_HAS_ROTATION: u32 = 59;
    pub const SEAT_ROTATION_OFFSET_DEGREES: u32 = 60;
    pub const TRADE_TARGET: u32 = 68;
    pub const STRENGTH: u32 = 75;
    pub const ALWAYS_SHOW_NAME: u32 = 81;
    pub const COLOR_2: u32 = 82;
    pub const FLAGS_TWO: u32 = 92;
    /// Les deux mots de drapeaux (bits 0 à 63, puis 64 et plus).
    pub const FLAG_KEYS: &[u32] = &[FLAGS, FLAGS_TWO];
    pub const INTERACT_TEXT: u32 = 100;
    /// Octet ajouté par le protocole 2225 (CloudburstProtocol `UNKNOWN_141`) ; BDS 1.26.66.1 le
    /// met à 1 avec un texte de bouton et à 0 quand le texte est vidé.
    pub const INTERACT_TEXT_SHOWN: u32 = 141;
    pub const TRADE_TIER: u32 = 101;
    pub const MAX_TRADE_TIER: u32 = 102;
    pub const TRADE_EXPERIENCE: u32 = 103;
    /// Apparence du villageois (`minecraft:skin_id`, 0 à 5) : Int, relevé dans l'AddActor des villageois d'un
    /// village de BDS 1.26.66.1.
    pub const SKIN_ID: u32 = 104;
    pub const IS_BUOYANT: u32 = 119;
    pub const BUOYANCY_DATA: u32 = 121;
}

/// Types de valeurs de métadonnées (gophertunnel `EntityDataType*`).
pub mod types {
    pub const BYTE: u32 = 0;
    pub const INT: u32 = 2;
    pub const FLOAT: u32 = 3;
    pub const STRING: u32 = 4;
    pub const LONG: u32 = 7;
    pub const VEC3: u32 = 8;
}

/// Drapeau STACKABLE (37) : bateaux et wagonnets (BDS).
pub const FLAG_STACKABLE: i64 = 1 << 37;
/// Drapeau COLLIDABLE (121), dans la clé 92 : bit 121 − 64.
pub const FLAG_TWO_COLLIDABLE: i64 = 1 << (121 - 64);

/// Intégrité d'un bateau ou d'un wagonnet neuf (clé 1 chez BDS).
pub const VEHICLE_INTEGRITY: i32 = 40;

/// Flottaison du bateau, texte exact envoyé par BDS (clé 121).
const BOAT_BUOYANCY: &str = "{\"apply_gravity\":true,\"base_buoyancy\":1.0,\"big_wave_probability\":0.02999999932944775,\"big_wave_speed\":10.0,\"can_auto_step_from_liquid\":false,\"drag_down_on_buoyancy_removed\":0.0,\"liquid_blocks\":[\"minecraft:water\",\"minecraft:flowing_water\"],\"movement_type\":\"waves\"}\n";

/// Écart entre les pieds et la position réseau : bateau 0.375 (BDS, −59.625 sur un sol à −60),
/// wagonnet 0.35.
pub const BOAT_NETWORK_Y: f32 = 0.375;
pub const MINECART_NETWORK_Y: f32 = 0.35;

/// Métier d'un villageois, valeur de la variante (clé 2) de `minecraft:villager_v2`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profession {
    Unskilled = 0,
    Farmer = 1,
    Fisherman = 2,
    Shepherd = 3,
    Fletcher = 4,
    Librarian = 5,
    Cartographer = 6,
    Cleric = 7,
    Armorer = 8,
    Weaponsmith = 9,
    Toolsmith = 10,
    Butcher = 11,
    Leatherworker = 12,
    Mason = 13,
    Nitwit = 14,
}

impl Profession {
    /// Métier d'une variante (clé 2), celle du villageois comme celle du zombie-villageois.
    pub fn from_variant(variant: i32) -> Option<Self> {
        use Profession::*;
        const ALL: [Profession; 15] = [
            Unskilled,
            Farmer,
            Fisherman,
            Shepherd,
            Fletcher,
            Librarian,
            Cartographer,
            Cleric,
            Armorer,
            Weaponsmith,
            Toolsmith,
            Butcher,
            Leatherworker,
            Mason,
            Nitwit,
        ];
        usize::try_from(variant)
            .ok()
            .and_then(|i| ALL.get(i).copied())
    }
}

/// Données de commerce d'un villageois ou d'un marchand ambulant.
#[derive(Clone, Debug)]
pub struct VillagerData {
    pub profession: Profession,
    pub wandering: bool,
    /// Niveau (0 novice … 4 maître), clé 101.
    pub tier: u8,
    /// Expérience de commerce cumulée, clé 103.
    pub experience: i32,
    /// Offres débloquées, dans l'ordre de l'écran.
    pub offers: Vec<super::trading::Offer>,
    /// Niveaux dont les offres ont déjà été tirées.
    pub generated_tiers: u8,
    /// Poste de travail réservé.
    pub workstation: Option<[i32; 3]>,
    /// Joueur qui commerce en ce moment (identifiant unique).
    pub trading_with: Option<i64>,
    /// Lit réservé (sa tête).
    pub bed: Option<[i32; 3]>,
    /// Cloche du lieu de rassemblement.
    pub bell: Option<[i32; 3]>,
    /// Vie du villageois : recherche des points d'intérêt, emploi du temps, sommeil
    /// (`super::villager_life`).
    pub life: super::villager_life::Life,
}

impl VillagerData {
    pub fn new(profession: Profession, wandering: bool) -> Self {
        Self {
            profession,
            wandering,
            tier: 0,
            experience: 0,
            offers: Vec::new(),
            generated_tiers: 0,
            workstation: None,
            trading_with: None,
            bed: None,
            bell: None,
            life: Default::default(),
        }
    }
}

/// État d'interaction d'un mob, porté par `MobEntity::state`.
#[derive(Clone, Debug, Default)]
pub struct MobState {
    /// Propriétaire (identifiant unique du joueur) d'un animal apprivoisé.
    pub owner: Option<i64>,
    pub sitting: bool,
    pub saddled: bool,
    pub chested: bool,
    /// Coffre d'un âne, d'un mulet ou d'un lama (`entity_inventory.rs`).
    pub chest_items: Vec<mc_rs_proto::packets::player::ItemStack>,
    /// Table de butin et graine du coffre pas encore ouvert (wagonnet à coffre des mines) : le contenu est tiré
    /// à la première ouverture ou à la destruction ([`super::entity_inventory::unpack_loot`]), comme chez BDS.
    pub loot: Option<crate::block_entities::PendingLoot>,
    /// Joueur qui tient la laisse.
    pub leash_holder: Option<i64>,
    pub custom_name: Option<String>,
    /// Couleur de laine (mouton) ou de collier (loup, chat), indice de couleur Bedrock.
    pub color: u8,
    /// Passagers (identifiants uniques), dans l'ordre des sièges ; le premier dirige.
    pub riders: Vec<i64>,
    /// Monture (identifiant d'exécution) d'un mob passager (`mob_riding`).
    pub vehicle: Option<u64>,
    /// Le premier passager est un joueur qui dirige la monture : position venue du client
    /// (bateau, cheval, cochon) ou de la logique des rails (wagonnet).
    pub player_controlled: bool,
    /// Cheval sauvage : chance d'apprivoisement accumulée (0..100).
    pub temper: u32,
    /// Ticks restants avant que le cheval sauvage ne désarçonne son cavalier.
    pub buck_timer: u32,
    /// Joueur qui a mis l'animal en mode amour (XP à la naissance).
    pub love_cause: Option<i64>,
    /// Bateau, wagonnet : intégrité (clé 1) et ticks de secousse (clé 11).
    pub integrity: i32,
    pub hurt_ticks: i32,
    pub hurt_direction: i32,
    pub villager: Option<VillagerData>,
    /// Allay : délai de ramassage et suivi du propriétaire (`allay.rs`).
    pub allay: super::allay::AllayState,
    /// Ruche de l'abeille (`HomePos`), recopiée de sa mémoire après chaque tick pour la sauvegarde.
    pub hive: Option<[i32; 3]>,
    /// Perroquet sur l'épaule d'un joueur : son identifiant unique, gardé dans la sauvegarde (groupe
    /// `parrot_riding_player`) pour qu'il y remonte à son retour.
    pub shoulder_owner: Option<i64>,
    /// Zombie-villageois né d'un villageois : ses données de commerce, rendues à la guérison
    /// (`keep_level`, voir `crate::zombification`).
    // shortcut: ni ces données ni la guérison en cours ne sont sauvegardées (mob_storage), à ajouter avec la
    // sauvegarde des villageois.
    pub former_villager: Option<Box<VillagerData>>,
    /// Guérison en cours (pomme d'or donnée sous Faiblesse).
    pub cure: Option<crate::zombification::Cure>,
    /// Capitaine ou suiveur d'un groupe d'illageois (`crate::raid::captain`).
    pub illager_role: Option<crate::raid::captain::IllagerRole>,
    /// Raid dont l'illageois fait partie (`minecraft:spawn_for_raid`).
    pub raid: Option<u32>,
}

impl MobState {
    /// Prépare l'état et les métadonnées d'un mob qui vient d'être créé.
    pub fn for_kind(kind: MobKind, base: &mut EntityBase) -> Self {
        let mut state = Self::default();
        let mut rng = rand::thread_rng();
        match kind {
            MobKind::Boat | MobKind::ChestBoat => {
                state.integrity = VEHICLE_INTEGRITY;
                state.hurt_direction = 1;
                base.attributes.clear();
                base.network_y_offset = BOAT_NETWORK_Y;
                base.metadata = vehicle_metadata(kind);
                set_meta(
                    base,
                    keys::ROW_TIME_LEFT,
                    types::FLOAT,
                    MetadataValue::Float(0.0),
                );
                set_meta(
                    base,
                    keys::ROW_TIME_RIGHT,
                    types::FLOAT,
                    MetadataValue::Float(0.0),
                );
                set_meta(
                    base,
                    keys::FLAGS_TWO,
                    types::LONG,
                    MetadataValue::Long(FLAG_TWO_COLLIDABLE),
                );
                set_meta(base, keys::IS_BUOYANT, types::BYTE, MetadataValue::Byte(1));
                set_meta(
                    base,
                    keys::BUOYANCY_DATA,
                    types::STRING,
                    MetadataValue::String(BOAT_BUOYANCY.to_string()),
                );
                push_chest_metadata(kind, base);
            }
            MobKind::Minecart
            | MobKind::ChestMinecart
            | MobKind::TntMinecart
            | MobKind::HopperMinecart
            | MobKind::CommandBlockMinecart => {
                state.integrity = VEHICLE_INTEGRITY;
                state.hurt_direction = 1;
                base.attributes.clear();
                base.network_y_offset = MINECART_NETWORK_Y;
                base.metadata = vehicle_metadata(kind);
                let air = crate::world::block_registry::BLOCKS.air as i32;
                set_meta(
                    base,
                    keys::DISPLAY_BLOCK,
                    types::INT,
                    MetadataValue::Int(air),
                );
                set_meta(
                    base,
                    keys::DISPLAY_OFFSET,
                    types::INT,
                    MetadataValue::Int(6),
                );
                set_meta(
                    base,
                    keys::CUSTOM_DISPLAY,
                    types::BYTE,
                    MetadataValue::Byte(0),
                );
                push_chest_metadata(kind, base);
                // Wagonnet à bloc de commande : sans STACKABLE, et HAS_COMMAND_BLOCK (clé 70) à 1 (BDS 1.26.66.1,
                // `/summon command_block_minecart`).
                if kind == MobKind::CommandBlockMinecart {
                    set_flags(
                        base,
                        entity_flags::HAS_COLLISION | entity_flags::HAS_GRAVITY,
                    );
                    base.metadata
                        .push((HAS_COMMAND_BLOCK, types::BYTE, MetadataValue::Byte(1)));
                }
            }
            MobKind::Cushion => {
                // AddActor de BDS 1.26.70.3 (`entites/invocation-cushion`) : aucun attribut, aucun drapeau
                // (ni gravité ni collision), variante 15.
                // shortcut: coussin sans siège (`minecraft:rideable`) ni casse ; à reprendre avec un relevé de BDS d'un joueur qui s'y assoit puis le frappe.
                base.attributes.clear();
                set_flags(base, 0);
                set_meta(base, keys::VARIANT, types::INT, MetadataValue::Int(15));
            }
            MobKind::Npc => {
                // AddActor de BDS 1.26.70.3 (`entites/invocation-npc`) : nommé « NPC », vie sans plafond (maximum
                // de 3,4e38).
                // shortcut: PNJ sans dialogue (`minecraft:npc`, NpcRequest, NpcDialogue) ; à reprendre avec le chantier des commandes et du mode Éducation.
                set_meta(
                    base,
                    keys::NAME,
                    types::STRING,
                    MetadataValue::String("NPC".to_string()),
                );
                if let Some(health) = base
                    .attributes
                    .iter_mut()
                    .find(|a| a.name == "minecraft:health")
                {
                    health.max = f32::MAX;
                }
            }
            MobKind::ArmorStand => {
                state.integrity = super::armor_stand::SPAWN_INTEGRITY;
                // Ni IA ni respiration côté client : seulement collision et gravité (BDS).
                set_flags(
                    base,
                    entity_flags::HAS_COLLISION | entity_flags::HAS_GRAVITY,
                );
                set_meta(base, keys::HURT_TICKS, types::INT, MetadataValue::Int(0));
                set_meta(
                    base,
                    keys::HURT_DIRECTION,
                    types::INT,
                    MetadataValue::Int(1),
                );
            }
            MobKind::Sheep => {
                set_meta(base, keys::COLOR, types::BYTE, MetadataValue::Byte(0));
            }
            MobKind::Wolf | MobKind::Cat | MobKind::Parrot => {
                set_meta(base, keys::COLOR, types::BYTE, MetadataValue::Byte(0));
                if kind != MobKind::Wolf {
                    let variant = rng.gen_range(0..if kind == MobKind::Cat { 11 } else { 5 });
                    set_meta(base, keys::VARIANT, types::INT, MetadataValue::Int(variant));
                }
            }
            // Sans métier tant qu'un événement ne lui en donne pas (BDS 1.26.70.3 : variante 0 pour un petit
            // zombie-villageois, le modèle de `mob_metadata` porte celle de l'individu relevé).
            MobKind::ZombieVillager => {
                set_meta(base, keys::VARIANT, types::INT, MetadataValue::Int(0));
            }
            MobKind::Villager | MobKind::WanderingTrader => {
                let wandering = kind == MobKind::WanderingTrader;
                let data = VillagerData::new(Profession::Unskilled, wandering);
                set_meta(base, keys::VARIANT, types::INT, MetadataValue::Int(0));
                // Sans métier, le villageois n'a ni clé 68 ni niveau maximal (BDS 1.26.66.1,
                // `minecraft:become_unskilled`) ; le marchand ambulant commerce dès l'apparition.
                if wandering {
                    set_meta(
                        base,
                        keys::TRADE_TARGET,
                        types::LONG,
                        MetadataValue::Long(0),
                    );
                }
                set_meta(base, keys::TRADE_TIER, types::INT, MetadataValue::Int(0));
                set_meta(
                    base,
                    keys::MAX_TRADE_TIER,
                    types::INT,
                    MetadataValue::Int(if wandering { 4 } else { 0 }),
                );
                set_meta(
                    base,
                    keys::TRADE_EXPERIENCE,
                    types::INT,
                    MetadataValue::Int(0),
                );
                state.villager = Some(data);
            }
            MobKind::SkeletonHorse => {
                // skeleton_horse.json de bedrock-samples 1.26.70.3 : vitesse fixe (0,2), saut tiré entre 0,4 et 1 ;
                // AddActor de BDS 1.26.70.3 (`entites/invocation-skeleton_horse`) : le saut précède les trois
                // attributs de frottement, rebond et traînée, comme chez le cheval zombie.
                // shortcut: cheval squelette sans piège à éclairs ni cavaliers squelettes (`minecraft:skeleton_trap`), ni monte ; à reprendre avec l'orage qui le fait apparaître.
                let jump = attribute("minecraft:horse.jump_strength", rng.gen_range(0.4..1.0));
                let at = base.attributes.len().saturating_sub(3);
                base.attributes.insert(at, jump);
            }
            _ => {}
        }
        // Montures : le client simule leur déplacement avec ces attributs (AddActor du
        // cheval chez BDS : `minecraft:movement`, `minecraft:horse.jump_strength`). La vitesse des
        // autres montures (lama, chameau, cochon, arpenteur) vient de leur définition vanilla
        // (`entity::mob_attributes`).
        match kind {
            MobKind::Horse | MobKind::Donkey | MobKind::Mule | MobKind::ZombieHorse => {
                let (movement, jump) = if kind == MobKind::ZombieHorse {
                    // vanilla_1.26.30/__brarchive/entities.brarchive, zombie_horse.json.
                    (rng.gen_range(0.205..0.275), rng.gen_range(0.5..0.7))
                } else {
                    (
                        0.1125 + rng.gen::<f32>() * 0.225,
                        0.4 + rng.gen::<f32>() * 0.6,
                    )
                };
                // Vitesse tirée pour chaque cheval : remplace celle de la définition (milieu de l'intervalle).
                if let Some(a) = base
                    .attributes
                    .iter_mut()
                    .find(|a| a.name == "minecraft:movement")
                {
                    a.current = movement;
                } else {
                    base.attributes
                        .push(attribute("minecraft:movement", movement));
                }
                let jump = attribute("minecraft:horse.jump_strength", jump);
                if kind == MobKind::ZombieHorse {
                    // AddActor de BDS 1.26.66.1, cx-rythme-nuit-base-bds-01 :
                    // le saut précède les trois attributs de frottement, rebond et traînée.
                    base.attributes.insert(base.attributes.len() - 3, jump);
                } else {
                    base.attributes.push(jump);
                }
                if kind == MobKind::Horse {
                    set_meta(
                        base,
                        keys::VARIANT,
                        types::INT,
                        MetadataValue::Int(rng.gen_range(0..7)),
                    );
                    set_meta(
                        base,
                        keys::MARK_VARIANT,
                        types::INT,
                        MetadataValue::Int(rng.gen_range(0..5)),
                    );
                }
            }
            _ => {}
        }
        super::spawn_rolls::roll(kind, base, &mut rng);
        state
    }

    /// IA suspendue : assis, ou villageois en plein commerce.
    pub fn frozen(&self) -> bool {
        self.sitting
            || self
                .villager
                .as_ref()
                .is_some_and(|v| v.trading_with.is_some())
    }

    /// Villageois couché dans son lit : ni IA ni physique.
    pub fn sleeping(&self) -> bool {
        self.villager
            .as_ref()
            .is_some_and(|v| v.life.sleeping.is_some())
    }

    /// Mob qui ne doit pas disparaître : nommé, apprivoisé, en laisse ou monté.
    pub fn persistent(&self, kind: MobKind) -> bool {
        self.owner.is_some()
            || self.custom_name.is_some()
            || self.leash_holder.is_some()
            // cx-rythme-nuit-base-bds-05 : le cheval naturel garde son LinksTag sans Persistent. Same for the two other
            // mounts that the natural spawner creates with their riders.
            || self.riders.iter().any(|id| {
                !super::mob_riding::announces_pair(kind)
                    || crate::player_registry::is_player_unique(*id)
            })
    }
}

fn attribute(name: &str, value: f32) -> AddActorAttribute {
    AddActorAttribute {
        name: name.to_string(),
        min: 0.0,
        current: value,
        max: f32::MAX,
    }
}

/// Métadonnées communes au bateau et au wagonnet (AddActor de BDS).
fn vehicle_metadata(kind: MobKind) -> Vec<(u32, u32, MetadataValue)> {
    let (width, height) = kind.size();
    let flags = FLAG_STACKABLE | entity_flags::HAS_COLLISION | entity_flags::HAS_GRAVITY;
    vec![
        (keys::FLAGS, types::LONG, MetadataValue::Long(flags)),
        (
            keys::STRUCTURAL_INTEGRITY,
            types::INT,
            MetadataValue::Int(VEHICLE_INTEGRITY),
        ),
        (keys::VARIANT, types::INT, MetadataValue::Int(0)),
        (
            keys::NAME,
            types::STRING,
            MetadataValue::String(String::new()),
        ),
        (keys::OWNER, types::LONG, MetadataValue::Long(-1)),
        (keys::HURT_TICKS, types::INT, MetadataValue::Int(0)),
        (keys::HURT_DIRECTION, types::INT, MetadataValue::Int(1)),
        (keys::LEASH_HOLDER, types::LONG, MetadataValue::Long(-1)),
        (38, types::FLOAT, MetadataValue::Float(1.0)),
        (53, types::FLOAT, MetadataValue::Float(width)),
        (54, types::FLOAT, MetadataValue::Float(height)),
        (
            keys::ALWAYS_SHOW_NAME,
            types::BYTE,
            MetadataValue::Byte(255),
        ),
    ]
}

/// `HAS_COMMAND_BLOCK` (PMMP `EntityMetadataProperties`).
const HAS_COMMAND_BLOCK: u32 = 70;

/// Coffre d'un bateau ou d'un wagonnet : type de conteneur (BDS : 34 pour le bateau, 10 pour le
/// wagonnet) et 27 cases, index 44 et 45 de l'AddActor (`chestents3.json`). Wagonnet à entonnoir : type 11 et
/// 5 cases ; à bloc de commande : type 16 et 1 case (BDS 1.26.66.1, `/summon`).
fn push_chest_metadata(kind: MobKind, base: &mut EntityBase) {
    let (container_type, slots) = match kind {
        MobKind::ChestBoat => (34, super::entity_inventory::ENTITY_CHEST_SLOTS as i32),
        MobKind::ChestMinecart => (10, super::entity_inventory::ENTITY_CHEST_SLOTS as i32),
        MobKind::HopperMinecart => (11, 5),
        MobKind::CommandBlockMinecart => (16, 1),
        _ => return,
    };
    base.metadata.push((
        keys::CONTAINER_TYPE,
        types::BYTE,
        MetadataValue::Byte(container_type),
    ));
    base.metadata
        .push((keys::CONTAINER_SIZE, types::INT, MetadataValue::Int(slots)));
}

/// Remplace le champ de drapeaux (clé 0).
pub fn set_flags(base: &mut EntityBase, flags: i64) {
    set_meta(base, keys::FLAGS, types::LONG, MetadataValue::Long(flags));
}

/// Pose ou remplace une métadonnée ; renvoie `true` si la valeur a changé.
pub fn set_meta(base: &mut EntityBase, key: u32, ty: u32, value: MetadataValue) -> bool {
    if let Some(entry) = base.metadata.iter_mut().find(|(k, _, _)| *k == key) {
        if entry.2 == value {
            return false;
        }
        entry.1 = ty;
        entry.2 = value;
        return true;
    }
    base.metadata.push((key, ty, value));
    true
}

/// Lit une métadonnée entière (Int ou Byte).
pub fn meta_int(base: &EntityBase, key: u32) -> Option<i32> {
    base.metadata
        .iter()
        .find(|(k, _, _)| *k == key)
        .and_then(|(_, _, v)| match v {
            MetadataValue::Int(i) => Some(*i),
            MetadataValue::Byte(b) => Some(i32::from(*b)),
            _ => None,
        })
}

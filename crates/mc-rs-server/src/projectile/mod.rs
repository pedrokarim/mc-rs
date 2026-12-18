//! Projectiles lancés par les joueurs, port de PMMP `entity/projectile/*` : flèche, boule de neige,
//! œuf, perle de l'Ender, fiole d'expérience, potions jetables et persistantes, trident. Le
//! mouvement suit `Entity::onUpdate` (traînée avant la gravité, `Projectile::move` par lancer de
//! rayon), la diffusion suit `Entity::updateMovement`. Les effets sur le reste du monde (dégâts,
//! téléportation, effets de potion, ramassage) passent par [`World`] après le tick.

pub mod cloud;
pub mod eye_of_ender;
pub mod firework;
pub mod fishing;
pub mod ray;
mod storage;
pub(crate) mod trident;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{entity_flags, ItemStack, MetadataValue, TakeItemActor};
use mc_rs_proto::packets::world::{LevelEvent, LevelSoundEvent, UpdateBlock};
use mc_rs_raknet::Reliability;
use rand::Rng;

use crate::combat_packets::{self, actor_event};
use crate::connection::Connection;
use crate::enchantments::EnchantmentKind;
use crate::entity::EntityBase;
use crate::entity_culling::{self, VisibilityTransition};
use crate::inventory_manager::InvKey;
use crate::item_extra_data::enchantment_level;
use crate::lightning::Lightning;
use crate::player::damage::{
    Attacker, AttackerKind, ChildProjectile, DamageCause, DamageModifier, DamageSource,
};
use crate::player::world::World;
use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;
use crate::world::tick::WorldState;
use crate::world::worlds::Worlds;

use cloud::EffectCloud;
use firework::Firework;
use fishing::FishingHook;
use ray::{Aabb, RayHit, Vec3};

/// Un tick de jeu (20 par seconde) tous les 5 ticks serveur.
const SERVER_TICKS_PER_GAME_TICK: u32 = 5;
/// `Entity::MOTION_THRESHOLD` : composante de mouvement annulée en dessous.
const MOTION_THRESHOLD: f64 = 0.000_01;
/// Le lanceur ne peut pas être touché pendant les 5 premiers ticks (`Projectile::move`).
const OWNER_GRACE_TICKS: u32 = 5;
/// Une flèche plantée disparaît après une minute (`Arrow::entityBaseTick`).
const ARROW_STUCK_TICKS: u32 = 1200;
/// Ticks de jeu entre le tir d'une flèche et son son `reappeared`, qu'elle vole encore ou soit déjà
/// plantée (BDS 1.26.66.1 : arc du joueur dans `fleches/tir-arc`, squelette dans
/// `survie-combat/squelette-tir`). Ni PMMP ni Allay n'ont ce son.
pub const ARROW_REAPPEARED_TICKS: u32 = 2;

/// Son `disappeared` (au tir) ou `reappeared` d'une flèche, au type `minecraft:arrow` comme chez BDS.
pub fn arrow_sound(sound: &'static str, position: [f32; 3]) -> Vec<u8> {
    LevelSoundEvent::actor_sound(sound, position, "minecraft:arrow", -1, false).encode()
}
/// Dégâts d'une boule de neige sur un blaze.
const SNOWBALL_BLAZE_DAMAGE: i32 = 3;
/// `ParticleIds::ITEM_BREAK` et `SNOWBALL_POOF`.
const PARTICLE_ITEM_BREAK: i32 = 14;
const PARTICLE_SNOWBALL_POOF: i32 = 15;
/// `PotionSplashParticle::DEFAULT_COLOR` en ARGB.
const DEFAULT_SPLASH_COLOR: u32 = 0xFF38_5DC6;
/// Taille d'un joueur (`Human::getInitialSizeInfo`).
pub(crate) const PLAYER_WIDTH: f64 = 0.6;
const PLAYER_HEIGHT: f64 = 1.8;

/// Métadonnées d'entité (`EntityMetadataProperties`) et leurs types réseau.
mod meta {
    pub const FLAGS: u32 = 0;
    pub const COLOR: u32 = 3;
    pub const NAMETAG: u32 = 4;
    pub const OWNER_EID: u32 = 5;
    pub const TARGET_EID: u32 = 6;
    pub const POTION_AUX_VALUE: u32 = 36;
    pub const LEAD_HOLDER_EID: u32 = 37;
    pub const SCALE: u32 = 38;
    pub const BOUNDING_BOX_WIDTH: u32 = 53;
    pub const BOUNDING_BOX_HEIGHT: u32 = 54;
    pub const ALWAYS_SHOW_NAMETAG: u32 = 81;
    pub const SCORE_TAG: u32 = 84;

    pub const TYPE_BYTE: u32 = 0;
    pub const TYPE_SHORT: u32 = 1;
    pub const TYPE_INT: u32 = 2;
    pub const TYPE_FLOAT: u32 = 3;
    pub const TYPE_STRING: u32 = 4;
    pub const TYPE_LONG: u32 = 7;

    /// `EntityMetadataFlags` absents de `entity_flags`.
    pub const FLAG_CRITICAL: i64 = 1 << 13;
    pub const FLAG_LINGER: i64 = 1 << 47;
    pub const FLAG_ENCHANTED: i64 = 1 << 52;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectileKind {
    Arrow,
    Snowball,
    Egg,
    EnderPearl,
    ExperienceBottle,
    SplashPotion,
    Trident,
    /// Boule de glace du frostbite (`ice_ball.json` de bedrock-samples 1.26.70.3 : gravité 0,03, aucun dégât,
    /// recul, disparaît au contact).
    IceBall,
    /// Charge tirée par un mob (boule de feu du ghast et du blaze, balle du shulker, charge de vent du
    /// breeze, crâne du wither, boule du dragon) : trajet droit, sans gravité ni traînée, dégâts fixes,
    /// disparaît au premier contact.
    // shortcut: trajet, dégâts et absence d'explosion repris de l'ancien `arrow_entity.rs`, sans référence (PMMP n'a pas ces entités) ; à relever sur BDS avec un blaze, un ghast et un shulker.
    Charge(&'static str),
}

impl ProjectileKind {
    /// `getNetworkTypeId`.
    pub fn actor_type(self) -> &'static str {
        match self {
            Self::Arrow => "minecraft:arrow",
            Self::Snowball => "minecraft:snowball",
            Self::Egg => "minecraft:egg",
            Self::EnderPearl => "minecraft:ender_pearl",
            Self::ExperienceBottle => "minecraft:xp_bottle",
            Self::SplashPotion => "minecraft:splash_potion",
            Self::Trident => "minecraft:thrown_trident",
            Self::IceBall => "minecraft:ice_ball",
            Self::Charge(actor_type) => actor_type,
        }
    }

    /// `getInitialSizeInfo` : (largeur, hauteur).
    fn size(self) -> (f64, f64) {
        match self {
            Self::Trident => (0.25, 0.35),
            // `collision_box` de `small_fireball.json` et de `fireball.json`.
            Self::Charge(SMALL_FIREBALL | DRAGON_FIREBALL) => (0.31, 0.31),
            Self::Charge(GHAST_FIREBALL) => (1.0, 1.0),
            _ => (0.25, 0.25),
        }
    }

    /// `getInitialGravity`.
    fn gravity(self) -> f64 {
        match self {
            Self::Arrow | Self::SplashPotion => 0.05,
            Self::ExperienceBottle => 0.07,
            Self::Trident => 0.1,
            Self::Snowball | Self::Egg | Self::EnderPearl | Self::IceBall => 0.03,
            // `gravity` de `llama_spit.json`.
            Self::Charge(LLAMA_SPIT) => 0.06,
            Self::Charge(_) => 0.0,
        }
    }

    /// `getInitialDragMultiplier` : 0,01 pour tous, sauf les charges des mobs.
    fn drag(self) -> f64 {
        match self {
            Self::Charge(_) => 0.0,
            _ => 0.01,
        }
    }

    /// Dégâts de base (`Projectile::$damage`).
    fn base_damage(self) -> f64 {
        match self {
            Self::Arrow => 2.0,
            Self::Trident => 8.0,
            // `impact_damage` 1 de `wind_charge_projectile.json` (bedrock-samples 1.26.70.3).
            Self::Charge(crate::player::items::WIND_CHARGE) => 1.0,
            _ => 0.0,
        }
    }

    /// `Throwable` : disparaît en touchant un bloc.
    fn is_throwable(self) -> bool {
        matches!(
            self,
            Self::Snowball
                | Self::Egg
                | Self::EnderPearl
                | Self::ExperienceBottle
                | Self::SplashPotion
                | Self::IceBall
                | Self::Charge(_)
        )
    }
}

/// `Arrow::PICKUP_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pickup {
    None,
    Any,
    Creative,
}

/// Un projectile en vol ou planté.
#[derive(Debug, Clone)]
pub struct Projectile {
    pub kind: ProjectileKind,
    unique_id: i64,
    pub position: Vec3,
    pub motion: Vec3,
    pub yaw: f64,
    pub pitch: f64,
    last_position: Vec3,
    last_yaw: f64,
    last_pitch: f64,
    last_motion: Vec3,
    /// Runtime ID du lanceur.
    pub owner: Option<u64>,
    pub dimension: i32,
    ticks_lived: u32,
    on_ground: bool,
    /// Bloc où le projectile est planté (`Projectile::$blockHit`).
    block_hit: Option<[i32; 3]>,
    pub damage: f64,
    pub fire_ticks: i32,
    pub critical: bool,
    pub punch: f64,
    pub pickup: Pickup,
    collide_ticks: u32,
    /// Potion : `PotionTypeIds`, et persistante ou non.
    pub potion: u16,
    pub linger: bool,
    /// Trident : l'objet lancé, rendu au ramassage.
    pub item: ItemStack,
    pub spawned_in_creative: bool,
    /// Trident : niveau de Loyauté, retour en cours, emplacement où le rendre (Allay
    /// `EntityThrownTridentPhysicsComponentImpl`, PMMP n'a pas la Loyauté).
    pub loyalty: u8,
    returning: bool,
    pub favored_slot: Option<u8>,
    /// Lanceur vivant et hors spectateur ce tick : sa dimension et ses yeux.
    owner_eye: Option<(i32, Vec3)>,
    /// Flèche d'arbalète (Allay `ItemCrossbowBaseComponentImpl`).
    pub crossbow: bool,
    /// Nombre de cibles que la flèche peut traverser avant son dernier impact.
    pub piercing_level: u8,
    piercing_passes: u8,
    /// Entités déjà traversées : la flèche peut les retoucher au tick suivant, sans dégât ni traversée de plus.
    pierced: Vec<u64>,
    can_collide: bool,
    no_client_predictions: bool,
    despawn: bool,
    metadata_dirty: bool,
    /// Paquets d'entité pour ceux qui la voient (secousse de la flèche).
    pending: Vec<(u32, Vec<u8>)>,
    send_move: bool,
    send_motion: bool,
    /// Cible poursuivie par une charge à tête chercheuse (balle du shulker).
    homing: Option<u64>,
    /// Ticks avant l'explosion de la boule de feu du ghast qui a touché quelque chose.
    fuse: Option<u8>,
    /// Son `reappeared` deux ticks après le tir : flèches d'arc et d'arbalète, trident du joueur, flèches et
    /// potions des mobs.
    pub reappears: bool,
    /// Projectile d'un distributeur : montré aux joueurs seulement après son premier tick. BDS 1.26.70.3 envoie le
    /// premier AddActor d'une flèche à sa position après un tick, et jamais celui d'une boule de neige ou d'un œuf
    /// qui touche un pot dès ce tick (harnais `survie-regles/projectiles-cassent` et `distributeur-projectiles`).
    hidden_until_moved: bool,
    /// Flèche tirée à l'arc par un joueur : AddActor invisible, puis étiquette et MOVING au tick suivant (BDS
    /// 1.26.70.3, `fleches-joueurs/tension-*`).
    pub bow_shot: bool,
    /// Projectile de `/summon` (`Projectile::summoned`) : invisible à l'apparition, puis visible au tick suivant.
    summoned: bool,
    /// Lancé à la main (`Projectile::thrown_by_hand`) : son `reappeared` au deuxième tick.
    thrown: bool,
    /// Paquets envoyés juste après l'AddActor, dans une seconde diffusion (les sons du lancer).
    after_spawn: Vec<(u32, Vec<u8>)>,
}

/// `Location::getDirectionVector` en double précision.
pub fn direction(yaw: f32, pitch: f32) -> Vec3 {
    let (yaw, pitch) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
    let xz = pitch.cos();
    [-xz * yaw.sin(), -pitch.sin(), xz * yaw.cos()]
}

fn length_squared(v: Vec3) -> f64 {
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2]
}

fn to_f32(v: Vec3) -> [f32; 3] {
    [v[0] as f32, v[1] as f32, v[2] as f32]
}

fn to_f64(v: [f32; 3]) -> Vec3 {
    [f64::from(v[0]), f64::from(v[1]), f64::from(v[2])]
}

/// `Color::mix` d'effets répétés selon leur niveau (bulles d'une potion), en ARGB.
pub fn mix_effect_colors(effects: &[crate::effects::EffectInstance]) -> Option<u32> {
    let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
    for effect in effects.iter().filter(|e| e.visible) {
        let (er, eg, eb) = effect.kind.color();
        for _ in 0..effect.effect_level() {
            r += u32::from(er);
            g += u32::from(eg);
            b += u32::from(eb);
            n += 1;
        }
    }
    (n > 0).then(|| 0xFF00_0000 | (r / n) << 16 | (g / n) << 8 | (b / n))
}

/// Une entité qu'un projectile peut toucher (`Living` vivant, joueur hors spectateur).
#[derive(Debug, Clone, Copy)]
pub struct Target {
    pub runtime_id: u64,
    pub bbox: Aabb,
    pub eye: Vec3,
    pub is_player: bool,
    /// Type réseau de l'entité (`minecraft:blaze`), pour les dégâts propres à une cible.
    pub actor_type: &'static str,
}

impl Target {
    fn feet(self) -> Vec3 {
        [
            (self.bbox.min[0] + self.bbox.max[0]) / 2.0,
            self.bbox.min[1],
            (self.bbox.min[2] + self.bbox.max[2]) / 2.0,
        ]
    }
}

/// Crachat du lama (`ai::llama`).
pub const LLAMA_SPIT: &str = "minecraft:llama_spit";
/// Petite boule de feu du blaze (`small_fireball.json`).
pub const SMALL_FIREBALL: &str = "minecraft:small_fireball";
/// Boule de feu du ghast (`fireball.json`).
pub const GHAST_FIREBALL: &str = "minecraft:fireball";
/// Ender dragon fireball (`dragon_fireball.json`).
pub const DRAGON_FIREBALL: &str = "minecraft:dragon_fireball";

/// Ce que le tick d'un projectile demande au reste du monde.
#[derive(Debug, Clone)]
enum Event {
    /// Son ou particule pour les joueurs proches de `position`.
    Broadcast {
        dimension: i32,
        position: [f32; 3],
        id: u32,
        payload: Vec<u8>,
    },
    /// `Projectile::onHitEntity` : coup porté par le projectile.
    Damage {
        owner: Option<u64>,
        target: Target,
        damage: f32,
        motion: Vec3,
        is_trident: bool,
        on_fire: bool,
        punch: f64,
        /// Faux pour le crachat du lama et la boule de feu du ghast (`knockback` faux dans leur `impact_damage`).
        knockback: bool,
        /// Impact qui met le feu (`catch_fire` de la petite boule de feu du blaze) : une cible protégée du feu
        /// l'ignore entièrement (BDS 1.26.70.3, `volants-restes/blaze-tirs` : ni coup, ni recul, ni feu sur un
        /// joueur sous Résistance au feu ; `blaze-feu` : sans elle, coup de cause projectile et joueur en feu).
        incendiary: bool,
    },
    StrikeLightning {
        dimension: i32,
        position: [f32; 3],
    },
    /// `EnderPearl::onHit`.
    Teleport {
        owner: u64,
        target: Vec3,
    },
    /// `World::dropExperience`.
    DropXp {
        dimension: i32,
        position: [f32; 3],
        amount: u32,
    },
    /// `SplashPotion::onHit` (potion jetable non persistante).
    Splash {
        dimension: i32,
        position: Vec3,
        area: Aabb,
        potion: u16,
        direct_hit: Option<u64>,
    },
    /// Nuage d'effet d'une potion persistante.
    Cloud(Box<EffectCloud>),
    /// Poussins d'un œuf (Allay `EntityEggPhysicsComponentImpl::trySpawnChickens`).
    Chicks {
        dimension: i32,
        position: [f32; 3],
        count: u32,
    },
    /// Target block hit: statistic sent to the shooter if it is a player.
    TargetHit {
        owner: u64,
        level: u8,
    },
    /// Trident fidèle revenu à son lanceur.
    GiveTrident {
        owner: u64,
        item: ItemStack,
        favored_slot: Option<u8>,
    },
    /// Objet lâché au sol (`World::dropItem`).
    DropItem {
        dimension: i32,
        position: [f32; 3],
        item: ItemStack,
    },
    /// Blocs changés (feu éteint par une potion d'eau).
    Blocks {
        dimension: i32,
        changes: Vec<([i32; 3], u32)>,
    },
    /// Crâne du wither arrivé : effet Wither sur la cible touchée, puis explosion gardée pour la boucle
    /// principale ([`ProjectileManager::take_skull_explosions`]).
    WitherSkull {
        dimension: i32,
        center: [f32; 3],
        owner: Option<u64>,
        hit: Option<Target>,
    },
    /// Explosion d'une charge (boule de feu du ghast), gardée pour la boucle principale
    /// ([`ProjectileManager::take_charge_explosions`]).
    ChargeExplosion {
        dimension: i32,
        explosion: crate::explosion::Explosion,
        owner: Option<u64>,
    },
    /// Évènement appliqué après la diffusion des projectiles (retraits compris).
    AfterSync(Box<Event>),
}

impl Projectile {
    /// Type d'entité envoyé au client : la potion persistante est une potion jetable de mc-rs, mais BDS
    /// 1.26.70.3 l'envoie sous son propre type (`entites/source-lingering_potion`, `objets/projectile-lingering_potion`).
    pub fn actor_type(&self) -> &'static str {
        if self.kind == ProjectileKind::SplashPotion && self.linger {
            "minecraft:lingering_potion"
        } else {
            self.kind.actor_type()
        }
    }

    /// AddActor invisible et sans étiquette, l'étiquette arrivant au tick suivant. Relevé sur BDS 1.26.70.3 pour les
    /// projectiles invoqués, les charges des mobs (`entites/source-wither_skull`, `source-small_fireball`) et la
    /// potion persistante lancée par le joueur (`entites/source-lingering_potion`), et la flèche tirée à l'arc
    /// (`fleches-joueurs/tension-*`).
    // shortcut: boule de neige, œuf, perle, fiole d'expérience et flèche d'arbalète lancées par le joueur gardent l'étiquette dès l'AddActor, faute de relevé ; à reprendre avec une suite qui compare leurs drapeaux.
    fn starts_hidden(&self) -> bool {
        self.summoned
            || self.bow_shot
            || matches!(
                self.kind,
                ProjectileKind::Charge(_) | ProjectileKind::SplashPotion
            )
    }

    /// Projectile lancé depuis `position` (les yeux du lanceur).
    pub fn new(
        kind: ProjectileKind,
        position: Vec3,
        motion: Vec3,
        yaw: f32,
        pitch: f32,
        owner: u64,
        dimension: i32,
    ) -> Self {
        Self {
            kind,
            unique_id: crate::player_registry::next_entity_id(),
            position,
            motion,
            yaw: f64::from(yaw),
            pitch: f64::from(pitch),
            last_position: position,
            last_yaw: f64::from(yaw),
            last_pitch: f64::from(pitch),
            last_motion: [0.0; 3],
            owner: Some(owner),
            dimension,
            ticks_lived: 0,
            on_ground: false,
            block_hit: None,
            damage: kind.base_damage(),
            fire_ticks: 0,
            critical: false,
            punch: 0.0,
            pickup: Pickup::Any,
            collide_ticks: 0,
            potion: 0,
            linger: false,
            item: ItemStack::AIR,
            spawned_in_creative: false,
            loyalty: 0,
            returning: false,
            favored_slot: None,
            owner_eye: None,
            crossbow: false,
            piercing_level: 0,
            piercing_passes: 0,
            pierced: Vec::new(),
            can_collide: true,
            no_client_predictions: false,
            despawn: false,
            metadata_dirty: false,
            pending: Vec::new(),
            send_move: false,
            send_motion: false,
            homing: None,
            fuse: None,
            reappears: kind == ProjectileKind::Arrow,
            hidden_until_moved: false,
            bow_shot: false,
            summoned: false,
            thrown: false,
            after_spawn: Vec::new(),
        }
    }

    /// Lancer à la main d'un objet (`ProjectileItem::onClickAir`), relevé sur BDS 1.26.70.3 (suite `objets`,
    /// harnais `projectile-*`) : l'entité part de `eyes`, 0,1 bloc plus bas pour la boule de neige. Le projectile
    /// porte ses sons, avec son type et son identifiant : `disappeared` 0,125 bloc au-dessus de lui et `throw`
    /// 0,15 bloc devant les yeux et 0,3 bloc plus bas (0,2 pour l'œuf) dans le tick de l'AddActor, puis
    /// `reappeared` au centre de sa boîte au deuxième tick.
    #[allow(clippy::too_many_arguments)]
    pub fn thrown_by_hand(
        kind: ProjectileKind,
        linger: bool,
        eyes: Vec3,
        motion: Vec3,
        yaw: f32,
        pitch: f32,
        owner: u64,
        dimension: i32,
    ) -> Self {
        let drop = if kind == ProjectileKind::Snowball {
            0.1
        } else {
            0.0
        };
        let start = [eyes[0], eyes[1] - drop, eyes[2]];
        let mut projectile = Self::new(kind, start, motion, yaw, pitch, owner, dimension);
        projectile.thrown = true;
        projectile.linger = linger;
        let mut disappeared = start;
        disappeared[1] += projectile.disappeared_height();
        let (sin, cos) = f64::from(yaw).to_radians().sin_cos();
        let below = if kind == ProjectileKind::Egg {
            0.2
        } else {
            0.3
        };
        let throw = [eyes[0] - sin * 0.15, eyes[1] - below, eyes[2] + cos * 0.15];
        for (sound, at) in [
            (LevelSoundEvent::DISAPPEARED, disappeared),
            (LevelSoundEvent::THROW, throw),
        ] {
            let payload = LevelSoundEvent::actor_sound(
                sound,
                to_f32(at),
                projectile.actor_type(),
                projectile.unique_id,
                false,
            )
            .encode();
            projectile
                .after_spawn
                .push((packet_id::LEVEL_SOUND_EVENT, payload));
        }
        projectile
    }

    /// Projectile de `/summon` aux pieds donnés, immobile, sans lanceur, sous l'identifiant réservé par la commande.
    /// BDS 1.26.66.1 (flèche, boule de neige, œuf, fiole d'expérience, potion jetable, charge de vent) : AddActor
    /// sans CAN_SHOW_NAMETAG et avec INVISIBLE, son `disappeared`, SetActorData complet ; au tick suivant
    /// CAN_SHOW_NAMETAG sans INVISIBLE, sans mouvement ; au deuxième la chute commence, son `reappeared` au
    /// centre de la boîte et MOVING tant que le projectile bouge (`summoned_tick`).
    // shortcut: ramassage d'une flèche invoquée non relevé sur BDS (ramassable par tous ici, comme celle d'un
    // distributeur), à mesurer avec un joueur qui passe dessus
    pub fn summoned(kind: ProjectileKind, unique_id: i64, feet: [f32; 3], dimension: i32) -> Self {
        let mut projectile = Self::aimed(kind, feet, [0.0; 3], dimension);
        projectile.unique_id = unique_id;
        projectile.yaw = 0.0;
        projectile.pitch = 0.0;
        projectile.last_yaw = 0.0;
        projectile.last_pitch = 0.0;
        projectile.reappears = false;
        projectile.summoned = true;
        projectile
    }

    /// Hauteur du son `disappeared` d'un projectile invoqué au-dessus de ses pieds : 0,9 pour la flèche et la
    /// charge de vent, 0,125 pour les autres (BDS 1.26.66.1, mêmes valeurs sur chaque invocation).
    fn disappeared_height(&self) -> f64 {
        match self.kind {
            ProjectileKind::Arrow | ProjectileKind::Charge(_) => 0.9,
            _ => 0.125,
        }
    }

    /// Paquets qui suivent l'AddActor d'un projectile invoqué : son `disappeared`, puis toutes les métadonnées.
    fn summoned_spawn_packets(&self) -> Vec<(u32, Vec<u8>)> {
        let mut position = self.position;
        position[1] += self.disappeared_height();
        let sound = LevelSoundEvent::actor_sound(
            LevelSoundEvent::DISAPPEARED,
            to_f32(position),
            self.actor_type(),
            self.unique_id,
            false,
        )
        .encode();
        vec![
            (packet_id::LEVEL_SOUND_EVENT, sound),
            (packet_id::SET_ACTOR_DATA, self.base().actor_data_packet()),
        ]
    }

    /// Projectile sans lanceur joueur, regard tiré du mouvement comme dans `move_by` ; `motion` en blocs par
    /// tick de jeu.
    fn aimed(kind: ProjectileKind, position: [f32; 3], motion: [f32; 3], dimension: i32) -> Self {
        let motion = to_f64(motion);
        let horizontal = (motion[0] * motion[0] + motion[2] * motion[2]).sqrt();
        let yaw = motion[0].atan2(motion[2]).to_degrees() as f32;
        let pitch = motion[1].atan2(horizontal).to_degrees() as f32;
        let mut projectile = Self::new(kind, to_f64(position), motion, yaw, pitch, 0, dimension);
        projectile.owner = None;
        projectile
    }

    /// Item released by an ominous item spawner (`ominous_item_spawner.rs`), shot downward. BDS 1.26.70.3 sends, in
    /// one tick, AddActor, `disappeared`, then `extra` (the spawner's `spawn_item` sound): the `/summon` path.
    pub fn from_item_spawner(
        kind: ProjectileKind,
        position: [f32; 3],
        motion: [f32; 3],
        dimension: i32,
        potion: (u16, bool),
        extra: Vec<(u32, Vec<u8>)>,
    ) -> Self {
        let mut projectile = Self::aimed(kind, position, motion, dimension);
        (projectile.potion, projectile.linger) = potion;
        projectile.after_spawn = extra;
        projectile
    }

    /// Projectile shot by a mob: arrow, splash potion or charge. A mob's arrow cannot be picked up.
    pub fn from_mob(
        kind: ProjectileKind,
        position: [f32; 3],
        motion: [f32; 3],
        owner: u64,
        dimension: i32,
    ) -> Self {
        let mut projectile = Self::aimed(kind, position, motion, dimension);
        projectile.owner = Some(owner);
        projectile.pickup = Pickup::None;
        // BDS 1.26.66.1 (`special.json`): the witch's potion also has its `reappeared`, and the llama spit on
        // 1.26.70.3 (`monstres/lama`), like the dragon fireball (`dragon/vol`).
        projectile.reappears = matches!(
            kind,
            ProjectileKind::Arrow
                | ProjectileKind::SplashPotion
                | ProjectileKind::Charge(
                    LLAMA_SPIT | SMALL_FIREBALL | GHAST_FIREBALL | DRAGON_FIREBALL
                )
        );
        projectile
    }

    /// Projectile d'un distributeur, sans lanceur : la flèche est ramassable par tous.
    pub fn from_dispenser(
        kind: ProjectileKind,
        position: [f32; 3],
        motion: [f32; 3],
        dimension: i32,
    ) -> Self {
        let mut projectile = Self::aimed(kind, position, motion, dimension);
        projectile.hidden_until_moved = true;
        projectile
    }

    /// Charge qui poursuit `target` (balle du shulker).
    pub fn with_homing(mut self, target: Option<u64>) -> Self {
        self.homing = target;
        self
    }

    pub fn runtime_id(&self) -> u64 {
        self.unique_id as u64
    }

    fn bbox(&self) -> Aabb {
        let (width, height) = self.kind.size();
        Aabb::of_entity(self.position, width, height)
    }

    /// Enchantements de l'arc qui tire la flèche (PMMP `Bow::onReleaseUsing`) : Frappe, Puissance
    /// (+ (niveau + 1) / 2 aux dégâts de base), Flamme. Joueur et mobs : sur BDS 1.26.66.1, un squelette
    /// à l'arc Puissance II retire 6 et 7 points en normal, un arc nu 3 ou 4 (`ranged.json`, `skeldmg.json`).
    pub fn apply_bow(&mut self, bow: &ItemStack) {
        use crate::enchantments::EnchantmentKind;
        use crate::item_extra_data::enchantment_level;
        let punch = enchantment_level(bow, EnchantmentKind::Punch);
        if punch > 0 {
            self.punch = f64::from(punch);
        }
        let power = enchantment_level(bow, EnchantmentKind::Power);
        if power > 0 {
            self.damage += (f64::from(power) + 1.0) / 2.0;
        }
        if enchantment_level(bow, EnchantmentKind::Flame) > 0 {
            self.set_on_fire(self.fire_ticks / 20 + 100);
        }
    }

    /// `Entity::setOnFire`.
    pub fn set_on_fire(&mut self, seconds: i32) {
        let ticks = seconds * 20;
        if ticks > self.fire_ticks {
            self.fire_ticks = ticks;
        }
        self.metadata_dirty = true;
    }

    /// `Entity::syncNetworkData` et ses surcharges (flèche, potion, trident).
    fn metadata(&self) -> Vec<(u32, u32, MetadataValue)> {
        let (width, height) = self.kind.size();
        let mut flags = entity_flags::HAS_GRAVITY | entity_flags::CAN_SHOW_NAMETAG;
        // BDS 1.26.70.3 (`entites/source-shulker_bullet`) : la balle du shulker part sans HAS_COLLISION.
        if self.kind != ProjectileKind::Charge("minecraft:shulker_bullet") {
            flags |= entity_flags::HAS_COLLISION;
        }
        if self.starts_hidden() && self.ticks_lived == 0 {
            flags = (flags & !entity_flags::CAN_SHOW_NAMETAG) | entity_flags::INVISIBLE;
        } else if (self.summoned || self.bow_shot) && length_squared(self.motion) != 0.0 {
            flags |= entity_flags::MOVING;
        }
        if self.no_client_predictions {
            flags |= entity_flags::NO_AI;
        }
        if self.fire_ticks > 0 {
            flags |= entity_flags::ONFIRE;
        }
        if self.critical {
            flags |= meta::FLAG_CRITICAL;
        }
        if self.kind == ProjectileKind::SplashPotion && self.linger {
            flags |= meta::FLAG_LINGER;
        }
        if self.kind == ProjectileKind::Trident
            && crate::item_extra_data::ItemExtraData::parse(&self.item.extra_data)
                .is_some_and(|d| d.nbt.as_ref().is_some_and(|nbt| nbt.get("ench").is_some()))
        {
            flags |= meta::FLAG_ENCHANTED;
        }
        let mut out = vec![
            (meta::FLAGS, meta::TYPE_LONG, MetadataValue::Long(flags)),
            (meta::COLOR, meta::TYPE_BYTE, MetadataValue::Byte(0)),
            (
                meta::NAMETAG,
                meta::TYPE_STRING,
                MetadataValue::String(String::new()),
            ),
            (
                meta::OWNER_EID,
                meta::TYPE_LONG,
                MetadataValue::Long(self.owner.map_or(-1, crate::player_registry::unique_id_of)),
            ),
            (meta::TARGET_EID, meta::TYPE_LONG, MetadataValue::Long(0)),
            (
                meta::LEAD_HOLDER_EID,
                meta::TYPE_LONG,
                MetadataValue::Long(-1),
            ),
            (meta::SCALE, meta::TYPE_FLOAT, MetadataValue::Float(1.0)),
            (
                meta::BOUNDING_BOX_WIDTH,
                meta::TYPE_FLOAT,
                MetadataValue::Float(width as f32),
            ),
            (
                meta::BOUNDING_BOX_HEIGHT,
                meta::TYPE_FLOAT,
                MetadataValue::Float(height as f32),
            ),
            (
                meta::ALWAYS_SHOW_NAMETAG,
                meta::TYPE_BYTE,
                MetadataValue::Byte(0),
            ),
            (
                meta::SCORE_TAG,
                meta::TYPE_STRING,
                MetadataValue::String(String::new()),
            ),
        ];
        if self.kind == ProjectileKind::SplashPotion {
            out.push((
                meta::POTION_AUX_VALUE,
                meta::TYPE_SHORT,
                MetadataValue::Short(self.potion as i16),
            ));
        }
        out
    }

    /// L'entité réseau dans son état courant (AddActor, MoveActorAbsolute, SetActorMotion).
    fn base(&self) -> EntityBase {
        let mut base = EntityBase::new(
            self.actor_type(),
            self.actor_type(),
            "",
            to_f32(self.position),
            Vec::new(),
            self.metadata(),
        );
        base.entity_unique_id = self.unique_id;
        base.entity_runtime_id = self.unique_id as u64;
        base.velocity = to_f32(self.motion);
        base.yaw = self.yaw as f32;
        base.pitch = self.pitch as f32;
        base.head_yaw = self.yaw as f32;
        base.body_yaw = self.yaw as f32;
        base.dimension = self.dimension;
        base
    }

    fn broadcast(&self, events: &mut Vec<Event>, id: u32, payload: Vec<u8>) {
        events.push(Event::Broadcast {
            dimension: self.dimension,
            position: to_f32(self.position),
            id,
            payload,
        });
    }

    /// `land` sound of a bottle breaking, with the type and ID of the projectile, where it hits (BDS 1.26.70.3,
    /// suite `objets`, `projectile-splash_potion` and `projectile-experience_bottle`; `glass` in PMMP).
    fn land_sound(&self, events: &mut Vec<Event>) {
        let payload = self.land_sound_payload();
        self.broadcast(events, packet_id::LEVEL_SOUND_EVENT, payload);
    }

    fn land_sound_payload(&self) -> Vec<u8> {
        LevelSoundEvent::actor_sound(
            LevelSoundEvent::LAND,
            to_f32(self.position),
            self.actor_type(),
            self.unique_id,
            false,
        )
        .encode()
    }

    /// `spawn_aoe_cloud` of `dragon_fireball.json`, on a block or an entity. BDS 1.26.70.3 (`dragon/vol`): the
    /// splash particle in the potion colour at the impact, then, one tick later, the breath cloud at the centre of
    /// the block and the `explode` sound (`hit_sound`) at the impact.
    fn dragon_breath(&mut self, events: &mut Vec<Event>) {
        let effects = crate::player::items::potion_effects(u32::from(cloud::DRAGON_BREATH_POTION));
        let color = mix_effect_colors(&effects).unwrap_or(DEFAULT_SPLASH_COLOR);
        self.level_event(events, LevelEvent::PARTICLE_SPLASH, color as i32);
        let sound = LevelSoundEvent::actor_sound(
            LevelSoundEvent::EXPLODE,
            to_f32(self.position),
            self.actor_type(),
            self.unique_id,
            false,
        )
        .encode();
        let cloud = EffectCloud::new(
            EffectCloud::at_block(self.position),
            self.dimension,
            self.owner,
            cloud::DRAGON_BREATH,
            cloud::DRAGON_BREATH_POTION,
            effects,
        )
        .with_spawn_sound(sound);
        events.push(Event::Cloud(Box::new(cloud)));
        self.despawn = true;
    }

    /// Son du trident (lancé, planté, de retour), au type `minecraft:thrown_trident` comme BDS 1.26.70.3
    /// (`armes/trident-lancer`).
    fn sound(&self, events: &mut Vec<Event>, sound: &'static str) {
        let payload = LevelSoundEvent::actor_sound(
            sound,
            to_f32(self.position),
            self.actor_type(),
            -1,
            false,
        )
        .encode();
        self.broadcast(events, packet_id::LEVEL_SOUND_EVENT, payload);
    }

    fn level_event(&self, events: &mut Vec<Event>, event_id: i32, data: i32) {
        let payload = LevelEvent {
            event_id,
            position: to_f32(self.position),
            event_data: data,
        }
        .encode();
        self.broadcast(events, packet_id::LEVEL_EVENT, payload);
    }

    /// `Entity::hasMovementUpdate`, avec `Projectile` : immobile une fois planté.
    fn has_movement_update(&self) -> bool {
        self.block_hit.is_none() && (length_squared(self.motion) != 0.0 || !self.on_ground)
    }

    /// `Projectile::canCollideWith` (et `Trident` : pas son lanceur, pas après un coup).
    fn can_collide_with(&self, target: &Target) -> bool {
        if self.on_ground {
            return false;
        }
        if self.kind == ProjectileKind::Trident
            && (!self.can_collide || Some(target.runtime_id) == self.owner)
        {
            return false;
        }
        true
    }

    /// `getResultDamage` : la flèche dépend de sa vitesse et du coup critique, les fioles et les
    /// potions ne frappent pas (-1).
    ///
    /// Flèche : vitesse × 2 arrondie au-dessus (`power_multiplier` et `ceil_pre_critical_damage` de `arrow.json`),
    /// puis le bonus du coup critique, un réel. BDS 1.26.70.3 (`fleches-joueurs/tension-*`, arc tendu à fond à
    /// 5 blocs) : 6 points plus un bonus de 0,19 à 4,27 sur huit tirs ; tendu à moitié, 3 points tout rond.
    // shortcut: bonus critique tiré uniformément sur [0, d/2 + 2[ (la loi entière de Java passée en réel), loi supposée d'après huit tirs ; à reprendre avec une vingtaine de tirs relevés.
    fn result_damage(&self, rng: &mut impl Rng) -> f32 {
        match self.kind {
            // Allay : une flèche d'arbalète tirée par un joueur est toujours critique, et ses
            // bornes de critique (`max(10, min(9, …))`) donnent 10.
            ProjectileKind::Arrow if self.crossbow && self.critical => 10.0,
            ProjectileKind::Arrow => {
                let base = (length_squared(self.motion).sqrt() * self.damage.ceil()).ceil() as i32;
                if self.critical {
                    base as f32 + rng.gen::<f32>() * (base / 2 + 2) as f32
                } else {
                    base as f32
                }
            }
            ProjectileKind::ExperienceBottle | ProjectileKind::SplashPotion => -1.0,
            _ => self.damage.ceil() as f32,
        }
    }

    /// Un tick de jeu : `Entity::onUpdate`.
    fn update(
        &mut self,
        cache: &mut ChunkCache,
        targets: &[Target],
        thundering: bool,
        events: &mut Vec<Event>,
    ) {
        if self.summoned && self.ticks_lived == 0 {
            self.ticks_lived = 1;
            self.pending.push((
                packet_id::SET_ACTOR_DATA,
                self.base().metadata_delta_packet(&[meta::FLAGS]),
            ));
            return;
        }
        if self.returning {
            self.update_returning(events);
        } else if self.has_movement_update() {
            self.steer(targets);
            // `Entity::tryChangeMovement`, traînée appliquée avant la gravité.
            let friction = 1.0 - self.kind.drag();
            let my = self.motion[1] * friction - self.kind.gravity();
            self.motion = [self.motion[0] * friction, my, self.motion[2] * friction];
            for c in &mut self.motion {
                if c.abs() <= MOTION_THRESHOLD {
                    *c = 0.0;
                }
            }
            if length_squared(self.motion) != 0.0 {
                self.move_by(self.motion, cache, targets, thundering, events);
            }
        }
        self.update_movement();
        self.base_tick(cache);
        if let Some(fuse) = self.fuse.as_mut() {
            if *fuse == 0 {
                self.despawn = true;
                events.push(Event::ChargeExplosion {
                    dimension: self.dimension,
                    explosion: crate::explosion::Explosion::new(
                        crate::explosion::ExplosionSource::Ghast,
                        to_f32(self.position),
                    ),
                    owner: self.owner,
                });
            } else {
                *fuse -= 1;
            }
        }
        // Flèches d'arc et d'arbalète : `reappeared` deux ticks après le tir (BDS 1.26.70.3, `fleches/tir-arc`,
        // `armes/arbalete-charge`).
        if self.reappears && self.ticks_lived == ARROW_REAPPEARED_TICKS {
            let payload = LevelSoundEvent::actor_sound(
                LevelSoundEvent::REAPPEARED,
                to_f32(self.position),
                self.actor_type(),
                -1,
                false,
            )
            .encode();
            self.broadcast(events, packet_id::LEVEL_SOUND_EVENT, payload);
        }
        if self.summoned && self.ticks_lived == ARROW_REAPPEARED_TICKS {
            self.summoned_tick(events);
        }
        if self.thrown && self.ticks_lived == ARROW_REAPPEARED_TICKS {
            let mut center = self.position;
            center[1] += self.kind.size().1 / 2.0;
            let payload = LevelSoundEvent::actor_sound(
                LevelSoundEvent::REAPPEARED,
                to_f32(center),
                self.actor_type(),
                self.unique_id,
                false,
            )
            .encode();
            self.broadcast(events, packet_id::LEVEL_SOUND_EVENT, payload);
        }
    }

    /// Deuxième tick d'un projectile invoqué : son `reappeared` au centre de la boîte, MOVING s'il tombe.
    fn summoned_tick(&mut self, events: &mut Vec<Event>) {
        let mut center = self.position;
        center[1] += self.kind.size().1 / 2.0;
        let payload = LevelSoundEvent::actor_sound(
            LevelSoundEvent::REAPPEARED,
            to_f32(center),
            self.actor_type(),
            self.unique_id,
            false,
        )
        .encode();
        self.broadcast(events, packet_id::LEVEL_SOUND_EVENT, payload);
        if length_squared(self.motion) != 0.0 {
            self.pending.push((
                packet_id::SET_ACTOR_DATA,
                self.base().metadata_delta_packet(&[meta::FLAGS]),
            ));
        }
    }

    /// Charge à tête chercheuse : la vitesse garde sa norme et tourne d'un quart vers le centre de la cible à
    /// chaque tick de jeu.
    // shortcut: virage d'un quart par tick repris de l'ancien `arrow_entity.rs`, sans référence ; à relever sur BDS avec un shulker.
    fn steer(&mut self, targets: &[Target]) {
        let Some(target) = self
            .homing
            .and_then(|id| targets.iter().find(|t| t.runtime_id == id))
        else {
            return;
        };
        let center = [
            (target.bbox.min[0] + target.bbox.max[0]) / 2.0,
            (target.bbox.min[1] + target.bbox.max[1]) / 2.0,
            (target.bbox.min[2] + target.bbox.max[2]) / 2.0,
        ];
        let to = [
            center[0] - self.position[0],
            center[1] - self.position[1],
            center[2] - self.position[2],
        ];
        let (distance, speed) = (
            length_squared(to).sqrt(),
            length_squared(self.motion).sqrt(),
        );
        if distance < 1e-6 || speed < 1e-6 {
            return;
        }
        for (m, t) in self.motion.iter_mut().zip(to) {
            *m += (t / distance * speed - *m) * 0.25;
        }
    }

    /// Retour d'un trident fidèle (Allay `updateReturningMotion`, `applyMotionNoClip`) : vers les
    /// yeux du lanceur à 5 % de la distance par niveau, à travers blocs et entités ; rendu à
    /// moins de 1,5 bloc, lâché au sol si le lanceur n'est plus là.
    fn update_returning(&mut self, events: &mut Vec<Event>) {
        let (Some(owner), Some((dimension, eye))) = (self.owner, self.owner_eye) else {
            events.push(Event::DropItem {
                dimension: self.dimension,
                position: to_f32(self.position),
                item: self.item.clone(),
            });
            self.despawn = true;
            return;
        };
        if dimension != self.dimension {
            self.motion = [0.0; 3];
            return;
        }
        let d = [
            eye[0] - self.position[0],
            eye[1] - self.position[1],
            eye[2] - self.position[2],
        ];
        if length_squared(d).sqrt() < 1.5 {
            // Lancé en créatif : le joueur a gardé son trident (PMMP `Trident::onCollideWithPlayer`).
            if !self.spawned_in_creative {
                events.push(Event::GiveTrident {
                    owner,
                    item: self.item.clone(),
                    favored_slot: self.favored_slot,
                });
            }
            self.motion = [0.0; 3];
            self.despawn = true;
            return;
        }
        let force = 0.05 * f64::from(self.loyalty);
        self.motion = [d[0] * force, d[1] * force, d[2] * force];
        self.position = [
            self.position[0] + self.motion[0],
            self.position[1] + self.motion[1],
            self.position[2] + self.motion[2],
        ];
        let f = (self.motion[0] * self.motion[0] + self.motion[2] * self.motion[2]).sqrt();
        self.yaw = self.motion[0].atan2(self.motion[2]).to_degrees();
        self.pitch = self.motion[1].atan2(f).to_degrees();
    }

    /// Allay `startReturning` : après un coup ou un bloc, si le lanceur peut le reprendre.
    fn try_start_returning(&mut self, events: &mut Vec<Event>) {
        if self.loyalty == 0 || self.owner_eye.is_none() {
            return;
        }
        self.returning = true;
        self.can_collide = false;
        self.sound(events, LevelSoundEvent::ITEM_TRIDENT_RETURN);
    }

    /// `Projectile::move` : premier bloc traversé, puis l'entité la plus proche avant lui.
    fn move_by(
        &mut self,
        delta: Vec3,
        cache: &mut ChunkCache,
        targets: &[Target],
        thundering: bool,
        events: &mut Vec<Event>,
    ) {
        let start = self.position;
        let mut end = [
            start[0] + delta[0],
            start[1] + delta[1],
            start[2] + delta[2],
        ];
        let mut block_hit = None;
        for block in ray::voxels_between(start, end) {
            // Bloc d'un tronçon non chargé : de l'air, comme `World::getBlockAt`.
            if !cache.is_loaded(block[0], block[2]) {
                continue;
            }
            let runtime_id = cache.get_block(block[0], block[1], block[2]);
            if let Some(result) = ray::block_intercept(runtime_id, block, start, end) {
                end = result.point;
                block_hit = Some((HitObject::Block(block), result));
                break;
            }
        }

        let travelled = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
        let search = self.bbox().add_coord(travelled).expanded(1.0, 1.0, 1.0);
        let mut hit_this_tick = Vec::new();
        loop {
            let hit = self
                .first_entity_hit(start, end, search, targets, &hit_this_tick)
                .or(block_hit);
            let Some((object, result)) = hit else {
                self.position = end;
                self.on_ground = false;
                self.block_hit = None;
                let f = (self.motion[0] * self.motion[0] + self.motion[2] * self.motion[2]).sqrt();
                self.yaw = self.motion[0].atan2(self.motion[2]).to_degrees();
                self.pitch = self.motion[1].atan2(f).to_degrees();
                break;
            };
            self.position = result.point;
            let motion_before = self.motion;
            self.on_hit(&object, &result, cache, events);
            match object {
                HitObject::Entity(target) => {
                    if self.on_hit_entity(target, cache, thundering, events) {
                        // BDS peut retoucher la cible au tick suivant, une fois sa boîte déplacée.
                        hit_this_tick.push(target.runtime_id);
                        continue;
                    }
                }
                HitObject::Block(block) => {
                    if self.on_hit_block(block, &result, cache, events) {
                        // Bloc cassé par le projectile : la flèche poursuit sa course (BDS 1.26.70.3, flèche qui
                        // brise un pot puis se plante dans le mur derrière).
                        break;
                    }
                }
            }
            self.on_ground = true;
            if self.motion == motion_before {
                self.motion = [0.0; 3];
            }
            break;
        }
    }

    fn first_entity_hit(
        &self,
        start: Vec3,
        mut end: Vec3,
        search: Aabb,
        targets: &[Target],
        hit_this_tick: &[u64],
    ) -> Option<(HitObject, RayHit)> {
        let mut hit = None;
        let mut nearest = f64::MAX;
        for target in targets {
            if !target.bbox.intersects(&search)
                || !self.can_collide_with(target)
                || hit_this_tick.contains(&target.runtime_id)
            {
                continue;
            }
            if Some(target.runtime_id) == self.owner && self.ticks_lived < OWNER_GRACE_TICKS {
                continue;
            }
            let Some(result) = target
                .bbox
                .expanded(0.3, 0.3, 0.3)
                .calculate_intercept(start, end)
            else {
                continue;
            };
            let distance = ray::distance_squared(start, result.point);
            if distance < nearest {
                nearest = distance;
                hit = Some((HitObject::Entity(*target), result));
                end = result.point;
            }
        }

        hit
    }

    /// `onHit` of each projectile, called before `onHitEntity` or `onHitBlock`.
    fn on_hit(
        &mut self,
        object: &HitObject,
        result: &RayHit,
        cache: &mut ChunkCache,
        events: &mut Vec<Event>,
    ) {
        match self.kind {
            ProjectileKind::Arrow => {
                if matches!(object, HitObject::Block(_)) {
                    self.critical = false;
                }
                self.metadata_dirty = true;
                // BDS 1.26.70.3 (`survie-combat/squelette-tir`): `bow.hit` carries the arrow type, whether it hits the
                // player or a block (1.26.66.1 sent it without a type).
                let payload = LevelSoundEvent::actor_sound(
                    LevelSoundEvent::BOW_HIT,
                    to_f32(self.position),
                    self.actor_type(),
                    -1,
                    false,
                )
                .encode();
                if matches!(object, HitObject::Entity(_)) {
                    // Arrow stuck in a player: `bow.hit` leaves after the hit and the removal of the arrow (BDS 1.26.66.1,
                    // `survie-combat/squelette`).
                    events.push(Event::AfterSync(Box::new(Event::Broadcast {
                        dimension: self.dimension,
                        position: to_f32(self.position),
                        id: packet_id::LEVEL_SOUND_EVENT,
                        payload,
                    })));
                } else {
                    self.broadcast(events, packet_id::LEVEL_SOUND_EVENT, payload);
                }
            }
            ProjectileKind::Snowball => {
                for _ in 0..6 {
                    self.level_event(
                        events,
                        LevelEvent::PARTICLE_PROJECTILE_HIT,
                        PARTICLE_SNOWBALL_POOF,
                    );
                }
            }
            ProjectileKind::Egg => {
                let egg = crate::item_registry::network_id("minecraft:egg").unwrap_or(0);
                for _ in 0..6 {
                    self.level_event(
                        events,
                        LevelEvent::PARTICLE_PROJECTILE_HIT,
                        egg << 16 | PARTICLE_ITEM_BREAK,
                    );
                }
                // PMMP does not hatch the egg (`//TODO`); Allay: 1 chance in 8, then 1 in 32 of getting four, chicks
                // put at the point of impact.
                let mut rng = rand::thread_rng();
                if rng.gen_range(0..8) == 0 {
                    let count = if rng.gen_range(0..32) == 0 { 4 } else { 1 };
                    events.push(Event::Chicks {
                        dimension: self.dimension,
                        position: to_f32(result.point),
                        count,
                    });
                }
            }
            ProjectileKind::EnderPearl => {
                if let Some(owner) = self.owner {
                    events.push(Event::Teleport {
                        owner,
                        target: result.point,
                    });
                }
            }
            ProjectileKind::ExperienceBottle => {
                self.level_event(
                    events,
                    LevelEvent::PARTICLE_SPLASH,
                    DEFAULT_SPLASH_COLOR as i32,
                );
                self.land_sound(events);
                let amount = rand::thread_rng().gen_range(3..=11);
                events.push(Event::DropXp {
                    dimension: self.dimension,
                    position: to_f32(self.position),
                    amount,
                });
            }
            ProjectileKind::SplashPotion => self.splash(object, result, cache, events),
            ProjectileKind::Charge(DRAGON_FIREBALL) => self.dragon_breath(events),
            // shortcut: `iceballbreak` particles of the ice ball on contact not measured on BDS, revisit with a measured frostbite shot.
            ProjectileKind::Charge(kind) if crate::mob_wither::is_skull(kind) => {
                events.push(Event::WitherSkull {
                    dimension: self.dimension,
                    center: to_f32(result.point),
                    owner: self.owner,
                    hit: match object {
                        HitObject::Entity(target) => Some(*target),
                        HitObject::Block(_) => None,
                    },
                });
            }
            // Llama spit and fireballs: `undefined` with the projectile type, at the arrival point (BDS 1.26.70.3,
            // `monstres/lama`, `volants-restes/blaze-tirs` and `ghast-tirs`).
            // A ghast fireball that has already hit does not replay its impact.
            ProjectileKind::Charge(LLAMA_SPIT | SMALL_FIREBALL | GHAST_FIREBALL)
                if self.fuse.is_none() =>
            {
                let payload = LevelSoundEvent::actor_sound(
                    LevelSoundEvent::UNDEFINED,
                    to_f32(self.position),
                    self.actor_type(),
                    -1,
                    false,
                )
                .encode();
                self.broadcast(events, packet_id::LEVEL_SOUND_EVENT, payload);
            }
            ProjectileKind::Trident | ProjectileKind::IceBall | ProjectileKind::Charge(_) => {}
        }
    }

    /// `SplashPotion::onHit`.
    fn splash(
        &mut self,
        object: &HitObject,
        result: &RayHit,
        cache: &mut ChunkCache,
        events: &mut Vec<Event>,
    ) {
        let effects = crate::player::items::potion_effects(u32::from(self.potion));
        let color = mix_effect_colors(&effects).unwrap_or(DEFAULT_SPLASH_COLOR);
        self.level_event(events, LevelEvent::PARTICLE_SPLASH, color as i32);

        if self.linger {
            // A lingering potion breaks without the six shards of the splash potion, and its `land` sound leaves
            // with the cloud, one tick later (BDS 1.26.70.3, `nuages/persistant-regeneration`).
            let cloud = EffectCloud::new(
                EffectCloud::at_block(self.position),
                self.dimension,
                self.owner,
                cloud::LINGERING,
                self.potion,
                effects.clone(),
            )
            .with_spawn_sound(self.land_sound_payload());
            events.push(Event::Cloud(Box::new(cloud)));
        } else {
            // BDS 1.26.66.1 adds six shards of the bottle, absent from PMMP.
            let bottle = crate::item_registry::network_id("minecraft:splash_potion").unwrap_or(0);
            for _ in 0..6 {
                self.level_event(
                    events,
                    LevelEvent::PARTICLE_PROJECTILE_HIT,
                    bottle << 16 | PARTICLE_ITEM_BREAK,
                );
            }
            self.land_sound(events);
        }

        if !self.linger && !effects.is_empty() {
            events.push(Event::Splash {
                dimension: self.dimension,
                position: self.position,
                area: self.bbox().expanded(4.125, 2.125, 4.125),
                potion: self.potion,
                direct_hit: match object {
                    HitObject::Entity(target) => Some(target.runtime_id),
                    HitObject::Block(_) => None,
                },
            });
        }

        // Water potion on a block: puts out the fire on the side hit and around it.
        if effects.is_empty() && self.potion == 0 {
            if let HitObject::Block(block) = object {
                let side = side_of(*block, result.face);
                let mut changes = Vec::new();
                for pos in [
                    side,
                    [side[0], side[1], side[2] - 1],
                    [side[0], side[1], side[2] + 1],
                    [side[0] - 1, side[1], side[2]],
                    [side[0] + 1, side[1], side[2]],
                ] {
                    let id = cache.get_block(pos[0], pos[1], pos[2]);
                    if matches!(
                        BLOCKS.name_for(id),
                        Some("minecraft:fire" | "minecraft:soul_fire")
                    ) {
                        cache.set_block(pos[0], pos[1], pos[2], BLOCKS.air);
                        changes.push((pos, BLOCKS.air));
                    }
                }
                if !changes.is_empty() {
                    events.push(Event::Blocks {
                        dimension: self.dimension,
                        changes,
                    });
                }
            }
        }
    }

    /// `Projectile::onHitEntity` et ses surcharges. Vrai si la flèche poursuit son trajet.
    fn on_hit_entity(
        &mut self,
        target: Target,
        cache: &ChunkCache,
        thundering: bool,
        events: &mut Vec<Event>,
    ) -> bool {
        let is_trident = self.kind == ProjectileKind::Trident;
        // Cible déjà traversée, retouchée au tick suivant : BDS 1.26.70.3 joue `bow.hit` sans blesser ni user la
        // perforation (`armes/arbalete-perforation` : 7 contacts pour 5 zombies blessés en Perforation IV).
        if matches!(
            self.kind,
            ProjectileKind::Arrow | ProjectileKind::Charge(GHAST_FIREBALL)
        ) && self.pierced.contains(&target.runtime_id)
        {
            return true;
        }
        let mut damage = self.result_damage(&mut rand::thread_rng());
        // Flèche d'arc : le coup critique compte pour ce coup, puis la flèche le perd.
        if self.kind == ProjectileKind::Arrow && !self.crossbow {
            self.critical = false;
        }
        // Boule de neige sur un blaze : 3 points (BDS 1.26.66.1, `/summon snowball` au-dessus d'un blaze ; Java
        // `Snowball::onHitEntity`).
        if self.kind == ProjectileKind::Snowball && target.actor_type == "minecraft:blaze" {
            damage = SNOWBALL_BLAZE_DAMAGE as f32;
        }
        if is_trident {
            let impaling = enchantment_level(&self.item, EnchantmentKind::Impaling);
            if impaling > 0 {
                damage += trident::impaling_bonus(impaling, cache, target.feet(), target.bbox);
            }
        }
        // The dragon fireball does no contact damage: `on_hit` of `dragon_fireball.json` has no `impact_damage`.
        if damage >= 0.0 && self.kind != ProjectileKind::Charge(DRAGON_FIREBALL) {
            events.push(Event::Damage {
                owner: self.owner,
                target,
                damage,
                motion: self.motion,
                is_trident,
                on_fire: self.fire_ticks > 0 || self.kind == ProjectileKind::Charge(SMALL_FIREBALL),
                punch: if self.kind == ProjectileKind::Arrow {
                    self.punch
                } else {
                    0.0
                },
                knockback: !matches!(
                    self.kind,
                    ProjectileKind::Charge(LLAMA_SPIT | GHAST_FIREBALL)
                ),
                incendiary: self.kind == ProjectileKind::Charge(SMALL_FIREBALL),
            });
            // Boule de feu du ghast : elle poursuit sa course et explose au tick suivant (BDS 1.26.70.3,
            // `volants-restes/ghast-tirs` : explosion 1,4 à 2 blocs derrière le joueur touché).
            if self.kind == ProjectileKind::Charge(GHAST_FIREBALL) {
                self.fuse.get_or_insert(1);
                self.pierced.push(target.runtime_id);
                return true;
            }
        }
        if self.kind == ProjectileKind::Arrow && self.piercing_passes < self.piercing_level {
            self.piercing_passes += 1;
            self.pierced.push(target.runtime_id);
            return true;
        }
        if is_trident {
            self.can_collide = false;
            self.sound(events, LevelSoundEvent::ITEM_TRIDENT_HIT);
            if let Some(position) =
                trident::channeling_position(&self.item, cache, target.feet(), thundering)
            {
                let sound = LevelSoundEvent::actor_sound(
                    LevelSoundEvent::ITEM_TRIDENT_THUNDER,
                    position,
                    target.actor_type,
                    crate::player_registry::unique_id_of(target.runtime_id),
                    false,
                );
                events.push(Event::Broadcast {
                    dimension: self.dimension,
                    position,
                    id: packet_id::LEVEL_SOUND_EVENT,
                    payload: sound.encode(),
                });
                events.push(Event::StrikeLightning {
                    dimension: self.dimension,
                    position,
                });
            }
            self.motion = [
                self.motion[0] * -0.01,
                self.motion[1] * -0.1,
                self.motion[2] * -0.01,
            ];
            self.try_start_returning(events);
        } else {
            self.despawn = true;
        }
        false
    }

    /// `Projectile::onHitBlock` et ses surcharges. `true` si le projectile a cassé le bloc et vole encore.
    fn on_hit_block(
        &mut self,
        block: [i32; 3],
        result: &RayHit,
        cache: &mut ChunkCache,
        events: &mut Vec<Event>,
    ) -> bool {
        // shortcut: les autres `Block::onProjectileHit` (TNT allumée par une flèche enflammée, cloche) ne sont pas
        // branchés, à ajouter dans `block::projectile_hit` quand un harnais les mesurera
        let broken = crate::block::projectile_hit::break_on_impact(
            &mut crate::block::world::BlockWorld::new(cache),
            block,
            self.kind == ProjectileKind::Trident,
        );
        if broken && matches!(self.kind, ProjectileKind::Arrow | ProjectileKind::Trident) {
            return true;
        }
        self.block_hit = Some(block);
        // Bloc cible : puissance selon le point touché, 20 ticks pour une flèche ou un trident, 8 sinon
        // (banc `capteurs/cible-centre` et `cible-bord`).
        if let Some(face) = crate::block::facing::Facing::from_index(i32::from(result.face)) {
            let level = crate::block::redstone::sources::Target::hit(
                &mut crate::block::world::BlockWorld::new(cache),
                block,
                face,
                result.point.map(|v| v as f32),
                matches!(self.kind, ProjectileKind::Arrow | ProjectileKind::Trident),
            );
            // TargetBlockHit statistic to the shooter (BDS 1.26.70.3, `succes/cible-fleche`).
            // shortcut: only an arrow sends it, other projectiles are not measured; to measure with a snowball.
            if let (Some(level), Some(owner), ProjectileKind::Arrow) =
                (level, self.owner, self.kind)
            {
                events.push(Event::TargetHit { owner, level });
            }
        }
        match self.kind {
            ProjectileKind::Arrow => {
                let payload = combat_packets::encode_actor_event(
                    self.runtime_id(),
                    actor_event::ARROW_SHAKE,
                    7,
                );
                self.pending.push((packet_id::ACTOR_EVENT, payload));
            }
            ProjectileKind::Trident => {
                self.can_collide = true;
                self.sound(events, LevelSoundEvent::ITEM_TRIDENT_HIT_GROUND);
                self.try_start_returning(events);
            }
            // Boule du ghast : arrêtée au bloc, explosion au tick suivant (BDS 1.26.70.3, `volants-restes/ghast-tirs`).
            ProjectileKind::Charge(GHAST_FIREBALL) => {
                self.fuse.get_or_insert(1);
            }
            // Petite boule de feu : feu dans l'air devant la face touchée si `mobGriefing` le permet
            // (`fire_affected_by_griefing` de `small_fireball.json` ; BDS 1.26.70.3, `volants-restes/blaze-tirs` : feu
            // au sol là où les boules retombent).
            // Dragon fireball: removed at the first block (`remove_on_hit` of `dragon_fireball.json`), its cloud
            // left by `on_hit`.
            ProjectileKind::Charge(DRAGON_FIREBALL) => self.despawn = true,
            ProjectileKind::Charge(SMALL_FIREBALL) => {
                if let Some(face) = crate::block::facing::Facing::from_index(i32::from(result.face))
                {
                    let mut w = crate::block::world::BlockWorld::new(cache);
                    if w.rules().mob_griefing {
                        crate::block::families::fire::place(&mut w, face.side(block));
                    }
                }
                self.despawn = true;
            }
            kind if kind.is_throwable() => self.despawn = true,
            _ => {}
        }
        false
    }

    /// `Entity::updateMovement` : quoi diffuser à la fin du mouvement.
    fn update_movement(&mut self) {
        let diff_position = ray::distance_squared(self.position, self.last_position);
        let diff_rotation =
            (self.yaw - self.last_yaw).powi(2) + (self.pitch - self.last_pitch).powi(2);
        let diff_motion = ray::distance_squared(self.motion, self.last_motion);
        let still = length_squared(self.motion) == 0.0;
        let was_still = length_squared(self.last_motion) == 0.0;
        if was_still != still {
            // Contournement de PMMP : pas de prédiction du client quand le mouvement est nul. Un projectile invoqué
            // envoie ses seuls drapeaux (`summoned_tick`), comme BDS.
            self.no_client_predictions = still;
            self.metadata_dirty = !self.summoned;
        }
        if diff_position > 0.0001 || diff_rotation > 1.0 || (!was_still && still) {
            self.last_position = self.position;
            self.last_yaw = self.yaw;
            self.last_pitch = self.pitch;
            self.send_move = true;
        }
        if diff_motion > 0.0025 || was_still != still {
            self.last_motion = self.motion;
            self.send_motion = true;
        }
    }

    /// `Entity::entityBaseTick` et ses surcharges (`Arrow`).
    fn base_tick(&mut self, cache: &ChunkCache) {
        if self.fire_ticks > 0 {
            self.fire_ticks -= 1;
            if self.fire_ticks <= 0 {
                self.fire_ticks = 0;
                self.metadata_dirty = true;
            }
        }
        // Sous le monde : `CAUSE_VOID` tue le projectile.
        let min_y =
            crate::dimensions::DimensionId::from_id(cache.dimension()).map_or(-64, |d| d.min_y());
        if self.position[1] <= f64::from(min_y - 16) {
            self.despawn = true;
        }
        self.ticks_lived += 1;
        if self.ticks_lived == 1 && !self.summoned && self.starts_hidden() {
            // Étiquette du premier tick (`starts_hidden`) ; l'invoqué passe par `summoned_tick`.
            self.metadata_dirty = true;
        }
        if self.kind == ProjectileKind::Arrow {
            if self.block_hit.is_some() {
                self.collide_ticks += 1;
                if self.collide_ticks > ARROW_STUCK_TICKS {
                    self.despawn = true;
                }
            } else {
                self.collide_ticks = 0;
            }
        }
    }
}

/// Ce que le rayon a touché.
#[derive(Debug, Clone, Copy)]
enum HitObject {
    Entity(Target),
    Block([i32; 3]),
}

/// `Block::getSide` : le bloc voisin du côté de la face touchée.
fn side_of(block: [i32; 3], face: u8) -> [i32; 3] {
    let [x, y, z] = block;
    match face {
        ray::facing::DOWN => [x, y - 1, z],
        ray::facing::UP => [x, y + 1, z],
        ray::facing::NORTH => [x, y, z - 1],
        ray::facing::SOUTH => [x, y, z + 1],
        ray::facing::WEST => [x - 1, y, z],
        _ => [x + 1, y, z],
    }
}

/// Les projectiles, nuages d'effet, fusées d'artifice et hameçons du serveur.
#[derive(Default)]
pub struct ProjectileManager {
    projectiles: Vec<Projectile>,
    /// Projectiles des mobs et des distributeurs, pris au prochain tick comme ceux des joueurs.
    queued: Vec<Projectile>,
    clouds: Vec<EffectCloud>,
    /// Clouds left by mobs, taken at the end of the next tick so that they appear one tick later, like those of the
    /// projectiles.
    queued_clouds: Vec<EffectCloud>,
    fireworks: Vec<Firework>,
    hooks: Vec<FishingHook>,
    ender_eyes: Vec<eye_of_ender::EnderEye>,
    /// Projectiles et fusées de `/summon`, qui apparaissent au prochain tick (`summon.rs`).
    summoned: Vec<Projectile>,
    summoned_fireworks: Vec<Firework>,
    accumulator: u32,
    /// Charges arrivées (crânes du wither, boule de feu du ghast) : dimension, explosion, tireur, à faire exploser
    /// par la boucle principale.
    charge_explosions: Vec<(i32, crate::explosion::Explosion, Option<u64>)>,
}

impl ProjectileManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Explosions des charges arrivées depuis le dernier appel.
    pub fn take_charge_explosions(
        &mut self,
    ) -> Vec<(i32, crate::explosion::Explosion, Option<u64>)> {
        std::mem::take(&mut self.charge_explosions)
    }

    /// Cloud left by a mob (flames of the perched dragon).
    pub fn spawn_cloud(&mut self, cloud: EffectCloud) {
        self.queued_clouds.push(cloud);
    }

    /// Projectile tiré par un mob ou un distributeur.
    pub fn launch(&mut self, projectile: Projectile) {
        self.queued.push(projectile);
    }

    /// Projectile de `/summon` (`Projectile::summoned`).
    pub fn summon(&mut self, projectile: Projectile) {
        self.summoned.push(projectile);
    }

    /// Fusée de `/summon` (`Firework::summoned`).
    pub fn summon_firework(&mut self, firework: Firework) {
        self.summoned_fireworks.push(firework);
    }

    /// Projectiles et fusées vus par les sélecteurs des commandes (`object_entities.rs`).
    pub fn objects(&self) -> Vec<crate::object_entities::ObjectEntity> {
        let projectiles = self
            .projectiles
            .iter()
            .chain(&self.queued)
            .chain(&self.summoned)
            .filter(|p| !p.despawn)
            .map(|p| {
                let (width, height) = p.kind.size();
                crate::object_entities::ObjectEntity {
                    runtime_id: p.runtime_id(),
                    actor_type: p.actor_type(),
                    position: to_f32(p.position),
                    dimension: p.dimension,
                    size: [width as f32, height as f32],
                }
            });
        let fireworks = self
            .fireworks
            .iter()
            .chain(&self.summoned_fireworks)
            .filter(|f| !f.despawn)
            .map(|f| crate::object_entities::ObjectEntity {
                runtime_id: f.runtime_id(),
                actor_type: "minecraft:fireworks_rocket",
                position: f.position(),
                dimension: f.dimension,
                size: [0.25, 0.25],
            });
        projectiles.chain(fireworks).collect()
    }

    /// `/kill` : le projectile ou la fusée disparaît au prochain tick de jeu, sans effet (BDS 1.26.66.1 : seul
    /// le RemoveActor part). `false` si l'identifiant n'est pas à ce module.
    pub fn remove(&mut self, runtime_id: u64) -> bool {
        self.summoned.retain(|p| p.runtime_id() != runtime_id);
        self.summoned_fireworks
            .retain(|f| f.runtime_id() != runtime_id);
        if let Some(p) = self
            .projectiles
            .iter_mut()
            .chain(self.queued.iter_mut())
            .find(|p| p.runtime_id() == runtime_id)
        {
            p.despawn = true;
            return true;
        }
        if let Some(f) = self
            .fireworks
            .iter_mut()
            .find(|f| f.runtime_id() == runtime_id)
        {
            f.despawn = true;
            return true;
        }
        false
    }

    /// `/tp` : nouvelle position, envoyée au prochain `sync`. Une flèche plantée reste plantée, en l'air s'il le
    /// faut (BDS 1.26.66.1).
    pub fn teleport(&mut self, runtime_id: u64, feet: [f32; 3]) -> bool {
        if let Some(p) = self
            .projectiles
            .iter_mut()
            .chain(self.queued.iter_mut())
            .chain(self.summoned.iter_mut())
            .find(|p| p.runtime_id() == runtime_id)
        {
            p.position = to_f64(feet);
            p.last_position = p.position;
            p.send_move = true;
            return true;
        }
        if let Some(f) = self
            .fireworks
            .iter_mut()
            .chain(self.summoned_fireworks.iter_mut())
            .find(|f| f.runtime_id() == runtime_id)
        {
            f.teleport(feet);
            return true;
        }
        false
    }

    /// Dimension et pieds de chaque projectile en vol ou planté (plaques de pression, fil).
    pub fn positions(&self) -> impl Iterator<Item = (i32, [f32; 3])> + '_ {
        self.projectiles
            .iter()
            .chain(&self.queued)
            .map(|p| (p.dimension, to_f32(p.position)))
    }

    /// Un tick de jeu des yeux de l'Ender : vol, diffusion, puis l'objet ou l'œil brisé à la fin.
    fn tick_ender_eyes(&mut self, world: &mut World) {
        for eye in &mut self.ender_eyes {
            let ending = eye.update();
            eye.sync(world);
            if let Some(ending) = ending {
                eye_of_ender::EnderEye::end(world, eye.dimension(), ending);
            }
        }
        self.ender_eyes.retain(|e| !e.despawn);
    }

    /// Un tick serveur : prend les projectiles lancés par les joueurs (`spawnToAll`), et tous
    /// les 5 ticks fait avancer projectiles et nuages d'un tick de jeu.
    pub fn tick(
        &mut self,
        worlds: &Worlds,
        world: &mut World,
        weather: &WorldState,
        lightning: &mut Lightning,
    ) {
        let mut launched = std::mem::take(&mut self.queued);
        let mut fireworks = Vec::new();
        let mut hooks = Vec::new();
        let mut eyes = Vec::new();
        for conn in world.connections.values_mut() {
            launched.append(&mut conn.player.launched);
            fireworks.append(&mut conn.player.fireworks);
            hooks.extend(conn.player.cast_hook.take());
            eyes.append(&mut conn.player.ender_eyes);
        }
        for eye in &mut eyes {
            eye.sync(world);
        }
        // `/summon` : AddActor, puis le son `disappeared` et les métadonnées dans le même tick.
        let mut summoned = std::mem::take(&mut self.summoned);
        for projectile in &mut summoned {
            sync(world, projectile);
            projectile.pending = projectile.summoned_spawn_packets();
            let extra = std::mem::take(&mut projectile.after_spawn);
            projectile.pending.splice(1..1, extra);
            sync(world, projectile);
        }
        launched.append(&mut summoned);
        fireworks.append(&mut self.summoned_fireworks);
        self.ender_eyes.append(&mut eyes);
        if !launched.is_empty() {
            for projectile in launched.iter_mut().filter(|p| !p.hidden_until_moved) {
                sync(world, projectile);
                if !projectile.after_spawn.is_empty() {
                    projectile.pending = std::mem::take(&mut projectile.after_spawn);
                    sync(world, projectile);
                }
            }
            self.projectiles.append(&mut launched);
        }
        for firework in &mut fireworks {
            firework.sync(world);
        }
        self.fireworks.append(&mut fireworks);
        for hook in &mut hooks {
            hook.sync(world);
        }
        self.hooks.append(&mut hooks);

        self.accumulator += 1;
        if self.accumulator < SERVER_TICKS_PER_GAME_TICK {
            return;
        }
        self.accumulator = 0;
        self.tick_ender_eyes(world);
        if self.projectiles.is_empty()
            && self.clouds.is_empty()
            && self.queued_clouds.is_empty()
            && self.fireworks.is_empty()
            && self.hooks.is_empty()
        {
            return;
        }
        self.reel_hooks(world);

        let mut dimensions: Vec<i32> = self
            .projectiles
            .iter()
            .map(|p| p.dimension)
            .chain(self.clouds.iter().map(|c| c.dimension))
            .chain(self.fireworks.iter().map(|f| f.dimension))
            .chain(self.hooks.iter().map(|h| h.dimension))
            .collect();
        dimensions.sort_unstable();
        dimensions.dedup();

        // Joueurs qui peuvent reprendre leur trident (vivants, hors spectateurs).
        let owners: Vec<(u64, i32, Vec3)> = world
            .connections
            .values()
            .filter(|c| c.is_in_game() && c.is_alive() && c.gamemode != 3)
            .map(|c| (c.entity_runtime_id, c.current_dimension, to_f64(c.position)))
            .collect();
        // Pieds des joueurs vivants, pour les fusées accrochées.
        let feet_of: Vec<(u64, i32, Vec3)> = world
            .connections
            .values()
            .filter(|c| c.is_in_game() && c.is_alive())
            .map(|c| {
                (
                    c.entity_runtime_id,
                    c.current_dimension,
                    to_f64(c.feet_position()),
                )
            })
            .collect();
        for projectile in &mut self.projectiles {
            projectile.owner_eye = projectile.owner.and_then(|o| {
                owners
                    .iter()
                    .find(|(id, _, _)| *id == o)
                    .map(|&(_, dim, eye)| (dim, eye))
            });
        }

        let mut events = Vec::new();
        let mut blasts = Vec::new();
        let mut hook_hits = Vec::new();
        let mut rng = rand::thread_rng();
        let thundering = weather.is_thunderstorm();
        for dimension in dimensions {
            let targets = targets_in(world, dimension);
            let cache_arc = worlds.arc(dimension);
            let Ok(mut cache) = cache_arc.lock() else {
                continue;
            };
            for projectile in self
                .projectiles
                .iter_mut()
                .filter(|p| p.dimension == dimension && !p.despawn)
            {
                // Tronçon déchargé : l'entité part avec lui.
                let (x, z) = (
                    projectile.position[0].floor() as i32,
                    projectile.position[2].floor() as i32,
                );
                if !cache.is_loaded(x, z) {
                    projectile.despawn = true;
                    continue;
                }
                projectile.update(&mut cache, &targets, thundering, &mut events);
            }
            for (index, firework) in self.fireworks.iter_mut().enumerate() {
                if firework.dimension != dimension || firework.despawn {
                    continue;
                }
                let owner_feet = firework.attached_to().and_then(|o| {
                    feet_of
                        .iter()
                        .find(|(id, dim, _)| *id == o && *dim == dimension)
                        .map(|&(_, _, feet)| feet)
                });
                if let Some(blast) = firework.update(&mut cache, owner_feet, &targets) {
                    blasts.push((index, blast));
                }
            }
            for hook in self
                .hooks
                .iter_mut()
                .filter(|h| h.dimension == dimension && !h.despawn)
            {
                let owner = feet_of
                    .iter()
                    .find(|(id, _, _)| *id == hook.owner)
                    .map(|&(_, dimension, feet)| fishing::Owner { feet, dimension });
                if let Some(target) =
                    hook.update(&mut cache, owner, &targets, weather.is_raining, &mut rng)
                {
                    hook_hits.push((hook.owner, target));
                }
            }
            drop(cache);
            for cloud in self
                .clouds
                .iter_mut()
                .filter(|c| c.dimension == dimension && !c.despawn)
            {
                for (runtime_id, effects) in cloud.update(&targets) {
                    apply_cloud_effects(world, runtime_id, &effects);
                }
            }
            self.pick_up(world, dimension, &targets);
        }

        let queued_clouds = std::mem::take(&mut self.queued_clouds);
        let mut after_sync = Vec::new();
        for event in queued_clouds
            .into_iter()
            .map(|cloud| Event::Cloud(Box::new(cloud)))
            .chain(events)
        {
            match event {
                Event::Cloud(mut cloud) => {
                    cloud.sync(world);
                    self.clouds.push(*cloud);
                }
                Event::AfterSync(event) => after_sync.push(*event),
                Event::WitherSkull {
                    dimension,
                    center,
                    owner,
                    hit,
                } => {
                    if let Some(target) = hit {
                        wither_effect(world, target);
                    }
                    let explosion = crate::explosion::Explosion {
                        radius: crate::mob_wither::SKULL_EXPLOSION_POWER,
                        ..crate::explosion::Explosion::new(
                            crate::explosion::ExplosionSource::Wither,
                            center,
                        )
                    };
                    self.charge_explosions.push((dimension, explosion, owner));
                }
                Event::ChargeExplosion {
                    dimension,
                    explosion,
                    owner,
                } => self.charge_explosions.push((dimension, explosion, owner)),
                event => apply(world, lightning, event),
            }
        }

        for (index, blast) in blasts {
            explode_firework(world, &self.fireworks[index], blast);
        }
        // Allay `EntityFishingHookPhysicsComponentImpl::onHitEntity` : une attaque sans dégâts.
        for (owner, target) in hook_hits {
            apply_damage(
                world,
                Some(owner),
                target,
                0.0,
                [0.0; 3],
                false,
                false,
                0.0,
                true,
                false,
            );
        }
        if !after_sync.is_empty() {
            // Ordre de BDS pour une flèche plantée dans un joueur : le coup (ActorEvent, santé), le retrait
            // de la flèche, puis `bow.hit`.
            world.flush();
        }

        for projectile in &mut self.projectiles {
            sync(world, projectile);
        }
        for cloud in &mut self.clouds {
            cloud.sync(world);
        }
        for firework in &mut self.fireworks {
            firework.sync(world);
        }
        for hook in &mut self.hooks {
            hook.sync(world);
            if hook.despawn {
                if let Some(owner) = player_mut(world, hook.owner) {
                    if owner.player.fishing_hook == Some(hook.unique_id()) {
                        owner.player.fishing_hook = None;
                    }
                    owner.release_fishing_rod(hook.unique_id());
                }
            }
        }
        for event in after_sync {
            apply(world, lightning, event);
        }
        self.projectiles.retain(|p| !p.despawn);
        self.clouds.retain(|c| !c.despawn);
        self.fireworks.retain(|f| !f.despawn);
        self.hooks.retain(|h| !h.despawn);
    }

    /// Moulinets demandés depuis le dernier tick (Allay `ItemFishingRodBaseComponentImpl::reelIn`) : prise et
    /// expérience, entité tirée vers le joueur, usure de la canne si une entité était accrochée.
    fn reel_hooks(&mut self, world: &mut World) {
        let requests: Vec<(u64, Vec3)> = world
            .connections
            .values_mut()
            .filter_map(|c| {
                std::mem::take(&mut c.player.reel_request)
                    .then(|| (c.entity_runtime_id, to_f64(c.feet_position())))
            })
            .collect();
        let mut rng = rand::thread_rng();
        for (owner, feet) in requests {
            let Some(hook) = self
                .hooks
                .iter_mut()
                .find(|h| h.owner == owner && !h.despawn)
            else {
                continue;
            };
            let reel = hook.reel(feet, &mut rng);
            let dimension = hook.dimension;
            if let Some((item, position, velocity)) = reel.catch {
                if !item.is_air() {
                    let spawn = crate::item_entities::PendingItemEntitySpawn {
                        item,
                        position,
                        velocity,
                        dimension,
                        pickup_delay: crate::item_entities::DEFAULT_PICKUP_DELAY,
                        owner: crate::item_entities::NO_OWNER,
                    };
                    crate::spawn_and_broadcast_item_entity(
                        "fishing",
                        world.connections,
                        world.raknet,
                        world.item_entities,
                        spawn,
                    );
                }
            }
            if let Some((position, amount)) = reel.experience {
                crate::spawn_and_broadcast_xp_orb(
                    world.connections,
                    world.raknet,
                    world.passive_entities,
                    dimension,
                    position,
                    amount,
                );
            }
            if let Some((target, is_player, motion)) = reel.pull {
                if is_player {
                    if let Some(conn) = player_mut(world, target) {
                        conn.add_motion(motion);
                    }
                } else if let Some(mob) = world.mob_entities.get_mut(target) {
                    mob.base.velocity = motion;
                }
            }
            if reel.caught_entity {
                if let Some(conn) = player_mut(world, owner) {
                    conn.damage_held_item(fishing::DURABILITY_COST_ENTITY);
                }
            }
        }
    }

    /// `Player::checkNearEntities` puis `onCollideWithPlayer` des flèches et tridents plantés.
    fn pick_up(&mut self, world: &mut World, dimension: i32, targets: &[Target]) {
        for projectile in self.projectiles.iter_mut().filter(|p| {
            p.dimension == dimension
                && !p.despawn
                && p.block_hit.is_some()
                && matches!(p.kind, ProjectileKind::Arrow | ProjectileKind::Trident)
        }) {
            let bbox = projectile.bbox();
            let Some(player) = targets
                .iter()
                .filter(|t| t.is_player)
                .find(|t| t.bbox.expanded(1.0, 0.5, 1.0).intersects(&bbox))
            else {
                continue;
            };
            let Some(conn) = world
                .connections
                .values_mut()
                .find(|c| c.entity_runtime_id == player.runtime_id)
            else {
                continue;
            };
            let picked = match projectile.kind {
                ProjectileKind::Arrow => conn.pick_up_arrow(projectile.pickup),
                _ => conn.pick_up_trident(&projectile.item, projectile.spawned_in_creative),
            };
            if picked {
                let payload = TakeItemActor {
                    item_actor_runtime_id: projectile.runtime_id(),
                    taker_actor_runtime_id: player.runtime_id,
                }
                .encode();
                projectile
                    .pending
                    .push((packet_id::TAKE_ITEM_ACTOR, payload));
                projectile.despawn = true;
            }
        }
    }
}

/// Joueurs (hors spectateurs) et mobs vivants de la dimension.
fn targets_in(world: &World, dimension: i32) -> Vec<Target> {
    let mut out: Vec<Target> = world
        .connections
        .values()
        .filter(|c| {
            c.is_in_game() && c.current_dimension == dimension && c.is_alive() && c.gamemode != 3
        })
        .map(|c| Target {
            runtime_id: c.entity_runtime_id,
            bbox: Aabb::of_entity(to_f64(c.feet_position()), PLAYER_WIDTH, PLAYER_HEIGHT),
            eye: to_f64(c.position),
            is_player: true,
            actor_type: "minecraft:player",
        })
        .collect();
    out.extend(
        world
            .mob_entities
            .all()
            .filter(|m| m.base.dimension == dimension)
            .map(|m| {
                let (width, height) = m.kind.size();
                let (width, height) = (f64::from(width), f64::from(height));
                let feet = to_f64(m.base.position);
                // `EntitySizeInfo` : yeux à mi-hauteur + 0,1 par défaut.
                let eye_height = (height / 2.0 + 0.1).min(height);
                Target {
                    runtime_id: m.base.entity_runtime_id,
                    bbox: Aabb::of_entity(feet, width, height),
                    eye: [feet[0], feet[1] + eye_height, feet[2]],
                    is_player: false,
                    actor_type: m.kind.actor_type(),
                }
            }),
    );
    out
}

fn player_mut<'a>(world: &'a mut World, runtime_id: u64) -> Option<&'a mut Connection> {
    world
        .connections
        .values_mut()
        .find(|c| c.entity_runtime_id == runtime_id && c.is_in_game())
}

/// Envoie un paquet aux joueurs de la dimension qui ont `position` dans leur champ de vue
/// (PMMP : les joueurs qui ont le tronçon chargé).
fn broadcast_near(world: &mut World, dimension: i32, position: [f32; 3], id: u32, payload: &[u8]) {
    for (addr, conn) in world.connections.iter_mut() {
        if !conn.is_in_game()
            || conn.current_dimension != dimension
            || !entity_culling::is_within_view_for(conn, position)
        {
            continue;
        }
        let pkt = conn.encode_compressed_packet(id, payload);
        let prepared = conn.prepare_for_send(pkt);
        world
            .raknet
            .send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
    }
}

/// Diffuse l'état d'un projectile à ceux qui le voient : apparition, disparition, puis paquets
/// en attente, mouvement et métadonnées (`Entity::spawnTo`, `updateMovement`, `sendData`).
fn sync(world: &mut World, projectile: &mut Projectile) {
    let position = to_f32(projectile.position);
    let base = projectile.base();
    let mut packets: Vec<(u32, Vec<u8>)> = std::mem::take(&mut projectile.pending);
    if projectile.send_move {
        packets.push((
            packet_id::MOVE_ACTOR_ABSOLUTE,
            base.move_absolute_packet(projectile.on_ground, false),
        ));
    }
    if projectile.send_motion {
        packets.push((packet_id::SET_ACTOR_MOTION, base.motion_packet()));
    }
    if projectile.metadata_dirty {
        packets.push((packet_id::SET_ACTOR_DATA, base.actor_data_packet()));
    }
    projectile.send_move = false;
    projectile.send_motion = false;
    projectile.metadata_dirty = false;
    sync_entity(
        world,
        projectile.unique_id,
        projectile.dimension,
        position,
        projectile.despawn,
        &packets,
        || base.add_actor_packet(),
    );
}

/// Visibilité d'une entité du module : `AddActor` en entrant dans la vue d'un joueur,
/// `RemoveActor` en sortant ou à la disparition, les autres paquets sinon.
pub(crate) fn sync_entity(
    world: &mut World,
    unique_id: i64,
    dimension: i32,
    position: [f32; 3],
    despawn: bool,
    packets: &[(u32, Vec<u8>)],
    add_packet: impl Fn() -> Vec<u8>,
) {
    let remove = mc_rs_proto::packets::player::RemoveEntity {
        entity_unique_id: unique_id,
    }
    .encode();
    for (addr, conn) in world.connections.iter_mut() {
        if !conn.is_in_game() {
            continue;
        }
        let mut send = |conn: &mut Connection, id: u32, payload: &[u8]| {
            let pkt = conn.encode_compressed_packet(id, payload);
            let prepared = conn.prepare_for_send(pkt);
            world
                .raknet
                .send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
        };
        if conn.current_dimension != dimension {
            if conn.visible_entities.remove(&unique_id) {
                send(conn, packet_id::REMOVE_ACTOR, &remove);
            }
            continue;
        }
        let transition = entity_culling::classify_transition(
            &mut conn.visible_entities,
            unique_id,
            position,
            conn.position,
            conn.view_distance,
        );
        match transition {
            VisibilityTransition::StillHidden => {}
            VisibilityTransition::JustLeft => send(conn, packet_id::REMOVE_ACTOR, &remove),
            VisibilityTransition::JustEntered => {
                if !despawn {
                    send(conn, packet_id::ADD_ACTOR, &add_packet());
                } else {
                    conn.visible_entities.remove(&unique_id);
                }
            }
            VisibilityTransition::StillVisible => {
                for (id, payload) in packets {
                    send(conn, *id, payload);
                }
                if despawn {
                    conn.visible_entities.remove(&unique_id);
                    send(conn, packet_id::REMOVE_ACTOR, &remove);
                }
            }
        }
    }
}

/// Applies to the world what a projectile tick asked for.
fn apply(world: &mut World, lightning: &mut Lightning, event: Event) {
    match event {
        Event::Broadcast {
            dimension,
            position,
            id,
            payload,
        } => broadcast_near(world, dimension, position, id, &payload),
        Event::Damage {
            owner,
            target,
            damage,
            motion,
            is_trident,
            on_fire,
            punch,
            knockback,
            incendiary,
        } => apply_damage(
            world, owner, target, damage, motion, is_trident, on_fire, punch, knockback, incendiary,
        ),
        Event::StrikeLightning {
            dimension,
            position,
        } => {
            lightning.spawn(
                crate::player_registry::next_entity_id(),
                position,
                dimension,
            );
        }
        Event::Teleport { owner, target } => {
            // `EnderPearl::onHit`: particle and sound at the start, sound at the arrival, then 5 points of fall
            // damage.
            let Some(conn) = world
                .connections
                .values_mut()
                .find(|c| c.entity_runtime_id == owner && c.is_in_game())
            else {
                return;
            };
            let level_event = |event_id, position| {
                LevelEvent {
                    event_id,
                    position,
                    event_data: 0,
                }
                .encode()
            };
            let origin = conn.feet_position();
            let target = to_f32(target);
            conn.player.out.to_all(
                packet_id::LEVEL_EVENT,
                level_event(LevelEvent::PARTICLE_ENDERMAN_TELEPORT, origin),
            );
            conn.player.out.to_all(
                packet_id::LEVEL_EVENT,
                level_event(LevelEvent::SOUND_ENDERMAN_TELEPORT, origin),
            );
            let eye = [target[0], target[1] + crate::player::EYE_HEIGHT, target[2]];
            let addr = conn.addr;
            for pkt in conn.teleport_to(eye) {
                let prepared = conn.prepare_for_send(pkt);
                world
                    .raknet
                    .send_to_session(&addr, prepared, Reliability::ReliableOrdered, true);
            }
            conn.player.out.to_all(
                packet_id::LEVEL_EVENT,
                level_event(LevelEvent::SOUND_ENDERMAN_TELEPORT, target),
            );
            conn.attack(&mut DamageSource::new(DamageCause::Fall, 5.0));
        }
        Event::DropXp {
            dimension,
            position,
            amount,
        } => {
            crate::spawn_and_broadcast_xp_orb(
                world.connections,
                world.raknet,
                world.passive_entities,
                dimension,
                position,
                amount,
            );
        }
        Event::Splash {
            dimension,
            position,
            area,
            potion,
            direct_hit,
        } => {
            let effects = crate::player::items::potion_effects(u32::from(potion));
            let hit: Vec<(u64, bool, f64)> = targets_in(world, dimension)
                .into_iter()
                .filter(|t| t.bbox.intersects(&area))
                .filter_map(|t| {
                    let distance = ray::distance_squared(t.eye, position);
                    if distance > 16.0 {
                        return None;
                    }
                    let multiplier = if Some(t.runtime_id) == direct_hit {
                        1.0
                    } else {
                        1.0 - distance.sqrt() / 4.0
                    };
                    Some((t.runtime_id, t.is_player, multiplier))
                })
                .collect();
            for (runtime_id, is_player, multiplier) in hit {
                // Lasting effects scaled down with the distance; under a second: nothing. PMMP also scales them to
                // three quarters, BDS 1.26.66.1 does not: the poison potion of a witch gives the player it hits its
                // 900 ticks (`special.json`).
                let scaled = effects.iter().filter_map(|effect| {
                    if effect.kind.is_instant() {
                        return Some(effect.clone());
                    }
                    let duration = (f64::from(effect.duration_ticks) * multiplier).round() as i32;
                    (duration >= 20).then(|| {
                        let mut effect = effect.clone();
                        effect.duration_ticks = duration;
                        effect
                    })
                });
                if !is_player {
                    // BDS 1.26.66.1 (`special.json`): the witch also takes the poison of its own potion.
                    // shortcut: an instant effect hits a mob at full potency, without the distance factor; revisit with a harming potion thrown near a mob on BDS.
                    for effect in scaled {
                        crate::mob_effects::apply_from_world(world, runtime_id, effect, 1.0);
                    }
                    continue;
                }
                let Some(conn) = player_mut(world, runtime_id) else {
                    continue;
                };
                for effect in scaled {
                    if effect.kind.is_instant() {
                        conn.apply_instant_effect(
                            &effect,
                            multiplier as f32,
                            Some(position.map(|v| v as f32)),
                        );
                    } else {
                        conn.add_effect(effect);
                    }
                }
            }
        }
        Event::Cloud(_) | Event::WitherSkull { .. } | Event::ChargeExplosion { .. } => {}
        Event::AfterSync(event) => apply(world, lightning, *event),
        Event::TargetHit { owner, level } => {
            let Some(conn) = player_mut(world, owner) else {
                return;
            };
            let event = mc_rs_proto::packets::telemetry::TargetBlockHitEvent {
                actor_unique_id: conn.entity_unique_id,
                redstone_level: i32::from(level),
            };
            conn.player
                .out
                .to_self
                .push((packet_id::LEGACY_TELEMETRY_EVENT, event.encode()));
        }
        Event::GiveTrident {
            owner,
            item,
            favored_slot,
        } => {
            let Some(conn) = player_mut(world, owner) else {
                return;
            };
            if let Some(rest) = conn.return_trident(item, favored_slot) {
                let dimension = conn.current_dimension;
                let feet = conn.feet_position();
                drop_item(world, dimension, feet, rest);
            }
        }
        Event::DropItem {
            dimension,
            position,
            item,
        } => drop_item(world, dimension, position, item),
        Event::Chicks {
            dimension,
            position,
            count,
        } => {
            for _ in 0..count {
                let chick = world
                    .mob_entities
                    .spawn_baby(crate::mob_entities::MobKind::Chicken, position);
                world
                    .mob_entities
                    .set_dimension(chick.base.entity_runtime_id, dimension);
            }
        }
        Event::Blocks { dimension, changes } => {
            for (position, runtime_id) in changes {
                let payload = UpdateBlock {
                    position,
                    runtime_id,
                    flags: 3,
                    layer: 0,
                }
                .encode();
                let at = [position[0] as f32, position[1] as f32, position[2] as f32];
                broadcast_near(world, dimension, at, packet_id::UPDATE_BLOCK, &payload);
            }
        }
    }
}

/// `World::dropItem` : mouvement aléatoire de PMMP (`lcg_value() * 0,2 - 0,1`, 0,2 vers le haut).
fn drop_item(world: &mut World, dimension: i32, position: [f32; 3], item: ItemStack) {
    if item.is_air() {
        return;
    }
    let mut rng = rand::thread_rng();
    let spawn = crate::item_entities::PendingItemEntitySpawn {
        item,
        position,
        velocity: [
            rng.gen::<f32>() * 0.2 - 0.1,
            0.2,
            rng.gen::<f32>() * 0.2 - 0.1,
        ],
        dimension,
        pickup_delay: crate::item_entities::DEFAULT_PICKUP_DELAY,
        owner: crate::item_entities::NO_OWNER,
    };
    crate::spawn_and_broadcast_item_entity(
        "projectile",
        world.connections,
        world.raknet,
        world.item_entities,
        spawn,
    );
}

/// Cible sous Résistance au feu, que l'impact d'une petite boule de feu ne touche pas.
// shortcut: seule la Résistance au feu protège, pas le `minecraft:fire_immune` des mobs (blaze, ghast, wither…) ; à reprendre avec un blaze touché par la boule d'un autre.
fn fire_protected(world: &World, target: &Target) -> bool {
    use crate::effects::EffectKind;
    if target.is_player {
        world
            .connections
            .values()
            .find(|c| c.entity_runtime_id == target.runtime_id)
            .is_some_and(|c| c.player.effects.has(EffectKind::FireResistance))
    } else {
        world
            .mob_entities
            .get(target.runtime_id)
            .is_some_and(|m| m.effects.has(EffectKind::FireResistance))
    }
}

/// `Projectile::onHitEntity` : `EntityDamageByChildEntityEvent`, le feu du projectile, puis le
/// recul de Frappe (`Arrow::onHitEntity`).
#[allow(clippy::too_many_arguments)]
fn apply_damage(
    world: &mut World,
    owner: Option<u64>,
    target: Target,
    damage: f32,
    motion: Vec3,
    is_trident: bool,
    on_fire: bool,
    punch: f64,
    knockback: bool,
    incendiary: bool,
) {
    if incendiary && fire_protected(world, &target) {
        return;
    }
    let owner_conn = owner.and_then(|o| {
        world
            .connections
            .values()
            .find(|c| c.entity_runtime_id == o && c.is_in_game())
    });
    let strength = owner_conn.map_or(0, |c| c.attacker_effect_levels().0);
    // Lanceur joueur, sinon mob (flèche de squelette, charge de blaze…).
    let attacker = owner_conn.map(|c| c.as_attacker()).or_else(|| {
        let mob = owner.and_then(|o| world.mob_entities.get(o))?;
        Some(world.mob_attacker(mob.base.entity_runtime_id, mob.base.position))
    });
    let child = ChildProjectile {
        is_trident,
        motion: to_f32(motion),
    };
    let mut source = DamageSource::by_child(attacker, child, damage);
    // `addAttackerModifiers` : la Force du lanceur compte aussi pour ses projectiles.
    if strength > 0 {
        source.set_modifier(DamageModifier::Strength, damage * 0.3 * strength as f32);
    }
    if !knockback {
        source.knockback = 0.0;
    }
    let horizontal = (motion[0] * motion[0] + motion[2] * motion[2]).sqrt();
    if target.is_player {
        let Some(conn) = player_mut(world, target.runtime_id) else {
            return;
        };
        conn.attack(&mut source);
        if source.blocked_by_shield {
            return;
        }
        if on_fire {
            conn.set_on_fire(5);
        }
        if punch > 0.0 && horizontal > 0.0 {
            let k = punch * 0.6 / horizontal;
            conn.add_motion([(motion[0] * k) as f32, 0.1, (motion[2] * k) as f32]);
        }
        return;
    }
    world.damage_entity(target.runtime_id, &mut source);
    if !source.cancelled {
        // Recul dans le sens du projectile (`Living::attack` avec un enfant), Frappe comprise.
        let feet = target.feet();
        let from = [
            (feet[0] - motion[0]) as f32,
            feet[1] as f32,
            (feet[2] - motion[2]) as f32,
        ];
        world.mob_entities.apply_knockback(
            target.runtime_id,
            from,
            source.knockback + (punch * 0.6) as f32,
        );
    }
    // shortcut: les mobs de mc-rs ne brûlent qu'au soleil, la flèche enflammée ne les embrase pas, à
    // brancher quand les mobs auront un état « en feu ».
}

/// Explosion d'une fusée : particules et sons pour les joueurs proches, puis dégâts d'explosion d'entité aux
/// cibles (Allay `DamageContainer.entityExplosion`, message `death.attack.fireworks`).
fn explode_firework(world: &mut World, firework: &Firework, blast: firework::Blast) {
    let position = firework.position();
    for (id, payload) in firework.explosion_packets() {
        broadcast_near(world, firework.dimension, position, id, &payload);
    }
    let runtime_id = firework.runtime_id();
    for (target, _, damage) in blast.hits {
        let attacker = Attacker {
            runtime_id,
            position,
            kind: AttackerKind::Firework,
        };
        let mut source =
            DamageSource::by_entity(attacker, DamageCause::EntityExplosion, damage, 0, 0);
        world.damage_entity(target, &mut source);
    }
}

/// Wither II from a wither skull on the entity it hits (`mob_effect` of `wither_skull.json`).
fn wither_effect(world: &mut World, target: Target) {
    let Some(effect) = crate::mob_wither::skull_effect(world.mob_entities.difficulty) else {
        return;
    };
    if target.is_player {
        if let Some(conn) = player_mut(world, target.runtime_id) {
            conn.add_effect(effect);
        }
    } else {
        crate::mob_effects::apply_from_world(world, target.runtime_id, effect, 1.0);
    }
}

/// Effects of a cloud on an entity (`AreaEffectCloud::entityBaseTick`): a quarter of the duration, instant effects at
/// half potency (BDS 1.26.70.3 for a player, `nuages`).
// shortcut: a mob gets the player's rule, as in Java's `AreaEffectCloud`, not measured on BDS; revisit with a harness
// where a mob stands in a lingering cloud.
fn apply_cloud_effects(
    world: &mut World,
    runtime_id: u64,
    effects: &[crate::effects::EffectInstance],
) {
    for effect in effects {
        let mut effect = effect.clone();
        if !effect.kind.is_instant() {
            effect.duration_ticks = (f64::from(effect.duration_ticks) / 4.0).round() as i32;
        }
        match player_mut(world, runtime_id) {
            Some(conn) if effect.kind.is_instant() => conn.apply_instant_effect(&effect, 0.5, None),
            Some(conn) => {
                conn.add_effect(effect);
            }
            None => {
                // The hurt knocks the mob straight up, as the player (`nuages/persistant-degats-cochon`: the pig
                // rises 1.15 blocks at each hurt, not at the hits its invulnerability ignores).
                if crate::mob_effects::apply_from_world(world, runtime_id, effect, 0.5) {
                    world.mob_entities.knock_up(runtime_id);
                }
            }
        }
    }
}

/// Inventaire d'un joueur vu par les projectiles (ramassage).
impl Connection {
    /// `Arrow::onCollideWithPlayer` : la main secondaire si elle tient déjà des flèches, sinon
    /// l'inventaire. Vrai si la flèche disparaît.
    fn pick_up_arrow(&mut self, pickup: Pickup) -> bool {
        let Some(arrow) = crate::player::items::plain_stack("minecraft:arrow") else {
            return false;
        };
        let finite = self.gamemode != 1;
        if pickup == Pickup::None || (pickup == Pickup::Creative && finite) {
            return false;
        }
        if !finite {
            return true;
        }
        let offhand = &self.inventory.offhand.item;
        if crate::player::items::stacks_with(offhand, &arrow)
            && offhand.count < crate::player::items::max_stack(offhand)
        {
            let mut merged = offhand.clone();
            merged.count += 1;
            self.inventory_manager
                .set_slot(&mut self.inventory, InvKey::Offhand, 0, merged);
            return true;
        }
        if !self.can_add_item(&arrow) {
            return false;
        }
        self.add_item(arrow);
        true
    }

    /// `Trident::onCollideWithPlayer` : rendu à qui a de la place ; lancé en créatif, il disparaît
    /// sans être rendu.
    fn pick_up_trident(&mut self, item: &ItemStack, spawned_in_creative: bool) -> bool {
        if spawned_in_creative {
            return true;
        }
        let finite = self.gamemode != 1;
        if finite && !self.can_add_item(item) {
            return false;
        }
        self.add_item(item.clone());
        true
    }

    /// Allay `giveTridentToPlayer` : l'emplacement d'où il est parti s'il est vide (rien s'il
    /// tient déjà un trident), sinon l'inventaire. Renvoie ce qui n'a pas trouvé de place.
    fn return_trident(&mut self, item: ItemStack, favored_slot: Option<u8>) -> Option<ItemStack> {
        if let Some(slot) = favored_slot.map(usize::from) {
            if let Some(current) = self.inventory.slots.get(slot).map(|s| s.item.clone()) {
                if current.is_air() {
                    self.inventory_manager
                        .set_slot(&mut self.inventory, InvKey::Main, slot, item);
                    return None;
                }
                if crate::player::items::item_name(&current) == Some("minecraft:trident") {
                    return None;
                }
            }
        }
        if self.can_add_item(&item) {
            self.add_item(item);
            None
        } else {
            Some(item)
        }
    }

    /// Mouvement ajouté au joueur (`Entity::setMotion($this->getMotion()->add(...))`), le recul
    /// du même tick compris.
    pub(crate) fn add_motion(&mut self, delta: [f32; 3]) {
        let base = match self.player.tick_motion {
            Some((tick, motion)) if tick == self.player.game_tick => motion,
            _ => [0.0; 3],
        };
        self.set_motion([base[0] + delta[0], base[1] + delta[1], base[2] + delta[2]]);
    }

    /// Mouvement imposé au joueur (`Entity::setMotion`), envoyé à lui et à ceux qui le voient.
    pub(crate) fn set_motion(&mut self, motion: [f32; 3]) {
        self.player.tick_motion = Some((self.player.game_tick, motion));
        let payload = combat_packets::encode_set_actor_motion(self.entity_runtime_id, motion, 0);
        self.player.out.to_all(packet_id::SET_ACTOR_MOTION, payload);
        self.follow_knockback(motion);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn piercing_four_wounds_five_still_targets_in_a_row() {
        // Six cibles immobiles alignées, comme `armes/arbalete-perforation` : Perforation IV en blesse cinq.
        let targets: Vec<Target> = (0..6)
            .map(|i| Target {
                runtime_id: 10 + i,
                bbox: Aabb::of_entity([0.5, 200.0, 3.5 + i as f64], 0.6, 1.9),
                eye: [0.5, 201.6, 3.5 + i as f64],
                is_player: false,
                actor_type: "minecraft:zombie",
            })
            .collect();
        let mut arrow = Projectile::new(
            ProjectileKind::Arrow,
            [0.5, 201.52, 0.5],
            [0.0, 0.0, 3.15],
            0.0,
            0.0,
            1,
            0,
        );
        arrow.crossbow = true;
        arrow.piercing_level = 4;
        let mut cache = crate::block::testing::flat_cache("cx-piercing-row");
        let mut events = Vec::new();
        for _ in 0..8 {
            arrow.update(&mut cache, &targets, false, &mut events);
        }
        let wounded: Vec<u64> = events
            .iter()
            .filter_map(|e| match e {
                Event::Damage { target, .. } => Some(target.runtime_id),
                _ => None,
            })
            .collect();
        assert_eq!(wounded, [10, 11, 12, 13, 14]);
    }

    #[test]
    fn piercing_spends_one_pass_per_impact_and_stops_at_its_limit() {
        let target = |runtime_id, z| Target {
            runtime_id,
            bbox: Aabb::of_entity([0.0, 0.0, z], 0.6, 2.0),
            eye: [0.0, 1.5, z],
            is_player: false,
            actor_type: "minecraft:husk",
        };
        let start = [0.0, 1.5, 0.0];
        let end = [0.0, 1.5, 3.0];
        let search = Aabb::of_entity(start, 2.0, 2.0).add_coord([0.0, 0.0, 3.0]);
        let targets = [target(3, 2.2), target(2, 1.1)];
        let mut arrow = Projectile::new(ProjectileKind::Arrow, start, end, 0.0, 0.0, 1, 0);
        arrow.piercing_level = 1;
        let cache = crate::block::testing::flat_cache("cx-trident-piercing");
        let mut events = Vec::new();
        let Some((HitObject::Entity(first), _)) =
            arrow.first_entity_hit(start, end, search, &targets, &[])
        else {
            panic!("cible proche manquante");
        };
        assert_eq!(first.runtime_id, 2);
        assert!(arrow.on_hit_entity(first, &cache, false, &mut events));
        assert!(!arrow.despawn);
        // Retouchée au tick suivant : ni dégât ni traversée de plus.
        let damages = events.len();
        assert!(arrow.on_hit_entity(first, &cache, false, &mut events));
        assert_eq!(events.len(), damages);
        let Some((HitObject::Entity(second), _)) =
            arrow.first_entity_hit(start, end, search, &targets, &[first.runtime_id])
        else {
            panic!("seconde cible manquante");
        };
        assert_eq!(second.runtime_id, 3);
        assert!(!arrow.on_hit_entity(second, &cache, false, &mut events));
        assert!(arrow.despawn);
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn drag_comes_before_gravity() {
        // `Entity::tryChangeMovement` : y = y × 0,99 − 0,05 pour une flèche.
        let mut p = Projectile::new(
            ProjectileKind::Arrow,
            [0.5, 100.0, 0.5],
            [0.0, 1.0, 0.0],
            0.0,
            0.0,
            1,
            0,
        );
        let friction = 1.0 - p.kind.drag();
        let my = p.motion[1] * friction - p.kind.gravity();
        p.motion[1] = my;
        assert!((p.motion[1] - 0.94).abs() < 1e-12);
    }

    #[test]
    fn arrow_damage_follows_speed() {
        let mut p = Projectile::new(
            ProjectileKind::Arrow,
            [0.0; 3],
            [0.0, 0.0, 3.0],
            0.0,
            0.0,
            1,
            0,
        );
        let mut rng = rand::thread_rng();
        // ceil(3 × ceil(2)) = 6.
        assert_eq!(p.result_damage(&mut rng), 6.0);
        // Puissance V : 2 + 3 = 5 → ceil(3 × 5) = 15.
        p.damage += 3.0;
        assert_eq!(p.result_damage(&mut rng), 15.0);
        // Critique : 15 + [0, 9[.
        p.critical = true;
        let d = p.result_damage(&mut rng);
        assert!((15.0..24.0).contains(&d));
        let snowball =
            Projectile::new(ProjectileKind::Snowball, [0.0; 3], [0.0; 3], 0.0, 0.0, 1, 0);
        assert_eq!(snowball.result_damage(&mut rng), 0.0);
        let potion = Projectile::new(
            ProjectileKind::SplashPotion,
            [0.0; 3],
            [0.0; 3],
            0.0,
            0.0,
            1,
            0,
        );
        assert_eq!(potion.result_damage(&mut rng), -1.0);
    }

    #[test]
    fn splash_color_mixes_levels() {
        use crate::effects::{EffectInstance, EffectKind};
        assert_eq!(mix_effect_colors(&[]), None);
        // Couleurs de BDS 1.26.66.1 (`special.json`) : potions jetables de poison et de dégâts.
        let poison = mix_effect_colors(&[EffectInstance::new(EffectKind::Poison, 900, 0)]);
        assert_eq!(poison.map(|c| c as i32), Some(-7888029));
        let harming = mix_effect_colors(&[EffectInstance::new(EffectKind::InstantDamage, 1, 0)]);
        assert_eq!(harming.map(|c| c as i32), Some(-5675670));
        // Une seule couleur : elle-même, opaque.
        let c = mix_effect_colors(&[EffectInstance::new(EffectKind::Speed, 100, 0)]).unwrap();
        assert_eq!(c, 0xFF33_EBFF);
        // Niveau II compte deux fois.
        let c = mix_effect_colors(&[
            EffectInstance::new(EffectKind::Speed, 100, 1),
            EffectInstance::new(EffectKind::Poison, 100, 0),
        ])
        .unwrap();
        let expect = |a: u32, b: u32| (2 * a + b) / 3;
        assert_eq!(
            c,
            0xFF00_0000 | expect(51, 135) << 16 | expect(235, 163) << 8 | expect(255, 99)
        );
    }

    #[test]
    fn loyal_trident_comes_back_then_is_handed_over() {
        let mut t = Projectile::new(
            ProjectileKind::Trident,
            [0.0, 64.0, 10.0],
            [0.0; 3],
            0.0,
            0.0,
            1,
            0,
        );
        t.loyalty = 3;
        t.returning = true;
        t.owner_eye = Some((0, [0.0, 65.62, 0.0]));
        let mut events = Vec::new();
        t.update_returning(&mut events);
        // 15 % de la distance par tick au niveau III.
        assert!((t.motion[2] + 1.5).abs() < 1e-9);
        for _ in 0..40 {
            if t.despawn {
                break;
            }
            t.update_returning(&mut events);
        }
        assert!(t.despawn);
        assert!(matches!(
            events.last(),
            Some(Event::GiveTrident { owner: 1, .. })
        ));
        // Lanceur parti : le trident tombe au sol.
        let mut lost = t.clone();
        lost.despawn = false;
        lost.owner_eye = None;
        let mut events = Vec::new();
        lost.update_returning(&mut events);
        assert!(lost.despawn && matches!(events[0], Event::DropItem { .. }));
    }

    #[test]
    fn trident_applies_impaling_and_channels_only_in_exposed_thunder() {
        use crate::enchantments::{add_enchantment, EnchantmentInstance};

        let mut cache = crate::block::testing::flat_cache("cx-trident-impact");
        let y = crate::block::testing::ground(&mut cache);
        let feet = [0.5, f64::from(y), 2.6];
        let target = Target {
            runtime_id: 2,
            bbox: Aabb::of_entity(feet, 1.4, 2.7),
            eye: [feet[0], feet[1] + 1.5, feet[2]],
            is_player: false,
            actor_type: "minecraft:iron_golem",
        };
        let mut item = crate::block::world::item_stack("minecraft:trident", 1).unwrap();
        add_enchantment(
            &mut item,
            EnchantmentInstance::new(EnchantmentKind::Impaling, 3),
        );
        add_enchantment(
            &mut item,
            EnchantmentInstance::new(EnchantmentKind::Channeling, 1),
        );
        cache.block_updates.rules.raining = true;

        for (thundering, roof, damage, strike) in [
            (false, false, 15.5, None),
            (true, false, 15.5, Some([0.0, y as f32, 2.0])),
            (true, true, 8.0, None),
        ] {
            if roof {
                cache.set_block(0, y + 4, 2, BLOCKS.stone);
            }
            let mut trident = Projectile::new(
                ProjectileKind::Trident,
                target.eye,
                [0.0; 3],
                0.0,
                0.0,
                1,
                0,
            );
            trident.item = item.clone();
            let mut events = Vec::new();
            assert!(!trident.on_hit_entity(target, &cache, thundering, &mut events));
            assert!(matches!(events[0], Event::Damage { damage: actual, .. } if actual == damage));
            let lightning = events.iter().find_map(|event| match event {
                Event::StrikeLightning { position, .. } => Some(*position),
                _ => None,
            });
            assert_eq!(lightning, strike);
        }
    }

    #[test]
    fn crossbow_arrow_deals_allay_critical_damage() {
        let mut a = Projectile::new(
            ProjectileKind::Arrow,
            [0.0; 3],
            [0.0, 0.0, 5.25],
            0.0,
            0.0,
            1,
            0,
        );
        a.crossbow = true;
        a.critical = true;
        assert_eq!(a.result_damage(&mut rand::thread_rng()), 10.0);
    }

    #[test]
    fn direction_matches_pmmp() {
        let d = direction(0.0, 0.0);
        assert!(d[0].abs() < 1e-9 && d[1].abs() < 1e-9 && (d[2] - 1.0).abs() < 1e-9);
        let d = direction(90.0, 0.0);
        assert!((d[0] + 1.0).abs() < 1e-9);
        let d = direction(0.0, -90.0);
        assert!((d[1] - 1.0).abs() < 1e-9);
    }
}

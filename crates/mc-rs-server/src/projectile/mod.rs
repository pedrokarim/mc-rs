//! Projectiles lancés par les joueurs, port de PMMP `entity/projectile/*` : flèche, boule de neige,
//! œuf, perle de l'Ender, fiole d'expérience, potions jetables et persistantes, trident. Le
//! mouvement suit `Entity::onUpdate` (traînée avant la gravité, `Projectile::move` par lancer de
//! rayon), la diffusion suit `Entity::updateMovement`. Les effets sur le reste du monde (dégâts,
//! téléportation, effets de potion, ramassage) passent par [`World`] après le tick.

pub mod cloud;
mod events;
pub mod eye_of_ender;
pub mod firework;
pub mod fishing;
mod hit;
mod manager;
mod pickup;
pub mod ray;
mod storage;

use events::{
    apply, apply_cloud_effects, apply_damage, drop_item, explode_firework, wither_effect,
};
pub(crate) use manager::sync_entity;
use manager::{broadcast_near, player_mut, targets_in};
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
}

#[cfg(test)]
mod tests;

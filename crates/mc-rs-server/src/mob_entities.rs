use std::collections::HashMap;

use crate::event::entity::DamageCause;
use mc_rs_proto::packets::player::{ItemStack, PlayerAttribute, UpdateAttributes};

use crate::ai::{AiComponent, AiEffect, PlayerSnapshot};
use crate::entity::{living_metadata, mob_attributes, EntityBase};
use crate::item_registry;
use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;

/// Sauvegarde du mob dans le monde (`entity_storage`).
#[path = "mob_storage.rs"]
pub(crate) mod storage;

/// Catégorie de comportement d'un mob.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobCategory {
    Hostile, // traque + attaque le joueur
    Passive, // erre + fuit si blessé (+ tempt/reproduction si nourriture)
    Neutral, // erre, n'attaque pas spontanément (v1)
    /// Objet sans vie propre (bateau, wagonnet, porte-armure) : pas d'IA, ni
    /// spawn naturel, ni despawn.
    Object,
}

/// Dimension d'habitat naturel d'un mob (cf `MobKind::habitat`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Habitat {
    Overworld,
    Nether,
    End,
}

/// Profil d'IA assigné à l'espèce (dispatché par `species::build_behavior_group`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiProfile {
    Melee,         // chasse + frappe au corps-à-corps
    Bow,           // garde ses distances + tire des flèches
    CreeperSwell,  // s'amorce et explose
    Passive,       // errance + fuite (+ tempt)
    Neutral,       // errance seule
    Flying,        // vole et erre en 3D (pas de gravité)
    FlyingShooter, // vole + lance des boules de feu (ghast/blaze)
    FlyingMelee,   // vole et fonce sur le joueur (phantom/vex)
    Creaking,      // immobile quand un joueur le regarde, sinon fonce
    Dragon,        // ender dragon : cercle ↔ strafe + souffle (phases)
    GuardianLaser, // guardian : se tient à distance, charge un rayon, frappe
    Inert,         // objet : aucun comportement (bateau, wagonnet, porte-armure)
    Spellcaster,   // évocateur : fuit le joueur, ses sorts sont dans `mob_spells`
}

/// Descripteur statique par espèce. Ajouter un mob = ajouter une variante +
/// une ligne ici. La santé vient de [`crate::mob_hp`], le butin de
/// [`crate::loot_table`], et les règles de spawn de `spawn_rules_vanilla`.
struct MobDesc {
    id: &'static str,   // identifiant réseau (ex "minecraft:zombie")
    name: &'static str, // nom d'affichage
    w: f32,
    h: f32,
    category: MobCategory,
    profile: AiProfile,
    attack_damage: f32,
    speed: f32,
    /// Items de reproduction (vide = non reproductible).
    breeding_food: &'static [&'static str],
}

const WHEAT: &[&str] = &["minecraft:wheat"];
const PIG_FOOD: &[&str] = &["minecraft:carrot", "minecraft:potato", "minecraft:beetroot"];
const SEEDS: &[&str] = &[
    "minecraft:wheat_seeds",
    "minecraft:beetroot_seeds",
    "minecraft:melon_seeds",
    "minecraft:pumpkin_seeds",
];

/// Drapeau DOOR_BREAKER (`EntityDataFlagDoorBreaker` de gophertunnel, 79) : second mot de drapeaux, clé 92.
const DOOR_BREAKER_FLAG: u32 = 79;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobKind {
    // Hostiles mêlée
    Zombie,
    Husk,
    Drowned,
    ZombieVillager,
    Spider,
    CaveSpider,
    Silverfish,
    Endermite,
    WitherSkeleton,
    Vindicator,
    Evoker,
    Ravager,
    Hoglin,
    Zoglin,
    PiglinBrute,
    Enderman,
    Warden,
    Creaking,
    // Hostiles à distance (arc/arbalète)
    Skeleton,
    Stray,
    Bogged,
    Pillager,
    Witch,
    Breeze,
    Shulker,
    // Hostile spécial
    Creeper,
    Slime,
    MagmaCube,
    Blaze,
    Ghast,
    Phantom,
    Vex,
    // Boss
    Wither,
    EnderDragon,
    // Aquatiques
    Squid,
    GlowSquid,
    Dolphin,
    Cod,
    Salmon,
    Pufferfish,
    TropicalFish,
    Guardian,
    ElderGuardian,
    // Neutres
    ZombifiedPiglin,
    Piglin,
    IronGolem,
    SnowGolem,
    Wolf,
    PolarBear,
    Goat,
    Llama,
    // Passifs
    Cow,
    Mooshroom,
    Pig,
    Sheep,
    Chicken,
    Rabbit,
    Horse,
    ZombieHorse,
    Donkey,
    Mule,
    Cat,
    Ocelot,
    Fox,
    Panda,
    Turtle,
    Villager,
    WanderingTrader,
    Bat,
    Parrot,
    Camel,
    Armadillo,
    Sniffer,
    // Volants
    Allay,
    Bee,
    // Nether
    Strider,
    // Ajoutés le 2026-12-15 (chantier « Entités et mobs manquants ») : définitions de bedrock-samples 1.26.70.3,
    // métadonnées et attributs relevés sur BDS (`mob_metadata_bds.json`).
    Axolotl,
    CamelHusk,
    CopperGolem,
    Frog,
    Frostbite,
    HappyGhast,
    Nautilus,
    ZombieNautilus,
    Npc,
    Parched,
    SkeletonHorse,
    SulfurCube,
    Tadpole,
    TraderLlama,
    // Objets (montures et décor)
    /// Coussin (`cushion.json`, 1.26.60) : siège posé, sans gravité ni attributs ; BDS 1.26.70.3 le crée par
    /// `/summon` (variante 15, « White Cushion »).
    Cushion,
    Boat,
    ChestBoat,
    Minecart,
    ChestMinecart,
    /// Wagonnets de `/summon` (`tnt_minecart.rs` pour la mèche et l'explosion).
    TntMinecart,
    HopperMinecart,
    CommandBlockMinecart,
    ArmorStand,
}

impl MobKind {
    /// Toutes les espèces vivantes connues (ordre = ordre de déclaration).
    pub const ALL: &'static [MobKind] = &[
        Self::Zombie,
        Self::Husk,
        Self::Drowned,
        Self::ZombieVillager,
        Self::Spider,
        Self::CaveSpider,
        Self::Silverfish,
        Self::Endermite,
        Self::WitherSkeleton,
        Self::Vindicator,
        Self::Evoker,
        Self::Ravager,
        Self::Hoglin,
        Self::Zoglin,
        Self::PiglinBrute,
        Self::Enderman,
        Self::Warden,
        Self::Creaking,
        Self::Skeleton,
        Self::Stray,
        Self::Bogged,
        Self::Pillager,
        Self::Witch,
        Self::Breeze,
        Self::Shulker,
        Self::Creeper,
        Self::Slime,
        Self::MagmaCube,
        Self::Blaze,
        Self::Ghast,
        Self::Phantom,
        Self::Vex,
        Self::Wither,
        Self::EnderDragon,
        Self::Squid,
        Self::GlowSquid,
        Self::Dolphin,
        Self::Cod,
        Self::Salmon,
        Self::Pufferfish,
        Self::TropicalFish,
        Self::Guardian,
        Self::ElderGuardian,
        Self::ZombifiedPiglin,
        Self::Piglin,
        Self::IronGolem,
        Self::SnowGolem,
        Self::Wolf,
        Self::PolarBear,
        Self::Goat,
        Self::Llama,
        Self::Cow,
        Self::Mooshroom,
        Self::Pig,
        Self::Sheep,
        Self::Chicken,
        Self::Rabbit,
        Self::Horse,
        Self::ZombieHorse,
        Self::Donkey,
        Self::Mule,
        Self::Cat,
        Self::Ocelot,
        Self::Fox,
        Self::Panda,
        Self::Turtle,
        Self::Villager,
        Self::WanderingTrader,
        Self::Bat,
        Self::Parrot,
        Self::Camel,
        Self::Armadillo,
        Self::Sniffer,
        Self::Allay,
        Self::Bee,
        Self::Strider,
        Self::Axolotl,
        Self::CamelHusk,
        Self::CopperGolem,
        Self::Frog,
        Self::Frostbite,
        Self::HappyGhast,
        Self::Nautilus,
        Self::ZombieNautilus,
        Self::Npc,
        Self::Parched,
        Self::SkeletonHorse,
        Self::SulfurCube,
        Self::Tadpole,
        Self::TraderLlama,
        Self::Boat,
        Self::ChestBoat,
        Self::Minecart,
        Self::ChestMinecart,
        Self::TntMinecart,
        Self::HopperMinecart,
        Self::CommandBlockMinecart,
        Self::ArmorStand,
        Self::Cushion,
    ];

    fn desc(self) -> MobDesc {
        // (id, name, w, h, Category, Profile, attack_damage, speed, breeding_food)
        macro_rules! d {
            ($id:literal, $name:literal, $w:expr, $h:expr, $cat:ident, $prof:ident, $dmg:expr, $spd:expr, $food:expr) => {
                MobDesc {
                    id: $id,
                    name: $name,
                    w: $w,
                    h: $h,
                    category: MobCategory::$cat,
                    profile: AiProfile::$prof,
                    attack_damage: $dmg,
                    speed: $spd,
                    breeding_food: $food,
                }
            };
        }
        match self {
            Self::Zombie => d!(
                "minecraft:zombie",
                "Zombie",
                0.6,
                1.9,
                Hostile,
                Melee,
                3.0,
                0.23,
                &[]
            ),
            Self::Husk => d!(
                "minecraft:husk",
                "Husk",
                0.6,
                1.9,
                Hostile,
                Melee,
                3.0,
                0.23,
                &[]
            ),
            Self::Drowned => d!(
                "minecraft:drowned",
                "Drowned",
                0.6,
                1.9,
                Hostile,
                Melee,
                3.0,
                0.23,
                &[]
            ),
            Self::ZombieVillager => d!(
                "minecraft:zombie_villager_v2",
                "Zombie Villager",
                0.6,
                1.9,
                Hostile,
                Melee,
                3.0,
                0.23,
                &[]
            ),
            Self::Spider => d!(
                "minecraft:spider",
                "Spider",
                1.4,
                0.9,
                Hostile,
                Melee,
                2.0,
                0.3,
                &[]
            ),
            Self::CaveSpider => d!(
                "minecraft:cave_spider",
                "Cave Spider",
                0.7,
                0.5,
                Hostile,
                Melee,
                2.0,
                0.3,
                &[]
            ),
            Self::Silverfish => d!(
                "minecraft:silverfish",
                "Silverfish",
                0.4,
                0.3,
                Hostile,
                Melee,
                1.0,
                0.25,
                &[]
            ),
            Self::Endermite => d!(
                "minecraft:endermite",
                "Endermite",
                0.4,
                0.3,
                Hostile,
                Melee,
                2.0,
                0.25,
                &[]
            ),
            Self::WitherSkeleton => d!(
                "minecraft:wither_skeleton",
                "Wither Skeleton",
                0.7,
                2.4,
                Hostile,
                Melee,
                5.0,
                0.24,
                &[]
            ),
            Self::Vindicator => d!(
                "minecraft:vindicator",
                "Vindicator",
                0.6,
                1.95,
                Hostile,
                Melee,
                9.0,
                0.35,
                &[]
            ),
            Self::Evoker => d!(
                "minecraft:evocation_illager",
                "Evoker",
                0.6,
                1.9,
                Hostile,
                Spellcaster,
                0.0,
                0.5,
                &[]
            ),
            Self::Ravager => d!(
                "minecraft:ravager",
                "Ravager",
                1.95,
                2.2,
                Hostile,
                Melee,
                12.0,
                0.3,
                &[]
            ),
            Self::Hoglin => d!(
                "minecraft:hoglin",
                "Hoglin",
                1.4,
                1.4,
                Hostile,
                Melee,
                6.0,
                0.3,
                &[]
            ),
            Self::Zoglin => d!(
                "minecraft:zoglin",
                "Zoglin",
                1.4,
                1.4,
                Hostile,
                Melee,
                6.0,
                0.3,
                &[]
            ),
            Self::PiglinBrute => d!(
                "minecraft:piglin_brute",
                "Piglin Brute",
                0.6,
                1.95,
                Hostile,
                Melee,
                7.0,
                0.35,
                &[]
            ),
            // Monstre pour l'apparition, mais neutre : sur BDS 1.26.66.1 (`special.json`), l'enderman invoqué
            // à 4 blocs du joueur ne l'attaque pas en 20 s.
            // shortcut: colère quand le joueur le regarde (`minecraft:lookat`) non portée, le regard n'a pas pu être relevé (l'enderman se téléporte avant) ; à mesurer en le regardant dès l'apparition.
            Self::Enderman => d!(
                "minecraft:enderman",
                "Enderman",
                0.6,
                2.9,
                Hostile,
                Neutral,
                7.0,
                0.3,
                &[]
            ),
            Self::Warden => d!(
                "minecraft:warden",
                "Warden",
                0.9,
                2.9,
                Hostile,
                Melee,
                16.0,
                0.3,
                &[]
            ),
            Self::Creaking => d!(
                "minecraft:creaking",
                "Creaking",
                0.9,
                2.7,
                Hostile,
                Creaking,
                4.0,
                0.4,
                &[]
            ),
            Self::Skeleton => d!(
                "minecraft:skeleton",
                "Skeleton",
                0.6,
                1.9,
                Hostile,
                Bow,
                0.0,
                0.25,
                &[]
            ),
            Self::Stray => d!(
                "minecraft:stray",
                "Stray",
                0.6,
                1.9,
                Hostile,
                Bow,
                0.0,
                0.25,
                &[]
            ),
            Self::Bogged => d!(
                "minecraft:bogged",
                "Bogged",
                0.6,
                1.9,
                Hostile,
                Bow,
                0.0,
                0.25,
                &[]
            ),
            Self::Pillager => d!(
                "minecraft:pillager",
                "Pillager",
                0.6,
                1.95,
                Hostile,
                Bow,
                0.0,
                0.35,
                &[]
            ),
            Self::Witch => d!(
                "minecraft:witch",
                "Witch",
                0.6,
                1.95,
                Hostile,
                Bow,
                0.0,
                0.25,
                &[]
            ),
            Self::Breeze => d!(
                "minecraft:breeze",
                "Breeze",
                0.6,
                1.77,
                Hostile,
                Bow,
                0.0,
                0.3,
                &[]
            ),
            // Shulker : immobile (speed 0) → tire sans bouger.
            Self::Shulker => d!(
                "minecraft:shulker",
                "Shulker",
                1.0,
                1.0,
                Hostile,
                Bow,
                0.0,
                0.0,
                &[]
            ),
            Self::Creeper => d!(
                "minecraft:creeper",
                "Creeper",
                0.6,
                1.7,
                Hostile,
                CreeperSwell,
                0.0,
                0.25,
                &[]
            ),
            Self::Slime => d!(
                "minecraft:slime",
                "Slime",
                1.02,
                1.02,
                Hostile,
                Melee,
                2.0,
                0.2,
                &[]
            ),
            Self::MagmaCube => d!(
                "minecraft:magma_cube",
                "Magma Cube",
                1.02,
                1.02,
                Hostile,
                Melee,
                4.0,
                0.2,
                &[]
            ),
            Self::Blaze => d!(
                "minecraft:blaze",
                "Blaze",
                0.6,
                1.8,
                Hostile,
                FlyingShooter,
                0.0,
                0.25,
                &[]
            ),
            Self::Ghast => d!(
                "minecraft:ghast",
                "Ghast",
                4.0,
                4.0,
                Hostile,
                FlyingShooter,
                0.0,
                0.15,
                &[]
            ),
            Self::Phantom => d!(
                "minecraft:phantom",
                "Phantom",
                0.9,
                0.5,
                Hostile,
                FlyingMelee,
                6.0,
                0.4,
                &[]
            ),
            Self::Vex => d!(
                "minecraft:vex",
                "Vex",
                0.4,
                0.8,
                Hostile,
                FlyingMelee,
                9.0,
                0.45,
                &[]
            ),
            Self::Wither => d!(
                "minecraft:wither",
                "Wither",
                0.9,
                3.5,
                Hostile,
                FlyingShooter,
                0.0,
                0.3,
                &[]
            ),
            Self::EnderDragon => d!(
                "minecraft:ender_dragon",
                "Ender Dragon",
                6.0,
                2.0,
                Hostile,
                Dragon,
                10.0,
                0.6,
                &[]
            ),
            Self::Squid => d!(
                "minecraft:squid",
                "Squid",
                0.8,
                0.8,
                Passive,
                Flying,
                0.0,
                0.2,
                &[]
            ),
            Self::GlowSquid => d!(
                "minecraft:glow_squid",
                "Glow Squid",
                0.8,
                0.8,
                Passive,
                Flying,
                0.0,
                0.2,
                &[]
            ),
            Self::Dolphin => d!(
                "minecraft:dolphin",
                "Dolphin",
                0.9,
                0.6,
                Neutral,
                Flying,
                0.0,
                0.3,
                &[]
            ),
            Self::Cod => d!(
                "minecraft:cod",
                "Cod",
                0.5,
                0.3,
                Passive,
                Flying,
                0.0,
                0.2,
                &[]
            ),
            Self::Salmon => d!(
                "minecraft:salmon",
                "Salmon",
                0.7,
                0.4,
                Passive,
                Flying,
                0.0,
                0.2,
                &[]
            ),
            Self::Pufferfish => d!(
                "minecraft:pufferfish",
                "Pufferfish",
                0.7,
                0.7,
                Passive,
                Flying,
                0.0,
                0.2,
                &[]
            ),
            Self::TropicalFish => d!(
                "minecraft:tropicalfish",
                "Tropical Fish",
                0.5,
                0.4,
                Passive,
                Flying,
                0.0,
                0.2,
                &[]
            ),
            Self::Guardian => d!(
                "minecraft:guardian",
                "Guardian",
                0.85,
                0.85,
                Hostile,
                GuardianLaser,
                6.0,
                0.3,
                &[]
            ),
            Self::ElderGuardian => d!(
                "minecraft:elder_guardian",
                "Elder Guardian",
                2.0,
                2.0,
                Hostile,
                GuardianLaser,
                8.0,
                0.3,
                &[]
            ),
            Self::ZombifiedPiglin => d!(
                "minecraft:zombie_pigman",
                "Zombified Piglin",
                0.6,
                1.9,
                Neutral,
                Neutral,
                8.0,
                0.23,
                &[]
            ),
            Self::Piglin => d!(
                "minecraft:piglin",
                "Piglin",
                0.6,
                1.95,
                Neutral,
                Neutral,
                5.0,
                0.35,
                &[]
            ),
            Self::IronGolem => d!(
                "minecraft:iron_golem",
                "Iron Golem",
                1.4,
                2.7,
                Neutral,
                Neutral,
                15.0,
                0.25,
                &[]
            ),
            Self::SnowGolem => d!(
                "minecraft:snow_golem",
                "Snow Golem",
                0.7,
                1.9,
                Neutral,
                Neutral,
                0.0,
                0.2,
                &[]
            ),
            Self::Wolf => d!(
                "minecraft:wolf",
                "Wolf",
                0.6,
                0.85,
                Neutral,
                Neutral,
                3.0,
                0.3,
                &[
                    "minecraft:beef",
                    "minecraft:mutton",
                    "minecraft:chicken",
                    "minecraft:porkchop"
                ]
            ),
            Self::PolarBear => d!(
                "minecraft:polar_bear",
                "Polar Bear",
                1.4,
                1.4,
                Neutral,
                Neutral,
                6.0,
                0.25,
                &[]
            ),
            Self::Goat => d!(
                "minecraft:goat",
                "Goat",
                0.9,
                1.3,
                Neutral,
                Neutral,
                2.0,
                0.3,
                WHEAT
            ),
            // Riposte par crachat : `ai::llama`.
            // shortcut: le lama de marchand ne suit pas de caravane, et le lama ne s'en prend pas aux loups (`nearest_attackable_target` de sa définition) ; à reprendre avec un relevé de BDS d'un lama près d'un loup.
            Self::Llama => d!(
                "minecraft:llama",
                "Llama",
                0.9,
                1.87,
                Neutral,
                Neutral,
                0.0,
                0.2,
                &["minecraft:hay_block"]
            ),
            Self::Cow => d!(
                "minecraft:cow",
                "Cow",
                0.9,
                1.4,
                Passive,
                Passive,
                0.0,
                0.2,
                WHEAT
            ),
            Self::Mooshroom => d!(
                "minecraft:mooshroom",
                "Mooshroom",
                0.9,
                1.4,
                Passive,
                Passive,
                0.0,
                0.2,
                WHEAT
            ),
            Self::Pig => d!(
                "minecraft:pig",
                "Pig",
                0.9,
                0.9,
                Passive,
                Passive,
                0.0,
                0.25,
                PIG_FOOD
            ),
            Self::Sheep => d!(
                "minecraft:sheep",
                "Sheep",
                0.9,
                1.3,
                Passive,
                Passive,
                0.0,
                0.2,
                WHEAT
            ),
            Self::Chicken => d!(
                "minecraft:chicken",
                "Chicken",
                0.4,
                0.7,
                Passive,
                Passive,
                0.0,
                0.25,
                SEEDS
            ),
            Self::Rabbit => d!(
                "minecraft:rabbit",
                "Rabbit",
                0.4,
                0.5,
                Passive,
                Passive,
                0.0,
                0.3,
                &[
                    "minecraft:carrot",
                    "minecraft:dandelion",
                    "minecraft:golden_carrot"
                ]
            ),
            Self::Horse => d!(
                "minecraft:horse",
                "Horse",
                1.4,
                1.6,
                Passive,
                Passive,
                0.0,
                0.3,
                &["minecraft:golden_apple", "minecraft:golden_carrot"]
            ),
            // vanilla_1.26.30/__brarchive/entities.brarchive, zombie_horse.json.
            Self::ZombieHorse => d!(
                "minecraft:zombie_horse",
                "Cheval zombie",
                1.4,
                1.6,
                Passive,
                Passive,
                0.0,
                0.24,
                &["minecraft:red_mushroom"]
            ),
            Self::Donkey => d!(
                "minecraft:donkey",
                "Donkey",
                1.4,
                1.6,
                Passive,
                Passive,
                0.0,
                0.3,
                &["minecraft:golden_apple", "minecraft:golden_carrot"]
            ),
            Self::Mule => d!(
                "minecraft:mule",
                "Mule",
                1.4,
                1.6,
                Passive,
                Passive,
                0.0,
                0.3,
                &["minecraft:golden_apple", "minecraft:golden_carrot"]
            ),
            Self::Cat => d!(
                "minecraft:cat",
                "Cat",
                0.6,
                0.7,
                Passive,
                Passive,
                0.0,
                0.3,
                &["minecraft:raw_cod", "minecraft:raw_salmon"]
            ),
            Self::Ocelot => d!(
                "minecraft:ocelot",
                "Ocelot",
                0.6,
                0.7,
                Passive,
                Passive,
                0.0,
                0.3,
                &["minecraft:raw_cod", "minecraft:raw_salmon"]
            ),
            Self::Fox => d!(
                "minecraft:fox",
                "Fox",
                0.6,
                0.7,
                Passive,
                Passive,
                0.0,
                0.3,
                &["minecraft:sweet_berries", "minecraft:glow_berries"]
            ),
            Self::Panda => d!(
                "minecraft:panda",
                "Panda",
                1.3,
                1.25,
                Passive,
                Passive,
                0.0,
                0.2,
                &["minecraft:bamboo"]
            ),
            Self::Turtle => d!(
                "minecraft:turtle",
                "Turtle",
                1.2,
                0.4,
                Passive,
                Passive,
                0.0,
                0.15,
                &["minecraft:seagrass"]
            ),
            Self::Villager => d!(
                "minecraft:villager_v2",
                "Villager",
                0.6,
                1.95,
                Passive,
                Passive,
                0.0,
                0.25,
                &[]
            ),
            Self::WanderingTrader => d!(
                "minecraft:wandering_trader",
                "Wandering Trader",
                0.6,
                1.95,
                Passive,
                Passive,
                0.0,
                0.25,
                &[]
            ),
            Self::Bat => d!(
                "minecraft:bat",
                "Bat",
                0.5,
                0.9,
                Passive,
                Flying,
                0.0,
                0.2,
                &[]
            ),
            Self::Parrot => d!(
                "minecraft:parrot",
                "Parrot",
                0.5,
                0.9,
                Passive,
                Flying,
                0.0,
                0.25,
                SEEDS
            ),
            // Valeurs : bedrock-samples `behavior_pack/entities/strider.json`,
            // `boat.json`, `chest_boat.json`, `minecart.json`, `armor_stand.json`.
            Self::Strider => d!(
                "minecraft:strider",
                "Strider",
                0.9,
                1.7,
                Passive,
                Passive,
                0.0,
                0.16,
                &["minecraft:warped_fungus"]
            ),
            Self::Boat => d!(
                "minecraft:boat",
                "Boat",
                1.4,
                0.455,
                Object,
                Inert,
                0.0,
                0.0,
                &[]
            ),
            Self::ChestBoat => d!(
                "minecraft:chest_boat",
                "Boat with Chest",
                1.4,
                0.455,
                Object,
                Inert,
                0.0,
                0.0,
                &[]
            ),
            Self::Minecart => d!(
                "minecraft:minecart",
                "Minecart",
                0.98,
                0.7,
                Object,
                Inert,
                0.0,
                0.0,
                &[]
            ),
            Self::ChestMinecart => d!(
                "minecraft:chest_minecart",
                "Minecart with Chest",
                0.98,
                0.7,
                Object,
                Inert,
                0.0,
                0.0,
                &[]
            ),
            Self::TntMinecart => d!(
                "minecraft:tnt_minecart",
                "Minecart with TNT",
                0.98,
                0.7,
                Object,
                Inert,
                0.0,
                0.0,
                &[]
            ),
            Self::HopperMinecart => d!(
                "minecraft:hopper_minecart",
                "Minecart with Hopper",
                0.98,
                0.7,
                Object,
                Inert,
                0.0,
                0.0,
                &[]
            ),
            Self::CommandBlockMinecart => d!(
                "minecraft:command_block_minecart",
                "Minecart with Command Block",
                0.98,
                0.7,
                Object,
                Inert,
                0.0,
                0.0,
                &[]
            ),
            Self::Cushion => d!(
                "minecraft:cushion",
                "White Cushion",
                0.999,
                0.249,
                Object,
                Inert,
                0.0,
                0.0,
                &[]
            ),
            Self::ArmorStand => d!(
                "minecraft:armor_stand",
                "Armor Stand",
                0.5,
                1.975,
                Object,
                Inert,
                0.0,
                0.0,
                &[]
            ),
            Self::Camel => d!(
                "minecraft:camel",
                "Camel",
                1.7,
                2.375,
                Passive,
                Passive,
                0.0,
                0.25,
                &["minecraft:cactus"]
            ),
            Self::Armadillo => d!(
                "minecraft:armadillo",
                "Armadillo",
                0.7,
                0.65,
                Passive,
                Passive,
                0.0,
                0.2,
                &["minecraft:spider_eye"]
            ),
            Self::Sniffer => d!(
                "minecraft:sniffer",
                "Sniffer",
                1.9,
                1.75,
                Passive,
                Passive,
                0.0,
                0.2,
                &["minecraft:torchflower_seeds"]
            ),
            Self::Allay => d!(
                "minecraft:allay",
                "Allay",
                0.35,
                0.6,
                Passive,
                Flying,
                0.0,
                0.25,
                &[]
            ),
            Self::Bee => d!(
                "minecraft:bee",
                "Bee",
                0.55,
                0.5,
                Passive,
                Flying,
                0.0,
                0.25,
                &["minecraft:dandelion", "minecraft:poppy"]
            ),
            Self::Axolotl => d!(
                "minecraft:axolotl",
                "Axolotl",
                0.75,
                0.42,
                Passive,
                Passive,
                2.0,
                0.1,
                &["minecraft:tropical_fish_bucket"]
            ),
            Self::CamelHusk => d!(
                "minecraft:camel_husk",
                "Camel Husk",
                1.7,
                2.375,
                Neutral,
                Neutral,
                0.0,
                0.09,
                &["minecraft:rabbit_foot"]
            ),
            Self::CopperGolem => d!(
                "minecraft:copper_golem",
                "Copper Golem",
                0.6,
                0.98,
                Passive,
                Passive,
                0.0,
                0.2,
                &[]
            ),
            Self::Frog => d!(
                "minecraft:frog",
                "Frog",
                0.5,
                0.55,
                Passive,
                Passive,
                0.0,
                0.1,
                &["minecraft:slime_ball"]
            ),
            Self::Frostbite => d!(
                "minecraft:frostbite",
                "Frostbite",
                0.6,
                1.9,
                Hostile,
                Melee,
                3.0,
                0.21,
                &[]
            ),
            Self::HappyGhast => d!(
                "minecraft:happy_ghast",
                "Happy Ghast",
                4.0,
                4.0,
                Passive,
                Flying,
                0.0,
                0.016,
                &["minecraft:snowball"]
            ),
            Self::Nautilus => d!(
                "minecraft:nautilus",
                "Nautilus",
                0.875,
                0.95,
                Passive,
                Passive,
                3.0,
                0.15,
                &["minecraft:pufferfish", "minecraft:pufferfish_bucket"]
            ),
            Self::ZombieNautilus => d!(
                "minecraft:zombie_nautilus",
                "Zombie Nautilus",
                0.875,
                0.95,
                Hostile,
                Melee,
                3.0,
                0.15,
                &["minecraft:pufferfish", "minecraft:pufferfish_bucket"]
            ),
            Self::Npc => d!(
                "minecraft:npc",
                "NPC",
                0.6,
                2.1,
                Object,
                Inert,
                0.0,
                0.0,
                &[]
            ),
            Self::Parched => d!(
                "minecraft:parched",
                "Parched",
                0.6,
                1.9,
                Hostile,
                Bow,
                0.0,
                0.25,
                &[]
            ),
            Self::SkeletonHorse => d!(
                "minecraft:skeleton_horse",
                "Skeleton Horse",
                1.4,
                1.6,
                Passive,
                Passive,
                0.0,
                0.2,
                &[]
            ),
            Self::SulfurCube => d!(
                "minecraft:sulfur_cube",
                "Sulfur Cube",
                0.98,
                0.98,
                Passive,
                Passive,
                0.0,
                0.4,
                &[]
            ),
            Self::Tadpole => d!(
                "minecraft:tadpole",
                "Tadpole",
                0.8,
                0.6,
                Passive,
                Passive,
                0.0,
                0.1,
                &["minecraft:slime_ball"]
            ),
            Self::TraderLlama => d!(
                "minecraft:trader_llama",
                "Trader Llama",
                0.9,
                1.87,
                Neutral,
                Neutral,
                0.0,
                0.25,
                &["minecraft:hay_block"]
            ),
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        let n = name.trim().to_ascii_lowercase();
        let n = n.strip_prefix("minecraft:").unwrap_or(&n);
        // Noms de commande de BDS pour les entités renommées en `_v2` (`/summon villager`).
        let n = match n {
            "villager" => "villager_v2",
            "zombie_villager" => "zombie_villager_v2",
            other => other,
        };
        Self::ALL.iter().copied().find(|k| k.selector_type() == n)
    }

    pub fn actor_type(self) -> &'static str {
        self.desc().id
    }

    pub fn selector_type(self) -> &'static str {
        self.desc()
            .id
            .strip_prefix("minecraft:")
            .unwrap_or(self.desc().id)
    }

    /// Liste des noms `/summon` — alimente la SoftEnum d'autocomplétion client.
    pub fn all_names() -> Vec<&'static str> {
        Self::ALL.iter().map(|k| k.selector_type()).collect()
    }

    pub fn display_name(self) -> &'static str {
        self.desc().name
    }

    /// Boîte de collision de l'adulte : celle de la définition vanilla (`minecraft:collision_box`),
    /// que BDS 1.26.66.1 envoie telle quelle dans l'AddActor (vache 0,9 × 1,3, poule 0,6 × 0,8…), sinon
    /// celle de la table. Slime et cube de magma gardent la leur, multipliée par leur taille ; le
    /// shulker n'a pas de `collision_box` dans sa définition.
    pub fn size(self) -> (f32, f32) {
        let d = self.desc();
        if !self.is_slime() {
            if let Some(def) = crate::mob_definitions::get(d.id) {
                if let (Some(w), Some(h)) = (def.width, def.height) {
                    return (w, h);
                }
            }
        }
        (d.w, d.h)
    }

    pub fn category(self) -> MobCategory {
        self.desc().category
    }

    /// Hauteur, au-dessus des pieds, des sons du mob : 0,85 × sa hauteur. Relevé sur les sons
    /// « spawn » de BDS 1.26.66.1 (mobs_summon.json) : 1,105 pour la vache (1,3), 1,615 pour le zombie
    /// et le squelette (1,9), 1,53 pour le creeper (1,8).
    // shortcut: exceptions relevées non portées (ghast et happy ghast 2, dragon 1, poisson-globe et endermite 0), à reprendre avec les sons de ces mobs.
    pub fn sound_height(self) -> f32 {
        self.size().1 * 0.85
    }

    /// Position des sons du mob dont les pieds sont en `feet`.
    pub fn sound_position(self, feet: [f32; 3]) -> [f32; 3] {
        [feet[0], feet[1] + self.sound_height(), feet[2]]
    }

    pub fn ai_profile(self) -> AiProfile {
        self.desc().profile
    }

    /// Mob hostile (traque et attaque le joueur) ?
    pub fn is_hostile(self) -> bool {
        self.desc().category == MobCategory::Hostile
    }

    /// Espèces retirées en paisible. BDS 1.26.66.1 retire le piglin zombifié et laisse vivre
    /// le piglin, le hoglin, le shulker et le dragon de l’End.
    pub fn despawns_in_peaceful(self) -> bool {
        match self {
            Self::Hoglin | Self::Shulker | Self::EnderDragon => false,
            Self::ZombifiedPiglin => true,
            _ => self.is_hostile(),
        }
    }

    /// Slime / magma cube (taille variable + split à la mort).
    pub fn is_slime(self) -> bool {
        matches!(self, Self::Slime | Self::MagmaCube)
    }

    /// Mob dont la taille vient d'un groupe de sa définition (VARIANT, boîte, vie, vitesse) et qui se divise à
    /// la mort : slime, cube de magma et cube de soufre.
    pub fn has_sizes(self) -> bool {
        self.is_slime() || self == Self::SulfurCube
    }

    /// Mob aquatique (nage en 3D dans l'eau, gravité hors de l'eau).
    pub fn is_aquatic(self) -> bool {
        matches!(
            self,
            Self::Squid
                | Self::GlowSquid
                | Self::Dolphin
                | Self::Cod
                | Self::Salmon
                | Self::Pufferfish
                | Self::TropicalFish
                | Self::Guardian
                | Self::ElderGuardian
                | Self::Axolotl
                | Self::Nautilus
                | Self::ZombieNautilus
                | Self::Tadpole
        )
    }

    /// Mob volant (vol 3D, pas de gravité) — errant, tireur ou fonceur.
    /// Les aquatiques sont exclus (ils utilisent la physique de nage).
    /// Volant dont le contrôleur déplace lui-même la boîte avec les collisions (vol relevé sur BDS).
    pub fn flies_itself(self) -> bool {
        matches!(
            self,
            Self::Allay
                | Self::Bat
                | Self::Bee
                | Self::EnderDragon
                | Self::Ghast
                | Self::Parrot
                | Self::Phantom
                | Self::Vex
        )
    }

    pub fn is_flying(self) -> bool {
        !self.is_aquatic()
            && matches!(
                self.desc().profile,
                AiProfile::Flying
                    | AiProfile::FlyingShooter
                    | AiProfile::FlyingMelee
                    | AiProfile::Dragon
            )
    }

    /// Mob qui se téléporte quand il est blessé (enderman).
    pub fn teleports(self) -> bool {
        matches!(self, Self::Enderman)
    }

    /// Boss (affiche une barre de boss).
    pub fn is_boss(self) -> bool {
        matches!(self, Self::Wither | Self::EnderDragon)
    }

    /// Nage vers la surface dans l'eau (`minecraft:behavior.float`).
    pub fn floats(self) -> bool {
        crate::mob_definitions::get(self.actor_type())
            .is_some_and(|d| d.behaviors.contains_key("float"))
    }

    /// Mob mort-vivant (famille `undead`) : les effets de soin le blessent et inversement, poison et
    /// régénération sans effet.
    pub fn is_undead(self) -> bool {
        self.has_family("undead")
    }

    pub fn has_family(self, family: &str) -> bool {
        crate::mob_definitions::get(self.actor_type())
            .is_some_and(|d| d.families.iter().any(|f| f == family))
    }

    /// Respiration du mob (`minecraft:breathable`), `None` s'il ne respire pas.
    pub fn breathable(self) -> Option<&'static crate::mob_definitions::Breathable> {
        crate::mob_definitions::get(self.actor_type()).and_then(|d| d.breathable.as_ref())
    }

    /// Luminosité sous laquelle le mob cherche une cible (araignées : 0,49), `None` s'il est toujours hostile.
    pub fn hostile_below_brightness(self) -> Option<f32> {
        crate::mob_definitions::get(self.actor_type()).and_then(|d| d.hostile_below_brightness)
    }

    /// Grimpe aux murs (`minecraft:navigation.climb` : araignée, araignée des cavernes).
    pub fn can_climb(self) -> bool {
        crate::mob_definitions::get(self.actor_type())
            .is_some_and(|d| d.navigation.contains_key("climb"))
    }

    /// Le mob peut-il disparaître loin des joueurs ? Oui si sa définition vanilla porte
    /// `minecraft:despawn` (vache, mouton, cochon, lama… comme les monstres : sur BDS 1.26.66.1,
    /// `mobs_spawn.json`, 28 des 38 animaux apparus en 20 minutes ont été retirés sans `/kill`) ;
    /// non pour le villageois, le golem de fer, le dragon, le wither, le warden… Seul un mob du
    /// spawner naturel est concerné (`MobEntity::natural`).
    pub fn can_despawn(self) -> bool {
        if self.is_boss() || self.category() == MobCategory::Object {
            return false;
        }
        crate::mob_definitions::get(self.actor_type()).is_some_and(|d| d.despawn)
    }

    /// Mort-vivant qui prend feu en plein jour à découvert (hors de l'eau).
    /// Vanilla : zombie, zombie villager, drowned (au sec), skeleton, stray,
    /// bogged. **Exclus** : husk (zombie du désert) et wither skeleton.
    pub fn burns_in_daylight(self) -> bool {
        matches!(
            self,
            Self::Zombie
                | Self::ZombieVillager
                | Self::Drowned
                | Self::Skeleton
                | Self::Stray
                | Self::Bogged
                | Self::ZombieHorse
                | Self::Frostbite
                | Self::ZombieNautilus
        )
    }

    /// Dimension d'habitat naturel du mob. Le spawner naturel ne tourne que
    /// dans l'overworld (seule dimension implémentée) : les mobs du Nether/End
    /// ne doivent JAMAIS spawner à la surface de l'overworld, même la nuit.
    /// Réf : aucun filtre de biome ne couvre certains mobs Nether (blaze,
    /// wither_skeleton n'ont pas de `biome_filter`), donc le gating par
    /// dimension est la garde primaire ; le gating par biome (cf
    /// `spawn_rules_vanilla::biome_allows`) raffine ensuite dans l'overworld.
    pub fn habitat(self) -> Habitat {
        match self {
            // Nether.
            Self::Blaze
            | Self::Ghast
            | Self::MagmaCube
            | Self::WitherSkeleton
            | Self::Hoglin
            | Self::Zoglin
            | Self::PiglinBrute
            | Self::ZombifiedPiglin
            | Self::Piglin => Habitat::Nether,
            // The End.
            Self::EnderDragon | Self::Shulker => Habitat::End,
            // Tout le reste (y compris enderman, qui spawn aussi dans
            // l'overworld via le tag de biome "monster") = overworld.
            _ => Habitat::Overworld,
        }
    }

    /// Projectile lancé par un mob à profil `Bow` au lieu d'une flèche
    /// (`None` = flèche normale).
    pub fn thrown_projectile(self) -> Option<&'static str> {
        match self {
            Self::Witch => Some("minecraft:splash_potion"),
            Self::Breeze => Some("minecraft:breeze_wind_charge_projectile"),
            Self::Shulker => Some("minecraft:shulker_bullet"),
            _ => None,
        }
    }

    /// Titre de la barre de boss : clé de traduction du nom chez BDS 1.26.70.3 (wither), nom affiché sinon.
    pub fn boss_bar_title(self) -> &'static str {
        match self {
            Self::Wither => crate::mob_wither::BOSS_BAR_TITLE,
            _ => self.display_name(),
        }
    }

    /// Couleur de la barre de boss, valeur `BossBarColor` du paquet BossEvent
    /// (0 rose … 5 violet, 6 violet Rebecca, 7 blanc ; cf `visuals::BossEvent`).
    pub fn boss_bar_color(self) -> u8 {
        match self {
            Self::Wither => crate::mob_wither::BOSS_BAR_COLOR,
            Self::EnderDragon => 0, // rose/magenta
            _ => 0,
        }
    }

    /// Distance de détection d'un joueur (blocs).
    pub fn sight_range(self) -> f64 {
        match self {
            Self::EnderDragon => 48.0, // détecte de loin
            // `max_dist` de `nearest_attackable_target` (`blaze.json`, `ghast.json`) ; BDS 1.26.70.3
            // (`volants-restes/ghast-tirs`) : le ghast perd le joueur au-delà de 28 blocs et le reprend en deçà.
            Self::Blaze => 48.0,
            Self::Ghast => 28.0,
            // `within_radius` et `max_dist` de `nearest_attackable_target` (`phantom.json`).
            Self::Phantom => 64.0,
            Self::Wither => 40.0,
            Self::Enderman => 32.0,
            _ => 16.0,
        }
    }

    /// Portée d'attaque mêlée (blocs).
    pub fn attack_range(self) -> f64 {
        2.0
    }

    /// Dégâts d'attaque mêlée de base (difficulté normale).
    pub fn attack_damage(self) -> f32 {
        self.desc().attack_damage
    }

    /// Items qui attirent / reproduisent ce mob (vide = non reproductible).
    pub fn tempting_items(self) -> &'static [&'static str] {
        self.desc().breeding_food
    }

    /// Vitesse de déplacement (blocs/tick) utilisée par le `WalkController`.
    /// Attribut `minecraft:movement` de l'adulte, lu dans la définition vanilla (`mob_definitions`) ;
    /// la table de ce fichier sert aux entités sans définition.
    pub fn movement_speed(self) -> f32 {
        crate::mob_definitions::get(self.actor_type())
            .and_then(|d| d.movement)
            .unwrap_or(self.desc().speed)
    }

    pub fn max_health(self) -> f32 {
        // Source autoritaire : `mob_hp::mob_max_hp` (couvre ~60 entités vanilla).
        crate::mob_hp::mob_max_hp(self.actor_type())
    }

    /// Mob qui peut se reproduire (passif avec une nourriture).
    pub fn is_breedable(self) -> bool {
        // Exceptions vanilla : stériles malgré une nourriture (utilisée pour la
        // séduction/l'apprivoisement, pas la reproduction). Le mulet est un
        // hybride stérile ; le tatou et le perroquet ne se reproduisent pas.
        if matches!(
            self,
            Self::Mule
                | Self::Armadillo
                | Self::Parrot
                | Self::ZombieHorse
                | Self::CamelHusk
                | Self::HappyGhast
                | Self::Tadpole
                | Self::ZombieNautilus
        ) {
            return false;
        }
        // Le loup et le lama sont neutres et se reproduisent (le loup une fois apprivoisé).
        matches!(
            self.desc().category,
            MobCategory::Passive | MobCategory::Neutral
        ) && !self.desc().breeding_food.is_empty()
    }

    /// Cet item (network id) met-il ce mob en mode amour ?
    pub fn is_breeding_food(self, item_id: i32) -> bool {
        self.tempting_items()
            .iter()
            .filter_map(|n| item_registry::network_id(n))
            .any(|id| id == item_id)
    }

    /// Butin de secours quand aucune loot table data-driven n'existe.
    pub fn default_loot(self) -> Vec<ItemStack> {
        fn item(name: &str, count: u16) -> ItemStack {
            ItemStack::new(item_registry::required_item_id(name), count, 0)
        }
        match self {
            Self::Zombie | Self::Husk | Self::Drowned | Self::ZombieVillager => {
                vec![item("minecraft:rotten_flesh", 1)]
            }
            Self::Skeleton | Self::Stray | Self::Bogged => {
                vec![item("minecraft:bone", 1), item("minecraft:arrow", 1)]
            }
            Self::WitherSkeleton => vec![item("minecraft:bone", 1), item("minecraft:coal", 1)],
            Self::Creeper => vec![item("minecraft:gunpowder", 1)],
            Self::Spider | Self::CaveSpider => vec![item("minecraft:string", 1)],
            Self::Cow | Self::Mooshroom => {
                vec![item("minecraft:beef", 1), item("minecraft:leather", 1)]
            }
            Self::Pig | Self::Hoglin => vec![item("minecraft:porkchop", 1)],
            Self::Sheep => vec![
                ItemStack::new(
                    item_registry::required_item_id("minecraft:white_wool"),
                    1,
                    0,
                ),
                item("minecraft:mutton", 1),
            ],
            Self::Chicken | Self::Parrot => {
                vec![item("minecraft:feather", 1)]
            }
            Self::Rabbit => vec![
                item("minecraft:rabbit", 1),
                item("minecraft:rabbit_hide", 1),
            ],
            Self::IronGolem => vec![item("minecraft:iron_ingot", 3)],
            Self::SnowGolem => vec![item("minecraft:snowball", 1)],
            _ => Vec::new(),
        }
    }
}

/// `attack` sound of a mob landing a melee hit, with the mob type, at mid-height of its box, `BabyMob` for a baby. Sent
/// on the tick after the hit (`MobEntity::attack_sound_due`).
pub fn melee_attack_sound(mob: &MobEntity) -> Option<Vec<u8>> {
    if !plays_attack_sound(mob.kind) {
        return None;
    }
    let height = mob
        .base
        .metadata
        .iter()
        .find_map(|(key, _, value)| match (key, value) {
            (54, mc_rs_proto::packets::player::MetadataValue::Float(h)) => Some(*h),
            _ => None,
        })
        .unwrap_or(1.9);
    // Box height times the scale (key 38): the wither skeleton, 2.01 high at scale 1.2, plays it 1.21 blocks up.
    let scale = mob
        .base
        .metadata
        .iter()
        .find_map(|(key, _, value)| match (key, value) {
            (38, mc_rs_proto::packets::player::MetadataValue::Float(s)) => Some(*s),
            _ => None,
        })
        .unwrap_or(1.0);
    let height = height * scale;
    let p = mob.base.position;
    Some(
        mc_rs_proto::packets::world::LevelSoundEvent::actor_sound(
            mc_rs_proto::packets::world::LevelSoundEvent::ATTACK,
            [p[0], p[1] + height / 2.0, p[2]],
            mob.base.actor_type.clone(),
            mob.base.entity_unique_id,
            mob.baby,
        )
        .encode(),
    )
}

/// `sound_interval` of `minecraft:angry`, in ticks, for the mobs whose anger comes with their target: 2 to 5 s for the
/// hoglin, the zoglin and the piglin brute (vanilla behavior pack 1.26.70.3; BDS `sons-melee`: `angry` one tick after
/// `mob.warning`, then 57 to 94 ticks apart).
// shortcut: the anger ends with the target, without the `duration` of the component (10 s, 30 s for the brute); revisit
// with a case where the player leaves the angry mob's sight.
fn angry_sound_interval(kind: MobKind) -> Option<(u32, u32)> {
    matches!(
        kind,
        MobKind::Hoglin | MobKind::Zoglin | MobKind::PiglinBrute
    )
    .then_some((40, 100))
}

/// Mobs that play `attack` one tick after their melee hit, blocked or not: measured on BDS 1.26.70.3 by the suite
/// `sons-melee`, by `mobs-restes/slime-cadence` (slimes, on each contact hit) and `volants-restes/phantom-pique` (the hit of
/// the phantom's swoop).
// shortcut: the other melee mobs (wolf, iron golem, piglin, zombified piglin, polar bear, bee, warden…) play no sound;
// add them when a case of `sons-melee` measures them
pub fn plays_attack_sound(kind: MobKind) -> bool {
    kind == MobKind::Phantom
        || crate::ai::slime::moves_by_jumps(kind)
        || matches!(
            kind,
            MobKind::Zombie
                | MobKind::Husk
                | MobKind::Drowned
                | MobKind::ZombieVillager
                | MobKind::Spider
                | MobKind::Endermite
                | MobKind::WitherSkeleton
                | MobKind::Vindicator
                | MobKind::Ravager
                | MobKind::Hoglin
                | MobKind::Zoglin
                | MobKind::PiglinBrute
        )
}

#[derive(Clone)]
pub struct MobEntity {
    pub base: EntityBase,
    pub kind: MobKind,
    /// Ticks de jeu « sans action » (`NoActionTimeComponent` de BDS, `noActionTime` de Java) : remis à
    /// zéro à l'apparition, par un coup reçu et tant qu'un joueur est à 32 blocs ou moins. Un mob ne
    /// disparaît au hasard qu'au-delà de 30 s. Relevé sur BDS 1.26.66.1 (`mobs_spawn.json`) : aucun des
    /// 65 mobs retirés au hasard ne l'a été avant 30 s passées sans interruption à plus de 32 blocs.
    no_action_ticks: u32,
    /// Délai d'invulnérabilité après un coup (`Living::$attackTime` de PMMP), en ticks de jeu, et
    /// dégâts de base de ce coup (`lastDamageCause`).
    attack_time: u32,
    last_damage: f32,
    /// Le dernier coup a été annulé par le délai d'invulnérabilité : pas de recul.
    last_hit_cancelled: bool,
    /// Lieu d'apparition, pour un mob du spawner naturel : il compte dans le plafond de surface ou de
    /// grotte, et lui seul peut disparaître loin des joueurs (Bedrock rend persistant tout mob invoqué,
    /// né d'un élevage, généré avec le terrain…).
    pub natural: Option<crate::mob_spawner::SpawnPlace>,
    /// Le phantom naturel est annoncé à sa position tirée avant son premier déplacement.
    defer_initial_tick: bool,
    /// Créé depuis la dernière annonce aux joueurs, hors spawner naturel : BDS 1.26.70.3 fait suivre son
    /// AddActor de ses attributs (`/summon`, œuf, conversion, éclair, mob relu après un redémarrage), jamais
    /// pour un mob déjà là qu'un joueur découvre ni pour un mob du spawner naturel (`connexion`,
    /// `graine-normale`, `refus-version`).
    pub(crate) fresh: bool,
    /// Mob naturel rendu persistant sans nom ni propriétaire : `Persistent` à côté de `NaturalSpawn` dans
    /// une sauvegarde de BDS (relevé pour un zombie qui a ramassé un objet).
    pub persistence_required: bool,
    /// État de la marche (`mob_physics`).
    motion: crate::mob_physics::MotionState,
    /// Dernier état envoyé aux joueurs (`mob_network`).
    pub(crate) net: crate::mob_network::NetState,
    /// Compteur pour les dégâts de feu (sun-burning des zombies/skeletons).
    fire_tick: u32,
    /// Distance de chute accumulée (dégâts de chute à l'atterrissage).
    fall_distance: f32,
    /// Réserve d'air en ticks (`mob_water::breathe`).
    air: i16,
    /// Effets de statut (`mob_effects`).
    pub(crate) effects: crate::effects::EffectManager,
    /// Ticks restants en « mode amour » (reproduction) ; 0 = pas en amour.
    pub(crate) in_love: u32,
    /// Ticks restants avant de pouvoir se reproduire à nouveau.
    pub(crate) breed_cooldown: u32,
    /// Ticks passés en amour avec un partenaire dans les 8 blocs (`behavior.breed`).
    mate_ticks: u32,
    /// Le mob est un bébé.
    pub(crate) baby: bool,
    /// Ticks écoulés depuis la naissance (croissance bébé → adulte).
    pub(crate) baby_age: u32,
    /// Mouton tondu (sans laine) — repousse en mangeant de l'herbe.
    pub(crate) sheared: bool,
    /// Ticks cumulés passés sur un bloc d'herbe (mouton tondu qui mange).
    eat_grass_timer: u32,
    /// Taille du slime/magma cube (1/2/4) ; 0 si ce n'est pas un slime.
    slime_size: u8,
    /// Téléportation demandée au prochain tick (enderman blessé).
    teleport_pending: bool,
    /// Ticks avant la prochaine téléportation au hasard (`mob_teleport`).
    teleport_delay: u32,
    /// État des interactions avec les joueurs (apprivoisement, selle, passagers,
    /// commerce…), géré par `entity_interact`.
    pub state: crate::entity_interact::state::MobState,
    /// Objets en main et armure (`mob_equipment.rs`).
    pub equipment: crate::mob_equipment::Equipment,
    /// Groupe minecraft:zombie_rider de l'événement minecraft:spawn_as_rider.
    pub zombie_rider: bool,
    /// Sorts de l'évocateur et minuterie des vex invoqués (`mob_spells.rs`).
    pub spell: crate::mob_spells::Caster,
    /// Charge et seconde phase du wither (`mob_wither`).
    pub wither: crate::mob_wither::WitherState,
    /// Cible prise au tick précédent : son `mob.warning` à envoyer à ce tick.
    pub(crate) warning_due: bool,
    /// `attack` sound to send on the next tick, after a melee hit ([`plays_attack_sound`]).
    pub(crate) attack_sound_due: bool,
    /// Ticks before the next `angry` sound of `minecraft:angry` ([`angry_sound_interval`]), while the mob has a target.
    angry_sound_in: Option<u32>,
}

impl MobEntity {
    /// Vie courante (attribut `minecraft:health`).
    pub fn health(&self) -> f32 {
        self.base
            .attributes
            .iter()
            .find(|a| a.name == "minecraft:health")
            .map_or(0.0, |a| a.current)
    }

    /// Proie du wither (`nearest_attackable_target` de `wither.json`) : mob vivant, ni mort-vivant ni inanimé.
    pub fn is_wither_prey(&self) -> bool {
        self.health() > 0.0 && !self.kind.is_undead() && !self.kind.has_family("inanimate")
    }

    /// Vie maximale (attribut `minecraft:health`) : celle de l'espèce, tirée dans ses bornes (`roll_health`) ou
    /// fixée par la difficulté (wither).
    pub fn max_health(&self) -> f32 {
        self.base
            .attributes
            .iter()
            .find(|a| a.name == "minecraft:health")
            .map_or_else(|| self.kind.max_health(), |a| a.max)
    }

    pub fn spawn(kind: MobKind, position: [f32; 3]) -> Self {
        let (width, height) = kind.size();
        let mut base = EntityBase::new(
            kind.actor_type(),
            kind.selector_type(),
            kind.display_name(),
            position,
            {
                let definition = crate::mob_definitions::get(kind.actor_type());
                mob_attributes(
                    kind.max_health(),
                    kind.movement_speed(),
                    definition.and_then(|d| d.underwater_movement),
                    definition.and_then(|d| d.lava_movement),
                )
            },
            living_metadata(width, height, None),
        );
        crate::mob_metadata::apply(kind.actor_type(), &mut base.metadata);
        let state = crate::entity_interact::state::MobState::for_kind(kind, &mut base);
        let mut mob = Self {
            base,
            kind,
            no_action_ticks: 0,
            attack_time: 0,
            last_damage: 0.0,
            last_hit_cancelled: false,
            natural: None,
            defer_initial_tick: false,
            fresh: true,
            persistence_required: false,
            motion: crate::mob_physics::MotionState::default(),
            net: crate::mob_network::NetState::default(),
            fire_tick: 0,
            fall_distance: 0.0,
            air: crate::mob_water::max_air(kind),
            effects: crate::effects::EffectManager::new(),
            in_love: 0,
            mate_ticks: 0,
            breed_cooldown: 0,
            baby: false,
            baby_age: 0,
            sheared: false,
            eat_grass_timer: 0,
            slime_size: 0,
            teleport_pending: false,
            teleport_delay: crate::mob_teleport::random_delay(),
            state,
            equipment: Default::default(),
            zombie_rider: false,
            spell: Default::default(),
            wither: Default::default(),
            warning_due: false,
            attack_sound_due: false,
            angry_sound_in: None,
        };
        if kind.is_slime() {
            // `minecraft:entity_spawned` : petite, moyenne ou grande, une chance sur trois chacune.
            let size = [1u8, 2, 4][rand::Rng::gen_range(&mut rand::thread_rng(), 0..3)];
            mob.apply_slime_size(size);
        } else if kind == MobKind::SulfurCube {
            // sulfur_cube.json de bedrock-samples 1.26.70.3, `minecraft:entity_spawned` : petit 5 fois sur 100,
            // moyen sinon.
            let small = rand::Rng::gen_bool(&mut rand::thread_rng(), 0.05);
            mob.apply_slime_size(if small { 1 } else { 2 });
        }
        // DOOR_BREAKER (drapeau 79, bit 15 de la clé 92) : tiré à l'apparition comme `minecraft:entity_spawned`,
        // relevé sur BDS 1.26.70.3 (`entites/invocation-frostbite`, `invocation-zombie_villager`).
        // shortcut: drapeau seul, le mob ne casse pas les portes et le tirage n'est pas gardé dans la sauvegarde ; à reprendre avec les portes dans la recherche de route.
        if let Some(chance) =
            crate::mob_definitions::get(kind.actor_type()).and_then(|d| d.door_breaker_chance)
        {
            if rand::Rng::gen_bool(&mut rand::thread_rng(), chance.clamp(0.0, 1.0)) {
                mob.base.set_flag_two(DOOR_BREAKER_FLAG, true);
            }
        }
        // BDS envoie l'AddActor sans BREATHING (les 91 types relevés sur BDS 1.26.70.3, golems, blaze et PNJ
        // compris) et lève le drapeau dans un SetActorData au premier tick, hors de l'eau, chez les mobs qui
        // respirent (`mob_water::breathe`).
        {
            use mc_rs_proto::packets::player::entity_flags;
            mob.base.set_entity_flag(entity_flags::BREATHING, false);
        }
        if kind == MobKind::Bat {
            use mc_rs_proto::packets::player::entity_flags;
            mob.base.set_entity_flag(entity_flags::NO_AI, false);
            mob.base.velocity[1] = -0.00001;
        } else if matches!(kind, MobKind::Allay | MobKind::Bee | MobKind::Parrot) {
            // AddActor de BDS 1.26.70.3 : CAN_FLY, HAS_COLLISION et HAS_GRAVITY ; chez l’abeille, la gravité tombe au premier tick
            // (`ai::bee`), chez le perroquet pendant ses vols (`ai::parrot`). L’allay n’a jamais de gravité.
            use mc_rs_proto::packets::player::entity_flags;
            mob.base.set_entity_flag(entity_flags::NO_AI, false);
        } else if kind == MobKind::Vex {
            // AddActor de BDS 1.26.70.3 : ni gravité, ni collision, ni BREATHING (`physics` sans collision).
            use mc_rs_proto::packets::player::entity_flags;
            mob.base.set_entity_flag(entity_flags::NO_AI, false);
            mob.base.set_entity_flag(entity_flags::HAS_GRAVITY, false);
            mob.base.set_entity_flag(entity_flags::HAS_COLLISION, false);
            mob.base.set_entity_flag(entity_flags::BREATHING, false);
        } else if kind == MobKind::EnderDragon {
            // BDS 1.26.70.3 AddActor (`dragon/vol`): FIRE_IMMUNE only, no gravity, collision, BREATHING or NO_AI.
            use mc_rs_proto::packets::player::entity_flags;
            mob.base.set_entity_flag(entity_flags::NO_AI, false);
            mob.base.set_entity_flag(entity_flags::HAS_GRAVITY, false);
            mob.base.set_entity_flag(entity_flags::HAS_COLLISION, false);
            mob.base.set_entity_flag(entity_flags::BREATHING, false);
        } else if kind.is_flying() {
            // Pas de gravité côté client (le mob plane).
            use mc_rs_proto::packets::player::entity_flags;
            mob.base.set_entity_flag(entity_flags::HAS_GRAVITY, false);
        }
        if kind == MobKind::Wither {
            crate::mob_wither::on_spawn(&mut mob);
        }
        mob.roll_properties(&[]);
        mob
    }

    /// ActorEvent 67 (`ENTITY_SPAWN`, PMMP `ActorEvent.php`) que BDS 1.26.66.1 envoie au joueur à l'origine
    /// d'une apparition, sur lui-même et avant l'AddActor : identifiant numérique du type dans les 16 bits du
    /// haut, l'origine dans ceux du bas (relevé : 0x200002 pour un zombie invoqué, 0x200001 pour un zombie
    /// sorti d'un œuf).
    pub fn entity_spawn_event(
        &self,
        player_runtime_id: u64,
        origin: SpawnOrigin,
    ) -> Option<Vec<u8>> {
        let numeric = crate::mob_definitions::numeric_id(self.kind.actor_type())?;
        Some(crate::combat_packets::encode_actor_event(
            player_runtime_id,
            ENTITY_SPAWN_EVENT,
            (numeric << 16) | origin as i32,
        ))
    }

    /// Vie maximale de la définition vanilla, tirée dans ses bornes (chevaux, ânes…) ; les slimes gardent
    /// celle de leur taille. Seule la vie change : vitesses, absorption et autres attributs restent.
    pub fn roll_health(&mut self) {
        // La vie du wither monte pendant sa charge (`mob_wither`).
        if self.kind.has_sizes() || self.kind == MobKind::Wither {
            return;
        }
        let Some((min, max)) = crate::entities_vanilla::health_range(self.kind.actor_type()) else {
            return;
        };
        let health = if max > min {
            (min + rand::random::<f32>() * (max - min)).round()
        } else {
            min
        };
        for attribute in &mut self.base.attributes {
            if attribute.name == "minecraft:health" {
                attribute.current = health;
                attribute.max = health;
            }
        }
    }

    /// Son « spawn » joué par BDS 1.26.66.1 juste après l'AddActor d'un mob invoqué ou sorti d'un œuf
    /// (`mobs_summon.json`, `egg.json`), à 0,85 fois sa hauteur.
    // shortcut: BDS place le son des quadrupèdes à la tête, jusqu'à 0,76 bloc devant le centre (vache), non reproduit ; à reprendre si un écart de son est relevé.
    /// Passager d'une monture : à son siège, pieds en `feet`, regard de la monture, sans chute.
    pub(crate) fn ride_at(&mut self, feet: [f32; 3], yaw: f32) {
        self.base.position = feet;
        self.base.velocity = [0.0; 3];
        self.base.yaw = yaw;
        self.base.on_ground = false;
        self.fall_distance = 0.0;
    }

    pub fn spawn_sound_packet(&self) -> Vec<u8> {
        if self.kind == MobKind::EnderDragon {
            // `dragon/vol` on BDS 1.26.70.3: 5.69 blocks in front of the dragon, 1 block above its feet.
            let yaw = self.base.yaw.to_radians();
            let p = self.base.position;
            let position = [p[0] + 5.69 * yaw.sin(), p[1] + 1.0, p[2] - 5.69 * yaw.cos()];
            return self.sound_packet_at(
                mc_rs_proto::packets::world::LevelSoundEvent::SPAWN,
                position,
            );
        }
        if self.kind == MobKind::Wither {
            let mut position = self.base.position;
            position[1] += crate::mob_wither::summon_sound_height();
            return self.sound_packet_at(
                mc_rs_proto::packets::world::LevelSoundEvent::SPAWN,
                position,
            );
        }
        self.sound_packet(mc_rs_proto::packets::world::LevelSoundEvent::SPAWN)
    }

    /// Son `sound` joué par le mob, à la hauteur des sons de son espèce.
    pub fn sound_packet(&self, sound: &'static str) -> Vec<u8> {
        self.sound_packet_at(sound, self.kind.sound_position(self.base.position))
    }

    fn sound_packet_at(&self, sound: &'static str, position: [f32; 3]) -> Vec<u8> {
        mc_rs_proto::packets::world::LevelSoundEvent::actor_sound(
            sound,
            position,
            self.kind.actor_type(),
            self.base.entity_unique_id,
            self.baby,
        )
        .encode()
    }

    /// Mob qui apparaît dans le monde (apparition naturelle, `/summon`) : propriétés d'entité et
    /// équipement de `minecraft:entity_spawned`, selon le biome et la difficulté.
    pub fn spawned_in_world(&mut self, biome_tags: &[String], difficulty: i32) {
        self.roll_properties(biome_tags);
        crate::mob_wither::apply_difficulty(self, difficulty);
        let mut rng = rand::thread_rng();
        if !self.baby {
            self.equipment =
                crate::mob_equipment::roll(self.kind.actor_type(), difficulty, &mut rng);
        }
        // frostbite.json de bedrock-samples 1.26.70.3, `minecraft:entity_spawned` : une fois sur quatre (adulte,
        // bébé ou chevaucheur), groupe `minecraft:ranged_equipment`, table `frostbite_ranged_equipment` tenue dans
        // l'autre main (`slot.weapon.offhand`).
        // shortcut: équipement seul, le frostbite ne passe pas en mode tir (`minecraft:switch_to_ranged`) ; à reprendre
        // avec le tir de boules de glace mesuré sur BDS.
        if self.kind == MobKind::Frostbite && rand::Rng::gen_bool(&mut rng, 0.25) {
            let ranged = crate::mob_equipment::roll_equipment_table(
                "minecraft:frostbite_ranged_equipment",
                difficulty,
                &mut rng,
            );
            self.equipment.offhand = ranged.mainhand.or(ranged.offhand);
        }
    }

    /// Paquets qui suivent l'AddActor chez un joueur qui découvre le mob : attributs pour un mob qui vient
    /// d'être créé (`fresh`), puis équipement.
    pub fn show_packets(&self) -> Vec<(u32, Vec<u8>)> {
        if !self.fresh {
            return self.equipment.show_packets(self.base.entity_runtime_id);
        }
        use mc_rs_proto::packets::player::{PlayerAttribute, UpdateAttributes};
        let attributes = self
            .base
            .attributes
            .iter()
            .map(|a| PlayerAttribute {
                name: a.name.clone(),
                min: a.min,
                max: a.max,
                current: a.current,
                default: a.current,
                modifiers: Vec::new(),
            })
            .collect();
        let mut out = vec![(
            mc_rs_proto::packets::packet_id::UPDATE_ATTRIBUTES,
            UpdateAttributes {
                runtime_entity_id: self.base.entity_runtime_id,
                attributes,
                tick: 0,
            }
            .encode(),
        )];
        out.extend(self.equipment.show_packets(self.base.entity_runtime_id));
        out
    }

    /// Propriétés d'entité de départ (`minecraft:entity_spawned`) pour un mob qui apparaît dans un
    /// biome portant `biome_tags` : variante de climat de la vache, cri tiré au hasard…
    pub fn roll_properties(&mut self, biome_tags: &[String]) {
        self.base.properties = crate::entity_properties::initial(
            self.kind.actor_type(),
            self.baby,
            biome_tags,
            &mut rand::thread_rng(),
        );
    }

    /// Taille d'un slime ou d'un cube de magma (groupe de sa définition), `None` pour les autres mobs.
    fn size_definition(&self) -> Option<&'static crate::mob_definitions::SizeDefinition> {
        if self.slime_size == 0 {
            return None;
        }
        crate::mob_definitions::get(self.kind.actor_type())?
            .sizes
            .as_ref()?
            .get(&self.slime_size.to_string())
    }

    /// Boîte de collision (largeur, hauteur) : celle de la taille pour un slime, de l'espèce sinon.
    pub fn box_size(&self) -> (f32, f32) {
        self.size_definition()
            .map_or_else(|| self.kind.size(), |s| (s.width, s.height))
    }

    /// Dégâts de mêlée de la taille (slime : 0, 2 et 4), `None` pour les autres mobs.
    pub fn size_attack(&self) -> Option<f32> {
        self.size_definition().map(|s| s.attack.unwrap_or(0.0))
    }

    /// Applique la taille d'un slime, comme BDS 1.26.66.1 (`special.json`) : VARIANT (clé 2) = taille,
    /// échelle 1, boîte (53, 54), vie et vitesse du groupe de la taille.
    pub(crate) fn apply_slime_size(&mut self, size: u8) {
        use mc_rs_proto::packets::player::{entity_flags, MetadataValue};
        self.slime_size = size;
        if self.kind == MobKind::SulfurCube {
            // Le petit cube de soufre est un petit (`minecraft:ageable`) : BABY chez BDS 1.26.70.3, échelle 1.
            self.baby = size == 1;
            self.base.set_entity_flag(entity_flags::BABY, size == 1);
        }
        self.base
            .set_metadata(2, 2, MetadataValue::Int(i32::from(size)));
        let Some(def) = self.size_definition() else {
            return;
        };
        self.base
            .set_metadata(53, 3, MetadataValue::Float(def.width));
        self.base
            .set_metadata(54, 3, MetadataValue::Float(def.height));
        for a in self.base.attributes.iter_mut() {
            match a.name.as_str() {
                "minecraft:health" => {
                    if let Some(hp) = def.health {
                        a.current = hp;
                        a.max = hp;
                    }
                }
                "minecraft:movement" => {
                    if let Some(speed) = def.movement {
                        a.current = speed;
                    }
                }
                _ => {}
            }
        }
    }

    /// Spawn d'un bébé (issu de la reproduction) : flag `BABY` + échelle réduite.
    pub fn spawn_baby(kind: MobKind, position: [f32; 3]) -> Self {
        use mc_rs_proto::packets::player::entity_flags;
        let mut mob = Self::spawn(kind, position);
        mob.baby = true;
        mob.base.set_entity_flag(entity_flags::BABY, true);
        mob.base.set_scale(0.5);
        if let Some(baby) =
            crate::mob_definitions::get(kind.actor_type()).and_then(|d| d.baby.as_ref())
        {
            if let (Some(width), Some(height)) = (baby.width, baby.height) {
                use mc_rs_proto::packets::player::MetadataValue;
                mob.base.set_metadata(53, 3, MetadataValue::Float(width));
                mob.base.set_metadata(54, 3, MetadataValue::Float(height));
            }
        }
        mob.roll_properties(&[]);
        mob
    }

    pub fn add_actor_packet(&self) -> Vec<u8> {
        self.base.add_actor_packet()
    }

    pub fn remove_packet(&self) -> Vec<u8> {
        self.base.remove_packet()
    }
}

pub struct DamageResult {
    pub update_attributes_packet: Option<Vec<u8>>,
    /// Le mob est mort : son RemoveActor part 20 ticks plus tard (`MobEntityManager::corpses`).
    pub died: bool,
    /// Mob encore en vie : ActorEvent HURT à envoyer avant ses PV.
    pub hurt_packet: Option<Vec<u8>>,
    /// À la mort, avant le RemoveActor : ActorEvent DEATH, équipement restant, PV à 0.
    pub death_packets: Vec<(u32, Vec<u8>)>,
    pub death_position: Option<[f32; 3]>,
    pub drops: Vec<ItemStack>,
}

/// Suite d'un effet de statut : paquets pour les joueurs qui voient le mob, coups à porter.
#[derive(Default)]
pub struct EffectOutcome {
    pub packets: Vec<(u32, Vec<u8>)>,
    pub damage: Vec<(f32, DamageCause)>,
}

pub struct TickResult {
    /// Attaques mob→joueur à appliquer par `main.rs` (= `syncedActions` Allay).
    pub attack_requests: Vec<AiEffect>,
    /// Mobs hostiles despawnés (trop loin des joueurs) → `main.rs` broadcast Remove.
    pub despawned: Vec<MobEntity>,
    /// Corps arrivés au bout de l'animation de mort : RemoveActor et XP.
    pub corpses_removed: Vec<Corpse>,
    /// LevelSoundEvent à diffuser dans une dimension (mèche du creeper).
    pub sounds: Vec<(i32, Vec<u8>)>,
    /// SetActorData à diffuser (changement de flag, ex ONFIRE) : (unique_id, bytes).
    pub metadata_updates: Vec<(i64, Vec<u8>)>,
    /// Dégâts environnementaux à appliquer (feu, chute) : (runtime_id, montant).
    pub damage_requests: Vec<(u64, f32, DamageCause)>,
    /// Changements de blocs (mouton qui mange l'herbe) : (position, runtime_id).
    pub block_changes: Vec<([i32; 3], u32)>,
    /// Paquets pour les joueurs qui voient le mob (effets de statut) : (unique_id, paquet, octets).
    pub viewer_packets: Vec<(i64, u32, Vec<u8>)>,
    /// Paquets pour toute une dimension (crocs d'évocateur) : (dimension, paquet, octets).
    pub dimension_packets: Vec<(i32, u32, Vec<u8>)>,
    /// Coups de croc aux joueurs.
    pub fang_hits: Vec<crate::mob_spells::FangHit>,
    /// Explosions des withers (fin de charge, moitié de vie) : (runtime id, centre).
    pub wither_explosions: Vec<(u64, [f32; 3])>,
    /// Blocs cassés par les withers après un coup.
    pub wither_block_breaks: Vec<crate::mob_wither::BlockBreak>,
}

/// Disparition des mobs du spawner naturel (règles Bedrock, distance de simulation 4) : au-delà de
/// 44 blocs du joueur le plus proche, tout de suite ; au-delà de 32 blocs, une chance sur 800 par tick
/// après 30 s sans action (voir `MobEntity::no_action_ticks`). Monde plat, 10 min de nuit, joueur immobile
/// (`flat_night.json`) : au-delà de 30 s passées à plus de 32 blocs, BDS 1.26.66.1 retire au hasard un
/// monstre par 74 s d'exposition (10 retraits), mc-rs un par 62 s (8 retraits). Les mobs invoqués ne
/// disparaissent pas : sur BDS, aucun des 32 zombies et creepers invoqués à 38 blocs en 6 min.
const DESPAWN_INSTANT_DIST_SQ: f64 = 44.0 * 44.0;
const DESPAWN_RANDOM_DIST_SQ: f64 = 32.0 * 32.0;
const DESPAWN_RANDOM_CHANCE: u32 = 800;
const DESPAWN_INACTIVITY_TICKS: u32 = 30 * 20;
/// Armure naturelle d'un mob, sans équipement. Relevée sur BDS 1.26.66.1 (`armor.json` : chaque mob
/// invoqué deux fois, frappé une fois à l'épée de fer ou au poing, santé lue au tick suivant) : 2 points
/// pour le zombie, le husk, le noyé, le zombie villageois et le piglin zombifié (7 deviennent 6,888),
/// 3 par taille pour le cube de magma (taille 1 : 3, taille 4 : 12), 0 pour les 66 autres espèces
/// frappées, slime compris.
// shortcut: wither et dragon de l'End non mesurés (invocation qui dévaste le monde de test), ils gardent 0 ; à relever avec une arène fermée.
fn natural_armor(kind: MobKind, slime_size: u8) -> u32 {
    match kind {
        MobKind::Zombie
        | MobKind::Husk
        | MobKind::Drowned
        | MobKind::ZombieVillager
        | MobKind::ZombifiedPiglin => 2,
        MobKind::MagmaCube => 3 * u32::from(slime_size),
        _ => 0,
    }
}

/// Durée du feu transmis par un coup de zombie en feu (voir `MobEntityManager::fire_spread_seconds`).
const ZOMBIE_FIRE_SECONDS: i32 = 2;

/// Délai d'invulnérabilité après un coup, en ticks de jeu (`EntityDamageEvent::getAttackCooldown` de
/// PMMP : 10).
const ATTACK_COOLDOWN_TICKS: u32 = 10;

/// Dégâts réellement subis par un mob, d'après `Living::attack` et `applyDamageModifiers` de PMMP :
/// pendant le délai d'invulnérabilité, un coup qui ne dépasse pas le précédent est annulé (`None`) et
/// un coup plus fort n'inflige que la différence ; hors délai, le coup porte en entier et relance le
/// délai.
fn cooldown_damage(attack_time: &mut u32, last_damage: &mut f32, damage: f32) -> Option<f32> {
    if *attack_time > 0 {
        if damage <= *last_damage {
            return None;
        }
        let dealt = damage - *last_damage;
        *last_damage = damage;
        return Some(dealt);
    }
    *attack_time = ATTACK_COOLDOWN_TICKS;
    *last_damage = damage;
    Some(damage)
}

/// Décision de disparition d'un mob naturel à `nearest_sq` (distance au carré) du joueur le plus proche,
/// après l'incrément du tick de `no_action_ticks` ; remet ce compteur à zéro si un joueur est proche.
fn should_despawn<R: rand::Rng>(no_action_ticks: &mut u32, nearest_sq: f64, rng: &mut R) -> bool {
    if nearest_sq > DESPAWN_INSTANT_DIST_SQ {
        return true;
    }
    if nearest_sq <= DESPAWN_RANDOM_DIST_SQ {
        *no_action_ticks = 0;
        return false;
    }
    // shortcut: BDS a aussi un système qui accélère ce compteur pour les monstres en pleine lumière
    // (`noActionTime += 2` de Java) ; seuil non relevé, à ajouter avec une mesure de monstres de surface
    // le jour.
    *no_action_ticks >= DESPAWN_INACTIVITY_TICKS && rng.gen_range(0..DESPAWN_RANDOM_CHANCE) == 0
}

/// `ActorEvent::ENTITY_SPAWN` (PMMP `ActorEvent.php`).
const ENTITY_SPAWN_EVENT: u32 = 67;

/// Origine d'une apparition, dans les 16 bits du bas de l'ActorEvent `ENTITY_SPAWN`.
#[derive(Debug, Clone, Copy)]
pub enum SpawnOrigin {
    SpawnEgg = 1,
    Summon = 2,
}

/// Vitesse de montée d'une araignée contre un mur, en blocs par tick de jeu (BDS 1.26.66.1).
const CLIMB_SPEED: f32 = 0.2;

/// Hauteur de chute (blocs) sans dégât ; au-delà : 1 dégât par bloc supplémentaire.
const FALL_DAMAGE_THRESHOLD: f32 = 3.0;
/// Reproduction : durée du mode amour (~30 s), cooldown après reproduction
/// (~5 min), croissance bébé → adulte (~20 min), en ticks de jeu. Distance d'appariement.
pub(crate) const LOVE_TICKS: u32 = 600;
const BREED_COOLDOWN: u32 = 6000;
pub(crate) const BABY_GROW_TICKS: u32 = 24000;
const BREED_RANGE_SQ: f64 = 9.0;
/// Délai entre le début de la recherche du partenaire et la naissance. BDS 1.26.66.1 (`breed.json`,
/// `breed2.json`) : le petit naît 2,95 à 3,00 s après le repas du second parent (vaches et moutons), si
/// les parents sont alors à moins de 3 blocs ; c'est le `loveTime` de 60 ticks de Java `BreedGoal`.
const BREED_DELAY_TICKS: u32 = 60;
/// Rayon où un animal en amour cherche son partenaire (Java `BreedGoal`, 8 blocs).
const MATE_SEARCH_RANGE_SQ: f32 = 64.0;

/// Partenaire en amour de même espèce le plus proche, dans [`MATE_SEARCH_RANGE_SQ`].
fn mate_for(
    lovers: &[(u64, MobKind, [f32; 3])],
    id: u64,
    kind: MobKind,
    pos: [f32; 3],
) -> Option<[f64; 3]> {
    lovers
        .iter()
        .filter(|(other, k, _)| *other != id && *k == kind)
        .map(|(_, _, p)| {
            let d = (p[0] - pos[0]).powi(2) + (p[2] - pos[2]).powi(2);
            (d, p)
        })
        .filter(|(d, _)| *d <= MATE_SEARCH_RANGE_SQ)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, p)| [p[0] as f64, p[1] as f64, p[2] as f64])
}
/// Durée de colère (`hurt_by_target`) après avoir été frappé : 20 s (400 ticks de jeu). Le mob
/// traque son agresseur pendant ce temps.
const AGGRO_TICKS: u32 = 400;

pub struct MobEntityManager {
    entities: HashMap<u64, MobEntity>,
    /// Naissances annoncées : (bébé, parent A, parent B), lues par `entity_interact` pour les
    /// effets (son « born », XP du joueur qui a nourri). Une naissance y passe au tick suivant
    /// celui où elle a lieu, après l'AddActor du petit, comme BDS (AddActor puis son).
    pub births: Vec<(u64, u64, u64)>,
    pending_births: Vec<(u64, u64, u64)>,
    /// Règle `doMobLoot` : butin des mobs tués.
    pub mob_loot: bool,
    /// Règle `doEntityDrops` : objet et contenu d'un véhicule détruit.
    pub entity_drops: bool,
    /// Règle `mobGriefing` : le mouton mange l'herbe, le creeper casse les blocs.
    pub mob_griefing: bool,
    /// End spike crystals still standing, counted by the dragon fight (`ai::dragon`).
    pub end_crystals: u32,
    pub(crate) effect_reactions: Vec<crate::effect_reactions::Reaction>,
    /// Composant IA par mob (runtime id) — stocké en parallèle pour garder
    /// `MobEntity` `Clone` (les behaviors sont des trait objects non-clonables).
    ai: HashMap<u64, AiComponent>,
    /// Mobs morts dont le corps reste affiché le temps de l'animation de mort.
    corpses: Vec<Corpse>,
    /// SetActorData d'un wither passé sous la moitié de sa vie, envoyés au tick suivant.
    wither_packets: Vec<(i64, u32, Vec<u8>)>,
    /// Crocs d'évocateur (`mob_spells.rs`).
    pub(crate) fangs: Vec<crate::mob_spells::Fang>,
    /// Ruches suivies, par dimension, avec leur orientation : une ruche qui disparaît libère ses abeilles en colère
    /// (`mob_beehive::watch`).
    pub(crate) hives: HashMap<(i32, [i32; 3]), i32>,
    /// Villages de chaque dimension : bornes et points d'intérêt (`entity_interact::villager_life`).
    pub(crate) villages: HashMap<i32, crate::entity_interact::villager_life::Villages>,
    /// Difficulté du monde, pour le retrait des monstres et l'équipement des mobs invoqués par un sort.
    pub difficulty: i32,
}

/// Valeur de la mèche (clé 55) au tick où BDS joue le son « fuse » : 27, deux ticks après l'amorçage.
const FUSE_SOUND_AT: u32 = 27;
/// Clé de métadonnée de la mèche (PMMP `EntityMetadataProperties::FUSE_LENGTH`, int).
const FUSE_LENGTH_KEY: u32 = 55;

/// Recopie la mèche de l'IA dans les métadonnées et renvoie le SetActorData à envoyer. Relevé sur BDS
/// 1.26.66.1 : au tick de l'amorçage, un paquet porte les drapeaux (IGNITED) et la clé 55 ; ensuite,
/// la clé 55 seule, à chaque tick.
fn sync_fuse(base: &mut crate::entity::EntityBase, fuse: Option<u32>) -> Option<Vec<u8>> {
    use mc_rs_proto::packets::player::{entity_flags, MetadataValue};
    let flag_changed = base.set_entity_flag(entity_flags::IGNITED, fuse.is_some());
    let fuse_changed = match fuse {
        Some(left) => base.set_metadata(FUSE_LENGTH_KEY, 2, MetadataValue::Int(left as i32)),
        // shortcut: désamorçage non relevé sur BDS (drapeau retiré, clé 55 remise à -1 comme dans l'AddActor) ; à relever avec un creeper que le joueur fuit.
        None if flag_changed => base.set_metadata(FUSE_LENGTH_KEY, 2, MetadataValue::Int(-1)),
        None => false,
    };
    match (flag_changed, fuse_changed) {
        (false, false) => None,
        (true, _) => Some(base.metadata_delta_packet(&[0, FUSE_LENGTH_KEY])),
        (false, true) => Some(base.metadata_delta_packet(&[FUSE_LENGTH_KEY])),
    }
}

/// Clé de métadonnée de la cible du mob (PMMP `EntityMetadataProperties::TARGET_EID`), identifiant unique de
/// la cible ou 0.
const TARGET_KEY: u32 = 6;

/// Sièges des perroquets sur les épaules du joueur (`minecraft:rideable` de `player.json`).
const SHOULDER_SEATS: [[f32; 3]; 2] = [[0.4, -0.2, -0.1], [-0.4, -0.2, -0.1]];

/// SetActorLink entre le joueur `player` (identifiant d'exécution) et le perroquet `parrot` sur son épaule.
fn shoulder_link(player: u64, parrot: i64, kind: u8) -> Vec<u8> {
    let link = mc_rs_proto::packets::entity::EntityLink {
        ridden_unique_id: crate::player_registry::unique_id_of(player),
        rider_unique_id: parrot,
        link_type: kind,
        immediate: false,
        rider_initiated: true,
        vehicle_angular_velocity: 0.0,
    };
    mc_rs_proto::packets::entity::SetActorLink { link }.encode()
}

/// `LevelEvent` des particules de croissance (gophertunnel `LevelEventParticleCropGrowth`), envoyé par BDS quand une
/// abeille fait pousser une culture.
const CROP_GROWTH_EVENT: i32 = 2005;

/// Recopie la cible de l'araignée dans ses métadonnées. Relevé sur BDS 1.26.66.1 (`spider_web.json`) : la clé 6
/// prend l'identifiant unique du joueur au tick de la prise de cible, le drapeau ANGRY se lève au tick suivant.
/// Pour un joueur de mc-rs, l'identifiant unique est son runtime id.
fn sync_target(base: &mut crate::entity::EntityBase, target: Option<u64>) -> Option<Vec<u8>> {
    use mc_rs_proto::packets::player::{entity_flags, MetadataValue};
    let wanted = MetadataValue::Long(target.map_or(0, crate::player_registry::unique_id_of));
    let held = base
        .metadata
        .iter()
        .any(|(k, _, v)| *k == TARGET_KEY && *v == wanted);
    if !held {
        base.set_metadata(TARGET_KEY, 7, wanted);
        return Some(base.metadata_delta_packet(&[TARGET_KEY]));
    }
    // shortcut: drapeau ANGRY baissé dès que la cible est perdue (BDS le garde au moins 30 s pendant le combat, sa fin n'est pas relevée), à reprendre avec un joueur qui fuit l'araignée.
    base.set_entity_flag(entity_flags::ANGRY, target.is_some())
        .then(|| base.metadata_delta_packet(&[0]))
}

/// Valeur de la clé 6 (cible) du mob, 0 sans cible.
fn target_key(base: &crate::entity::EntityBase) -> i64 {
    base.metadata
        .iter()
        .find_map(|(k, _, v)| match (k, v) {
            (&TARGET_KEY, mc_rs_proto::packets::player::MetadataValue::Long(id)) => Some(*id),
            _ => None,
        })
        .unwrap_or(0)
}

/// Target the client sees in key 6, `None` for a mob that does not send it. Measured on BDS 1.26.66.1: hostile
/// mobs (zombie, creeper, skeleton, slime, pillager, witch, evoker, vex…) send it when they pick a target; a
/// hit animal does not; the iron golem sends it for the spider it attacks. A neutral mob
/// of mc-rs only attacks its attacker, sent here. The nearest-player sensor also serves
/// animals (looking), hence the split by profile.
fn shown_target(kind: MobKind, memory: &crate::ai::memory::Memory) -> Option<Option<u64>> {
    // The bee sends its target itself, in the SetActorData of the sting (`ai::bee`). Fish do not show
    // the nearby player as a target (BDS 1.26.70.3, suite `objets`, `seau-*`: neither key 6 nor `mob.warning`).
    if matches!(
        kind,
        MobKind::Bat
            | MobKind::Bee
            | MobKind::Parrot
            | MobKind::Cod
            | MobKind::Salmon
            | MobKind::Pufferfish
            | MobKind::TropicalFish
    ) {
        return None;
    }
    match kind.ai_profile() {
        AiProfile::Passive | AiProfile::Inert => None,
        // The dragon shows the player it strafes or is about to charge (`ai::dragon`).
        AiProfile::Neutral | AiProfile::Dragon => Some(memory.aggro_target),
        _ => Some(memory.target()),
    }
}

/// Recopie la cible dans la clé 6 seule : SetActorData au changement.
fn sync_target_key(base: &mut crate::entity::EntityBase, target: Option<u64>) -> Option<Vec<u8>> {
    use mc_rs_proto::packets::player::MetadataValue;
    let wanted = MetadataValue::Long(target.map_or(0, crate::player_registry::unique_id_of));
    base.set_metadata(TARGET_KEY, 7, wanted)
        .then(|| base.metadata_delta_packet(&[TARGET_KEY]))
}

/// Ticks de jeu entre la mort d'un mob et son RemoveActor. Relevé sur BDS 1.26.66.1 : 1,06 s pour un
/// zombie tué à l'épée (survie-combat), 1,07 s pour un squelette tué par `/kill` (mobs_summon.json).
/// Les objets tombent à la mort, l'XP au retrait du corps.
const CORPSE_TICKS: u32 = 20;

/// Corps d'un mob mort, retiré au bout de [`CORPSE_TICKS`].
pub struct Corpse {
    pub unique: i64,
    pub dimension: i32,
    /// RemoveActor à envoyer.
    pub remove: Vec<u8>,
    pub dismount: Option<mc_rs_proto::packets::entity::EntityLink>,
    ticks: u32,
    /// Orbe d'XP à faire apparaître au retrait : position et quantité.
    pub xp: Option<([f32; 3], u32)>,
    /// Slime qui se divise au retrait du corps : espèce, position de la mort, taille des enfants.
    split: Option<(MobKind, [f32; 3], u8)>,
    /// Mob qui apparaît à la place du corps (villageois relevé en zombie-villageois, zombie-villageois guéri).
    pub replacement: Option<Box<crate::zombification::Replacement>>,
    /// Animation de mort du wither, explosion et butin de la fin.
    pub wither: Option<Box<crate::mob_wither::Dying>>,
}

impl Default for MobEntityManager {
    fn default() -> Self {
        Self::new()
    }
}

impl MobEntityManager {
    pub fn new() -> Self {
        Self {
            entities: HashMap::new(),
            births: Vec::new(),
            pending_births: Vec::new(),
            mob_loot: true,
            entity_drops: true,
            mob_griefing: true,
            end_crystals: 0,
            effect_reactions: Vec::new(),
            ai: HashMap::new(),
            corpses: Vec::new(),
            wither_packets: Vec::new(),
            fangs: Vec::new(),
            hives: HashMap::new(),
            villages: HashMap::new(),
            difficulty: 2,
        }
    }

    /// XP que lâchera le corps du mob `unique` à son retrait ; celle déjà fixée à la mort (wither) reste.
    pub fn set_corpse_xp(&mut self, unique: i64, position: [f32; 3], xp: u32) {
        if let Some(corpse) = self.corpses.iter_mut().find(|c| c.unique == unique) {
            corpse.xp.get_or_insert((position, xp));
        }
    }

    /// Withers en train de mourir : (identifiant unique, dimension), pour leur barre de boss.
    pub fn dying_withers(&self) -> impl Iterator<Item = (i64, i32)> + '_ {
        self.corpses
            .iter()
            .filter(|c| c.wither.is_some())
            .map(|c| (c.unique, c.dimension))
    }

    /// Nombre de mobs, toutes dimensions.
    pub fn count(&self) -> usize {
        self.entities.len()
    }

    /// Abeille sortie de la ruche `hive` (`mob_beehive`) : elle garde la ruche pour maison.
    /// Sans ruche (`hive` à `None`), l'abeille sort d'une ruche cassée, en alerte (`exited_disturbed_hive`).
    pub(crate) fn release_bee(&mut self, mut bee: MobEntity, hive: Option<[i32; 3]>) {
        let id = bee.base.entity_runtime_id;
        bee.state.hive = hive;
        self.insert_with_ai(bee);
        if let Some(ai) = self.ai.get_mut(&id) {
            ai.memory.left_hive = true;
            if hive.is_none() {
                ai.memory.hive_alarm = crate::ai::bee::ALARM_TICKS;
            }
        }
    }

    /// Les abeilles qui logeaient dans la ruche `hive` perdent leur maison ; avec `alarm` (`block_sensor`, ruche
    /// cassée), celles à moins de 16 blocs qui n'ont pas piqué sont en alerte.
    pub(crate) fn alarm_bees(&mut self, dimension: i32, hive: [i32; 3], alarm: bool) {
        use crate::ai::bee::{ALARM_TICKS, HIVE_SENSOR_RANGE};
        let center = hive.map(|axis| axis as f32 + 0.5);
        for (id, entity) in &mut self.entities {
            if entity.kind != MobKind::Bee || entity.base.dimension != dimension {
                continue;
            }
            if entity.state.hive == Some(hive) {
                entity.state.hive = None;
            }
            let near = (0..3)
                .map(|axis| (entity.base.position[axis] - center[axis]).powi(2))
                .sum::<f32>()
                <= HIVE_SENSOR_RANGE * HIVE_SENSOR_RANGE;
            let Some(ai) = self.ai.get_mut(id) else {
                continue;
            };
            if ai.memory.home == Some(hive) {
                ai.memory.home = None;
            }
            if alarm
                && near
                && !crate::ai::bee::is_pacified(&entity.base)
                && ai.memory.aggro_target.is_none()
            {
                ai.memory.hive_alarm = ALARM_TICKS;
            }
        }
    }

    /// `find_mount` du perroquet : il monte sur l'épaule libre du joueur `player` (deux sièges, `rideable` de
    /// `player.json`). Relevé `ptame` : SetActorData de la clé 56 (siège) puis SetActorLink de type 1, demandé
    /// par le passager.
    fn mount_shoulder(&mut self, parrot: u64, player: u64, packets: &mut Vec<(i32, u32, Vec<u8>)>) {
        use crate::entity_interact::state::{keys, types};
        use mc_rs_proto::packets::entity::link_type;
        use mc_rs_proto::packets::player::MetadataValue;
        let taken = self
            .ai
            .values()
            .filter(|ai| ai.memory.shoulder == Some(player))
            .count();
        let (Some(seat), Some(entity)) =
            (SHOULDER_SEATS.get(taken), self.entities.get_mut(&parrot))
        else {
            return;
        };
        entity
            .base
            .set_metadata(keys::SEAT_OFFSET, types::VEC3, MetadataValue::Vec3(*seat));
        let dimension = entity.base.dimension;
        let unique = entity.base.entity_unique_id;
        packets.push((
            dimension,
            mc_rs_proto::packets::packet_id::SET_ACTOR_DATA,
            entity.base.metadata_delta_packet(&[keys::SEAT_OFFSET]),
        ));
        let kind = if taken == 0 {
            link_type::RIDER
        } else {
            link_type::PASSENGER
        };
        packets.push((
            dimension,
            mc_rs_proto::packets::packet_id::SET_ACTOR_LINK,
            shoulder_link(player, unique, kind),
        ));
        entity.state.shoulder_owner = Some(crate::player_registry::unique_id_of(player));
        if let Some(ai) = self.ai.get_mut(&parrot) {
            ai.memory.shoulder = Some(player);
        }
    }

    /// Chute de plus de 2 blocs du joueur `player` : les perroquets de ses épaules en descendent au tick suivant
    /// (SetActorLink de retrait, comme BDS).
    pub fn drop_shoulders(&mut self, player: u64) {
        for (id, ai) in &mut self.ai {
            if ai.memory.shoulder == Some(player) {
                ai.memory.shoulder = None;
                if let Some(parrot) = self.entities.get_mut(id) {
                    parrot.state.shoulder_owner = None;
                }
                ai.memory
                    .flight
                    .push(crate::ai::bee::FlightRequest::Dismount { player });
            }
        }
    }

    /// Ruches des abeilles de la dimension, pour `mob_beehive::watch`.
    pub(crate) fn bee_homes(&self, dimension: i32) -> Vec<[i32; 3]> {
        self.entities
            .values()
            .filter(|entity| entity.kind == MobKind::Bee && entity.base.dimension == dimension)
            .filter_map(|entity| entity.state.hive)
            .collect()
    }

    /// Demandes des abeilles qui touchent d'autres mobs ou le monde : entrée dans la ruche (l'abeille est retirée
    /// comme un mob qui disparaît, sauf si la ruche est pleine), colère portée aux abeilles à moins de 20 blocs
    /// qui n'ont pas encore piqué (`broadcast_filters` : famille `pacified` exclue). Relevé : les trois abeilles
    /// prennent le joueur pour cible dans le même tick que celle qui est frappée, ou le suivant.
    fn apply_bee_requests(
        &mut self,
        cache: &mut ChunkCache,
        requests: Vec<(u64, crate::ai::bee::FlightRequest)>,
        to_despawn: &mut Vec<u64>,
        block_changes: &mut Vec<([i32; 3], u32)>,
        packets: &mut Vec<(i32, u32, Vec<u8>)>,
    ) {
        use crate::ai::bee::{FlightRequest, ANGER_RANGE, ANGER_TICKS};
        for (id, request) in requests {
            let Some(bee) = self.entities.get(&id) else {
                continue;
            };
            match request {
                FlightRequest::EnterHive { hive, nectar } => {
                    if crate::mob_beehive::enter(cache, hive, bee.save_nbt(1), nectar) {
                        to_despawn.push(id);
                    }
                }
                FlightRequest::BroadcastAnger { target } => {
                    let (center, dimension) = (bee.base.position, bee.base.dimension);
                    for (other, entity) in &self.entities {
                        let near = (0..3)
                            .map(|axis| (entity.base.position[axis] - center[axis]).powi(2))
                            .sum::<f32>()
                            <= ANGER_RANGE * ANGER_RANGE;
                        let pacified = crate::ai::bee::is_pacified(&entity.base);
                        if *other == id
                            || entity.kind != MobKind::Bee
                            || entity.base.dimension != dimension
                            || !near
                            || pacified
                        {
                            continue;
                        }
                        if let Some(ai) = self.ai.get_mut(other) {
                            if ai.memory.aggro_target.is_none() {
                                ai.memory.set_aggro(target, ANGER_TICKS);
                            }
                        }
                    }
                }
                FlightRequest::DragonBreak { blocks, at } => {
                    // `dragon/vol`: the portal torches broken by the perched dragon, without drops, with one particle
                    // (`LevelEvent` 2009, data 65) at a random point of the body part touching them.
                    let event = mc_rs_proto::packets::world::LevelEvent {
                        event_id: crate::ai::dragon::DESTROY_EVENT,
                        position: at,
                        event_data: crate::ai::dragon::DESTROY_EVENT_DATA,
                    };
                    packets.push((
                        cache.dimension(),
                        mc_rs_proto::packets::packet_id::LEVEL_EVENT,
                        event.encode(),
                    ));
                    for [x, y, z] in blocks {
                        let air = BLOCKS.air;
                        cache.set_block(x, y, z, air);
                        block_changes.push(([x, y, z], air));
                    }
                }
                FlightRequest::GrowCrop { block } => {
                    let [x, y, z] = block;
                    let Some(grown) = cache
                        .peek_block(x, y, z)
                        .and_then(crate::ai::bee::grown_crop)
                    else {
                        continue;
                    };
                    // Relevé `crops-bds` : les particules de croissance, puis le nouveau stade.
                    let event = mc_rs_proto::packets::world::LevelEvent {
                        event_id: CROP_GROWTH_EVENT,
                        position: block.map(|axis| axis as f32),
                        event_data: 0,
                    };
                    packets.push((
                        cache.dimension(),
                        mc_rs_proto::packets::packet_id::LEVEL_EVENT,
                        event.encode(),
                    ));
                    cache.set_block(x, y, z, grown);
                    block_changes.push((block, grown));
                }
                FlightRequest::Mount { player } => self.mount_shoulder(id, player, packets),
                FlightRequest::Dismount { player } => {
                    let unique = bee.base.entity_unique_id;
                    if let Some(parrot) = self.entities.get_mut(&id) {
                        parrot.state.shoulder_owner = None;
                    }
                    let Some(bee) = self.entities.get(&id) else {
                        continue;
                    };
                    let link = shoulder_link(
                        player,
                        unique,
                        mc_rs_proto::packets::entity::link_type::REMOVE,
                    );
                    packets.push((
                        bee.base.dimension,
                        mc_rs_proto::packets::packet_id::SET_ACTOR_LINK,
                        link,
                    ));
                }
                _ => {}
            }
        }
    }

    /// Insère un mob déjà construit + son composant IA.
    fn insert_with_ai(&mut self, entity: MobEntity) {
        let id = entity.base.entity_runtime_id;
        let kind = entity.kind;
        let mut ai = AiComponent::new(
            crate::ai::species::build_behavior_group(kind),
            kind.movement_speed(),
        );
        ai.memory.home = entity.state.hive;
        self.entities.insert(id, entity);
        self.ai.insert(id, ai);
    }

    pub fn spawn(&mut self, kind: MobKind, position: [f32; 3]) -> MobEntity {
        let entity = MobEntity::spawn(kind, position);
        self.insert_with_ai(entity.clone());
        entity
    }

    /// Spawn d'un bébé (flag BABY + échelle réduite). Utilisé par le spawner
    /// naturel (~5 % des animaux) et la reproduction.
    pub fn spawn_baby(&mut self, kind: MobKind, position: [f32; 3]) -> MobEntity {
        let entity = MobEntity::spawn_baby(kind, position);
        self.insert_with_ai(entity.clone());
        entity
    }

    /// Taille donnée par un événement d'apparition du slime ou du cube de magma (`spawn_small`, `spawn_medium`,
    /// `spawn_large` de `slime.json` et `magma_cube.json`), par exemple dans `/summon`.
    pub fn slime_size_for_event(event: Option<&str>) -> Option<u8> {
        match event?.trim_start_matches("minecraft:") {
            "spawn_small" => Some(1),
            "spawn_medium" => Some(2),
            "spawn_large" => Some(4),
            _ => None,
        }
    }

    /// Spawn d'un slime/magma cube de taille donnée (1/2/4).
    pub fn spawn_slime(&mut self, kind: MobKind, position: [f32; 3], size: u8) -> MobEntity {
        let mut entity = MobEntity::spawn(kind, position);
        entity.apply_slime_size(size);
        self.insert_with_ai(entity.clone());
        entity
    }

    /// Division d'un slime mort, relevée sur BDS 1.26.66.1 (`special.json`) : au retrait du corps, 2 à
    /// 4 enfants de la taille moitié, tous au centre du bloc où il est mort (y compris en hauteur). Le cube de
    /// soufre moyen en laisse deux petits (BDS 1.26.70.3, `entites/invocation-sulfur_cube` et `oeuf-sulfur_cube`).
    fn split_slime(&mut self, kind: MobKind, death: [f32; 3], size: u8, dimension: i32) {
        let position = death.map(|v| v.floor() + 0.5);
        let count = if kind == MobKind::SulfurCube {
            2
        } else {
            rand::Rng::gen_range(&mut rand::thread_rng(), 2..=4)
        };
        for _ in 0..count {
            let child = self.spawn_slime(kind, position, size);
            self.set_dimension(child.base.entity_runtime_id, dimension);
        }
    }

    pub fn remove(&mut self, entity_runtime_id: u64) -> Option<MobEntity> {
        self.ai.remove(&entity_runtime_id);
        self.entities.remove(&entity_runtime_id)
    }

    /// Fixe la dimension d'un mob stocké (appelé juste après le spawn pour que
    /// l'entité appartienne à la dimension où elle apparaît).
    pub fn set_dimension(&mut self, entity_runtime_id: u64, dimension: i32) {
        if let Some(e) = self.entities.get_mut(&entity_runtime_id) {
            e.base.dimension = dimension;
        }
    }

    /// Marque un mob comme né du spawner naturel (plafonds, disparition loin des joueurs).
    pub fn mark_natural(&mut self, entity_runtime_id: u64, place: crate::mob_spawner::SpawnPlace) {
        if let Some(e) = self.entities.get_mut(&entity_runtime_id) {
            e.natural = Some(place);
            e.fresh = false;
            e.defer_initial_tick = matches!(
                e.kind,
                MobKind::Phantom | MobKind::Bat | MobKind::ZombieHorse
            );
        }
    }

    /// Retire un joueur parti, mort ou passé dans une autre dimension de la mémoire de tous les mobs.
    pub fn forget_player(&mut self, player: u64) {
        for ai in self.ai.values_mut() {
            ai.memory.forget_player(player);
        }
    }

    pub fn all(&self) -> impl Iterator<Item = &MobEntity> {
        self.entities.values()
    }

    pub fn all_mut(&mut self) -> impl Iterator<Item = &mut MobEntity> {
        self.entities.values_mut()
    }

    pub fn get(&self, runtime_id: u64) -> Option<&MobEntity> {
        self.entities.get(&runtime_id)
    }

    /// Saut demandé de l'extérieur de l'IA (fête des pillards après un raid perdu), joué au prochain tick de marche.
    pub fn request_jump(&mut self, runtime_id: u64) {
        if let Some(ai) = self.ai.get_mut(&runtime_id) {
            ai.memory.leap = true;
        }
    }

    /// Marche de l'emploi du temps d'un villageois (`entity_interact::villager_life`).
    pub fn set_routine(&mut self, runtime_id: u64, routine: Option<crate::ai::memory::Routine>) {
        if let Some(ai) = self.ai.get_mut(&runtime_id) {
            ai.memory.routine = routine;
        }
    }

    pub fn get_mut(&mut self, runtime_id: u64) -> Option<&mut MobEntity> {
        self.entities.get_mut(&runtime_id)
    }

    /// Mob par identifiant unique (liens de monture, laisse).
    pub fn find_by_unique(&self, unique_id: i64) -> Option<&MobEntity> {
        self.entities
            .values()
            .find(|e| e.base.entity_unique_id == unique_id)
    }

    /// Insère un mob déjà préparé (bateau posé, villageois converti…) avec son IA.
    pub fn insert(&mut self, entity: MobEntity) {
        self.insert_with_ai(entity);
    }

    /// Remplace le corps du mob `runtime_id`, mort à ce tick, par `replacement` au bout de `ticks` ticks.
    /// Faux s'il n'y a pas de corps.
    pub fn replace_corpse(
        &mut self,
        runtime_id: u64,
        replacement: crate::zombification::Replacement,
        ticks: u32,
    ) -> bool {
        let Some(corpse) = self
            .corpses
            .iter_mut()
            .find(|c| c.unique == runtime_id as i64)
        else {
            return false;
        };
        corpse.ticks = ticks;
        corpse.replacement = Some(Box::new(replacement));
        true
    }

    /// Guérisons des zombies-villageois de la dimension (`zombification`) : son « remedy », décompte, puis
    /// villageois rendu par le chemin des corps (RemoveActor, puis AddActor et son « unfect »).
    fn tick_cures(&mut self, chunk_cache: &mut ChunkCache, sounds: &mut Vec<(i32, Vec<u8>)>) {
        use crate::zombification::{self, CureTick};
        let dimension = chunk_cache.dimension();
        let ids: Vec<u64> = self
            .entities
            .iter()
            .filter(|(_, e)| e.base.dimension == dimension && e.state.cure.is_some())
            .map(|(&id, _)| id)
            .collect();
        for id in ids {
            let Some(mob) = self.entities.get_mut(&id) else {
                continue;
            };
            match zombification::tick_cure(mob, chunk_cache) {
                CureTick::Wait => {}
                CureTick::Remedy(bytes) => sounds.push((dimension, bytes)),
                CureTick::Done => {
                    self.ai.remove(&id);
                    let Some(zombie) = self.entities.remove(&id) else {
                        continue;
                    };
                    let replacement = zombification::Replacement {
                        mob: zombification::cured_villager(&zombie),
                        sound: Some(zombification::unfect_sound(&zombie)),
                    };
                    self.corpses.push(Corpse {
                        unique: id as i64,
                        dimension,
                        remove: zombie.remove_packet(),
                        dismount: None,
                        ticks: 1,
                        xp: None,
                        split: None,
                        replacement: Some(Box::new(replacement)),
                        wither: None,
                    });
                }
            }
        }
    }

    /// Soigne un mob (golem de fer réparé, effets) ; renvoie l'UpdateAttributes à diffuser.
    pub fn heal(&mut self, runtime_id: u64, amount: f32) -> Option<Vec<u8>> {
        self.shift_health(runtime_id, amount)
    }

    /// Ajoute `delta` à la vie, bornée entre 0 et le maximum ; renvoie l'UpdateAttributes si elle change.
    fn shift_health(&mut self, runtime_id: u64, delta: f32) -> Option<Vec<u8>> {
        let e = self.entities.get_mut(&runtime_id)?;
        let max = e.kind.max_health();
        let attr = e
            .base
            .attributes
            .iter_mut()
            .find(|a| a.name == "minecraft:health")?;
        let next = (attr.current + delta).clamp(0.0, max);
        if next == attr.current {
            return None;
        }
        attr.current = next;
        self.health_packet(runtime_id)
    }

    /// UpdateAttributes de la vie d'un mob.
    fn health_packet(&self, runtime_id: u64) -> Option<Vec<u8>> {
        let e = self.entities.get(&runtime_id)?;
        let max = e.kind.max_health();
        Some(
            UpdateAttributes {
                runtime_entity_id: runtime_id,
                attributes: vec![PlayerAttribute {
                    name: "minecraft:health".to_string(),
                    min: 0.0,
                    max,
                    current: e.health(),
                    default: max,
                    modifiers: Vec::new(),
                }],
                tick: 0,
            }
            .encode(),
        )
    }

    /// `/effect` on a mob (`mob_effects::add_scaled`, instant effect at `potency`). `None` if the mob does not exist
    /// or refuses the effect.
    pub fn add_effect(
        &mut self,
        runtime_id: u64,
        effect: crate::effects::EffectInstance,
        potency: f32,
    ) -> Option<EffectOutcome> {
        let steps =
            crate::mob_effects::add_scaled(self.entities.get_mut(&runtime_id)?, effect, potency)?;
        Some(self.resolve_effect_steps(runtime_id, steps))
    }

    /// Retire un effet d'un mob ; `None` s'il ne l'avait pas.
    pub fn remove_effect(
        &mut self,
        runtime_id: u64,
        kind: crate::effects::EffectKind,
    ) -> Option<EffectOutcome> {
        let steps = crate::mob_effects::remove(self.entities.get_mut(&runtime_id)?, kind)?;
        Some(self.resolve_effect_steps(runtime_id, steps))
    }

    /// Effets actifs d'un mob.
    pub fn effects_of(&self, runtime_id: u64) -> Vec<crate::effects::EffectInstance> {
        self.entities
            .get(&runtime_id)
            .map(|e| e.effects.all().to_vec())
            .unwrap_or_default()
    }

    /// Applique soins et pertes de vie silencieuses ; les coups restent à porter par l'appelant
    /// (`apply_attack`, pour l'ActorEvent, la mort et le butin).
    fn resolve_effect_steps(
        &mut self,
        runtime_id: u64,
        steps: Vec<crate::mob_effects::Step>,
    ) -> EffectOutcome {
        use crate::mob_effects::Step;
        let mut out = EffectOutcome::default();
        for step in steps {
            match step {
                Step::Packet(id, bytes) => out.packets.push((id, bytes)),
                Step::Damage(amount, cause) => out.damage.push((amount, cause)),
                // BDS renvoie la vie même quand le soin ne change rien (zombie plein frappé de Dégâts
                // instantanés).
                Step::Heal(amount) => {
                    if let Some(p) = self
                        .heal(runtime_id, amount)
                        .or_else(|| self.health_packet(runtime_id))
                    {
                        out.packets
                            .push((mc_rs_proto::packets::packet_id::UPDATE_ATTRIBUTES, p));
                    }
                }
                Step::Harm(amount) => {
                    let health = self.get(runtime_id).map_or(0.0, |e| e.health());
                    if health <= amount {
                        out.damage.push((amount, DamageCause::Magic));
                    } else if let Some(p) = self.shift_health(runtime_id, -amount) {
                        out.packets
                            .push((mc_rs_proto::packets::packet_id::UPDATE_ATTRIBUTES, p));
                    }
                }
            }
        }
        out
    }

    /// Fin du délai d'invulnérabilité, pour les tests qui enchaînent les coups.
    #[cfg(test)]
    pub fn end_attack_cooldown(&mut self, runtime_id: u64) {
        if let Some(e) = self.entities.get_mut(&runtime_id) {
            e.attack_time = 0;
        }
    }

    /// Secondes de feu qu'un coup de mêlée de `attacker` transmet au joueur touché
    /// (`can_spread_on_fire` de `melee_box_attack` : zombie, husk, noyé, zombie villageois). Relevé sur
    /// BDS 1.26.66.1 avec un zombie qui brûle au soleil, trois zombies par difficulté : en facile, aucun
    /// coup n'allume le joueur ; en normal et en difficile, chaque coup porté par un zombie en feu
    /// l'allume pour 2 s (le flag retombe 1,95 s après le dernier coup), dès le premier coup. Un zombie
    /// qui ne brûle pas (casque) n'allume rien.
    pub fn fire_spread_seconds(&self, attacker: u64, difficulty: i32) -> Option<i32> {
        use mc_rs_proto::packets::player::entity_flags;
        let mob = self.entities.get(&attacker)?;
        if difficulty < 2 || !mob.base.has_entity_flag(entity_flags::ONFIRE) {
            return None;
        }
        let spreads = crate::mob_definitions::get(mob.kind.actor_type())
            .and_then(|d| d.behaviors.get("melee_box_attack"))
            .and_then(|b| b.get("can_spread_on_fire"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        spreads.then_some(ZOMBIE_FIRE_SECONDS)
    }

    /// Effet que le coup de mêlée de `attacker` porte au joueur (`attack_effect` de sa définition) :
    /// araignée des cavernes, husk, wither squelette, abeille. `None` si sa durée à cette difficulté est
    /// nulle (araignée des cavernes en facile).
    pub fn attack_effect(
        &self,
        attacker: u64,
        difficulty: i32,
    ) -> Option<crate::effects::EffectInstance> {
        let mob = self.entities.get(&attacker)?;
        let level = match difficulty {
            1 => "easy",
            2 => "normal",
            3 => "hard",
            _ => return None,
        };
        let (name, seconds) = crate::mob_definitions::get(mob.kind.actor_type())?
            .attack_effect
            .as_ref()?
            .get(level)?;
        let kind = crate::effects::EffectKind::from_name_or_id(name)?;
        let ticks = (seconds * 20.0).round() as i32;
        (ticks > 0).then(|| crate::effects::EffectInstance::new(kind, ticks, 0))
    }

    /// Recul d'un mob frappé, appelé après [`MobEntityManager::apply_attack`]. Tout coup qui porte fait
    /// reculer, même pendant le délai d'invulnérabilité : relevé sur BDS 1.26.66.1 (survie-combat, coup
    /// d'épée 4 ticks après une brûlure, recul de 0,8 bloc et saut de 1,1 bloc). PMMP, lui, ne fait
    /// reculer qu'un coup porté hors délai. Un coup annulé ne fait pas reculer.
    pub fn apply_knockback(&mut self, runtime_id: u64, attacker_pos: [f32; 3], force: f32) {
        if let Some(e) = self.entities.get_mut(&runtime_id) {
            if e.last_hit_cancelled {
                return;
            }
            let resistance = crate::mob_definitions::get(e.kind.actor_type())
                .and_then(|d| d.knockback_resistance)
                .unwrap_or(0.0);
            let dx = e.base.position[0] - attacker_pos[0];
            let dz = e.base.position[2] - attacker_pos[2];
            crate::mob_physics::knockback(&mut e.base.velocity, dx, dz, force, resistance);
        }
    }

    /// Knockback of a hit without a direction (instant effect of a lingering cloud): straight up, as BDS 1.26.70.3
    /// does (`nuages/persistant-degats-cochon`).
    pub fn knock_up(&mut self, runtime_id: u64) {
        if let Some(position) = self.entities.get(&runtime_id).map(|e| e.base.position) {
            self.apply_knockback(
                runtime_id,
                position,
                crate::player::damage::DEFAULT_KNOCKBACK_FORCE,
            );
        }
    }

    pub fn apply_attack(
        &mut self,
        entity_runtime_id: u64,
        damage: f32,
        attacker_runtime_id: Option<u64>,
        cause: DamageCause,
        player_looting: Option<u32>,
    ) -> Option<DamageResult> {
        self.apply_attack_with_breach(
            entity_runtime_id,
            damage,
            attacker_runtime_id,
            cause,
            player_looting,
            0.0,
        )
    }

    /// [`Self::apply_attack`] for a weapon with Breach (`armor_breach`, see `mace::breach`).
    pub fn apply_attack_with_breach(
        &mut self,
        entity_runtime_id: u64,
        damage: f32,
        attacker_runtime_id: Option<u64>,
        cause: DamageCause,
        player_looting: Option<u32>,
        armor_breach: f32,
    ) -> Option<DamageResult> {
        let attacker_kind = attacker_runtime_id
            .and_then(|id| self.entities.get(&id))
            .map(|e| e.kind);
        let entity = self.entities.get_mut(&entity_runtime_id)?;
        // Wither charging or hit by an undead mob: the hit does not land (BDS, `/damage` answers
        // "commands.damage.failed").
        if crate::mob_wither::ignores_damage(entity, cause, attacker_kind) {
            entity.last_hit_cancelled = true;
            return None;
        }
        // Dragon hit in melee: Java's part rule (`attackEntityFromPart`, away from the head damage / 4 +
        // min(damage, 1)). BDS 1.26.66.1: 3 points lost for an 8-point diamond sword hit
        // (dev-docs/28-DIMENSIONS-SUIVIS.md, Combat du dragon).
        // shortcut: the hit always counts as away from the head, and only in melee; revisit with a harness that hits
        // the head or shoots an arrow at the dragon.
        let damage = if entity.kind == MobKind::EnderDragon && cause == DamageCause::EntityAttack {
            damage / 4.0 + damage.min(1.0)
        } else {
            damage
        };
        let damage = if cause.reduced_by_armor() {
            let (points, toughness) = entity.equipment.armor_defense();
            crate::armor::armor_reduction_with_breach(
                damage,
                (natural_armor(entity.kind, entity.slime_size) + points) as f32,
                toughness as f32,
                armor_breach,
            )
        } else {
            damage
        };
        // Resistance: BDS 1.26.70.3 (`wither-restes/vol`), the cow under Resistance 255 survives the skulls.
        let damage = damage
            * (1.0
                - crate::player::damage::resistance_share(
                    entity.effects.level(crate::effects::EffectKind::Resistance),
                    cause,
                ));
        // `/kill` (PMMP `CAUSE_SUICIDE`) ignores the invulnerability delay.
        let damage = if cause == DamageCause::Suicide {
            Some(damage)
        } else {
            cooldown_damage(&mut entity.attack_time, &mut entity.last_damage, damage)
        };
        entity.last_hit_cancelled = damage.is_none();
        let damage = damage?;
        entity.no_action_ticks = 0;
        let max_health = entity.max_health();
        let current = entity
            .base
            .attributes
            .iter()
            .find(|attribute| attribute.name == "minecraft:health")
            .map(|attribute| attribute.current)
            .unwrap_or(max_health);
        let new_health = (current - damage).max(0.0);
        if damage > 0.0 && cause != DamageCause::Suicide {
            let mut center = entity.base.position;
            center[1] += entity.box_size().1 * 0.5;
            self.effect_reactions
                .extend(crate::effect_reactions::on_hurt(
                    &entity.effects,
                    center,
                    entity.base.dimension,
                    entity.base.yaw,
                    entity.base.pitch,
                ));
        }
        if new_health <= 0.0 {
            self.effect_reactions
                .extend(crate::effect_reactions::on_death(
                    &entity.effects,
                    entity.base.position,
                    entity.base.dimension,
                    entity.box_size().1 * 0.5,
                ));
        }

        if let Some(attribute) = entity
            .base
            .attributes
            .iter_mut()
            .find(|attribute| attribute.name == "minecraft:health")
        {
            attribute.current = new_health;
        }
        // Wither dropping below half of its health (`mob_wither`).
        if new_health > 0.0 {
            if let Some(packet) = crate::mob_wither::on_hurt(entity, new_health) {
                self.wither_packets.push((
                    entity.base.entity_unique_id,
                    mc_rs_proto::packets::packet_id::SET_ACTOR_DATA,
                    packet,
                ));
            }
        }

        // Enderman hurt (but alive): teleport on the next tick.
        if new_health > 0.0 && entity.kind.teleports() {
            entity.teleport_pending = true;
        }

        // Retaliation (`hurt_by_target`): a surviving mob gets angry at
        // its attacker and tracks it even without line of sight, until the
        // anger wears off. Makes neutral mobs (wolf, golem…) and hostile mobs hit
        // from behind react. `self.entities` and `self.ai` are disjoint fields.
        if new_health > 0.0 {
            if let Some(ai) = self.ai.get_mut(&entity_runtime_id) {
                if let Some(attacker) = attacker_runtime_id {
                    let ticks = if crate::ai::llama::spits(entity.kind) {
                        crate::ai::llama::ANGER_TICKS
                    } else {
                        AGGRO_TICKS
                    };
                    ai.memory.set_aggro(attacker, ticks);
                }
                // Passive mobs flee (`ai::executor::PanicExecutor`), whatever the cause of the hit.
                ai.memory.panic = Some(crate::ai::executor::PANIC_DELAY_TICKS);
            }
        }

        let runtime_entity_id = entity.base.entity_runtime_id;
        let actor_type = entity.kind.actor_type();
        let mut slime_split: Option<(MobKind, [f32; 3], u8)> = None;
        let mut equipment_left = None;
        let death_dimension = entity.base.dimension;
        let vehicle = crate::entity_interact::objects::is_vehicle(entity.kind);
        let mut rider_dismount = None;
        let mut horse_dismount = None;
        let mut wither_dying = None;
        let (remove_packet, death_position, drops) = if new_health <= 0.0 && vehicle {
            // A destroyed vehicle disappears without a death animation (BDS 1.26.66.1, `killveh.json`).
            self.ai.remove(&runtime_entity_id);
            let mut entity = self.entities.remove(&runtime_entity_id)?;
            // `/kill` drops the minecart item even with `doEntityDrops` false (BDS 1.26.66.1, parity
            // bench, `survie-regles/kill-wagonnet`).
            // shortcut: chest of a vehicle killed by /kill with doEntityDrops false not measured (emptied here as with the
            // rule true), to measure on BDS when a harness covers it.
            let drops = if self.entity_drops || cause == crate::event::entity::DamageCause::Suicide
            {
                crate::entity_interact::objects::death_drops(&mut entity, cause)
            } else {
                Vec::new()
            };
            (
                Some(entity.remove_packet()),
                Some(entity.base.position),
                drops,
            )
        } else if new_health <= 0.0 {
            self.ai.remove(&runtime_entity_id);
            let mut entity = self.entities.remove(&runtime_entity_id)?;
            use crate::entity_interact::mob_riding;
            rider_dismount = mob_riding::rider_death_link(self, &entity).or_else(|| {
                // Parrot killed on a shoulder: BDS 1.26.70.3 sends, after the body's RemoveActor, the removal of the
                // link, immediate and asked by the passenger (harness `volants/perroquet-epaule`).
                entity
                    .state
                    .shoulder_owner
                    .map(|player| mc_rs_proto::packets::entity::EntityLink {
                        ridden_unique_id: player,
                        rider_unique_id: entity.base.entity_unique_id,
                        link_type: mc_rs_proto::packets::entity::link_type::REMOVE,
                        immediate: true,
                        rider_initiated: true,
                        vehicle_angular_velocity: 0.0,
                    })
            });
            horse_dismount = mob_riding::horse_death_link(self, &entity);
            // Slime split when the body is removed (`split_slime`).
            if entity.kind.has_sizes() && entity.slime_size > 1 {
                slime_split = Some((entity.kind, entity.base.position, entity.slime_size / 2));
            }
            // Size-based loot for a slime (only the small slime drops slimeballs).
            let size_loot = entity.size_definition().map(|s| s.loot.as_deref());
            // Vanilla loot tables from bedrock-samples (data-driven). If the
            // table exists it is used; otherwise fall back to the hardcoded
            // default_loot() for backward compatibility.
            let loot_table = match size_loot {
                Some(table) => table,
                // vanilla_1.26.50/__brarchive/entities.brarchive, zombie.json, zombie_rider.
                None if entity.zombie_rider => Some("minecraft:zombie_rider"),
                None => crate::raid::captain::loot_table(&entity).or(Some(actor_type)),
            };
            let young_without_loot = entity.baby
                && crate::mob_definitions::get(actor_type)
                    .and_then(|d| d.baby.as_ref())
                    .is_some_and(|baby| !baby.loot);
            let mut drops = if !self.mob_loot || young_without_loot {
                Vec::new()
            } else if let Some(table) = loot_table.filter(|t| crate::loot_table::has_loot_table(t))
            {
                let ctx = crate::loot_table::LootContext {
                    killed_by_player: player_looting.is_some(),
                    looting_level: player_looting.unwrap_or_default(),
                    difficulty: Some(self.difficulty.clamp(0, 3) as u8),
                    ..Default::default()
                };
                crate::loot_table::roll_entity_items(table, &ctx, &mut rand::thread_rng())
            } else if size_loot.is_some() {
                Vec::new()
            } else {
                entity.kind.default_loot()
            };
            let mut dropped = entity
                .equipment
                .drop_on_death(actor_type, &mut rand::thread_rng());
            dropped.extend(crate::raid::captain::death_drops(&entity));
            let carried = crate::entity_interact::entity_inventory::take_on_death(&mut entity);
            if self.mob_loot {
                drops.extend(dropped);
                drops.extend(carried);
            }
            equipment_left = Some(entity.equipment.clone());
            // The wither drops its loot at the end of its death animation (`mob_wither::Dying`).
            if entity.kind == MobKind::Wither {
                wither_dying = Some(Box::new(crate::mob_wither::Dying::new(
                    &entity,
                    std::mem::take(&mut drops),
                )));
            }
            (
                Some(entity.remove_packet()),
                Some(entity.base.position),
                drops,
            )
        } else {
            (None, None, Vec::new())
        };

        let died = remove_packet.is_some();
        if let Some(remove) = remove_packet {
            // Wither XP: unconditional `experience_reward` (`wither.json`), orbs even after `/kill` (BDS,
            // harness `wither/mort`).
            let xp = wither_dying.as_ref().map(|dying| {
                let (xp, _) = crate::mob_xp::mob_xp_drop(MobKind::Wither.actor_type());
                (dying.xp_position(), xp)
            });
            self.corpses.push(Corpse {
                unique: runtime_entity_id as i64,
                dimension: death_dimension,
                remove,
                dismount: rider_dismount,
                ticks: match (vehicle, &wither_dying) {
                    (true, _) => 1,
                    (false, Some(_)) => crate::mob_wither::DEATH_TICKS,
                    (false, None) => CORPSE_TICKS,
                },
                xp,
                split: slime_split,
                replacement: None,
                wither: wither_dying,
            });
        }
        let update_attributes_packet = if !died {
            Some(
                UpdateAttributes {
                    runtime_entity_id,
                    attributes: vec![PlayerAttribute {
                        name: "minecraft:health".to_string(),
                        min: 0.0,
                        max: max_health,
                        current: new_health,
                        default: max_health,
                        modifiers: Vec::new(),
                    }],
                    tick: 0,
                }
                .encode(),
            )
        } else {
            None
        };

        // Measured on BDS 1.26.66.1 (suite survie-combat): a hit that leaves the mob alive gives a
        // HURT ActorEvent whose data is the cause (`ActorDamageCause`: 2 attack, 7 fire tick), then
        // its health; on death, a DEATH ActorEvent, the equipment left after what is dropped, then health
        // at 0.
        let (hurt_packet, death_packets) = if died && vehicle {
            (None, Vec::new())
        } else if died {
            let mut packets = vec![(
                mc_rs_proto::packets::packet_id::ACTOR_EVENT,
                crate::combat_packets::death_animation(runtime_entity_id),
            )];
            if let Some(link) = horse_dismount {
                packets.push((
                    mc_rs_proto::packets::packet_id::SET_ACTOR_LINK,
                    mc_rs_proto::packets::entity::SetActorLink { link }.encode(),
                ));
            }
            packets.extend(
                equipment_left
                    .unwrap_or_default()
                    .all_packets(runtime_entity_id),
            );
            packets.push((
                mc_rs_proto::packets::packet_id::UPDATE_ATTRIBUTES,
                UpdateAttributes {
                    runtime_entity_id,
                    attributes: vec![PlayerAttribute {
                        name: "minecraft:health".to_string(),
                        min: 0.0,
                        max: max_health,
                        current: 0.0,
                        default: max_health,
                        modifiers: Vec::new(),
                    }],
                    tick: 0,
                }
                .encode(),
            ));
            (None, packets)
        } else {
            let hurt = crate::combat_packets::encode_actor_event(
                runtime_entity_id,
                crate::combat_packets::actor_event::HURT_ANIMATION,
                cause.actor_damage_cause(),
            );
            (Some(hurt), Vec::new())
        };
        Some(DamageResult {
            hurt_packet,
            update_attributes_packet,
            death_packets,
            died,
            death_position,
            drops,
        })
    }

    pub fn tick(
        &mut self,
        chunk_cache: &mut ChunkCache,
        players: &[PlayerSnapshot],
        is_day: bool,
    ) -> TickResult {
        use crate::ai::kinetic::{self, Wielder};
        use crate::entity_interact::mob_riding;
        use mc_rs_proto::packets::player::entity_flags;

        let mut despawned = Vec::new();
        if self.difficulty == 0 {
            let ids: Vec<_> = self
                .entities
                .iter()
                .filter(|(_, entity)| {
                    entity.base.dimension == chunk_cache.dimension()
                        && entity.kind.despawns_in_peaceful()
                })
                .map(|(&id, _)| id)
                .collect();
            despawned.extend(ids.into_iter().filter_map(|id| self.remove(id)));
        }
        self.births.append(&mut self.pending_births);
        let (end_crystals, mob_griefing) = (self.end_crystals, self.mob_griefing);
        let mut attack_requests = Vec::new();
        let mut sounds = Vec::new();
        let mut to_despawn = Vec::new();
        let mut metadata_updates = Vec::new();
        let mut damage_requests = Vec::new();
        let mut block_changes = Vec::new();
        let mut viewer_packets = Vec::new();
        let mut bee_requests = Vec::new();
        let ids = self.entities.keys().copied().collect::<Vec<_>>();
        // Joueurs, plus les villageois et marchands vivants de la dimension : cibles des espèces qui les chassent
        // (`ai::species::villager_target`).
        let dimension = chunk_cache.dimension();
        let hunted: Vec<PlayerSnapshot> = players
            .iter()
            .copied()
            .chain(
                self.entities
                    .values()
                    .filter(|e| {
                        e.base.dimension == dimension
                            && matches!(e.kind, MobKind::Villager | MobKind::WanderingTrader)
                            && e.health() > 0.0
                    })
                    .map(|e| PlayerSnapshot {
                        runtime_id: e.base.entity_runtime_id,
                        position: e.base.position,
                        gamemode: 0,
                        alive: true,
                        held_item: 0,
                        look_dir: [0.0, 0.0, 1.0],
                        mob: true,
                    }),
            )
            .collect();
        // Le noyé ne prend un villageois pour cible que s'il est dans l'eau ou s'il fait nuit (`drowned.json` :
        // `in_water` du villageois ou `is_daytime` faux).
        let drowned_hunted: Vec<PlayerSnapshot> = hunted
            .iter()
            .copied()
            .filter(|t| !t.mob || !is_day || in_water(chunk_cache, t.position))
            .collect();
        // Joueurs, plus les mobs que le wither prend pour cible (`ai::species::mob_target`), s'il y a un wither.
        let wither_prey: Vec<PlayerSnapshot> = if self
            .entities
            .values()
            .any(|e| e.kind == MobKind::Wither && e.base.dimension == dimension)
        {
            players
                .iter()
                .copied()
                .chain(
                    self.entities
                        .values()
                        .filter(|e| e.base.dimension == dimension && e.is_wither_prey())
                        .map(|e| PlayerSnapshot {
                            runtime_id: e.base.entity_runtime_id,
                            position: e.base.position,
                            gamemode: 0,
                            alive: true,
                            held_item: 0,
                            look_dir: [0.0, 0.0, 1.0],
                            mob: true,
                        }),
                )
                .collect()
        } else {
            Vec::new()
        };
        // Living mobs the villagers flee (`ai::species::villager_avoids`), if there is a villager.
        let villager_threats: Vec<[f32; 3]> = if self
            .entities
            .values()
            .any(|e| e.kind == MobKind::Villager && e.base.dimension == dimension)
        {
            self.entities
                .values()
                .filter(|e| {
                    e.base.dimension == dimension
                        && e.health() > 0.0
                        && crate::ai::species::villager_avoids(e.kind)
                })
                .map(|e| e.base.position)
                .collect()
        } else {
            Vec::new()
        };
        // Effets de statut (`mob_effects`), un tick de jeu pour chaque mob.
        for id in &ids {
            let Some(entity) = self.entities.get_mut(id) else {
                continue;
            };
            let unique = entity.base.entity_unique_id;
            let steps = crate::mob_effects::tick(entity);
            if steps.is_empty() {
                continue;
            }
            let outcome = self.resolve_effect_steps(*id, steps);
            for (packet, bytes) in outcome.packets {
                viewer_packets.push((unique, packet, bytes));
            }
            for (amount, cause) in outcome.damage {
                damage_requests.push((*id, amount, cause));
            }
        }
        // Adultes en amour, pour que chacun rejoigne son partenaire (`behavior.breed`).
        let lovers: Vec<(u64, MobKind, [f32; 3])> = self
            .entities
            .values()
            .filter(|e| e.in_love > 0 && !e.baby && e.breed_cooldown == 0)
            .map(|e| (e.base.entity_runtime_id, e.kind, e.base.position))
            .collect();

        let drivers: HashMap<u64, Wielder> = self
            .all()
            .filter(|m| {
                m.kind == MobKind::ZombieHorse && m.base.dimension == chunk_cache.dimension()
            })
            .filter_map(|horse| {
                let rider = mob_riding::kinetic_driver(self, horse)?;
                let speed = horse
                    .base
                    .attributes
                    .iter()
                    .find(|attribute| attribute.name == "minecraft:movement")?
                    .current;
                Some((
                    horse.base.entity_runtime_id,
                    Wielder {
                        runtime_id: rider.base.entity_runtime_id,
                        position: rider.base.position,
                        speed,
                        mounted: true,
                    },
                ))
            })
            .collect();

        for entity_id in ids {
            let Some(entity) = self.entities.get_mut(&entity_id) else {
                continue;
            };
            if let Some(ai) = self.ai.get_mut(&entity_id) {
                ai.memory.mate_target = if entity.in_love > 0 {
                    mate_for(&lovers, entity_id, entity.kind, entity.base.position)
                } else {
                    None
                };
                entity.mate_ticks = match ai.memory.mate_target {
                    Some(_) => entity.mate_ticks + 1,
                    None => 0,
                };
            }

            // Ne ticke que les mobs de la dimension de ce cache (refactor entités
            // par dimension) : un mob du Nether ne doit pas être tické/déplacé
            // contre le terrain de l'overworld.
            if entity.base.dimension != chunk_cache.dimension() {
                continue;
            }
            if entity.kind == MobKind::Bat {
                entity.net.initialize(&entity.base);
            }
            if std::mem::take(&mut entity.defer_initial_tick) {
                continue;
            }
            // Hors de la zone simulée, comme une entité au-delà de la distance de simulation de BDS : sa
            // physique et son IA liraient un chunk absent, chargé alors sur la boucle principale.
            if !neighbour_chunks_loaded(chunk_cache, entity.base.position) {
                continue;
            }

            entity.attack_time = entity.attack_time.saturating_sub(1);

            // --- Disparition loin des joueurs ---
            entity.no_action_ticks = entity.no_action_ticks.saturating_add(1);
            // Le cavalier créé par addrider disparaît aussi. BDS n'écrit ni NaturalSpawn ni
            // Persistent dans sa sauvegarde (cx-rythme-nuit-base-bds-05).
            if (entity.natural.is_some() || entity.zombie_rider)
                && entity.kind.can_despawn()
                && !entity.state.persistent(entity.kind)
                && !entity.persistence_required
                && !players.is_empty()
            {
                let nearest_sq = players
                    .iter()
                    .map(|p| {
                        let dx = (p.position[0] - entity.base.position[0]) as f64;
                        let dy = (p.position[1] - entity.base.position[1]) as f64;
                        let dz = (p.position[2] - entity.base.position[2]) as f64;
                        dx * dx + dy * dy + dz * dz
                    })
                    .fold(f64::MAX, f64::min);
                if should_despawn(
                    &mut entity.no_action_ticks,
                    nearest_sq,
                    &mut rand::thread_rng(),
                ) {
                    to_despawn.push(entity_id);
                    continue;
                }
            }

            // --- Timers de reproduction + croissance des bébés ---
            if entity.in_love > 0 {
                entity.in_love -= 1;
                if entity.in_love == 0
                    && entity
                        .base
                        .set_entity_flag(mc_rs_proto::packets::player::entity_flags::IN_LOVE, false)
                {
                    metadata_updates.push((
                        entity.base.entity_unique_id,
                        entity.base.actor_data_packet(),
                    ));
                }
            }
            if entity.breed_cooldown > 0 {
                entity.breed_cooldown -= 1;
            }
            if entity.baby {
                entity.baby_age += 1;
                if entity.baby_age >= BABY_GROW_TICKS {
                    use mc_rs_proto::packets::player::entity_flags;
                    entity.baby = false;
                    entity.base.set_entity_flag(entity_flags::BABY, false);
                    entity.base.set_scale(1.0);
                    metadata_updates.push((
                        entity.base.entity_unique_id,
                        entity.base.actor_data_packet(),
                    ));
                }
            }

            // --- Téléportation de l'enderman (`mob_teleport`) : au hasard, au soleil, ou blessé ---
            if entity.kind.teleports() {
                let height = entity.box_size().1;
                let in_sunlight = is_day && sky_exposed(chunk_cache, entity.base.position, height);
                let random = crate::mob_teleport::due(&mut entity.teleport_delay, in_sunlight);
                // shortcut: blessé, l'enderman essaie jusqu'à 64 destinations (`EnderMan::hurt` de Java), la téléportation sur coup n'a pas pu être relevée sur BDS (`special2.json`, coup manqué) ; à mesurer avec un coup qui porte.
                let attempts = if entity.teleport_pending {
                    64
                } else {
                    u32::from(random)
                };
                entity.teleport_pending = false;
                let from = entity.base.position;
                if let Some(to) =
                    (0..attempts).find_map(|_| crate::mob_teleport::destination(chunk_cache, from))
                {
                    entity.base.position = to;
                    entity.base.velocity = [0.0, 0.0, 0.0];
                    // Saut net côté client (ForceMove du prochain MoveActorDelta).
                    entity.net.force_move = true;
                    for (packet, bytes) in crate::mob_teleport::sounds(from, to) {
                        viewer_packets.push((entity.base.entity_unique_id, packet, bytes));
                    }
                    continue; // physique reprend au tick suivant
                }
            }

            // --- IA : sensors → behaviors → controllers (marche demandée, saut, regard) ---
            // Tournée AVANT la physique, qui applique ensuite la marche demandée
            // (`mob_physics::travel`). `self.ai` et
            // `self.entities` sont des champs disjoints → emprunts mut OK.
            // Monture dirigée par un joueur : sa position vient du joueur
            // (`entity_interact::riding`), ni IA ni physique ici.
            // Villageois couché : immobile jusqu'au réveil (`entity_interact::villager_life`).
            if entity.state.player_controlled
                || entity.state.vehicle.is_some()
                || entity.state.sleeping()
            {
                continue;
            }
            // Perroquet sauvegardé sur une épaule, ou dont le joueur s'est reconnecté (nouvel identifiant
            // d'exécution) : il attend son propriétaire sans bouger, puis remonte à sa place. Relevé `volants_shoulder`
            // (BDS 1.26.70.3) : après un redémarrage, SetActorData de la clé 56 puis SetActorLink de type 1 dès que
            // le joueur est en jeu.
            if let Some(owner) = entity.state.shoulder_owner {
                let carrier = players
                    .iter()
                    .find(|p| crate::player_registry::unique_id_of(p.runtime_id) == owner);
                let riding = self.ai.get(&entity_id).and_then(|ai| ai.memory.shoulder);
                match carrier {
                    None => continue,
                    Some(p) if riding != Some(p.runtime_id) => {
                        if let Some(ai) = self.ai.get_mut(&entity_id) {
                            ai.memory.shoulder = None;
                        }
                        bee_requests.push((
                            entity_id,
                            crate::ai::bee::FlightRequest::Mount {
                                player: p.runtime_id,
                            },
                        ));
                        continue;
                    }
                    Some(_) => {}
                }
            }
            // Assis (loup, chat, perroquet apprivoisés) ou objet : pas d'IA. Pendant un sort, l'évocateur
            // reste sur place (`mob_spells`).
            // Wither en charge : immobile, sans attaque (`mob_wither`).
            let ai_enabled = !entity.state.frozen() && !entity.wither.charging();
            if let Some(ai) = self.ai.get_mut(&entity_id) {
                ai.memory.kinetic_wielder = drivers.get(&entity_id).copied().or_else(|| {
                    kinetic::has_spear(entity).then(|| Wielder {
                        runtime_id: entity_id,
                        position: entity.base.position,
                        speed: entity.kind.movement_speed(),
                        mounted: false,
                    })
                });
            }
            if let (true, true, Some(ai)) = (
                ai_enabled,
                entity.spell.casting(),
                self.ai.get_mut(&entity_id),
            ) {
                ai.memory.move_target = None;
                ai.memory.walk = None;
                ai.memory.route.clear();
                ai.memory.clear_move_direction();
            } else if let (true, Some(ai)) = (ai_enabled, self.ai.get_mut(&entity_id)) {
                use mc_rs_proto::packets::player::entity_flags;
                let bat_flags = [entity_flags::RESTING, entity_flags::MOVING];
                let before_bat = (entity.kind == MobKind::Bat)
                    .then(|| bat_flags.map(|bit| entity.base.has_entity_flag(bit)));
                let targets = if entity.kind == MobKind::Drowned {
                    &drowned_hunted
                } else if crate::ai::species::villager_target(entity.kind).is_some() {
                    &hunted
                } else if crate::ai::species::mob_target(entity.kind).is_some() {
                    ai.memory.shot_clock = ai.memory.shot_clock.saturating_add(1);
                    &wither_prey
                } else {
                    players
                };
                if entity.kind == MobKind::Villager {
                    ai.memory.threats.clone_from(&villager_threats);
                }
                if entity.kind == MobKind::EnderDragon {
                    ai.memory.end_crystals = (entity.base.dimension == 2).then_some(end_crystals);
                    ai.memory.mob_griefing = mob_griefing;
                }
                let origin = entity.base.position;
                ai.tick(
                    &mut entity.base,
                    entity.kind,
                    targets,
                    chunk_cache,
                    &mut attack_requests,
                );
                if before_bat.is_some_and(|before| {
                    before != bat_flags.map(|bit| entity.base.has_entity_flag(bit))
                }) {
                    metadata_updates.push((
                        entity.base.entity_unique_id,
                        entity.base.metadata_delta_packet(&[0]),
                    ));
                }
                for request in std::mem::take(&mut ai.memory.flight) {
                    use crate::ai::bee::FlightRequest;
                    match request {
                        FlightRequest::Sync { keys, properties } => {
                            let packet = if properties {
                                entity.base.metadata_properties_packet(&keys)
                            } else {
                                entity.base.metadata_delta_packet(&keys)
                            };
                            metadata_updates.push((entity.base.entity_unique_id, packet));
                        }
                        FlightRequest::Strike { target, damage } => {
                            attack_requests.push(AiEffect::Attack {
                                attacker_runtime_id: entity_id,
                                attacker_position: entity.base.position,
                                target_runtime_id: target,
                                damage,
                                kinetic: None,
                            })
                        }
                        FlightRequest::Perish => {
                            damage_requests.push((entity_id, 999.0, DamageCause::Suicide));
                        }
                        FlightRequest::Teleport => entity.net.force_move = true,
                        FlightRequest::DragonFlame { at } => {
                            attack_requests.push(AiEffect::DragonFlame {
                                dragon: entity_id,
                                at,
                            });
                        }
                        FlightRequest::DragonShot {
                            origin,
                            from,
                            velocity,
                        } => {
                            attack_requests.push(AiEffect::ShootFireball {
                                shooter_runtime_id: entity_id,
                                from,
                                velocity,
                                damage: 0.0,
                                actor_type: crate::projectile::DRAGON_FIREBALL,
                                homing_target: None,
                                target: None,
                            });
                            for sound in crate::mob_projectiles::dragon_shot_sounds(origin) {
                                sounds.push((entity.base.dimension, sound));
                            }
                        }
                        FlightRequest::Sound(sound) => {
                            let (_, height) = entity.kind.size();
                            let p = entity.base.position;
                            sounds.push((
                                entity.base.dimension,
                                mc_rs_proto::packets::world::LevelSoundEvent::actor_sound(
                                    sound,
                                    [p[0], p[1] + height / 2.0, p[2]],
                                    entity.kind.actor_type(),
                                    entity.base.entity_unique_id,
                                    entity.baby,
                                )
                                .encode(),
                            ));
                        }
                        FlightRequest::SoundAt { sound, at } => {
                            sounds.push((
                                entity.base.dimension,
                                mc_rs_proto::packets::world::LevelSoundEvent::actor_sound(
                                    sound,
                                    at,
                                    entity.kind.actor_type(),
                                    entity.base.entity_unique_id,
                                    entity.baby,
                                )
                                .encode(),
                            ));
                        }
                        other => bee_requests.push((entity_id, other)),
                    }
                }
                if entity.kind == MobKind::Bee {
                    entity.state.hive = ai.memory.home;
                }
                // La mèche du wagonnet à TNT est tenue par `tnt_minecart.rs`, pas par l'IA.
                let fuse = (entity.kind != MobKind::TntMinecart)
                    .then(|| sync_fuse(&mut entity.base, ai.memory.fuse))
                    .flatten();
                if let Some(update) = fuse {
                    metadata_updates.push((entity.base.entity_unique_id, update));
                }
                if entity.zombie_rider {
                    if entity
                        .base
                        .set_entity_flag(entity_flags::USING_ITEM, ai.memory.kinetic_using)
                    {
                        metadata_updates.push((
                            entity.base.entity_unique_id,
                            entity.base.metadata_delta_packet(&[0]),
                        ));
                    }
                } else if !crate::ai::llama::spits(entity.kind)
                    && !crate::ai::charged_shot::charges(entity.kind)
                {
                    let crossbow = crate::mob_crossbow::sync(
                        &mut entity.base,
                        &mut entity.equipment,
                        ai.memory.crossbow,
                    );
                    for (id, bytes) in crossbow.packets {
                        viewer_packets.push((entity.base.entity_unique_id, id, bytes));
                    }
                    if let Some(sound) = crossbow.sound {
                        sounds.push((entity.base.dimension, sound));
                    }
                }
                if entity.base.set_entity_flag(
                    mc_rs_proto::packets::player::entity_flags::TEMPTED,
                    ai.memory.tempted,
                ) {
                    metadata_updates.push((
                        entity.base.entity_unique_id,
                        entity.base.metadata_delta_packet(&[0]),
                    ));
                }
                // Son `mob.warning` un tick après la prise de cible (BDS 1.26.66.1 : 265 cas sur 274
                // relevés, aucun quand la cible est perdue).
                if let Some(ticks) = entity.angry_sound_in {
                    entity.angry_sound_in = Some(ticks.saturating_sub(1));
                    if ticks <= 1 {
                        if let Some((min, max)) = angry_sound_interval(entity.kind) {
                            entity.angry_sound_in =
                                Some(rand::Rng::gen_range(&mut rand::thread_rng(), min..=max));
                        }
                        sounds.push((
                            entity.base.dimension,
                            mc_rs_proto::packets::world::LevelSoundEvent::actor_sound(
                                mc_rs_proto::packets::world::LevelSoundEvent::ANGRY,
                                entity.kind.sound_position(entity.base.position),
                                entity.kind.actor_type(),
                                entity.base.entity_unique_id,
                                entity.baby,
                            )
                            .encode(),
                        ));
                    }
                }
                if std::mem::take(&mut entity.attack_sound_due) {
                    if let Some(sound) = melee_attack_sound(entity) {
                        sounds.push((entity.base.dimension, sound));
                    }
                }
                if std::mem::take(&mut entity.warning_due) {
                    sounds.push((
                        entity.base.dimension,
                        mc_rs_proto::packets::world::LevelSoundEvent::actor_sound(
                            mc_rs_proto::packets::world::LevelSoundEvent::MOB_WARNING,
                            if entity.kind == MobKind::EnderDragon {
                                crate::ai::dragon::head_sound_position(origin, entity.base.yaw)
                            } else {
                                entity.kind.sound_position(entity.base.position)
                            },
                            entity.kind.actor_type(),
                            entity.base.entity_unique_id,
                            entity.baby,
                        )
                        .encode(),
                    ));
                }
                let before = target_key(&entity.base);
                if entity.kind.hostile_below_brightness().is_some() {
                    if let Some(update) = sync_target(&mut entity.base, ai.memory.target()) {
                        metadata_updates.push((entity.base.entity_unique_id, update));
                    }
                } else if let Some(target) = shown_target(entity.kind, &ai.memory) {
                    // Clé 6 à la prise et à la perte de la cible, sans drapeau ANGRY (BDS 1.26.66.1).
                    if let Some(update) = sync_target_key(&mut entity.base, target) {
                        metadata_updates.push((entity.base.entity_unique_id, update));
                    }
                }
                let after = target_key(&entity.base);
                entity.warning_due = after != before && after != 0;
                if angry_sound_interval(entity.kind).is_some() {
                    if after == 0 {
                        entity.angry_sound_in = None;
                    } else if entity.warning_due {
                        // First `angry` one tick after `mob.warning` (BDS 1.26.70.3, `sons-melee`).
                        entity.angry_sound_in = Some(2);
                    }
                }
                // Blaze et ghast : CHARGED et son `warn` pendant la charge, sans `warn` quand la charge part avec la
                // prise de cible et son `mob.warning` (BDS 1.26.70.3, `ai::charged_shot`).
                if crate::ai::charged_shot::charges(entity.kind) {
                    let charging = ai.memory.charged;
                    let warn = charging
                        && !entity.warning_due
                        && !entity.base.has_entity_flag(entity_flags::CHARGED);
                    if entity.base.set_entity_flag(entity_flags::CHARGED, charging) {
                        metadata_updates.push((
                            entity.base.entity_unique_id,
                            entity.base.metadata_delta_packet(&[0]),
                        ));
                    }
                    if warn {
                        sounds.push((
                            entity.base.dimension,
                            mc_rs_proto::packets::world::LevelSoundEvent::actor_sound(
                                mc_rs_proto::packets::world::LevelSoundEvent::WARN,
                                entity.kind.sound_position(entity.base.position),
                                entity.kind.actor_type(),
                                entity.base.entity_unique_id,
                                entity.baby,
                            )
                            .encode(),
                        ));
                    }
                }
                // Lama : ANGRY avec la clé 6, CHARGED et son `warn` avant le crachat (`ai::llama`).
                if crate::ai::llama::spits(entity.kind) {
                    let angry = ai.memory.aggro_target.is_some();
                    let charging = ai.memory.charged;
                    let warn = charging && !entity.base.has_entity_flag(entity_flags::CHARGED);
                    let a = entity.base.set_entity_flag(entity_flags::ANGRY, angry);
                    let c = entity.base.set_entity_flag(entity_flags::CHARGED, charging);
                    if a || c {
                        metadata_updates.push((
                            entity.base.entity_unique_id,
                            entity.base.metadata_delta_packet(&[0]),
                        ));
                    }
                    if warn {
                        sounds.push((
                            entity.base.dimension,
                            mc_rs_proto::packets::world::LevelSoundEvent::actor_sound(
                                mc_rs_proto::packets::world::LevelSoundEvent::WARN,
                                entity.kind.sound_position(entity.base.position),
                                entity.kind.actor_type(),
                                entity.base.entity_unique_id,
                                entity.baby,
                            )
                            .encode(),
                        ));
                    }
                }
                // Son de la mèche, deux ticks après l'amorçage comme chez BDS.
                if ai.memory.fuse == Some(FUSE_SOUND_AT) {
                    sounds.push((
                        entity.base.dimension,
                        mc_rs_proto::packets::world::LevelSoundEvent::actor_sound(
                            mc_rs_proto::packets::world::LevelSoundEvent::FUSE,
                            entity.kind.sound_position(entity.base.position),
                            entity.kind.actor_type(),
                            entity.base.entity_unique_id,
                            entity.baby,
                        )
                        .encode(),
                    ));
                }
            }

            let old_position = entity.base.position;
            let (width, height) = entity.box_size();
            let (walk, jump) = match self.ai.get(&entity_id) {
                Some(ai) if ai_enabled => (
                    ai.memory.walk.map(|mut w| {
                        w.speed *= crate::mob_effects::speed_factor(entity);
                        w
                    }),
                    ai.memory.jump,
                ),
                _ => (None, false),
            };

            // --- Nage : aquatique DANS l'eau → mouvement 3D sans gravité, sans
            // sortir de l'eau (la montée est stoppée à la surface). Hors de
            // l'eau, on tombe à travers la physique de sol normale (échoué). ---
            // shortcut: nage et vol gardent l'intégration directe de l'ancienne physique (vitesse posée par
            // le controller, traînée 0,9), non relevée sur BDS ; à mesurer avec un poisson et une abeille.
            if entity.kind.is_aquatic() && in_water(chunk_cache, entity.base.position) {
                for i in 0..3 {
                    entity.base.position[i] += entity.base.velocity[i];
                    entity.base.velocity[i] *= 0.9;
                }
                // Reste immergé : si la tête sortait de l'eau, on annule la montée.
                let head = [
                    entity.base.position[0],
                    entity.base.position[1] + height,
                    entity.base.position[2],
                ];
                if entity.base.velocity[1] > 0.0 && !in_water(chunk_cache, head) {
                    entity.base.position[1] = old_position[1];
                    entity.base.velocity[1] = 0.0;
                }
                entity.base.on_ground = false;
                continue;
            }

            // --- Vol : intégration 3D directe (vélocité posée par FlyController),
            // pas de gravité ni de collision sol. ---
            if entity.kind.is_flying()
                && !entity.kind.flies_itself()
                && !crate::ai::wither::walks(entity.kind)
                && !crate::ai::blaze::walks(entity.kind)
            {
                for i in 0..3 {
                    entity.base.position[i] += entity.base.velocity[i];
                    entity.base.velocity[i] *= 0.9; // légère traînée
                }
                entity.base.on_ground = false;
                continue;
            }

            // --- Respiration : réserve d'air sous l'eau, noyade à 0 (`mob_water`) ---
            let (breath_update, drowning) = crate::mob_water::breathe(
                &mut entity.base,
                &mut entity.air,
                entity.kind,
                height,
                chunk_cache,
            );
            if let Some(update) = breath_update {
                metadata_updates.push((entity.base.entity_unique_id, update));
            }
            if drowning {
                damage_requests.push((
                    entity_id,
                    crate::mob_water::DROWNING_DAMAGE,
                    DamageCause::Drowning,
                ));
            }
            // Les contrôleurs de la chauve-souris et de l'abeille ont déjà déplacé leur boîte avec les collisions.
            if entity.kind.flies_itself() {
                continue;
            }

            let feet_in_water = in_water(chunk_cache, entity.base.position);
            let depth = crate::mob_water::water_depth(chunk_cache, entity.base.position);
            if crate::mob_water::carried_by_water(depth) {
                // Vertical relevé sur BDS (`mob_water`) : déplacement de 0,8 fois le précédent, plus 0,02 en
                // nageant vers le haut, moins 0,02 sinon. Horizontal : à vitesse établie, le zombie qui marche
                // au fond fait 0,0226 bloc par tick, la valeur de la formule de Java (0,098 × 0,23).
                // shortcut: tick d'entrée dans l'eau (BDS : moyenne des formules de l'air et de l'eau) et montée linéaire de la marche au fond non reproduits, à reprendre avec une vache qui tombe dans l'eau.
                let mut velocity = entity.base.velocity;
                if let Some(w) = walk {
                    let accel = 0.98 * w.speed * 0.02;
                    velocity[0] += w.dir_x * accel;
                    velocity[2] += w.dir_z * accel;
                }
                velocity[1] = crate::mob_water::vertical_step(
                    velocity[1],
                    crate::mob_water::swims_up(entity.kind, depth),
                );
                let outcome = crate::mob_physics::move_with_collisions(
                    chunk_cache,
                    entity.base.position.map(f64::from),
                    width as f64,
                    height as f64,
                    entity.base.on_ground,
                    velocity.map(f64::from),
                );
                entity.base.position = outcome.position.map(|v| v as f32);
                entity.base.on_ground = outcome.on_ground;
                entity.base.velocity = [
                    velocity[0] * 0.8,
                    if outcome.vertical_collision {
                        0.0
                    } else {
                        velocity[1]
                    },
                    velocity[2] * 0.8,
                ];
                entity.motion.walk_speed = 0.0;
                entity.fall_distance = 0.0;
            } else {
                let was_on_ground = entity.base.on_ground;
                let slow_falling = entity.effects.has(crate::effects::EffectKind::SlowFalling);
                // Le slime bondit à vitesse pleine dès le saut (BDS 1.26.70.3, `ai/slime.rs`).
                if crate::ai::slime::moves_by_jumps(entity.kind) {
                    entity.motion.walk_speed = walk.map_or(0.0, |w| w.speed);
                }
                crate::mob_physics::travel(
                    chunk_cache,
                    &mut entity.base.position,
                    &mut entity.base.velocity,
                    &mut entity.base.on_ground,
                    &mut entity.motion,
                    width,
                    height,
                    walk,
                    jump,
                    slow_falling,
                );
                // Araignée contre un mur : elle monte de 0,2 bloc par tick tant que le mur l'arrête, drapeau
                // WALLCLIMBING levé (BDS 1.26.66.1, `spider.json` : mur de 6 blocs gravi en 30 ticks).
                if entity.kind.can_climb() {
                    let climbing = entity.motion.horizontal_collision;
                    if climbing {
                        entity.base.velocity[1] = CLIMB_SPEED;
                    }
                    use mc_rs_proto::packets::player::entity_flags;
                    if entity
                        .base
                        .set_entity_flag(entity_flags::WALLCLIMBING, climbing)
                    {
                        metadata_updates.push((
                            entity.base.entity_unique_id,
                            entity.base.metadata_delta_packet(&[0]),
                        ));
                    }
                }
                // Poule : chute ralentie (BDS : -0,114 bloc par tick au plus).
                if entity.kind == MobKind::Chicken
                    && !entity.base.on_ground
                    && entity.base.velocity[1] < 0.0
                {
                    entity.base.velocity[1] *= 0.6;
                }
                // --- Dégâts de chute : accumule la descente, applique à l'atterrissage ---
                if slow_falling {
                    entity.fall_distance = 0.0;
                } else if entity.base.on_ground {
                    if !was_on_ground && entity.fall_distance > FALL_DAMAGE_THRESHOLD {
                        let dmg = (entity.fall_distance - FALL_DAMAGE_THRESHOLD).ceil();
                        // Wagonnet à TNT : il explose à l'arrivée (`tnt_minecart.rs`) au lieu de se casser.
                        if dmg > 0.0
                            && entity.kind != MobKind::Chicken
                            && entity.kind != MobKind::TntMinecart
                        {
                            damage_requests.push((entity_id, dmg, DamageCause::Fall));
                        }
                    }
                    entity.fall_distance = 0.0;
                } else {
                    entity.fall_distance += (old_position[1] - entity.base.position[1]).max(0.0);
                }
            }

            if entity.kind == MobKind::ZombieHorse || entity.zombie_rider {
                let [x, _, z] = entity.base.position;
                let moving = (x - old_position[0]).hypot(z - old_position[2]) > 0.02;
                if entity.base.set_entity_flag(entity_flags::MOVING, moving) {
                    metadata_updates.push((
                        entity.base.entity_unique_id,
                        entity.base.metadata_delta_packet(&[0]),
                    ));
                }
            }

            // --- Sun-burning : morts-vivants brûlant en plein jour à découvert ---
            if entity.kind.burns_in_daylight() {
                let burning = is_day
                    && !feet_in_water
                    && sky_exposed(chunk_cache, entity.base.position, height);
                // Toggle du flag ONFIRE (broadcast SetActorData uniquement si changement).
                use mc_rs_proto::packets::player::entity_flags;
                if entity.base.set_entity_flag(entity_flags::ONFIRE, burning) {
                    metadata_updates.push((
                        entity.base.entity_unique_id,
                        entity.base.actor_data_packet(),
                    ));
                }
                if burning {
                    // 1 PV dès le premier tick au soleil, puis toutes les 20 ticks : sur BDS
                    // 1.26.66.1, le zombie invoqué en plein jour prend son premier point de feu
                    // dans le même paquet que son AddActor (survie-combat), puis un par seconde.
                    if entity.fire_tick.is_multiple_of(20) {
                        damage_requests.push((entity_id, 1.0, DamageCause::FireTick));
                    }
                    entity.fire_tick += 1;
                } else {
                    entity.fire_tick = 0;
                }
            }

            // --- Mouton tondu qui mange l'herbe → repousse sa laine (C3) ---
            if entity.kind == MobKind::Sheep && entity.sheared && !entity.baby && self.mob_griefing
            {
                let fx = entity.base.position[0].floor() as i32;
                let fy = entity.base.position[1].floor() as i32 - 1; // bloc sous les pieds
                let fz = entity.base.position[2].floor() as i32;
                if chunk_cache.get_block(fx, fy, fz) == BLOCKS.grass_block {
                    entity.eat_grass_timer += 1;
                    // ~5 s de broutage (100 ticks de jeu).
                    if entity.eat_grass_timer >= 100 {
                        entity.eat_grass_timer = 0;
                        chunk_cache.set_block(fx, fy, fz, BLOCKS.dirt);
                        block_changes.push(([fx, fy, fz], BLOCKS.dirt));
                        // Repousse la laine.
                        use mc_rs_proto::packets::player::entity_flags;
                        entity.sheared = false;
                        entity.base.set_entity_flag(entity_flags::SHEARED, false);
                        metadata_updates.push((
                            entity.base.entity_unique_id,
                            entity.base.actor_data_packet(),
                        ));
                    }
                } else {
                    entity.eat_grass_timer = 0;
                }
            }
        }

        // Mobs passagers : à leur siège (`entity_interact::mob_riding`).
        mob_riding::follow(self);
        for (horse, driver) in drivers {
            let Some(ai) = self.ai.get(&horse) else {
                continue;
            };
            let Some(rider) = self.entities.get_mut(&driver.runtime_id) else {
                continue;
            };
            if let Some(aim) = ai.memory.kinetic_look {
                mob_riding::aim_zombie_rider(rider, aim);
            }
            let breathing = rider.base.set_entity_flag(entity_flags::BREATHING, true);
            let using = rider
                .base
                .set_entity_flag(entity_flags::USING_ITEM, ai.memory.kinetic_using);
            let target = sync_target_key(&mut rider.base, ai.memory.target());
            let moving = rider.base.set_entity_flag(entity_flags::MOVING, false);
            if breathing || using || moving || target.is_some() {
                metadata_updates.push((
                    rider.base.entity_unique_id,
                    rider.base.metadata_delta_packet(&[0, 6]),
                ));
            }
        }

        // Abeilles : entrée dans la ruche (retirée du monde comme un mob qui disparaît), colère portée au groupe,
        // sorties de ruche.
        let mut bee_packets = Vec::new();
        self.apply_bee_requests(
            chunk_cache,
            bee_requests,
            &mut to_despawn,
            &mut block_changes,
            &mut bee_packets,
        );
        crate::mob_beehive::watch(self, chunk_cache, players);
        crate::mob_beehive::release(self, chunk_cache, players, is_day, &mut block_changes);

        // Retire les mobs despawnés (entité + composant IA) et les renvoie pour
        // que `main.rs` broadcast leur RemoveEntity.
        for id in to_despawn {
            if let Some(e) = self.remove(id) {
                despawned.push(e);
            }
        }

        // Les mobs qui se chevauchent se poussent (`mob_push`).
        self.push_entities(chunk_cache.dimension(), players);

        // Reproduction : apparie deux adultes en amour, de même espèce, proches.
        self.try_breed();

        // Sorts de l'évocateur, crocs et minuterie des vex.
        let mut spells = crate::mob_spells::SpellOutput::default();
        spells.packets.append(&mut bee_packets);
        self.tick_spells(chunk_cache, players, &mut spells);
        metadata_updates.append(&mut spells.metadata);
        damage_requests.append(&mut spells.damage);

        self.tick_cures(chunk_cache, &mut sounds);
        // Withers de cette dimension : charge, moitié de vie (`mob_wither`).
        let dimension = chunk_cache.dimension();
        let mut withers = crate::mob_wither::WitherOutput {
            viewer_packets: std::mem::take(&mut self.wither_packets),
            ..Default::default()
        };
        for mob in self
            .entities
            .values_mut()
            .filter(|m| m.kind == MobKind::Wither && m.base.dimension == dimension)
        {
            crate::mob_wither::tick(mob, &mut withers);
        }
        viewer_packets.append(&mut withers.viewer_packets);
        sounds.append(&mut withers.sounds);
        // Corps des mobs morts de cette dimension, retirés à la fin de l'animation de mort.
        let mut corpses_removed = Vec::new();
        let mut i = 0;
        while i < self.corpses.len() {
            let corpse = &mut self.corpses[i];
            if corpse.dimension == dimension {
                corpse.ticks = corpse.ticks.saturating_sub(1);
                if let Some(dying) = corpse.wither.as_mut() {
                    let (packet, sound) = dying.tick(corpse.ticks);
                    viewer_packets.push((
                        corpse.unique,
                        mc_rs_proto::packets::packet_id::SET_ACTOR_DATA,
                        packet,
                    ));
                    sounds.extend(sound.map(|bytes| (dimension, bytes)));
                }
                if corpse.ticks == 0 {
                    let corpse = self.corpses.swap_remove(i);
                    if let Some((kind, position, size)) = corpse.split {
                        self.split_slime(kind, position, size, corpse.dimension);
                    }
                    corpses_removed.push(corpse);
                    continue;
                }
            }
            i += 1;
        }

        // Dégâts de la taille pour les slimes (le petit slime ne blesse pas).
        attack_requests.retain_mut(|effect| match effect {
            AiEffect::Attack {
                attacker_runtime_id,
                damage,
                kinetic,
                ..
            } => {
                if let Some(d) = self
                    .entities
                    .get(attacker_runtime_id)
                    .and_then(MobEntity::size_attack)
                {
                    *damage = d;
                }
                *damage > 0.0 && kinetic.is_none_or(|hit| hit.clear(chunk_cache))
            }
            _ => true,
        });

        TickResult {
            attack_requests,
            despawned,
            corpses_removed,
            sounds,
            metadata_updates,
            damage_requests,
            block_changes,
            viewer_packets,
            dimension_packets: spells.packets,
            fang_hits: spells.hits,
            wither_explosions: withers.explosions,
            wither_block_breaks: withers.block_breaks,
        }
    }

    /// Cible de l'IA du mob `id` (riposte, sinon joueur vu).
    pub(crate) fn target_of(&self, id: u64) -> Option<u64> {
        self.ai.get(&id).and_then(|ai| ai.memory.target())
    }

    /// Donne au mob `id` la cible `target`, comme un coup reçu (`hurt_by_target`).
    pub(crate) fn set_aggro(&mut self, id: u64, target: u64) {
        if let Some(ai) = self.ai.get_mut(&id) {
            ai.memory.set_aggro(target, AGGRO_TICKS);
        }
    }

    /// Apparie deux adultes en mode amour, de même espèce, à portée → un bébé
    /// naît entre eux ; les deux parents passent en cooldown. Une paire/tick.
    fn try_breed(&mut self) {
        let lovers: Vec<(u64, MobKind, [f32; 3], u32)> = self
            .entities
            .values()
            .filter(|e| e.in_love > 0 && !e.baby && e.breed_cooldown == 0)
            .map(|e| {
                (
                    e.base.entity_runtime_id,
                    e.kind,
                    e.base.position,
                    e.mate_ticks,
                )
            })
            .collect();

        for i in 0..lovers.len() {
            for j in (i + 1)..lovers.len() {
                // Le parent dont l'attente est finie fait naître le petit chez lui.
                let (first, second) = if lovers[i].3 >= lovers[j].3 {
                    (lovers[i], lovers[j])
                } else {
                    (lovers[j], lovers[i])
                };
                let (id_a, kind_a, pos_a, ticks_a) = first;
                let (id_b, kind_b, pos_b, _) = second;
                if kind_a != kind_b || ticks_a < BREED_DELAY_TICKS {
                    continue;
                }
                let dx = (pos_a[0] - pos_b[0]) as f64;
                let dz = (pos_a[2] - pos_b[2]) as f64;
                if dx * dx + dz * dz > BREED_RANGE_SQ {
                    continue;
                }
                // Fin de l'amour et attente avant la prochaine reproduction.
                for id in [id_a, id_b] {
                    if let Some(e) = self.entities.get_mut(&id) {
                        e.in_love = 0;
                        e.breed_cooldown = BREED_COOLDOWN;
                        e.base.set_entity_flag(
                            mc_rs_proto::packets::player::entity_flags::IN_LOVE,
                            false,
                        );
                    }
                }
                // BDS : le petit apparaît au centre du bloc du parent qui le fait naître (trois relevés), et
                // l'expérience sur ce parent.
                let birthplace = pos_a.map(|v| v.floor() + 0.5);
                let mut baby = MobEntity::spawn_baby(kind_a, birthplace);
                crate::entity_interact::animals::inherit_from_parents(
                    &mut baby,
                    self.entities.get(&id_a),
                    self.entities.get(&id_b),
                );
                self.pending_births
                    .push((baby.base.entity_runtime_id, id_a, id_b));
                self.insert_with_ai(baby);
                return; // une seule reproduction par tick
            }
        }
    }
}

/// Les 3 × 3 chunks autour de `position` se lisent-ils sans chargement ([`ChunkCache::readable`]) ? Un mob ne lit
/// pas plus loin pendant son tick (physique, IA, téléportation de l'enderman à 16 blocs au plus).
pub(crate) fn neighbour_chunks_loaded(cache: &ChunkCache, position: [f32; 3]) -> bool {
    let (x, z) = (position[0].floor() as i32, position[2].floor() as i32);
    (-1..=1).all(|dx| (-1..=1).all(|dz| cache.readable(x + dx * 16, z + dz * 16)))
}

/// Le mob a-t-il les pieds dans l'eau ?
/// Bloc d'eau à cette position. Un chunk absent n'en a pas : le lire le générait dans la boucle principale
/// (40-PERFORMANCE.md).
fn in_water(cache: &ChunkCache, pos: [f32; 3]) -> bool {
    cache.peek_block(
        pos[0].floor() as i32,
        pos[1].floor() as i32,
        pos[2].floor() as i32,
    ) == Some(BLOCKS.water)
}

/// Le mob est-il exposé au ciel (aucun bloc opaque au-dessus, jusqu'à 64 blocs) ? Lu sans charger de chunk.
fn sky_exposed(cache: &ChunkCache, pos: [f32; 3], height: f32) -> bool {
    let x = pos[0].floor() as i32;
    let z = pos[2].floor() as i32;
    let head = (pos[1] + height).floor() as i32;
    !(1..=64).any(|dy| {
        cache
            .peek_block(x, head + dy, z)
            .is_some_and(is_supporting_block)
    })
}

/// Les blocs "non-solides" (passable par les items/mobs en chute).
/// Un item drop qui tombe dans un bambou / un massif de fleurs doit
/// continuer sa chute jusqu'au sol réel, pas se poser sur le bambou.
///
/// Source canonique : `.reference/Allay/data/resources/block_tags_custom.json`
/// (`minecraft:replaceable` + blocs sans collision comme bamboo/cactus/torches).
pub(crate) fn is_supporting_block(runtime_id: u32) -> bool {
    // Plantes, fluides, décorations : items passent à travers.
    let b = &*BLOCKS;
    if runtime_id == b.air
        || runtime_id == b.water
        || runtime_id == b.lava
        // Petites plantes
        || runtime_id == b.short_grass
        || runtime_id == b.tall_grass
        || runtime_id == b.fern
        || runtime_id == b.large_fern
        || runtime_id == b.dandelion
        || runtime_id == b.poppy
        || runtime_id == b.blue_orchid
        || runtime_id == b.allium
        || runtime_id == b.azure_bluet
        || runtime_id == b.oxeye_daisy
        || runtime_id == b.cornflower
        || runtime_id == b.waterlily
        || runtime_id == b.seagrass
        || runtime_id == b.brown_mushroom
        || runtime_id == b.red_mushroom
        || runtime_id == b.reeds
        // Bamboo + plants / décorations qui n'étaient pas exclues.
        || runtime_id == b.bamboo
        || runtime_id == b.deadbush
        || runtime_id == b.pumpkin
    {
        return false;
    }

    // Fallback : check par nom via block_attachment::is_solid_support.
    let name = b.name_for(runtime_id).unwrap_or("");
    crate::block_attachment::is_solid_support(name)
}

#[cfg(test)]
mod tests {
    use super::{
        is_supporting_block, should_despawn, DamageCause, MobEntity, MobEntityManager, MobKind,
    };
    use crate::item_registry;
    use crate::world::block_registry::BLOCKS;
    use crate::world::chunk_cache::ChunkCache;

    fn temp_cache(tag: &str) -> (ChunkCache, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("mc-rs-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Générateur "flat" : air au-dessus de la couche de surface basse, donc
        // y >= 64 est dégagé → collisions/step-up déterministes (on place nous-mêmes les blocs).
        (ChunkCache::new(&dir, 1, "flat"), dir)
    }

    /// Disparition selon `minecraft:despawn` de la définition vanilla.
    /// Compteur d'inactivité de BDS : remis à zéro près d'un joueur, disparition au hasard seulement après
    /// 30 s passées au-delà de 32 blocs, tout de suite au-delà de 44.
    #[test]
    fn despawn_waits_for_thirty_seconds_away_from_players() {
        use rand::SeedableRng;
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let far = 36.0_f64 * 36.0;
        let mut ticks = 0;
        // 29 s au loin, puis un passage à 20 blocs : le compteur repart de zéro.
        for _ in 0..29 * 20 {
            ticks += 1;
            assert!(!should_despawn(&mut ticks, far, &mut rng));
        }
        ticks += 1;
        assert!(!should_despawn(&mut ticks, 20.0 * 20.0, &mut rng));
        assert_eq!(ticks, 0);
        for _ in 0..30 * 20 - 1 {
            ticks += 1;
            assert!(!should_despawn(&mut ticks, far, &mut rng));
        }
        // Au-delà de 30 s : une chance sur 800 par tick, soit en moyenne 40 s.
        let mut waited = 0;
        loop {
            ticks += 1;
            waited += 1;
            if should_despawn(&mut ticks, far, &mut rng) {
                break;
            }
            assert!(waited < 20_000);
        }
        let mut ticks = 0;
        assert!(should_despawn(&mut ticks, 45.0 * 45.0, &mut rng));
    }

    #[test]
    fn despawn_follows_the_vanilla_definition() {
        for kind in [MobKind::Cow, MobKind::Sheep, MobKind::Zombie, MobKind::Bat] {
            assert!(kind.can_despawn(), "{kind:?}");
        }
        for kind in [MobKind::Villager, MobKind::IronGolem, MobKind::Wither] {
            assert!(!kind.can_despawn(), "{kind:?}");
        }
    }

    #[test]
    fn peaceful_despawns_monsters_without_a_death() {
        let (mut cache, dir) = temp_cache("peaceful-despawn");
        let mut mobs = MobEntityManager::new();
        let position = [8.0, 64.0, 8.0];
        for kind in [
            MobKind::Zombie,
            MobKind::ZombifiedPiglin,
            MobKind::Wither,
            MobKind::Pig,
            MobKind::Hoglin,
            MobKind::Shulker,
            MobKind::EnderDragon,
        ] {
            mobs.spawn(kind, position);
        }
        assert!(mobs.tick(&mut cache, &[], false).despawned.is_empty());

        mobs.difficulty = 0;
        let tick = mobs.tick(&mut cache, &[], false);
        assert_eq!(tick.despawned.len(), 3);
        assert_eq!(mobs.all().count(), 4);
        for kind in [MobKind::Zombie, MobKind::ZombifiedPiglin, MobKind::Wither] {
            assert!(tick.despawned.iter().any(|mob| mob.kind == kind));
        }
        assert!(mobs.corpses.is_empty());
        drop(cache);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn natural_phantom_keeps_its_position_for_the_first_broadcast() {
        let (mut cache, dir) = temp_cache("phantom-first-broadcast");
        let position = [8.0, -32.0, 8.0];
        for x in [-16, 0, 16] {
            for z in [-16, 0, 16] {
                cache.get_block(x, -32, z);
            }
        }
        let mut mobs = MobEntityManager::new();
        let phantom = MobEntity::spawn(MobKind::Phantom, position);
        let id = phantom.base.entity_runtime_id;
        mobs.insert(phantom);
        mobs.mark_natural(id, crate::mob_spawner::SpawnPlace::Surface);

        mobs.tick(&mut cache, &[], false);
        let phantom = mobs.get_mut(id).unwrap();
        assert_eq!(phantom.base.network_position(), position);
        assert_eq!(phantom.no_action_ticks, 0);

        mobs.tick(&mut cache, &[], false);
        assert_eq!(mobs.get_mut(id).unwrap().no_action_ticks, 1);
        drop(cache);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// AddActor d'un mob : les neuf attributs de BDS 1.26.66.1, dans son ordre, vitesses de la définition.
    #[test]
    fn add_actor_carries_the_bds_attributes() {
        let names = |m: &MobEntity| {
            m.base
                .attributes
                .iter()
                .map(|a| {
                    (
                        a.name.trim_start_matches("minecraft:").to_string(),
                        a.current,
                    )
                })
                .collect::<Vec<_>>()
        };
        let cow = MobEntity::spawn(MobKind::Cow, [0.0, 64.0, 0.0]);
        assert_eq!(
            names(&cow),
            [
                ("health", 10.0),
                ("movement", 0.25),
                ("underwater_movement", 0.02),
                ("lava_movement", 0.02),
                ("absorption", 0.0),
                ("luck", 0.0),
                ("friction_modifier", 1.0),
                ("bounciness", 0.0),
                ("air_drag_modifier", 1.0),
            ]
            .map(|(n, v)| (n.to_string(), v))
        );
        let drowned = MobEntity::spawn(MobKind::Drowned, [0.0, 64.0, 0.0]);
        assert_eq!(
            names(&drowned)[2],
            ("underwater_movement".to_string(), 0.06)
        );
        assert_eq!(names(&drowned)[1], ("movement".to_string(), 0.23));
    }

    /// Marche `ticks` ticks vers +X (vitesse du zombie), avec ou sans saut demandé.
    fn walk_east(cache: &mut ChunkCache, zombie: &mut MobEntity, ticks: u32, jump: bool) {
        let (width, height) = MobKind::Zombie.size();
        for _ in 0..ticks {
            let jump_now = jump && zombie.base.on_ground;
            crate::mob_physics::travel(
                cache,
                &mut zombie.base.position,
                &mut zombie.base.velocity,
                &mut zombie.base.on_ground,
                &mut zombie.motion,
                width,
                height,
                Some(crate::mob_physics::WalkIntent {
                    dir_x: 1.0,
                    dir_z: 0.0,
                    speed: MobKind::Zombie.movement_speed(),
                }),
                jump_now,
                false,
            );
        }
    }

    #[test]
    fn wall_blocks_horizontal_movement() {
        let (mut cache, dir) = temp_cache("mob-wall");
        // Mur de 2 blocs de haut en x=1, sol sous le zombie.
        cache.set_block(0, 63, 0, BLOCKS.stone);
        cache.set_block(1, 64, 0, BLOCKS.stone);
        cache.set_block(1, 65, 0, BLOCKS.stone);

        let mut zombie = MobEntity::spawn(MobKind::Zombie, [0.5, 64.0, 0.5]);
        zombie.base.on_ground = true;
        walk_east(&mut cache, &mut zombie, 40, false);

        // Bloqué contre le mur (demi-largeur 0,3), sans monter.
        assert!(
            (zombie.base.position[0] - 0.7).abs() < 1e-3,
            "contre le mur, x = {}",
            zombie.base.position[0]
        );
        assert!((zombie.base.position[1] - 64.0).abs() < 1e-6);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mob_takes_fall_damage_on_landing() {
        let (mut cache, dir) = temp_cache("mob-fall");
        cache.set_block(0, 64, 0, BLOCKS.stone); // bloc isolé en l'air (monde flat)

        let mut mobs = MobEntityManager::new();
        mobs.spawn(MobKind::Zombie, [0.5, 80.0, 0.5]); // chute de ~15 blocs

        let mut total_fall_dmg = 0.0;
        for _ in 0..200 {
            // is_day=false → pas de sun-burning : le seul dégât possible = la chute.
            let r = mobs.tick(&mut cache, &[], false);
            for (_, dmg, _) in r.damage_requests {
                total_fall_dmg += dmg;
            }
        }
        assert!(
            total_fall_dmg > 0.0,
            "le mob doit subir des dégâts de chute (got {total_fall_dmg})"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn neutral_mob_retaliates_when_hit() {
        use crate::ai::PlayerSnapshot;
        let (mut cache, dir) = temp_cache("mob-retaliate");
        // Sol solide sous le loup + le joueur (sinon le loup tombe → hors portée).
        for bx in -2..=2 {
            for bz in -2..=2 {
                cache.set_block(bx, 63, bz, BLOCKS.stone);
            }
        }
        let mut mobs = MobEntityManager::new();
        // Loup = profil Neutral (n'attaque pas spontanément).
        let wolf = mobs.spawn(MobKind::Wolf, [0.5, 64.0, 0.5]);
        let attacker_rid = 4242u64;
        let players = vec![PlayerSnapshot {
            runtime_id: attacker_rid,
            position: [1.0, 64.0, 0.5], // adjacent, à portée de mêlée
            gamemode: 0,
            alive: true,
            held_item: 0,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
        }];

        // Avant d'être frappé : le loup ne cible pas le joueur.
        let mut pre_attacks = 0;
        for _ in 0..60 {
            let r = mobs.tick(&mut cache, &players, false);
            pre_attacks += r.attack_requests.len();
        }
        assert_eq!(pre_attacks, 0, "un neutre n'attaque pas spontanément");

        // On le frappe (sans le tuer) → colère contre l'agresseur.
        mobs.apply_attack(
            wolf.base.entity_runtime_id,
            1.0,
            Some(attacker_rid),
            DamageCause::EntityAttack,
            None,
        );

        // Il doit désormais riposter : au moins une attaque visant l'agresseur.
        let mut retaliated = false;
        for _ in 0..300 {
            let r = mobs.tick(&mut cache, &players, false);
            if r.attack_requests.iter().any(|e| {
                matches!(e, crate::ai::AiEffect::Attack { target_runtime_id, .. } if *target_runtime_id == attacker_rid)
            }) {
                retaliated = true;
                break;
            }
        }
        assert!(
            retaliated,
            "le neutre frappé doit riposter contre son agresseur"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sterile_mobs_are_not_breedable() {
        // Vanilla : mulet (hybride), tatou et perroquet ne se reproduisent pas.
        assert!(!MobKind::Mule.is_breedable());
        assert!(!MobKind::Armadillo.is_breedable());
        assert!(!MobKind::Parrot.is_breedable());
        // Les vrais animaux d'élevage restent reproductibles.
        assert!(MobKind::Cow.is_breedable());
        assert!(MobKind::Pig.is_breedable());
        assert!(MobKind::Chicken.is_breedable());
    }

    #[test]
    fn cows_in_love_walk_to_each_other() {
        let (mut cache, dir) = temp_cache("mob-mate");
        let mut mobs = MobEntityManager::new();
        // Surface du monde plat : herbe en y = -61, on marche en y = -60.
        let a = mobs
            .spawn(MobKind::Cow, [0.5, -60.0, 0.5])
            .base
            .entity_runtime_id;
        let b = mobs
            .spawn(MobKind::Cow, [6.5, -60.0, 0.5])
            .base
            .entity_runtime_id;
        let wheat = crate::item_registry::network_id("minecraft:wheat").unwrap();
        for id in [a, b] {
            crate::entity_interact::animals::feed(mobs.get_mut(id).unwrap(), wheat).unwrap();
        }
        let before = mobs.all().count();
        let mut born = false;
        for _ in 0..2000 {
            let _ = mobs.tick(&mut cache, &[], false);
            if mobs.all().count() > before {
                born = true;
                break;
            }
        }
        assert!(
            born,
            "les deux vaches à 6 blocs doivent se rejoindre et faire un petit"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_fed_cows_breed_into_a_baby() {
        let (mut cache, dir) = temp_cache("mob-breed");
        let mut mobs = MobEntityManager::new();
        let a = mobs.spawn(MobKind::Cow, [0.5, 64.0, 0.5]);
        let b = mobs.spawn(MobKind::Cow, [1.5, 64.0, 0.5]); // à 1 bloc → à portée
        let wheat = crate::item_registry::network_id("minecraft:wheat").expect("blé existe");

        assert!(
            crate::entity_interact::animals::feed(
                mobs.get_mut(a.base.entity_runtime_id).unwrap(),
                wheat
            )
            .is_some(),
            "vache A nourrie"
        );
        assert!(
            crate::entity_interact::animals::feed(
                mobs.get_mut(b.base.entity_runtime_id).unwrap(),
                wheat
            )
            .is_some(),
            "vache B nourrie"
        );

        // Le petit naît 60 ticks après le début de la recherche du partenaire, comme chez BDS.
        let before = mobs.all().count();
        for _ in 1..super::BREED_DELAY_TICKS {
            let _ = mobs.tick(&mut cache, &[], false);
        }
        assert_eq!(mobs.all().count(), before, "pas encore de petit");
        let _ = mobs.tick(&mut cache, &[], false);
        assert_eq!(mobs.all().count(), before + 1, "un bébé doit naître");
        let baby = mobs
            .all()
            .find(|e| e.baby)
            .expect("le nouveau-né est un bébé");
        assert_eq!(
            baby.base.position[0].fract(),
            0.5,
            "au centre du bloc d'un parent"
        );

        // Nourrir un mob non reproductible (zombie) échoue.
        let z = mobs.spawn(MobKind::Zombie, [50.0, 64.0, 50.0]);
        assert!(
            !crate::entity_interact::animals::feed(
                mobs.get_mut(z.base.entity_runtime_id).unwrap(),
                wheat
            )
            .is_some(),
            "zombie non reproductible"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sheared_sheep_eats_grass_and_regrows_wool() {
        let (mut cache, dir) = temp_cache("sheep-grass");
        cache.set_block(0, 64, 0, BLOCKS.grass_block); // bloc d'herbe sous le mouton

        let mut mobs = MobEntityManager::new();
        let s = mobs.spawn(MobKind::Sheep, [0.5, 65.0, 0.5]);
        let id = s.base.entity_runtime_id;

        // Tonte : 1re fois OK, 2e fois refusée (déjà tondu).
        assert!(
            crate::entity_interact::animals::shear(mobs.get_mut(id).unwrap()).is_some(),
            "tonte réussie"
        );
        assert!(
            crate::entity_interact::animals::shear(mobs.get_mut(id).unwrap()).is_none(),
            "déjà tondu"
        );

        // En broutant l'herbe, il finit par la manger et regagne sa laine.
        // Le broutage dure 100 ticks de jeu.
        let mut ate = false;
        for _ in 0..600 {
            let r = mobs.tick(&mut cache, &[], false);
            if !r.block_changes.is_empty() {
                ate = true;
            }
        }
        assert!(ate, "le mouton tondu doit manger l'herbe");
        assert_eq!(cache.get_block(0, 64, 0), BLOCKS.dirt, "grass_block → dirt");
        assert!(
            mobs.all()
                .find(|e| e.base.entity_runtime_id == id)
                .map(|e| !e.sheared)
                .unwrap_or(false),
            "la laine a repoussé (plus tondu)"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn skeleton_horse_foal_takes_its_own_box() {
        use mc_rs_proto::packets::player::MetadataValue;
        // AddActor d'un petit cheval squelette de BDS 1.26.70.3 : échelle 0,5, boîte 1,96 × 2,24.
        let foal = MobEntity::spawn_baby(MobKind::SkeletonHorse, [0.5, 64.0, 0.5]);
        let get = |k: u32| {
            foal.base
                .metadata
                .iter()
                .find(|(key, _, _)| *key == k)
                .map(|e| e.2.clone())
        };
        assert_eq!(get(38), Some(MetadataValue::Float(0.5)));
        assert_eq!(get(53), Some(MetadataValue::Float(1.96)));
        assert_eq!(get(54), Some(MetadataValue::Float(2.24)));
    }

    #[test]
    fn sulfur_cube_leaves_two_small_cubes() {
        use mc_rs_proto::packets::player::entity_flags;
        let (mut cache, dir) = temp_cache("sulfur-split");
        let mut mobs = MobEntityManager::new();
        let cube = mobs.spawn_slime(MobKind::SulfurCube, [4.5, -60.0, 0.5], 2);
        assert_eq!(cube.box_size(), (0.98, 0.98));
        assert!(!cube.base.has_entity_flag(entity_flags::BABY));
        let id = cube.base.entity_runtime_id;
        let _ = mobs.apply_attack(id, 100.0, None, DamageCause::EntityAttack, None);
        for _ in 0..super::CORPSE_TICKS {
            mobs.tick(&mut cache, &[], true);
        }
        // BDS 1.26.70.3 : deux petits (variante 1, BABY, 4 PV, boîte 0,49) au retrait du corps.
        let children: Vec<_> = mobs.all().collect();
        assert_eq!(children.len(), 2);
        for child in &children {
            assert_eq!(child.slime_size, 1);
            assert_eq!(child.health(), 4.0);
            assert_eq!(child.box_size(), (0.49, 0.49));
            assert!(child.base.has_entity_flag(entity_flags::BABY));
            assert_eq!(child.base.position, [4.5, -59.5, 0.5]);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn slime_splits_into_children_on_death() {
        let (mut cache, dir) = temp_cache("slime-split");
        let mut mobs = MobEntityManager::new();
        let big = mobs.spawn_slime(MobKind::Slime, [0.3, 64.0, -2.7], 4);
        assert_eq!(big.box_size(), (2.08, 2.08));
        assert_eq!(big.size_attack(), Some(4.0));
        let id = big.base.entity_runtime_id;
        let death = mobs
            .apply_attack(id, 100.0, None, DamageCause::EntityAttack, None)
            .unwrap();
        assert!(
            death.drops.is_empty(),
            "seul le petit slime lâche des boules de slime"
        );
        // BDS : les enfants apparaissent au retrait du corps, 2 à 4, au centre du bloc de la mort.
        for _ in 0..super::CORPSE_TICKS - 1 {
            mobs.tick(&mut cache, &[], true);
        }
        assert_eq!(mobs.all().count(), 0);
        mobs.tick(&mut cache, &[], true);
        let children: Vec<_> = mobs.all().collect();
        assert!((2..=4).contains(&children.len()));
        for child in &children {
            assert_eq!(child.slime_size, 2);
            assert_eq!(child.base.position, [0.5, 64.5, -2.5]);
            assert_eq!(child.health(), 4.0);
        }
        // Un petit slime (taille 1) ne se divise pas.
        let small = mobs.spawn_slime(MobKind::Slime, [50.0, 64.0, 50.0], 1);
        assert_eq!(small.size_attack(), Some(0.0));
        let before = mobs.all().count();
        let _ = mobs.apply_attack(
            small.base.entity_runtime_id,
            100.0,
            None,
            DamageCause::EntityAttack,
            None,
        );
        for _ in 0..super::CORPSE_TICKS {
            mobs.tick(&mut cache, &[], true);
        }
        assert_eq!(
            mobs.all().count(),
            before - 1,
            "le petit slime ne se divise pas"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn enderman_teleports_when_hurt() {
        let (mut cache, dir) = temp_cache("enderman-tp");
        // Plateau de pierre autour de l'origine (cibles de téléportation valides).
        for x in -16..=16 {
            for z in -16..=16 {
                cache.set_block(x, 64, z, BLOCKS.stone);
            }
        }
        let mut mobs = MobEntityManager::new();
        let e = mobs.spawn(MobKind::Enderman, [0.5, 65.0, 0.5]);
        let id = e.base.entity_runtime_id;

        // Un saut > 3 blocs en un seul tick ne peut venir que de la téléportation
        // (l'errance déplace < 1 bloc/tick). Le délai d'invulnérabilité est levé avant chaque coup,
        // qui demande donc une téléportation. Sur ce plateau, une destination tirée est valable dès qu'elle tombe au
        // niveau du plateau ou au-dessus (17 chances sur 33), donc les 64 essais d'un coup échouent
        // avec une probabilité sous 1e-18 ; le saut retenu tombe à moins de 3 blocs dans 2,6 % des
        // cas (disque de rayon 3 dans un carré de 33). Huit coups ratent tous avec une probabilité
        // sous 3e-13 : le test ne dépend plus du tirage.
        let mut prev = e.base.position;
        let mut teleported = false;
        'hits: for _ in 0..8 {
            mobs.end_attack_cooldown(id);
            let _ = mobs.apply_attack(id, 1.0, None, DamageCause::EntityAttack, None); // PV 40 → survit
            for _ in 0..5 {
                let _ = mobs.tick(&mut cache, &[], false);
                let p = mobs
                    .all()
                    .find(|m| m.base.entity_runtime_id == id)
                    .unwrap()
                    .base
                    .position;
                let d = ((p[0] - prev[0]).powi(2) + (p[2] - prev[2]).powi(2)).sqrt();
                if d > 3.0 {
                    teleported = true;
                    break 'hits;
                }
                prev = p;
            }
        }
        assert!(teleported, "l'enderman blessé doit se téléporter");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn aquatic_mob_swims_without_sinking() {
        let (mut cache, dir) = temp_cache("squid-swim");
        // Grande poche d'eau pour que le squid y reste pendant le test.
        for x in -6..=6 {
            for z in -6..=6 {
                for y in 54..=70 {
                    cache.set_block(x, y, z, BLOCKS.water);
                }
            }
        }
        let mut mobs = MobEntityManager::new();
        let s = mobs.spawn(MobKind::Squid, [0.5, 65.0, 0.5]);
        let id = s.base.entity_runtime_id;

        for _ in 0..20 {
            let _ = mobs.tick(&mut cache, &[], false);
        }
        let y = mobs
            .all()
            .find(|m| m.base.entity_runtime_id == id)
            .unwrap()
            .base
            .position[1];
        // Nage : ne coule pas hors de l'eau (gravité désactivée dans l'eau) et ne
        // sort pas par la surface.
        assert!(y > 54.0 && y <= 71.0, "le squid reste dans l'eau (y={y})");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Un bloc plein se franchit en sautant (BDS : un zombie ne monte pas une marche d'un bloc sans
    /// sauter) ; sans saut, il reste en bas.
    #[test]
    fn climbs_a_block_by_jumping() {
        let (mut cache, dir) = temp_cache("mob-step");
        cache.set_block(0, 63, 0, BLOCKS.stone);
        for x in 1..8 {
            cache.set_block(x, 64, 0, BLOCKS.stone);
        }

        let mut zombie = MobEntity::spawn(MobKind::Zombie, [0.5, 64.0, 0.5]);
        zombie.base.on_ground = true;
        walk_east(&mut cache, &mut zombie, 30, false);
        assert!(
            (zombie.base.position[1] - 64.0).abs() < 1e-6,
            "sans saut, reste en bas"
        );

        // Un saut, puis la marche reprend sur la marche.
        walk_east(&mut cache, &mut zombie, 1, true);
        walk_east(&mut cache, &mut zombie, 20, false);
        assert!(
            (zombie.base.position[1] - 65.0).abs() < 1e-3,
            "a sauté sur la marche, y = {}",
            zombie.base.position[1]
        );
        assert!(zombie.base.position[0] > 1.0, "a avancé sur la marche");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_mob_names() {
        assert_eq!(MobKind::parse("zombie"), Some(MobKind::Zombie));
        assert_eq!(MobKind::parse("minecraft:cow"), Some(MobKind::Cow));
        assert_eq!(MobKind::parse("husk"), Some(MobKind::Husk));
        assert_eq!(MobKind::parse("minecraft:stray"), Some(MobKind::Stray));
        assert_eq!(MobKind::parse("unknown"), None);
    }

    #[test]
    fn roster_is_consistent() {
        use super::{AiProfile, MobCategory};
        for &k in MobKind::ALL {
            // parse(selector) round-trip.
            assert_eq!(
                MobKind::parse(k.selector_type()),
                Some(k),
                "round-trip {k:?}"
            );
            // actor_type est namespacé.
            assert!(k.actor_type().starts_with("minecraft:"), "id {k:?}");
            // hitbox positive.
            let (w, h) = k.size();
            assert!(w > 0.0 && h > 0.0, "taille {k:?}");
            // cohérence catégorie ↔ profil.
            match k.category() {
                // L'enderman compte parmi les monstres pour l'apparition, mais reste neutre (BDS).
                MobCategory::Hostile if k == MobKind::Enderman => {
                    assert!(matches!(k.ai_profile(), AiProfile::Neutral))
                }
                MobCategory::Hostile => assert!(
                    matches!(
                        k.ai_profile(),
                        AiProfile::Melee
                            | AiProfile::Bow
                            | AiProfile::CreeperSwell
                            | AiProfile::FlyingShooter
                            | AiProfile::FlyingMelee
                            | AiProfile::Creaking
                            | AiProfile::Dragon
                            | AiProfile::GuardianLaser
                            | AiProfile::Spellcaster
                    ),
                    "hostile {k:?} doit avoir un profil de combat"
                ),
                MobCategory::Passive => assert!(
                    matches!(k.ai_profile(), AiProfile::Passive | AiProfile::Flying),
                    "passif {k:?}"
                ),
                MobCategory::Neutral => assert!(
                    matches!(k.ai_profile(), AiProfile::Neutral | AiProfile::Flying),
                    "neutre {k:?}"
                ),
                MobCategory::Object => {
                    assert!(matches!(k.ai_profile(), AiProfile::Inert), "objet {k:?}")
                }
            }
        }
        assert!(MobKind::ALL.len() >= 40, "roster conséquent");
    }

    #[test]
    fn namespaced_types_and_short_types_share_selector_space() {
        assert!(is_supporting_block(BLOCKS.stone));
        assert!(!is_supporting_block(BLOCKS.air));
        assert!(!is_supporting_block(BLOCKS.short_grass));
    }

    /// Un mob dont les chunks voisins ne sont pas en mémoire ne fait rien et ne charge rien (cache avec workers,
    /// comme au serveur) ; une fois les 3 × 3 chunks chargés par les workers, il tombe.
    #[test]
    fn mob_without_loaded_neighbours_waits_without_loading() {
        let worlds = crate::world::worlds::Worlds::from_shared_storage(None, 42, "flat");
        worlds.start_chunk_workers(1);
        let cache = worlds.overworld();
        let mut mobs = MobEntityManager::new();
        let entity_id = mobs
            .spawn(MobKind::Zombie, [0.5, 70.0, 0.5])
            .base
            .entity_runtime_id;
        let height = |mobs: &MobEntityManager| {
            mobs.all()
                .find(|e| e.base.entity_runtime_id == entity_id)
                .map(|e| e.base.position[1])
                .unwrap()
        };
        for _ in 0..20 {
            let _ = mobs.tick(&mut cache.lock().unwrap(), &[], false);
        }
        assert_eq!(height(&mobs), 70.0, "mob figé hors de la zone simulée");
        assert_eq!(
            cache.lock().unwrap().cached_count(),
            0,
            "aucun chunk chargé"
        );

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            let mut guard = cache.lock().unwrap();
            let mut ready = true;
            for cx in -1..=1 {
                for cz in -1..=1 {
                    ready &= guard.request_chunk(cx, cz, 0);
                }
            }
            if ready {
                break;
            }
            drop(guard);
            assert!(
                std::time::Instant::now() < deadline,
                "chunks jamais chargés"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        for _ in 0..20 {
            let _ = mobs.tick(&mut cache.lock().unwrap(), &[], false);
        }
        assert!(
            height(&mobs) < 70.0,
            "le mob tombe une fois ses voisins chargés"
        );
        assert_eq!(
            cache.lock().unwrap().cached_count(),
            9,
            "rien chargé de plus"
        );
    }

    #[test]
    fn mobs_fall_until_they_reach_the_ground() {
        let test_dir =
            std::env::temp_dir().join(format!("mc-rs-mob-physics-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&test_dir);
        // Monde "flat" : air au-dessus de la surface basse, donc le bloc de pierre
        // posé à (0,64,0) est isolé en l'air → l'IA de roam ne trouve aucun sol
        // alentour (pas de chemin) et le mob tombe en ligne droite, sans errer.
        let mut cache = ChunkCache::new(&test_dir, 42, "flat");
        cache.set_block(0, 64, 0, BLOCKS.stone);

        let mut mobs = MobEntityManager::new();
        let entity = mobs.spawn(MobKind::Zombie, [0.5, 70.0, 0.5]);
        let entity_id = entity.base.entity_runtime_id;

        for _ in 0..200 {
            let _ = mobs.tick(&mut cache, &[], false);
        }

        let settled = mobs
            .all()
            .find(|entity| entity.base.entity_runtime_id == entity_id)
            .expect("entity exists");
        assert!(
            settled.base.position[1] < 70.0,
            "expected zombie to fall, got {}",
            settled.base.position[1]
        );
        assert!(settled.base.on_ground, "posé au sol");
        let support_y = (settled.base.position[1] - 0.01).floor() as i32;
        let (mob_x, mob_z) = (
            settled.base.position[0].floor() as i32,
            settled.base.position[2].floor() as i32,
        );
        assert!(
            is_supporting_block(cache.get_block(mob_x, support_y, mob_z)),
            "expected zombie to settle on a supporting block"
        );
        let _ = std::fs::remove_dir_all(&test_dir);
    }

    #[test]
    fn attacking_a_mob_updates_health_and_can_remove_it() {
        let mut mobs = MobEntityManager::new();
        let zombie = mobs.spawn(MobKind::Zombie, [0.5, 70.0, 0.5]);

        let first_hit = mobs
            .apply_attack(
                zombie.base.entity_runtime_id,
                4.0,
                None,
                DamageCause::EntityAttack,
                None,
            )
            .expect("mob should exist");
        assert!(first_hit.update_attributes_packet.is_some());
        assert!(!first_hit.died);

        // Armure naturelle de 2 : 3,936 PV par coup, mort au sixième.
        for _ in 0..5 {
            mobs.end_attack_cooldown(zombie.base.entity_runtime_id);
            let _ = mobs.apply_attack(
                zombie.base.entity_runtime_id,
                4.0,
                None,
                DamageCause::EntityAttack,
                None,
            );
        }

        assert!(mobs
            .all()
            .all(|entity| entity.base.entity_runtime_id != zombie.base.entity_runtime_id));
    }

    #[test]
    fn struck_zombie_is_knocked_back_while_chasing() {
        let (mut cache, dir) = temp_cache("mob-knockback-chase");
        for x in -6..=6 {
            for z in -6..=6 {
                cache.set_block(x, 63, z, BLOCKS.stone);
            }
        }
        let mut mobs = MobEntityManager::new();
        let id = mobs
            .spawn(MobKind::Zombie, [3.5, 64.0, 0.5])
            .base
            .entity_runtime_id;
        let players = vec![crate::ai::PlayerSnapshot {
            runtime_id: 77,
            position: [0.5, 64.0, 0.5],
            gamemode: 0,
            alive: true,
            held_item: 0,
            look_dir: [1.0, 0.0, 0.0],
            mob: false,
        }];
        for _ in 0..20 {
            mobs.tick(&mut cache, &players, true);
        }
        let x = |m: &MobEntityManager| m.get(id).map(|e| e.base.position[0]).expect("zombie");
        let before = x(&mobs);
        mobs.apply_attack(id, 6.0, Some(77), DamageCause::EntityAttack, Some(0));
        mobs.apply_knockback(id, [0.5, 64.0, 0.5], 0.4);
        let mut far = before;
        for _ in 0..10 {
            mobs.tick(&mut cache, &players, true);
            far = far.max(x(&mobs));
        }
        assert!(far > before + 0.3, "recul : {before} -> {far}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Un zombie vise et frappe le villageois proche, sans joueur dans le monde (`ai::species::villager_target`).
    #[test]
    fn zombie_hunts_a_villager() {
        let (mut cache, dir) = temp_cache("zombie-hunts-villager");
        for x in -6..=6 {
            for z in -6..=6 {
                cache.set_block(x, 63, z, BLOCKS.stone);
            }
        }
        let mut mobs = MobEntityManager::new();
        mobs.spawn(MobKind::Zombie, [3.5, 64.0, 0.5]);
        let villager = mobs
            .spawn(MobKind::Villager, [0.5, 64.0, 0.5])
            .base
            .entity_runtime_id;
        let struck = (0..200).any(|_| {
            mobs.tick(&mut cache, &[], false)
                .attack_requests
                .iter()
                .any(|e| matches!(e, crate::ai::AiEffect::Attack { target_runtime_id, .. } if *target_runtime_id == villager))
        });
        assert!(struck, "le zombie n'a pas frappé le villageois");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Son `mob.warning` au tick qui suit la prise de cible, une seule fois (BDS 1.26.66.1).
    #[test]
    fn zombie_warns_one_tick_after_taking_its_target() {
        let (mut cache, dir) = temp_cache("mob-warning");
        for x in -6..=6 {
            for z in -6..=6 {
                cache.set_block(x, 63, z, BLOCKS.stone);
            }
        }
        let mut mobs = MobEntityManager::new();
        let id = mobs
            .spawn(MobKind::Zombie, [4.5, 64.0, 0.5])
            .base
            .entity_runtime_id;
        let players = vec![crate::ai::PlayerSnapshot {
            runtime_id: 77,
            position: [0.5, 64.0, 0.5],
            gamemode: 0,
            alive: true,
            held_item: 0,
            look_dir: [1.0, 0.0, 0.0],
            mob: false,
        }];
        let warning = |bytes: &[u8]| {
            bytes
                .windows(b"mob.warning".len())
                .any(|w| w == b"mob.warning")
        };
        let mut target_tick = None;
        let mut warnings = Vec::new();
        for tick in 0..60 {
            let result = mobs.tick(&mut cache, &players, true);
            warnings.extend(
                result
                    .sounds
                    .iter()
                    .filter(|(_, bytes)| warning(bytes))
                    .map(|_| tick),
            );
            if target_tick.is_none()
                && mobs
                    .get(id)
                    .is_some_and(|e| super::target_key(&e.base) != 0)
            {
                target_tick = Some(tick);
            }
        }
        let target_tick = target_tick.expect("cible prise");
        assert_eq!(warnings, vec![target_tick + 1]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn passive_mobs_do_not_show_a_target() {
        let mut memory = crate::ai::memory::Memory::new(0.25);
        memory.nearest_player = Some(5);
        assert_eq!(super::shown_target(MobKind::Cow, &memory), None);
        assert_eq!(super::shown_target(MobKind::Zombie, &memory), Some(Some(5)));
        assert_eq!(super::shown_target(MobKind::IronGolem, &memory), Some(None));
    }

    #[test]
    fn creeper_fuse_metadata_follows_bds() {
        use mc_rs_proto::packets::player::{entity_flags, MetadataValue};
        let mut creeper = MobEntity::spawn(MobKind::Creeper, [0.0, 64.0, 0.0]);
        let first = super::sync_fuse(&mut creeper.base, Some(29)).expect("amorçage envoyé");
        let flags = creeper
            .base
            .metadata
            .iter()
            .find(|(k, _, _)| *k == 0)
            .unwrap();
        assert!(matches!(flags.2, MetadataValue::Long(f) if f & entity_flags::IGNITED != 0));
        let next = super::sync_fuse(&mut creeper.base, Some(28)).expect("mèche envoyée");
        // Le premier paquet porte drapeaux et mèche, les suivants la mèche seule.
        assert!(first.len() > next.len());
        assert!(super::sync_fuse(&mut creeper.base, Some(28)).is_none());
        assert!(super::sync_fuse(&mut creeper.base, None).is_some());
        assert!(super::sync_fuse(&mut creeper.base, None).is_none());
    }

    /// Feu transmis par un zombie en feu (BDS : rien en facile, 2 s en normal et en difficile).
    #[test]
    fn burning_zombie_sets_the_player_on_fire_from_normal_difficulty() {
        use mc_rs_proto::packets::player::entity_flags;
        let mut mgr = MobEntityManager::new();
        let zombie = mgr
            .spawn(MobKind::Zombie, [0.0, 64.0, 0.0])
            .base
            .entity_runtime_id;
        let skeleton = mgr
            .spawn(MobKind::Skeleton, [2.0, 64.0, 0.0])
            .base
            .entity_runtime_id;
        assert_eq!(
            mgr.fire_spread_seconds(zombie, 3),
            None,
            "zombie qui ne brûle pas"
        );
        for id in [zombie, skeleton] {
            mgr.get_mut(id)
                .unwrap()
                .base
                .set_entity_flag(entity_flags::ONFIRE, true);
        }
        assert_eq!(mgr.fire_spread_seconds(zombie, 1), None);
        assert_eq!(mgr.fire_spread_seconds(zombie, 2), Some(2));
        assert_eq!(mgr.fire_spread_seconds(zombie, 3), Some(2));
        assert_eq!(mgr.fire_spread_seconds(skeleton, 3), None);
    }

    /// Armure naturelle relevée sur BDS (`armor.json`).
    #[test]
    fn spider_target_sets_key_then_angry_flag() {
        use super::{sync_target, MobEntity};
        use mc_rs_proto::packets::player::entity_flags;
        let mut base = MobEntity::spawn(MobKind::Spider, [0.0, 0.0, 0.0]).base;
        assert!(sync_target(&mut base, Some(7)).is_some());
        assert!(!base.has_entity_flag(entity_flags::ANGRY));
        assert!(sync_target(&mut base, Some(7)).is_some());
        assert!(base.has_entity_flag(entity_flags::ANGRY));
        assert!(sync_target(&mut base, Some(7)).is_none());
    }

    #[test]
    fn spiders_are_neutral_in_light_and_climb() {
        for kind in [MobKind::Spider, MobKind::CaveSpider] {
            assert_eq!(kind.hostile_below_brightness(), Some(0.49));
            assert!(kind.can_climb());
        }
        assert!(!MobKind::Zombie.can_climb());
        assert_eq!(MobKind::Zombie.hostile_below_brightness(), None);
    }

    #[test]
    fn natural_armor_matches_bds() {
        use super::natural_armor;
        for kind in [
            MobKind::Zombie,
            MobKind::Husk,
            MobKind::Drowned,
            MobKind::ZombieVillager,
            MobKind::ZombifiedPiglin,
        ] {
            assert_eq!(natural_armor(kind, 0), 2, "{kind:?}");
        }
        assert_eq!(natural_armor(MobKind::MagmaCube, 1), 3);
        assert_eq!(natural_armor(MobKind::MagmaCube, 4), 12);
        for kind in [
            MobKind::Slime,
            MobKind::Skeleton,
            MobKind::IronGolem,
            MobKind::Cow,
        ] {
            assert_eq!(natural_armor(kind, 4), 0, "{kind:?}");
        }
        // Coup de poing (1) sur un cube de magma de taille 4 : 0,54 relevé.
        assert!((crate::armor::armor_reduction(1.0, 12.0, 0.0) - 0.54).abs() < 1e-4);
    }

    #[test]
    fn hits_during_the_cooldown_follow_pmmp() {
        let mut mobs = MobEntityManager::new();
        let id = mobs
            .spawn(MobKind::Zombie, [0.5, 70.0, 0.5])
            .base
            .entity_runtime_id;
        let health = |mobs: &MobEntityManager| {
            mobs.get(id)
                .and_then(|m| {
                    m.base
                        .attributes
                        .iter()
                        .find(|a| a.name == "minecraft:health")
                })
                .map(|a| a.current)
                .expect("zombie")
        };
        assert!(mobs
            .apply_attack(id, 7.0, None, DamageCause::Magic, None)
            .is_some());
        assert_eq!(health(&mobs), 13.0);
        // Un tick plus tard, même coup pendant le délai : annulé, pas de recul.
        if let Some(m) = mobs.entities.get_mut(&id) {
            m.attack_time -= 1;
        }
        assert!(mobs
            .apply_attack(id, 7.0, None, DamageCause::Magic, None)
            .is_none());
        let before = mobs.get(id).map(|m| m.base.velocity).expect("zombie");
        mobs.apply_knockback(id, [3.0, 70.0, 0.5], 0.4);
        assert_eq!(mobs.get(id).map(|m| m.base.velocity), Some(before));
        // Coup plus fort : seule la différence passe.
        assert!(mobs
            .apply_attack(id, 9.0, None, DamageCause::Magic, None)
            .is_some());
        assert_eq!(health(&mobs), 11.0);
        // Délai écoulé : le coup porte en entier.
        mobs.end_attack_cooldown(id);
        assert!(mobs
            .apply_attack(id, 7.0, None, DamageCause::Magic, None)
            .is_some());
        assert_eq!(health(&mobs), 4.0);
    }

    #[test]
    fn killing_a_mob_returns_position_and_loot() {
        // La cow utilise maintenant la loot_table vanilla (bedrock-samples)
        // avec set_count(0..2) pour leather + beef → drops aléatoires 0..4
        // items. On retry jusqu'à obtenir un drop pour avoir un test stable
        // qui valide le contrat API (kill → drops + position).
        let beef_id = item_registry::required_item_id("minecraft:beef");
        let leather_id = item_registry::required_item_id("minecraft:leather");

        for _ in 0..30 {
            let mut mobs = MobEntityManager::new();
            let cow = mobs.spawn(MobKind::Cow, [4.5, 70.0, -2.5]);
            let mut last_result = None;
            for _ in 0..3 {
                mobs.end_attack_cooldown(cow.base.entity_runtime_id);
                last_result = mobs.apply_attack(
                    cow.base.entity_runtime_id,
                    4.0,
                    None,
                    DamageCause::EntityAttack,
                    None,
                );
            }
            let result = last_result.expect("expected kill result");
            assert!(result.died);
            assert_eq!(result.death_position, Some([4.5, 70.0, -2.5]));
            // Si la roll donne au moins 1 drop d'un type vanilla cow → succès.
            if result
                .drops
                .iter()
                .any(|item| item.id == beef_id || item.id == leather_id)
            {
                return;
            }
        }
        panic!("after 30 cow kills, never got beef or leather drop — loot table issue");
    }
}

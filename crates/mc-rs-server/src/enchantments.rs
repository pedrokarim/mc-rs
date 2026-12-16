//! Enchantements : identifiants réseau (PMMP `EnchantmentIdMap`), niveaux, poids, puissances requises à la table
//! d'enchantement, objets auxquels ils s'appliquent et incompatibilités.
//!
//! Les 23 enchantements de PMMP reprennent ses valeurs (`VanillaEnchantmentsInputs`, `AvailableEnchantmentRegistry`,
//! `ItemEnchantmentTagRegistry`), dans son ordre d'enregistrement, qui compte pour le tirage pondéré de la table.
//! Les autres, absents de PMMP, viennent de dragonfly (`server/item/enchantment`) et d'Allay
//! (`EnchantmentXxxType`), et suivent dans l'ordre des identifiants.

use mc_rs_nbt::{tag::NbtCompound, NbtTag};
use mc_rs_proto::packets::player::ItemStack;

/// Identifiants réseau Bedrock (`EnchantmentIds`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum EnchantmentKind {
    Protection = 0,
    FireProtection = 1,
    FeatherFalling = 2,
    BlastProtection = 3,
    ProjectileProtection = 4,
    Thorns = 5,
    Respiration = 6,
    DepthStrider = 7,
    AquaAffinity = 8,
    Sharpness = 9,
    Smite = 10,
    BaneOfArthropods = 11,
    Knockback = 12,
    FireAspect = 13,
    Looting = 14,
    Efficiency = 15,
    SilkTouch = 16,
    Unbreaking = 17,
    Fortune = 18,
    Power = 19,
    Punch = 20,
    Flame = 21,
    Infinity = 22,
    LuckOfTheSea = 23,
    Lure = 24,
    FrostWalker = 25,
    Mending = 26,
    BindingCurse = 27,
    VanishingCurse = 28,
    Impaling = 29,
    Riptide = 30,
    Loyalty = 31,
    Channeling = 32,
    Multishot = 33,
    Piercing = 34,
    QuickCharge = 35,
    SoulSpeed = 36,
    SwiftSneak = 37,
    WindBurst = 38,
    Density = 39,
    Breach = 40,
    Lunge = 41,
}

use EnchantmentKind as E;

/// Tous les enchantements, par identifiant.
pub const ALL: [EnchantmentKind; 42] = [
    E::Protection,
    E::FireProtection,
    E::FeatherFalling,
    E::BlastProtection,
    E::ProjectileProtection,
    E::Thorns,
    E::Respiration,
    E::DepthStrider,
    E::AquaAffinity,
    E::Sharpness,
    E::Smite,
    E::BaneOfArthropods,
    E::Knockback,
    E::FireAspect,
    E::Looting,
    E::Efficiency,
    E::SilkTouch,
    E::Unbreaking,
    E::Fortune,
    E::Power,
    E::Punch,
    E::Flame,
    E::Infinity,
    E::LuckOfTheSea,
    E::Lure,
    E::FrostWalker,
    E::Mending,
    E::BindingCurse,
    E::VanishingCurse,
    E::Impaling,
    E::Riptide,
    E::Loyalty,
    E::Channeling,
    E::Multishot,
    E::Piercing,
    E::QuickCharge,
    E::SoulSpeed,
    E::SwiftSneak,
    E::WindBurst,
    E::Density,
    E::Breach,
    E::Lunge,
];

/// Ordre de parcours de la table d'enchantement : celui de PMMP `AvailableEnchantmentRegistry`, puis les
/// enchantements que PMMP n'a pas, par identifiant.
pub const TABLE_ORDER: [EnchantmentKind; 42] = [
    E::Protection,
    E::FireProtection,
    E::FeatherFalling,
    E::BlastProtection,
    E::ProjectileProtection,
    E::Thorns,
    E::Respiration,
    E::AquaAffinity,
    E::FrostWalker,
    E::Sharpness,
    E::Knockback,
    E::FireAspect,
    E::Efficiency,
    E::Fortune,
    E::SilkTouch,
    E::Unbreaking,
    E::Power,
    E::Punch,
    E::Flame,
    E::Infinity,
    E::Mending,
    E::VanishingCurse,
    E::SwiftSneak,
    E::DepthStrider,
    E::Smite,
    E::BaneOfArthropods,
    E::Looting,
    E::LuckOfTheSea,
    E::Lure,
    E::BindingCurse,
    E::Impaling,
    E::Riptide,
    E::Loyalty,
    E::Channeling,
    E::Multishot,
    E::Piercing,
    E::QuickCharge,
    E::SoulSpeed,
    E::WindBurst,
    E::Density,
    E::Breach,
    E::Lunge,
];

/// Familles d'objets enchantables (PMMP `ItemEnchantmentTags`, plus la masse et la lance).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    All,
    Armor,
    Helmet,
    Chestplate,
    Leggings,
    Boots,
    Shield,
    Sword,
    Trident,
    Bow,
    Crossbow,
    Shears,
    FlintAndSteel,
    BlockTools,
    Axe,
    Pickaxe,
    Shovel,
    Hoe,
    FishingRod,
    CarrotOnStick,
    Compass,
    Mask,
    Elytra,
    Brush,
    Weapons,
    Mace,
    Spear,
}

impl Tag {
    /// Familles contenues (PMMP `ItemEnchantmentTagRegistry::__construct`). `All` contient toutes les familles
    /// de premier niveau.
    fn nested(self) -> &'static [Tag] {
        match self {
            Tag::All => &[
                Tag::Armor,
                Tag::Shield,
                Tag::Sword,
                Tag::Trident,
                Tag::Bow,
                Tag::Crossbow,
                Tag::Shears,
                Tag::FlintAndSteel,
                Tag::BlockTools,
                Tag::FishingRod,
                Tag::CarrotOnStick,
                Tag::Compass,
                Tag::Mask,
                Tag::Elytra,
                Tag::Brush,
                Tag::Weapons,
                Tag::Mace,
                Tag::Spear,
            ],
            Tag::Armor => &[Tag::Helmet, Tag::Chestplate, Tag::Leggings, Tag::Boots],
            Tag::BlockTools => &[Tag::Axe, Tag::Pickaxe, Tag::Shovel, Tag::Hoe],
            Tag::Weapons => &[
                Tag::Sword,
                Tag::Trident,
                Tag::Bow,
                Tag::Crossbow,
                Tag::BlockTools,
                Tag::Mace,
                Tag::Spear,
            ],
            _ => &[],
        }
    }

    /// Familles feuilles (PMMP `getLeafTags`).
    fn leaves(self, out: &mut Vec<Tag>) {
        let nested = self.nested();
        if nested.is_empty() {
            if !out.contains(&self) {
                out.push(self);
            }
            return;
        }
        for t in nested {
            t.leaves(out);
        }
    }
}

/// PMMP `ItemEnchantmentTagRegistry::isTagArrayIntersection`.
pub fn tags_intersect(a: &[Tag], b: &[Tag]) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let mut la = Vec::new();
    let mut lb = Vec::new();
    for t in a {
        t.leaves(&mut la);
    }
    for t in b {
        t.leaves(&mut lb);
    }
    la.iter().any(|t| lb.contains(t))
}

/// Familles d'enchantement d'un objet (PMMP `Item::getEnchantmentTags`, déclarées dans `VanillaItemsInputs`).
pub fn item_tags(name: &str) -> &'static [Tag] {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    match short {
        "book" | "enchanted_book" => return &[Tag::All],
        "bow" => return &[Tag::Bow],
        "crossbow" => return &[Tag::Crossbow],
        "trident" => return &[Tag::Trident],
        "mace" => return &[Tag::Mace],
        "fishing_rod" => return &[Tag::FishingRod],
        "flint_and_steel" => return &[Tag::FlintAndSteel],
        "shears" => return &[Tag::Shears],
        "shield" => return &[Tag::Shield],
        "carrot_on_a_stick" | "warped_fungus_on_a_stick" => return &[Tag::CarrotOnStick],
        "compass" | "recovery_compass" | "lodestone_compass" => return &[Tag::Compass],
        "elytra" => return &[Tag::Elytra],
        "brush" => return &[Tag::Brush],
        "turtle_helmet" => return &[Tag::Helmet],
        "carved_pumpkin" | "skull" => return &[Tag::Mask],
        _ => {}
    }
    if short.ends_with("_head") || short.ends_with("_skull") {
        return &[Tag::Mask];
    }
    let suffix = short.rsplit('_').next().unwrap_or("");
    match suffix {
        "sword" => &[Tag::Sword],
        "axe" => &[Tag::Axe],
        "pickaxe" => &[Tag::Pickaxe],
        "shovel" => &[Tag::Shovel],
        "hoe" => &[Tag::Hoe],
        "spear" => &[Tag::Spear],
        "helmet" => &[Tag::Helmet],
        "chestplate" => &[Tag::Chestplate],
        "leggings" => &[Tag::Leggings],
        "boots" => &[Tag::Boots],
        _ => &[],
    }
}

/// Puissance minimale d'un niveau à la table (PMMP `minEnchantingPower`).
#[derive(Debug, Clone, Copy)]
enum MinPower {
    /// `a * niveau + b`
    Linear(i32, i32),
}

/// Puissance maximale d'un niveau.
#[derive(Debug, Clone, Copy)]
enum MaxPower {
    /// Minimum plus un écart (PMMP `enchantingPowerRange`).
    Range(i32),
    /// `a * niveau + b`
    Linear(i32, i32),
}

/// Caractéristiques d'un enchantement.
#[derive(Debug, Clone, Copy)]
pub struct Info {
    pub name: &'static str,
    pub max_level: u8,
    /// Poids du tirage (PMMP `Rarity` : 10 commun, 5 peu commun, 2 rare, 1 mythique).
    pub weight: u32,
    min: MinPower,
    max: MaxPower,
    /// Objets qui peuvent le recevoir à la table.
    pub primary: &'static [Tag],
    /// Objets qui peuvent le recevoir par l'enclume seulement.
    pub secondary: &'static [Tag],
    /// Malédiction (gardée par la meule).
    pub curse: bool,
}

const fn info(
    name: &'static str,
    max_level: u8,
    weight: u32,
    min: MinPower,
    max: MaxPower,
    primary: &'static [Tag],
    secondary: &'static [Tag],
) -> Info {
    Info {
        name,
        max_level,
        weight,
        min,
        max,
        primary,
        secondary,
        curse: false,
    }
}

const COMMON: u32 = 10;
const UNCOMMON: u32 = 5;
const RARE: u32 = 2;
const MYTHIC: u32 = 1;

use MaxPower::{Linear as MaxLinear, Range};
use MinPower::Linear;

/// `11 * (niveau - 1) + 1` s'écrit `Linear(11, -10)`.
const ENCHANTABLE: &[Tag] = &[
    Tag::Armor,
    Tag::Weapons,
    Tag::FishingRod,
    Tag::Shears,
    Tag::FlintAndSteel,
    Tag::Shield,
    Tag::CarrotOnStick,
    Tag::Elytra,
    Tag::Brush,
];

impl EnchantmentKind {
    pub fn info(self) -> Info {
        match self {
            E::Protection => info(
                "protection",
                4,
                COMMON,
                Linear(11, -10),
                Range(20),
                &[Tag::Armor],
                &[],
            ),
            E::FireProtection => info(
                "fire_protection",
                4,
                UNCOMMON,
                Linear(8, 2),
                Range(12),
                &[Tag::Armor],
                &[],
            ),
            E::FeatherFalling => info(
                "feather_falling",
                4,
                UNCOMMON,
                Linear(6, -1),
                Range(10),
                &[Tag::Boots],
                &[],
            ),
            E::BlastProtection => info(
                "blast_protection",
                4,
                RARE,
                Linear(8, -3),
                Range(12),
                &[Tag::Armor],
                &[],
            ),
            E::ProjectileProtection => info(
                "projectile_protection",
                4,
                UNCOMMON,
                Linear(6, -3),
                Range(15),
                &[Tag::Armor],
                &[],
            ),
            E::Thorns => info(
                "thorns",
                3,
                MYTHIC,
                Linear(20, -10),
                Range(50),
                &[Tag::Chestplate],
                &[Tag::Helmet, Tag::Leggings, Tag::Boots],
            ),
            E::Respiration => info(
                "respiration",
                3,
                RARE,
                Linear(10, 0),
                Range(30),
                &[Tag::Helmet],
                &[],
            ),
            E::AquaAffinity => info(
                "aqua_affinity",
                1,
                RARE,
                Linear(0, 1),
                Range(40),
                &[Tag::Helmet],
                &[],
            ),
            E::FrostWalker => info(
                "frost_walker",
                2,
                RARE,
                Linear(10, 0),
                Range(15),
                &[],
                &[Tag::Boots],
            ),
            E::Sharpness => info(
                "sharpness",
                5,
                COMMON,
                Linear(11, -10),
                Range(20),
                &[Tag::Sword, Tag::Axe],
                &[],
            ),
            E::Knockback => info(
                "knockback",
                2,
                UNCOMMON,
                Linear(20, -15),
                Range(50),
                &[Tag::Sword],
                &[],
            ),
            E::FireAspect => info(
                "fire_aspect",
                2,
                RARE,
                Linear(20, -10),
                Range(50),
                &[Tag::Sword],
                &[],
            ),
            E::Efficiency => info(
                "efficiency",
                5,
                COMMON,
                Linear(10, -9),
                Range(50),
                &[Tag::BlockTools],
                &[Tag::Shears],
            ),
            E::Fortune => info(
                "fortune",
                3,
                RARE,
                Linear(9, 6),
                Range(50),
                &[Tag::BlockTools],
                &[],
            ),
            E::SilkTouch => info(
                "silk_touch",
                1,
                MYTHIC,
                Linear(0, 15),
                Range(50),
                &[Tag::BlockTools],
                &[Tag::Shears],
            ),
            E::Unbreaking => info(
                "unbreaking",
                3,
                UNCOMMON,
                Linear(8, -3),
                Range(50),
                &[Tag::Armor, Tag::Weapons, Tag::FishingRod],
                &[
                    Tag::Shears,
                    Tag::FlintAndSteel,
                    Tag::Shield,
                    Tag::CarrotOnStick,
                    Tag::Elytra,
                    Tag::Brush,
                ],
            ),
            E::Power => info(
                "power",
                5,
                COMMON,
                Linear(10, -9),
                Range(15),
                &[Tag::Bow],
                &[],
            ),
            E::Punch => info(
                "punch",
                2,
                RARE,
                Linear(20, -8),
                Range(25),
                &[Tag::Bow],
                &[],
            ),
            E::Flame => info("flame", 1, RARE, Linear(0, 20), Range(30), &[Tag::Bow], &[]),
            E::Infinity => info(
                "bow_infinity",
                1,
                MYTHIC,
                Linear(0, 20),
                Range(30),
                &[Tag::Bow],
                &[],
            ),
            E::Mending => info(
                "mending",
                1,
                RARE,
                Linear(0, 25),
                Range(50),
                &[],
                ENCHANTABLE,
            ),
            E::VanishingCurse => Info {
                curse: true,
                ..info(
                    "vanishing",
                    1,
                    MYTHIC,
                    Linear(0, 25),
                    Range(25),
                    &[],
                    &[Tag::All],
                )
            },
            E::SwiftSneak => info(
                "swift_sneak",
                3,
                MYTHIC,
                Linear(10, 0),
                Range(5),
                &[],
                &[Tag::Leggings],
            ),
            // dragonfly `depth_strider.go`.
            E::DepthStrider => info(
                "depth_strider",
                3,
                RARE,
                Linear(10, 0),
                Range(15),
                &[Tag::Boots],
                &[],
            ),
            // Puissance de Java (`5 + 8 × (niveau − 1)`), pas celle d'Allay (`8 × niveau + 3`) : BDS 1.26.70.3 vend
            // des haches en diamant à Châtiment III enchantées au niveau 17 (suite `echanges`), que la formule
            // d'Allay réserve à une puissance de 27 et plus.
            E::Smite => info(
                "smite",
                5,
                UNCOMMON,
                Linear(8, -3),
                Range(20),
                &[Tag::Sword, Tag::Axe],
                &[],
            ),
            E::BaneOfArthropods => info(
                "bane_of_arthropods",
                5,
                UNCOMMON,
                Linear(8, -3),
                Range(20),
                &[Tag::Sword, Tag::Axe],
                &[],
            ),
            E::Looting => info(
                "looting",
                3,
                RARE,
                Linear(9, 6),
                MaxLinear(10, 51),
                &[Tag::Sword],
                &[],
            ),
            E::LuckOfTheSea => info(
                "luck_of_the_sea",
                3,
                RARE,
                Linear(9, 6),
                MaxLinear(10, 51),
                &[Tag::FishingRod],
                &[],
            ),
            E::Lure => info(
                "lure",
                3,
                RARE,
                Linear(9, 6),
                MaxLinear(10, 51),
                &[Tag::FishingRod],
                &[],
            ),
            E::BindingCurse => Info {
                curse: true,
                ..info(
                    "binding",
                    1,
                    MYTHIC,
                    Linear(0, 25),
                    MaxLinear(0, 50),
                    &[],
                    &[Tag::Armor, Tag::Elytra, Tag::Mask],
                )
            },
            E::Impaling => info(
                "impaling",
                5,
                RARE,
                Linear(8, -7),
                Range(20),
                &[Tag::Trident],
                &[],
            ),
            E::Riptide => info(
                "riptide",
                3,
                RARE,
                Linear(7, 10),
                MaxLinear(0, 50),
                &[Tag::Trident],
                &[],
            ),
            E::Loyalty => info(
                "loyalty",
                3,
                UNCOMMON,
                Linear(7, 5),
                MaxLinear(0, 50),
                &[Tag::Trident],
                &[],
            ),
            E::Channeling => info(
                "channeling",
                1,
                MYTHIC,
                Linear(0, 25),
                MaxLinear(0, 50),
                &[Tag::Trident],
                &[],
            ),
            // dragonfly `multishot.go`, `piercing.go`, `quick_charge.go`, `soul_speed.go`.
            E::Multishot => info(
                "multishot",
                1,
                RARE,
                Linear(0, 20),
                MaxLinear(0, 50),
                &[Tag::Crossbow],
                &[],
            ),
            E::Piercing => info(
                "piercing",
                4,
                COMMON,
                Linear(10, -9),
                MaxLinear(0, 50),
                &[Tag::Crossbow],
                &[],
            ),
            E::QuickCharge => info(
                "quick_charge",
                3,
                UNCOMMON,
                Linear(20, -8),
                MaxLinear(0, 50),
                &[Tag::Crossbow],
                &[],
            ),
            E::SoulSpeed => info(
                "soul_speed",
                3,
                MYTHIC,
                Linear(10, 0),
                Range(15),
                &[],
                &[Tag::Boots],
            ),
            // Allay `EnchantmentWindBurstType`, `EnchantmentDensityType`, `EnchantmentBreachType`,
            // `EnchantmentLungeType`.
            E::WindBurst => info(
                "wind_burst",
                3,
                RARE,
                Linear(9, 6),
                Range(50),
                &[],
                &[Tag::Mace],
            ),
            E::Density => info(
                "density",
                5,
                UNCOMMON,
                Linear(8, -3),
                Range(20),
                &[Tag::Mace],
                &[],
            ),
            E::Breach => info(
                "breach",
                4,
                RARE,
                Linear(9, 6),
                Range(50),
                &[Tag::Mace],
                &[],
            ),
            E::Lunge => info(
                "lunge",
                3,
                UNCOMMON,
                Linear(8, -3),
                MaxLinear(8, 17),
                &[Tag::Spear],
                &[],
            ),
        }
    }

    /// Parse "minecraft:sharpness" / "sharpness" / id numérique.
    pub fn from_name_or_id(token: &str) -> Option<Self> {
        if let Ok(id) = token.parse::<u8>() {
            return Self::from_id(id);
        }
        let short = token
            .strip_prefix("minecraft:")
            .unwrap_or(token)
            .to_ascii_lowercase();
        let alias = match short.as_str() {
            "bow_power" => "power",
            "bow_punch" => "punch",
            "bow_flame" => "flame",
            "infinity" => "bow_infinity",
            "binding_curse" | "curse_of_binding" => "binding",
            "vanishing_curse" | "curse_of_vanishing" => "vanishing",
            other => other,
        };
        ALL.into_iter().find(|k| k.info().name == alias)
    }

    pub fn from_id(id: u8) -> Option<Self> {
        ALL.get(id as usize).copied()
    }

    pub fn id(&self) -> u8 {
        *self as u8
    }

    /// Noms des enchantements (auto-complétion de `/enchant`).
    pub fn all_names() -> Vec<&'static str> {
        ALL.iter().map(|k| k.info().name).collect()
    }

    pub fn max_level(&self) -> u8 {
        self.info().max_level
    }

    /// Poids du tirage (PMMP `Enchantment::getRarity`).
    pub fn weight(&self) -> u32 {
        self.info().weight
    }

    /// Coût d'enclume par niveau (dragonfly `EnchantmentRarity::Cost` : 1, 2, 4 ou 8).
    pub fn anvil_cost(&self) -> u32 {
        match self.weight() {
            COMMON => 1,
            UNCOMMON => 2,
            RARE => 4,
            _ => 8,
        }
    }

    pub fn is_curse(&self) -> bool {
        self.info().curse
    }

    /// PMMP `Enchantment::getMinEnchantingPower`.
    pub fn min_power(&self, level: u8) -> i32 {
        let MinPower::Linear(a, b) = self.info().min;
        a * i32::from(level) + b
    }

    /// PMMP `Enchantment::getMaxEnchantingPower`.
    pub fn max_power(&self, level: u8) -> i32 {
        match self.info().max {
            MaxPower::Range(r) => self.min_power(level) + r,
            MaxPower::Linear(a, b) => a * i32::from(level) + b,
        }
    }

    /// L'enchantement peut-il aller sur cet objet (table ou enclume) : PMMP
    /// `AvailableEnchantmentRegistry::isAvailableForItem`.
    pub fn applies_to(&self, item_name: &str) -> bool {
        let tags = item_tags(item_name);
        let info = self.info();
        tags_intersect(info.primary, tags) || tags_intersect(info.secondary, tags)
    }

    /// Les deux enchantements peuvent-ils être sur le même objet (PMMP `IncompatibleEnchantmentRegistry`, plus
    /// les groupes vanilla des enchantements absents de PMMP).
    pub fn compatible_with(&self, other: Self) -> bool {
        if *self == other {
            return true;
        }
        const GROUPS: &[&[EnchantmentKind]] = &[
            &[
                E::Protection,
                E::FireProtection,
                E::BlastProtection,
                E::ProjectileProtection,
            ],
            &[E::Infinity, E::Mending],
            &[E::Fortune, E::SilkTouch],
            &[E::Sharpness, E::Smite, E::BaneOfArthropods],
            &[E::DepthStrider, E::FrostWalker],
            &[E::Multishot, E::Piercing],
            &[E::Riptide, E::Loyalty],
            &[E::Riptide, E::Channeling],
            &[E::Density, E::Breach, E::Smite, E::BaneOfArthropods],
        ];
        !GROUPS
            .iter()
            .any(|g| g.contains(self) && g.contains(&other))
    }
}

/// Enchantement appliqué sur un objet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnchantmentInstance {
    pub kind: EnchantmentKind,
    pub level: u8,
}

impl EnchantmentInstance {
    pub fn new(kind: EnchantmentKind, level: u8) -> Self {
        Self {
            kind,
            level: level.clamp(1, kind.max_level()),
        }
    }
}

/// Enchantements d'une pile (liste `ench` de compounds `{id: Short, lvl: Short}`), dans leur ordre.
pub fn enchantments_of(stack: &ItemStack) -> Vec<EnchantmentInstance> {
    let Some(nbt) = crate::item_extra_data::nbt_of(stack) else {
        return Vec::new();
    };
    read_list(&nbt)
}

fn read_list(nbt: &NbtCompound) -> Vec<EnchantmentInstance> {
    let Some(NbtTag::List(list)) = nbt.get("ench") else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|entry| {
            let NbtTag::Compound(c) = entry else {
                return None;
            };
            let id = match c.get("id")? {
                NbtTag::Short(v) => *v as i32,
                NbtTag::Int(v) => *v,
                _ => return None,
            };
            let level = match c.get("lvl")? {
                NbtTag::Short(v) => *v as i32,
                NbtTag::Int(v) => *v,
                _ => return None,
            };
            Some(EnchantmentInstance {
                kind: EnchantmentKind::from_id(u8::try_from(id).ok()?)?,
                level: u8::try_from(level).ok()?,
            })
        })
        .collect()
}

/// Remplace les enchantements d'une pile ; une liste vide retire la liste `ench`.
pub fn set_enchantments(stack: &mut ItemStack, enchants: &[EnchantmentInstance]) {
    crate::item_extra_data::edit_nbt(stack, |nbt| {
        if enchants.is_empty() {
            nbt.remove("ench");
            return;
        }
        let list = enchants
            .iter()
            .map(|e| {
                let mut c = NbtCompound::new();
                c.insert("id".into(), NbtTag::Short(i16::from(e.kind.id())));
                c.insert("lvl".into(), NbtTag::Short(i16::from(e.level)));
                NbtTag::Compound(c)
            })
            .collect();
        nbt.insert("ench".into(), NbtTag::List(list));
    });
    if enchants.is_empty() {
        strip_empty_nbt(stack);
    }
}

/// Ajoute ou remplace un enchantement (PMMP `Item::addEnchantment`).
pub fn add_enchantment(stack: &mut ItemStack, enchant: EnchantmentInstance) {
    let mut list = enchantments_of(stack);
    match list.iter_mut().find(|e| e.kind == enchant.kind) {
        Some(e) => e.level = enchant.level,
        None => list.push(enchant),
    }
    set_enchantments(stack, &list);
}

/// La pile a-t-elle au moins un enchantement (PMMP `Item::hasEnchantments`).
pub fn has_enchantments(stack: &ItemStack) -> bool {
    !enchantments_of(stack).is_empty()
}

/// Données vides après un retrait : l'objet redevient empilable avec un objet neuf.
fn strip_empty_nbt(stack: &mut ItemStack) {
    if let Some(data) = crate::item_extra_data::ItemExtraData::parse(&stack.extra_data) {
        let empty = data.nbt.as_ref().is_none_or(|n| n.is_empty())
            && data.can_place_on.is_empty()
            && data.can_destroy.is_empty();
        if empty {
            stack.extra_data.clear();
        }
    }
}

/// Construit un `extra_data` Bedrock contenant un enchantement.
pub fn build_extra_data_with_enchant(enchant_id: u8, level: u8) -> Vec<u8> {
    let mut entry = NbtCompound::new();
    entry.insert("id".to_string(), NbtTag::Short(enchant_id as i16));
    entry.insert("lvl".to_string(), NbtTag::Short(level as i16));
    let mut root = NbtCompound::new();
    root.insert(
        "ench".to_string(),
        NbtTag::List(vec![NbtTag::Compound(entry)]),
    );
    crate::item_extra_data::with_nbt(&root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_extra_data_starts_with_nbt_marker() {
        let bytes = build_extra_data_with_enchant(9, 5);
        assert_eq!(&bytes[0..3], &[0xFF, 0xFF, 0x01]);
    }

    #[test]
    fn ids_follow_declaration_order() {
        for (i, k) in ALL.iter().enumerate() {
            assert_eq!(k.id() as usize, i);
        }
        let mut sorted: Vec<u8> = TABLE_ORDER.iter().map(|k| k.id()).collect();
        sorted.sort();
        assert_eq!(sorted, (0..42).collect::<Vec<u8>>());
    }

    #[test]
    fn infinity_uses_the_mojang_name_and_accepts_the_short_alias() {
        assert_eq!(E::Infinity.info().name, "bow_infinity");
        for token in ["minecraft:bow_infinity", "infinity", "22"] {
            assert_eq!(E::from_name_or_id(token), Some(E::Infinity));
        }
    }

    #[test]
    fn incompatibilities() {
        assert!(!E::Sharpness.compatible_with(E::Smite));
        assert!(!E::SilkTouch.compatible_with(E::Fortune));
        assert!(!E::Protection.compatible_with(E::BlastProtection));
        assert!(E::Sharpness.compatible_with(E::Unbreaking));
        assert!(E::Riptide.compatible_with(E::Impaling));
    }

    #[test]
    fn pmmp_values() {
        // PMMP `VanillaEnchantmentsInputs` : Protection 11 * (l - 1) + 1, écart 20.
        assert_eq!(E::Protection.min_power(1), 1);
        assert_eq!(E::Protection.max_power(4), 54);
        assert_eq!(E::Knockback.max_level(), 2);
        assert_eq!(E::Unbreaking.max_level(), 3);
        assert_eq!(E::AquaAffinity.min_power(1), 1);
        assert_eq!(E::Fortune.min_power(2), 24);
    }

    #[test]
    fn applicability() {
        assert!(E::Sharpness.applies_to("minecraft:diamond_axe"));
        assert!(E::Efficiency.applies_to("minecraft:shears"));
        assert!(!E::Efficiency.applies_to("minecraft:bow"));
        assert!(E::Mending.applies_to("minecraft:iron_pickaxe"));
        assert!(E::Protection.applies_to("minecraft:book"));
        assert!(E::Unbreaking.applies_to("minecraft:diamond_sword"));
    }

    #[test]
    fn enchant_list_round_trip() {
        let mut stack = ItemStack::new(1, 1, 0);
        add_enchantment(&mut stack, EnchantmentInstance::new(E::Sharpness, 3));
        add_enchantment(&mut stack, EnchantmentInstance::new(E::Unbreaking, 2));
        add_enchantment(&mut stack, EnchantmentInstance::new(E::Sharpness, 4));
        let list = enchantments_of(&stack);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0], EnchantmentInstance::new(E::Sharpness, 4));
        set_enchantments(&mut stack, &[]);
        assert!(stack.extra_data.is_empty());
    }
}

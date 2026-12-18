//! Ce que fait chaque objet quand le joueur l'utilise : nourriture, potions, lait, armure à
//! enfiler, corne de chèvre. Données de PMMP (`src/item/*.php`, `PotionType`,
//! `SuspiciousStewType`, `MedicineType`), sans accès à la connexion ; l'application au joueur est
//! dans `connection/item_use.rs`.

use mc_rs_proto::packets::player::ItemStack;
use rand::Rng;

use mc_rs_proto::packets::combat::use_method;

use crate::effects::{EffectInstance, EffectKind};
use crate::projectile::ProjectileKind;

/// Ce que fait un objet consommé en plus de ses effets (`Consumable::onConsume`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnConsume {
    None,
    /// `ChorusFruit::onConsume` : téléportation aléatoire à 8 blocs au plus.
    ChorusTeleport,
    /// `MilkBucket::onConsume` : retire tous les effets.
    ClearEffects,
    /// `HoneyBottle::onConsume` : retire Poison.
    RemovePoison,
    /// `Potion::onConsume` : son de la bouteille vidée.
    BottleEmptySound,
    /// `Medicine::onConsume` : retire l'effet que soigne le médicament (méta = type).
    Cure,
    /// Fiole sinistre : sons du Mauvais présage reçu et de la fiole bue (BDS 1.26.70.3,
    /// `objets/dans-le-vide-ominous_bottle`).
    OminousBottle,
}

/// Condition pour commencer à consommer (`Releasable::canStartUsingItem`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartCondition {
    /// `Food` : faim nécessaire si `requiresHunger`.
    Hunger,
    Always,
    /// `Medicine` : le joueur a l'effet soigné.
    HasCuredEffect,
}

/// Un objet consommable (`ConsumableItem`), nourriture ou non.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Consumable {
    /// Faim et saturation rendues (`FoodSource`), `None` pour une potion ou le lait.
    pub food: Option<(i32, f32)>,
    /// `FoodSource::requiresHunger` : ne se mange qu'avec faim.
    pub requires_hunger: bool,
    pub start: StartCondition,
    /// `ConsumableItem::getResidue` (nom de l'objet rendu : bol, bouteille, seau).
    pub residue: Option<&'static str>,
    pub on_consume: OnConsume,
    /// `Item::getCooldownTag` et `getCooldownTicks`.
    pub cooldown: Option<(&'static str, u64)>,
    /// Durée d'usage en ticks, au bout de laquelle le serveur termine l'usage (CompletedUsingItem) :
    /// `minecraft:use_duration` des objets du pack de comportement de BDS (`vanilla`, `vanilla_1.14`),
    /// 32 pour les potions et le lait, qui n'en ont pas. Durées et méthodes relevées sur BDS 1.26.66
    /// (suite de parité `survie-vie`) : aliments 32 ticks et `EAT`, algues séchées 16, fiole de miel 40
    /// et `EAT`, potions `CONSUME`, seau de lait `UNKNOWN`.
    pub use_ticks: u64,
    /// Méthode d'usage annoncée par CompletedUsingItem (`use_method`). Le médicament de l'édition
    /// Éducation n'existe pas sur BDS : il reprend celle des potions.
    pub use_method: i32,
}

impl Consumable {
    const fn food(food: i32, saturation: f32) -> Self {
        Self {
            food: Some((food, saturation)),
            requires_hunger: true,
            start: StartCondition::Hunger,
            residue: None,
            on_consume: OnConsume::None,
            cooldown: None,
            use_ticks: DEFAULT_USE_TICKS,
            use_method: use_method::EAT,
        }
    }

    /// Consommable qui n'est pas une nourriture (`Potion`, `MilkBucket`, `Medicine`).
    const fn drink(residue: &'static str, on_consume: OnConsume, start: StartCondition) -> Self {
        Self {
            food: None,
            requires_hunger: false,
            start,
            residue: Some(residue),
            on_consume,
            cooldown: None,
            use_ticks: DEFAULT_USE_TICKS,
            use_method: use_method::CONSUME,
        }
    }

    /// `requiresHunger` faux : se mange sans faim.
    const fn always(mut self) -> Self {
        self.requires_hunger = false;
        self.start = StartCondition::Always;
        self
    }

    /// Rien n'est rendu une fois bu (la fiole sinistre disparaît).
    const fn no_residue(mut self) -> Self {
        self.residue = None;
        self
    }

    const fn residue(mut self, residue: &'static str) -> Self {
        self.residue = Some(residue);
        self
    }

    const fn on_consume(mut self, on_consume: OnConsume) -> Self {
        self.on_consume = on_consume;
        self
    }

    const fn cooldown(mut self, category: &'static str, ticks: u64) -> Self {
        self.cooldown = Some((category, ticks));
        self
    }

    const fn use_ticks(mut self, ticks: u64) -> Self {
        self.use_ticks = ticks;
        self
    }

    const fn use_method(mut self, method: i32) -> Self {
        self.use_method = method;
        self
    }
}

/// Durée d'usage commune (`minecraft:use_duration` 32 des aliments de BDS, 1,6 s).
const DEFAULT_USE_TICKS: u64 = 32;

/// Catégories de temps de recharge envoyées au client (PlayerStartItemCooldown). Ce sont celles
/// des composants `minecraft:cooldown` de Mojang (`bedrock-samples`, `behavior_pack/items`) :
/// le fruit de chorus est `chorusfruit`, le nom de l'objet sans préfixe pour les autres (dragonfly
/// `ViewItemCooldown`).
pub mod cooldown_tag {
    pub const CHORUS_FRUIT: &str = "chorusfruit";
    pub const ENDER_PEARL: &str = "ender_pearl";
    pub const GOAT_HORN: &str = "goat_horn";
    pub const WIND_CHARGE: &str = "wind_charge";
}

const BOWL: &str = "minecraft:bowl";
const GLASS_BOTTLE: &str = "minecraft:glass_bottle";

/// Objets consommables, valeurs des classes `Food` et `ConsumableItem` de PMMP. Noms de Bedrock
/// (`cooked_beef` pour `Steak`, `cod` pour `RawFish`, `tropical_fish` pour `Clownfish`). Saturation
/// alignée sur le composant `minecraft:food` de l'ItemRegistry de BDS 1.26.70.3 (faim × modificateur × 2 ;
/// pomme de terre cuite, carotte, algue séchée, baies lumineuses, porc cru, saumon cru différaient de PMMP).
const CONSUMABLES: &[(&str, Consumable)] = &[
    ("minecraft:apple", Consumable::food(4, 2.4)),
    ("minecraft:baked_potato", Consumable::food(5, 6.0)),
    ("minecraft:beetroot", Consumable::food(1, 1.2)),
    (
        "minecraft:beetroot_soup",
        Consumable::food(6, 7.2).residue(BOWL),
    ),
    ("minecraft:bread", Consumable::food(5, 6.0)),
    ("minecraft:carrot", Consumable::food(3, 3.6)),
    (
        "minecraft:chorus_fruit",
        Consumable::food(4, 2.4)
            .always()
            .on_consume(OnConsume::ChorusTeleport)
            .cooldown(cooldown_tag::CHORUS_FRUIT, 20),
    ),
    ("minecraft:tropical_fish", Consumable::food(1, 0.2)),
    ("minecraft:cooked_chicken", Consumable::food(6, 7.2)),
    ("minecraft:cooked_cod", Consumable::food(5, 6.0)),
    ("minecraft:cooked_mutton", Consumable::food(6, 9.6)),
    ("minecraft:cooked_porkchop", Consumable::food(8, 12.8)),
    ("minecraft:cooked_rabbit", Consumable::food(5, 6.0)),
    ("minecraft:cooked_salmon", Consumable::food(6, 9.6)),
    ("minecraft:cookie", Consumable::food(2, 0.4)),
    (
        "minecraft:dried_kelp",
        Consumable::food(1, 0.2).use_ticks(16),
    ),
    ("minecraft:glow_berries", Consumable::food(2, 1.2)),
    ("minecraft:golden_apple", Consumable::food(4, 9.6).always()),
    (
        "minecraft:enchanted_golden_apple",
        Consumable::food(4, 9.6).always(),
    ),
    ("minecraft:golden_carrot", Consumable::food(6, 14.4)),
    (
        "minecraft:honey_bottle",
        Consumable::food(6, 1.2)
            .always()
            .residue(GLASS_BOTTLE)
            .on_consume(OnConsume::RemovePoison)
            .use_ticks(40),
    ),
    ("minecraft:melon_slice", Consumable::food(2, 1.2)),
    (
        "minecraft:mushroom_stew",
        Consumable::food(6, 7.2).residue(BOWL),
    ),
    ("minecraft:poisonous_potato", Consumable::food(2, 1.2)),
    ("minecraft:potato", Consumable::food(1, 0.6)),
    ("minecraft:pufferfish", Consumable::food(1, 0.2)),
    ("minecraft:pumpkin_pie", Consumable::food(8, 4.8)),
    (
        "minecraft:rabbit_stew",
        Consumable::food(10, 12.0).residue(BOWL),
    ),
    ("minecraft:beef", Consumable::food(3, 1.8)),
    ("minecraft:chicken", Consumable::food(2, 1.2)),
    ("minecraft:cod", Consumable::food(2, 0.4)),
    ("minecraft:mutton", Consumable::food(2, 1.2)),
    ("minecraft:porkchop", Consumable::food(3, 1.8)),
    ("minecraft:rabbit", Consumable::food(3, 1.8)),
    ("minecraft:salmon", Consumable::food(2, 0.4)),
    ("minecraft:rotten_flesh", Consumable::food(4, 0.8)),
    ("minecraft:spider_eye", Consumable::food(2, 3.2)),
    ("minecraft:cooked_beef", Consumable::food(8, 12.8)),
    (
        "minecraft:suspicious_stew",
        Consumable::food(6, 7.2).always().residue(BOWL),
    ),
    ("minecraft:sweet_berries", Consumable::food(2, 1.2)),
    (
        "minecraft:potion",
        Consumable::drink(
            GLASS_BOTTLE,
            OnConsume::BottleEmptySound,
            StartCondition::Always,
        ),
    ),
    // Bue sans rien rendre, méthode `CONSUME` comme une potion (BDS 1.26.70.3, `objets/dans-le-vide-ominous_bottle`).
    // shortcut: durée d'usage de la potion (32 ticks), celle de la fiole n'est pas mesurée ; à reprendre avec un relevé
    // de BDS qui note le début de l'usage.
    (
        "minecraft:ominous_bottle",
        Consumable::drink(
            GLASS_BOTTLE,
            OnConsume::OminousBottle,
            StartCondition::Always,
        )
        .no_residue(),
    ),
    (
        "minecraft:milk_bucket",
        Consumable::drink(
            "minecraft:bucket",
            OnConsume::ClearEffects,
            StartCondition::Always,
        )
        .use_method(use_method::UNKNOWN),
    ),
    (
        "minecraft:medicine",
        Consumable::drink(
            GLASS_BOTTLE,
            OnConsume::Cure,
            StartCondition::HasCuredEffect,
        ),
    ),
];

/// Objet consommable de nom `name` (`minecraft:…`).
pub fn consumable(name: &str) -> Option<Consumable> {
    CONSUMABLES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, c)| *c)
}

/// Ce que fait le clic dans le vide avec un objet (`Item::onClickAir`) et s'il se garde en usage
/// (`Releasable`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ItemUse {
    /// `ConsumableItem` : l'usage commence, la consommation arrive au clic suivant.
    Consume(Consumable),
    /// `Armor::onClickAir` (et les élytres, comme dragonfly `Elytra::Use`) : échange avec la
    /// pièce portée à cet emplacement.
    Wear(usize),
    /// `GoatHorn` : son de la corne, recharge de 140 ticks.
    GoatHorn,
    /// `Spyglass` : usage sans effet serveur.
    Spyglass,
    /// `ProjectileItem::onClickAir` : boule de neige, œuf, perle, fiole, potions jetables.
    Throw(Throw),
    /// `Bow` : se bande, la flèche part au relâchement.
    Bow,
    /// `Trident` : se lance au relâchement.
    Trident,
    /// Arbalète : se charge en restant appuyé, tire au clic suivant (dragonfly `Crossbow`).
    Crossbow,
    /// Canne à pêche : lance l'hameçon, ou le ramène s'il est déjà lancé (Allay).
    FishingRod,
    /// Fusée d'artifice : dans le vide, seulement en vol plané (dragonfly `Firework::Use`).
    Firework,
    /// Œil de l'Ender : part vers le fort le plus proche (BDS `EnderEyeItem::use`).
    EnderEye,
    /// Carte vide : devient une carte remplie centrée sur le joueur (`connection/maps.rs`).
    EmptyMap,
    /// Bundle: throws out the stack of its highest occupied slot (`connection/item_use.rs`).
    Bundle,
    /// Objet sans usage dans le vide (`Item::onClickAir` renvoie `NONE`).
    None,
}

/// Usage de l'objet de nom `name`.
pub fn item_use(name: &str) -> ItemUse {
    if let Some(c) = consumable(name) {
        return ItemUse::Consume(c);
    }
    if let Some(armor) = crate::armor::armor_info_by_name(name) {
        return ItemUse::Wear(armor.slot);
    }
    match name {
        "minecraft:elytra" => ItemUse::Wear(crate::armor::SLOT_CHEST),
        "minecraft:goat_horn" => ItemUse::GoatHorn,
        "minecraft:spyglass" => ItemUse::Spyglass,
        "minecraft:bow" => ItemUse::Bow,
        "minecraft:trident" => ItemUse::Trident,
        "minecraft:crossbow" => ItemUse::Crossbow,
        "minecraft:firework_rocket" => ItemUse::Firework,
        "minecraft:fishing_rod" => ItemUse::FishingRod,
        "minecraft:ender_eye" => ItemUse::EnderEye,
        crate::map::EMPTY_MAP => ItemUse::EmptyMap,
        _ if crate::bundle::is_bundle(name) => ItemUse::Bundle,
        _ => throwable(name).map_or(ItemUse::None, ItemUse::Throw),
    }
}

/// Objet lancé au clic dans le vide (`ProjectileItem`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Throw {
    pub kind: ProjectileKind,
    /// `getThrowForce`.
    pub force: f64,
    /// Potion persistante (`SplashPotion::$linger`).
    pub linger: bool,
    /// Degrés ajoutés vers le haut au regard du lanceur : 20 pour les fioles (potions jetables, fiole
    /// d'expérience), relevé sur BDS 1.26.70.3 (suite `objets`, `projectile-*`).
    pub lift: f32,
}

impl Throw {
    /// Pitch of the throw for a thrower looking at `pitch` (degrees, positive downwards). BDS 1.26.70.3 lifts by
    /// `lift × cos(pitch)`: 20° looking ahead, 10° at 60°, none straight up or down (suite `objets`:
    /// `projectile-splash_potion` at −10° gives −29.70°, `projectile-splash_potion-vers-le-bas` at 60° gives 50°,
    /// `projectile-lingering_potion-a-la-verticale` at 90° gives 90°).
    pub fn aim_pitch(&self, pitch: f32) -> f32 {
        pitch - self.lift * pitch.to_radians().cos()
    }
}

fn throwable(name: &str) -> Option<Throw> {
    let throw = |kind, force| Throw {
        kind,
        force,
        linger: false,
        lift: 0.0,
    };
    let flask = |kind| Throw {
        lift: 20.0,
        ..throw(kind, 0.5)
    };
    Some(match name {
        "minecraft:snowball" => throw(ProjectileKind::Snowball, 1.5),
        "minecraft:egg" | "minecraft:blue_egg" | "minecraft:brown_egg" => {
            throw(ProjectileKind::Egg, 1.5)
        }
        "minecraft:ender_pearl" => throw(ProjectileKind::EnderPearl, 1.5),
        // Lancée comme une boule de neige : même vitesse, mêmes sons (BDS 1.26.70.3, `objets/projectile-ice_ball`).
        "minecraft:ice_ball" => throw(ProjectileKind::IceBall, 1.5),
        // `minecraft:throwable` de l'objet (1,5) fois la puissance du projectile (1,5), bedrock-samples 1.26.70.3.
        // shortcut: ni l'imprécision (`uncertainty_base` 1) ni le souffle à l'impact (`wind_burst_on_hit`) ; à
        // reprendre avec un relevé de BDS d'une charge qui touche un bloc et un mob.
        "minecraft:wind_charge" => throw(ProjectileKind::Charge(WIND_CHARGE), 2.25),
        // BDS 1.26.70.3 lance la fiole d'expérience à 0,5 comme les potions (PMMP : 0,7, sans relèvement).
        "minecraft:experience_bottle" => flask(ProjectileKind::ExperienceBottle),
        "minecraft:splash_potion" => flask(ProjectileKind::SplashPotion),
        "minecraft:lingering_potion" => Throw {
            linger: true,
            ..flask(ProjectileKind::SplashPotion)
        },
        _ => return None,
    })
}

/// Charge de vent lancée par un joueur.
pub const WIND_CHARGE: &str = "minecraft:wind_charge_projectile";

/// Recharge de la charge de vent : `minecraft:cooldown` de 0,5 s (bedrock-samples 1.26.70.3).
pub const WIND_CHARGE_COOLDOWN: u64 = 10;

/// Recharge de la perle de l'Ender (`EnderPearl::getCooldownTicks`).
pub const ENDER_PEARL_COOLDOWN: u64 = 20;

/// Recharge de la corne de chèvre (`GoatHorn::getCooldownTicks`).
pub const GOAT_HORN_COOLDOWN: u64 = 140;

fn effect(kind: EffectKind, duration: i32, amplifier: u8) -> EffectInstance {
    EffectInstance::new(kind, duration, amplifier)
}

/// Effet instantané (PMMP `InstantEffect::getDefaultDuration` : 1 tick).
fn instant(kind: EffectKind, amplifier: u8) -> EffectInstance {
    EffectInstance::new(kind, 1, amplifier)
}

/// `Consumable::getAdditionalEffects` de l'objet `name`, méta `meta` (type de potion, de soupe).
pub fn consumption_effects(name: &str, meta: u32, rng: &mut impl Rng) -> Vec<EffectInstance> {
    use EffectKind as E;
    match name {
        "minecraft:golden_apple" => vec![
            effect(E::Regeneration, 100, 1),
            effect(E::Absorption, 2400, 0),
        ],
        "minecraft:enchanted_golden_apple" => vec![
            effect(E::Regeneration, 600, 1),
            effect(E::Absorption, 2400, 3),
            effect(E::Resistance, 6000, 0),
            effect(E::FireResistance, 6000, 0),
        ],
        // `mt_rand(0, 100) > 40`.
        "minecraft:poisonous_potato" if rng.gen_range(0..=100) > 40 => {
            vec![effect(E::Poison, 100, 0)]
        }
        // Composant `minecraft:food` de l'ItemRegistry de BDS 1.26.70.3 (PMMP comptait les niveaux à partir de 1).
        "minecraft:pufferfish" => vec![
            effect(E::Poison, 1200, 1),
            effect(E::Nausea, 300, 0),
            effect(E::Hunger, 300, 2),
        ],
        // `mt_rand(0, 9) < 3`.
        "minecraft:chicken" if rng.gen_range(0..=9) < 3 => vec![effect(E::Hunger, 600, 0)],
        // `Utils::getRandomFloat() <= 0.8`.
        "minecraft:rotten_flesh" if rng.gen::<f32>() <= 0.8 => vec![effect(E::Hunger, 600, 0)],
        // 5 s chez BDS 1.26.70.3 (composant `minecraft:food`), 4 s chez PMMP.
        "minecraft:spider_eye" => vec![effect(E::Poison, 100, 0)],
        // BDS 1.26.70.3 donne l'effet du ragoût deux fois : `MobEffect` ajouté puis modifié, mêmes valeurs, au même
        // tick (`objets/nourriture-suspicious_stew`).
        "minecraft:suspicious_stew" => {
            let effects = suspicious_stew_effects(meta);
            effects.iter().chain(&effects).cloned().collect()
        }
        // Mauvais présage 100 minutes, niveau = méta de la fiole (0 à 4), sans particules (BDS 1.26.70.3).
        "minecraft:ominous_bottle" => {
            let mut omen = effect(E::BadOmen, 120_000, meta.min(4) as u8);
            omen.visible = false;
            vec![omen]
        }
        "minecraft:potion" | "minecraft:splash_potion" | "minecraft:lingering_potion" => {
            potion_effects(meta)
        }
        _ => Vec::new(),
    }
}

/// `SuspiciousStewType::getEffects`, méta = `SuspiciousStewTypeIds`.
pub fn suspicious_stew_effects(meta: u32) -> Vec<EffectInstance> {
    use EffectKind as E;
    // shortcut: seule la variante 0 (coquelicot) est relevée sur BDS 1.26.70.3 (5 s au lieu des 4 s de PMMP) ; les
    // autres gardent PMMP, à relever avec un harnais par variante de `/give @s suspicious_stew 1 <méta>`.
    let (kind, duration) = match meta {
        0 => (E::NightVision, 100),
        1 => (E::JumpBoost, 80),
        2 => (E::Weakness, 140),
        3 => (E::Blindness, 120),
        4 => (E::Poison, 200),
        5 | 6 => (E::Saturation, 6),
        7 => (E::FireResistance, 40),
        8 => (E::Regeneration, 120),
        9 => (E::Wither, 120),
        _ => return Vec::new(),
    };
    vec![effect(kind, duration, 0)]
}

/// `MedicineType::getCuredEffect`, méta = `MedicineTypeIds`.
pub fn medicine_cured_effect(meta: u32) -> Option<EffectKind> {
    Some(match meta {
        0 => EffectKind::Blindness,
        1 => EffectKind::Nausea,
        2 => EffectKind::Poison,
        3 => EffectKind::Weakness,
        _ => return None,
    })
}

/// Nom `minecraft:…` d'une pile, `None` pour l'air.
pub fn item_name(item: &ItemStack) -> Option<&'static str> {
    if item.is_air() {
        return None;
    }
    crate::item_registry::item_name_by_id(item.id)
}

/// `Item::canStackWith` : identiques au nombre près.
pub fn stacks_with(a: &ItemStack, b: &ItemStack) -> bool {
    a.id == b.id
        && a.meta == b.meta
        && a.block_runtime_id == b.block_runtime_id
        && a.extra_data == b.extra_data
}

/// `Item::getMaxStackSize`.
pub fn max_stack(item: &ItemStack) -> u16 {
    let Some(name) = item_name(item) else {
        return 64;
    };
    crate::items_vanilla::max_stack_size(name)
        .map(|n| n as u16)
        .unwrap_or_else(|| crate::stack_sizes::max_stack_size(name))
        .max(1)
}

/// Une pile d'un exemplaire de l'objet `name`, sans données.
pub fn plain_stack(name: &str) -> Option<ItemStack> {
    Some(ItemStack {
        id: crate::item_registry::network_id(name)?,
        count: 1,
        meta: 0,
        block_runtime_id: 0,
        extra_data: Vec::new(),
    })
}

/// L'objet `name` sans données (`Inventory::contains(VanillaItems::ARROW())`).
pub fn is_plain(item: &ItemStack, name: &str) -> bool {
    item_name(item) == Some(name)
        && item.meta == 0
        && crate::item_extra_data::ItemExtraData::parse(&item.extra_data)
            .is_some_and(|d| d == crate::item_extra_data::ItemExtraData::default())
}

/// `PotionType::getEffects`, méta = `PotionTypeIds`. Chute lente (40, 41) : effets non portés par
/// PMMP (`//TODO`), aucun effet ici non plus.
pub fn potion_effects(meta: u32) -> Vec<EffectInstance> {
    use EffectKind as E;
    let one = |kind, duration, amplifier| vec![effect(kind, duration, amplifier)];
    match meta {
        5 => one(E::NightVision, 3600, 0),
        6 => one(E::NightVision, 9600, 0),
        7 => one(E::Invisibility, 3600, 0),
        8 => one(E::Invisibility, 9600, 0),
        9 => one(E::JumpBoost, 3600, 0),
        10 => one(E::JumpBoost, 9600, 0),
        11 => one(E::JumpBoost, 1800, 1),
        12 => one(E::FireResistance, 3600, 0),
        13 => one(E::FireResistance, 9600, 0),
        14 => one(E::Speed, 3600, 0),
        15 => one(E::Speed, 9600, 0),
        16 => one(E::Speed, 1800, 1),
        17 => one(E::Slowness, 1800, 0),
        18 => one(E::Slowness, 4800, 0),
        19 => one(E::WaterBreathing, 3600, 0),
        20 => one(E::WaterBreathing, 9600, 0),
        21 => vec![instant(E::InstantHealth, 0)],
        22 => vec![instant(E::InstantHealth, 1)],
        23 => vec![instant(E::InstantDamage, 0)],
        24 => vec![instant(E::InstantDamage, 1)],
        25 => one(E::Poison, 900, 0),
        26 => one(E::Poison, 2400, 0),
        27 => one(E::Poison, 440, 1),
        28 => one(E::Regeneration, 900, 0),
        29 => one(E::Regeneration, 2400, 0),
        30 => one(E::Regeneration, 440, 1),
        31 => one(E::Strength, 3600, 0),
        32 => one(E::Strength, 9600, 0),
        33 => one(E::Strength, 1800, 1),
        34 => one(E::Weakness, 1800, 0),
        35 => one(E::Weakness, 4800, 0),
        36 => one(E::Wither, 800, 1),
        37 => vec![
            effect(E::Slowness, 20 * 20, 3),
            effect(E::Resistance, 20 * 20, 2),
        ],
        38 => vec![
            effect(E::Slowness, 40 * 20, 3),
            effect(E::Resistance, 40 * 20, 2),
        ],
        39 => vec![
            effect(E::Slowness, 20 * 20, 5),
            effect(E::Resistance, 20 * 20, 3),
        ],
        42 => one(E::Slowness, 20 * 20, 3),
        // shortcut: potions de 1.21 (vent, tissage, suintement, infestation, 43 à 46) inconnues de PMMP, sans effet tant que mc-rs n'a pas ces effets
        _ => Vec::new(),
    }
}

/// Son d'équipement d'une pièce (`ArmorMaterial::getEquipSound`, `VanillaArmorMaterialsInputs`),
/// nom de LevelSoundEvent. La carapace de tortue a le son du cuir chez BDS 1.26.70.3 (suite `objets`,
/// `armure-autres` ; générique chez PMMP) ; les élytres, le leur (dragonfly `sound.EquipItem`).
pub fn armor_equip_sound(name: &str) -> &'static str {
    use mc_rs_proto::packets::world::LevelSoundEvent as S;
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    let material = short.split('_').next().unwrap_or("");
    match material {
        "elytra" => S::ARMOR_EQUIP_ELYTRA,
        "leather" | "turtle" => S::ARMOR_EQUIP_LEATHER,
        "chainmail" => S::ARMOR_EQUIP_CHAIN,
        "copper" => S::ARMOR_EQUIP_COPPER,
        "iron" => S::ARMOR_EQUIP_IRON,
        "golden" => S::ARMOR_EQUIP_GOLD,
        "diamond" => S::ARMOR_EQUIP_DIAMOND,
        "netherite" => S::ARMOR_EQUIP_NETHERITE,
        _ => S::ARMOR_EQUIP_GENERIC,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flasks_are_lifted_as_bds_does() {
        let flask = throwable("minecraft:lingering_potion").unwrap();
        // BDS 1.26.70.3, AddActor speed of a thrown potion for each pitch of the thrower.
        for (pitch, aim) in [
            (0.0, -20.0),
            (45.0, 30.857),
            (60.0, 50.0),
            (80.0, 76.53),
            (90.0, 90.0),
            (-10.0, -29.696),
            (-80.0, -83.469),
            (-90.0, -90.0),
        ] {
            assert!((flask.aim_pitch(pitch) - aim).abs() < 0.01, "{pitch}");
        }
    }

    #[test]
    fn every_consumable_exists_in_the_item_registry() {
        for (name, _) in CONSUMABLES {
            // `medicine` vient de l'édition Éducation : absente du registre d'objets de Bedrock.
            if *name == "minecraft:medicine" {
                continue;
            }
            assert!(
                crate::item_registry::network_id(name).is_some(),
                "{name} absent du registre d'objets"
            );
        }
    }

    #[test]
    fn food_values_follow_pmmp() {
        let steak = consumable("minecraft:cooked_beef").unwrap();
        assert_eq!(steak.food, Some((8, 12.8)));
        assert!(steak.requires_hunger);
        assert_eq!(steak.start, StartCondition::Hunger);
        let gapple = consumable("minecraft:golden_apple").unwrap();
        assert!(!gapple.requires_hunger);
        assert_eq!(gapple.start, StartCondition::Always);
        assert_eq!(
            consumable("minecraft:mushroom_stew").unwrap().residue,
            Some(BOWL)
        );
        assert_eq!(
            consumable("minecraft:chorus_fruit").unwrap().cooldown,
            Some((cooldown_tag::CHORUS_FRUIT, 20))
        );
        assert!(consumable("minecraft:stone").is_none());
    }

    #[test]
    fn item_use_classifies_like_pmmp() {
        assert_eq!(
            item_use("minecraft:diamond_helmet"),
            ItemUse::Wear(crate::armor::SLOT_HEAD)
        );
        assert_eq!(
            item_use("minecraft:elytra"),
            ItemUse::Wear(crate::armor::SLOT_CHEST)
        );
        assert!(matches!(item_use("minecraft:bread"), ItemUse::Consume(_)));
        assert_eq!(item_use("minecraft:stick"), ItemUse::None);
        assert_eq!(item_use("minecraft:bow"), ItemUse::Bow);
        let ItemUse::Throw(potion) = item_use("minecraft:lingering_potion") else {
            panic!("potion persistante");
        };
        assert!(potion.linger && potion.force == 0.5);
        for name in [
            "minecraft:snowball",
            "minecraft:egg",
            "minecraft:ender_pearl",
            "minecraft:experience_bottle",
            "minecraft:splash_potion",
            "minecraft:lingering_potion",
            "minecraft:bow",
            "minecraft:trident",
            "minecraft:arrow",
        ] {
            assert!(
                crate::item_registry::network_id(name).is_some(),
                "{name} absent du registre"
            );
        }
    }

    #[test]
    fn potions_follow_pmmp() {
        assert!(potion_effects(0).is_empty());
        let healing = potion_effects(22);
        assert_eq!(healing[0].kind, EffectKind::InstantHealth);
        assert_eq!(healing[0].amplifier, 1);
        let turtle = potion_effects(37);
        assert_eq!(turtle.len(), 2);
        assert_eq!(turtle[1].kind, EffectKind::Resistance);
        assert_eq!(turtle[1].amplifier, 2);
    }

    #[test]
    fn equip_sounds_follow_the_material() {
        assert_eq!(
            armor_equip_sound("minecraft:golden_boots"),
            "armor.equip_gold"
        );
        assert_eq!(
            armor_equip_sound("minecraft:turtle_helmet"),
            "armor.equip_leather"
        );
        assert_eq!(armor_equip_sound("minecraft:elytra"), "armor.equip_elytra");
    }
}

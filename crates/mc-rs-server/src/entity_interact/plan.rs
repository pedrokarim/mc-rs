//! Ce que fait un clic droit sur un mob, selon l'objet tenu.
//!
//! La même décision sert au texte du bouton affiché au survol (clé 100 du joueur) et à
//! l'action exécutée au clic : le texte annonce toujours ce qui va se passer. Textes
//! relevés sur BDS 1.26.52.3 (`action.interact.*`, voir `dev-docs/07-ENTITY-SYSTEM.md`).

use mc_rs_proto::packets::player::ItemStack;

use crate::mob_entities::{MobEntity, MobKind};

/// Action d'un clic droit sur un mob.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Monter (texte selon la monture).
    Ride(&'static str),
    /// Nourrir : mode amour, croissance d'un petit ou soin.
    Feed,
    Tame,
    Sit,
    Stand,
    Shear,
    Milk,
    Stew,
    Dye(u8),
    Name,
    Leash,
    Unleash,
    Saddle,
    AttachChest,
    /// Armure de cheval ou tapis de lama posé sur le corps (`entity_inventory.rs`).
    EquipBody(&'static str),
    /// Inventaire de la monture qu'on chevauche (`entity_inventory.rs`).
    OpenInventory,
    Trade,
    Repair,
    /// Donner un objet à l'allay ou le lui reprendre (`allay.rs`).
    Allay,
    /// Pomme d'or donnée à un zombie-villageois sous Faiblesse (`crate::zombification`).
    Cure,
}

impl Action {
    /// Clé de traduction du bouton (clé de métadonnée 100 du joueur).
    pub fn text(self) -> &'static str {
        match self {
            Action::Ride(text) => text,
            Action::Feed => "action.interact.feed",
            Action::Tame => "action.interact.tame",
            Action::Sit => "action.interact.sit",
            Action::Stand => "action.interact.stand",
            Action::Shear => "action.interact.shear",
            Action::Milk => "action.interact.milk",
            Action::Stew => "action.interact.moostew",
            Action::Dye(_) => "action.interact.dye",
            Action::Name => "action.interact.name",
            Action::Leash => "action.interact.leash",
            Action::Unleash => "action.interact.unleash",
            Action::Saddle => "action.interact.saddle",
            Action::AttachChest => "action.interact.attachchest",
            Action::EquipBody(text) => text,
            Action::OpenInventory => "action.interact.opencontainer",
            Action::Trade => "action.interact.trade",
            Action::Allay => "action.interact.allay",
            Action::Cure => "action.interact.cure",
            Action::Repair => "action.interact.repair",
        }
    }
}

/// Joueur qui clique.
pub struct Clicker<'a> {
    pub unique_id: i64,
    pub held: &'a ItemStack,
    /// Le joueur est déjà sur une monture.
    pub riding: bool,
    /// Le joueur est accroupi (`is_sneak_held` de l'allay).
    pub sneaking: bool,
}

/// Nombre de places d'une monture (bedrock-samples, composant `minecraft:rideable`).
pub fn seat_count(kind: MobKind) -> usize {
    match kind {
        MobKind::Boat | MobKind::Camel => 2,
        MobKind::ChestBoat
        | MobKind::Minecart
        | MobKind::Pig
        | MobKind::Strider
        | MobKind::Horse
        | MobKind::Donkey
        | MobKind::Mule
        | MobKind::Llama => 1,
        _ => 0,
    }
}

/// Mob qu'une laisse peut retenir (animaux, golems ; ni monstres, ni villageois).
pub fn leashable(kind: MobKind) -> bool {
    use crate::mob_entities::MobCategory;
    match kind {
        MobKind::Villager | MobKind::WanderingTrader | MobKind::Bat => false,
        MobKind::IronGolem | MobKind::SnowGolem | MobKind::Boat | MobKind::ChestBoat => true,
        _ => {
            matches!(kind.category(), MobCategory::Passive | MobCategory::Neutral)
                && !kind.is_aquatic()
        }
    }
}

/// Indice de couleur Bedrock d'une teinture (laine, collier), `None` si ce n'est pas une teinture.
pub fn dye_color(name: &str) -> Option<u8> {
    let name = name.strip_prefix("minecraft:")?;
    Some(match name {
        "white_dye" | "bone_meal" => 0,
        "orange_dye" => 1,
        "magenta_dye" => 2,
        "light_blue_dye" => 3,
        "yellow_dye" => 4,
        "lime_dye" => 5,
        "pink_dye" => 6,
        "gray_dye" => 7,
        "light_gray_dye" => 8,
        "cyan_dye" => 9,
        "purple_dye" => 10,
        "blue_dye" | "lapis_lazuli" => 11,
        "brown_dye" | "cocoa_beans" => 12,
        "green_dye" => 13,
        "red_dye" => 14,
        "black_dye" | "ink_sac" => 15,
        _ => return None,
    })
}

/// Nom des couleurs dans l'ordre des indices (laine `minecraft:<couleur>_wool`).
pub const COLOR_NAMES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

const WOLF_FOOD: &[&str] = &[
    "minecraft:beef",
    "minecraft:cooked_beef",
    "minecraft:chicken",
    "minecraft:cooked_chicken",
    "minecraft:porkchop",
    "minecraft:cooked_porkchop",
    "minecraft:mutton",
    "minecraft:cooked_mutton",
    "minecraft:rabbit",
    "minecraft:cooked_rabbit",
    "minecraft:rotten_flesh",
];
const CAT_FOOD: &[&str] = &["minecraft:cod", "minecraft:salmon"];
const PARROT_FOOD: &[&str] = &[
    "minecraft:wheat_seeds",
    "minecraft:melon_seeds",
    "minecraft:pumpkin_seeds",
    "minecraft:beetroot_seeds",
    "minecraft:torchflower_seeds",
    "minecraft:pitcher_pod",
];
/// Nourriture des chevaux, ânes et mulets (bedrock-samples `horse.json`, `minecraft:healable`).
const HORSE_FOOD: &[&str] = &[
    "minecraft:wheat",
    "minecraft:sugar",
    "minecraft:hay_block",
    "minecraft:apple",
    "minecraft:carrot",
    "minecraft:golden_carrot",
    "minecraft:golden_apple",
    "minecraft:enchanted_golden_apple",
];

/// Item qui sert à apprivoiser cette espèce.
pub fn taming_food(kind: MobKind) -> &'static [&'static str] {
    match kind {
        MobKind::Wolf => &["minecraft:bone"],
        MobKind::Cat => CAT_FOOD,
        MobKind::Parrot => PARROT_FOOD,
        _ => &[],
    }
}

/// Item que l'espèce mange (mode amour, croissance, soin).
pub fn eats(kind: MobKind, name: &str) -> bool {
    match kind {
        MobKind::Wolf => WOLF_FOOD.contains(&name),
        MobKind::Cat => CAT_FOOD.contains(&name),
        MobKind::Horse | MobKind::Donkey | MobKind::Mule => HORSE_FOOD.contains(&name),
        _ => kind.tempting_items().contains(&name),
    }
}

/// Mob qui se monte sans être apprivoisé ni sellé.
pub fn ride_text(mob: &MobEntity) -> Option<&'static str> {
    let s = &mob.state;
    match mob.kind {
        MobKind::Boat | MobKind::ChestBoat => Some("action.interact.ride.boat"),
        MobKind::Minecart => Some("action.interact.ride.minecart"),
        MobKind::Pig | MobKind::Camel if s.saddled => Some("action.interact.ride.horse"),
        MobKind::Strider if s.saddled => Some("action.interact.ride.strider"),
        MobKind::Horse | MobKind::Donkey | MobKind::Mule | MobKind::Llama => {
            if s.owner.is_some() {
                Some("action.interact.ride.horse")
            } else {
                Some("action.interact.mount")
            }
        }
        _ => None,
    }
}

/// Action d'un clic droit, ou `None` si le clic ne fait rien.
pub fn plan(mob: &MobEntity, clicker: &Clicker) -> Option<Action> {
    let held = crate::item_registry::item_name_by_id(clicker.held.id).unwrap_or("");
    let kind = mob.kind;
    let s = &mob.state;
    let adult = !mob.baby;
    let owned = s.owner == Some(clicker.unique_id);

    // BDS 1.26.66.1 (`ownclick.json`, `chestents2.json`) : le cavalier d'une monture apprivoisée ou
    // le passager d'un bateau à coffre ouvre son inventaire d'un clic, quel que soit l'objet en main,
    // comme quiconque clique sur un wagonnet à coffre.
    if super::entity_inventory::can_open(mob, clicker.unique_id) {
        return Some(Action::OpenInventory);
    }
    // Laisse : un mob tenu se détache, quel que soit l'objet en main.
    if s.leash_holder == Some(clicker.unique_id) {
        return Some(Action::Unleash);
    }
    if held == "minecraft:lead"
        && s.leash_holder.is_none()
        && leashable(kind)
        && s.riders.is_empty()
    {
        return Some(Action::Leash);
    }
    if held == "minecraft:name_tag"
        && name_tag_text(clicker.held).is_some()
        && kind != MobKind::ArmorStand
    {
        return Some(Action::Name);
    }

    match kind {
        MobKind::ZombieVillager => {
            return crate::zombification::can_cure(mob, held).then_some(Action::Cure);
        }
        MobKind::Allay => {
            let hand = mob.equipment.mainhand.as_ref();
            return (!clicker.sneaking && super::allay::can_interact(clicker.held, hand))
                .then_some(Action::Allay);
        }
        MobKind::Villager | MobKind::WanderingTrader => {
            let villager = s.villager.as_ref()?;
            let trades = super::trading::has_trades(villager);
            return (adult && trades && villager.trading_with.is_none()).then_some(Action::Trade);
        }
        MobKind::Sheep if adult && !mob.sheared => {
            if held == "minecraft:shears" {
                return Some(Action::Shear);
            }
            if let Some(color) = dye_color(held) {
                if color != s.color {
                    return Some(Action::Dye(color));
                }
            }
        }
        MobKind::Cow | MobKind::Goat if adult && held == "minecraft:bucket" => {
            return Some(Action::Milk);
        }
        MobKind::Mooshroom if adult => match held {
            "minecraft:bucket" => return Some(Action::Milk),
            "minecraft:bowl" => return Some(Action::Stew),
            "minecraft:shears" => return Some(Action::Shear),
            _ => {}
        },
        MobKind::Wolf | MobKind::Cat | MobKind::Parrot => {
            if s.owner.is_none() {
                if adult && taming_food(kind).contains(&held) {
                    return Some(Action::Tame);
                }
                return None;
            }
            if !owned {
                return None;
            }
            if eats(kind, held) && can_eat(mob) {
                return Some(Action::Feed);
            }
            // BDS 1.26.70.3 (suite `objets`, `equipement-de-monture-wolf_armor`) : l'armure va sur le loup du
            // joueur.
            if kind == MobKind::Wolf
                && adult
                && held == "minecraft:wolf_armor"
                && mob.equipment.body.is_none()
            {
                return Some(Action::EquipBody("action.interact.equipwolfarmor"));
            }
            if kind == MobKind::Wolf {
                if let Some(color) = dye_color(held) {
                    if color != s.color {
                        return Some(Action::Dye(color));
                    }
                }
            }
            return Some(if s.sitting {
                Action::Stand
            } else {
                Action::Sit
            });
        }
        MobKind::IronGolem if held == "minecraft:iron_ingot" => {
            let hurt = mob
                .base
                .attributes
                .iter()
                .any(|a| a.name == "minecraft:health" && a.current < kind.max_health());
            return hurt.then_some(Action::Repair);
        }
        // Habillé par `armor_stand.rs`, sans bouton d'action.
        MobKind::ArmorStand => return None,
        _ => {}
    }

    // Selle et coffre avant la nourriture : un cochon sellé se monte même avec une carotte.
    let rideable_with_saddle = matches!(kind, MobKind::Pig | MobKind::Strider | MobKind::Camel);
    let horse_like = matches!(kind, MobKind::Horse | MobKind::Donkey | MobKind::Mule);
    if held == "minecraft:saddle"
        && adult
        && !s.saddled
        && (rideable_with_saddle || (horse_like && s.owner.is_some()))
    {
        return Some(Action::Saddle);
    }
    if held == "minecraft:chest"
        && adult
        && !s.chested
        && s.owner.is_some()
        && matches!(kind, MobKind::Donkey | MobKind::Mule | MobKind::Llama)
    {
        return Some(Action::AttachChest);
    }
    // BDS 1.26.66.1 (`llamainv.json`) : armure sur un cheval apprivoisé, tapis sur un lama apprivoisé.
    if adult && s.owner.is_some() && mob.equipment.body.is_none() {
        if kind == MobKind::Horse && super::entity_inventory::is_horse_armor(held) {
            return Some(Action::EquipBody("action.interact.equiphorsearmor"));
        }
        if kind == MobKind::Llama && super::entity_inventory::is_llama_carpet(held) {
            return Some(Action::EquipBody("action.interact.equipcarpet"));
        }
    }
    // BDS 1.26.70.3 (suite `objets`, `equipement-de-monture-*_harness`) : harnais sur le happy ghast adulte, sans
    // qu'il soit apprivoisé.
    if kind == MobKind::HappyGhast
        && adult
        && mob.equipment.body.is_none()
        && super::entity_inventory::is_harness(held)
    {
        return Some(Action::EquipBody("action.interact.equipharness"));
    }
    if eats(kind, held) && can_eat(mob) {
        return Some(Action::Feed);
    }
    if !clicker.riding && adult && s.riders.len() < seat_count(kind) && s.leash_holder.is_none() {
        if let Some(text) = ride_text(mob) {
            return Some(Action::Ride(text));
        }
    }
    None
}

/// L'animal accepte de manger : petit (croissance), adulte reproductible prêt, ou blessé.
pub fn can_eat(mob: &MobEntity) -> bool {
    if mob.baby {
        return true;
    }
    let ready = mob.kind.is_breedable() && mob.in_love == 0 && mob.breed_cooldown == 0;
    let tame_required = matches!(mob.kind, MobKind::Wolf | MobKind::Cat);
    if ready && (!tame_required || mob.state.owner.is_some()) {
        return true;
    }
    mob.base
        .attributes
        .iter()
        .any(|a| a.name == "minecraft:health" && a.current < mob.kind.max_health())
}

/// Nom donné par une étiquette renommée sur l'enclume (`display.Name`).
pub fn name_tag_text(item: &ItemStack) -> Option<String> {
    use mc_rs_nbt::NbtTag;
    let extra = crate::item_extra_data::ItemExtraData::parse(&item.extra_data)?;
    let nbt = extra.nbt?;
    let Some(NbtTag::Compound(display)) = nbt.get("display") else {
        return None;
    };
    match display.get("Name") {
        Some(NbtTag::String(name)) if !name.is_empty() => Some(name.clone()),
        _ => None,
    }
}

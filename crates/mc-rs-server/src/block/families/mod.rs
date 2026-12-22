//! Familles de blocs : à chaque nom de la palette, son comportement (`behavior_for`).

pub mod attached;
pub mod bubble;
pub mod cake;
pub mod connections;
pub mod crops;
pub mod fire;
pub mod gravity;
pub mod ground;
pub mod infested;
pub mod note;
pub mod openable;
pub mod ores;
pub mod oriented;
pub mod plants;
pub mod scaffolding;
pub mod small_plants;
pub mod snow;
pub mod switches;
pub mod tools;
pub mod ui;

use super::behavior::{Behavior, PlaceContext};
use super::facing::{self, Facing};
use super::physics::{self, Support};
use super::state;
use super::world::BlockWorld;

/// PMMP `Block::getAdjacentSupportType($face)` : appui offert par le voisin du côté `face`, sur sa face tournée
/// vers ce bloc.
pub fn adjacent_support(w: &BlockWorld, pos: [i32; 3], face: Facing) -> Support {
    physics::support(w.get(face.side(pos)), face.opposite())
}

/// PMMP `Player::getHorizontalFacing` du joueur qui pose.
pub fn player_facing(ctx: &PlaceContext) -> Option<Facing> {
    ctx.player
        .map(|p| facing::horizontal_facing_from_yaw(p.yaw))
}

/// Eau, source ou courante.
fn is_water(id: u32) -> bool {
    matches!(state::short_name(id), "water" | "flowing_water")
}

static DOOR: openable::Door = openable::Door;
static TRAPDOOR: openable::Trapdoor = openable::Trapdoor;
static FENCE_GATE: openable::FenceGate = openable::FenceGate;
static BUTTON: switches::Button = switches::Button;
static LEVER: switches::Lever = switches::Lever;
static PILLAR: oriented::Pillar = oriented::Pillar;
static FACES_OPPOSITE: oriented::FacesOppositePlayer = oriented::FacesOppositePlayer;
static FACES_CLICKED: oriented::FacesClickedFace = oriented::FacesClickedFace;
static FLOOR_CORAL_FAN: oriented::FloorCoralFan = oriented::FloorCoralFan;
static MOB_HEAD: oriented::MobHead = oriented::MobHead;
static ANVIL: oriented::Anvil = oriented::Anvil;
static STAIRS: oriented::Stairs = oriented::Stairs;
static SLAB: oriented::Slab = oriented::Slab;
static ATTACHED: attached::Attached = attached::Attached;
static CROP: crops::Crop = crops::Crop;
static STEM: crops::Stem = crops::Stem;
static NETHER_WART: crops::NetherWart = crops::NetherWart;
static SWEET_BERRY_BUSH: crops::SweetBerryBush = crops::SweetBerryBush;
static COCOA: crops::Cocoa = crops::Cocoa;
static SAPLING: plants::Sapling = plants::Sapling;
static SUGARCANE: plants::Sugarcane = plants::Sugarcane;
static SCAFFOLDING: scaffolding::Scaffolding = scaffolding::Scaffolding;
static CACTUS: plants::Cactus = plants::Cactus;
static BAMBOO: plants::Bamboo = plants::Bamboo;
static BAMBOO_SAPLING: plants::BambooSapling = plants::BambooSapling;
static KELP: plants::Kelp = plants::Kelp;
static CAVE_VINES: plants::CaveVines = plants::CaveVines;
static VINE: plants::Vine = plants::Vine;
static FROG_SPAWN: small_plants::FrogSpawn = small_plants::FrogSpawn;
static PALE_HANGING_MOSS: small_plants::PaleHangingMoss = small_plants::PaleHangingMoss;
static SHELF_MUSHROOM: small_plants::ShelfMushroom = small_plants::ShelfMushroom;
static TURTLE_EGG: small_plants::TurtleEgg = small_plants::TurtleEgg;
static GRASS: ground::Grass = ground::Grass;
static MYCELIUM: ground::Mycelium = ground::Mycelium;
static DIRT: ground::Dirt = ground::Dirt;
static FARMLAND: ground::Farmland = ground::Farmland;
static GRASS_PATH: ground::GrassPath = ground::GrassPath;
static LEAVES: ground::Leaves = ground::Leaves;
static FIRE: fire::Fire = fire::Fire;
static SOUL_FIRE: fire::SoulFire = fire::SoulFire;
static TNT: fire::Tnt = fire::Tnt;
static FALLABLE: gravity::Fallable = gravity::Fallable;
static DRAGON_EGG: gravity::DragonEgg = gravity::DragonEgg;
static CONCRETE_POWDER: gravity::ConcretePowder = gravity::ConcretePowder;
static ICE: snow::Ice = snow::Ice;
static FROSTED_ICE: snow::FrostedIce = snow::FrostedIce;
static SNOW_LAYER: snow::SnowLayer = snow::SnowLayer;
static CAKE: cake::Cake = cake::Cake;
static CAKE_WITH_CANDLE: cake::CakeWithCandle = cake::CakeWithCandle;
static COLUMN_BASE: bubble::ColumnBase = bubble::ColumnBase;
static BUBBLE_COLUMN: bubble::BubbleColumn = bubble::BubbleColumn;
static NOTE: note::Note = note::Note;
static TORCH: attached::Torch = attached::Torch;
static LADDER: attached::Ladder = attached::Ladder;
static CORAL_PLANT: attached::CoralPlant = attached::CoralPlant;
static CORAL_BLOCK: attached::CoralBlock = attached::CoralBlock;
static MULTI_FACE: attached::MultiFace = attached::MultiFace;
static FENCE: connections::Fence = connections::Fence;
static THIN: connections::Thin = connections::Thin;
static WALL: connections::Wall = connections::Wall;
static CHORUS_PLANT: connections::ChorusPlant = connections::ChorusPlant;

/// Comportement d'un état (`short` : nom sans `minecraft:`).
pub fn behavior_for(short: &str, id: u32) -> Option<&'static dyn Behavior> {
    if short == "vault" {
        return Some(&super::vault::VaultBehavior);
    }
    if matches!(short, "suspicious_sand" | "suspicious_gravel") {
        return Some(&super::brushable::BrushableBehavior);
    }
    if short == "trial_spawner" {
        return Some(&super::trial_spawner::TrialSpawnerBehavior);
    }
    if let Some(b) = super::sign::behavior_for(short) {
        return Some(b);
    }
    if let Some(b) = super::tiles::behavior_for(short) {
        return Some(b);
    }
    if let Some(b) = ui::behavior_for(short) {
        return Some(b);
    }
    if let Some(b) = super::redstone::behavior_for(short, id) {
        return Some(b);
    }
    if let Some(b) = ores::behavior_for(short) {
        return Some(b);
    }
    if state::has(id, "door_hinge_bit") {
        return Some(&DOOR);
    }
    if short.ends_with("trapdoor") && state::has(id, "upside_down_bit") {
        return Some(&TRAPDOOR);
    }
    if state::has(id, "in_wall_bit") {
        return Some(&FENCE_GATE);
    }
    if state::has(id, "button_pressed_bit") {
        return Some(&BUTTON);
    }
    if connections::is_fence(id) {
        return Some(&FENCE);
    }
    if connections::is_thin(id) {
        return Some(&THIN);
    }
    if connections::is_wall(id) {
        return Some(&WALL);
    }
    if short == "chorus_plant" {
        return Some(&CHORUS_PLANT);
    }
    match short {
        "jukebox" => return Some(&super::jukebox::JUKEBOX),
        "wheat" | "carrots" | "potatoes" | "beetroot" => return Some(&CROP),
        "melon_stem" | "pumpkin_stem" => return Some(&STEM),
        "nether_wart" => return Some(&NETHER_WART),
        "sweet_berry_bush" => return Some(&SWEET_BERRY_BUSH),
        "cocoa" => return Some(&COCOA),
        "reeds" => return Some(&SUGARCANE),
        "scaffolding" => return Some(&SCAFFOLDING),
        "cactus" => return Some(&CACTUS),
        "bamboo" => return Some(&BAMBOO),
        "bamboo_sapling" => return Some(&BAMBOO_SAPLING),
        "kelp" => return Some(&KELP),
        "cave_vines" => return Some(&CAVE_VINES),
        "vine" => return Some(&VINE),
        "frog_spawn" => return Some(&FROG_SPAWN),
        "pale_hanging_moss" => return Some(&PALE_HANGING_MOSS),
        "shelf_mushroom" => return Some(&SHELF_MUSHROOM),
        "turtle_egg" => return Some(&TURTLE_EGG),
        "grass_block" => return Some(&GRASS),
        "fire" => return Some(&FIRE),
        "soul_fire" => return Some(&SOUL_FIRE),
        "tnt" | "underwater_tnt" => return Some(&TNT),
        "mycelium" => return Some(&MYCELIUM),
        "dirt" | "coarse_dirt" | "dirt_with_roots" => return Some(&DIRT),
        "farmland" => return Some(&FARMLAND),
        "grass_path" => return Some(&GRASS_PATH),
        "sand" | "red_sand" | "gravel" => return Some(&FALLABLE),
        "dragon_egg" => return Some(&DRAGON_EGG),
        s if s.ends_with("_concrete_powder") => return Some(&CONCRETE_POWDER),
        "ice" => return Some(&ICE),
        "frosted_ice" => return Some(&FROSTED_ICE),
        "snow_layer" => return Some(&SNOW_LAYER),
        "cake" => return Some(&CAKE),
        s if s.ends_with("candle_cake") => return Some(&CAKE_WITH_CANDLE),
        "soul_sand" | "magma" => return Some(&COLUMN_BASE),
        "bubble_column" => return Some(&BUBBLE_COLUMN),
        "noteblock" => return Some(&NOTE),
        "tube_coral_block" | "brain_coral_block" | "bubble_coral_block" | "fire_coral_block"
        | "horn_coral_block" => return Some(&CORAL_BLOCK),
        "tube_coral" | "brain_coral" | "bubble_coral" | "fire_coral" | "horn_coral" => {
            return Some(&CORAL_PLANT)
        }
        "glow_lichen" | "sculk_vein" | "resin_clump" => return Some(&MULTI_FACE),
        _ if state::has(id, "persistent_bit") && state::has(id, "update_bit") => {
            return Some(&LEAVES)
        }
        s if s.ends_with("_sapling") && state::has(id, "age_bit") => return Some(&SAPLING),
        _ => {}
    }
    if state::has(id, "torch_facing_direction") {
        return Some(&TORCH);
    }
    if short == "ladder" {
        return Some(&LADDER);
    }
    if short == "lever" {
        return Some(&LEVER);
    }
    if short.ends_with("_stairs") && state::has(id, "weirdo_direction") {
        return Some(&STAIRS);
    }
    if short.ends_with("_slab") && state::has(id, "minecraft:vertical_half") {
        return Some(&SLAB);
    }
    if matches!(short, "anvil" | "chipped_anvil" | "damaged_anvil") {
        return Some(&ANVIL);
    }
    if oriented::faces_opposite_player(short) {
        return Some(&FACES_OPPOSITE);
    }
    if oriented::faces_clicked_face(short) {
        return Some(&FACES_CLICKED);
    }
    if oriented::is_mob_head(short) && state::has(id, "facing_direction") {
        return Some(&MOB_HEAD);
    }
    if state::has(id, "coral_fan_direction") {
        return Some(&FLOOR_CORAL_FAN);
    }
    if state::has(id, "pillar_axis") && short != "purpur_block" {
        return Some(&PILLAR);
    }
    if crate::block_attachment::attachment_rule(short).is_some() {
        return Some(&ATTACHED);
    }
    None
}

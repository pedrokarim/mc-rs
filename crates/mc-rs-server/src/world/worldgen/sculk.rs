//! Plaques de sculk de la génération (`SculkPatchFeature`, `SculkSpreader` et les comportements du sculk de BDS
//! 1.26.52.3, Linux, adresses de l'image). Le code de BDS suit celui de Java (`SculkSpreader`, `SculkBlock`,
//! `SculkVeinBlock`, `MultifaceSpreader`) ; les écarts relevés sont notés au fil des fonctions.
//!
//! - `SculkPatchFeature::place` (0xd402240) : départ refusé si le bloc n'est ni du sculk ni une veine, ni de l'air
//!   ou de l'eau source entourée d'au moins un bloc plein (octet 0x71 de l'état, rendu par « cube plein » comme
//!   dans `outpost.rs`). Puis `growth_rounds + spread_rounds` tours : `cursor_count` curseurs de
//!   `charge_amount`, `spread_attempts` mises à jour (veines étendues pendant les `spread_rounds` premiers
//!   tours), curseurs effacés. Catalyseur au départ si `nextFloat() <= central_block_placement_chance` et que le
//!   bloc du dessous est plein ; enfin `nextInt(max - min + 1) + min` hurleurs (x puis z en `nextInt(5) - 2`) sur
//!   de l'air posé sur une face pleine.
//! - Répandeur de la génération (constructeur 0xd048190) : coût d'une pousse 50, rayon sans pousse 1, perte de
//!   charge une fois sur 5, perte supplémentaire une fois sur 10 ; blocs remplaçables de 0xd048280.
//! - Mise à jour des curseurs (0xd0493c0), voir [`Spreader::update_cursors`].

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::block::facing::Facing;
use crate::block::physics;
use crate::block::state;
use crate::world::block_registry::BLOCKS;
use crate::world::worldgen::bedrock_random::BedrockRandom;

/// Monde lu et modifié par une plaque.
pub trait SculkWorld {
    fn get(&mut self, x: i32, y: i32, z: i32) -> u32;
    fn set(&mut self, x: i32, y: i32, z: i32, block: u32);
}

/// Réglages d'une feature `minecraft:sculk_patch_feature`.
pub struct PatchConfig {
    pub cursor_count: i32,
    pub charge_amount: i32,
    pub spread_attempts: i32,
    pub growth_rounds: i32,
    pub spread_rounds: i32,
    pub catalyst_chance: f32,
    /// `extra_growth_chance` : nombre de hurleurs, bornes comprises.
    pub extra_growth: (i32, i32),
}

/// `minecraft:sculk_patch_feature_ancient_city` (pack vanilla 1.19.30), posée par l'élément de pool
/// `minecraft:sculk_catalyst_with_patches_city` des cités antiques.
pub const ANCIENT_CITY: PatchConfig = PatchConfig {
    cursor_count: 10,
    charge_amount: 32,
    spread_attempts: 64,
    growth_rounds: 0,
    spread_rounds: 1,
    catalyst_chance: 0.5,
    extra_growth: (1, 3),
};

/// Directions de BDS : bas, haut, nord, sud, ouest, est.
const OFFSETS: [(i32, i32, i32); 6] = [
    (0, -1, 0),
    (0, 1, 0),
    (0, 0, -1),
    (0, 0, 1),
    (-1, 0, 0),
    (1, 0, 0),
];
const FACINGS: [Facing; 6] = [
    Facing::Down,
    Facing::Up,
    Facing::North,
    Facing::South,
    Facing::West,
    Facing::East,
];
/// Bit de chaque direction dans `multi_face_direction_bits` (table 0xf71ca50, remplie en 0xd078f8d).
const FACE_BITS: [i32; 6] = [1, 2, 16, 4, 8, 32];
/// Ordre des directions des boucles de BDS : haut, bas, nord, sud, ouest, est.
const LOOP_ORDER: [usize; 6] = [1, 0, 2, 3, 4, 5];
/// Les 18 voisins sans coin (table 0x1d7b808 : y, puis x, puis z).
const NEIGHBOURS: [(i32, i32, i32); 18] = [
    (-1, -1, 0),
    (0, -1, -1),
    (0, -1, 0),
    (0, -1, 1),
    (1, -1, 0),
    (-1, 0, -1),
    (-1, 0, 0),
    (-1, 0, 1),
    (0, 0, -1),
    (0, 0, 1),
    (1, 0, -1),
    (1, 0, 0),
    (1, 0, 1),
    (-1, 1, 0),
    (0, 1, -1),
    (0, 1, 0),
    (0, 1, 1),
    (1, 1, 0),
];

/// Types de propagation d'une veine (`MultifaceSpreader`) : même case, même plan, contournement.
#[derive(Clone, Copy)]
enum SpreadType {
    SamePosition,
    SamePlane,
    WrapAround,
}

/// Répandeur des veines depuis un bloc de sculk (0xf71ccc0, rempli en 0xd078fe0).
const DEFAULT_SPREAD: &[SpreadType] = &[
    SpreadType::SamePosition,
    SpreadType::SamePlane,
    SpreadType::WrapAround,
];
/// Répandeur « même case » des curseurs neufs (0xf71cca8).
const SAME_SPACE_SPREAD: &[SpreadType] = &[SpreadType::SamePosition];

/// Faces d'un curseur : aucune encore lue (`-1` chez BDS, `null` chez Java), celles d'un bloc de sculk (`-2`,
/// ensemble vide chez Java), ou celles d'une veine.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Facings {
    Unset,
    Sculk,
    Bits(i32),
}

struct Ids {
    air: u32,
    water: u32,
    sculk: u32,
    catalyst: u32,
    moving_block: u32,
    sensor: u32,
    shrieker: u32,
    /// Veine de chaque combinaison de faces.
    veins: [u32; 64],
    /// Faces de chaque état, `None` hors des veines.
    vein_bits: HashMap<u32, i32>,
    /// Blocs remplaçables par du sculk (0xd048280), par état.
    replaceable: Vec<bool>,
}

/// Blocs que le répandeur de la génération change en sculk (0xd048280), dans l'ordre de BDS. Sept poignées n'ont
/// pas de nom résolu par leur hash : pierre, ardoise des abîmes, sable, sable rouge, calcite, grès rouge et boue,
/// déduites de leur place dans la liste, qui suit le tag Java `sculk_replaceable_world_gen`.
const REPLACEABLE: &[&str] = &[
    "minecraft:stone",
    "minecraft:granite",
    "minecraft:diorite",
    "minecraft:andesite",
    "minecraft:tuff",
    "minecraft:deepslate",
    "minecraft:grass_block",
    "minecraft:podzol",
    "minecraft:dirt",
    "minecraft:coarse_dirt",
    "minecraft:mycelium",
    "minecraft:dirt_with_roots",
    "minecraft:moss_block",
    "minecraft:pale_moss_block",
    "minecraft:hardened_clay",
    "minecraft:white_terracotta",
    "minecraft:orange_terracotta",
    "minecraft:magenta_terracotta",
    "minecraft:light_blue_terracotta",
    "minecraft:yellow_terracotta",
    "minecraft:lime_terracotta",
    "minecraft:pink_terracotta",
    "minecraft:gray_terracotta",
    "minecraft:light_gray_terracotta",
    "minecraft:cyan_terracotta",
    "minecraft:purple_terracotta",
    "minecraft:blue_terracotta",
    "minecraft:brown_terracotta",
    "minecraft:green_terracotta",
    "minecraft:red_terracotta",
    "minecraft:black_terracotta",
    "minecraft:crimson_nylium",
    "minecraft:warped_nylium",
    "minecraft:netherrack",
    "minecraft:basalt",
    "minecraft:blackstone",
    "minecraft:sand",
    "minecraft:red_sand",
    "minecraft:gravel",
    "minecraft:soul_sand",
    "minecraft:soul_soil",
    "minecraft:calcite",
    "minecraft:smooth_basalt",
    "minecraft:clay",
    "minecraft:dripstone_block",
    "minecraft:end_stone",
    "minecraft:sandstone",
    "minecraft:red_sandstone",
    "minecraft:mud",
    "minecraft:muddy_mangrove_roots",
    "minecraft:deepslate_bricks",
    "minecraft:deepslate_tiles",
    "minecraft:cobbled_deepslate",
    "minecraft:cracked_deepslate_bricks",
    "minecraft:cracked_deepslate_tiles",
    "minecraft:polished_deepslate",
    "minecraft:sulfur",
    "minecraft:cinnabar",
];

static IDS: LazyLock<Ids> = LazyLock::new(|| {
    let vein = BLOCKS.get("minecraft:sculk_vein");
    let mut veins = [vein; 64];
    let mut vein_bits = HashMap::new();
    for (bits, slot) in veins.iter_mut().enumerate() {
        let id = state::with_int(vein, "multi_face_direction_bits", bits as i32)
            .expect("veine de sculk à 6 faces");
        *slot = id;
        vein_bits.insert(id, bits as i32);
    }
    let mut replaceable = vec![false; state::state_count() as usize];
    for name in REPLACEABLE {
        for id in state::states_of(name) {
            replaceable[id as usize] = true;
        }
    }
    let shrieker = BLOCKS.get("minecraft:sculk_shrieker");
    Ids {
        air: BLOCKS.air,
        water: BLOCKS.get("minecraft:water"),
        sculk: BLOCKS.get("minecraft:sculk"),
        catalyst: BLOCKS.get("minecraft:sculk_catalyst"),
        moving_block: BLOCKS.get("minecraft:moving_block"),
        sensor: BLOCKS.get("minecraft:sculk_sensor"),
        shrieker: state::with_bool(shrieker, "can_summon", true).unwrap_or(shrieker),
        veins,
        vein_bits,
        replaceable,
    }
});

fn ids() -> &'static Ids {
    &IDS
}

fn add(p: (i32, i32, i32), d: (i32, i32, i32)) -> (i32, i32, i32) {
    (p.0 + d.0, p.1 + d.1, p.2 + d.2)
}

fn step(p: (i32, i32, i32), dir: usize) -> (i32, i32, i32) {
    add(p, OFFSETS[dir])
}

fn opposite(dir: usize) -> usize {
    dir ^ 1
}

fn get(world: &mut impl SculkWorld, p: (i32, i32, i32)) -> u32 {
    world.get(p.0, p.1, p.2)
}

fn set(world: &mut impl SculkWorld, p: (i32, i32, i32), block: u32) {
    world.set(p.0, p.1, p.2, block)
}

fn vein_bits(block: u32) -> Option<i32> {
    ids().vein_bits.get(&block).copied()
}

fn is_vein(block: u32) -> bool {
    vein_bits(block).is_some()
}

/// Face `dir` d'une veine (0xd066420) ; faux pour un autre bloc.
fn has_face(block: u32, dir: usize) -> bool {
    vein_bits(block).is_some_and(|bits| bits & FACE_BITS[dir] != 0)
}

/// Face `face` du bloc pleine (`isFaceSturdy`).
fn sturdy(block: u32, face: usize) -> bool {
    physics::support(block, FACINGS[face]).is_full()
}

fn is_water_source(block: u32) -> bool {
    matches!(
        BLOCKS.name_for(block),
        Some("minecraft:water" | "minecraft:flowing_water")
    ) && state::get_int(block, "liquid_depth") == Some(0)
}

/// Air ou eau source (0xd042810).
fn air_or_water_source(block: u32) -> bool {
    block == ids().air || is_water_source(block)
}

/// Le curseur peut-il passer de `from` à `to`, voisins sans coin (Java `isMovementUnobstructed`) : en diagonale,
/// il faut qu'une des deux cases de l'angle ne présente pas de face pleine.
fn movement_unobstructed(
    world: &mut impl SculkWorld,
    from: (i32, i32, i32),
    to: (i32, i32, i32),
) -> bool {
    let d = (to.0 - from.0, to.1 - from.1, to.2 - from.2);
    if d.0.abs() + d.1.abs() + d.2.abs() == 1 {
        return true;
    }
    let y_dir = if d.1 > 0 { 1 } else { 0 };
    let z_dir = if d.2 > 0 { 3 } else { 2 };
    let x_dir = if d.0 > 0 { 5 } else { 4 };
    let (a, b) = if d.0 == 0 {
        (y_dir, z_dir)
    } else if d.1 == 0 {
        (x_dir, z_dir)
    } else {
        (x_dir, y_dir)
    };
    let blocked = |world: &mut dyn FnMut((i32, i32, i32)) -> u32, dir: usize| {
        sturdy(world(step(from, dir)), opposite(dir))
    };
    let mut read = |p| get(world, p);
    !(blocked(&mut read, a) && blocked(&mut read, b))
}

/// Une face de la veine `vein` en `pos` touche-t-elle un bloc remplaçable (Java `hasSubstrateAccess`, avec les
/// blocs du répandeur chez BDS) ?
fn has_substrate(world: &mut impl SculkWorld, vein: u32, pos: (i32, i32, i32)) -> bool {
    LOOP_ORDER
        .iter()
        .any(|&dir| has_face(vein, dir) && ids().replaceable[get(world, step(pos, dir)) as usize])
}

/// État posé par une veine qui s'étend sur la face `face` de `pos` où se trouve `current` (0xd065fe0) : la veine
/// garde ses faces, s'accroche à un bloc dont la face tournée vers elle est pleine ; `current` inchangé sinon.
fn state_for_placement(
    world: &mut impl SculkWorld,
    current: u32,
    pos: (i32, i32, i32),
    face: usize,
) -> u32 {
    let base = match vein_bits(current) {
        Some(bits) if bits & FACE_BITS[face] != 0 => return current,
        Some(bits) => bits,
        None => 0,
    };
    if !sturdy(get(world, step(pos, face)), opposite(face)) {
        return current;
    }
    ids().veins[(base | FACE_BITS[face]) as usize]
}

/// Une veine peut-elle s'étendre sur la face `face` de `pos` (0xd04b610) : pas devant du sculk, un catalyseur
/// ou un piston en mouvement, et sur de l'air, de l'eau source ou une veine (0xd0694d0).
fn can_spread_into(world: &mut impl SculkWorld, pos: (i32, i32, i32), face: usize) -> bool {
    let front = get(world, step(pos, face));
    let ids = ids();
    if front == ids.sculk || front == ids.catalyst || front == ids.moving_block {
        return false;
    }
    let current = get(world, pos);
    air_or_water_source(current) || is_vein(current)
}

/// Case et face où une veine s'étend depuis la face `from` de `pos`, vers `to` (0xd0680f0).
fn spread_pos(
    world: &mut impl SculkWorld,
    types: &[SpreadType],
    source: u32,
    pos: (i32, i32, i32),
    from: usize,
    to: usize,
) -> Option<((i32, i32, i32), usize)> {
    // `canSpreadFrom` (0xd04b700), puis `isOtherBlockValidAsSource` (0xd04b730).
    if is_vein(source) && !has_face(source, from) {
        return None;
    }
    if to == from || to == opposite(from) {
        return None;
    }
    if is_vein(source) && (!has_face(source, from) || has_face(source, to)) {
        return None;
    }
    for t in types {
        let (target, face) = match t {
            SpreadType::SamePosition => (pos, to),
            SpreadType::SamePlane => (step(pos, to), from),
            SpreadType::WrapAround => (step(step(pos, to), from), opposite(to)),
        };
        if can_spread_into(world, target, face) {
            let current = get(world, target);
            if state_for_placement(world, current, target, face) != current {
                return Some((target, face));
            }
        }
    }
    None
}

/// Étend une veine depuis chaque face du bloc `source` en `pos` (0xd069030 pour chaque face) ; rend le nombre de
/// veines posées ou agrandies.
fn spread_all(
    world: &mut impl SculkWorld,
    types: &[SpreadType],
    source: u32,
    pos: (i32, i32, i32),
) -> u32 {
    let mut count = 0;
    for &from in &LOOP_ORDER {
        for &to in &LOOP_ORDER {
            if let Some((target, face)) = spread_pos(world, types, source, pos, from, to) {
                let current = get(world, target);
                let placed = state_for_placement(world, current, target, face);
                if placed != current {
                    set(world, target, placed);
                    count += 1;
                }
            }
        }
    }
    count
}

/// Ôte la face `dir` de la veine `vein` en `pos`, et la veine si elle n'en a plus (0xd067aa0).
fn remove_face(world: &mut impl SculkWorld, vein: u32, pos: (i32, i32, i32), dir: usize) {
    let bits = vein_bits(vein).unwrap_or(0) & !FACE_BITS[dir];
    let block = if bits != 0 {
        ids().veins[bits as usize]
    } else {
        ids().air
    };
    set(world, pos, block);
}

/// Veine déchargée (0xd043f60) : chaque face posée contre du sculk disparaît.
fn vein_discharged(world: &mut impl SculkWorld, pos: (i32, i32, i32)) {
    for &dir in &LOOP_ORDER {
        let vein = get(world, pos);
        if !is_vein(vein) {
            return;
        }
        if has_face(vein, dir) && get(world, step(pos, dir)) == ids().sculk {
            remove_face(world, vein, pos, dir);
        }
    }
}

/// Six directions mélangées (`Direction::allShuffled`, 0xb5aaaa0).
fn all_shuffled(rng: &mut BedrockRandom) -> [usize; 6] {
    let mut dirs = if rng.next_u32() & 1 == 0 {
        [0, 1, 2, 3, 4, 5]
    } else {
        [1, 0, 2, 3, 4, 5]
    };
    for i in 2..6 {
        let j = (rng.next_u32() % (i as u32 + 1)) as usize;
        if j != i {
            dirs[i] = dirs[j];
            dirs[j] = i;
        }
    }
    dirs
}

/// Comportement du bloc sous un curseur (vtables 0xf43d688 par défaut, 0xf43d6d0 sculk, 0xf43d718 veine).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Behaviour {
    Default,
    Sculk,
    Vein,
}

impl Behaviour {
    fn of(block: u32) -> Self {
        if block == ids().sculk {
            Behaviour::Sculk
        } else if is_vein(block) {
            Behaviour::Vein
        } else {
            Behaviour::Default
        }
    }
}

/// Curseur de charge (0x1c octets chez BDS : position, charge, délais de mise à jour et de perte, faces).
#[derive(Clone)]
struct Cursor {
    pos: (i32, i32, i32),
    charge: i32,
    update_delay: i32,
    decay_delay: i32,
    facings: Facings,
}

/// Répandeur de la génération (`SculkSpreader::createWorldGenSpreader`).
struct Spreader {
    cursors: Vec<Cursor>,
}

const GROWTH_SPAWN_COST: i32 = 50;
const NO_GROWTH_RADIUS: i32 = 1;
const CHARGE_DECAY_RATE: i32 = 5;
const ADDITIONAL_DECAY_RATE: i32 = 10;
/// Curseurs au plus.
const MAX_CURSORS: usize = 32;

impl Spreader {
    /// `addCursors` : la charge est découpée en curseurs de 1000 au plus, 32 curseurs au plus en tout.
    fn add_cursors(&mut self, pos: (i32, i32, i32), mut charge: i32) {
        while charge > 0 {
            let c = charge.min(1000);
            if self.cursors.len() < MAX_CURSORS {
                self.cursors.push(Cursor {
                    pos,
                    charge: c,
                    update_delay: 0,
                    decay_delay: 1,
                    facings: Facings::Unset,
                });
            }
            charge -= c;
        }
    }

    /// Mise à jour des curseurs (0xd0493c0), comme Java `updateCursors` et `ChargeCursor.update`, avec ces écarts :
    /// les 18 voisins sont mélangés en avançant (`swap(a[i], a[nextInt(i + 1)])` pour i de 1 à 17), le curseur
    /// meurt à 15 blocs ou plus du départ en distance 3D (Java : à l'horizontale), et après un déplacement le
    /// comportement du bloc d'arrivée, s'il est du sculk ou une veine, donne le délai de perte (Java garde celui
    /// du bloc de départ). Une génération ne fusionne jamais deux curseurs.
    fn update_cursors(
        &mut self,
        world: &mut impl SculkWorld,
        origin: (i32, i32, i32),
        rng: &mut BedrockRandom,
        spread_veins: bool,
    ) {
        let cursors = std::mem::take(&mut self.cursors);
        let mut kept = Vec::with_capacity(cursors.len());
        for mut cursor in cursors {
            if cursor.charge < 1 {
                continue;
            }
            if cursor.update_delay >= 1 {
                cursor.update_delay -= 1;
                kept.push(cursor);
                continue;
            }
            let mut block = get(world, cursor.pos);
            let mut behaviour = Behaviour::of(block);
            if spread_veins
                && attempt_spread_vein(world, behaviour, cursor.pos, block, cursor.facings)
                && behaviour != Behaviour::Sculk
            {
                block = get(world, cursor.pos);
                behaviour = Behaviour::of(block);
            }
            cursor.charge =
                attempt_use_charge(world, behaviour, &cursor, origin, rng, spread_veins);
            if cursor.charge < 1 {
                discharged(world, behaviour, cursor.pos);
                continue;
            }
            let mut offsets = NEIGHBOURS;
            for i in 1..offsets.len() {
                let j = (rng.next_u32() % (i as u32 + 1)) as usize;
                offsets.swap(i, j);
            }
            let mut found = None;
            for offset in offsets {
                let target = add(cursor.pos, offset);
                let t = get(world, target);
                if (t == ids().sculk || is_vein(t))
                    && movement_unobstructed(world, cursor.pos, target)
                {
                    found = Some(target);
                    if is_vein(t) && has_substrate(world, t, target) {
                        break;
                    }
                }
            }
            if let Some(target) = found {
                discharged(world, behaviour, cursor.pos);
                cursor.pos = target;
                let d = (
                    (target.0 - origin.0) as i64,
                    (target.1 - origin.1) as i64,
                    (target.2 - origin.2) as i64,
                );
                if d.0 * d.0 + d.1 * d.1 + d.2 * d.2 > 224 {
                    continue;
                }
                block = get(world, target);
            }
            if block == ids().sculk {
                behaviour = Behaviour::Sculk;
                cursor.facings = Facings::Sculk;
            } else if let Some(bits) = vein_bits(block) {
                behaviour = Behaviour::Vein;
                cursor.facings = Facings::Bits(bits);
            }
            cursor.update_delay = 1;
            cursor.decay_delay = match behaviour {
                Behaviour::Default => (cursor.decay_delay - 1).max(0),
                Behaviour::Sculk | Behaviour::Vein => 1,
            };
            kept.push(cursor);
        }
        self.cursors = kept;
    }
}

/// `attemptSpreadVein` : par défaut (0xd0423b0), une veine neuve sur les faces pleines (curseur neuf), une veine
/// partie du sculk (faces d'un bloc de sculk) ou une veine refaite avec les faces du curseur sur de l'air ou de
/// l'eau source ; sur le sculk et une veine (0xd0429c0, 0xd0433f0), des veines étendues autour du bloc.
fn attempt_spread_vein(
    world: &mut impl SculkWorld,
    behaviour: Behaviour,
    pos: (i32, i32, i32),
    block: u32,
    facings: Facings,
) -> bool {
    match (behaviour, facings) {
        (Behaviour::Default, Facings::Unset) => {
            spread_all(world, SAME_SPACE_SPREAD, block, pos) > 0
        }
        (Behaviour::Default, Facings::Bits(bits)) => {
            if !air_or_water_source(block) {
                return false;
            }
            set(world, pos, ids().veins[(bits & 63) as usize]);
            true
        }
        _ => spread_all(world, DEFAULT_SPREAD, block, pos) > 0,
    }
}

/// `attemptUseCharge` du comportement : par défaut (0xd042970), du sculk (0xd042bc0), d'une veine (0xd0435f0).
fn attempt_use_charge(
    world: &mut impl SculkWorld,
    behaviour: Behaviour,
    cursor: &Cursor,
    origin: (i32, i32, i32),
    rng: &mut BedrockRandom,
    spread_veins: bool,
) -> i32 {
    let charge = cursor.charge;
    let pos = cursor.pos;
    match behaviour {
        Behaviour::Default => {
            if cursor.decay_delay > 0 {
                charge
            } else {
                0
            }
        }
        Behaviour::Sculk => sculk_use_charge(world, pos, charge, origin, rng),
        Behaviour::Vein => {
            if spread_veins && place_sculk_from_vein(world, pos, rng) {
                return charge - 1;
            }
            if rng.next_int(CHARGE_DECAY_RATE) != 0 {
                charge
            } else {
                (charge as f32 * 0.5).floor() as i32
            }
        }
    }
}

/// Une face de la veine en `pos`, dans un ordre mélangé, change le bloc remplaçable qu'elle touche en sculk ;
/// les veines voisines déchargées perdent leurs faces contre ce sculk, puis des veines partent de lui (0xd0435f0 :
/// BDS décharge les voisines avant d'étendre les veines, Java après).
fn place_sculk_from_vein(
    world: &mut impl SculkWorld,
    pos: (i32, i32, i32),
    rng: &mut BedrockRandom,
) -> bool {
    let vein = get(world, pos);
    for dir in all_shuffled(rng) {
        if !has_face(vein, dir) {
            continue;
        }
        let target = step(pos, dir);
        if !ids().replaceable[get(world, target) as usize] {
            continue;
        }
        let sculk = ids().sculk;
        set(world, target, sculk);
        for &n in &LOOP_ORDER {
            if n != opposite(dir) {
                vein_discharged(world, step(target, n));
            }
        }
        spread_all(world, DEFAULT_SPREAD, sculk, target);
        return true;
    }
    false
}

/// Charge d'un curseur sur du sculk (0xd042bc0, Java `SculkBlock.attemptUseCharge`). La pénalité de perte loin du
/// départ suit les constantes de BDS (racine de la distance moins 4, au carré, sur 400), et non le rayon du
/// répandeur comme Java.
fn sculk_use_charge(
    world: &mut impl SculkWorld,
    pos: (i32, i32, i32),
    charge: i32,
    origin: (i32, i32, i32),
    rng: &mut BedrockRandom,
) -> i32 {
    if rng.next_int(CHARGE_DECAY_RATE) != 0 {
        return charge;
    }
    let dx = origin.0 as f32 - pos.0 as f32;
    let dy = origin.1 as f32 - pos.1 as f32;
    let dz = origin.2 as f32 - pos.2 as f32;
    let dist2 = dz * dz + dx * dx + dy * dy;
    let radius2 = (NO_GROWTH_RADIUS * NO_GROWTH_RADIUS) as f32;
    let close = dist2 < radius2;
    if !close && can_place_growth(world, pos) {
        let cost = GROWTH_SPAWN_COST;
        if rng.next_int(cost) < charge {
            let growth = if rng.next_int(11) == 0 {
                ids().shrieker
            } else {
                ids().sensor
            };
            set(world, (pos.0, pos.1 + 1, pos.2), growth);
        }
        return (charge - cost).max(0);
    }
    if rng.next_int(ADDITIONAL_DECAY_RATE) != 0 {
        return charge;
    }
    let d = (
        (pos.0 - origin.0) as i64,
        (pos.1 - origin.1) as i64,
        (pos.2 - origin.2) as i64,
    );
    let dist2_int = d.0 * d.0 + d.1 * d.1 + d.2 * d.2;
    let mut penalty = 1;
    if !close && ((NO_GROWTH_RADIUS * NO_GROWTH_RADIUS) as i64) < dist2_int {
        let f = (dist2_int as f32).sqrt() - 4.0;
        let f = (f * f / 400.0).min(1.0);
        penalty = ((charge as f32 * f * 0.5) as i32).max(1);
    }
    charge - penalty
}

/// Pousse possible au-dessus de `pos` : air ou eau dessus, au plus deux capteurs ou hurleurs de `pos + (-4, 0,
/// -4)` à `pos + (4, 2, 4)`.
fn can_place_growth(world: &mut impl SculkWorld, pos: (i32, i32, i32)) -> bool {
    let above = get(world, (pos.0, pos.1 + 1, pos.2));
    let ids = ids();
    if above != ids.air && !state::same_type(above, ids.water) {
        return false;
    }
    let mut count = 0;
    for x in pos.0 - 4..=pos.0 + 4 {
        for y in pos.1..=pos.1 + 2 {
            for z in pos.2 - 4..=pos.2 + 4 {
                let b = get(world, (x, y, z));
                if state::same_type(b, ids.sensor) || state::same_type(b, ids.shrieker) {
                    count += 1;
                }
            }
        }
    }
    count <= 2
}

/// `onDischarged` : seule une veine réagit (0xd043f60).
fn discharged(world: &mut impl SculkWorld, behaviour: Behaviour, pos: (i32, i32, i32)) {
    if behaviour == Behaviour::Vein {
        vein_discharged(world, pos);
    }
}

/// Pose une plaque de sculk en `origin` (`SculkPatchFeature::place`, 0xd402240). Rend faux si le départ est
/// refusé, sans tirage.
pub fn place_patch(
    world: &mut impl SculkWorld,
    rng: &mut BedrockRandom,
    origin: (i32, i32, i32),
    config: &PatchConfig,
) -> bool {
    let ids = ids();
    let start = get(world, origin);
    if start != ids.sculk && !is_vein(start) {
        if !air_or_water_source(start) {
            return false;
        }
        if !LOOP_ORDER
            .iter()
            .any(|&dir| physics::is_full_cube(get(world, step(origin, dir))))
        {
            return false;
        }
    }
    let mut spreader = Spreader {
        cursors: Vec::new(),
    };
    let rounds = config.growth_rounds + config.spread_rounds;
    for round in 0..rounds {
        for _ in 0..config.cursor_count {
            spreader.add_cursors(origin, config.charge_amount);
        }
        let spread_veins = round < config.spread_rounds;
        for _ in 0..config.spread_attempts {
            spreader.update_cursors(world, origin, rng, spread_veins);
        }
        spreader.cursors.clear();
    }
    if rng.next_float() <= config.catalyst_chance {
        let below = get(world, (origin.0, origin.1 - 1, origin.2));
        if physics::is_full_cube(below) {
            set(world, origin, ids.catalyst);
        }
    }
    let (min, max) = config.extra_growth;
    let mut count = min;
    if min <= max {
        count = min + rng.next_int(max - min + 1);
    }
    for _ in 0..count {
        let dx = rng.next_int(5) - 2;
        let dz = rng.next_int(5) - 2;
        let p = (origin.0 + dx, origin.1, origin.2 + dz);
        if get(world, p) == ids.air && sturdy(get(world, (p.0, p.1 - 1, p.2)), 1) {
            set(world, p, ids.shrieker);
        }
    }
    true
}

/// Blocks `minecraft:sculk_vein_feature` attaches a vein to (`can_place_on`, vanilla pack 1.19.20).
///
/// shortcut: the pack also lists `minecraft:planks`, a pre-flattening name that resolves to no 1.26 state here;
/// revisit if BDS veins show up on the planks of ancient cities.
const VEIN_SUPPORTS: &[&str] = &[
    "minecraft:stone",
    "minecraft:deepslate",
    "minecraft:cobbled_deepslate",
    "minecraft:deepslate_tiles",
    "minecraft:cracked_deepslate_tiles",
    "minecraft:deepslate_bricks",
    "minecraft:cracked_deepslate_bricks",
    "minecraft:tuff",
];

static VEIN_SUPPORT: LazyLock<Vec<bool>> = LazyLock::new(|| {
    let mut support = vec![false; state::state_count() as usize];
    for name in VEIN_SUPPORTS {
        for id in state::states_of(name) {
            support[id as usize] = true;
        }
    }
    support
});

/// Air or any water (BDS 1.26.52.3 Windows, 0x143b83e50: the air block, or a block of material 5).
fn air_or_water(block: u32) -> bool {
    block == ids().air
        || matches!(
            BLOCKS.name_for(block),
            Some("minecraft:water" | "minecraft:flowing_water")
        )
}

/// Shuffle of a direction list as BDS does it (0x143b83e50): for `i` from 1, swap with `next % (i + 1)`.
fn shuffle_dirs(rng: &mut BedrockRandom, dirs: &mut [usize]) {
    for i in 1..dirs.len() {
        let j = (rng.next_u32() % (i as u32 + 1)) as usize;
        dirs.swap(i, j);
    }
}

/// `placeGrowthIfPossible` of the multiface feature (0x143b84880): the first direction of `dirs` whose neighbour
/// is a support decides. A vein face is added there, then the vein spreads once toward a random direction
/// (`chance_of_spreading` 1.0). Returns whether a vein was placed; a support whose face takes no vein stops the
/// search.
fn place_vein_growth(
    world: &mut impl SculkWorld,
    rng: &mut BedrockRandom,
    pos: (i32, i32, i32),
    dirs: &[usize],
) -> bool {
    for &dir in dirs {
        if !VEIN_SUPPORT[get(world, step(pos, dir)) as usize] {
            continue;
        }
        let current = get(world, pos);
        let placed = state_for_placement(world, current, pos, dir);
        if placed == current {
            return false;
        }
        set(world, pos, placed);
        // `spreadFromFaceTowardRandomDirection`: the first direction, in random order, that spreads.
        for to in all_shuffled(rng) {
            if let Some((target, face)) = spread_pos(world, DEFAULT_SPREAD, placed, pos, dir, to) {
                let current = get(world, target);
                let spread = state_for_placement(world, current, target, face);
                set(world, target, spread);
                break;
            }
        }
        return true;
    }
    false
}

/// Places one `minecraft:sculk_vein_feature` (`multiface_feature`, 0x143b83e50) at `origin`: a vein on the origin
/// if it touches a support, else on one of its six neighbours. Unlike Java, the search along a direction never
/// moves past the first neighbour: BDS reads `origin + direction` on every one of its `search_range` steps.
///
/// shortcut: BDS shuffles the directions and draws the spread with a thread-local generator seeded by the system's
/// cryptographic random source (0x1411889d0), so its vein faces and spreads change from one run to the next; `rng`
/// stands in for it. Only the positions tried come from the world seed.
pub fn place_vein_feature(
    world: &mut impl SculkWorld,
    rng: &mut BedrockRandom,
    origin: (i32, i32, i32),
) -> bool {
    if !air_or_water(get(world, origin)) {
        return false;
    }
    let mut dirs = [0, 1, 2, 3, 4, 5];
    shuffle_dirs(rng, &mut dirs);
    if place_vein_growth(world, rng, origin, &dirs) {
        return true;
    }
    for &dir in &dirs {
        let mut others: Vec<usize> = dirs
            .iter()
            .copied()
            .filter(|&d| d != opposite(dir))
            .collect();
        shuffle_dirs(rng, &mut others);
        let pos = step(origin, dir);
        let block = get(world, pos);
        if !air_or_water(block) && !is_vein(block) {
            continue;
        }
        if place_vein_growth(world, rng, pos, &others) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Monde d'essai : sol de pierre plein sous y = 0, air au-dessus.
    struct Flat(HashMap<(i32, i32, i32), u32>);

    impl SculkWorld for Flat {
        fn get(&mut self, x: i32, y: i32, z: i32) -> u32 {
            self.0.get(&(x, y, z)).copied().unwrap_or(if y < 0 {
                BLOCKS.get("minecraft:deepslate")
            } else {
                BLOCKS.air
            })
        }
        fn set(&mut self, x: i32, y: i32, z: i32, block: u32) {
            self.0.insert((x, y, z), block);
        }
    }

    /// Sur un sol plat d'ardoise des abîmes, une plaque de cité couvre le sol de sculk autour du départ, sans
    /// dépasser 15 blocs, et y pose des veines.
    #[test]
    fn patch_spreads_on_flat_ground() {
        let mut world = Flat(HashMap::new());
        let mut rng = BedrockRandom::new(1234);
        assert!(place_patch(&mut world, &mut rng, (0, 0, 0), &ANCIENT_CITY));
        let sculk = ids().sculk;
        let placed: Vec<_> = world.0.iter().filter(|(_, &b)| b == sculk).collect();
        assert!(placed.len() > 20, "{} blocs de sculk", placed.len());
        assert!(placed.iter().all(|((x, _, z), _)| x * x + z * z < 16 * 16));
        assert!(world.0.values().any(|&b| is_vein(b)));
    }

    /// A vein feature in the air above deepslate covers the floor face of the origin; an origin inside the rock
    /// places nothing.
    #[test]
    fn vein_feature_covers_the_floor() {
        let mut world = Flat(HashMap::new());
        let mut rng = BedrockRandom::new(7);
        assert!(place_vein_feature(&mut world, &mut rng, (0, 0, 0)));
        assert!(has_face(world.get(0, 0, 0), 0));
        assert!(!place_vein_feature(&mut world, &mut rng, (0, -3, 0)));
    }

    /// Mélange des six directions de BDS : une permutation de 0..6 consommant cinq tirages.
    #[test]
    fn all_shuffled_is_a_permutation() {
        let mut rng = BedrockRandom::new(99);
        for _ in 0..100 {
            let mut dirs = all_shuffled(&mut rng);
            dirs.sort_unstable();
            assert_eq!(dirs, [0, 1, 2, 3, 4, 5]);
        }
        let mut a = BedrockRandom::new(5);
        let mut b = BedrockRandom::new(5);
        all_shuffled(&mut a);
        for _ in 0..5 {
            b.next_u32();
        }
        assert_eq!(a.next_u32(), b.next_u32());
    }
}

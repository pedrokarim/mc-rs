//! Plantes qui poussent : pousses d'arbres (PMMP `Sapling`), canne à sucre (`Sugarcane`), cactus (`Cactus`),
//! bambou (`Bamboo`, `BambooSapling`), varech et lianes.
//!
//! Les arbres sont ceux de la génération du monde (`world::worldgen::trees`, formes d'Allay), pas ceux de PMMP
//! (`TreeFactory`). PMMP n'a ni varech ni croissance des lianes (`Vine::onRandomTick` vide) : ces deux-là suivent
//! dragonfly (`kelp.go`, `vine.go`).

use super::crops::{is_bone_meal, is_dirt, is_mud, is_sand, use_bone_meal};
use super::is_water;
use crate::block::behavior::{
    can_be_replaced, Behavior, InteractContext, PlaceContext, Transaction,
};
use crate::block::facing::{Axis, Facing};
use crate::block::physics;
use crate::block::state;
use crate::block::world::BlockWorld;
use crate::world::block_registry::BLOCKS;

fn below(w: &BlockWorld, pos: [i32; 3]) -> u32 {
    w.get(Facing::Down.side(pos))
}

fn add(pos: [i32; 3], d: [i32; 3]) -> [i32; 3] {
    [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]]
}

fn is_leaves(id: u32) -> bool {
    state::has(id, "persistent_bit")
}

/// PMMP `StaticSupportTrait::canBePlacedAt`.
fn placeable(ctx: &PlaceContext, supported: bool) -> bool {
    supported && can_be_replaced(ctx.replace_id)
}

// ------------------------------------------------------------------------------------------------ Sapling

/// Pousses d'arbres (`age_bit` = PMMP `ready`), sur terre ou boue.
pub struct Sapling;

impl Sapling {
    fn supported(w: &BlockWorld, pos: [i32; 3]) -> bool {
        let support = below(w, pos);
        is_dirt(support) || is_mud(support)
    }

    /// PMMP `Tree::canOverride`.
    fn can_override(id: u32) -> bool {
        can_be_replaced(id)
            || state::has(id, "age_bit") && state::short_name(id).ends_with("_sapling")
            || is_leaves(id)
    }

    /// PMMP `Sapling::grow` : l'arbre, s'il a la place (`Tree::canPlaceObject`), avec la terre posée sous le
    /// tronc (`Tree::placeTrunk`), et `StructureGrowEvent`.
    fn grow(w: &mut BlockWorld, pos: [i32; 3], id: u32) -> bool {
        // PMMP `TreeFactory::get` : un bouleau sur 39 est un grand bouleau.
        let mut short = state::short_name(id);
        if short == "birch_sapling" && w.rand_range(0, 38) == 0 {
            short = "super_birch";
        }
        let seed = w.rng_i64();
        let Some(tree) = crate::world::worldgen::trees::sapling_tree(short, seed) else {
            return false;
        };
        let mut blocks = vec![(add(pos, [0, -1, 0]), BLOCKS.get("minecraft:dirt"))];
        for (offset, block) in tree {
            let target = add(pos, offset);
            if offset == [0, -1, 0] {
                continue;
            }
            if !w.is_loaded(target) || !Self::can_override(w.get(target)) {
                return false;
            }
            blocks.push((target, block));
        }
        w.grow_structure(pos, blocks)
    }
}

impl Behavior for Sapling {
    fn can_be_placed_at(&self, w: &BlockWorld, ctx: &PlaceContext, _is_clicked: bool) -> bool {
        placeable(ctx, Self::supported(w, ctx.replace_pos))
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if !Self::supported(w, pos) {
            w.break_naturally(pos);
        }
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        if is_bone_meal(ctx) && Self::grow(w, pos, id) {
            use_bone_meal(w, pos, ctx);
            return true;
        }
        false
    }

    fn ticks_randomly(&self, _id: u32) -> bool {
        true
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if w.light_at_least(pos, 8) && w.rand_range(1, 7) == 1 {
            if state::get_bool(id, "age_bit") == Some(true) {
                Self::grow(w, pos, id);
            } else if let Some(ready) = state::with_bool(id, "age_bit", true) {
                w.set(pos, ready);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------- Sugarcane

/// Canne à sucre (`reeds`, `age` 0 à 15).
pub struct Sugarcane;

const SUGARCANE_MAX_AGE: i32 = 15;
const SUGARCANE_MAX_HEIGHT: i32 = 3;

impl Sugarcane {
    fn is_cane(id: u32) -> bool {
        state::short_name(id) == "reeds"
    }

    fn supported(w: &BlockWorld, pos: [i32; 3]) -> bool {
        let support = below(w, pos);
        Self::is_cane(support) || is_mud(support) || is_dirt(support) || is_sand(support)
    }

    /// PMMP `hasNearbyWater` : eau ou glace givrée à côté du bloc d'appui.
    fn has_nearby_water(w: &BlockWorld, down: [i32; 3]) -> bool {
        Facing::HORIZONTAL.iter().any(|f| {
            let side = w.get(f.side(down));
            is_water(side) || state::short_name(side) == "frosted_ice"
        })
    }

    fn seek_to_bottom(w: &BlockWorld, pos: [i32; 3]) -> [i32; 3] {
        let mut bottom = pos;
        while Self::is_cane(below(w, bottom)) {
            bottom = Facing::Down.side(bottom);
        }
        bottom
    }

    /// PMMP `Sugarcane::grow` : jusqu'à deux blocs au-dessus de `pos`, puis l'âge de `pos` revient à 0.
    fn grow(w: &mut BlockWorld, pos: [i32; 3]) -> bool {
        let mut grew = false;
        let cane = BLOCKS.get("minecraft:reeds");
        for y in 1..3 {
            let target = add(pos, [0, y, 0]);
            if !w.is_loaded(target) {
                break;
            }
            let b = w.get(target);
            if b == BLOCKS.air {
                if w.grow(target, cane) {
                    grew = true;
                } else {
                    break;
                }
            } else if !Self::is_cane(b) {
                break;
            }
        }
        if let Some(reset) = state::with_int(w.get(pos), "age", 0) {
            w.set(pos, reset);
        }
        grew
    }
}

impl Behavior for Sugarcane {
    fn can_be_placed_at(&self, w: &BlockWorld, ctx: &PlaceContext, _is_clicked: bool) -> bool {
        placeable(ctx, Self::supported(w, ctx.replace_pos))
    }

    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let down = Facing::Down.side(ctx.replace_pos);
        if !Self::is_cane(w.get(down)) && !Self::has_nearby_water(w, down) {
            return false;
        }
        tx.add(ctx.replace_pos, ctx.block);
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        let down = Facing::Down.side(pos);
        if !Self::is_cane(w.get(down)) && !Self::has_nearby_water(w, down)
            || !Self::supported(w, pos)
        {
            w.break_naturally(pos);
        }
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        _id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        if !is_bone_meal(ctx) {
            return false;
        }
        let bottom = Self::seek_to_bottom(w, pos);
        if Self::grow(w, bottom) {
            use_bone_meal(w, pos, ctx);
        }
        true
    }

    fn ticks_randomly(&self, _id: u32) -> bool {
        true
    }

    /// Le bloc du haut vieillit et pousse d'un bloc à la fois, trois blocs au plus (Java
    /// `SugarCaneBlock::randomTick`) ; PMMP faisait vieillir le bloc du bas et poussait de deux blocs d'un coup.
    /// BDS 1.26.66.1 pousse d'un bloc par cycle et n'envoie pas l'âge aux joueurs (banc de parité,
    /// `survie-cultures/canne-cactus`).
    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let down = Facing::Down.side(pos);
        if !Self::is_cane(w.get(down)) && !Self::has_nearby_water(w, down) {
            w.break_naturally(pos);
            return;
        }
        let up = Facing::Up.side(pos);
        if !w.is_loaded(up) || w.get(up) != BLOCKS.air {
            return;
        }
        let mut height = 1;
        while Self::is_cane(w.get(add(pos, [0, -height, 0]))) {
            height += 1;
        }
        if height >= SUGARCANE_MAX_HEIGHT {
            return;
        }
        let age = state::get_int(id, "age").unwrap_or(0);
        let next = if age == SUGARCANE_MAX_AGE {
            w.grow(up, BLOCKS.get("minecraft:reeds"));
            0
        } else {
            age + 1
        };
        if let Some(aged) = state::with_int(id, "age", next) {
            w.set_silently(pos, aged);
        }
    }
}

// ------------------------------------------------------------------------------------------------- Cactus

/// Cactus (`age` 0 à 15), trois blocs de haut au plus, fleurit à l'âge 9.
pub struct Cactus;

const CACTUS_MAX_AGE: i32 = 15;
const CACTUS_MAX_HEIGHT: i32 = 3;

impl Cactus {
    fn is_cactus(id: u32) -> bool {
        state::short_name(id) == "cactus"
    }

    fn supported(w: &BlockWorld, pos: [i32; 3]) -> bool {
        let support = below(w, pos);
        (Self::is_cactus(support) || is_sand(support))
            && !Facing::HORIZONTAL
                .iter()
                .any(|f| physics::is_solid(w.get(f.side(pos))))
    }
}

impl Behavior for Cactus {
    fn can_be_placed_at(&self, w: &BlockWorld, ctx: &PlaceContext, _is_clicked: bool) -> bool {
        placeable(ctx, Self::supported(w, ctx.replace_pos))
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if !Self::supported(w, pos) {
            w.break_naturally(pos);
        }
    }

    fn ticks_randomly(&self, _id: u32) -> bool {
        true
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let up = Facing::Up.side(pos);
        if w.get(up) != BLOCKS.air || !w.is_loaded(up) {
            return;
        }
        let mut height = 1;
        while height < CACTUS_MAX_HEIGHT && Self::is_cactus(w.get(add(pos, [0, -height, 0]))) {
            height += 1;
        }
        let age = state::get_int(id, "age").unwrap_or(0);
        if age == 9 {
            let can_grow_flower = !Facing::HORIZONTAL
                .iter()
                .any(|f| physics::is_solid(w.get(f.side(up))));
            if can_grow_flower {
                // BDS 1.26.66.1 fait fleurir le haut d'un cactus de trois blocs (banc de parité,
                // `survie-cultures/canne-cactus`).
                let chance = if height >= CACTUS_MAX_HEIGHT { 25 } else { 10 };
                if w.rand_range(1, 100) <= chance {
                    if w.grow(up, BLOCKS.get("minecraft:cactus_flower")) {
                        if let Some(reset) = state::with_int(id, "age", 0) {
                            w.set_silently(pos, reset);
                        }
                    }
                    return;
                }
            }
        }
        let next = if age == CACTUS_MAX_AGE {
            if height < CACTUS_MAX_HEIGHT {
                w.grow(up, BLOCKS.get("minecraft:cactus"));
            }
            0
        } else {
            age + 1
        };
        // BDS n'envoie pas l'âge du cactus aux joueurs : seul le bloc qui pousse part (banc de parité,
        // `survie-cultures/canne-cactus`).
        if let Some(aged) = state::with_int(id, "age", next) {
            w.set_silently(pos, aged);
        }
    }
}

// ------------------------------------------------------------------------------------------------- Bamboo

/// Bambou (`bamboo_leaf_size`, `bamboo_stalk_thickness`, `age_bit` = PMMP `ready`).
pub struct Bamboo;

/// Pousse de bambou (`age_bit` = PMMP `ready`).
pub struct BambooSapling;

fn is_bamboo(id: u32) -> bool {
    state::short_name(id) == "bamboo"
}

/// Appui du bambou et de sa pousse : gravier, terre, boue, sable (et bambou pour le bambou).
fn bamboo_soil(id: u32) -> bool {
    state::short_name(id) == "gravel" || is_dirt(id) || is_mud(id) || is_sand(id)
}

impl Bamboo {
    /// PMMP `getOffsetSeed` : les 32 bits bas du produit, identiques en arithmétique modulaire et chez GMP.
    fn offset_seed(x: i32, y: i32, z: i32) -> i64 {
        let p1 = (z as i64).wrapping_mul(0x6eb_fff5);
        let p2 = (x as i64).wrapping_mul(0x2f_c20f);
        let xord = p1 ^ p2 ^ y as i64;
        let full = xord
            .wrapping_mul(0x285_b825)
            .wrapping_add(0xb)
            .wrapping_mul(xord);
        full & 0xffff_ffff
    }

    /// PMMP `getMaxHeight` : 12 à 16 selon la colonne.
    fn max_height(x: i32, z: i32) -> i32 {
        12 + (Self::offset_seed(x, 0, z) % 5) as i32
    }

    fn seek_to_top(w: &BlockWorld, pos: [i32; 3]) -> [i32; 3] {
        let mut top = pos;
        while is_bamboo(w.get(Facing::Up.side(top))) {
            top = Facing::Up.side(top);
        }
        top
    }

    fn with_leaves(id: u32, leaves: &str) -> u32 {
        state::with_str(id, "bamboo_leaf_size", leaves).unwrap_or(id)
    }

    /// PMMP `Bamboo::grow`.
    fn grow(w: &mut BlockWorld, pos: [i32; 3], max_height: i32, amount: i32) -> bool {
        if !can_be_replaced(w.get(Facing::Up.side(pos))) {
            return false;
        }
        let mut height = 1;
        while is_bamboo(w.get(add(pos, [0, -height, 0]))) {
            height += 1;
            if height >= max_height {
                return false;
            }
        }
        let new_height = height + amount;
        let id = w.get(pos);
        let mut stem = state::with_bool(id, "age_bit", false).unwrap_or(id);
        stem = Self::with_leaves(stem, "no_leaves");
        if new_height >= 4 {
            stem = state::with_str(stem, "bamboo_stalk_thickness", "thick").unwrap_or(stem);
        }
        let small = Self::with_leaves(stem, "small_leaves");
        let large = Self::with_leaves(stem, "large_leaves");
        let mut new_blocks = Vec::new();
        match new_height {
            2 => new_blocks.push(small),
            3 => new_blocks.extend([small, small]),
            4 => new_blocks.extend([large, small, stem, stem]),
            n if n > 4 => {
                new_blocks.extend([large, large, small]);
                let count = amount.min(n - new_blocks.len() as i32);
                for _ in 0..count {
                    new_blocks.push(stem);
                }
            }
            _ => {}
        }
        let blocks = new_blocks
            .into_iter()
            .enumerate()
            .map(|(idx, b)| (add(pos, [0, amount - idx as i32, 0]), b))
            .collect();
        w.grow_structure(pos, blocks)
    }

    /// PMMP `onRandomTick` commun au bambou et à sa pousse : marqué prêt, puis pousse au tick suivant.
    fn random_tick(
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        grow: impl FnOnce(&mut BlockWorld) -> bool,
    ) {
        if state::get_bool(id, "age_bit") == Some(true) {
            let reset = state::with_bool(id, "age_bit", false).unwrap_or(id);
            if !w.light_at_least(pos, 9) || !grow(w) {
                w.set(pos, reset);
            }
        } else if can_be_replaced(w.get(Facing::Up.side(pos))) {
            if let Some(ready) = state::with_bool(id, "age_bit", true) {
                w.set(pos, ready);
            }
        }
    }
}

impl Behavior for Bamboo {
    fn can_be_placed_at(&self, w: &BlockWorld, ctx: &PlaceContext, _is_clicked: bool) -> bool {
        let support = below(w, ctx.replace_pos);
        placeable(ctx, is_bamboo(support) || bamboo_soil(support))
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        let support = below(w, pos);
        if !is_bamboo(support) && !bamboo_soil(support) {
            w.break_naturally(pos);
        }
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        _id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        let top = Self::seek_to_top(w, pos);
        let grew = if is_bone_meal(ctx) {
            let amount = w.rand_range(1, 2);
            Self::grow(w, top, Self::max_height(top[0], top[2]), amount)
        } else if ctx.item_short() == "bamboo" {
            Self::grow(w, top, i32::MAX, 1)
        } else {
            return false;
        };
        if grew {
            use_bone_meal_or_bamboo(w, pos, ctx);
        }
        grew
    }

    fn ticks_randomly(&self, _id: u32) -> bool {
        true
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        Self::random_tick(w, pos, id, |w| {
            Self::grow(w, pos, Self::max_height(pos[0], pos[2]), 1)
        });
    }
}

/// L'item utilisé sur un bambou est consommé ; la poudre d'os montre aussi ses particules.
fn use_bone_meal_or_bamboo(w: &mut BlockWorld, pos: [i32; 3], ctx: &mut InteractContext) {
    if is_bone_meal(ctx) {
        use_bone_meal(w, pos, ctx);
    } else {
        ctx.item_change = crate::block::behavior::ItemChange::Consume(1);
    }
}

impl BambooSapling {
    /// PMMP `BambooSapling::grow` : la pousse devient un bambou, un bambou à petites feuilles au-dessus.
    fn grow(w: &mut BlockWorld, pos: [i32; 3]) -> bool {
        if !can_be_replaced(w.get(Facing::Up.side(pos))) {
            return false;
        }
        let bamboo = BLOCKS.get("minecraft:bamboo");
        let small = Bamboo::with_leaves(bamboo, "small_leaves");
        w.grow_structure(pos, vec![(pos, bamboo), (Facing::Up.side(pos), small)])
    }
}

impl Behavior for BambooSapling {
    fn can_be_placed_at(&self, w: &BlockWorld, ctx: &PlaceContext, _is_clicked: bool) -> bool {
        placeable(ctx, bamboo_soil(below(w, ctx.replace_pos)))
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if !bamboo_soil(below(w, pos)) {
            w.break_naturally(pos);
        }
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        _id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        if (is_bone_meal(ctx) || ctx.item_short() == "bamboo") && Self::grow(w, pos) {
            use_bone_meal_or_bamboo(w, pos, ctx);
            return true;
        }
        false
    }

    fn ticks_randomly(&self, _id: u32) -> bool {
        true
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        Bamboo::random_tick(w, pos, id, |w| Self::grow(w, pos));
    }
}

// --------------------------------------------------------------------------------------------------- Kelp

/// Lianes des cavernes posées par des baies lumineuses : âge tiré au hasard, comme le varech (BDS 1.26.70.3 pose
/// `growing_plant_age` 3 dans `objets/nourriture-plante-glow_berries` ; Java tire de 0 à 24).
pub struct CaveVines;

impl Behavior for CaveVines {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let block = state::with_int(ctx.block, "growing_plant_age", w.rand_range(0, 24))
            .unwrap_or(ctx.block);
        tx.add(ctx.replace_pos, block);
        true
    }
}

/// Varech (`kelp_age` 0 à 25), toujours dans une source d'eau (seconde couche), d'après dragonfly.
pub struct Kelp;

const KELP_MAX_AGE: i32 = 25;

impl Kelp {
    fn is_kelp(id: u32) -> bool {
        state::short_name(id) == "kelp"
    }

    fn supported(w: &BlockWorld, pos: [i32; 3]) -> bool {
        let support = below(w, pos);
        Self::is_kelp(support) || physics::support(support, Facing::Up).is_full()
    }

    fn with_random_age(w: &BlockWorld, id: u32) -> u32 {
        state::with_int(id, "kelp_age", w.rand_range(0, 24)).unwrap_or(id)
    }

    /// Le varech gagne une source d'eau : il y entre, l'eau passe dans la seconde couche (source).
    fn grow_into(w: &mut BlockWorld, pos: [i32; 3], age: i32) -> bool {
        let Some(kelp) = state::with_int(BLOCKS.get("minecraft:kelp"), "kelp_age", age) else {
            return false;
        };
        if !w.grow(pos, kelp) {
            return false;
        }
        w.set_liquid(pos, BLOCKS.water);
        true
    }
}

impl Behavior for Kelp {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let in_source = crate::block_liquid::is_water_source(ctx.replace_id)
            || crate::block_liquid::is_water_source(w.get_liquid(ctx.replace_pos));
        if !in_source || !Self::supported(w, ctx.replace_pos) {
            return false;
        }
        tx.add(ctx.replace_pos, Self::with_random_age(w, ctx.block));
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if !is_water(w.get_liquid(pos)) || !Self::supported(w, pos) {
            w.break_naturally(pos);
        }
        // shortcut: dragonfly redonne un âge au hasard au varech dont le bloc du dessus est cassé ; le crochet ne
        // dit pas quel voisin a changé, à faire si `on_nearby_block_change` reçoit un jour la position du voisin
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        if !is_bone_meal(ctx) {
            return false;
        }
        // dragonfly `Kelp::BoneMeal` : le premier bloc de la colonne qui n'est plus du varech, s'il est une source.
        let age = state::get_int(id, "kelp_age").unwrap_or(0);
        let mut target = pos;
        loop {
            let b = w.get(target);
            if Self::is_kelp(b) {
                if state::get_int(b, "kelp_age") == Some(KELP_MAX_AGE) {
                    return false;
                }
                target = Facing::Up.side(target);
                continue;
            }
            if crate::block_liquid::is_water_source(b) && Self::grow_into(w, target, age + 1) {
                use_bone_meal(w, pos, ctx);
                return true;
            }
            return false;
        }
    }

    fn ticks_randomly(&self, id: u32) -> bool {
        state::get_int(id, "kelp_age").unwrap_or(0) < KELP_MAX_AGE
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let age = state::get_int(id, "kelp_age").unwrap_or(0);
        if w.rand_range(0, 99) < 15 && age < KELP_MAX_AGE {
            let above = Facing::Up.side(pos);
            if is_water(w.get(above)) {
                Self::grow_into(w, above, age + 1);
            }
        }
    }
}

// --------------------------------------------------------------------------------------------------- Vine

/// Lianes (`vine_direction_bits` : sud 1, ouest 2, nord 4, est 8, PMMP `BlockLegacyMetadata::VINE_FLAG_*`).
pub struct Vine;

fn vine_bit(face: Facing) -> i32 {
    match face {
        Facing::South => 1,
        Facing::West => 2,
        Facing::North => 4,
        Facing::East => 8,
        _ => 0,
    }
}

fn vine_faces(id: u32) -> i32 {
    state::get_int(id, "vine_direction_bits").unwrap_or(0)
}

fn has_face(id: u32, face: Facing) -> bool {
    vine_faces(id) & vine_bit(face) != 0
}

fn vine_with(bits: i32) -> Option<u32> {
    state::with_int(BLOCKS.get("minecraft:vine"), "vine_direction_bits", bits)
}

fn is_vine(id: u32) -> bool {
    state::short_name(id) == "vine"
}

impl Vine {
    /// dragonfly `canSpreadTo` : bloc plein ou feuilles.
    fn can_spread_to(w: &BlockWorld, pos: [i32; 3]) -> bool {
        let id = w.get(pos);
        physics::is_full_cube(id) || is_leaves(id)
    }

    /// dragonfly `canSpread` : moins de quatre autres lianes dans le pavé 9 × 3 × 9 autour.
    fn can_spread(w: &BlockWorld, pos: [i32; 3]) -> bool {
        let mut count = 0;
        for x in -4..=4 {
            for z in -4..=4 {
                for y in -1..=1 {
                    if is_vine(w.get(add(pos, [x, y, z]))) {
                        count += 1;
                        if count >= 5 {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }
}

impl Behavior for Vine {
    fn can_be_replaced(&self, _id: u32) -> bool {
        true
    }

    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let attached = ctx.face.opposite();
        if ctx.face.axis() == Axis::Y
            || !physics::is_full_cube(w.get(attached.side(ctx.replace_pos)))
        {
            return false;
        }
        let existing = if is_vine(ctx.replace_id) {
            vine_faces(ctx.replace_id)
        } else {
            0
        };
        let Some(id) = vine_with(existing | vine_bit(attached)) else {
            return false;
        };
        tx.add(ctx.replace_pos, id);
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let up = w.get(Facing::Up.side(pos));
        let supported = if is_vine(up) { vine_faces(up) } else { 0 };
        let mut faces = vine_faces(id);
        for face in Facing::HORIZONTAL {
            let bit = vine_bit(face);
            if faces & bit != 0 && supported & bit == 0 && !physics::is_solid(w.get(face.side(pos)))
            {
                faces &= !bit;
            }
        }
        if faces == vine_faces(id) {
            return;
        }
        match vine_with(faces).filter(|_| faces != 0) {
            Some(new) => w.set(pos, new),
            None => w.break_naturally(pos),
        }
    }

    fn ticks_randomly(&self, _id: u32) -> bool {
        true
    }

    /// dragonfly `Vines::RandomTick`.
    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if w.rand_range(0, 3) != 0 {
            return;
        }
        let Some(face) = Facing::from_index(w.rand_range(0, 5)) else {
            return;
        };
        let selected = face.side(pos);
        if face.axis() != Axis::Y && !has_face(id, face) {
            if !Self::can_spread(w, pos) {
                return;
            }
            if w.get(selected) == BLOCKS.air {
                let right = face.rotate_y(true);
                let left = face.rotate_y(false);
                let on_right = has_face(id, right);
                let on_left = has_face(id, left);
                let right_pos = right.side(selected);
                let left_pos = left.side(selected);
                let new = if on_right && Self::can_spread_to(w, right_pos) {
                    Some((selected, right))
                } else if on_left && Self::can_spread_to(w, left_pos) {
                    Some((selected, left))
                } else if w.get(right_pos) == BLOCKS.air
                    && on_right
                    && Self::can_spread_to(w, right.side(pos))
                {
                    Some((right_pos, face.opposite()))
                } else if w.get(left_pos) == BLOCKS.air
                    && on_left
                    && Self::can_spread_to(w, left.side(pos))
                {
                    Some((left_pos, face.opposite()))
                } else {
                    None
                };
                if let Some((target, attach)) = new {
                    if let Some(vine) = vine_with(vine_bit(attach)) {
                        w.spread(target, vine, pos);
                    }
                }
            } else if Self::can_spread_to(w, selected) {
                if let Some(vine) = vine_with(vine_faces(id) | vine_bit(face)) {
                    w.set(pos, vine);
                }
            }
            return;
        }
        if face == Facing::Up && w.is_loaded(selected) && w.get(selected) == BLOCKS.air {
            if !Self::can_spread(w, pos) {
                return;
            }
            let mut bits = 0;
            for f in Facing::HORIZONTAL {
                if w.rand_range(0, 1) == 0
                    && has_face(id, f)
                    && Self::can_spread_to(w, f.side(selected))
                {
                    bits |= vine_bit(f);
                }
            }
            if bits != 0 {
                if let Some(vine) = vine_with(bits) {
                    w.spread(selected, vine, pos);
                }
            }
            return;
        }
        let down = Facing::Down.side(pos);
        if !w.is_loaded(down) {
            return;
        }
        let below_id = w.get(down);
        if below_id != BLOCKS.air && !is_vine(below_id) {
            return;
        }
        let mut bits = if is_vine(below_id) {
            vine_faces(below_id)
        } else {
            0
        };
        let mut changed = false;
        for f in Facing::HORIZONTAL {
            if w.rand_range(0, 1) == 0 && has_face(id, f) && bits & vine_bit(f) == 0 {
                bits |= vine_bit(f);
                changed = true;
            }
        }
        if changed {
            if let Some(vine) = vine_with(bits) {
                w.spread(down, vine, pos);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::behavior::ItemChange;
    use crate::block::testing::{block, flat_cache, ground, run, use_item};

    #[test]
    fn sapling_grows_into_a_tree_with_bone_meal() {
        let mut cache = flat_cache("sapling");
        let y = ground(&mut cache);
        use_item(
            &mut cache,
            "minecraft:oak_sapling",
            [0, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
        assert_eq!(
            state::name(block(&cache, [0, y, 0])),
            "minecraft:oak_sapling"
        );
        let ctx = use_item(
            &mut cache,
            "minecraft:bone_meal",
            [0, y, 0],
            Facing::Up,
            [0.5; 3],
            0.0,
        )
        .expect("la poudre d'os agit");
        assert!(matches!(ctx.item_change, ItemChange::Consume(1)));
        assert_eq!(state::name(block(&cache, [0, y, 0])), "minecraft:oak_log");
        assert_eq!(state::name(block(&cache, [0, y - 1, 0])), "minecraft:dirt");
        let leaves = (y..y + 10).any(|ty| {
            (-2..=2).any(|dx| state::name(block(&cache, [dx, ty, 0])) == "minecraft:oak_leaves")
        });
        assert!(leaves, "feuillage posé");
    }

    #[test]
    fn sapling_without_room_does_not_grow() {
        let mut cache = flat_cache("sapling-roof");
        let y = ground(&mut cache);
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:oak_sapling"));
        cache.set_block(0, y + 2, 0, BLOCKS.stone);
        let ctx = use_item(
            &mut cache,
            "minecraft:bone_meal",
            [0, y, 0],
            Facing::Up,
            [0.5; 3],
            0.0,
        );
        assert!(ctx.is_none_or(|c| matches!(c.item_change, ItemChange::None)));
        assert_eq!(
            state::name(block(&cache, [0, y, 0])),
            "minecraft:oak_sapling"
        );
    }

    #[test]
    fn sugarcane_needs_water_and_grows_with_bone_meal() {
        let mut cache = flat_cache("cane");
        let y = ground(&mut cache);
        cache.set_block(0, y - 1, 0, BLOCKS.get("minecraft:sand"));
        use_item(
            &mut cache,
            "minecraft:sugar_cane",
            [0, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
        assert_eq!(
            block(&cache, [0, y, 0]),
            BLOCKS.air,
            "pas d'eau, pas de canne"
        );
        cache.set_block(1, y - 1, 0, BLOCKS.water);
        use_item(
            &mut cache,
            "minecraft:sugar_cane",
            [0, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
        assert_eq!(state::name(block(&cache, [0, y, 0])), "minecraft:reeds");
        use_item(
            &mut cache,
            "minecraft:bone_meal",
            [0, y, 0],
            Facing::Up,
            [0.5; 3],
            0.0,
        );
        for dy in 0..3 {
            assert_eq!(
                state::name(block(&cache, [0, y + dy, 0])),
                "minecraft:reeds"
            );
        }
        assert_eq!(block(&cache, [0, y + 3, 0]), BLOCKS.air);
        // L'eau retirée : la canne tombe, et tout ce qu'elle portait.
        cache.set_block(1, y - 1, 0, BLOCKS.get("minecraft:sand"));
        run(&mut cache, 6);
        assert_eq!(block(&cache, [0, y, 0]), BLOCKS.air);
        assert_eq!(block(&cache, [0, y + 2, 0]), BLOCKS.air);
    }

    #[test]
    fn sugarcane_grows_one_block_per_cycle_from_the_top() {
        let mut cache = flat_cache("cane_ticks");
        let y = ground(&mut cache);
        cache.set_block(0, y - 1, 0, BLOCKS.get("minecraft:sand"));
        cache.set_block(1, y - 1, 0, BLOCKS.water);
        let ripe = state::with_int(BLOCKS.get("minecraft:reeds"), "age", 15).unwrap();
        cache.set_block(0, y, 0, ripe);
        // Âge 15 : un seul bloc au-dessus, l'âge revient à 0 sans partir aux joueurs.
        cache.block_updates.take_effects();
        Sugarcane.on_random_tick(&mut BlockWorld::new(&mut cache), [0, y, 0], ripe);
        assert_eq!(state::name(block(&cache, [0, y + 1, 0])), "minecraft:reeds");
        assert_eq!(block(&cache, [0, y + 2, 0]), BLOCKS.air);
        assert_eq!(state::get_int(block(&cache, [0, y, 0]), "age"), Some(0));
        let sent: Vec<[i32; 3]> = cache
            .block_updates
            .take_effects()
            .changed
            .iter()
            .map(|(pos, _)| *pos)
            .collect();
        assert_eq!(sent, vec![[0, y + 1, 0]]);
        // Le bloc du bas ne vieillit plus, celui du haut pousse le troisième, puis plus rien.
        let bottom = block(&cache, [0, y, 0]);
        Sugarcane.on_random_tick(&mut BlockWorld::new(&mut cache), [0, y, 0], bottom);
        assert_eq!(state::get_int(block(&cache, [0, y, 0]), "age"), Some(0));
        cache.set_block(0, y + 1, 0, ripe);
        Sugarcane.on_random_tick(&mut BlockWorld::new(&mut cache), [0, y + 1, 0], ripe);
        assert_eq!(state::name(block(&cache, [0, y + 2, 0])), "minecraft:reeds");
        cache.set_block(0, y + 2, 0, ripe);
        Sugarcane.on_random_tick(&mut BlockWorld::new(&mut cache), [0, y + 2, 0], ripe);
        assert_eq!(block(&cache, [0, y + 3, 0]), BLOCKS.air);
        assert_eq!(block(&cache, [0, y + 2, 0]), ripe);
    }

    #[test]
    fn cactus_breaks_next_to_a_solid_block_and_grows() {
        let mut cache = flat_cache("cactus");
        let y = ground(&mut cache);
        cache.set_block(0, y - 1, 0, BLOCKS.get("minecraft:sand"));
        use_item(
            &mut cache,
            "minecraft:cactus",
            [0, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
        assert_eq!(state::name(block(&cache, [0, y, 0])), "minecraft:cactus");
        // Âge 15 : un nouveau bloc au-dessus, l'âge revient à 0.
        let old = state::with_int(block(&cache, [0, y, 0]), "age", 15).unwrap();
        cache.set_block(0, y, 0, old);
        Cactus.on_random_tick(&mut BlockWorld::new(&mut cache), [0, y, 0], old);
        assert_eq!(
            state::name(block(&cache, [0, y + 1, 0])),
            "minecraft:cactus"
        );
        assert_eq!(state::get_int(block(&cache, [0, y, 0]), "age"), Some(0));
        cache.set_block(1, y, 0, BLOCKS.stone);
        run(&mut cache, 3);
        assert_eq!(block(&cache, [0, y, 0]), BLOCKS.air);
    }

    #[test]
    fn bamboo_sapling_grows_into_bamboo() {
        let mut cache = flat_cache("bamboo");
        let y = ground(&mut cache);
        use_item(
            &mut cache,
            "minecraft:bamboo",
            [0, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
        assert_eq!(
            state::name(block(&cache, [0, y, 0])),
            "minecraft:bamboo_sapling"
        );
        use_item(
            &mut cache,
            "minecraft:bone_meal",
            [0, y, 0],
            Facing::Up,
            [0.5; 3],
            0.0,
        );
        assert_eq!(state::name(block(&cache, [0, y, 0])), "minecraft:bamboo");
        let top = block(&cache, [0, y + 1, 0]);
        assert_eq!(
            state::get_str(top, "bamboo_leaf_size"),
            Some("small_leaves")
        );
        // Un bambou de plus par item de bambou.
        use_item(
            &mut cache,
            "minecraft:bamboo",
            [0, y, 0],
            Facing::Up,
            [0.5; 3],
            0.0,
        );
        assert_eq!(
            state::name(block(&cache, [0, y + 2, 0])),
            "minecraft:bamboo"
        );
        assert!((12..=16).contains(&Bamboo::max_height(0, 0)));
    }

    #[test]
    fn kelp_grows_in_water() {
        let mut cache = flat_cache("kelp");
        let y = ground(&mut cache);
        for dy in 0..3 {
            cache.set_block(0, y + dy, 0, BLOCKS.water);
        }
        use_item(
            &mut cache,
            "minecraft:kelp",
            [0, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
        assert_eq!(state::name(block(&cache, [0, y, 0])), "minecraft:kelp");
        assert_eq!(cache.peek_liquid(0, y, 0), Some(BLOCKS.water));
        let id = state::with_int(block(&cache, [0, y, 0]), "kelp_age", 3).unwrap();
        cache.set_block(0, y, 0, id);
        cache.set_liquid(0, y, 0, BLOCKS.water);
        use_item(
            &mut cache,
            "minecraft:bone_meal",
            [0, y, 0],
            Facing::Up,
            [0.5; 3],
            0.0,
        );
        let grown = block(&cache, [0, y + 1, 0]);
        assert_eq!(state::get_int(grown, "kelp_age"), Some(4));
        assert_eq!(cache.peek_liquid(0, y + 1, 0), Some(BLOCKS.water));
    }

    #[test]
    fn vine_hangs_on_a_wall_and_falls_without_it() {
        let mut cache = flat_cache("vine");
        let y = ground(&mut cache);
        cache.set_block(1, y + 1, 0, BLOCKS.stone);
        use_item(
            &mut cache,
            "minecraft:vine",
            [1, y + 1, 0],
            Facing::West,
            [0.0, 0.5, 0.5],
            0.0,
        );
        let id = block(&cache, [0, y + 1, 0]);
        assert_eq!(state::name(id), "minecraft:vine");
        assert_eq!(vine_faces(id), vine_bit(Facing::East));
        cache.set_block(1, y + 1, 0, BLOCKS.air);
        run(&mut cache, 2);
        assert_eq!(block(&cache, [0, y + 1, 0]), BLOCKS.air);
    }
}

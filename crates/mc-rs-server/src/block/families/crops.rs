//! Cultures : PMMP `Crops` (blé, carottes, pommes de terre, betteraves), `Stem` (tiges de melon et de citrouille),
//! `NetherWartPlant`, `SweetBerryBush`, `CocoaBlock`, avec `CropGrowthHelper` et la poudre d'os (`Fertilizer`).
//!
//! Écart avec PMMP : la poudre d'os montre ses particules (`LevelEvent` 2005, comme dragonfly et le jeu ;
//! PMMP n'envoie rien).

use crate::block::behavior::{Behavior, InteractContext, ItemChange, PlaceContext, Transaction};
use crate::block::facing::{Axis, Facing};
use crate::block::state;
use crate::block::world::BlockWorld;
use crate::world::block_registry::BLOCKS;

/// PMMP `BlockTypeTags::DIRT`.
pub fn is_dirt(id: u32) -> bool {
    matches!(
        state::short_name(id),
        "dirt"
            | "coarse_dirt"
            | "dirt_with_roots"
            | "farmland"
            | "grass_block"
            | "mycelium"
            | "podzol"
    )
}

/// PMMP `BlockTypeTags::MUD`.
pub fn is_mud(id: u32) -> bool {
    matches!(state::short_name(id), "mud" | "muddy_mangrove_roots")
}

/// Soils a pumpkin or a melon grows on: BDS 1.26.70.3 adds mud and moss to those of PMMP (`fruits/fruit-sols`).
fn bears_fruit(id: u32) -> bool {
    is_dirt(id) || is_mud(id) || state::short_name(id) == "moss_block"
}

/// PMMP `BlockTypeTags::SAND`.
pub fn is_sand(id: u32) -> bool {
    matches!(state::short_name(id), "sand" | "red_sand")
}

/// L'item tenu est de la poudre d'os (PMMP `Fertilizer`).
pub fn is_bone_meal(ctx: &InteractContext) -> bool {
    ctx.item_short() == "bone_meal"
}

/// Poudre d'os utilisée : une consommée, particules de croissance (`LevelEvent::BONE_MEAL_USE`).
pub fn use_bone_meal(w: &mut BlockWorld, pos: [i32; 3], ctx: &mut InteractContext) {
    ctx.item_change = ItemChange::Consume(1);
    w.level_event(
        BONE_MEAL_USE,
        [pos[0] as f32, pos[1] as f32, pos[2] as f32],
        0,
    );
}

/// `LevelEvent::BONE_MEAL_USE` (PMMP BedrockProtocol, gophertunnel `LevelEventParticleCropGrowth`).
const BONE_MEAL_USE: i32 = 2005;

/// PMMP `StaticSupportTrait::canBePlacedAt` : la place doit être remplaçable et le bloc doit tenir.
fn placeable(ctx: &PlaceContext, supported: bool) -> bool {
    supported && crate::block::behavior::can_be_replaced(ctx.replace_id)
}

/// Bloc sous une position.
fn below(w: &BlockWorld, pos: [i32; 3]) -> u32 {
    w.get(Facing::Down.side(pos))
}

// ------------------------------------------------------------------------------------------ CropGrowthHelper

/// `CropBlock` dans BDS 1.26.52.3 Linux (`0x0c69eae0`, image Ghidra).
/// Le malus dépend de la culture voisine, même si sa case du dessous n'est pas labourée.
fn growth_multiplier(w: &BlockWorld, pos: [i32; 3], id: u32) -> f32 {
    let wet = |farmland: u32| state::get_int(farmland, "moisturized_amount").unwrap_or(0) > 0;
    let is_farmland = |b: u32| state::short_name(b) == "farmland";
    let mut result = 1.0;
    let soil = below(w, pos);
    if is_farmland(soil) {
        result += if wet(soil) { 3.0 } else { 1.0 };
    }
    let (mut x_row, mut z_row, mut improper) = (false, false, false);
    for x in -1..=1 {
        for z in -1..=1 {
            if x == 0 && z == 0 {
                continue;
            }
            let next = w.get([pos[0] + x, pos[1] - 1, pos[2] + z]);
            if is_farmland(next) {
                result += if wet(next) { 0.75 } else { 0.25 };
            }
            if !improper && state::same_type(w.get([pos[0] + x, pos[1], pos[2] + z]), id) {
                if x == 0 {
                    if x_row {
                        improper = true;
                    } else {
                        z_row = true;
                    }
                } else if z == 0 {
                    if z_row {
                        improper = true;
                    } else {
                        x_row = true;
                    }
                } else {
                    improper = true;
                }
            }
        }
    }
    if improper {
        result /= 2.0;
    }
    result
}

/// BDS `CropBlock` et `StemBlock` tirent dans `[0, floor(25 / multiplicateur) + 1[`.
fn growth_roll_max(multiplier: f32) -> i32 {
    (25.0 / multiplier) as i32
}

fn can_grow(w: &BlockWorld, pos: [i32; 3], id: u32) -> bool {
    // BDS 1.26.52.3 (`0x0c9d5ba0`) applique la baisse de lumière du ciel avant la comparaison.
    w.light_at_least(pos, 9) && w.rand_range(0, growth_roll_max(growth_multiplier(w, pos, id))) == 0
}

// ------------------------------------------------------------------------------------------------- Crops

/// Blé, carottes, pommes de terre, betteraves (`growth` 0 à 7), sur terre labourée.
pub struct Crop;

const CROP_MAX_AGE: i32 = 7;

fn age(id: u32) -> i32 {
    state::get_int(id, "growth").unwrap_or(0)
}

impl Crop {
    fn supported(w: &BlockWorld, pos: [i32; 3]) -> bool {
        state::short_name(below(w, pos)) == "farmland"
    }
}

impl Behavior for Crop {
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
        if age(id) < CROP_MAX_AGE && is_bone_meal(ctx) {
            let new_age = (age(id) + w.rand_range(2, 5)).min(CROP_MAX_AGE);
            if let Some(grown) = state::with_int(id, "growth", new_age) {
                if w.grow(pos, grown) {
                    use_bone_meal(w, pos, ctx);
                }
            }
            return true;
        }
        false
    }

    fn ticks_randomly(&self, id: u32) -> bool {
        age(id) < CROP_MAX_AGE
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if age(id) < CROP_MAX_AGE && can_grow(w, pos, id) {
            if let Some(grown) = state::with_int(id, "growth", age(id) + 1) {
                w.grow(pos, grown);
            }
        }
    }
}

// -------------------------------------------------------------------------------------------------- Stem

/// Tiges de melon et de citrouille : `growth` et `facing_direction` (0, « bas », pour une tige libre : PMMP
/// `encodeStem` écrit DOWN quand la tige pointe vers le ciel).
pub struct Stem;

impl Stem {
    fn plant(id: u32) -> Option<u32> {
        match state::short_name(id) {
            "melon_stem" => state::default_state("melon_block"),
            "pumpkin_stem" => state::default_state("pumpkin"),
            _ => None,
        }
    }

    /// Face vers le fruit, `None` pour une tige libre.
    fn attached(id: u32) -> Option<Facing> {
        Facing::from_index(state::get_int(id, "facing_direction")?).filter(|f| f.is_horizontal())
    }

    fn with_attached(id: u32, facing: Option<Facing>) -> Option<u32> {
        state::with_int(
            id,
            "facing_direction",
            facing.map_or(Facing::Down.index() as i32, |f| f.index() as i32),
        )
    }
}

impl Behavior for Stem {
    fn can_be_placed_at(&self, w: &BlockWorld, ctx: &PlaceContext, _is_clicked: bool) -> bool {
        placeable(ctx, Crop::supported(w, ctx.replace_pos))
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let mut id = id;
        if let (Some(facing), Some(plant)) = (Self::attached(id), Self::plant(id)) {
            if !state::same_type(w.get(facing.side(pos)), plant) {
                if let Some(free) = Self::with_attached(id, None) {
                    w.set(pos, free);
                    id = free;
                }
            }
        }
        Crop.on_nearby_block_change(w, pos, id);
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        Crop.on_interact(w, pos, id, ctx)
    }

    fn ticks_randomly(&self, id: u32) -> bool {
        age(id) < CROP_MAX_AGE || Self::attached(id).is_none()
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if Self::attached(id).is_some() || !can_grow(w, pos, id) {
            return;
        }
        if age(id) < CROP_MAX_AGE {
            if let Some(grown) = state::with_int(id, "growth", age(id) + 1) {
                w.grow(pos, grown);
            }
            return;
        }
        let Some(plant) = Self::plant(id) else {
            return;
        };
        // A fruit already beside the stem does not stop it (BDS 1.26.70.3, `fruits/fruit-voisin`; PMMP stops it).
        let facing = Facing::HORIZONTAL[w.rand_range(0, 3) as usize];
        let side = facing.side(pos);
        let soil = below(w, side);
        if w.get(side) == BLOCKS.air && bears_fruit(soil) && w.grow(side, plant) {
            if let Some(attached) = Self::with_attached(id, Some(facing)) {
                w.set(pos, attached);
            }
        }
    }
}

// -------------------------------------------------------------------------------------------- Nether wart

/// Verrue du Nether (`age` 0 à 3), sur sable des âmes.
pub struct NetherWart;

impl NetherWart {
    fn supported(w: &BlockWorld, pos: [i32; 3]) -> bool {
        state::short_name(below(w, pos)) == "soul_sand"
    }
}

impl Behavior for NetherWart {
    fn can_be_placed_at(&self, w: &BlockWorld, ctx: &PlaceContext, _is_clicked: bool) -> bool {
        placeable(ctx, Self::supported(w, ctx.replace_pos))
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if !Self::supported(w, pos) {
            w.break_naturally(pos);
        }
    }

    fn ticks_randomly(&self, id: u32) -> bool {
        state::get_int(id, "age").unwrap_or(0) < 3
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let age = state::get_int(id, "age").unwrap_or(0);
        if age < 3 && w.rand_range(0, 10) == 0 {
            if let Some(grown) = state::with_int(id, "age", age + 1) {
                w.grow(pos, grown);
            }
        }
    }
}

// ------------------------------------------------------------------------------------------ Sweet berries

/// Buisson à baies sucrées (`growth`, 0 à 3 utilisés), sur terre ou boue sauf terre labourée.
pub struct SweetBerryBush;

const BERRY_MATURE: i32 = 3;

impl SweetBerryBush {
    fn supported(w: &BlockWorld, pos: [i32; 3]) -> bool {
        let support = below(w, pos);
        state::short_name(support) != "farmland" && (is_dirt(support) || is_mud(support))
    }

    /// PMMP `getBerryDropAmount`.
    fn berries(w: &BlockWorld, age: i32) -> u16 {
        if age == BERRY_MATURE {
            w.rand_range(2, 3) as u16
        } else if age >= 2 {
            w.rand_range(1, 2) as u16
        } else {
            0
        }
    }
}

impl Behavior for SweetBerryBush {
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
        let age = age(id).min(BERRY_MATURE);
        if age < BERRY_MATURE && is_bone_meal(ctx) {
            if let Some(grown) = state::with_int(id, "growth", age + 1) {
                if w.grow(pos, grown) {
                    use_bone_meal(w, pos, ctx);
                }
            }
        } else {
            let count = Self::berries(w, age);
            if count > 0 {
                if let Some(picked) = state::with_int(id, "growth", 1) {
                    w.set(pos, picked);
                }
                if let Some(item) = crate::item_registry::network_id("minecraft:sweet_berries") {
                    w.drop_item(
                        crate::block::world::center(pos),
                        mc_rs_proto::packets::player::ItemStack {
                            id: item,
                            count,
                            ..mc_rs_proto::packets::player::ItemStack::AIR
                        },
                    );
                }
                w.sound(
                    "block.sweet_berry_bush.pick",
                    [pos[0] as f32, pos[1] as f32, pos[2] as f32],
                );
            }
        }
        true
    }

    fn ticks_randomly(&self, id: u32) -> bool {
        age(id) < BERRY_MATURE
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if age(id) < BERRY_MATURE && w.rand_range(0, 2) == 1 {
            if let Some(grown) = state::with_int(id, "growth", age(id) + 1) {
                w.grow(pos, grown);
            }
        }
    }
}

// --------------------------------------------------------------------------------------------------- Cocoa

/// Cabosse de cacao (`age` 0 à 2, `direction` N0 E1 S2 O3 : PMMP `horizontalFacingSWNEInverted`), accrochée à
/// une bûche d'acajou.
pub struct Cocoa;

fn cocoa_direction(facing: Facing) -> Option<i32> {
    Some(match facing {
        Facing::North => 0,
        Facing::East => 1,
        Facing::South => 2,
        Facing::West => 3,
        _ => return None,
    })
}

fn cocoa_facing(id: u32) -> Option<Facing> {
    Some(match state::get_int(id, "direction")? {
        0 => Facing::North,
        1 => Facing::East,
        2 => Facing::South,
        3 => Facing::West,
        _ => return None,
    })
}

impl Cocoa {
    /// PMMP `canAttachTo` : bois d'acajou (bûche ou bois, écorcé ou non).
    fn can_attach_to(id: u32) -> bool {
        matches!(
            state::short_name(id),
            "jungle_log" | "stripped_jungle_log" | "jungle_wood" | "stripped_jungle_wood"
        )
    }

    fn grow(w: &mut BlockWorld, pos: [i32; 3], id: u32) -> bool {
        let age = state::get_int(id, "age").unwrap_or(0);
        if age < 2 {
            if let Some(grown) = state::with_int(id, "age", age + 1) {
                return w.grow(pos, grown);
            }
        }
        false
    }
}

impl Behavior for Cocoa {
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        if ctx.face.axis() == Axis::Y || !Self::can_attach_to(ctx.clicked_id) {
            return false;
        }
        let Some(id) =
            cocoa_direction(ctx.face).and_then(|d| state::with_int(ctx.block, "direction", d))
        else {
            return false;
        };
        tx.add(ctx.replace_pos, id);
        true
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

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let attached =
            cocoa_facing(id).is_some_and(|f| Self::can_attach_to(w.get(f.opposite().side(pos))));
        if !attached {
            w.break_naturally(pos);
        }
    }

    fn ticks_randomly(&self, id: u32) -> bool {
        state::get_int(id, "age").unwrap_or(0) < 2
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if w.rand_range(1, 5) == 1 {
            Self::grow(w, pos, id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run, use_item};

    #[test]
    fn crop_growth_uses_hydration_and_quarter_weight_for_nearby_soil() {
        let mut cache = flat_cache("crop-growth-soil");
        let y = ground(&mut cache);
        let pos = [0, y, 0];
        let wheat = BLOCKS.get("minecraft:wheat");
        let farmland = BLOCKS.get("minecraft:farmland");
        let dry = state::with_int(farmland, "moisturized_amount", 0).unwrap();
        let wet = state::with_int(farmland, "moisturized_amount", 1).unwrap();
        cache.set_block(0, y - 1, 0, dry);
        assert_eq!(
            growth_multiplier(&BlockWorld::new(&mut cache), pos, wheat),
            2.0
        );
        cache.set_block(0, y - 1, 0, wet);
        assert_eq!(
            growth_multiplier(&BlockWorld::new(&mut cache), pos, wheat),
            4.0
        );
        cache.set_block(-1, y - 1, 0, dry);
        cache.set_block(1, y - 1, 1, wet);
        let multiplier = growth_multiplier(&BlockWorld::new(&mut cache), pos, wheat);
        assert_eq!(multiplier, 5.0);
        assert_eq!(growth_roll_max(multiplier), 5);
        assert_eq!(growth_roll_max(5.5), 4);
        assert_eq!(growth_roll_max(2.5), 10);
    }

    #[test]
    fn crop_growth_penalizes_crossing_rows_and_diagonals_of_the_same_crop() {
        let mut cache = flat_cache("crop-growth-neighbours");
        let y = ground(&mut cache);
        let pos = [0, y, 0];
        let wheat = BLOCKS.get("minecraft:wheat");
        let carrots = BLOCKS.get("minecraft:carrots");
        let farmland = BLOCKS.get("minecraft:farmland");
        cache.set_block(
            0,
            y - 1,
            0,
            state::with_int(farmland, "moisturized_amount", 7).unwrap(),
        );
        cache.set_block(-1, y, 0, wheat);
        cache.set_block(1, y, 0, wheat);
        cache.set_block(0, y, 1, carrots);
        assert_eq!(
            growth_multiplier(&BlockWorld::new(&mut cache), pos, wheat),
            4.0
        );
        cache.set_block(0, y, 1, wheat);
        assert_eq!(
            growth_multiplier(&BlockWorld::new(&mut cache), pos, wheat),
            2.0
        );
        cache.set_block(1, y, 1, wheat);
        assert_eq!(
            growth_multiplier(&BlockWorld::new(&mut cache), pos, wheat),
            2.0
        );
        cache.set_block(0, y, 1, BLOCKS.air);
        assert_eq!(
            growth_multiplier(&BlockWorld::new(&mut cache), pos, wheat),
            2.0
        );
    }

    #[test]
    fn wheat_stops_growing_when_sky_light_drops_below_nine() {
        let mut cache = flat_cache("crop-growth-light");
        let y = ground(&mut cache);
        let pos = [0, y, 0];
        let wheat = BLOCKS.get("minecraft:wheat");
        cache.set_block(0, y - 1, 0, BLOCKS.get("minecraft:farmland"));
        cache.set_block(0, y, 0, wheat);
        cache.block_updates.rules.sky_light_reduction = 7;
        let mut world = BlockWorld::new(&mut cache);
        for _ in 0..1000 {
            Crop.on_random_tick(&mut world, pos, wheat);
        }
        assert_eq!(world.get(pos), wheat);
    }

    #[test]
    fn wheat_needs_farmland_and_grows_with_bone_meal() {
        let mut cache = flat_cache("wheat");
        let y = ground(&mut cache);
        // Sur la terre : refusé.
        use_item(
            &mut cache,
            "minecraft:wheat_seeds",
            [0, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
        assert_eq!(block(&cache, [0, y, 0]), BLOCKS.air);
        cache.set_block(0, y - 1, 0, BLOCKS.get("minecraft:farmland"));
        use_item(
            &mut cache,
            "minecraft:wheat_seeds",
            [0, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
        let wheat = block(&cache, [0, y, 0]);
        assert_eq!(state::name(wheat), "minecraft:wheat");
        assert_eq!(age(wheat), 0);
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
        let grown = age(block(&cache, [0, y, 0]));
        assert!((2..=5).contains(&grown), "{grown}");
        // La terre labourée retirée : le blé tombe.
        cache.set_block(0, y - 1, 0, BLOCKS.get("minecraft:dirt"));
        run(&mut cache, 2);
        assert_eq!(block(&cache, [0, y, 0]), BLOCKS.air);
    }

    #[test]
    fn wheat_grows_with_random_ticks() {
        // Chemin complet des ticks aléatoires (`updater::tick`, randomTickSpeed 1000), terre labourée près de
        // l'eau : sans eau, elle sécherait puis redeviendrait de la terre et le blé tomberait.
        let mut cache = flat_cache("wheat-ticks");
        let y = ground(&mut cache);
        cache.set_block(1, y - 1, 0, BLOCKS.water);
        cache.set_block(0, y - 1, 0, BLOCKS.get("minecraft:farmland"));
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:wheat"));
        cache.block_updates.rules.random_tick_speed = 1000;
        for _ in 0..1000 {
            crate::block::updater::tick(&mut cache, &[(0, 0)]);
            if age(block(&cache, [0, y, 0])) == CROP_MAX_AGE {
                break;
            }
        }
        assert_eq!(state::name(block(&cache, [0, y, 0])), "minecraft:wheat");
        assert_eq!(age(block(&cache, [0, y, 0])), CROP_MAX_AGE);
    }

    /// BDS 1.26.70.3, `fruits/fruit-sols`.
    #[test]
    fn fruits_grow_on_mud_and_moss_but_not_on_sand() {
        for (name, grows) in [
            ("dirt", true),
            ("farmland", true),
            ("moss_block", true),
            ("mud", true),
            ("muddy_mangrove_roots", true),
            ("sand", false),
            ("stone", false),
        ] {
            let id = BLOCKS.get(&format!("minecraft:{name}"));
            assert_eq!(bears_fruit(id), grows, "{name}");
        }
    }

    #[test]
    fn stem_grows_a_melon_and_attaches() {
        let mut cache = flat_cache("stem");
        let y = ground(&mut cache);
        cache.set_block(0, y - 1, 0, BLOCKS.get("minecraft:farmland"));
        let stem =
            state::with_int(state::default_state("melon_stem").unwrap(), "growth", 7).unwrap();
        cache.set_block(0, y, 0, stem);
        let mut attached = None;
        for _ in 0..20000 {
            let id = block(&cache, [0, y, 0]);
            crate::block::behavior::on_random_tick(&mut BlockWorld::new(&mut cache), [0, y, 0], id);
            attached = Stem::attached(block(&cache, [0, y, 0]));
            if attached.is_some() {
                break;
            }
        }
        let facing = attached.expect("la tige s'attache à un melon");
        assert_eq!(
            state::name(block(&cache, facing.side([0, y, 0]))),
            "minecraft:melon_block"
        );
        // Le melon cassé : la tige se libère.
        let melon = facing.side([0, y, 0]);
        cache.set_block(melon[0], melon[1], melon[2], BLOCKS.air);
        run(&mut cache, 1);
        assert_eq!(Stem::attached(block(&cache, [0, y, 0])), None);
    }

    #[test]
    fn cocoa_on_jungle_log() {
        let mut cache = flat_cache("cocoa");
        let y = ground(&mut cache);
        cache.set_block(1, y, 0, BLOCKS.get("minecraft:jungle_log"));
        use_item(
            &mut cache,
            "minecraft:cocoa_beans",
            [1, y, 0],
            Facing::West,
            [0.0, 0.5, 0.5],
            0.0,
        );
        let id = block(&cache, [0, y, 0]);
        assert_eq!(state::name(id), "minecraft:cocoa");
        assert_eq!(cocoa_facing(id), Some(Facing::West));
        cache.set_block(1, y, 0, BLOCKS.air);
        run(&mut cache, 2);
        assert_eq!(block(&cache, [0, y, 0]), BLOCKS.air);
    }

    #[test]
    fn berries_are_picked() {
        let mut cache = flat_cache("berries");
        let y = ground(&mut cache);
        let bush = state::with_int(
            state::default_state("sweet_berry_bush").unwrap(),
            "growth",
            3,
        )
        .unwrap();
        cache.set_block(0, y, 0, bush);
        use_item(
            &mut cache,
            "minecraft:air",
            [0, y, 0],
            Facing::Up,
            [0.5; 3],
            0.0,
        );
        assert_eq!(age(block(&cache, [0, y, 0])), 1);
        let drops = cache.block_updates.take_effects().drops;
        assert_eq!(drops.len(), 1);
        assert!((2..=3).contains(&drops[0].1.count));
    }
}

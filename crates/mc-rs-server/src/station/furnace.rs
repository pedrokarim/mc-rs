//! Four, haut fourneau et fumoir : port de PMMP `tile\Furnace::onUpdate` (combustible pris quand une cuisson est
//! possible, progression d'un tick par tick de jeu, 200 ticks au four, 100 au haut fourneau et au fumoir :
//! `FurnaceType`), bloc allumé pendant la combustion. L'expérience de chaque objet cuit est mise en réserve
//! (`StoredXPInt`, Allay `tickFurnace`) et rendue au joueur qui vide la sortie.
//!
//! Cases (PMMP `FurnaceInventory`) : 0 ingrédient, 1 combustible, 2 résultat. Recettes : celles de BDS
//! (`crafting::RECIPE_DB`, listes `furnace`, `blast_furnace`, `smoker`).

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::player::ItemStack;
use rand::Rng;

use super::{data, item_name, nbt_int, stack, BlockData};
use crate::block::container::{max_stack, same_item};
use crate::block::state;
use crate::block::world::{center, BlockWorld};
use crate::block_entities::BlockEntityKind;
use crate::world::chunk_cache::ChunkCache;

pub const SLOT_INPUT: usize = 0;
pub const SLOT_FUEL: usize = 1;
pub const SLOT_RESULT: usize = 2;

/// `ContainerSetData` (PMMP `ContainerSetDataPacket::PROPERTY_FURNACE_*`).
pub const PROPERTY_SMELT_PROGRESS: i32 = 0;
pub const PROPERTY_REMAINING_FUEL_TIME: i32 = 1;
pub const PROPERTY_MAX_FUEL_TIME: i32 = 2;

const KINDS: [BlockEntityKind; 3] = [
    BlockEntityKind::Furnace,
    BlockEntityKind::BlastFurnace,
    BlockEntityKind::Smoker,
];

/// PMMP `FurnaceType::getCookDurationTicks`.
pub fn cook_duration(kind: BlockEntityKind) -> i32 {
    match kind {
        BlockEntityKind::Furnace => 200,
        _ => 100,
    }
}

/// Résultat de la recette de cuisson de `input` dans ce four.
pub fn smelt_result(kind: BlockEntityKind, input: &ItemStack) -> Option<ItemStack> {
    let db = crate::crafting::RECIPE_DB.get()?;
    let recipe = match kind {
        BlockEntityKind::Furnace => db.match_furnace(input),
        BlockEntityKind::BlastFurnace => db.match_blast(input),
        BlockEntityKind::Smoker => db.match_smoker(input),
        _ => None,
    }?;
    Some(recipe.output.clone())
}

/// Fours des chunks actifs, un tick de jeu.
pub fn tick(cache: &mut ChunkCache, chunks: &[(i32, i32)]) {
    for pos in cache.block_entity_positions(chunks, &KINDS) {
        let mut w = BlockWorld::new(cache);
        tick_one(&mut w, pos);
    }
}

/// PMMP `Furnace::onUpdate`.
fn tick_one(w: &mut BlockWorld, pos: [i32; 3]) {
    let Some(be) = w.block_entity(pos) else {
        return;
    };
    let kind = be.kind;
    let mut items = be.items.clone();
    items.resize(3, ItemStack::AIR);
    let mut d = be.data.clone();
    let before = (items.clone(), d.clone());

    let raw = items[SLOT_INPUT].clone();
    let product = items[SLOT_RESULT].clone();
    let fuel = items[SLOT_FUEL].clone();
    let smelt = if raw.is_air() {
        None
    } else {
        smelt_result(kind, &raw)
    };
    let can_smelt = smelt.as_ref().is_some_and(|result| {
        raw.count > 0
            && (product.is_air()
                || (same_item(result, &product) && product.count < max_stack(&product)))
    });
    let fuel_ticks = item_name(&fuel).map_or(0, data::fuel_ticks) as i32;

    let was_burning = d.burn_time > 0;
    if d.burn_time <= 0 && can_smelt && fuel_ticks > 0 && fuel.count > 0 {
        // PMMP `checkFuel` : le combustible part, le seau de lave laisse un seau.
        d.burn_duration = fuel_ticks;
        d.burn_time = fuel_ticks;
        items[SLOT_FUEL] = fuel_residue(&fuel);
    }

    let duration = cook_duration(kind);
    if d.burn_time > 0 {
        d.burn_time -= 1;
        if let (Some(result), true) = (&smelt, can_smelt) {
            d.cook_time += 1;
            if d.cook_time >= duration {
                let mut out = result.clone();
                out.count = if product.is_air() {
                    result.count
                } else {
                    product.count + result.count
                };
                items[SLOT_RESULT] = out;
                let mut rest = raw.clone();
                rest.count -= 1;
                items[SLOT_INPUT] = if rest.count == 0 {
                    ItemStack::AIR
                } else {
                    rest
                };
                d.cook_time -= duration;
                d.stored_xp_milli += smelt_xp_milli(item_name(result).unwrap_or(""));
            }
        } else if d.burn_time <= 0 {
            d.burn_time = 0;
            d.cook_time = 0;
            d.burn_duration = 0;
        } else {
            d.cook_time = 0;
        }
    } else {
        d.burn_time = 0;
        d.cook_time = 0;
        d.burn_duration = 0;
    }

    let burning = d.burn_time > 0;
    if (items.clone(), d.clone()) != before {
        if let Some(be) = w.block_entity_mut(pos) {
            be.items = items;
            be.data = d;
        }
        w.update_around(pos);
    }
    // PMMP `onStartSmelting` / `onStopSmelting` : bloc allumé ou éteint.
    if burning != was_burning || is_lit(w.get(pos)) != burning {
        set_lit(w, pos, burning);
    }
    // Crépitement du four allumé, une chance sur 62,5 par tick (dragonfly `Furnace::Tick`) ; BDS l'envoie aussi,
    // toutes les 1,6 à 3,6 s sur le banc (`postes/four`).
    if burning && w.rng().gen::<f64>() <= CRACKLE_CHANCE {
        w.world_sound(crackle_sound(kind), center(pos));
    }
}

/// Probabilité par tick du crépitement (dragonfly).
const CRACKLE_CHANCE: f64 = 0.016;

/// Son du crépitement (dragonfly `FurnaceCrackle`, `BlastFurnaceCrackle`, `SmokerCrackle`).
fn crackle_sound(kind: BlockEntityKind) -> &'static str {
    match kind {
        BlockEntityKind::BlastFurnace => "block.blastfurnace.fire_crackle",
        BlockEntityKind::Smoker => "block.smoker.smoke",
        _ => "block.furnace.lit",
    }
}

/// Expérience d'un objet cuit, en millièmes de point (0,7 pour un lingot de fer : 700), cumulée sans arrondi.
fn smelt_xp_milli(result: &str) -> i32 {
    (data::smelt_xp(result) * 1000.0).round() as i32
}

/// Points rendus pour l'expérience cumulée : partie entière, plus un point avec la probabilité de la partie
/// fractionnaire, tirée une fois sur le total. Dix lingots de fer repris d'un coup rapportent 7 points chez BDS
/// 1.26.66.1, trois en rapportent 2 (sonde du banc et harnais `survie-outils/four`) ; tirer chaque lingot (Allay
/// `tickFurnace`) donnait de 4 à 10 points pour dix.
fn award_xp(milli: i32, rng: &mut impl Rng) -> u32 {
    let milli = milli.max(0);
    let mut points = milli / 1000;
    if rng.gen_range(0..1000) < milli % 1000 {
        points += 1;
    }
    points as u32
}

/// PMMP `Item::getFuelResidue` : un seau de lave rend un seau vide, un autre combustible un de moins.
fn fuel_residue(fuel: &ItemStack) -> ItemStack {
    if item_name(fuel) == Some("minecraft:lava_bucket") {
        return stack("minecraft:bucket", 1).unwrap_or(ItemStack::AIR);
    }
    let mut rest = fuel.clone();
    rest.count -= 1;
    if rest.count == 0 {
        ItemStack::AIR
    } else {
        rest
    }
}

fn is_lit(id: u32) -> bool {
    state::short_name(id).starts_with("lit_")
}

fn set_lit(w: &mut BlockWorld, pos: [i32; 3], lit: bool) {
    let id = w.get(pos);
    let short = state::short_name(id);
    let base = short.strip_prefix("lit_").unwrap_or(short);
    let name = if lit {
        format!("minecraft:lit_{base}")
    } else {
        format!("minecraft:{base}")
    };
    if let Some(next) = state::convert(id, &name) {
        if next != id {
            w.set(pos, next);
        }
    }
}

/// Valeurs envoyées aux joueurs qui regardent le four (PMMP `syncData`).
pub fn window_data(data: &BlockData) -> Vec<(i32, i32)> {
    vec![
        (PROPERTY_SMELT_PROGRESS, data.cook_time),
        (PROPERTY_REMAINING_FUEL_TIME, data.burn_time),
        (PROPERTY_MAX_FUEL_TIME, data.burn_duration),
    ]
}

/// Expérience en réserve, rendue au joueur qui prend la sortie (remise à zéro).
pub fn take_stored_xp(cache: &mut ChunkCache, pos: [i32; 3]) -> u32 {
    let mut w = BlockWorld::new(cache);
    let Some(be) = w.block_entity_mut(pos) else {
        return 0;
    };
    let milli = std::mem::take(&mut be.data.stored_xp_milli);
    award_xp(milli, &mut w.rng())
}

/// `BurnTime`, `CookTime`, `BurnDuration`, `StoredXPInt` (Short, comme BDS et dragonfly `Furnace::EncodeNBT`).
pub fn write_nbt(data: &BlockData, c: &mut NbtCompound) {
    c.insert("BurnTime".into(), NbtTag::Short(data.burn_time as i16));
    c.insert("CookTime".into(), NbtTag::Short(data.cook_time as i16));
    c.insert(
        "BurnDuration".into(),
        NbtTag::Short(data.burn_duration as i16),
    );
    // shortcut: la part fractionnaire de l'expérience en réserve est perdue à la sauvegarde (BDS n'écrit que des points
    // entiers), à reprendre si un relevé de BDS montre qu'il la garde.
    c.insert(
        "StoredXPInt".into(),
        NbtTag::Short((data.stored_xp_milli / 1000) as i16),
    );
}

/// Relit aussi `MaxTime` (PMMP `tile\Furnace::TAG_MAX_TIME`) pour les mondes écrits par PMMP.
pub fn read_nbt(data: &mut BlockData, c: &NbtCompound) {
    data.burn_time = nbt_int(c, "BurnTime").unwrap_or(0).max(0);
    data.cook_time = nbt_int(c, "CookTime").unwrap_or(0).max(0);
    data.burn_duration = nbt_int(c, "BurnDuration")
        .or_else(|| nbt_int(c, "MaxTime"))
        .unwrap_or(0)
        .max(0);
    data.stored_xp_milli = nbt_int(c, "StoredXPInt").unwrap_or(0).max(0) * 1000;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{flat_cache, ground};
    use crate::block_entities::BlockEntity;

    fn place_furnace(cache: &mut ChunkCache, name: &str, pos: [i32; 3], items: [ItemStack; 3]) {
        let id = state::default_state(name).unwrap();
        let mut w = BlockWorld::new(cache);
        w.set(pos, id);
        let kind = crate::block::container::kind_of(id).unwrap();
        let mut be = BlockEntity::new(kind, pos);
        be.items = items.to_vec();
        w.set_block_entity(be);
    }

    #[test]
    fn smelt_xp_is_drawn_once_on_the_total() {
        let mut rng = rand::thread_rng();
        assert_eq!(smelt_xp_milli("minecraft:iron_ingot"), 700);
        for _ in 0..200 {
            assert_eq!(award_xp(10 * 700, &mut rng), 7);
            assert!((2..=3).contains(&award_xp(3 * 700, &mut rng)));
        }
        assert_eq!(award_xp(-5, &mut rng), 0);
    }

    #[test]
    fn furnace_cooks_iron_in_200_ticks() {
        crate::crafting::init_for_tests();
        let mut cache = flat_cache("furnace");
        let y = ground(&mut cache);
        let pos = [0, y, 0];
        let ore = stack("minecraft:raw_iron", 2).unwrap();
        let coal = stack("minecraft:coal", 1).unwrap();
        place_furnace(
            &mut cache,
            "minecraft:furnace",
            pos,
            [ore, coal, ItemStack::AIR],
        );
        for _ in 0..199 {
            tick_one(&mut BlockWorld::new(&mut cache), pos);
        }
        let be = cache.block_entity(pos).unwrap();
        assert!(be.items[SLOT_RESULT].is_air());
        assert!(
            be.items[SLOT_FUEL].is_air(),
            "le charbon est pris au premier tick"
        );
        assert_eq!(
            state::short_name(cache_block(&mut cache, pos)),
            "lit_furnace"
        );
        tick_one(&mut BlockWorld::new(&mut cache), pos);
        let be = cache.block_entity(pos).unwrap();
        assert_eq!(
            item_name(&be.items[SLOT_RESULT]),
            Some("minecraft:iron_ingot")
        );
        assert_eq!(be.items[SLOT_INPUT].count, 1);
        assert_eq!(be.data.burn_time, 1600 - 200);
    }

    #[test]
    fn blast_furnace_is_twice_as_fast_and_goes_out() {
        crate::crafting::init_for_tests();
        let mut cache = flat_cache("blast");
        let y = ground(&mut cache);
        let pos = [0, y, 0];
        let ore = stack("minecraft:raw_iron", 1).unwrap();
        let stick = stack("minecraft:stick", 1).unwrap();
        place_furnace(
            &mut cache,
            "minecraft:blast_furnace",
            pos,
            [ore, stick, ItemStack::AIR],
        );
        for _ in 0..100 {
            tick_one(&mut BlockWorld::new(&mut cache), pos);
        }
        let be = cache.block_entity(pos).unwrap();
        // Le bâton brûle 100 ticks : juste assez pour un lingot.
        assert_eq!(
            item_name(&be.items[SLOT_RESULT]),
            Some("minecraft:iron_ingot")
        );
        tick_one(&mut BlockWorld::new(&mut cache), pos);
        assert_eq!(
            state::short_name(cache_block(&mut cache, pos)),
            "blast_furnace"
        );
    }

    fn cache_block(cache: &mut ChunkCache, pos: [i32; 3]) -> u32 {
        BlockWorld::new(cache).get(pos)
    }
}

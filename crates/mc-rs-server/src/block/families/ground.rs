//! Sols et feuillages : herbe et mycélium qui gagnent la terre (PMMP `Grass`, `Mycelium`), terre (`Dirt`), terre
//! labourée (`Farmland`), chemin (`GrassPath`), feuilles qui se décomposent loin d'un tronc (`Leaves`).

use super::crops::{is_bone_meal, use_bone_meal};
use super::is_water;
use crate::block::behavior::{Behavior, InteractContext, ItemChange, PlaceContext, Transaction};
use crate::block::facing::Facing;
use crate::block::physics;
use crate::block::state;
use crate::block::world::{center, BlockWorld};
use crate::world::block_registry::BLOCKS;

fn up(pos: [i32; 3]) -> [i32; 3] {
    Facing::Up.side(pos)
}

fn is_hoe(ctx: &InteractContext) -> bool {
    ctx.item_short().ends_with("_hoe")
}

fn is_shovel(ctx: &InteractContext) -> bool {
    ctx.item_short().ends_with("_shovel")
}

/// PMMP `ItemUseOnBlockSound` : `LevelSoundEvent::ITEM_USE_ON` avec le nouveau bloc.
pub fn item_use_on_sound(w: &mut BlockWorld, pos: [i32; 3], block: u32) {
    w.block_sound("item.use.on", pos, block);
}

/// Outil utilisé sur le bloc : usure d'un point, son, nouveau bloc. BDS 1.26.70.3 n'envoie le son au joueur que
/// pour la pelle (chemin) : la houe ne le joue que chez le client (suite `objets`, `outil-*_hoe`).
// shortcut: le son de la houe est retiré pour tous, seul le joueur qui agit est mesuré ; à relever avec un second
// joueur (`player2`) pour savoir si BDS l'envoie aux autres.
fn till(w: &mut BlockWorld, pos: [i32; 3], new: u32, ctx: &mut InteractContext) {
    ctx.item_change = ItemChange::Damage(1);
    if is_shovel(ctx) {
        item_use_on_sound(w, pos, new);
    }
    w.set(pos, new);
}

// ------------------------------------------------------------------------------------------------- Grass

/// Bloc d'herbe.
pub struct Grass;

impl Grass {
    /// PMMP `TallGrass::growGrass($world, $pos, $random, 8, 2)` : fleurs et herbe autour, sur l'herbe libre.
    fn grow_grass(w: &mut BlockWorld, pos: [i32; 3]) {
        let plants = [
            BLOCKS.get("minecraft:dandelion"),
            BLOCKS.get("minecraft:poppy"),
            BLOCKS.short_grass,
            BLOCKS.short_grass,
            BLOCKS.short_grass,
            BLOCKS.short_grass,
        ];
        for _ in 0..8 {
            let x = w.rand_range(pos[0] - 2, pos[0] + 2);
            let z = w.rand_range(pos[2] - 2, pos[2] + 2);
            if w.get([x, pos[1] + 1, z]) == BLOCKS.air
                && w.get([x, pos[1], z]) == BLOCKS.grass_block
            {
                let plant = plants[w.rand_range(0, plants.len() as i32 - 1) as usize];
                w.set([x, pos[1] + 1, z], plant);
            }
        }
    }
}

impl Behavior for Grass {
    fn ticks_randomly(&self, _id: u32) -> bool {
        true
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        let above = up(pos);
        if !w.light_at_least(above, 4) && physics::light_dampening(w.get(above)) >= 2 {
            w.spread(pos, BLOCKS.get("minecraft:dirt"), pos);
        } else if w.light_at_least(above, 9) {
            for _ in 0..4 {
                let target = [
                    w.rand_range(pos[0] - 1, pos[0] + 1),
                    w.rand_range(pos[1] - 3, pos[1] + 1),
                    w.rand_range(pos[2] - 1, pos[2] + 1),
                ];
                let target_up = up(target);
                if state::short_name(w.get(target)) != "dirt"
                    || !w.light_at_least(target_up, 4)
                    || physics::light_dampening(w.get(target_up)) >= 2
                {
                    continue;
                }
                w.spread(target, BLOCKS.grass_block, pos);
            }
        }
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        _id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        if w.get(up(pos)) != BLOCKS.air {
            return false;
        }
        if is_bone_meal(ctx) {
            use_bone_meal(w, pos, ctx);
            Self::grow_grass(w, pos);
            return true;
        }
        if ctx.face != Facing::Down {
            if is_hoe(ctx) {
                till(w, pos, BLOCKS.get("minecraft:farmland"), ctx);
                return true;
            }
            if is_shovel(ctx) {
                till(w, pos, BLOCKS.get("minecraft:grass_path"), ctx);
                return true;
            }
        }
        false
    }
}

// --------------------------------------------------------------------------------------------- Mycelium

/// Mycélium.
pub struct Mycelium;

impl Behavior for Mycelium {
    fn ticks_randomly(&self, _id: u32) -> bool {
        true
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        let target = [
            w.rand_range(pos[0] - 1, pos[0] + 1),
            w.rand_range(pos[1] - 2, pos[1] + 2),
            w.rand_range(pos[2] - 1, pos[2] + 1),
        ];
        if state::short_name(w.get(target)) == "dirt" && physics::is_transparent(w.get(up(target)))
        {
            w.spread(target, BLOCKS.get("minecraft:mycelium"), pos);
        }
    }
}

// -------------------------------------------------------------------------------------------------- Dirt

/// Terre, terre stérile (`coarse_dirt`) et terre racinée (`dirt_with_roots`).
pub struct Dirt;

impl Behavior for Dirt {
    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        let short = state::short_name(id);
        if ctx.face != Facing::Down && is_hoe(ctx) {
            if w.get(up(pos)) != BLOCKS.air {
                return true;
            }
            let new = if short == "dirt" {
                BLOCKS.get("minecraft:farmland")
            } else {
                BLOCKS.get("minecraft:dirt")
            };
            till(w, pos, new, ctx);
            if short == "dirt_with_roots" {
                if let Some(roots) = crate::item_registry::network_id("minecraft:hanging_roots") {
                    w.drop_item(
                        center(pos),
                        mc_rs_proto::packets::player::ItemStack {
                            id: roots,
                            count: 1,
                            ..mc_rs_proto::packets::player::ItemStack::AIR
                        },
                    );
                }
            }
            return true;
        }
        if short == "dirt_with_roots" && is_bone_meal(ctx) {
            let down = Facing::Down.side(pos);
            if w.get(down) == BLOCKS.air {
                ctx.item_change = ItemChange::Consume(1);
                w.set(down, BLOCKS.get("minecraft:hanging_roots"));
            }
            return true;
        }
        false
    }
}

// ---------------------------------------------------------------------------------------------- Farmland

/// Terre labourée (`moisturized_amount` 0 à 7).
pub struct Farmland;

const MAX_WETNESS: i32 = 7;

impl Farmland {
    /// PMMP `canHydrate` : de l'eau dans le pavé 9 × 2 × 9 centré sur le bloc, à sa hauteur ou au-dessus.
    // shortcut: PMMP garde la dernière eau trouvée (waterPositionIndex) pour ne pas refaire la recherche, à ajouter si
    // le profilage montre ce balayage
    fn can_hydrate(w: &BlockWorld, pos: [i32; 3]) -> bool {
        (0..2).any(|y| {
            (-4..=4)
                .any(|x| (-4..=4).any(|z| is_water(w.get([pos[0] + x, pos[1] + y, pos[2] + z]))))
        })
    }

    fn wetness(id: u32) -> i32 {
        state::get_int(id, "moisturized_amount").unwrap_or(0)
    }

    /// Bloc qui garde la terre labourée sèche : étiquette `minecraft:crop` de Bedrock (relevé de BDS dans
    /// `.reference/Allay/data/resources/unpacked/block_tags.json`, Allay `BlockFarmlandBaseComponentImpl`). Les
    /// tiges de melon et de citrouille n'en sont pas. PMMP rend la terre même sous le blé ; BDS 1.26.66.1 garde la
    /// terre sèche sous le blé (sonde du banc de parité, 128 plants sur terre sèche à `randomTickSpeed` 300).
    fn maintained_by(above: u32) -> bool {
        matches!(
            state::short_name(above),
            "wheat"
                | "carrots"
                | "potatoes"
                | "beetroot"
                | "sweet_berry_bush"
                | "torchflower_crop"
                | "pitcher_crop"
        )
    }

    /// PMMP `Farmland::onEntityLand` : un être vivant qui tombe de plus d'un demi-bloc la piétine, avec une chance
    /// qui croît avec la hauteur de chute.
    pub fn on_entity_land(w: &mut BlockWorld, pos: [i32; 3], fall_distance: f32) {
        if state::short_name(w.get(pos)) != "farmland" {
            return;
        }
        if rand::random::<f32>() < fall_distance - 0.5 {
            w.set(pos, BLOCKS.get("minecraft:dirt"));
        }
    }
}

impl Behavior for Farmland {
    /// Un bloc solide au-dessus la rend en terre, pas une culture : la tige de pichet a une boîte de collision et
    /// BDS 1.26.70.3 garde pourtant la terre labourée (`objets/graine-pitcher_pod`).
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        let above = w.get(up(pos));
        if physics::is_solid(above) && !Self::maintained_by(above) {
            w.set(pos, BLOCKS.get("minecraft:dirt"));
        }
    }

    fn ticks_randomly(&self, _id: u32) -> bool {
        true
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let wetness = Self::wetness(id);
        let new = if !Self::can_hydrate(w, pos) {
            if wetness == 0 {
                if !Self::maintained_by(w.get(up(pos))) {
                    w.set(pos, BLOCKS.get("minecraft:dirt"));
                }
                return;
            }
            wetness - 1
        } else if wetness < MAX_WETNESS {
            MAX_WETNESS
        } else {
            return;
        };
        if let Some(changed) = state::with_int(id, "moisturized_amount", new) {
            w.set_without_update(pos, changed);
        }
    }
}

// --------------------------------------------------------------------------------------------- Grass path

/// Chemin (`grass_path`) : redevient de la terre sous un bloc solide.
pub struct GrassPath;

impl Behavior for GrassPath {
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if physics::is_solid(w.get(up(pos))) {
            w.set(pos, BLOCKS.get("minecraft:dirt"));
        }
    }
}

// ------------------------------------------------------------------------------------------------ Leaves

/// Feuilles : `persistent_bit` (PMMP `noDecay`) et `update_bit` (PMMP `checkDecay`).
pub struct Leaves;

const MAX_LOG_DISTANCE: i32 = 4;

/// PMMP `Wood` : bûches, bois, tiges et hyphes du Nether, écorcés ou non.
pub fn is_wood(id: u32) -> bool {
    let short = state::short_name(id);
    state::has(id, "pillar_axis")
        && (short.ends_with("_log")
            || short.ends_with("_wood")
            || short.ends_with("_stem")
            || short.ends_with("_hyphae"))
}

impl Leaves {
    /// PMMP `Leaves::findLog` : recherche en profondeur, à travers les feuilles, d'un tronc à 4 blocs au plus.
    fn find_log(
        w: &BlockWorld,
        pos: [i32; 3],
        visited: &mut std::collections::HashSet<[i32; 3]>,
        distance: i32,
    ) -> bool {
        if !visited.insert(pos) {
            return false;
        }
        let id = w.get(pos);
        if is_wood(id) {
            return true;
        }
        if state::has(id, "persistent_bit") && distance <= MAX_LOG_DISTANCE {
            for face in Facing::ALL {
                if Self::find_log(w, face.side(pos), visited, distance + 1) {
                    return true;
                }
            }
        }
        false
    }

    fn no_decay(id: u32) -> bool {
        state::get_bool(id, "persistent_bit") == Some(true)
    }

    fn check_decay(id: u32) -> bool {
        state::get_bool(id, "update_bit") == Some(true)
    }
}

impl Behavior for Leaves {
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let block = state::with_bool(ctx.block, "persistent_bit", true).unwrap_or(ctx.block);
        tx.add(ctx.replace_pos, block);
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if !Self::no_decay(id) && !Self::check_decay(id) {
            if let Some(check) = state::with_bool(id, "update_bit", true) {
                w.set_without_update(pos, check);
            }
        }
    }

    fn ticks_randomly(&self, id: u32) -> bool {
        !Self::no_decay(id) && Self::check_decay(id)
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if Self::no_decay(id) || !Self::check_decay(id) {
            return;
        }
        let mut ev = crate::event::block::LeavesDecayEvent {
            position: pos,
            block_runtime_id: id,
            cancelled: false,
        };
        let cancelled = !w.call_event(&mut ev);
        if cancelled || Self::find_log(w, pos, &mut Default::default(), 0) {
            if let Some(checked) = state::with_bool(id, "update_bit", false) {
                w.set_without_update(pos, checked);
            }
        } else {
            w.break_naturally(pos);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run, use_item};

    #[test]
    fn hoe_and_shovel_on_grass() {
        let mut cache = flat_cache("till");
        let y = ground(&mut cache);
        cache.set_block(0, y - 1, 0, BLOCKS.grass_block);
        cache.set_block(1, y - 1, 0, BLOCKS.grass_block);
        let ctx = use_item(
            &mut cache,
            "minecraft:iron_hoe",
            [0, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        )
        .expect("la houe agit");
        assert!(matches!(ctx.item_change, ItemChange::Damage(1)));
        assert_eq!(
            state::name(block(&cache, [0, y - 1, 0])),
            "minecraft:farmland"
        );
        use_item(
            &mut cache,
            "minecraft:iron_shovel",
            [1, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
        assert_eq!(
            state::name(block(&cache, [1, y - 1, 0])),
            "minecraft:grass_path"
        );
        // Un bloc posé sur le chemin le rend à la terre.
        cache.set_block(1, y, 0, BLOCKS.stone);
        run(&mut cache, 1);
        assert_eq!(state::name(block(&cache, [1, y - 1, 0])), "minecraft:dirt");
    }

    #[test]
    fn farmland_dries_without_water_and_hydrates_near_it() {
        let mut cache = flat_cache("farmland");
        let y = ground(&mut cache);
        let wet =
            state::with_int(BLOCKS.get("minecraft:farmland"), "moisturized_amount", 1).unwrap();
        cache.set_block(0, y - 1, 0, wet);
        let mut w = BlockWorld::new(&mut cache);
        Farmland.on_random_tick(&mut w, [0, y - 1, 0], wet);
        let dry = w.get([0, y - 1, 0]);
        assert_eq!(Farmland::wetness(dry), 0);
        // Sous le blé, la terre sèche reste ; sous une tige de melon, elle redevient de la terre.
        w.set([0, y, 0], BLOCKS.get("minecraft:wheat"));
        Farmland.on_random_tick(&mut w, [0, y - 1, 0], dry);
        assert_eq!(state::name(w.get([0, y - 1, 0])), "minecraft:farmland");
        w.set([0, y, 0], BLOCKS.get("minecraft:melon_stem"));
        Farmland.on_random_tick(&mut w, [0, y - 1, 0], dry);
        assert_eq!(state::name(w.get([0, y - 1, 0])), "minecraft:dirt");
        w.set([0, y, 0], BLOCKS.air);
        w.set([3, y - 1, 3], BLOCKS.water);
        w.set([0, y - 1, 0], BLOCKS.get("minecraft:farmland"));
        let dry = w.get([0, y - 1, 0]);
        Farmland.on_random_tick(&mut w, [0, y - 1, 0], dry);
        assert_eq!(Farmland::wetness(w.get([0, y - 1, 0])), MAX_WETNESS);
        // Une chute de 3 blocs piétine toujours (chance 2,5).
        Farmland::on_entity_land(&mut w, [0, y - 1, 0], 3.0);
        assert_eq!(state::name(w.get([0, y - 1, 0])), "minecraft:dirt");
    }

    #[test]
    fn leaves_decay_away_from_logs() {
        let mut cache = flat_cache("leaves");
        let y = ground(&mut cache);
        let leaves = BLOCKS.get("minecraft:oak_leaves");
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:oak_log"));
        cache.set_block(1, y, 0, leaves);
        cache.set_block(2, y, 0, leaves);
        // Le tronc coupé : les feuilles sont marquées puis tombent.
        cache.set_block(0, y, 0, BLOCKS.air);
        run(&mut cache, 1);
        let marked = block(&cache, [1, y, 0]);
        assert_eq!(state::get_bool(marked, "update_bit"), Some(true));
        Leaves.on_random_tick(&mut BlockWorld::new(&mut cache), [1, y, 0], marked);
        run(&mut cache, 1);
        assert_eq!(block(&cache, [1, y, 0]), BLOCKS.air);
        // Des feuilles posées à la main ne tombent pas.
        use_item(
            &mut cache,
            "minecraft:oak_leaves",
            [5, y - 1, 5],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
        let placed = block(&cache, [5, y, 5]);
        assert_eq!(state::get_bool(placed, "persistent_bit"), Some(true));
        assert!(!Leaves.ticks_randomly(placed));
    }

    #[test]
    fn leaves_near_a_log_stay() {
        let mut cache = flat_cache("leaves-log");
        let y = ground(&mut cache);
        let marked =
            state::with_bool(BLOCKS.get("minecraft:oak_leaves"), "update_bit", true).unwrap();
        cache.set_block(0, y + 3, 0, BLOCKS.get("minecraft:oak_log"));
        cache.set_block(1, y + 3, 0, marked);
        Leaves.on_random_tick(&mut BlockWorld::new(&mut cache), [1, y + 3, 0], marked);
        assert_eq!(
            state::get_bool(block(&cache, [1, y + 3, 0]), "update_bit"),
            Some(false)
        );
    }

    #[test]
    fn grass_spreads_to_lit_dirt() {
        let mut cache = flat_cache("grass");
        let y = ground(&mut cache);
        for x in -1..=1 {
            for z in -1..=1 {
                cache.set_block(x, y - 1, z, BLOCKS.get("minecraft:dirt"));
            }
        }
        cache.set_block(0, y - 1, 0, BLOCKS.grass_block);
        for _ in 0..200 {
            let mut w = BlockWorld::new(&mut cache);
            Grass.on_random_tick(&mut w, [0, y - 1, 0], BLOCKS.grass_block);
        }
        let spread = (-1..=1)
            .flat_map(|x| (-1..=1).map(move |z| (x, z)))
            .filter(|&(x, z)| block(&cache, [x, y - 1, z]) == BLOCKS.grass_block)
            .count();
        assert!(spread > 1, "{spread}");
    }
}

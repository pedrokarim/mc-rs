//! Blocs orientés à la pose : PMMP `PillarRotationTrait` (axe de la face cliquée), `FacesOppositePlacingPlayerTrait`
//! (face tournée vers le joueur), `Anvil`, `Stair`, `Slab` (dont la dalle double).
//!
//! La forme d'angle des escaliers (`minecraft:corner`, état de voisinage apparu en 1.26.50, inconnu de PMMP) suit
//! dragonfly `Stairs::calculateCorner`, recalculée à la pose et à chaque mise à jour d'un voisin.

use super::player_facing;
use crate::block::behavior::{Behavior, PlaceContext, Transaction};
use crate::block::facing::{self, Axis, Facing};
use crate::block::state;
use crate::block::world::BlockWorld;

const CARDINAL: &str = "minecraft:cardinal_direction";
const CORNER: &str = "minecraft:corner";

/// Écrit une direction horizontale dans la propriété que porte le bloc, avec la correspondance de PMMP :
/// `minecraft:cardinal_direction` (`horizontalFacingCardinal`), `facing_direction` des terres cuites vernissées
/// (`horizontalFacingClassic`), `direction` (`horizontalFacingSWNE` : métier à tisser, bibliothèque sculptée,
/// lits).
pub fn write_horizontal(id: u32, facing: Facing) -> Option<u32> {
    if let Some(name) = facing.cardinal_name() {
        if state::has(id, CARDINAL) {
            return state::with_str(id, CARDINAL, name);
        }
    }
    if state::has(id, "facing_direction") {
        return state::with_int(id, "facing_direction", facing.index() as i32);
    }
    if state::has(id, "direction") {
        return state::with_int(id, "direction", facing::swne_value(facing)?);
    }
    None
}

/// Lit la direction horizontale écrite par `write_horizontal`.
pub fn read_horizontal(id: u32) -> Option<Facing> {
    if let Some(name) = state::get_str(id, CARDINAL) {
        return Facing::from_cardinal_name(name);
    }
    if let Some(v) = state::get_int(id, "facing_direction") {
        return Facing::from_index(v);
    }
    facing::from_swne_value(state::get_int(id, "direction")?)
}

/// Blocs de PMMP qui utilisent `FacesOppositePlacingPlayerTrait` (et les fourneaux, `Furnace`).
pub fn faces_opposite_player(short: &str) -> bool {
    matches!(
        short,
        "carved_pumpkin"
            | "lit_pumpkin"
            | "chest"
            | "trapped_chest"
            | "ender_chest"
            | "end_portal_frame"
            | "furnace"
            | "lit_furnace"
            | "blast_furnace"
            | "lit_blast_furnace"
            | "smoker"
            | "lit_smoker"
            | "lectern"
            | "loom"
            | "stonecutter_block"
            | "chiseled_bookshelf"
    ) || short.ends_with("_glazed_terracotta")
        // Statue du golem de cuivre : tournée vers le joueur chez BDS 1.26.70.3 (`blocs-masse/cuivre-*`).
        || short.ends_with("copper_golem_statue")
        // Citrouille et ghast séché : tournés vers le joueur chez BDS 1.26.70.3 (`blocs-masse/vegetaux-2`,
        // `divers-1` : ouest pour un regard vers l'est).
        || matches!(short, "pumpkin" | "dried_ghast")
}

/// PMMP `FacesOppositePlacingPlayerTrait::place`.
pub fn place_facing_opposite(ctx: &PlaceContext, tx: &mut Transaction) -> bool {
    let mut id = ctx.block;
    if let Some(facing) = player_facing(ctx) {
        id = write_horizontal(id, facing.opposite()).unwrap_or(id);
    }
    tx.add(ctx.replace_pos, id);
    true
}

pub struct FacesOppositePlayer;

impl Behavior for FacesOppositePlayer {
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        place_facing_opposite(ctx, tx)
    }
}

/// Tige de l'End et paratonnerres (PMMP `EndRod::place`, `LightningRod::place`) : tournés vers la face cliquée ; une
/// tige posée sur une tige de même sens prend le sens opposé. Paratonnerre posé sur le dessus d'un bloc : vers le
/// haut chez BDS 1.26.70.3 (`blocs-masse/cuivre-*`).
pub struct FacesClickedFace;

impl Behavior for FacesClickedFace {
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let mut facing = ctx.face;
        if state::short_name(ctx.block) == "end_rod"
            && state::short_name(ctx.clicked_id) == "end_rod"
            && state::get_int(ctx.clicked_id, "facing_direction") == Some(facing.index() as i32)
        {
            facing = facing.opposite();
        }
        let id = state::with_int(ctx.block, "facing_direction", facing.index() as i32)
            .unwrap_or(ctx.block);
        tx.add(ctx.replace_pos, id);
        true
    }
}

/// Tête ou crâne (PMMP `MobHead::place`) : refusé sur la face du dessous, `facing_direction` = face cliquée. Sa
/// rotation au sol part dans la tuile (`command_tiles::on_player_placed`).
pub struct MobHead;

impl Behavior for MobHead {
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        if ctx.face == Facing::Down {
            return false;
        }
        let id = state::with_int(ctx.block, "facing_direction", ctx.face.index() as i32)
            .unwrap_or(ctx.block);
        tx.add(ctx.replace_pos, id);
        true
    }
}

/// Têtes et crânes de mob.
pub fn is_mob_head(short: &str) -> bool {
    short.ends_with("_head") || short.ends_with("_skull")
}

pub fn faces_clicked_face(short: &str) -> bool {
    short == "end_rod" || short.ends_with("lightning_rod")
}

/// Éventail de corail au sol (PMMP `FloorCoralFan::place`) : posé par un joueur, axe Z selon l'angle entre le joueur
/// et la case, défaut de Bedrock MCPE-125311 compris (tout angle négatif donne Z) ; relevé sur BDS 1.26.70.3
/// (`blocs-masse/coraux-*`, `coral_fan_direction` à 1). Posé sans eau sur une face, il est mort dès la pose
/// (`dead = !isCoveredWithWater()`), comme chez BDS.
pub struct FloorCoralFan;

impl Behavior for FloorCoralFan {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let mut id = ctx.block;
        let short = state::short_name(id);
        if !short.starts_with("dead_")
            && !super::attached::CoralBlock::covered_with_water(w, ctx.replace_pos)
        {
            let direction = state::get_int(id, "coral_fan_direction").unwrap_or(0);
            if let Some(dead) = state::default_state(&format!("minecraft:dead_{short}")) {
                id = state::with_int(dead, "coral_fan_direction", direction).unwrap_or(dead);
            }
        }
        if let Some(player) = &ctx.player {
            let dx = f64::from(ctx.replace_pos[0]) - f64::from(player.position[0]).floor();
            let dz = f64::from(ctx.replace_pos[2]) - f64::from(player.position[2]).floor();
            // Angle du vecteur normalisé de PMMP : la normalisation ne le change pas.
            let angle = dz.atan2(dx).to_degrees();
            if angle <= 45.0 || 315.0 <= angle || (135.0..=225.0).contains(&angle) {
                id = state::with_int(id, "coral_fan_direction", 1).unwrap_or(id);
            }
        }
        tx.add(ctx.replace_pos, id);
        true
    }
}

/// PMMP `PillarRotationTrait::place` : axe de la face cliquée.
pub struct Pillar;

impl Behavior for Pillar {
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let axis = match ctx.face.axis() {
            Axis::X => "x",
            Axis::Y => "y",
            Axis::Z => "z",
        };
        tx.add(
            ctx.replace_pos,
            state::with_str(ctx.block, "pillar_axis", axis).unwrap_or(ctx.block),
        );
        true
    }
}

/// PMMP `Anvil::place` : direction du joueur tournée d'un quart de tour antihoraire.
pub struct Anvil;

impl Behavior for Anvil {
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let mut id = ctx.block;
        if let Some(facing) = player_facing(ctx) {
            id = write_horizontal(id, facing.rotate_y(false)).unwrap_or(id);
        }
        tx.add(ctx.replace_pos, id);
        true
    }
}

/// PMMP `Stair::place` (encodage `encodeStairs` : `weirdo_direction` « 5 moins », `upside_down_bit`), puis l'angle
/// formé avec les escaliers voisins (`minecraft:corner`).
pub struct Stairs;

impl Stairs {
    /// Côté haut de l'escalier (direction du joueur qui l'a posé).
    fn facing(id: u32) -> Option<Facing> {
        facing::from_five_minus_value(state::get_int(id, "weirdo_direction")?)
    }

    fn upside_down(id: u32) -> bool {
        state::get_bool(id, "upside_down_bit").unwrap_or(false)
    }

    fn is_stairs(id: u32) -> bool {
        state::has(id, "weirdo_direction") && state::has(id, CORNER)
    }

    /// Escalier voisin du côté `face`, tourné et retourné comme `id` et du même type : l'angle n'est pas formé de
    /// ce côté (dragonfly `Stairs::continued`).
    fn continued(w: &BlockWorld, pos: [i32; 3], id: u32, face: Facing) -> bool {
        let side = w.get(face.side(pos));
        Self::is_stairs(side)
            && Self::facing(side) == Self::facing(id)
            && Self::upside_down(side) == Self::upside_down(id)
            && state::same_type(side, id)
    }

    /// dragonfly `Stairs::calculateCorner` : escalier tourné de côté devant (angle extérieur) ou derrière (angle
    /// intérieur), à la même hauteur.
    fn corner(w: &BlockWorld, pos: [i32; 3], id: u32) -> &'static str {
        let Some(facing) = Self::facing(id) else {
            return "none";
        };
        let (left, right) = (facing.rotate_y(false), facing.rotate_y(true));
        let neighbour = |face: Facing| {
            let other = w.get(face.side(pos));
            if Self::is_stairs(other) && Self::upside_down(other) == Self::upside_down(id) {
                Self::facing(other)
            } else {
                None
            }
        };
        if let Some(front) = neighbour(facing) {
            if front == left && !Self::continued(w, pos, id, right) {
                return "outer_left";
            }
            if front == right && !Self::continued(w, pos, id, left) {
                return "outer_right";
            }
        }
        if let Some(back) = neighbour(facing.opposite()) {
            if back == left && !Self::continued(w, pos, id, left) {
                return "inner_left";
            }
            if back == right && !Self::continued(w, pos, id, right) {
                return "inner_right";
            }
        }
        "none"
    }

    fn with_corner(w: &BlockWorld, pos: [i32; 3], id: u32) -> u32 {
        state::with_str(id, CORNER, Self::corner(w, pos, id)).unwrap_or(id)
    }
}

impl Behavior for Stairs {
    /// dragonfly `Stairs::NeighbourUpdateTick` : l'angle suit les escaliers voisins.
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let new = Self::with_corner(w, pos, id);
        if new != id {
            w.set(pos, new);
        }
    }

    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let mut id = ctx.block;
        if let Some(facing) = player_facing(ctx) {
            id = state::with_int(
                id,
                "weirdo_direction",
                facing::five_minus_value(facing).unwrap(),
            )
            .unwrap_or(id);
        }
        let upside_down =
            (ctx.click[1] > 0.5 && ctx.face != Facing::Up) || ctx.face == Facing::Down;
        id = state::with_bool(id, "upside_down_bit", upside_down).unwrap_or(id);
        tx.add(ctx.replace_pos, Self::with_corner(w, ctx.replace_pos, id));
        true
    }
}

/// Moitié d'une dalle simple.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Half {
    Top,
    Bottom,
}

fn half(id: u32) -> Option<Half> {
    match state::get_str(id, "minecraft:vertical_half")? {
        "top" => Some(Half::Top),
        "bottom" => Some(Half::Bottom),
        _ => None,
    }
}

/// Dalle double d'une dalle simple (`oak_slab` → `oak_double_slab`), PMMP `encodeSlab` : position écrite
/// « bottom » pour la dalle double.
pub fn double_slab_of(slab: u32) -> Option<u32> {
    let short = state::short_name(slab);
    let base = short.strip_suffix("_slab")?;
    let double = state::default_state(&format!("minecraft:{base}_double_slab"))?;
    state::with_str(double, "minecraft:vertical_half", "bottom").or(Some(double))
}

/// PMMP `Slab::canBePlacedAt` / `place`.
pub struct Slab;

impl Slab {
    /// La dalle remplacée est une dalle simple du même type, que l'on complète.
    fn combines(ctx: &PlaceContext, is_clicked: bool) -> bool {
        if !state::same_type(ctx.replace_id, ctx.block) {
            return false;
        }
        match half(ctx.replace_id) {
            Some(Half::Top) => ctx.click[1] <= 0.5 || (!is_clicked && ctx.face == Facing::Up),
            Some(Half::Bottom) => ctx.click[1] >= 0.5 || (!is_clicked && ctx.face == Facing::Down),
            None => false,
        }
    }
}

impl Behavior for Slab {
    fn can_be_placed_at(&self, _w: &BlockWorld, ctx: &PlaceContext, is_clicked: bool) -> bool {
        crate::block::behavior::can_be_replaced(ctx.replace_id) || Self::combines(ctx, is_clicked)
    }

    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let fills = state::same_type(ctx.replace_id, ctx.block)
            && match half(ctx.replace_id) {
                Some(Half::Top) => ctx.click[1] <= 0.5 || ctx.face == Facing::Up,
                Some(Half::Bottom) => ctx.click[1] >= 0.5 || ctx.face == Facing::Down,
                None => false,
            };
        let id = if fills {
            match double_slab_of(ctx.block) {
                Some(double) => double,
                None => return false,
            }
        } else {
            let top = (ctx.face != Facing::Up && ctx.click[1] > 0.5) || ctx.face == Facing::Down;
            state::with_str(
                ctx.block,
                "minecraft:vertical_half",
                if top { "top" } else { "bottom" },
            )
            .unwrap_or(ctx.block)
        };
        tx.add(ctx.replace_pos, id);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_slabs_exist_for_slabs() {
        let oak = state::default_state("oak_slab").unwrap();
        let double = double_slab_of(oak).unwrap();
        assert_eq!(state::name(double), "minecraft:oak_double_slab");
        assert!(double_slab_of(state::default_state("stone").unwrap()).is_none());
    }

    use crate::block::testing::{block, flat_cache, ground, run, use_item};
    use crate::world::block_registry::BLOCKS;
    use crate::world::chunk_cache::ChunkCache;

    /// Escalier écrit comme par /setblock (`weirdo_direction`, renversé ou non), voisins prévenus au tick suivant.
    fn put_stairs(
        cache: &mut ChunkCache,
        name: &str,
        pos: [i32; 3],
        weirdo: i32,
        upside_down: bool,
    ) {
        let id = state::with_int(BLOCKS.get(name), "weirdo_direction", weirdo).unwrap();
        let id = state::with_bool(id, "upside_down_bit", upside_down).unwrap();
        cache.set_block(pos[0], pos[1], pos[2], id);
        run(cache, 1);
    }

    fn corner(cache: &ChunkCache, pos: [i32; 3]) -> &'static str {
        match state::get_str(block(cache, pos), CORNER).unwrap() {
            "outer_left" => "outer_left",
            "outer_right" => "outer_right",
            "inner_left" => "inner_left",
            "inner_right" => "inner_right",
            _ => "none",
        }
    }

    /// Angles relevés sur BDS 1.26.66.1 (`bds-capture connections`) : escalier tourné vers l'est (0), voisin
    /// tourné vers le nord (3) ou le sud (2), devant (est) ou derrière (ouest).
    #[test]
    fn stairs_corners_like_bds() {
        let mut cache = flat_cache("stairs");
        let y = ground(&mut cache);
        let oak = "minecraft:oak_stairs";
        let cases = [
            (1, 3, "outer_left"),
            (-1, 3, "inner_left"),
            (1, 2, "outer_right"),
            (-1, 2, "inner_right"),
        ];
        for (i, (dx, weirdo, expected)) in cases.into_iter().enumerate() {
            let z = i as i32 * 3;
            put_stairs(&mut cache, oak, [0, y, z], 0, false);
            put_stairs(&mut cache, oak, [dx, y, z], weirdo, false);
            assert_eq!(corner(&cache, [0, y, z]), expected);
            assert_eq!(corner(&cache, [dx, y, z]), "none");
        }

        // Escalier de pierre devant : l'angle se forme ; escalier renversé devant : non.
        put_stairs(&mut cache, oak, [0, y, 12], 0, false);
        put_stairs(&mut cache, "minecraft:stone_stairs", [1, y, 12], 3, false);
        assert_eq!(corner(&cache, [0, y, 12]), "outer_left");
        put_stairs(&mut cache, oak, [0, y, 15], 0, false);
        put_stairs(&mut cache, oak, [1, y, 15], 3, true);
        assert_eq!(corner(&cache, [0, y, 15]), "none");

        // Escalier tourné comme lui à sa droite : l'angle extérieur gauche ne se forme pas.
        put_stairs(&mut cache, oak, [0, y, 18], 0, false);
        put_stairs(&mut cache, oak, [0, y, 19], 0, false);
        put_stairs(&mut cache, oak, [1, y, 18], 3, false);
        assert_eq!(corner(&cache, [0, y, 18]), "none");

        // Pose au clic, joueur tourné vers l'est, devant un escalier tourné vers le nord.
        put_stairs(&mut cache, oak, [1, y, 21], 3, false);
        use_item(
            &mut cache,
            oak,
            [0, y - 1, 21],
            Facing::Up,
            [0.5, 1.0, 0.5],
            -90.0,
        );
        let placed = block(&cache, [0, y, 21]);
        assert_eq!(state::get_int(placed, "weirdo_direction"), Some(0));
        assert_eq!(corner(&cache, [0, y, 21]), "outer_left");
    }

    #[test]
    fn horizontal_properties_round_trip() {
        for name in ["furnace", "loom", "black_glazed_terracotta", "chest"] {
            let id = state::default_state(name).unwrap();
            for facing in Facing::HORIZONTAL {
                let written = write_horizontal(id, facing).unwrap_or_else(|| panic!("{name}"));
                assert_eq!(read_horizontal(written), Some(facing), "{name} {facing:?}");
            }
        }
    }
}

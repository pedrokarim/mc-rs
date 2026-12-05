//! États de voisinage de Bedrock 1.26.50 (`minecraft:corner` des escaliers, `minecraft:connection_*` des
//! barrières, vitres et barreaux), recalculés sur les blocs posés par une structure : BDS les déduit des
//! voisins une fois la structure posée, pas des propriétés du gabarit (relevé sur les épaves de BDS 1.26.66).
//!
//! Escaliers : `BlockStairsBaseComponentImpl::calculateCorner` d'Allay (voisin de devant d'abord, angle
//! extérieur ; puis voisin de derrière, angle intérieur ; un escalier aligné sur le côté du coude l'empêche).
//! Barrières : PMMP `Fence::readStateFromWorld` (barrière de la même famille, portillon, ou face pleine) ;
//! vitres et barreaux : PMMP `Thin::readStateFromWorld` (vitre, barreaux, muret, ou face pleine).
//! Murets : relevés sur BDS (`wall_shape`) ; PMMP ne connaît que les raccords bas.

use crate::block::facing::Facing;
use crate::block::physics;
use crate::world::block_registry::BLOCKS;
use crate::world::block_state_lookup;

const CORNER: &str = "minecraft:corner";

/// Directions horizontales `(dx, dz)` : est, ouest, sud, nord (ordre de `weirdo_direction`).
const EWSN: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// Le bloc a-t-il un état de voisinage à recalculer ?
pub(crate) fn has_shape(id: u32) -> bool {
    is_stairs(id)
        || is_wall(id)
        || block_state_lookup::state_int(id, "minecraft:connection_north").is_some()
}

/// Muret (états `wall_connection_type_*` et `wall_post_bit`) ?
pub(crate) fn is_wall(id: u32) -> bool {
    block_state_lookup::state_int(id, WALL_POST).is_some()
}

const WALL_POST: &str = "wall_post_bit";
/// États des raccords d'un muret, dans l'ordre de [`EWSN`].
const WALL_SIDES: [&str; 4] = [
    "wall_connection_type_east",
    "wall_connection_type_west",
    "wall_connection_type_south",
    "wall_connection_type_north",
];

/// Escalier (état `minecraft:corner`) ?
pub(crate) fn is_stairs(id: u32) -> bool {
    block_state_lookup::state_string(id, CORNER).is_some()
}

/// `id` avec ses états de voisinage recalculés ; `neighbour(dx, dy, dz)` rend le bloc voisin.
pub(crate) fn refresh(id: u32, neighbour: impl Fn(i32, i32, i32) -> u32) -> u32 {
    if block_state_lookup::state_string(id, CORNER).is_some() {
        let corner = stair_corner(id, &neighbour);
        return block_state_lookup::with_states(id, &[(CORNER, corner)]).unwrap_or(id);
    }
    if is_wall(id) {
        return wall_shape(id, &neighbour);
    }
    let name = BLOCKS.name_for(id).unwrap_or("");
    let kind = if name.ends_with("_fence") {
        Connects::Fence(name == "minecraft:nether_brick_fence")
    } else if name.ends_with("_pane") || name.ends_with("_bars") {
        Connects::Thin
    } else {
        return id;
    };
    let mut changes = Vec::with_capacity(4);
    for (key, (dx, dz), face) in [
        ("minecraft:connection_east", (1, 0), Facing::West),
        ("minecraft:connection_west", (-1, 0), Facing::East),
        ("minecraft:connection_south", (0, 1), Facing::North),
        ("minecraft:connection_north", (0, -1), Facing::South),
    ] {
        let side = neighbour(dx, 0, dz);
        let on = kind.connects_to(side) || physics::support(side, face).is_full();
        changes.push((key, if on { "1" } else { "0" }));
    }
    block_state_lookup::with_states(id, &changes).unwrap_or(id)
}

enum Connects {
    /// Barrière ; `true` pour la barrière en briques du Nether, qui ne se raccorde qu'aux siennes.
    Fence(bool),
    Thin,
}

impl Connects {
    fn connects_to(&self, side: u32) -> bool {
        let name = BLOCKS.name_for(side).unwrap_or("");
        match self {
            Connects::Fence(nether) => {
                name.ends_with("fence_gate")
                    || (name.ends_with("_fence")
                        && (name == "minecraft:nether_brick_fence") == *nether)
            }
            Connects::Thin => {
                name.ends_with("_pane") || name.ends_with("_bars") || name.ends_with("_wall")
            }
        }
    }
}

/// Muret recalculé, d'après les murets de deux manoirs de BDS 1.26.66 (1 500 murets relevés) : raccord vers
/// un muret, une vitre, des barreaux, un portillon dans l'axe ou une face pleine ; raccord haut (`tall`) sous
/// un bloc dont la face du dessous est pleine, ou sous un muret dont le raccord de ce côté est haut, bas
/// (`short`) sinon ; poteau sous un muret qui en a un, et partout ailleurs sauf sur un passage droit entre
/// deux raccords opposés. Java (`WallBlock.updateShape`) diffère : pas de poteau au croisement de quatre
/// raccords bas, raccord haut sous tout muret qui couvre ce côté.
///
/// shortcut: BDS calcule chaque muret quand il le pose puis à chaque pose d'un voisin, dans l'ordre du gabarit
/// (un muret sous un muret devenu haut plus tard reste bas) ; mc-rs calcule une fois la structure posée, de haut
/// en bas. À reprendre en suivant l'ordre de pose si les écarts de murets comptent (0,3 % des états du manoir).
fn wall_shape(id: u32, neighbour: &impl Fn(i32, i32, i32) -> u32) -> u32 {
    let above = neighbour(0, 1, 0);
    let above_wall = is_wall(above);
    let above_full = physics::support(above, Facing::Down).is_full();
    let mut sides = ["none"; 4];
    for (face, (dx, dz)) in EWSN.iter().enumerate() {
        let side = neighbour(*dx, 0, *dz);
        let toward = [Facing::West, Facing::East, Facing::North, Facing::South][face];
        if !wall_connects(side, face) && !physics::support(side, toward).is_full() {
            continue;
        }
        let tall = above_full
            || (above_wall
                && block_state_lookup::state_string(above, WALL_SIDES[face]) == Some("tall"));
        sides[face] = if tall { "tall" } else { "short" };
    }
    let none = |face: usize| sides[face] == "none";
    let count = sides.iter().filter(|s| **s != "none").count();
    let straight = count == 2 && ((!none(0) && !none(1)) || (!none(2) && !none(3)));
    let post =
        (above_wall && block_state_lookup::state_int(above, WALL_POST) == Some(1)) || !straight;
    let mut changes: Vec<(&str, &str)> = WALL_SIDES.iter().copied().zip(sides).collect();
    changes.push((WALL_POST, if post { "1" } else { "0" }));
    block_state_lookup::with_states(id, &changes).unwrap_or(id)
}

/// Le muret se raccorde-t-il à `side`, voisin du côté `face` (indice dans [`EWSN`]) ? Muret, vitre, barreaux,
/// ou portillon dont l'axe croise ce côté.
fn wall_connects(side: u32, face: usize) -> bool {
    if is_wall(side) {
        return true;
    }
    let name = BLOCKS.name_for(side).unwrap_or("");
    if name.ends_with("_pane") || name.ends_with("_bars") {
        return true;
    }
    if name.ends_with("fence_gate") {
        // Portillon tourné vers le nord ou le sud : il raccorde ses voisins de l'est et de l'ouest.
        let gate_axis = match block_state_lookup::state_string(side, "minecraft:cardinal_direction")
        {
            Some("north" | "south") => 0,
            Some(_) => 1,
            None => return false,
        };
        return axis(face) == gate_axis;
    }
    false
}

/// Indice dans [`EWSN`] du côté plein d'un escalier.
fn stair_facing(id: u32) -> Option<usize> {
    block_state_lookup::state_int(id, "weirdo_direction").map(|d| d as usize & 3)
}

fn same_half_stair(other: u32, id: u32) -> bool {
    block_state_lookup::state_string(other, CORNER).is_some()
        && block_state_lookup::state_int(other, "upside_down_bit")
            == block_state_lookup::state_int(id, "upside_down_bit")
}

/// Direction tournée d'un quart de tour dans le sens inverse des aiguilles d'une montre, vue du dessus.
fn ccw(face: usize) -> usize {
    // est -> nord, ouest -> sud, sud -> est, nord -> ouest
    [3, 2, 0, 1][face]
}

fn opposite(face: usize) -> usize {
    [1, 0, 3, 2][face]
}

fn axis(face: usize) -> usize {
    face / 2
}

fn stair_corner(id: u32, neighbour: &impl Fn(i32, i32, i32) -> u32) -> &'static str {
    let Some(facing) = stair_facing(id) else {
        return "none";
    };
    let at = |face: usize| neighbour(EWSN[face].0, 0, EWSN[face].1);
    let continues_run =
        |other: u32| same_half_stair(other, id) && stair_facing(other) == Some(facing);

    let front = at(facing);
    if same_half_stair(front, id) {
        if let Some(front_facing) = stair_facing(front) {
            if axis(front_facing) != axis(facing) && !continues_run(at(opposite(front_facing))) {
                return if front_facing == ccw(facing) {
                    "outer_left"
                } else {
                    "outer_right"
                };
            }
        }
    }
    let back = at(opposite(facing));
    if same_half_stair(back, id) {
        if let Some(back_facing) = stair_facing(back) {
            if axis(back_facing) != axis(facing) && !continues_run(at(back_facing)) {
                return if back_facing == ccw(facing) {
                    "inner_left"
                } else {
                    "inner_right"
                };
            }
        }
    }
    "none"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stairs(dir: i32) -> u32 {
        block_state_lookup::resolve(&format!(
            "minecraft:oak_stairs[weirdo_direction={dir},upside_down_bit=false]"
        ))
        .unwrap()
    }

    #[test]
    fn fence_connects_to_solid_and_fences() {
        let fence = BLOCKS.get("minecraft:oak_fence");
        let spruce = BLOCKS.get("minecraft:spruce_fence");
        let out = refresh(fence, |dx, _, dz| match (dx, dz) {
            (1, 0) => BLOCKS.stone,
            (0, 1) => spruce,
            _ => BLOCKS.air,
        });
        assert_eq!(
            block_state_lookup::state_int(out, "minecraft:connection_east"),
            Some(1)
        );
        assert_eq!(
            block_state_lookup::state_int(out, "minecraft:connection_south"),
            Some(1)
        );
        assert_eq!(
            block_state_lookup::state_int(out, "minecraft:connection_west"),
            Some(0)
        );
        assert_eq!(
            block_state_lookup::state_int(out, "minecraft:connection_north"),
            Some(0)
        );
    }

    #[test]
    fn wall_post_and_height_follow_bds() {
        let wall = BLOCKS.get("minecraft:cobblestone_wall");
        let side = |out: u32, face: &str| {
            block_state_lookup::state_string(out, &format!("wall_connection_type_{face}"))
        };
        let post = |out: u32| block_state_lookup::state_int(out, WALL_POST);
        // Passage droit est-ouest à l'air libre : raccords bas, pas de poteau.
        let line = refresh(
            wall,
            |dx, dy, _| if dy == 0 && dx != 0 { wall } else { BLOCKS.air },
        );
        assert_eq!(
            (side(line, "east"), side(line, "west")),
            (Some("short"), Some("short"))
        );
        assert_eq!(side(line, "north"), Some("none"));
        assert_eq!(post(line), Some(0));
        // Le même sous un bloc plein : raccords hauts, toujours sans poteau.
        let covered = refresh(wall, |dx, dy, _| match (dx, dy) {
            (0, 1) => BLOCKS.stone,
            (_, 0) if dx != 0 => wall,
            _ => BLOCKS.air,
        });
        assert_eq!(side(covered, "east"), Some("tall"));
        assert_eq!(post(covered), Some(0));
        // Croisement de quatre raccords bas : poteau (Java n'en met pas).
        let cross = refresh(wall, |dx, dy, dz| {
            if dy == 0 && (dx, dz) != (0, 0) {
                wall
            } else {
                BLOCKS.air
            }
        });
        assert_eq!(side(cross, "south"), Some("short"));
        assert_eq!(post(cross), Some(1));
    }

    #[test]
    fn stair_outer_corner() {
        // Escalier plein côté est, escalier plein côté nord devant lui (à l'est) : angle extérieur gauche.
        let east = stairs(0);
        let north = stairs(3);
        let out = refresh(east, |dx, _, dz| {
            if (dx, dz) == (1, 0) {
                north
            } else {
                BLOCKS.air
            }
        });
        assert_eq!(
            block_state_lookup::state_string(out, CORNER),
            Some("outer_left")
        );
        let alone = refresh(east, |_, _, _| BLOCKS.air);
        assert_eq!(
            block_state_lookup::state_string(alone, CORNER),
            Some("none")
        );
    }
}

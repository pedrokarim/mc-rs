//! Rails (Allay `BlockRailBaseComponentImpl`, `BlockPoweredRailBaseComponentImpl`,
//! `BlockDetectorRailBaseComponentImpl`) : forme à la pose (droits, pentes, virages pour le rail simple) et
//! reprise des rails voisins, rails de propulsion et d'activation alimentés en chaîne (8 rails au plus depuis le
//! rail alimenté), rail détecteur sous un wagonnet.
//!
//! `rail_direction` : 0 nord-sud, 1 est-ouest, 2 à 5 pentes montant vers l'est, l'ouest, le nord et le sud, 6 à
//! 9 virages sud-est, sud-ouest, nord-ouest, nord-est (rail simple seulement).

use super::{is_powered, notify_around, MAX_POWER};
use crate::block::behavior::{Behavior, PlaceContext, Transaction};
use crate::block::facing::Facing;
use crate::block::physics;
use crate::block::state;
use crate::block::world::BlockWorld;

const DIRECTION: &str = "rail_direction";
const DATA: &str = "rail_data_bit";
/// Longueur d'une chaîne de rails alimentés par un seul rail alimenté (Allay `MAX_CHAIN_LENGTH`).
const MAX_CHAIN: u32 = 8;
/// Vérification d'un rail détecteur enfoncé.
const DETECTOR_INTERVAL: u64 = 20;

/// Forme d'un rail (Allay `RailOrientation`, l'ordre suit les valeurs de `rail_direction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    NorthSouth,
    EastWest,
    AscendingEast,
    AscendingWest,
    AscendingNorth,
    AscendingSouth,
    SouthEast,
    SouthWest,
    NorthWest,
    NorthEast,
}

impl Shape {
    const ALL: [Shape; 10] = [
        Shape::NorthSouth,
        Shape::EastWest,
        Shape::AscendingEast,
        Shape::AscendingWest,
        Shape::AscendingNorth,
        Shape::AscendingSouth,
        Shape::SouthEast,
        Shape::SouthWest,
        Shape::NorthWest,
        Shape::NorthEast,
    ];

    pub fn from_meta(meta: i32) -> Shape {
        Shape::ALL
            .get(meta as usize)
            .copied()
            .unwrap_or(Shape::NorthSouth)
    }

    pub fn meta(self) -> i32 {
        self as i32
    }

    /// Les deux côtés que relie le rail.
    pub fn ends(self) -> [Facing; 2] {
        use Facing::*;
        match self {
            Shape::NorthSouth | Shape::AscendingNorth | Shape::AscendingSouth => [North, South],
            Shape::EastWest | Shape::AscendingEast | Shape::AscendingWest => [East, West],
            Shape::SouthEast => [South, East],
            Shape::SouthWest => [South, West],
            Shape::NorthWest => [North, West],
            Shape::NorthEast => [North, East],
        }
    }

    /// Côté vers lequel le rail monte.
    pub fn ascending(self) -> Option<Facing> {
        match self {
            Shape::AscendingEast => Some(Facing::East),
            Shape::AscendingWest => Some(Facing::West),
            Shape::AscendingNorth => Some(Facing::North),
            Shape::AscendingSouth => Some(Facing::South),
            _ => None,
        }
    }

    pub fn has_end(self, face: Facing) -> bool {
        self.ends().contains(&face)
    }

    fn straight(face: Facing) -> Shape {
        match face {
            Facing::East | Facing::West => Shape::EastWest,
            _ => Shape::NorthSouth,
        }
    }

    fn ascending_to(face: Facing) -> Shape {
        match face {
            Facing::West => Shape::AscendingWest,
            Facing::North => Shape::AscendingNorth,
            Facing::South => Shape::AscendingSouth,
            _ => Shape::AscendingEast,
        }
    }

    fn curved(a: Facing, b: Facing) -> Option<Shape> {
        [
            Shape::SouthEast,
            Shape::SouthWest,
            Shape::NorthWest,
            Shape::NorthEast,
        ]
        .into_iter()
        .find(|s| s.has_end(a) && s.has_end(b))
    }

    fn straight_or_curved(a: Facing, b: Facing) -> Option<Shape> {
        if a.opposite() == b {
            Some(Shape::straight(a))
        } else {
            Shape::curved(a, b)
        }
    }
}

pub fn is_rail(id: u32) -> bool {
    matches!(
        state::short_name(id),
        "rail" | "golden_rail" | "activator_rail" | "detector_rail"
    )
}

/// Seul le rail simple tourne.
fn can_curve(id: u32) -> bool {
    state::short_name(id) == "rail"
}

pub fn shape(id: u32) -> Shape {
    Shape::from_meta(state::get_int(id, DIRECTION).unwrap_or(0))
}

/// Rail de propulsion ou d'activation alimenté, ou rail détecteur enfoncé (`rail_data_bit`).
pub fn is_active(id: u32) -> bool {
    state::get_bool(id, DATA).unwrap_or(false)
}

fn on_full_top(w: &BlockWorld, pos: [i32; 3]) -> bool {
    physics::support(w.get(pos), Facing::Up).is_full()
}

/// Lecture du monde avec les formes déjà décidées par la pose en cours (pas encore écrites).
struct View<'a, 'w> {
    w: &'a BlockWorld<'w>,
    pending: Vec<([i32; 3], i32)>,
}

impl View<'_, '_> {
    fn get(&self, pos: [i32; 3]) -> u32 {
        let id = self.w.get(pos);
        match self.pending.iter().rev().find(|(p, _)| *p == pos) {
            Some(&(_, meta)) => state::with_int(id, DIRECTION, meta).unwrap_or(id),
            None => id,
        }
    }

    fn set(&mut self, pos: [i32; 3], shape: Shape) {
        self.pending.push((pos, shape.meta()));
    }

    /// Allay `getVerifiedConnections` : côtés du rail en `pos` qui touchent un rail tourné vers lui (au même
    /// niveau, un au-dessus ou un au-dessous).
    fn verified(&self, pos: [i32; 3]) -> Vec<Facing> {
        let own = shape(self.get(pos));
        own.ends()
            .into_iter()
            .filter(|&face| {
                let side = face.side(pos);
                [side, Facing::Up.side(side), Facing::Down.side(side)]
                    .into_iter()
                    .any(|p| {
                        let id = self.get(p);
                        is_rail(id) && shape(id).has_end(face.opposite())
                    })
            })
            .collect()
    }

    /// Allay `findRailsAround`.
    fn around(&self, pos: [i32; 3]) -> Vec<([i32; 3], Facing)> {
        let mut out = Vec::new();
        for face in Facing::HORIZONTAL {
            let side = face.side(pos);
            for p in [side, Facing::Up.side(side), Facing::Down.side(side)] {
                if is_rail(self.get(p)) {
                    out.push((p, face));
                    break;
                }
            }
        }
        out
    }

    /// Allay `connectOne` : relie le rail posé en `this` au voisin `neighbor` du côté `face`, en reprenant la
    /// forme du voisin s'il a une extrémité libre.
    fn connect_one(&mut self, this: [i32; 3], neighbor: [i32; 3], face: Facing) -> Shape {
        let delta = this[1] - neighbor[1];
        let own = if delta == -1 {
            Shape::ascending_to(face)
        } else {
            Shape::straight(face)
        };
        let neighbor_id = self.get(neighbor);
        if !is_rail(neighbor_id) {
            return Shape::straight(face);
        }
        let toward = if delta == 1 {
            Shape::ascending_to(face.opposite())
        } else {
            Shape::straight(face)
        };
        let verified = self.verified(neighbor);
        match verified.as_slice() {
            [] => {
                self.set(neighbor, toward);
                own
            }
            [connected] => {
                let connected = *connected;
                if can_curve(neighbor_id) && connected != face {
                    if let Some(curve) = Shape::curved(face.opposite(), connected) {
                        self.set(neighbor, curve);
                    }
                    return own;
                }
                if connected == face {
                    if shape(neighbor_id).ascending().is_none() {
                        self.set(neighbor, toward);
                    }
                    return own;
                }
                let current = shape(neighbor_id);
                if current.has_end(Facing::North) && current.has_end(Facing::South) {
                    self.set(neighbor, toward);
                    return own;
                }
                Shape::NorthSouth
            }
            _ => Shape::NorthSouth,
        }
    }

    /// Allay `connectTwo`.
    fn connect_two(
        &mut self,
        this: [i32; 3],
        first: ([i32; 3], Facing),
        second: ([i32; 3], Facing),
        curve: bool,
    ) -> Shape {
        self.connect_one(this, first.0, first.1);
        self.connect_one(this, second.0, second.1);
        if first.1.opposite() == second.1 {
            if this[1] - first.0[1] == -1 {
                return Shape::ascending_to(first.1);
            }
            if this[1] - second.0[1] == -1 {
                return Shape::ascending_to(second.1);
            }
        }
        if curve {
            Shape::straight_or_curved(first.1, second.1).unwrap_or(Shape::straight(first.1))
        } else {
            Shape::straight(first.1)
        }
    }
}

/// Allay `place` : forme du rail posé en `pos` et formes reprises des rails voisins.
pub fn placement(w: &BlockWorld, pos: [i32; 3], id: u32) -> (Shape, Vec<([i32; 3], i32)>) {
    let mut view = View {
        w,
        pending: Vec::new(),
    };
    let curve = can_curve(id);
    // Allay `findRailsAroundAffected` : seuls les voisins qui ont une extrémité libre.
    let neighbors: Vec<([i32; 3], Facing)> = view
        .around(pos)
        .into_iter()
        .filter(|&(p, _)| view.verified(p).len() < 2)
        .collect();
    let by_face = |face: Facing| neighbors.iter().copied().find(|n| n.1 == face);
    let faces: Vec<Facing> = neighbors.iter().map(|n| n.1).collect();
    let shape = match neighbors.len() {
        0 => Shape::NorthSouth,
        1 => view.connect_one(pos, neighbors[0].0, neighbors[0].1),
        4 => {
            if curve {
                view.connect_two(
                    pos,
                    by_face(Facing::South).unwrap(),
                    by_face(Facing::East).unwrap(),
                    curve,
                )
            } else {
                view.connect_two(
                    pos,
                    by_face(Facing::East).unwrap(),
                    by_face(Facing::West).unwrap(),
                    curve,
                )
            }
        }
        2 if curve => view.connect_two(pos, neighbors[0], neighbors[1], curve),
        _ if curve => {
            let pair = [Shape::SouthEast, Shape::NorthEast, Shape::SouthWest]
                .into_iter()
                .map(Shape::ends)
                .find(|ends| faces.contains(&ends[0]) && faces.contains(&ends[1]));
            match pair {
                Some([a, b]) => {
                    view.connect_two(pos, by_face(a).unwrap(), by_face(b).unwrap(), curve)
                }
                None => Shape::NorthSouth,
            }
        }
        _ => {
            // Allay : l'axe du côté d'indice le plus grand (ordre Allay des faces : nord, sud, ouest, est).
            let order = |f: Facing| match f {
                Facing::North => 2,
                Facing::South => 3,
                Facing::West => 4,
                Facing::East => 5,
                _ => 0,
            };
            let face = faces.iter().copied().max_by_key(|&f| order(f)).unwrap();
            match by_face(face.opposite()) {
                Some(opposite) => view.connect_two(pos, by_face(face).unwrap(), opposite, curve),
                None => view.connect_one(pos, by_face(face).unwrap().0, face),
            }
        }
    };
    (shape, view.pending)
}

/// Rails de propulsion et d'activation (Allay `BlockPoweredRailBaseComponentImpl`) : alimentés directement ou
/// par un rail du même type alimenté directement, à 8 rails au plus dans l'axe.
fn chain_powered(w: &BlockWorld, pos: [i32; 3], id: u32) -> bool {
    if is_powered(w, pos) {
        return true;
    }
    let own = shape(id);
    own.ends()
        .into_iter()
        .any(|face| chain_from(w, pos, face, own, id, 0))
}

fn chain_from(
    w: &BlockWorld,
    pos: [i32; 3],
    face: Facing,
    own: Shape,
    id: u32,
    depth: u32,
) -> bool {
    if depth >= MAX_CHAIN {
        return false;
    }
    let mut next = face.side(pos);
    if own.ascending() == Some(face) {
        next = Facing::Up.side(next);
    }
    let mut next_id = w.get(next);
    if !state::same_type(next_id, id) {
        let below = Facing::Down.side(next);
        let below_id = w.get(below);
        if !state::same_type(below_id, id) {
            return false;
        }
        next = below;
        next_id = below_id;
    }
    let next_shape = shape(next_id);
    if !next_shape.has_end(face) && !next_shape.has_end(face.opposite()) {
        return false;
    }
    if is_powered(w, next) {
        return true;
    }
    chain_from(w, next, face, next_shape, id, depth + 1)
}

/// Écrit `rail_data_bit` et prévient les voisins (et ceux du bloc vers lequel le rail monte).
fn set_active(w: &mut BlockWorld, pos: [i32; 3], id: u32, on: bool) {
    let Some(new_id) = state::with_bool(id, DATA, on) else {
        return;
    };
    w.set(pos, new_id);
    w.update_around(pos);
    if let Some(up) = shape(id).ascending() {
        w.update_around(up.side(pos));
    }
}

/// Un wagonnet est sur le rail détecteur en `pos`.
pub fn on_entity_inside(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    if is_active(id) || !minecart_on(w, pos) {
        return;
    }
    if let Some(new_id) = state::with_bool(id, DATA, true) {
        w.set(pos, new_id);
        notify_around(w, pos);
        w.schedule(pos, DETECTOR_INTERVAL);
    }
}

fn minecart_on(w: &BlockWorld, pos: [i32; 3]) -> bool {
    let min = [pos[0] as f32 + 0.2, pos[1] as f32, pos[2] as f32 + 0.2];
    let max = [
        pos[0] as f32 + 0.8,
        pos[1] as f32 + 0.8,
        pos[2] as f32 + 0.8,
    ];
    super::sources::entities_in(w, min, max)
        .iter()
        .any(|e| e.kind == super::sources::EntityKind::Minecart)
}

pub struct Rail;

impl Behavior for Rail {
    fn can_be_placed_at(&self, w: &BlockWorld, ctx: &PlaceContext, _is_clicked: bool) -> bool {
        crate::block::behavior::can_be_replaced(ctx.replace_id)
            && on_full_top(w, Facing::Down.side(ctx.replace_pos))
    }

    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let (shape, neighbors) = placement(w, ctx.replace_pos, ctx.block);
        let Some(id) = state::with_int(ctx.block, DIRECTION, shape.meta()) else {
            return false;
        };
        tx.add(ctx.replace_pos, id);
        for (pos, meta) in neighbors {
            let neighbor = w.get(pos);
            if let Some(new_id) = state::with_int(neighbor, DIRECTION, meta) {
                if new_id != neighbor {
                    tx.add(pos, new_id);
                }
            }
        }
        true
    }

    fn on_post_place(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        self.on_nearby_block_change(w, pos, id);
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        // Allay `onNeighborUpdate` : appui plein dessous, et bloc plein du côté où le rail monte.
        let up = shape(id).ascending();
        if !on_full_top(w, Facing::Down.side(pos))
            || up.is_some_and(|face| !on_full_top(w, face.side(pos)))
        {
            w.break_naturally(pos);
            return;
        }
        if matches!(state::short_name(id), "golden_rail" | "activator_rail") {
            let should = chain_powered(w, pos, id);
            if should != is_active(id) {
                set_active(w, pos, id, should);
            }
        }
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if state::short_name(id) != "detector_rail" || !is_active(id) {
            return;
        }
        if minecart_on(w, pos) {
            w.schedule(pos, DETECTOR_INTERVAL);
        } else {
            set_active(w, pos, id, false);
            notify_around(w, pos);
        }
    }

    fn weak_power(&self, _w: &BlockWorld, _pos: [i32; 3], id: u32, _face: Facing) -> u8 {
        if state::short_name(id) == "detector_rail" && is_active(id) {
            MAX_POWER
        } else {
            0
        }
    }

    fn strong_power(&self, w: &BlockWorld, pos: [i32; 3], id: u32, face: Facing) -> u8 {
        if face == Facing::Down {
            self.weak_power(w, pos, id, face)
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run, use_item};
    use crate::world::block_registry::BLOCKS;

    fn place_rail(cache: &mut crate::world::chunk_cache::ChunkCache, item: &str, pos: [i32; 3]) {
        use_item(
            cache,
            item,
            Facing::Down.side(pos),
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
    }

    #[test]
    fn rails_curve_and_slope_like_allay() {
        let mut cache = flat_cache("rails");
        let y = ground(&mut cache);
        place_rail(&mut cache, "minecraft:rail", [0, y, 0]);
        place_rail(&mut cache, "minecraft:rail", [1, y, 0]);
        // Deux rails d'est en ouest.
        assert_eq!(shape(block(&cache, [0, y, 0])), Shape::EastWest);
        assert_eq!(shape(block(&cache, [1, y, 0])), Shape::EastWest);
        // Un troisième au sud du premier : le premier tourne vers lui.
        place_rail(&mut cache, "minecraft:rail", [0, y, 1]);
        assert_eq!(shape(block(&cache, [0, y, 0])), Shape::SouthEast);
        assert_eq!(shape(block(&cache, [0, y, 1])), Shape::NorthSouth);
        // Une marche à l'est : le rail du bout monte vers elle.
        cache.set_block(3, y, 0, BLOCKS.stone);
        place_rail(&mut cache, "minecraft:rail", [3, y + 1, 0]);
        place_rail(&mut cache, "minecraft:rail", [2, y, 0]);
        assert_eq!(shape(block(&cache, [2, y, 0])), Shape::AscendingEast);
    }

    #[test]
    fn powered_rails_carry_power_eight_rails_down_the_line() {
        let mut cache = flat_cache("golden_rails");
        let y = ground(&mut cache);
        let rail = state::with_int(BLOCKS.get("minecraft:golden_rail"), DIRECTION, 1).unwrap();
        for x in 0..11 {
            cache.set_block(x, y, 0, rail);
        }
        run(&mut cache, 1);
        cache.set_block(-1, y, 0, BLOCKS.get("minecraft:redstone_block"));
        run(&mut cache, 1);
        for x in 0..=8 {
            assert!(is_active(block(&cache, [x, y, 0])), "rail {x}");
        }
        assert!(!is_active(block(&cache, [9, y, 0])));
    }
}

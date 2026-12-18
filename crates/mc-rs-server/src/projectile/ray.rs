//! Lancer de rayon des projectiles : `VoxelRayTrace::betweenPoints`, `AxisAlignedBB::calculateIntercept`
//! et `Block::calculateIntercept` de PMMP (`pocketmine/math`), avec les boîtes de collision de BDS
//! (`data/block_collision.json`, `scripts/dev/build_block_collision.py`).

use std::sync::LazyLock;

use serde::Deserialize;

use crate::world::block_registry_data::PALETTE_STATE_COUNT;

pub type Vec3 = [f64; 3];

/// Boîte alignée sur les axes (`AxisAlignedBB`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

/// Face touchée (`Facing`) : 0 bas, 1 haut, 2 nord, 3 sud, 4 ouest, 5 est.
pub mod facing {
    pub const DOWN: u8 = 0;
    pub const UP: u8 = 1;
    pub const NORTH: u8 = 2;
    pub const SOUTH: u8 = 3;
    pub const WEST: u8 = 4;
    pub const EAST: u8 = 5;
}

/// `RayTraceResult` : face et point d'impact.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RayHit {
    pub face: u8,
    pub point: Vec3,
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn distance_squared(a: Vec3, b: Vec3) -> f64 {
    let d = sub(a, b);
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

/// `Vector3::getIntermediateWith{X,Y,Z}Value` : point du segment où l'axe vaut `value`.
fn intermediate(start: Vec3, end: Vec3, axis: usize, value: f64) -> Option<Vec3> {
    let diff = end[axis] - start[axis];
    if diff * diff < 0.000_000_1 {
        return None;
    }
    let f = (value - start[axis]) / diff;
    if !(0.0..=1.0).contains(&f) {
        return None;
    }
    let mut out = [0.0; 3];
    for i in 0..3 {
        out[i] = if i == axis {
            value
        } else {
            start[i] + (end[i] - start[i]) * f
        };
    }
    Some(out)
}

impl Aabb {
    pub const fn new(min: Vec3, max: Vec3) -> Self {
        Self { min, max }
    }

    /// Boîte d'une entité de largeur `width` et hauteur `height` posée en `feet`.
    pub fn of_entity(feet: Vec3, width: f64, height: f64) -> Self {
        let h = width / 2.0;
        Self {
            min: [feet[0] - h, feet[1], feet[2] - h],
            max: [feet[0] + h, feet[1] + height, feet[2] + h],
        }
    }

    pub fn offset(&self, d: Vec3) -> Self {
        Self {
            min: [self.min[0] + d[0], self.min[1] + d[1], self.min[2] + d[2]],
            max: [self.max[0] + d[0], self.max[1] + d[1], self.max[2] + d[2]],
        }
    }

    /// `expandedCopy`.
    pub fn expanded(&self, x: f64, y: f64, z: f64) -> Self {
        Self {
            min: [self.min[0] - x, self.min[1] - y, self.min[2] - z],
            max: [self.max[0] + x, self.max[1] + y, self.max[2] + z],
        }
    }

    /// `addCoord` : boîte étirée dans le sens du déplacement.
    pub fn add_coord(&self, d: Vec3) -> Self {
        let mut out = *self;
        for (i, &c) in d.iter().enumerate() {
            if c < 0.0 {
                out.min[i] += c;
            } else {
                out.max[i] += c;
            }
        }
        out
    }

    /// `intersectsWith` (bords exclus, epsilon de PMMP).
    pub fn intersects(&self, other: &Aabb) -> bool {
        const EPSILON: f64 = 0.000_01;
        (0..3).all(|i| other.max[i] - self.min[i] > EPSILON && self.max[i] - other.min[i] > EPSILON)
    }

    fn contains_on(&self, v: Vec3, a: usize, b: usize) -> bool {
        v[a] >= self.min[a] && v[a] <= self.max[a] && v[b] >= self.min[b] && v[b] <= self.max[b]
    }

    /// `AxisAlignedBB::calculateIntercept` : premier point du segment sur une face de la boîte.
    pub fn calculate_intercept(&self, start: Vec3, end: Vec3) -> Option<RayHit> {
        // Ordre de PMMP : ouest, est, bas, haut, nord, sud ; à distance égale, le premier gagne.
        let candidates = [
            (facing::WEST, 0, self.min[0], (1, 2)),
            (facing::EAST, 0, self.max[0], (1, 2)),
            (facing::DOWN, 1, self.min[1], (0, 2)),
            (facing::UP, 1, self.max[1], (0, 2)),
            (facing::NORTH, 2, self.min[2], (0, 1)),
            (facing::SOUTH, 2, self.max[2], (0, 1)),
        ];
        let mut best: Option<(f64, RayHit)> = None;
        for (face, axis, value, (a, b)) in candidates {
            let Some(point) = intermediate(start, end, axis, value) else {
                continue;
            };
            if !self.contains_on(point, a, b) {
                continue;
            }
            let d = distance_squared(start, point);
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, RayHit { face, point }));
            }
        }
        best.map(|(_, hit)| hit)
    }
}

/// `VoxelRayTrace::rayTraceDistanceToBoundary`.
fn distance_to_boundary(s: f64, ds: f64) -> f64 {
    if ds == 0.0 {
        return f64::INFINITY;
    }
    let (s, ds) = if ds < 0.0 {
        if (-s).floor() == -s {
            return 0.0;
        }
        (-s, -ds)
    } else {
        (s, ds)
    };
    (1.0 - (s - s.floor())) / ds
}

/// `VoxelRayTrace::betweenPoints` : les blocs traversés par le segment, dans l'ordre.
pub fn voxels_between(start: Vec3, end: Vec3) -> Vec<[i32; 3]> {
    let d = sub(end, start);
    let radius = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if radius <= 0.0 {
        return Vec::new();
    }
    let dir = [d[0] / radius, d[1] / radius, d[2] / radius];
    let step = dir.map(|c| {
        if c > 0.0 {
            1
        } else if c < 0.0 {
            -1
        } else {
            0
        }
    });
    let mut t_max = [
        distance_to_boundary(start[0], dir[0]),
        distance_to_boundary(start[1], dir[1]),
        distance_to_boundary(start[2], dir[2]),
    ];
    let t_delta = [0, 1, 2].map(|i| {
        if dir[i] == 0.0 {
            0.0
        } else {
            step[i] as f64 / dir[i]
        }
    });
    let mut current = start.map(|c| c.floor() as i32);
    let mut out = Vec::new();
    loop {
        out.push(current);
        let axis = if t_max[0] < t_max[1] && t_max[0] < t_max[2] {
            0
        } else if t_max[1] < t_max[2] {
            1
        } else {
            2
        };
        if t_max[axis] > radius {
            break;
        }
        current[axis] += step[axis];
        t_max[axis] += t_delta[axis];
    }
    out
}

const COLLISION_JSON: &str = include_str!("../../data/block_collision.json");

#[derive(Deserialize)]
struct RawCollision {
    state_count: u32,
    shapes: Vec<Vec<[f64; 6]>>,
    state_shapes: Vec<[u32; 3]>,
}

struct Collision {
    shapes: Vec<Vec<Aabb>>,
    by_state: Vec<u16>,
}

static COLLISION: LazyLock<Collision> = LazyLock::new(|| {
    let raw: RawCollision =
        serde_json::from_str(COLLISION_JSON).expect("block_collision.json valide");
    assert_eq!(
        raw.state_count, PALETTE_STATE_COUNT,
        "block_collision.json ne correspond pas à la palette : relancer scripts/dev/build_block_collision.py"
    );
    let shapes = raw
        .shapes
        .into_iter()
        .map(|boxes| {
            boxes
                .into_iter()
                .map(|b| Aabb::new([b[0], b[1], b[2]], [b[3], b[4], b[5]]))
                .collect()
        })
        .collect();
    let mut by_state = vec![0u16; PALETTE_STATE_COUNT as usize];
    for [first, last, shape] in raw.state_shapes {
        by_state[first as usize..=last as usize].fill(shape as u16);
    }
    Collision { shapes, by_state }
});

/// Boîtes de collision de l'état `runtime_id`, en coordonnées du bloc.
pub fn collision_boxes(runtime_id: u32) -> &'static [Aabb] {
    let c = &*COLLISION;
    let shape = c.by_state.get(runtime_id as usize).copied().unwrap_or(0);
    &c.shapes[shape as usize]
}

/// Ligne de vue dégagée entre deux points : un échantillon tous les demi-blocs, aucun bloc à boîte de collision sur
/// le segment (une toile ou une fleur laissent voir), chunk absent opaque. `skip` : bloc de départ ignoré (le
/// générateur d'épreuve regarde depuis son centre).
pub fn line_of_sight(
    cache: &mut crate::world::chunk_cache::ChunkCache,
    from: [f32; 3],
    to: [f32; 3],
    skip: Option<[i32; 3]>,
) -> bool {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if dist < 0.001 {
        return true;
    }
    let steps = (dist / 0.5).ceil() as i32;
    for i in 1..steps {
        let t = i as f32 / steps as f32;
        let block = [
            (from[0] + d[0] * t).floor() as i32,
            (from[1] + d[1] * t).floor() as i32,
            (from[2] + d[2] * t).floor() as i32,
        ];
        if Some(block) == skip {
            continue;
        }
        if !cache.readable(block[0], block[2])
            || !collision_boxes(cache.get_block(block[0], block[1], block[2])).is_empty()
        {
            return false;
        }
    }
    true
}

/// `Block::calculateIntercept` : le point le plus proche du départ parmi les boîtes du bloc.
pub fn block_intercept(runtime_id: u32, block: [i32; 3], start: Vec3, end: Vec3) -> Option<RayHit> {
    let origin = block.map(f64::from);
    collision_boxes(runtime_id)
        .iter()
        .filter_map(|b| b.offset(origin).calculate_intercept(start, end))
        .min_by(|a, b| {
            distance_squared(a.point, start)
                .partial_cmp(&distance_squared(b.point, start))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn voxels_follow_the_segment() {
        let v = voxels_between([0.5, 0.5, 0.5], [2.5, 0.5, 0.5]);
        assert_eq!(v, vec![[0, 0, 0], [1, 0, 0], [2, 0, 0]]);
        let v = voxels_between([0.5, 0.5, 0.5], [0.5, -1.5, 0.5]);
        assert_eq!(v, vec![[0, 0, 0], [0, -1, 0], [0, -2, 0]]);
    }

    #[test]
    fn intercept_finds_the_entry_face() {
        let b = Aabb::new([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        let hit = b
            .calculate_intercept([-1.0, 0.5, 0.5], [2.0, 0.5, 0.5])
            .unwrap();
        assert_eq!(hit.face, facing::WEST);
        assert!((hit.point[0]).abs() < 1e-9);
        let hit = b
            .calculate_intercept([0.5, 3.0, 0.5], [0.5, 0.2, 0.5])
            .unwrap();
        assert_eq!(hit.face, facing::UP);
        assert!(b
            .calculate_intercept([2.0, 0.5, 0.5], [3.0, 0.5, 0.5])
            .is_none());
    }

    #[test]
    fn stone_is_a_full_cube_and_air_is_empty() {
        let stone = BLOCKS.get("minecraft:stone");
        assert_eq!(collision_boxes(stone), &[Aabb::new([0.0; 3], [1.0; 3])]);
        assert!(collision_boxes(BLOCKS.get("minecraft:air")).is_empty());
        let hit = block_intercept(stone, [4, 10, 4], [4.5, 12.0, 4.5], [4.5, 10.5, 4.5]).unwrap();
        assert_eq!(hit.face, facing::UP);
        assert!((hit.point[1] - 11.0).abs() < 1e-9);
    }
}

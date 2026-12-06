//! Recherche de chemin au sol — port de `FlatAStarRouteFinder` +
//! `GroundPosEvaluator`/`WalkingPosEvaluator` d'Allay.
//!
//! A\* 2D sur le plan XZ pour mobs terrestres : 8 voisins (cardinaux +
//! diagonales avec anti-corner-cutting), franchissement d'**une marche** vers le
//! haut et **chute** jusqu'à `max_fall` blocs, heuristique **octile** (admissible
//! et consistante pour un déplacement 8-directionnel). Si la cible exacte est
//! inatteignable, renvoie un chemin partiel vers le nœud le plus proche.
//!
//! L'appelant fournit un prédicat `solid(x, y, z)` (bloc qui porte un mob) — ce qui rend le finder
//! testable sans `ChunkCache` réel ; `super::route::solid_block` le construit depuis le `ChunkCache`.
//! Un mob tient debout en `y` sur un sol solide, pieds et tête libres. Un grimpeur
//! (`navigation.climb`) peut aussi passer au sommet d'une colonne voisine pleine.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

use crate::projectile::ray::collision_boxes;
use crate::world::chunk_cache::ChunkCache;

/// `sqrt(2) - 1`, coût diagonal supplémentaire de l'heuristique octile.
const SQRT2_MINUS_1: f64 = std::f64::consts::SQRT_2 - 1.0;

/// Voisins plats (dx, dz) : 4 cardinaux puis 4 diagonaux.
const FLAT_NEIGHBORS: [(i32, i32); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (1, -1),
    (-1, 1),
    (-1, -1),
];

/// Paramètres par défaut (port `FlatAStarRouteFinder` : 100 nœuds, chute 3).
pub const DEFAULT_MAX_EXPANDED: usize = 100;
pub const DEFAULT_MAX_FALL: i32 = 3;
/// Montée d'un nœud au suivant : une marche, ou le haut d'un mur pour un grimpeur (`navigation.climb`).
pub const DEFAULT_MAX_RISE: i32 = 1;
// shortcut: hauteur de mur gravie bornée à 16 blocs par nœud (BDS : mur de 6 blocs gravi), à relever avec un mur plus haut.
pub const CLIMB_MAX_RISE: i32 = 16;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Pos {
    x: i32,
    y: i32,
    z: i32,
}

/// Entrée de file de priorité (min-heap sur `f = g + h`).
struct Frontier {
    f: f64,
    pos: Pos,
}
impl PartialEq for Frontier {
    fn eq(&self, other: &Self) -> bool {
        self.f == other.f
    }
}
impl Eq for Frontier {}
impl Ord for Frontier {
    fn cmp(&self, other: &Self) -> Ordering {
        // Min-heap : on inverse pour que le plus petit `f` sorte en premier.
        other.f.total_cmp(&self.f)
    }
}
impl PartialOrd for Frontier {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Heuristique octile (horizontale uniquement).
fn heuristic(a: Pos, goal: Pos) -> f64 {
    let dx = (a.x - goal.x).abs() as f64;
    let dz = (a.z - goal.z).abs() as f64;
    dx.max(dz) + SQRT2_MINUS_1 * dx.min(dz)
}

/// Distance réelle entre deux nœuds adjacents (inclut la composante verticale).
fn step_cost(a: Pos, b: Pos) -> f64 {
    let dx = (a.x - b.x) as f64;
    let dy = (a.y - b.y) as f64;
    let dz = (a.z - b.z) as f64;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Un mob tient-il debout en `(x, y, z)` : sol solide, pieds et tête libres.
fn standable<F: FnMut(i32, i32, i32) -> bool>(x: i32, y: i32, z: i32, solid: &mut F) -> bool {
    solid(x, y - 1, z) && !solid(x, y, z) && !solid(x, y + 1, z)
}

/// Y praticable le plus proche en `(x, z)` autour de `cy` : descend de +1 à `-max_fall`. Pour un
/// grimpeur (`max_rise` > 1), sinon, le sommet de la colonne voisine quand elle est pleine depuis le
/// niveau des pieds jusqu'à `+max_rise` (mur gravi). Renvoie `Some(ny)` au premier niveau praticable.
fn walkable_y<F: FnMut(i32, i32, i32) -> bool>(
    x: i32,
    cy: i32,
    z: i32,
    max_fall: i32,
    max_rise: i32,
    solid: &mut F,
) -> Option<i32> {
    let mut dy = 1;
    while dy >= -max_fall {
        if standable(x, cy + dy, z, solid) {
            return Some(cy + dy);
        }
        dy -= 1;
    }
    if max_rise <= 1 {
        return None;
    }
    let mut top = cy;
    while top <= cy + max_rise && solid(x, top, z) {
        top += 1;
    }
    (top > cy + 1 && top <= cy + max_rise && standable(x, top, z, solid)).then_some(top)
}

/// A\* sol. `start`/`target` en coordonnées monde ; renvoie la liste des
/// waypoints (centres de blocs, `y` = niveau des pieds) **hors** nœud de départ.
/// Vide si déjà arrivé ou aucun progrès possible.
#[cfg(test)]
pub fn find_ground_path<F: FnMut(i32, i32, i32) -> bool>(
    start: [f32; 3],
    target: [f64; 3],
    max_expanded: usize,
    max_fall: i32,
    max_rise: i32,
    solid: F,
) -> Vec<[f64; 3]> {
    find_ground_route(start, target, max_expanded, max_fall, max_rise, solid).0
}

/// Comme [`find_ground_path`], avec en plus `true` si le chemin mène à la cible (`false` pour un chemin
/// partiel ou vide). Chaque bloc et chaque colonne praticable ne sont lus qu'une fois par recherche : les
/// voisins de deux nœuds se recouvrent, et les cardinaux testés pour une diagonale sont les voisins eux-mêmes.
pub fn find_ground_route<F: FnMut(i32, i32, i32) -> bool>(
    start: [f32; 3],
    target: [f64; 3],
    max_expanded: usize,
    max_fall: i32,
    max_rise: i32,
    mut solid_block: F,
) -> (Vec<[f64; 3]>, bool) {
    let mut solid_seen: HashMap<(i32, i32, i32), bool> = HashMap::new();
    let mut solid = |x, y, z| {
        *solid_seen
            .entry((x, y, z))
            .or_insert_with(|| solid_block(x, y, z))
    };
    let mut walkable_seen: HashMap<(i32, i32, i32), Option<i32>> = HashMap::new();
    let mut walkable = |x, cy, z| {
        *walkable_seen
            .entry((x, cy, z))
            .or_insert_with(|| walkable_y(x, cy, z, max_fall, max_rise, &mut solid))
    };
    let start_pos = Pos {
        x: start[0].floor() as i32,
        y: start[1].floor() as i32,
        z: start[2].floor() as i32,
    };
    let goal = Pos {
        x: target[0].floor() as i32,
        y: target[1].floor() as i32,
        z: target[2].floor() as i32,
    };

    let mut open = BinaryHeap::new();
    let mut g_score: HashMap<Pos, f64> = HashMap::new();
    let mut came_from: HashMap<Pos, Pos> = HashMap::new();
    let mut closed: HashSet<Pos> = HashSet::new();

    g_score.insert(start_pos, 0.0);
    open.push(Frontier {
        f: heuristic(start_pos, goal),
        pos: start_pos,
    });

    // Meilleur nœud atteint (h minimale) pour un chemin partiel.
    let mut best = start_pos;
    let mut best_h = heuristic(start_pos, goal);

    let mut expanded = 0;
    while let Some(Frontier { pos: current, .. }) = open.pop() {
        if closed.contains(&current) {
            continue;
        }
        if is_close_enough(current, goal, DEFAULT_MAX_FALL) {
            return (reconstruct(&came_from, current, start_pos), true);
        }
        closed.insert(current);
        expanded += 1;
        if expanded >= max_expanded {
            break;
        }

        let h = heuristic(current, goal);
        if h < best_h {
            best_h = h;
            best = current;
        }

        let cur_g = *g_score.get(&current).unwrap_or(&f64::MAX);
        for (dx, dz) in FLAT_NEIGHBORS {
            let nx = current.x + dx;
            let nz = current.z + dz;

            // Anti-corner-cutting : pour une diagonale, au moins un cardinal
            // adjacent doit être walkable.
            if dx != 0 && dz != 0 {
                let card_x = walkable(current.x + dx, current.y, current.z).is_some();
                let card_z = walkable(current.x, current.y, current.z + dz).is_some();
                if !card_x && !card_z {
                    continue;
                }
            }

            let Some(ny) = walkable(nx, current.y, nz) else {
                continue;
            };
            let neighbor = Pos {
                x: nx,
                y: ny,
                z: nz,
            };
            if closed.contains(&neighbor) {
                continue;
            }

            let tentative = cur_g + step_cost(current, neighbor);
            if tentative < *g_score.get(&neighbor).unwrap_or(&f64::MAX) {
                came_from.insert(neighbor, current);
                g_score.insert(neighbor, tentative);
                open.push(Frontier {
                    f: tentative + heuristic(neighbor, goal),
                    pos: neighbor,
                });
            }
        }
    }

    // Cible inatteignable : chemin partiel vers le nœud le plus proche.
    if best != start_pos {
        return (reconstruct(&came_from, best, start_pos), false);
    }
    (Vec::new(), false)
}

fn is_close_enough(a: Pos, goal: Pos, max_fall: i32) -> bool {
    let dx = (a.x - goal.x) as f64;
    let dz = (a.z - goal.z) as f64;
    dx * dx + dz * dz < 1.0 && (a.y - goal.y).abs() <= max_fall
}

/// Reconstruit le chemin du départ vers `end`, **sans** le nœud de départ.
fn reconstruct(came_from: &HashMap<Pos, Pos>, end: Pos, start: Pos) -> Vec<[f64; 3]> {
    let mut chain = vec![end];
    let mut cur = end;
    while let Some(&prev) = came_from.get(&cur) {
        chain.push(prev);
        cur = prev;
        if cur == start {
            break;
        }
    }
    chain.reverse();
    // Drop le nœud de départ (le mob y est déjà).
    chain
        .into_iter()
        .filter(|p| *p != start)
        .map(|p| [p.x as f64 + 0.5, p.y as f64, p.z as f64 + 0.5])
        .collect()
}

/// Bloc qui porte un mob (sol, mur), pour [`find_ground_path`] : un bloc qui a une boîte de collision. Une
/// toile, une fleur ou de l'eau se traversent. Un chunk pas encore chargé ne porte rien, ce qui le rend
/// infranchissable : le lire le générait sur place, dans la boucle principale (40-PERFORMANCE.md).
pub fn solid_block(cache: &mut ChunkCache, x: i32, y: i32, z: i32) -> bool {
    cache.is_loaded(x, z) && !collision_boxes(cache.get_block(x, y, z)).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Monde de test : ensemble de blocs solides.
    fn make_walkable(solids: HashSet<(i32, i32, i32)>) -> impl Fn(i32, i32, i32) -> bool {
        move |x, y, z| solids.contains(&(x, y, z))
    }

    /// Plan plein à `y = ground_y` sur `[-r, r]²`.
    fn flat(ground_y: i32, r: i32) -> HashSet<(i32, i32, i32)> {
        let mut s = HashSet::new();
        for x in -r..=r {
            for z in -r..=r {
                s.insert((x, ground_y, z));
            }
        }
        s
    }

    #[test]
    fn straight_line_on_flat_ground() {
        let walkable = make_walkable(flat(63, 10));
        let path = find_ground_path([0.5, 64.0, 0.5], [4.0, 64.0, 0.0], 200, 3, 1, walkable);
        assert!(!path.is_empty(), "un chemin doit exister sur terrain plat");
        // Dernier waypoint proche de la cible en X.
        let last = *path.last().unwrap();
        assert!(
            (last[0] - 4.5).abs() < 1.5,
            "fin proche de la cible, got {last:?}"
        );
    }

    #[test]
    fn steps_up_one_block() {
        // Sol à y=63 partout, sauf une marche à y=64 en x=2 (sol y=64 → debout y=65).
        let mut solids = flat(63, 6);
        solids.insert((2, 64, 0)); // bloc surélevé : crée une marche
        let walkable = make_walkable(solids);
        let path = find_ground_path([0.5, 64.0, 0.5], [4.0, 64.0, 0.0], 300, 3, 1, walkable);
        assert!(!path.is_empty(), "doit franchir la marche d'1 bloc");
    }

    #[test]
    fn routes_around_a_wall() {
        // Mur solide (3 de haut) sur la colonne x=1 pour z in -1..=1, forçant un détour.
        let mut solids = flat(63, 6);
        for z in -1..=1 {
            for y in 64..=66 {
                solids.insert((1, y, z));
            }
        }
        let walkable = make_walkable(solids);
        let path = find_ground_path([0.5, 64.0, 0.5], [3.0, 64.0, 0.0], 500, 3, 1, walkable);
        assert!(!path.is_empty(), "un détour autour du mur doit exister");
        // Aucun waypoint ne traverse la colonne du mur en x=1, z in -1..=1.
        for wp in &path {
            let (wx, wz) = (wp[0].floor() as i32, wp[2].floor() as i32);
            assert!(
                !(wx == 1 && (-1..=1).contains(&wz)),
                "waypoint {wp:?} traverse le mur"
            );
        }
    }

    #[test]
    fn climber_crosses_a_wall_by_its_top() {
        // Mur de 6 blocs de haut sur toute la largeur en x = 2, sol plein de part et d'autre.
        let mut solids = flat(63, 10);
        for z in -10..=10 {
            for y in 64..70 {
                solids.insert((2, y, z));
            }
        }
        let walker = find_ground_path(
            [0.5, 64.0, 0.5],
            [4.0, 64.0, 0.0],
            300,
            3,
            DEFAULT_MAX_RISE,
            make_walkable(solids.clone()),
        );
        assert!(
            walker.iter().all(|wp| wp[0] < 2.0),
            "un marcheur ne passe pas le mur : {walker:?}"
        );
        let climber = find_ground_path(
            [0.5, 64.0, 0.5],
            [4.0, 64.0, 0.0],
            300,
            CLIMB_MAX_RISE,
            CLIMB_MAX_RISE,
            make_walkable(solids),
        );
        assert!(
            climber.iter().any(|wp| wp[0] as i32 == 2 && wp[1] == 70.0),
            "le grimpeur passe par le sommet du mur : {climber:?}"
        );
        assert!(climber
            .last()
            .is_some_and(|wp| wp[0] >= 3.0 && wp[1] == 64.0));
    }

    #[test]
    fn no_path_when_fully_boxed_in() {
        // Mob enfermé : un seul bloc de sol, entouré de murs hauts.
        let mut solids: HashSet<(i32, i32, i32)> = HashSet::new();
        solids.insert((0, 63, 0)); // sol unique
        for (dx, dz) in FLAT_NEIGHBORS {
            for y in 63..=66 {
                solids.insert((dx, y, dz));
            }
        }
        let walkable = make_walkable(solids);
        let path = find_ground_path([0.5, 64.0, 0.5], [5.0, 64.0, 5.0], 200, 3, 1, walkable);
        assert!(path.is_empty(), "aucun mouvement possible → chemin vide");
    }

    /// Cible derrière un mur sans fin : la recherche va jusqu'à la limite de nœuds, rend un chemin partiel
    /// et ne lit chaque bloc qu'une fois.
    #[test]
    fn unreachable_target_reads_each_block_once() {
        let mut solids = flat(63, 30);
        for z in -30..=30 {
            for y in 64..=70 {
                solids.insert((6, y, z));
            }
        }
        let mut reads = 0;
        let mut seen = HashSet::new();
        let (path, complete) = find_ground_route(
            [0.5, 64.0, 0.5],
            [12.0, 64.0, 0.0],
            DEFAULT_MAX_EXPANDED,
            3,
            1,
            |x, y, z| {
                reads += 1;
                seen.insert((x, y, z));
                solids.contains(&(x, y, z))
            },
        );
        assert!(!complete);
        assert!(path.last().is_some_and(|wp| wp[0] < 6.0));
        assert_eq!(reads, seen.len());
    }
}

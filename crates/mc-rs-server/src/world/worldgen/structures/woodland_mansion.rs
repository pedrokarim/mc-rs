//! Manoirs des bois (`WoodlandMansionFeature` et pièces du manoir de BDS 1.26.52.3, Linux).
//!
//! Création (`createStructureStart`, 0x50bc760), avec le générateur du test de placement (`isFeatureChunk`
//! 0x50bc500 : MT19937 semé par la région, après les quatre tirages du chunk candidat) :
//! - rotation `nextInt(4)` ;
//! - hauteur : le plus bas des quatre points `(7, 7)`, `(7, a)`, `(b, 7)` et `(b, a)` du chunk de départ, où `a`
//!   et `b` valent 12 ou 2 selon la rotation (tables 0x1641748 et 0x1641754), chaque point donnant la hauteur
//!   juste au-dessus du plus haut bloc solide du terrain, au moins le niveau de la mer moins un (62) ; le manoir
//!   est posé un bloc plus haut, au centre du chunk ;
//! - plan (`MansionGrid`) : grille de 11 × 11 cases, couloirs tracés au hasard (`recursiveCorridor`
//!   0x50cde80, directions tirées dans l'ordre nord, sud, ouest, est), bords nettoyés (0x50ce3a0), puis pièces
//!   de chaque étage (0x50ce780 : cases mélangées par `j = nextInt(k)` pour `k` de `n - 1` à 1, et non par le
//!   mélange de Java) ;
//! - pièces (`createMansion`, 0x50bffb0) : entrée, murs extérieurs des trois étages, toits, couloirs avec
//!   leurs tapis, murs intérieurs et portes, salles tirées dans la collection de leur étage.
//!
//! Pose : chaque chunk touché rejoue les pièces qui le touchent avec son propre générateur (coffres :
//! graine de butin `nextInt()` ; groupe d'allays : `nextInt(3)`), puis comble de pierre le dessous du manoir
//! (`postProcess` du départ, 0x50bf5b0 : colonnes sous le plancher le plus bas, jusqu'au premier bloc solide qui
//! n'est pas un liquide, et pas plus bas que y = 2) et pose les deux volées de marches de l'entrée (0x50bfd00).
//!
//! Les gabarits du manoir (`data/structures/mansion/`, pack vanilla de BDS) n'ont pas de `DataVersion` : BDS y
//! lit `stone_stairs` comme l'escalier de pierre taillée et pose une dalle de chêne pour toute `wooden_slab`
//! (`scripts/dev/build_structure_blocks.py`, `undated_state`).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use super::canvas::{undecorated, Canvas, BDS_SEA_LEVEL};
use super::jigsaw::BoundingBox;
use super::place::{fill_loot, place_template_mirrored, Mirror, Placement};
use super::placement::GridStructure;
use super::template::{self, Rotation, Template};
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::block_registry::BLOCKS;
use crate::world::block_state_lookup;
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};
use crate::world::worldgen::noise_chunk::surfaces_of;

/// Chunks au plus entre le chunk de départ et un bloc du manoir (11 cases de 8 blocs autour du centre du
/// chunk, toit compris).
pub(super) const REACH: i32 = 6;

// Valeurs des cases de la grille (`MansionGrid`).
const CORRIDOR: i32 = 1;
const ROOM: i32 = 2;
const START: i32 = 3;
const BLOCKED: i32 = 5;
const ROOM_1X1: i32 = 0x1_0000;
const ROOM_1X2: i32 = 0x2_0000;
const ROOM_2X2: i32 = 0x4_0000;
const ROOM_ORIGIN: i32 = 0x10_0000;
const ROOM_DOOR: i32 = 0x20_0000;
const ROOM_STAIRS: i32 = 0x40_0000;
const ROOM_CORRIDOR: i32 = 0x80_0000;
const ROOM_TYPE: i32 = 0xF_0000;
const ROOM_ID: i32 = 0xFFFF;

/// Case d'entrée de la grille.
const ENTRANCE: (i32, i32) = (7, 4);
/// Case qui sert d'origine aux positions des pièces (`entranceX + 1`, `entranceY + 1`).
const START_CELL: (i32, i32) = (ENTRANCE.0 + 1, ENTRANCE.1 + 1);

/// Direction dans le plan de la grille (x vers l'est, y vers le sud), ou vers le haut pour une salle secrète.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dir {
    North,
    East,
    South,
    West,
    Up,
}

/// Directions tirées par `nextInt(4)` (table 0x1e3fc1c : nord, sud, ouest, est).
const RANDOM_DIRS: [Dir; 4] = [Dir::North, Dir::South, Dir::West, Dir::East];
/// Directions horizontales dans l'ordre où BDS les parcourt.
const HORIZONTAL: [Dir; 4] = [Dir::North, Dir::East, Dir::South, Dir::West];

impl Dir {
    fn step(self) -> (i32, i32) {
        match self {
            Dir::North => (0, -1),
            Dir::East => (1, 0),
            Dir::South => (0, 1),
            Dir::West => (-1, 0),
            Dir::Up => (0, 0),
        }
    }

    fn clockwise(self) -> Dir {
        match self {
            Dir::North => Dir::East,
            Dir::East => Dir::South,
            Dir::South => Dir::West,
            Dir::West => Dir::North,
            Dir::Up => Dir::Up,
        }
    }

    fn counter_clockwise(self) -> Dir {
        match self {
            Dir::North => Dir::West,
            Dir::West => Dir::South,
            Dir::South => Dir::East,
            Dir::East => Dir::North,
            Dir::Up => Dir::Up,
        }
    }

    fn opposite(self) -> Dir {
        self.clockwise().clockwise()
    }

    /// Direction tournée de `rot` (sens horaire vu du dessus).
    fn rotated(self, rot: Rotation) -> Dir {
        (0..rot.quarters()).fold(self, |d, _| d.clockwise())
    }
}

/// Grille de cases (`SimpleGrid`) : cases à 0 au départ, valeur fixe hors de la grille.
#[derive(Clone)]
struct Grid {
    width: i32,
    height: i32,
    cells: Vec<i32>,
    outside: i32,
}

impl Grid {
    fn new(width: i32, height: i32, outside: i32) -> Self {
        Self {
            width,
            height,
            cells: vec![0; (width * height) as usize],
            outside,
        }
    }

    fn inside(&self, x: i32, y: i32) -> bool {
        (0..self.width).contains(&x) && (0..self.height).contains(&y)
    }

    fn get(&self, x: i32, y: i32) -> i32 {
        if self.inside(x, y) {
            self.cells[(x * self.height + y) as usize]
        } else {
            self.outside
        }
    }

    fn set(&mut self, x: i32, y: i32, v: i32) {
        if self.inside(x, y) {
            self.cells[(x * self.height + y) as usize] = v;
        }
    }

    fn set_rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, v: i32) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.set(x, y, v);
            }
        }
    }

    fn set_if(&mut self, x: i32, y: i32, old: i32, new: i32) {
        if self.get(x, y) == old {
            self.set(x, y, new);
        }
    }

    fn edges_to(&self, x: i32, y: i32, v: i32) -> bool {
        self.get(x - 1, y) == v
            || self.get(x + 1, y) == v
            || self.get(x, y + 1) == v
            || self.get(x, y - 1) == v
    }
}

/// Case habitée : couloir, pièce, départ ou essai (valeurs 1 à 4).
fn is_house(g: &Grid, x: i32, y: i32) -> bool {
    (1..=4).contains(&g.get(x, y))
}

/// `Random::nextBoolean` de BDS (bit 27 d'un tirage).
fn next_boolean(rng: &mut BedrockRandom) -> bool {
    super::piece::next_boolean(rng)
}

/// Plan du manoir : grille des deux premiers étages, grille du troisième, pièces de chaque étage.
struct MansionGrid {
    base: Grid,
    third: Grid,
    floors: [Grid; 3],
}

impl MansionGrid {
    fn new(rng: &mut BedrockRandom) -> Self {
        let (ex, ey) = ENTRANCE;
        let mut base = Grid::new(11, 11, BLOCKED);
        base.set_rect(ex, ey, ex + 1, ey + 1, START);
        base.set_rect(ex - 1, ey, ex - 1, ey + 1, ROOM);
        base.set_rect(ex + 2, ey - 2, ex + 3, ey + 3, BLOCKED);
        base.set_rect(ex + 1, ey - 2, ex + 1, ey - 1, CORRIDOR);
        base.set_rect(ex + 1, ey + 2, ex + 1, ey + 3, CORRIDOR);
        base.set(ex - 1, ey - 1, CORRIDOR);
        base.set(ex - 1, ey + 2, CORRIDOR);
        base.set_rect(0, 0, 11, 1, BLOCKED);
        base.set_rect(0, 9, 11, 11, BLOCKED);
        corridor(rng, &mut base, ex, ey - 2, Dir::West, 6);
        corridor(rng, &mut base, ex, ey + 3, Dir::West, 6);
        corridor(rng, &mut base, ex - 2, ey - 1, Dir::West, 3);
        corridor(rng, &mut base, ex - 2, ey + 2, Dir::West, 3);
        while clean_edges(&mut base) {}
        let mut floors = [
            Grid::new(11, 11, BLOCKED),
            Grid::new(11, 11, BLOCKED),
            Grid::new(11, 11, BLOCKED),
        ];
        identify_rooms(rng, &base, &mut floors[0]);
        identify_rooms(rng, &base, &mut floors[1]);
        floors[0].set_rect(ex + 1, ey, ex + 1, ey + 1, ROOM_CORRIDOR);
        floors[1].set_rect(ex + 1, ey, ex + 1, ey + 1, ROOM_CORRIDOR);
        let mut grid = Self {
            third: Grid::new(base.width, base.height, BLOCKED),
            base,
            floors,
        };
        grid.setup_third_floor(rng);
        let MansionGrid { third, floors, .. } = &mut grid;
        identify_rooms(rng, third, &mut floors[2]);
        grid
    }

    fn is_room_id(&self, x: i32, y: i32, floor: usize, id: i32) -> bool {
        self.floors[floor].get(x, y) & ROOM_ID == id
    }

    /// Direction de la seconde case d'une pièce de 1 × 2.
    fn room_1x2_direction(&self, x: i32, y: i32, floor: usize, id: i32) -> Option<Dir> {
        HORIZONTAL.into_iter().find(|d| {
            let (dx, dy) = d.step();
            self.is_room_id(x + dx, y + dy, floor, id)
        })
    }

    /// Troisième étage : au-dessus d'une pièce de 1 × 2 à porte du deuxième, tirée au hasard, qui reçoit
    /// l'escalier.
    fn setup_third_floor(&mut self, rng: &mut BedrockRandom) {
        let mut stairs = Vec::new();
        let second = &self.floors[1];
        for y in 0..self.third.height {
            for x in 0..self.third.width {
                let v = second.get(x, y);
                if v & ROOM_TYPE == ROOM_1X2 && v & ROOM_DOOR == ROOM_DOOR {
                    stairs.push((x, y));
                }
            }
        }
        let (w, h) = (self.third.width, self.third.height);
        if stairs.is_empty() {
            self.third.set_rect(0, 0, w, h, BLOCKED);
            return;
        }
        let (sx, sy) = stairs[rng.next_int(stairs.len() as i32) as usize];
        let v = self.floors[1].get(sx, sy);
        self.floors[1].set(sx, sy, v | ROOM_STAIRS);
        let Some(dir) = self.room_1x2_direction(sx, sy, 1, v & ROOM_ID) else {
            return;
        };
        let (tx, ty) = (sx + dir.step().0, sy + dir.step().1);
        for y in 0..h {
            for x in 0..w {
                if !is_house(&self.base, x, y) {
                    self.third.set(x, y, BLOCKED);
                } else if (x, y) == (sx, sy) {
                    self.third.set(x, y, START);
                } else if (x, y) == (tx, ty) {
                    self.third.set(x, y, START);
                    self.floors[2].set(x, y, ROOM_CORRIDOR);
                }
            }
        }
        let free: Vec<Dir> = HORIZONTAL
            .into_iter()
            .filter(|d| self.third.get(tx + d.step().0, ty + d.step().1) == 0)
            .collect();
        if free.is_empty() {
            self.third.set_rect(0, 0, w, h, BLOCKED);
            self.floors[1].set(sx, sy, v);
        } else {
            let d = free[rng.next_int(free.len() as i32) as usize];
            let (dx, dy) = d.step();
            corridor(rng, &mut self.third, tx + dx, ty + dy, d, 4);
            while clean_edges(&mut self.third) {}
        }
    }
}

/// Couloir tracé au hasard depuis `(x, y)` vers `dir` (`recursiveCorridor`, 0x50cde80).
fn corridor(rng: &mut BedrockRandom, g: &mut Grid, x: i32, y: i32, dir: Dir, length: i32) {
    if length <= 0 {
        return;
    }
    let (sx, sy) = dir.step();
    g.set(x, y, CORRIDOR);
    g.set_if(x + sx, y + sy, 0, CORRIDOR);
    for _ in 0..8 {
        let d = RANDOM_DIRS[rng.next_int(4).rem_euclid(4) as usize];
        if d == dir.opposite() || (d == Dir::East && next_boolean(rng)) {
            continue;
        }
        let (nx, ny) = (x + sx, y + sy);
        let (dx, dy) = d.step();
        if g.get(nx + dx, ny + dy) == 0 && g.get(nx + dx * 2, ny + dy * 2) == 0 {
            corridor(rng, g, nx + dx, ny + dy, d, length - 1);
            break;
        }
    }
    let (cw, ccw) = (dir.clockwise().step(), dir.counter_clockwise().step());
    g.set_if(x + cw.0, y + cw.1, 0, ROOM);
    g.set_if(x + ccw.0, y + ccw.1, 0, ROOM);
    g.set_if(x + sx + cw.0, y + sy + cw.1, 0, ROOM);
    g.set_if(x + sx + ccw.0, y + sy + ccw.1, 0, ROOM);
    g.set_if(x + sx * 2, y + sy * 2, 0, ROOM);
    g.set_if(x + cw.0 * 2, y + cw.1 * 2, 0, ROOM);
    g.set_if(x + ccw.0 * 2, y + ccw.1 * 2, 0, ROOM);
}

/// Bouche les cases vides entourées de maison (`cleanEdges`, 0x50ce3a0) ; rend vrai si une case a changé.
fn clean_edges(g: &mut Grid) -> bool {
    let mut changed = false;
    for y in 0..g.height {
        for x in 0..g.width {
            if g.get(x, y) != 0 {
                continue;
            }
            let sides = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .filter(|(dx, dy)| is_house(g, x + dx, y + dy))
                .count();
            if sides >= 3 {
                g.set(x, y, ROOM);
                changed = true;
            } else if sides == 2 {
                let corners = [(1, 1), (-1, 1), (1, -1), (-1, -1)]
                    .iter()
                    .filter(|(dx, dy)| is_house(g, x + dx, y + dy))
                    .count();
                if corners <= 1 {
                    g.set(x, y, ROOM);
                    changed = true;
                }
            }
        }
    }
    changed
}

/// Découpe les cases de pièce de `base` en pièces de 1 × 1, 1 × 2 et 2 × 2 dans `rooms` (`identifyRooms`,
/// 0x50ce780).
fn identify_rooms(rng: &mut BedrockRandom, base: &Grid, rooms: &mut Grid) {
    let mut cells = Vec::new();
    for y in 0..base.height {
        for x in 0..base.width {
            if base.get(x, y) == ROOM {
                cells.push((x, y));
            }
        }
    }
    // Mélange de BDS : pour k de n - 1 à 1, échange de k et de nextInt(k).
    for k in (1..cells.len()).rev() {
        let j = rng.next_int(k as i32) as usize;
        cells.swap(j, k);
    }
    let free = |rooms: &Grid, x: i32, y: i32| rooms.get(x, y) == 0 && base.get(x, y) == ROOM;
    let mut id = 10;
    for (x, y) in cells {
        if rooms.get(x, y) != 0 {
            continue;
        }
        let (mut x0, mut x1, mut y0, mut y1) = (x, x, y, y);
        let mut kind = ROOM_1X1;
        if free(rooms, x + 1, y) && free(rooms, x, y + 1) && free(rooms, x + 1, y + 1) {
            x1 = x + 1;
            y1 = y + 1;
            kind = ROOM_2X2;
        } else if free(rooms, x - 1, y) && free(rooms, x, y + 1) && free(rooms, x - 1, y + 1) {
            x0 = x - 1;
            y1 = y + 1;
            kind = ROOM_2X2;
        } else if free(rooms, x - 1, y) && free(rooms, x, y - 1) && free(rooms, x - 1, y - 1) {
            x0 = x - 1;
            y0 = y - 1;
            kind = ROOM_2X2;
        } else if free(rooms, x + 1, y) {
            x1 = x + 1;
            kind = ROOM_1X2;
        } else if free(rooms, x, y + 1) {
            y1 = y + 1;
            kind = ROOM_1X2;
        } else if free(rooms, x - 1, y) {
            x0 = x - 1;
            kind = ROOM_1X2;
        } else if free(rooms, x, y - 1) {
            y0 = y - 1;
            kind = ROOM_1X2;
        }
        let mut dx = if next_boolean(rng) { x0 } else { x1 };
        let mut dy = if next_boolean(rng) { y0 } else { y1 };
        let other = |v: i32, a: i32, b: i32| if v == a { b } else { a };
        let mut door = ROOM_DOOR;
        if !base.edges_to(dx, dy, CORRIDOR) {
            dx = other(dx, x0, x1);
            dy = other(dy, y0, y1);
            if !base.edges_to(dx, dy, CORRIDOR) {
                dy = other(dy, y0, y1);
                if !base.edges_to(dx, dy, CORRIDOR) {
                    dx = other(dx, x0, x1);
                    dy = other(dy, y0, y1);
                    if !base.edges_to(dx, dy, CORRIDOR) {
                        door = 0;
                        dx = x0;
                        dy = y0;
                    }
                }
            }
        }
        for yy in y0..=y1 {
            for xx in x0..=x1 {
                let v = if (xx, yy) == (dx, dy) {
                    ROOM_ORIGIN | door | kind | id
                } else {
                    kind | id
                };
                rooms.set(xx, yy, v);
            }
        }
        id += 1;
    }
}

/// Pièce du manoir : gabarit `mansion/<nom>` posé en `pos`, miroir puis rotation.
pub(super) struct MansionPiece {
    name: String,
    template: Option<Arc<Template>>,
    pos: (i32, i32, i32),
    rot: Rotation,
    mirror: Mirror,
    pub bb: BoundingBox,
}

impl MansionPiece {
    fn new(name: &str, pos: (i32, i32, i32), rot: Rotation, mirror: Mirror) -> Self {
        let template = template::get(&format!("mansion/{name}"));
        let size = template.as_ref().map_or((1, 1, 1), |t| t.size);
        let corner = |x: i32, z: i32| {
            let (mx, mz) = mirror.apply(x, z);
            let (rx, rz) = rot.apply(mx, mz);
            (pos.0 + rx, pos.2 + rz)
        };
        let (ax, az) = corner(0, 0);
        let (bx, bz) = corner(size.0 - 1, size.2 - 1);
        Self {
            name: name.to_string(),
            template,
            pos,
            rot,
            mirror,
            bb: BoundingBox {
                x0: ax.min(bx),
                y0: pos.1,
                z0: az.min(bz),
                x1: ax.max(bx),
                y1: pos.1 + size.1 - 1,
                z1: az.max(bz),
            },
        }
    }
}

/// Position `p` déplacée de `n` blocs vers `dir` tournée de `rot`.
fn rel(p: (i32, i32, i32), rot: Rotation, dir: Dir, n: i32) -> (i32, i32, i32) {
    let (dx, dz) = dir.rotated(rot).step();
    (p.0 + dx * n, p.1, p.2 + dz * n)
}

fn above(p: (i32, i32, i32), n: i32) -> (i32, i32, i32) {
    (p.0, p.1 + n, p.2)
}

/// Collection de salles d'un étage (`FirstFloorRoomCollection` et suivantes) : nom = préfixe + `nextInt(n) + 1`.
struct Rooms {
    first: bool,
}

impl Rooms {
    fn pick(rng: &mut BedrockRandom, prefix: &str, n: i32) -> String {
        format!("{prefix}{}", rng.next_int(n) + 1)
    }

    fn one(&self, rng: &mut BedrockRandom) -> String {
        if self.first {
            Self::pick(rng, "1x1_a", 5)
        } else {
            Self::pick(rng, "1x1_b", 5)
        }
    }

    fn one_secret(&self, rng: &mut BedrockRandom) -> String {
        Self::pick(rng, "1x1_as", 4)
    }

    fn side_entrance(&self, rng: &mut BedrockRandom, stairs: bool) -> String {
        if self.first {
            Self::pick(rng, "1x2_a", 9)
        } else if stairs {
            "1x2_c_stairs".to_string()
        } else {
            Self::pick(rng, "1x2_c", 4)
        }
    }

    fn front_entrance(&self, rng: &mut BedrockRandom, stairs: bool) -> String {
        if self.first {
            Self::pick(rng, "1x2_b", 5)
        } else if stairs {
            "1x2_d_stairs".to_string()
        } else {
            Self::pick(rng, "1x2_d", 5)
        }
    }

    fn two_secret(&self, rng: &mut BedrockRandom) -> String {
        if self.first {
            Self::pick(rng, "1x2_s", 2)
        } else {
            Self::pick(rng, "1x2_se", 1)
        }
    }

    fn four(&self, rng: &mut BedrockRandom) -> String {
        if self.first {
            Self::pick(rng, "2x2_a", 4)
        } else {
            Self::pick(rng, "2x2_b", 5)
        }
    }

    fn four_secret(&self) -> String {
        "2x2_s1".to_string()
    }
}

/// Curseur du tour des murs extérieurs (`PlacementData`).
struct Cursor {
    pos: (i32, i32, i32),
    rot: Rotation,
    wall: &'static str,
}

/// Construction de la liste des pièces (`MansionPiecePlacer`).
struct Placer<'r> {
    rng: &'r mut BedrockRandom,
    pieces: Vec<MansionPiece>,
}

impl Placer<'_> {
    fn add(&mut self, name: &str, pos: (i32, i32, i32), rot: Rotation) {
        self.add_mirrored(name, pos, rot, Mirror::None);
    }

    fn add_mirrored(&mut self, name: &str, pos: (i32, i32, i32), rot: Rotation, mirror: Mirror) {
        self.pieces.push(MansionPiece::new(name, pos, rot, mirror));
    }

    /// Mur droit de la case, puis le curseur avance d'une case (0x50c82d0).
    fn wall_piece(&mut self, c: &mut Cursor) {
        let at = rel(c.pos, c.rot, Dir::East, 7);
        self.add(c.wall, at, c.rot);
        c.pos = rel(c.pos, c.rot, Dir::South, 8);
    }

    /// Angle sortant : coin de mur, puis quart de tour horaire.
    fn turn(&mut self, c: &mut Cursor) {
        c.pos = rel(c.pos, c.rot, Dir::South, -1);
        self.add("wall_corner", c.pos, c.rot);
        c.pos = rel(c.pos, c.rot, Dir::South, -7);
        c.pos = rel(c.pos, c.rot, Dir::West, -6);
        c.rot = c.rot.then(Rotation::Clockwise90);
    }

    /// Angle rentrant : quart de tour antihoraire, sans pièce.
    fn inner_turn(c: &mut Cursor) {
        c.pos = rel(c.pos, c.rot, Dir::South, 6);
        c.pos = rel(c.pos, c.rot, Dir::East, 8);
        c.rot = c.rot.then(Rotation::CounterClockwise90);
    }

    /// Tour des murs extérieurs d'une grille, de `(x, y)` vers le sud jusqu'à `end` (0x50c7d20).
    fn outer_walls(&mut self, c: &mut Cursor, g: &Grid, start: (i32, i32), end: (i32, i32)) {
        let (mut x, mut y) = start;
        let mut dir = Dir::South;
        loop {
            let (dx, dy) = dir.step();
            if !is_house(g, x + dx, y + dy) {
                self.turn(c);
                dir = dir.clockwise();
                if (x, y) != end || dir != Dir::South {
                    self.wall_piece(c);
                }
            } else if is_house(
                g,
                x + dx + dir.counter_clockwise().step().0,
                y + dy + dir.counter_clockwise().step().1,
            ) {
                Self::inner_turn(c);
                x += dx;
                y += dy;
                dir = dir.counter_clockwise();
            } else {
                x += dx;
                y += dy;
                // Arrivé sur la case d'arrivée face au sud : BDS s'arrête sans poser de mur.
                if (x, y) == end && dir == Dir::South {
                    return;
                }
                self.wall_piece(c);
            }
            if (x, y) == end && dir == Dir::South {
                return;
            }
        }
    }

    /// Coin nord-ouest de la case `(x, y)` d'un étage posé en `base`.
    fn cell(base: (i32, i32, i32), rot: Rotation, x: i32, y: i32) -> (i32, i32, i32) {
        let p = rel(base, rot, Dir::South, 8 + (y - START_CELL.1) * 8);
        rel(p, rot, Dir::East, (x - START_CELL.0) * 8)
    }

    /// Toit d'une grille (0x50c85e0) : toit et pignons des cases sans étage au-dessus, petits murs au bord
    /// des cases qui en ont un, puis les coins.
    fn roof(&mut self, base: (i32, i32, i32), rot: Rotation, g: &Grid, upper: Option<&Grid>) {
        let covered = |x: i32, y: i32| upper.is_some_and(|u| is_house(u, x, y));
        for y in 0..g.height {
            for x in 0..g.width {
                let p = Self::cell(base, rot, x, y);
                if !is_house(g, x, y) || covered(x, y) {
                    continue;
                }
                self.add("roof", above(p, 3), rot);
                if !is_house(g, x + 1, y) {
                    self.add("roof_front", rel(p, rot, Dir::East, 6), rot);
                }
                if !is_house(g, x - 1, y) {
                    let q = rel(rel(p, rot, Dir::East, 0), rot, Dir::South, 7);
                    self.add("roof_front", q, rot.then(Rotation::Clockwise180));
                }
                if !is_house(g, x, y - 1) {
                    let q = rel(p, rot, Dir::West, 1);
                    self.add("roof_front", q, rot.then(Rotation::CounterClockwise90));
                }
                if !is_house(g, x, y + 1) {
                    let q = rel(rel(p, rot, Dir::East, 6), rot, Dir::South, 6);
                    self.add("roof_front", q, rot.then(Rotation::Clockwise90));
                }
            }
        }
        if upper.is_some() {
            for y in 0..g.height {
                for x in 0..g.width {
                    let p = Self::cell(base, rot, x, y);
                    if !is_house(g, x, y) || !covered(x, y) {
                        continue;
                    }
                    if !is_house(g, x + 1, y) {
                        self.add("small_wall", rel(p, rot, Dir::East, 7), rot);
                    }
                    if !is_house(g, x - 1, y) {
                        let q = rel(rel(p, rot, Dir::West, 1), rot, Dir::South, 6);
                        self.add("small_wall", q, rot.then(Rotation::Clockwise180));
                    }
                    if !is_house(g, x, y - 1) {
                        let q = rel(rel(p, rot, Dir::West, 0), rot, Dir::North, 1);
                        self.add("small_wall", q, rot.then(Rotation::CounterClockwise90));
                    }
                    if !is_house(g, x, y + 1) {
                        let q = rel(rel(p, rot, Dir::East, 6), rot, Dir::South, 7);
                        self.add("small_wall", q, rot.then(Rotation::Clockwise90));
                    }
                    if !is_house(g, x + 1, y) {
                        if !is_house(g, x, y - 1) {
                            let q = rel(rel(p, rot, Dir::East, 7), rot, Dir::North, 2);
                            self.add("small_wall_corner", q, rot);
                        }
                        if !is_house(g, x, y + 1) {
                            let q = rel(rel(p, rot, Dir::East, 8), rot, Dir::South, 7);
                            self.add("small_wall_corner", q, rot.then(Rotation::Clockwise90));
                        }
                    }
                    if !is_house(g, x - 1, y) {
                        if !is_house(g, x, y - 1) {
                            let q = rel(rel(p, rot, Dir::West, 2), rot, Dir::North, 1);
                            self.add(
                                "small_wall_corner",
                                q,
                                rot.then(Rotation::CounterClockwise90),
                            );
                        }
                        if !is_house(g, x, y + 1) {
                            let q = rel(rel(p, rot, Dir::West, 1), rot, Dir::South, 8);
                            self.add("small_wall_corner", q, rot.then(Rotation::Clockwise180));
                        }
                    }
                }
            }
        }
        for y in 0..g.height {
            for x in 0..g.width {
                let p = Self::cell(base, rot, x, y);
                if !is_house(g, x, y) || covered(x, y) {
                    continue;
                }
                if !is_house(g, x + 1, y) {
                    let q = rel(p, rot, Dir::East, 6);
                    if !is_house(g, x, y + 1) {
                        self.add("roof_corner", rel(q, rot, Dir::South, 6), rot);
                    } else if is_house(g, x + 1, y + 1) {
                        self.add("roof_inner_corner", rel(q, rot, Dir::South, 5), rot);
                    }
                    if !is_house(g, x, y - 1) {
                        self.add("roof_corner", q, rot.then(Rotation::CounterClockwise90));
                    } else if is_house(g, x + 1, y - 1) {
                        let r = rel(rel(p, rot, Dir::East, 9), rot, Dir::North, 2);
                        self.add("roof_inner_corner", r, rot.then(Rotation::Clockwise90));
                    }
                }
                if !is_house(g, x - 1, y) {
                    let q = rel(rel(p, rot, Dir::East, 0), rot, Dir::South, 0);
                    if !is_house(g, x, y + 1) {
                        let r = rel(q, rot, Dir::South, 6);
                        self.add("roof_corner", r, rot.then(Rotation::Clockwise90));
                    } else if is_house(g, x - 1, y + 1) {
                        let r = rel(rel(q, rot, Dir::South, 8), rot, Dir::West, 3);
                        self.add(
                            "roof_inner_corner",
                            r,
                            rot.then(Rotation::CounterClockwise90),
                        );
                    }
                    if !is_house(g, x, y - 1) {
                        self.add("roof_corner", q, rot.then(Rotation::Clockwise180));
                    } else if is_house(g, x - 1, y - 1) {
                        let r = rel(q, rot, Dir::South, 1);
                        self.add("roof_inner_corner", r, rot.then(Rotation::Clockwise180));
                    }
                }
            }
        }
    }

    fn room_1x1(&mut self, p: (i32, i32, i32), rot: Rotation, door: Option<Dir>, rooms: &Rooms) {
        let mut r = Rotation::None;
        let mut name = rooms.one(self.rng);
        match door {
            Some(Dir::East) => {}
            Some(Dir::North) => r = Rotation::CounterClockwise90,
            Some(Dir::West) => r = Rotation::Clockwise180,
            Some(Dir::South) => r = Rotation::Clockwise90,
            _ => name = rooms.one_secret(self.rng),
        }
        // `getZeroPositionWithTransform((1, 0, 0), NONE, r, 7, 7)`.
        let zero = match r {
            Rotation::None => (1, 0),
            Rotation::Clockwise90 => (7, 0),
            Rotation::Clockwise180 => (7, 6),
            Rotation::CounterClockwise90 => (1, 6),
        };
        let (zx, zz) = rot.apply(zero.0, zero.1);
        self.add(&name, (p.0 + zx, p.1, p.2 + zz), r.then(rot));
    }

    #[allow(clippy::too_many_arguments)]
    fn room_1x2(
        &mut self,
        p: (i32, i32, i32),
        rot: Rotation,
        room: Option<Dir>,
        door: Dir,
        rooms: &Rooms,
        stairs: bool,
    ) {
        use Dir::*;
        let Some(room) = room else { return };
        let e = |n: i32| rel(p, rot, East, n);
        match (door, room) {
            (East, South) => {
                let n = rooms.side_entrance(self.rng, stairs);
                self.add(&n, e(1), rot);
            }
            (East, North) => {
                let n = rooms.side_entrance(self.rng, stairs);
                self.add_mirrored(&n, rel(e(1), rot, South, 6), rot, Mirror::LeftRight);
            }
            (West, North) => {
                let n = rooms.side_entrance(self.rng, stairs);
                self.add(
                    &n,
                    rel(e(7), rot, South, 6),
                    rot.then(Rotation::Clockwise180),
                );
            }
            (West, South) => {
                let n = rooms.side_entrance(self.rng, stairs);
                self.add_mirrored(&n, e(7), rot, Mirror::FrontBack);
            }
            (South, East) => {
                let n = rooms.side_entrance(self.rng, stairs);
                self.add_mirrored(&n, e(1), rot.then(Rotation::Clockwise90), Mirror::LeftRight);
            }
            (South, West) => {
                let n = rooms.side_entrance(self.rng, stairs);
                self.add(&n, e(7), rot.then(Rotation::Clockwise90));
            }
            (North, West) => {
                let n = rooms.side_entrance(self.rng, stairs);
                let q = rel(e(7), rot, South, 6);
                self.add_mirrored(&n, q, rot.then(Rotation::Clockwise90), Mirror::FrontBack);
            }
            (North, East) => {
                let n = rooms.side_entrance(self.rng, stairs);
                let q = rel(e(1), rot, South, 6);
                self.add(&n, q, rot.then(Rotation::CounterClockwise90));
            }
            (South, North) => {
                let n = rooms.front_entrance(self.rng, stairs);
                self.add(&n, rel(e(1), rot, North, 8), rot);
            }
            (North, South) => {
                let n = rooms.front_entrance(self.rng, stairs);
                let q = rel(e(7), rot, South, 14);
                self.add(&n, q, rot.then(Rotation::Clockwise180));
            }
            (West, East) => {
                let n = rooms.front_entrance(self.rng, stairs);
                self.add(&n, e(15), rot.then(Rotation::Clockwise90));
            }
            (East, West) => {
                let n = rooms.front_entrance(self.rng, stairs);
                let q = rel(rel(p, rot, West, 7), rot, South, 6);
                self.add(&n, q, rot.then(Rotation::CounterClockwise90));
            }
            (Up, East) => {
                let n = rooms.two_secret(self.rng);
                self.add(&n, e(15), rot.then(Rotation::Clockwise90));
            }
            (Up, South) => {
                let n = rooms.two_secret(self.rng);
                self.add(&n, rel(e(1), rot, North, 0), rot);
            }
            _ => {}
        }
    }

    fn room_2x2(&mut self, p: (i32, i32, i32), rot: Rotation, room: Dir, door: Dir, rooms: &Rooms) {
        use Dir::*;
        let (mut dx, mut dz, mut r, mut m) = (0, 0, rot, Mirror::None);
        match (door, room) {
            (East, South) => dx = -7,
            (East, North) => {
                dx = -7;
                dz = 6;
                m = Mirror::LeftRight;
            }
            (North, East) => {
                dx = 1;
                dz = 14;
                r = rot.then(Rotation::CounterClockwise90);
            }
            (North, West) => {
                dx = 7;
                dz = 14;
                r = rot.then(Rotation::CounterClockwise90);
                m = Mirror::LeftRight;
            }
            (South, West) => {
                dx = 7;
                dz = -8;
                r = rot.then(Rotation::Clockwise90);
            }
            (South, East) => {
                dx = 1;
                dz = -8;
                r = rot.then(Rotation::Clockwise90);
                m = Mirror::LeftRight;
            }
            (West, North) => {
                dx = 15;
                dz = 6;
                r = rot.then(Rotation::Clockwise180);
            }
            (West, South) => {
                dx = 15;
                m = Mirror::FrontBack;
            }
            _ => {}
        }
        let q = rel(rel(p, rot, East, dx), rot, South, dz);
        let n = rooms.four(self.rng);
        self.add_mirrored(&n, q, r, m);
    }

    /// Pièces des trois étages (`createMansion`, 0x50bffb0).
    fn mansion(&mut self, pos: (i32, i32, i32), rot: Rotation, grid: &MansionGrid) {
        let mut c = Cursor {
            pos,
            rot,
            wall: "wall_flat",
        };
        self.add("entrance", rel(c.pos, rot, Dir::West, 9), rot);
        c.pos = rel(c.pos, rot, Dir::South, 16);
        let mut c2 = Cursor {
            pos: above(c.pos, 8),
            rot,
            wall: "wall_window",
        };
        let end = (START_CELL.0, ENTRANCE.1);
        self.outer_walls(&mut c, &grid.base, START_CELL, end);
        self.outer_walls(&mut c2, &grid.base, START_CELL, end);
        let third = &grid.third;
        'found: for y in 0..third.height {
            for x in (0..third.width).rev() {
                if is_house(third, x, y) {
                    let mut c3 = Cursor {
                        pos: Self::cell(above(pos, 19), rot, x, y),
                        rot,
                        wall: "wall_window",
                    };
                    self.wall_piece(&mut c3);
                    self.outer_walls(&mut c3, third, (x, y), (x, y));
                    break 'found;
                }
            }
        }
        self.roof(above(pos, 16), rot, &grid.base, Some(third));
        self.roof(above(pos, 27), rot, third, None);

        for floor in 0..3 {
            let rooms = Rooms { first: floor == 0 };
            let fpos = above(pos, 8 * floor as i32 + if floor == 2 { 3 } else { 0 });
            let layout = &grid.floors[floor];
            let g = if floor == 2 { third } else { &grid.base };
            let suffix = if floor == 0 { "" } else { "_2" };
            for y in 0..g.height {
                for x in 0..g.width {
                    if g.get(x, y) != CORRIDOR {
                        continue;
                    }
                    let p = Self::cell(fpos, rot, x, y);
                    self.add(&format!("corridor_floor{suffix}"), p, rot);
                    let open = |xx: i32, yy: i32| {
                        g.get(xx, yy) == CORRIDOR
                            || layout.get(xx, yy) & ROOM_CORRIDOR == ROOM_CORRIDOR
                    };
                    if open(x, y - 1) {
                        self.add("carpet_north", above(rel(p, rot, Dir::East, 1), 1), rot);
                    }
                    if open(x + 1, y) {
                        let q = rel(rel(p, rot, Dir::South, 1), rot, Dir::East, 5);
                        self.add("carpet_east", above(q, 1), rot);
                    }
                    if open(x, y + 1) {
                        let q = rel(rel(p, rot, Dir::South, 5), rot, Dir::West, 1);
                        self.add(&format!("carpet_south{suffix}"), q, rot);
                    }
                    if open(x - 1, y) {
                        let q = rel(rel(p, rot, Dir::West, 1), rot, Dir::North, 1);
                        self.add(&format!("carpet_west{suffix}"), q, rot);
                    }
                }
            }
            let wall = format!("indoors_wall{suffix}");
            let door_name = format!("indoors_door{suffix}");
            for y in 0..g.height {
                for x in 0..g.width {
                    let mut stairs_into = floor == 2 && g.get(x, y) == START;
                    if g.get(x, y) != ROOM && !stairs_into {
                        continue;
                    }
                    let v = layout.get(x, y);
                    let kind = v & ROOM_TYPE;
                    let id = v & ROOM_ID;
                    stairs_into = stairs_into && v & ROOM_CORRIDOR == ROOM_CORRIDOR;
                    let mut doors = Vec::new();
                    if v & ROOM_DOOR == ROOM_DOOR {
                        for d in HORIZONTAL {
                            let (dx, dy) = d.step();
                            if g.get(x + dx, y + dy) == CORRIDOR {
                                doors.push(d);
                            }
                        }
                    }
                    let door = if !doors.is_empty() {
                        Some(doors[self.rng.next_int(doors.len() as i32) as usize])
                    } else if v & ROOM_ORIGIN == ROOM_ORIGIN {
                        Some(Dir::Up)
                    } else {
                        None
                    };
                    let p = rel(Self::cell(fpos, rot, x, y), rot, Dir::East, -1);
                    let pick = |d: Dir| if door == Some(d) { &door_name } else { &wall };
                    if is_house(g, x - 1, y) && !grid.is_room_id(x - 1, y, floor, id) {
                        let n = pick(Dir::West).clone();
                        self.add(&n, p, rot);
                    }
                    if g.get(x + 1, y) == CORRIDOR && !stairs_into {
                        let n = pick(Dir::East).clone();
                        self.add(&n, rel(p, rot, Dir::East, 8), rot);
                    }
                    if is_house(g, x, y + 1) && !grid.is_room_id(x, y + 1, floor, id) {
                        let n = pick(Dir::South).clone();
                        let q = rel(rel(p, rot, Dir::South, 7), rot, Dir::East, 7);
                        self.add(&n, q, rot.then(Rotation::Clockwise90));
                    }
                    if g.get(x, y - 1) == CORRIDOR && !stairs_into {
                        let n = pick(Dir::North).clone();
                        let q = rel(rel(p, rot, Dir::North, 1), rot, Dir::East, 7);
                        self.add(&n, q, rot.then(Rotation::Clockwise90));
                    }
                    match (kind, door) {
                        (ROOM_1X1, _) => self.room_1x1(p, rot, door, &rooms),
                        (ROOM_1X2, Some(d)) => {
                            let room = grid.room_1x2_direction(x, y, floor, id);
                            let stairs = v & ROOM_STAIRS == ROOM_STAIRS;
                            self.room_1x2(p, rot, room, d, &rooms, stairs);
                        }
                        (ROOM_2X2, Some(Dir::Up)) => {
                            let q = rel(p, rot, Dir::East, 1);
                            let n = rooms.four_secret();
                            self.add(&n, q, rot);
                        }
                        (ROOM_2X2, Some(d)) => {
                            let mut room = d.clockwise();
                            let (sx, sy) = room.step();
                            if !grid.is_room_id(x + sx, y + sy, floor, id) {
                                room = room.opposite();
                            }
                            self.room_2x2(p, rot, room, d, &rooms);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

/// Manoir créé : pièces et boîte englobante.
pub(super) struct Mansion {
    pub pieces: Vec<MansionPiece>,
    pub bounds: BoundingBox,
    /// Position de départ (centre du chunk de départ, hauteur du premier étage) et rotation, que les escaliers
    /// de l'entrée reprennent.
    pub pos: (i32, i32, i32),
    pub rot: Rotation,
}

/// Manoir du chunk de départ `(cx, cz)`.
pub(super) fn create(seed: u64, cx: i32, cz: i32) -> Mansion {
    let spread = GridStructure::Mansion.spread();
    let (_, mut rng) =
        spread.bedrock_candidate_random(seed, spread.region_of(cx), spread.region_of(cz));
    let rot = Rotation::from_quarters(rng.next_int(4) as usize);
    let (a, b) = match rot {
        Rotation::None => (12, 12),
        Rotation::Clockwise90 => (12, 2),
        Rotation::Clockwise180 => (2, 2),
        Rotation::CounterClockwise90 => (2, 12),
    };
    let surface = surfaces_of(seed, cx, cz);
    let height = |x: usize, z: usize| surface[x][z] + 1;
    let y = height(7, 7)
        .min(height(7, a))
        .min(height(b, 7))
        .min(height(b, a))
        .max(BDS_SEA_LEVEL - 1);
    let pos = (cx * 16 + 8, y + 1, cz * 16 + 8);
    let grid = MansionGrid::new(&mut rng);
    let mut placer = Placer {
        rng: &mut rng,
        pieces: Vec::new(),
    };
    placer.mansion(pos, rot, &grid);
    let pieces = placer.pieces;
    let bounds = pieces.iter().fold(pieces[0].bb, |acc, p| BoundingBox {
        x0: acc.x0.min(p.bb.x0),
        y0: acc.y0.min(p.bb.y0),
        z0: acc.z0.min(p.bb.z0),
        x1: acc.x1.max(p.bb.x1),
        y1: acc.y1.max(p.bb.y1),
        z1: acc.z1.max(p.bb.z1),
    });
    Mansion {
        pieces,
        bounds,
        pos,
        rot,
    }
}

type MansionCache = HashMap<(u64, i32, i32), Arc<Mansion>>;
/// Manoirs déjà créés : chaque chunk d'un manoir rejoue sa pose, la création ne se fait qu'une fois.
static MANSIONS: LazyLock<Mutex<MansionCache>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Manoirs gardés au plus en mémoire.
const CACHE_CAPACITY: usize = 32;

fn cached(seed: u64, cx: i32, cz: i32) -> Arc<Mansion> {
    if let Some(m) = MANSIONS.lock().unwrap().get(&(seed, cx, cz)) {
        return m.clone();
    }
    let mansion = Arc::new(create(seed, cx, cz));
    let mut cache = MANSIONS.lock().unwrap();
    if cache.len() >= CACHE_CAPACITY {
        cache.clear();
    }
    cache.insert((seed, cx, cz), mansion.clone());
    mansion
}

/// Pose dans le `canvas` les manoirs des chunks `starts` qui touchent le chunk, avec le générateur du chunk.
pub(super) fn build(canvas: &mut Canvas, seeds: &ChunkSeeds, starts: &[(i32, i32)]) {
    let (cx, cz) = (canvas.chunk_x, canvas.chunk_z);
    let mut rng = None;
    for &(sx, sz) in starts {
        let mansion = cached(canvas.seed, sx, sz);
        if !mansion.bounds.touches_chunk(cx, cz) {
            continue;
        }
        let rng = rng.get_or_insert_with(|| BedrockRandom::new(seeds.at(cx, cz)));
        place(canvas, rng, &mansion);
    }
}

/// Pose la part du manoir qui touche le chunk du `canvas`, puis ses fondations et les escaliers de l'entrée.
fn place(canvas: &mut Canvas, rng: &mut BedrockRandom, mansion: &Mansion) {
    let (cx, cz) = (canvas.chunk_x, canvas.chunk_z);
    for piece in &mansion.pieces {
        if piece.bb.near_chunk(cx, cz) {
            place_piece(canvas, rng, piece, piece.bb.touches_chunk(cx, cz));
        }
    }
    foundation(canvas, mansion);
    entrance_stairs(canvas, mansion);
}

/// Pose une pièce ; `in_chunk` : sa boîte touche le chunk (BDS ne traite qu'alors ses blocs de données).
fn place_piece(canvas: &mut Canvas, rng: &mut BedrockRandom, piece: &MansionPiece, in_chunk: bool) {
    let Some(tpl) = &piece.template else {
        return;
    };
    let placement = Placement {
        rotation: piece.rot,
        ignore_air: false,
        wood: None,
    };
    let markers = place_template_mirrored(canvas, tpl, piece.pos, &placement, piece.mirror, rng);
    if !in_chunk {
        return;
    }
    for m in markers {
        let (x, y, z) = m.pos;
        let meta = m.metadata.as_str();
        if meta.starts_with("Chest") {
            chest(canvas, rng, piece, meta, (x, y, z));
        } else if meta == "Group of Allays" && canvas.contains(x, z) {
            canvas.set(x, y, z, BLOCKS.air);
            // `nextInt(3) + 1` allays au même point (0x50c6500), tirés seulement dans le chunk du bloc de données.
            for _ in 0..=rng.next_int(3) {
                canvas.add_mob("minecraft:allay", None, corner(x, y, z));
            }
        } else if meta == "Warrior" {
            canvas.add_mob("minecraft:vindicator", None, corner(x, y, z));
        } else if meta == "Mage" {
            canvas.add_mob("minecraft:evocation_illager", None, corner(x, y, z));
        }
    }
}

/// Position d'une créature des blocs de données du manoir et de l'avant-poste : BDS garde la case et fait
/// apparaître la créature à son coin, sans la centrer (`postProcessMobsAt`, 0x50c6a40 et 0x4f85e80).
pub(super) fn corner(x: i32, y: i32, z: i32) -> [f32; 3] {
    [x as f32, y as f32, z as f32]
}

/// Coffre d'un bloc de données `Chest`, `ChestNorth`… (0x50c6500) : orienté selon le nom, le miroir et la
/// rotation de la pièce, posé seulement dans le chunk et s'il n'y a pas déjà un coffre ; graine de butin
/// `nextInt()`.
fn chest(
    canvas: &mut Canvas,
    rng: &mut BedrockRandom,
    piece: &MansionPiece,
    meta: &str,
    (x, y, z): (i32, i32, i32),
) {
    let Some(current) = canvas.get(x, y, z) else {
        return;
    };
    if BLOCKS.name_for(current) == Some("minecraft:chest") {
        return;
    }
    // Directions en quarts de tour horaires depuis le nord.
    let base = match (meta, piece.mirror) {
        ("ChestSouth", Mirror::LeftRight) => 0,
        ("ChestSouth", _) => 2,
        ("ChestWest", Mirror::FrontBack) => 1,
        ("ChestWest", _) => 3,
        ("ChestEast", Mirror::FrontBack) => 3,
        ("ChestEast", _) => 1,
        (_, Mirror::LeftRight) => 2,
        _ => 0,
    };
    let facing = ["north", "east", "south", "west"][(base + piece.rot.quarters()) % 4];
    let Some(id) = block_state_lookup::resolve(&format!(
        "minecraft:chest[minecraft:cardinal_direction={facing}]"
    )) else {
        return;
    };
    canvas.set(x, y, z, id);
    let mut be = BlockEntity::new(BlockEntityKind::Chest, [x, y, z]);
    let seed = rng.next_int_unbounded() as u32;
    fill_loot(&mut be, "minecraft:woodland_mansion", seed);
    canvas.add_block_entity(be);
}

/// Fondations (0x50bf5b0) : sous chaque colonne du chunk dont le bloc au plancher le plus bas du manoir n'est
/// pas de l'air et tombe dans une pièce, pierre jusqu'au premier bloc ni air ni liquide, jusqu'à y = 2. Les
/// arbres et la végétation de mc-rs, posés avant les structures, comptent pour de l'air ([`undecorated`]) : chez
/// BDS ils viennent après, et les fondations passent à leur place (relevé sur deux manoirs).
fn foundation(canvas: &mut Canvas, mansion: &Mansion) {
    let (x0, z0) = (canvas.chunk_x * 16, canvas.chunk_z * 16);
    let floor = mansion.bounds.y0;
    for x in x0..x0 + 16 {
        for z in z0..z0 + 16 {
            let at = (x, floor, z);
            let above = canvas.get(x, floor, z).map(undecorated);
            if above == Some(BLOCKS.air) || !mansion.bounds.contains(at) {
                continue;
            }
            if !mansion.pieces.iter().any(|p| p.bb.contains(at)) {
                continue;
            }
            fill_down(canvas, x, floor, z);
        }
    }
}

/// Pierre taillée sous `(x, y, z)`, jusqu'au premier bloc ni air ni liquide, jusqu'à y = 2 (boucle commune aux
/// fondations et aux escaliers de BDS).
fn fill_down(canvas: &mut Canvas, x: i32, y: i32, z: i32) {
    if y <= 2 {
        return;
    }
    let mut y = y - 1;
    while let Some(b) = canvas.get(x, y, z).map(undecorated) {
        if b != BLOCKS.air && !is_liquid(b) {
            break;
        }
        canvas.set(x, y, z, BLOCKS.cobblestone);
        if y < 3 {
            break;
        }
        y -= 1;
    }
}

/// Escaliers de l'entrée (fin de 0x50bf5b0) : deux volées de deux marches de large, l'une partant à 9 blocs
/// du départ devant l'entrée, l'autre 12 blocs plus loin sur le côté, chacune descendant d'un bloc par pas
/// tant que la marche suivante tombe dans l'air.
fn entrance_stairs(canvas: &mut Canvas, mansion: &Mansion) {
    let (px, py, pz) = mansion.pos;
    // (pas de la seconde marche en x, en z), sens de descente des deux volées (`Facing` de BDS : 2 nord,
    // 3 sud, 4 ouest, 5 est), décalage de la première volée, orientation de ses marches (`weirdo_direction`),
    // décalage de la seconde volée (multiplié par 12).
    let (wide, down, first, first_dir, second) = match mansion.rot {
        Rotation::None => ((1, 0), (2, 3), (0, 2), 2, (0, 1)),
        Rotation::Clockwise90 => ((0, 1), (5, 4), (-2, 0), 1, (-1, 0)),
        Rotation::Clockwise180 => ((-1, 0), (3, 2), (0, -2), 3, (0, -1)),
        Rotation::CounterClockwise90 => ((0, -1), (4, 5), (2, 0), 0, (1, 0)),
    };
    let base = (px + wide.0 * 9, py - 1, pz + wide.1 * 9);
    let stairs =
        |d: i32| super::piece::block(&format!("minecraft:stone_stairs[weirdo_direction={d}]"));
    let start = (base.0 + first.0, base.1, base.2 + first.1);
    let step = stairs(first_dir);
    stair_flight(canvas, start, step, down.0);
    stair_flight(
        canvas,
        (start.0 + wide.0, start.1, start.2 + wide.1),
        step,
        down.0,
    );
    let second_dir = match mansion.rot {
        Rotation::Clockwise180 => 3,
        Rotation::CounterClockwise90 => 2,
        _ => 0,
    };
    let start = (base.0 + second.0 * 12, base.1, base.2 + second.1 * 12);
    let step = stairs(second_dir);
    stair_flight(canvas, start, step, down.1);
    stair_flight(
        canvas,
        (start.0 + wide.0, start.1, start.2 + wide.1),
        step,
        down.1,
    );
}

/// Volée de marches (0x50bfd00) : depuis `pos`, tant que le bloc est de l'air et reste dans le chunk, une marche
/// et sa pierre en dessous, puis un pas vers `facing` et un bloc plus bas. BDS borne la volée au chunk qui la
/// pose : celui qui contient sa première marche.
fn stair_flight(canvas: &mut Canvas, pos: (i32, i32, i32), step: u32, facing: u8) {
    let (dx, dz) = match facing {
        2 => (0, -1),
        3 => (0, 1),
        4 => (-1, 0),
        _ => (1, 0),
    };
    let (x0, z0) = (canvas.chunk_x * 16, canvas.chunk_z * 16);
    let (mut x, mut y, mut z) = pos;
    while canvas.get(x, y, z).map(undecorated) == Some(BLOCKS.air) {
        if x < x0 || x >= x0 + 16 || z < z0 || z >= z0 + 16 {
            return;
        }
        canvas.set(x, y, z, step);
        fill_down(canvas, x, y, z);
        x += dx;
        y -= 1;
        z += dz;
    }
}

fn is_liquid(id: u32) -> bool {
    matches!(
        BLOCKS.name_for(id),
        Some(
            "minecraft:water"
                | "minecraft:flowing_water"
                | "minecraft:lava"
                | "minecraft:flowing_lava"
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: u64 = 4817747595384169343;

    /// Liste des pièces d'un manoir, pour la mise au point contre un relevé de BDS :
    /// `MCRS_MANSION=<cx>,<cz> cargo test --release -p mc-rs-server --bin mc-rs-server dump_mansion -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn dump_mansion() {
        let spec = std::env::var("MCRS_MANSION").unwrap();
        let (cx, cz) = spec.split_once(',').unwrap();
        let m = create(SEED, cx.parse().unwrap(), cz.parse().unwrap());
        for p in &m.pieces {
            println!(
                "PIECE {} {} {} {} {} {:?} {} {} {} {} {} {}",
                p.name,
                p.pos.0,
                p.pos.1,
                p.pos.2,
                p.rot.quarters(),
                p.mirror,
                p.bb.x0,
                p.bb.y0,
                p.bb.z0,
                p.bb.x1,
                p.bb.y1,
                p.bb.z1
            );
        }
    }

    /// Pièce attendue : nom du gabarit, origine, quarts de tour, miroir.
    type ExpectedPiece = (&'static str, (i32, i32, i32), usize, Mirror);

    /// Pièces relevées sur les deux manoirs de BDS 1.26.66 de la graine de référence (chunks 352, 114 et
    /// 419, 337) : nom, origine, quarts de tour, miroir. Les deux manoirs entiers y sont identiques à 99,24 et
    /// 99,99 % des blocs (dev-docs/14).
    #[test]
    fn layout_matches_bds() {
        let cases: [(i32, i32, &[ExpectedPiece]); 2] = [
            (
                352,
                114,
                &[
                    ("entrance", (5631, 108, 1832), 0, Mirror::None),
                    ("1x2_c_stairs", (5600, 116, 1870), 3, Mirror::None),
                    ("1x2_d3", (5624, 127, 1816), 0, Mirror::None),
                    ("1x2_a3", (5590, 108, 1840), 0, Mirror::FrontBack),
                ],
            ),
            (
                419,
                337,
                &[
                    ("entrance", (6721, 63, 5400), 2, Mirror::None),
                    ("1x1_b1", (6714, 71, 5402), 0, Mirror::None),
                    ("1x2_c_stairs", (6730, 71, 5362), 3, Mirror::FrontBack),
                    ("1x2_a3", (6776, 63, 5408), 3, Mirror::LeftRight),
                ],
            ),
        ];
        for (cx, cz, pieces) in cases {
            let m = create(SEED, cx, cz);
            for &(name, pos, quarters, mirror) in pieces {
                assert!(
                    m.pieces.iter().any(|p| p.name == name
                        && p.pos == pos
                        && p.rot.quarters() == quarters
                        && p.mirror == mirror),
                    "{name} {pos:?} absent du manoir {cx}, {cz}"
                );
            }
        }
    }

    #[test]
    fn every_piece_has_a_template() {
        for (cx, cz) in [(352, 114), (419, 337)] {
            let m = create(SEED, cx, cz);
            for p in &m.pieces {
                assert!(p.template.is_some(), "gabarit absent : mansion/{}", p.name);
            }
        }
    }
}

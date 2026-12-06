//! Monuments océaniques (`OceanMonumentFeature`, `OceanMonumentStart` et `OceanMonumentPieces` de BDS
//! 1.26.52.3, Linux, adresses de l'image) : création du bâtiment et de ses salles, puis pose dans un chunk.
//!
//! Création (0x4f5ec70) : le générateur est semé par les 32 bits faibles de la graine du monde et tire deux
//! `nextFloat()` `a` et `b`, puis il est ressemé par `(a · cx) ^ (b · cz) ^ graine` (produits tronqués) et
//! tire l'orientation (`nextInt(4) + 2` : nord, sud, ouest, est). Le bâtiment (0x4f5fb80) occupe 58 × 58
//! blocs à partir de `(16 cx - 21, 39, 16 cz - 21)`. Ses salles forment une grille de 5 × 5 × 3 cases (deux
//! étages de 5 × 4, un troisième de 3 × 2), chacune reliée à ses voisines ; trois salles hors grille
//! prolongent la grille vers le haut et vers les deux entrées latérales. Le cœur (`nextInt(4)` le long du
//! troisième rang) réserve huit cases. Les salles, mélangées par un second générateur semé comme le premier
//! (`nextInt(i)` pour i de n - 1 à 1, échange avec la case i), perdent ensuite chacune jusqu'à deux
//! passages tirés par `nextInt(6)` (cinq essais), à condition que les deux côtés rejoignent encore
//! l'entrée (0x4f5f280). Chaque salle libre reçoit la première forme qui lui convient (doubles en x et y,
//! en y et z, en z, en x, en y, puis simple du haut et simple, dont le décor tire `nextInt(3)`). Les deux
//! ailes, dont `nextInt()` choisit le décor, et le penthouse ferment la liste.
//!
//! Pose : le départ, créé avec le chunk, garde ses pièces ; son `postProcess` (0x4f5eb60) ne recrée le monument
//! que si le départ ne vient pas d'être construit (drapeau +0x44, posé en fin de création). Les tirages de la
//! pose (décor central des salles simples, éponges) viennent donc du générateur du chunk posé. Le bâtiment
//! (0x4f63b10) pose ses murs, chaque partie seulement si elle recoupe le chunk en x et z, puis les salles qui
//! touchent le chunk, dans l'ordre de la liste. L'eau posée par le monument devient de l'air au-dessus du niveau
//! de la mer ; « remplacer l'eau » ne change que l'eau déjà présente dans le chunk.

use std::sync::LazyLock;

use super::canvas::{Canvas, StructureMob, BDS_SEA_LEVEL};
use super::jigsaw::BoundingBox;
use super::piece::{block, fill_column_down, next_boolean};
use crate::world::block_registry::BLOCKS;
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};

/// Chunks au plus entre le chunk du monument et un chunk qu'il touche : 58 blocs à partir de `16 cx - 21`.
pub(super) const REACH: i32 = 2;

const DOWN: usize = 0;
const UP: usize = 1;
const NORTH: usize = 2;
const SOUTH: usize = 3;
const WEST: usize = 4;
const EAST: usize = 5;
const OPPOSITE: [usize; 6] = [UP, DOWN, SOUTH, NORTH, EAST, WEST];
/// Pas de chaque face dans la grille (x, y, z).
const STEP: [(i32, i32, i32); 6] = [
    (0, -1, 0),
    (0, 1, 0),
    (0, 0, -1),
    (0, 0, 1),
    (-1, 0, 0),
    (1, 0, 0),
];

/// Case de la grille des salles (`RoomDefinition`).
#[derive(Debug, Clone)]
struct Room {
    index: i32,
    links: [Option<usize>; 6],
    open: u8,
    claimed: bool,
    source: bool,
    scan: i32,
}

impl Room {
    fn new(index: i32) -> Self {
        Self {
            index,
            links: [None; 6],
            open: 0,
            claimed: false,
            source: false,
            scan: 0,
        }
    }

    fn is_open(&self, face: usize) -> bool {
        self.open & (1 << face) != 0
    }

    /// Passages ouverts d'après les liens (0x4f5f0c0).
    fn update_openings(&mut self) {
        self.open = 0;
        for (f, l) in self.links.iter().enumerate() {
            if l.is_some() {
                self.open |= 1 << f;
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Building,
    Entry,
    Core,
    Simple { design: i32 },
    SimpleTop,
    DoubleX,
    DoubleY,
    DoubleZ,
    DoubleXY,
    DoubleYZ,
    Wing { design: i32 },
    Penthouse,
}

/// Pièce : boîte dans le monde, orientation (2 nord, 3 sud, 4 ouest, 5 est), salle de départ.
#[derive(Debug, Clone)]
struct Piece {
    bb: BoundingBox,
    facing: usize,
    room: Option<usize>,
    kind: Kind,
}

impl Piece {
    /// `getWorldX` (0x4f5f600).
    fn wx(&self, x: i32, z: i32) -> i32 {
        world_x(&self.bb, self.facing, x, z)
    }

    /// `getWorldZ` (0x4f5f650).
    fn wz(&self, x: i32, z: i32) -> i32 {
        world_z(&self.bb, self.facing, x, z)
    }
}

fn world_x(bb: &BoundingBox, facing: usize, x: i32, z: i32) -> i32 {
    match facing {
        WEST => bb.x1 - z,
        EAST => bb.x0 + z,
        _ => bb.x0 + x,
    }
}

fn world_z(bb: &BoundingBox, facing: usize, x: i32, z: i32) -> i32 {
    match facing {
        WEST | EAST => bb.z0 + x,
        SOUTH => bb.z0 + z,
        _ => bb.z1 - z,
    }
}

/// Boîte du monde couvrant les points locaux `a` et `b` du bâtiment.
fn world_box(
    bb: &BoundingBox,
    facing: usize,
    a: (i32, i32, i32),
    b: (i32, i32, i32),
) -> BoundingBox {
    let (ax, az) = (world_x(bb, facing, a.0, a.2), world_z(bb, facing, a.0, a.2));
    let (bx, bz) = (world_x(bb, facing, b.0, b.2), world_z(bb, facing, b.0, b.2));
    BoundingBox {
        x0: ax.min(bx),
        y0: bb.y0 + a.1,
        z0: az.min(bz),
        x1: ax.max(bx),
        y1: bb.y0 + b.1,
        z1: az.max(bz),
    }
}

/// Monument créé : bâtiment, salles et pièces.
pub(super) struct Monument {
    building: Piece,
    rooms: Vec<Room>,
    pieces: Vec<Piece>,
}

fn grid_index(x: i32, y: i32, z: i32) -> i32 {
    y * 25 + z * 5 + x
}

fn link(rooms: &mut [Room], a: usize, face: usize, b: usize) {
    rooms[a].links[face] = Some(b);
    rooms[b].links[OPPOSITE[face]] = Some(a);
}

/// `findSource` (0x4f5f280) : la salle rejoint-elle l'entrée par des passages ouverts ?
fn find_source(rooms: &mut [Room], r: usize, scan: i32) -> bool {
    if rooms[r].source {
        return true;
    }
    rooms[r].scan = scan;
    for f in 0..6 {
        if let Some(n) = rooms[r].links[f] {
            if rooms[r].is_open(f) && rooms[n].scan != scan && find_source(rooms, n, scan) {
                return true;
            }
        }
    }
    false
}

/// Boîte d'une salle (constructeur 0x4f5f3d0) de `size` cases (x, y, z), décalée au coin des salles du
/// bâtiment (`getWorldX(9, 22)`, `y0`, `getWorldZ(9, 22)`).
fn room_box(building: &Piece, index: i32, (sx, sy, sz): (i32, i32, i32)) -> BoundingBox {
    let (j, k, l) = (index % 5, index / 5 % 5, index / 25);
    let facing = building.facing;
    let (w, d) = if facing == NORTH || facing == SOUTH {
        (sx * 8 - 1, sz * 8 - 1)
    } else {
        (sz * 8 - 1, sx * 8 - 1)
    };
    let (ox, oz) = match facing {
        NORTH => (j * 8, -(k + sz) * 8 + 1),
        SOUTH => (j * 8, k * 8),
        WEST => (-(k + sz) * 8 + 1, j * 8),
        _ => (k * 8, j * 8),
    };
    let (bx, bz) = (building.wx(9, 22), building.wz(9, 22));
    let by = building.bb.y0 + l * 4;
    BoundingBox {
        x0: bx + ox,
        y0: by,
        z0: bz + oz,
        x1: bx + ox + w,
        y1: by + sy * 4 - 1,
        z1: bz + oz + d,
    }
}

/// Monument du chunk `(cx, cz)`.
pub(super) fn create(seed: u64, cx: i32, cz: i32) -> Monument {
    let level = seed as u32;
    let mut rng = BedrockRandom::new(level);
    let (a, b) = (rng.next_float(), rng.next_float());
    let reseed = ((a * cx as f32) as i64 as u32) ^ ((b * cz as f32) as i64 as u32) ^ level;
    let mut rng = BedrockRandom::new(reseed);
    let facing = (rng.next_int(4) + 2) as usize;
    let (x0, z0) = (cx * 16 - 21, cz * 16 - 21);
    let building = Piece {
        bb: BoundingBox {
            x0,
            y0: BDS_SEA_LEVEL - 24,
            z0,
            x1: x0 + 57,
            y1: BDS_SEA_LEVEL - 2,
            z1: z0 + 57,
        },
        facing,
        room: None,
        kind: Kind::Building,
    };

    // Grille des salles.
    let mut rooms: Vec<Room> = Vec::new();
    let mut grid: [Option<usize>; 75] = [None; 75];
    let mut add = |rooms: &mut Vec<Room>, index: i32| {
        grid[index as usize] = Some(rooms.len());
        rooms.push(Room::new(index));
    };
    for x in 0..5 {
        for z in 0..4 {
            add(&mut rooms, grid_index(x, 0, z));
        }
    }
    for x in 0..5 {
        for z in 0..4 {
            add(&mut rooms, grid_index(x, 1, z));
        }
    }
    for x in 1..4 {
        for z in 0..2 {
            add(&mut rooms, grid_index(x, 2, z));
        }
    }
    let at = |i: i32| grid[i as usize].expect("case de la grille");
    let source = at(grid_index(2, 0, 0));
    // Liens : la face nord d'une salle mène à la case z + 1, la face sud à z - 1 (règle de BDS).
    for x in 0..5 {
        for z in 0..5 {
            for y in 0..3 {
                let Some(r) = grid[grid_index(x, y, z) as usize] else {
                    continue;
                };
                for (f, (dx, dy, dz)) in STEP.iter().enumerate() {
                    let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                    if !(0..5).contains(&nx) || !(0..5).contains(&nz) || !(0..3).contains(&ny) {
                        continue;
                    }
                    if let Some(n) = grid[grid_index(nx, ny, nz) as usize] {
                        let face = if nz == z { f } else { OPPOSITE[f] };
                        link(&mut rooms, r, face, n);
                    }
                }
            }
        }
    }
    let extra: Vec<usize> = [1003, 1001, 1002]
        .iter()
        .map(|&i| {
            rooms.push(Room::new(i));
            rooms.len() - 1
        })
        .collect();
    link(&mut rooms, at(grid_index(2, 2, 0)), UP, extra[0]);
    link(&mut rooms, at(grid_index(0, 1, 0)), SOUTH, extra[1]);
    link(&mut rooms, at(grid_index(4, 1, 0)), SOUTH, extra[2]);
    for &e in &extra {
        rooms[e].claimed = true;
    }
    rooms[source].source = true;
    let core = at(rng.next_int(4) + 10);
    let core_east = rooms[core].links[EAST].expect("cœur est");
    let core_north = rooms[core].links[NORTH].expect("cœur nord");
    let core_corner = rooms[core_east].links[NORTH].expect("cœur nord-est");
    for r in [core, core_east, core_north, core_corner] {
        rooms[r].claimed = true;
        let up = rooms[r].links[UP].expect("cœur haut");
        rooms[up].claimed = true;
    }
    let mut list: Vec<usize> = grid.iter().flatten().copied().collect();
    for &r in &list {
        rooms[r].update_openings();
    }
    rooms[extra[0]].update_openings();
    let mut shuffle = BedrockRandom::new(reseed);
    for i in (1..list.len()).rev() {
        let j = shuffle.next_int(i as i32) as usize;
        list.swap(i, j);
    }
    // Passages fermés au hasard, deux au plus par salle.
    let mut scan = 1;
    for &r in &list {
        let (mut cut, mut tries) = (0, 0);
        while cut < 2 && tries < 5 {
            tries += 1;
            let f = rng.next_int(6) as usize;
            if !rooms[r].is_open(f) {
                continue;
            }
            let n = rooms[r].links[f].expect("passage ouvert sans voisine");
            let o = OPPOSITE[f];
            rooms[r].open &= !(1 << f);
            rooms[n].open &= !(1 << o);
            let first = find_source(&mut rooms, r, scan);
            let ok = first && find_source(&mut rooms, n, scan + 1);
            scan += if first { 2 } else { 1 };
            if ok {
                cut += 1;
            } else {
                rooms[r].open |= 1 << f;
                rooms[n].open |= 1 << o;
            }
        }
    }
    list.extend_from_slice(&extra);

    rooms[source].claimed = true;
    let mut pieces = Vec::new();
    let room_piece = |rooms: &[Room], r: usize, size: (i32, i32, i32), kind: Kind| Piece {
        bb: room_box(&building, rooms[r].index, size),
        facing,
        room: Some(r),
        kind,
    };
    pieces.push(room_piece(&rooms, source, (1, 1, 1), Kind::Entry));
    pieces.push(room_piece(&rooms, core, (2, 2, 2), Kind::Core));
    for &r in &list {
        if rooms[r].claimed || rooms[r].index >= 75 {
            continue;
        }
        let link_of = |r: usize, f: usize| rooms[r].links[f];
        let free = |r: Option<usize>| r.is_some_and(|r| !rooms[r].claimed);
        let room = &rooms[r];
        let (claim, size, kind) = if room.is_open(EAST)
            && room.is_open(UP)
            && free(link_of(r, EAST))
            && free(link_of(r, UP))
            && rooms[link_of(r, EAST).unwrap()].is_open(UP)
            && free(link_of(link_of(r, EAST).unwrap(), UP))
        {
            // 0x4f7c8d0, 0x4f7c920.
            let e = link_of(r, EAST).unwrap();
            let claim = vec![r, e, link_of(r, UP).unwrap(), link_of(e, UP).unwrap()];
            (claim, (2, 2, 1), Kind::DoubleXY)
        } else if room.is_open(NORTH)
            && room.is_open(UP)
            && free(link_of(r, NORTH))
            && free(link_of(r, UP))
            && rooms[link_of(r, NORTH).unwrap()].is_open(UP)
            && free(link_of(link_of(r, NORTH).unwrap(), UP))
        {
            // 0x4f7ca30, 0x4f7ca80.
            let n = link_of(r, NORTH).unwrap();
            let claim = vec![r, n, link_of(r, UP).unwrap(), link_of(n, UP).unwrap()];
            (claim, (1, 2, 2), Kind::DoubleYZ)
        } else if room.is_open(NORTH) && free(link_of(r, NORTH)) {
            // 0x4f7c790, 0x4f7c7b0.
            (
                vec![r, link_of(r, NORTH).unwrap()],
                (1, 1, 2),
                Kind::DoubleZ,
            )
        } else if room.is_open(EAST) && free(link_of(r, EAST)) {
            // 0x4f7c670, 0x4f7c690.
            (vec![r, link_of(r, EAST).unwrap()], (2, 1, 1), Kind::DoubleX)
        } else if room.is_open(UP) && free(link_of(r, UP)) {
            // 0x4f7c550, 0x4f7c570.
            (vec![r, link_of(r, UP).unwrap()], (1, 2, 1), Kind::DoubleY)
        } else if room.open & 0x3e == 0 {
            // 0x4f7c450, 0x4f7c460.
            (vec![r], (1, 1, 1), Kind::SimpleTop)
        } else {
            // 0x4f7c330 : décor tiré après la construction.
            (vec![r], (1, 1, 1), Kind::Simple { design: 0 })
        };
        for c in claim {
            rooms[c].claimed = true;
        }
        let mut piece = room_piece(&rooms, r, size, kind);
        if let Kind::Simple { design } = &mut piece.kind {
            *design = rng.next_int(3);
        }
        pieces.push(piece);
    }
    let design = rng.next_int_unbounded() & 1;
    let wing = |a, b, design| Piece {
        bb: world_box(&building.bb, facing, a, b),
        facing,
        room: None,
        kind: Kind::Wing { design },
    };
    pieces.push(wing((1, 1, 1), (23, 8, 21), design));
    pieces.push(wing((34, 1, 1), (56, 8, 21), design ^ 1));
    pieces.push(Piece {
        bb: world_box(&building.bb, facing, (22, 13, 22), (35, 17, 35)),
        facing,
        room: None,
        kind: Kind::Penthouse,
    });
    Monument {
        building,
        rooms,
        pieces,
    }
}

struct Blocks {
    air: u32,
    water: u32,
    gray: u32,
    light: u32,
    black: u32,
    lamp: u32,
    gold: u32,
    sponge: u32,
}

/// Blocs du constructeur (0x4f5fb80) : prismarine, briques de prismarine (aussi pour les points du décor),
/// prismarine sombre, lanterne aquatique ; or du cœur, éponge mouillée des salles simples du haut.
static B: LazyLock<Blocks> = LazyLock::new(|| Blocks {
    air: BLOCKS.air,
    water: BLOCKS.water,
    gray: block("minecraft:prismarine"),
    light: block("minecraft:prismarine_bricks"),
    black: block("minecraft:dark_prismarine"),
    lamp: block("minecraft:sea_lantern"),
    gold: block("minecraft:gold_block"),
    sponge: block("minecraft:wet_sponge"),
});

/// Pose dans le `canvas` les monuments des chunks `starts` (candidats de la grille acceptés par le biome) dont
/// le bâtiment touche le chunk, avec le générateur du chunk, et les rend pour leurs gardiens ([`place_mobs`]).
pub(super) fn build(
    canvas: &mut Canvas,
    seeds: &ChunkSeeds,
    starts: &[(i32, i32)],
) -> Vec<Monument> {
    let (cx, cz) = (canvas.chunk_x, canvas.chunk_z);
    let mut rng = None;
    let mut monuments = Vec::new();
    for &(sx, sz) in starts {
        let monument = create(canvas.seed, sx, sz);
        if !monument.building.bb.touches_chunk(cx, cz) {
            continue;
        }
        let rng = rng.get_or_insert_with(|| BedrockRandom::new(seeds.at(cx, cz)));
        place(canvas, rng, &monument);
        monuments.push(monument);
    }
    monuments
}

/// Créatures des monuments `monuments` (rendus par [`build`]), tirées dans `rng`, le générateur des créatures du
/// chunk : le gardien du bâtiment, puis les gardiens anciens des pièces (`postProcessMobsAt` du bâtiment,
/// 0x4f6be60).
pub(super) fn place_mobs(canvas: &mut Canvas, rng: &mut BedrockRandom, monuments: &[Monument]) {
    for monument in monuments {
        guardian(canvas, rng, monument);
        elders(canvas, monument);
    }
}

/// Gardien que le bâtiment fait apparaître pour chaque chunk qu'il touche (0x4f6be60) : une pièce tirée parmi
/// toutes sauf la dernière, le penthouse (`nextInt(n - 1)`), puis un point de sa boîte, un `nextFloat` par axe
/// (`x0 + (x1 - x0) × f`). Le point peut tomber hors du chunk, comme chez BDS.
///
/// BDS ne le crée que si aucun gardien n'est déjà dans la boîte du chunk (venu d'un chunk voisin) : le test se
/// fait à l'apparition ([`StructureMob::unique_in_chunk`]), quand les créatures existent.
///
/// shortcut: chez BDS, un gardien déjà présent évite aussi les tirages de la pièce et du point ; mc-rs tire
/// toujours, sans effet sur les créatures (le générateur de BDS ne vient pas de la graine), à reprendre si ce
/// passage devient déterministe.
fn guardian(canvas: &mut Canvas, rng: &mut BedrockRandom, monument: &Monument) {
    let rooms = monument.pieces.len() as i32 - 1;
    let index = if rooms < 1 {
        0
    } else {
        rng.next_int(rooms) as usize
    };
    let Some(p) = monument.pieces.get(index) else {
        return;
    };
    let mut along = |a: i32, b: i32| {
        let f = rng.next_float();
        a as f32 + (b as f32 - a as f32) * f
    };
    let x = along(p.bb.x0, p.bb.x1);
    let y = along(p.bb.y0, p.bb.y1);
    let z = along(p.bb.z0, p.bb.z1);
    canvas.mobs.push(StructureMob {
        identifier: "minecraft:guardian".to_string(),
        event: None,
        position: [x, y, z],
        loot: None,
        template: false,
        unique_in_chunk: Some((canvas.chunk_x, canvas.chunk_z)),
    });
}

/// Pose dans le `canvas` la part du monument qui touche son chunk.
fn place(canvas: &mut Canvas, rng: &mut BedrockRandom, monument: &Monument) {
    let (cx, cz) = (canvas.chunk_x, canvas.chunk_z);
    let mut pose = Pose {
        canvas,
        rng,
        rooms: &monument.rooms,
        b: &B,
    };
    pose.building(&monument.building);
    for p in &monument.pieces {
        if p.bb.touches_chunk(cx, cz) {
            pose.piece(p);
        }
    }
}

/// Gardiens anciens des deux ailes et du penthouse (`postProcessMobsAt`, 0x4f7b670 et 0x4f7c1b0, apparition
/// 0x4f5f890) : un par pièce, créé par le chunk qui contient le centre de la pièce, au centre de la case
/// locale (6, 1, 6) de la première aile, (16, 1, 6) de la seconde (drapeau +0x54 posé par 0x4f5fb80), (6, 1, 3)
/// du penthouse.
fn elders(canvas: &mut Canvas, monument: &Monument) {
    let mut wings = 0;
    for p in &monument.pieces {
        let (lx, lz) = match p.kind {
            Kind::Wing { .. } => {
                wings += 1;
                (if wings == 1 { 6 } else { 16 }, 6)
            }
            Kind::Penthouse => (6, 3),
            _ => continue,
        };
        let centre = |a: i32, b: i32| a + (b - a + 1) / 2;
        if !canvas.contains(centre(p.bb.x0, p.bb.x1), centre(p.bb.z0, p.bb.z1)) {
            continue;
        }
        canvas.mobs.push(StructureMob {
            identifier: "minecraft:elder_guardian".to_string(),
            event: None,
            position: [
                p.wx(lx, lz) as f32 + 0.5,
                (p.bb.y0 + 1) as f32,
                p.wz(lx, lz) as f32 + 0.5,
            ],
            loot: None,
            template: false,
            unique_in_chunk: None,
        });
    }
}

type Point = (i32, i32, i32);

struct Pose<'c, 'g> {
    canvas: &'c mut Canvas<'g>,
    rng: &'c mut BedrockRandom,
    rooms: &'c [Room],
    b: &'static Blocks,
}

impl Pose<'_, '_> {
    /// `placeBlock` (0xd3604a0), dans le chunk seulement.
    fn set(&mut self, p: &Piece, id: u32, x: i32, y: i32, z: i32) {
        self.canvas.set(p.wx(x, z), p.bb.y0 + y, p.wz(x, z), id);
    }

    /// `generateBox` (0xd360890) d'un seul bloc, ordre y, x, z.
    fn fill(&mut self, p: &Piece, a: Point, b: Point, id: u32) {
        for y in a.1..=b.1 {
            for x in a.0..=b.0 {
                for z in a.2..=b.2 {
                    self.set(p, id, x, y, z);
                }
            }
        }
    }

    /// Eau sous le niveau de la mer, air au-dessus.
    fn water(&mut self, p: &Piece, x: i32, y: i32, z: i32) {
        let id = if p.bb.y0 + y < BDS_SEA_LEVEL {
            self.b.water
        } else {
            self.b.air
        };
        self.set(p, id, x, y, z);
    }

    fn water_box(&mut self, p: &Piece, a: Point, b: Point) {
        for y in a.1..=b.1 {
            for x in a.0..=b.0 {
                for z in a.2..=b.2 {
                    self.water(p, x, y, z);
                }
            }
        }
    }

    /// Remplace par `id` l'eau déjà présente dans la boîte (l'extérieur du chunk se lit comme de l'air).
    fn replace_water(&mut self, p: &Piece, a: Point, b: Point, id: u32) {
        for y in a.1..=b.1 {
            for x in a.0..=b.0 {
                for z in a.2..=b.2 {
                    let (wx, wy, wz) = (p.wx(x, z), p.bb.y0 + y, p.wz(x, z));
                    let here = self.canvas.get(wx, wy, wz);
                    if here.is_some_and(|b| BLOCKS.name_for(b) == Some("minecraft:water")) {
                        self.canvas.set(wx, wy, wz, id);
                    }
                }
            }
        }
    }

    /// La boîte locale `(x0, z0)`-`(x1, z1)` du bâtiment recoupe-t-elle le chunk en x et z ?
    fn intersects(&self, p: &Piece, x0: i32, z0: i32, x1: i32, z1: i32) -> bool {
        let bb = world_box(&p.bb, p.facing, (x0, 0, z0), (x1, 0, z1));
        let (cx, cz) = (self.canvas.chunk_x * 16, self.canvas.chunk_z * 16);
        bb.x0 <= cx + 15 && bb.x1 >= cx && bb.z0 <= cz + 15 && bb.z1 >= cz
    }

    fn room(&self, p: &Piece) -> &Room {
        &self.rooms[p.room.expect("pièce sans salle")]
    }

    fn link(&self, r: &Room, face: usize) -> Option<&Room> {
        r.links[face].map(|i| &self.rooms[i])
    }

    fn piece(&mut self, p: &Piece) {
        match p.kind {
            Kind::Building => self.building(p),
            Kind::Entry => self.entry(p),
            Kind::Core => self.core(p),
            Kind::Simple { design } => self.simple(p, design),
            Kind::SimpleTop => self.simple_top(p),
            Kind::DoubleX => self.double_x(p),
            Kind::DoubleY => self.double_y(p),
            Kind::DoubleZ => self.double_z(p),
            Kind::DoubleXY => self.double_xy(p),
            Kind::DoubleYZ => self.double_yz(p),
            Kind::Wing { design } => self.wing(p, design),
            Kind::Penthouse => self.penthouse(p),
        }
    }

    /// Plancher d'une salle d'étage (0x4f5f680), ouvert en son centre si la salle donne vers le bas.
    fn floor(&mut self, p: &Piece, x: i32, z: i32, open: bool) {
        let (g, l) = (self.b.gray, self.b.light);
        if !open {
            self.fill(p, (x, 0, z), (x + 7, 0, z + 7), g);
            return;
        }
        self.fill(p, (x, 0, z), (x + 2, 0, z + 7), g);
        self.fill(p, (x + 5, 0, z), (x + 7, 0, z + 7), g);
        self.fill(p, (x + 3, 0, z), (x + 4, 0, z + 2), g);
        self.fill(p, (x + 3, 0, z + 5), (x + 4, 0, z + 7), g);
        self.fill(p, (x + 3, 0, z + 2), (x + 4, 0, z + 2), l);
        self.fill(p, (x + 3, 0, z + 5), (x + 4, 0, z + 5), l);
        self.fill(p, (x + 2, 0, z + 3), (x + 2, 0, z + 4), l);
        self.fill(p, (x + 5, 0, z + 3), (x + 5, 0, z + 4), l);
    }

    /// Passage d'eau de 2 × 2 dans un mur : `x` et `z` sont les premiers points, `along_x` l'axe du mur.
    fn doorway(&mut self, p: &Piece, x: i32, y: i32, z: i32, along_x: bool) {
        for (dy, d) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            if along_x {
                self.water(p, x + d, y + dy, z);
            } else {
                self.water(p, x, y + dy, z + d);
            }
        }
    }

    /// Bâtiment (0x4f63b10).
    fn building(&mut self, p: &Piece) {
        let (g, l, dot, black, lamp) = (
            self.b.gray,
            self.b.light,
            self.b.light,
            self.b.black,
            self.b.lamp,
        );
        self.wing_shell(p, false, 0);
        self.wing_shell(p, true, 33);
        // Arches de l'entrée.
        if self.intersects(p, 22, 5, 35, 17) {
            self.water_box(p, (25, 0, 0), (32, 8, 20));
            for z in [5, 9, 13, 17] {
                self.fill(p, (24, 2, z), (24, 4, z), l);
                self.fill(p, (22, 4, z), (23, 4, z), l);
                self.set(p, l, 25, 5, z);
                self.set(p, l, 26, 6, z);
                self.set(p, lamp, 26, 5, z);
                self.fill(p, (33, 2, z), (33, 4, z), l);
                self.fill(p, (34, 4, z), (35, 4, z), l);
                self.set(p, l, 32, 5, z);
                self.set(p, l, 31, 6, z);
                self.set(p, lamp, 31, 5, z);
                self.fill(p, (27, 6, z), (30, 6, z), g);
            }
        }
        // Façade de l'entrée.
        if self.intersects(p, 15, 20, 42, 21) {
            self.fill(p, (15, 0, 21), (42, 0, 21), g);
            self.water_box(p, (26, 1, 21), (31, 3, 21));
            for (x0, y, x1) in [(21, 12, 36), (17, 11, 40), (16, 10, 41)] {
                self.fill(p, (x0, y, 21), (x1, y, 21), g);
            }
            self.fill(p, (15, 7, 21), (42, 9, 21), g);
            for (x0, y, x1) in [
                (16, 6, 41),
                (17, 5, 40),
                (21, 4, 36),
                (22, 3, 26),
                (31, 3, 35),
            ] {
                self.fill(p, (x0, y, 21), (x1, y, 21), g);
            }
            self.fill(p, (23, 2, 21), (25, 2, 21), g);
            self.fill(p, (32, 2, 21), (34, 2, 21), g);
            self.fill(p, (28, 4, 20), (29, 4, 21), l);
            for (x, y) in [(27, 3), (30, 3), (26, 2), (31, 2), (25, 1), (32, 1)] {
                self.set(p, l, x, y, 21);
            }
            for i in 0..7 {
                self.set(p, black, 28 - i, 6 + i, 21);
                self.set(p, black, 29 + i, 6 + i, 21);
            }
            for i in 0..4 {
                self.set(p, black, 28 - i, 9 + i, 21);
                self.set(p, black, 29 + i, 9 + i, 21);
            }
            self.set(p, black, 28, 12, 21);
            self.set(p, black, 29, 12, 21);
            for i in 0..3 {
                self.set(p, black, 22 - i * 2, 8, 21);
                self.set(p, black, 22 - i * 2, 9, 21);
                self.set(p, black, 35 + i * 2, 8, 21);
                self.set(p, black, 35 + i * 2, 9, 21);
            }
            self.water_box(p, (15, 13, 21), (42, 15, 21));
            for (x, top) in [
                (15, 6),
                (16, 5),
                (17, 4),
                (18, 4),
                (19, 4),
                (20, 4),
                (21, 3),
                (22, 2),
            ] {
                self.water_box(p, (x, 1, 21), (x, top, 21));
                self.water_box(p, (57 - x, 1, 21), (57 - x, top, 21));
            }
            for x in [23, 24, 33, 34] {
                self.water(p, x, 1, 21);
            }
        }
        // Toit.
        if self.intersects(p, 21, 21, 36, 36) {
            self.fill(p, (21, 0, 22), (36, 0, 36), g);
            self.water_box(p, (21, 1, 22), (36, 23, 36));
            for i in 0..4 {
                let (a, b, y) = (21 + i, 36 - i, 13 + i);
                self.fill(p, (a, y, a), (b, y, a), l);
                self.fill(p, (a, y, b), (b, y, b), l);
                self.fill(p, (a, y, a + 1), (a, y, b - 1), l);
                self.fill(p, (b, y, a + 1), (b, y, b - 1), l);
            }
            self.fill(p, (25, 16, 25), (32, 16, 32), g);
            for (x, z) in [(25, 25), (32, 25), (25, 32), (32, 32)] {
                self.fill(p, (x, 17, z), (x, 19, z), l);
            }
            // Coin (y = 20), marche (y = 21) et lanterne sous la marche.
            for (x0, z0, x1, z1) in [
                (26, 26, 27, 27),
                (26, 31, 27, 30),
                (31, 31, 30, 30),
                (31, 26, 30, 27),
            ] {
                self.set(p, l, x0, 20, z0);
                self.set(p, l, x1, 21, z1);
                self.set(p, lamp, x1, 20, z1);
            }
            self.fill(p, (28, 21, 27), (29, 21, 27), g);
            self.fill(p, (27, 21, 28), (27, 21, 29), g);
            self.fill(p, (28, 21, 30), (29, 21, 30), g);
            self.fill(p, (30, 21, 28), (30, 21, 29), g);
        }
        // Murs bas, côté x = 0.
        if self.intersects(p, 0, 21, 6, 58) {
            self.fill(p, (0, 0, 21), (6, 0, 57), g);
            self.water_box(p, (0, 1, 21), (6, 7, 57));
            self.fill(p, (4, 4, 21), (6, 4, 53), g);
            // BDS pose les marches deux fois, avant et après les points.
            for i in 0..4 {
                self.fill(p, (i, i + 1, 21), (i, i + 1, 57 - i), l);
            }
            for z in (23..=50).step_by(3).chain([52]) {
                self.set(p, dot, 5, 5, z);
            }
            for i in 0..4 {
                self.fill(p, (i, i + 1, 21), (i, i + 1, 57 - i), l);
            }
            self.fill(p, (4, 1, 52), (6, 3, 52), g);
            self.fill(p, (5, 1, 51), (5, 3, 53), g);
        }
        // Murs bas, côté x = 57.
        if self.intersects(p, 51, 21, 58, 58) {
            self.fill(p, (51, 0, 21), (57, 0, 57), g);
            self.water_box(p, (51, 1, 21), (57, 7, 57));
            self.fill(p, (51, 4, 21), (53, 4, 53), g);
            for i in 0..4 {
                self.fill(p, (57 - i, i + 1, 21), (57 - i, i + 1, 57 - i), l);
            }
            for z in (23..=50).step_by(3).chain([52]) {
                self.set(p, dot, 52, 5, z);
            }
            self.fill(p, (51, 1, 52), (53, 3, 52), g);
            self.fill(p, (52, 1, 51), (52, 3, 53), g);
        }
        // Mur bas du fond.
        if self.intersects(p, 0, 51, 57, 57) {
            self.fill(p, (7, 0, 51), (50, 0, 57), g);
            self.water_box(p, (7, 1, 51), (50, 10, 57));
            for i in 0..4 {
                self.fill(p, (i + 1, i + 1, 57 - i), (56 - i, i + 1, 57 - i), l);
            }
        }
        // Murs du milieu, côté x = 0.
        if self.intersects(p, 7, 21, 13, 54) {
            self.fill(p, (7, 0, 21), (13, 0, 50), g);
            self.water_box(p, (7, 1, 21), (13, 10, 50));
            self.fill(p, (11, 8, 21), (13, 8, 53), g);
            for i in 0..4 {
                self.fill(p, (7 + i, 5 + i, 21), (7 + i, 5 + i, 54), l);
            }
            for z in (21..=45).step_by(3) {
                self.set(p, dot, 12, 9, z);
            }
        }
        // Murs du milieu, côté x = 57.
        if self.intersects(p, 44, 21, 50, 54) {
            self.fill(p, (44, 0, 21), (50, 0, 50), g);
            self.water_box(p, (44, 1, 21), (50, 10, 50));
            self.fill(p, (44, 8, 21), (46, 8, 53), g);
            for i in 0..4 {
                self.fill(p, (50 - i, 5 + i, 21), (50 - i, 5 + i, 54), l);
            }
            for z in (21..=45).step_by(3) {
                self.set(p, dot, 45, 9, z);
            }
        }
        // Mur du milieu, au fond.
        if self.intersects(p, 8, 44, 49, 54) {
            self.fill(p, (14, 0, 44), (43, 0, 50), g);
            self.water_box(p, (14, 1, 44), (43, 10, 50));
            for x in (12..=45).step_by(3) {
                self.set(p, dot, x, 9, 45);
                self.set(p, dot, x, 9, 52);
                if x < 46 && (0x2082_0104_1000u64 >> x) & 1 != 0 {
                    for (y, z) in [
                        (9, 47),
                        (9, 50),
                        (10, 45),
                        (10, 46),
                        (10, 51),
                        (10, 52),
                        (11, 47),
                        (11, 50),
                        (12, 48),
                        (12, 49),
                    ] {
                        self.set(p, dot, x, y, z);
                    }
                }
            }
            for i in 0..3 {
                self.fill(p, (8 + i, 5 + i, 54), (49 - i, 5 + i, 54), g);
            }
            self.fill(p, (11, 8, 54), (46, 8, 54), l);
            self.fill(p, (14, 8, 44), (43, 8, 53), g);
        }
        // Murs du haut, côté x = 0.
        if self.intersects(p, 14, 21, 20, 43) {
            self.fill(p, (14, 0, 21), (20, 0, 43), g);
            self.water_box(p, (14, 1, 22), (20, 14, 43));
            self.fill(p, (18, 12, 22), (20, 12, 39), g);
            self.fill(p, (18, 12, 21), (20, 12, 21), l);
            for i in 0..4 {
                self.fill(p, (14 + i, 9 + i, 21), (14 + i, 9 + i, 43 - i), l);
            }
            for z in (23..=38).step_by(3) {
                self.set(p, dot, 19, 13, z);
            }
        }
        // Murs du haut, côté x = 57.
        if self.intersects(p, 37, 21, 43, 43) {
            self.fill(p, (37, 0, 21), (43, 0, 43), g);
            self.water_box(p, (37, 1, 22), (43, 14, 43));
            self.fill(p, (37, 12, 22), (39, 12, 39), g);
            self.fill(p, (37, 12, 21), (39, 12, 21), l);
            for i in 0..4 {
                self.fill(p, (43 - i, 9 + i, 21), (43 - i, 9 + i, 43 - i), l);
            }
            for z in (23..=38).step_by(3) {
                self.set(p, dot, 38, 13, z);
            }
        }
        // Mur du haut, au fond.
        if self.intersects(p, 15, 37, 42, 43) {
            self.fill(p, (21, 0, 37), (36, 0, 43), g);
            self.water_box(p, (21, 1, 37), (36, 14, 43));
            self.fill(p, (21, 12, 37), (36, 12, 39), g);
            for i in 0..4 {
                self.fill(p, (15 + i, 9 + i, 43 - i), (42 - i, 9 + i, 43 - i), l);
            }
            for x in (21..=36).step_by(3) {
                self.set(p, dot, x, 13, 38);
            }
        }
        // Piliers, prolongés jusqu'au sol.
        for j in 0..7 {
            let rows: Vec<i32> = match j {
                0 | 6 => (0..7).collect(),
                3 => vec![6],
                _ => vec![0, 6],
            };
            for k in rows {
                for dx in 0..4 {
                    let x = j * 9 + dx;
                    for dz in 0..4 {
                        let z = k * 9 + dz;
                        self.set(p, l, x, 0, z);
                        let (wx, wy, wz) = (p.wx(x, z), p.bb.y0 - 1, p.wz(x, z));
                        fill_column_down(self.canvas, l, wx, wy, wz);
                    }
                }
            }
        }
        // Eau autour du bâtiment, en gradins.
        for i in 0..5 {
            self.water_box(p, (-1 - i, 2 * i, -1 - i), (-1 - i, 23, 58 + i));
            self.water_box(p, (58 + i, 2 * i, -1 - i), (58 + i, 23, 58 + i));
            self.water_box(p, (-i, 2 * i, -1 - i), (57 + i, 23, -1 - i));
            self.water_box(p, (-i, 2 * i, 58 + i), (57 + i, 23, 58 + i));
        }
    }

    /// Aile du bâtiment (0x4f6b560), à partir de `x` ; `flip` inverse le décor de la seconde.
    fn wing_shell(&mut self, p: &Piece, flip: bool, x: i32) {
        if !self.intersects(p, x, 0, x + 23, 20) {
            return;
        }
        let (g, l, dot) = (self.b.gray, self.b.light, self.b.light);
        self.fill(p, (x, 0, 0), (x + 24, 0, 20), g);
        self.water_box(p, (x, 1, 0), (x + 24, 10, 20));
        for i in 0..4 {
            self.fill(p, (x + i, i + 1, i), (x + i, i + 1, 20), l);
            self.fill(p, (x + i + 7, i + 5, i + 7), (x + i + 7, i + 5, 20), l);
            self.fill(p, (x + 17 - i, i + 5, i + 7), (x + 17 - i, i + 5, 20), l);
            self.fill(p, (x + 24 - i, i + 1, i), (x + 24 - i, i + 1, 20), l);
            self.fill(p, (x + i + 1, i + 1, i), (x + 23 - i, i + 1, i), l);
            self.fill(p, (x + i + 8, i + 5, i + 7), (x + 16 - i, i + 5, i + 7), l);
        }
        self.fill(p, (x + 4, 4, 4), (x + 6, 4, 20), g);
        self.fill(p, (x + 7, 4, 4), (x + 17, 4, 6), g);
        self.fill(p, (x + 18, 4, 4), (x + 20, 4, 20), g);
        self.fill(p, (x + 11, 8, 11), (x + 13, 8, 20), g);
        for z in [12, 15, 18] {
            self.set(p, dot, x + 12, 9, z);
        }
        let (a, b) = if flip {
            (x + 19, x + 5)
        } else {
            (x + 5, x + 19)
        };
        for z in [20, 17, 14, 11, 8, 5] {
            self.set(p, dot, a, 5, z);
        }
        for z in [19, 16, 13, 10, 7] {
            self.set(p, dot, b, 5, z);
        }
        let c = if flip {
            for dx in [7, 10, 13] {
                self.set(p, dot, x + dx, 5, 5);
            }
            x + 16
        } else {
            for dx in [17, 14, 11] {
                self.set(p, dot, x + dx, 5, 5);
            }
            x + 8
        };
        self.set(p, dot, c, 5, 5);
        self.set(p, dot, b, 5, 5);
        self.fill(p, (x + 11, 1, 12), (x + 13, 7, 12), g);
        self.fill(p, (x + 12, 1, 11), (x + 12, 7, 13), g);
    }

    /// Salle d'entrée (0x4f6c260).
    fn entry(&mut self, p: &Piece) {
        let l = self.b.light;
        for (a, b) in [
            ((0, 3, 0), (2, 3, 7)),
            ((5, 3, 0), (7, 3, 7)),
            ((0, 2, 0), (1, 2, 7)),
            ((6, 2, 0), (7, 2, 7)),
            ((0, 1, 0), (0, 1, 7)),
            ((7, 1, 0), (7, 1, 7)),
            ((0, 1, 7), (7, 3, 7)),
            ((1, 1, 0), (2, 3, 0)),
            ((5, 1, 0), (6, 3, 0)),
        ] {
            self.fill(p, a, b, l);
        }
        let open = self.room(p).open;
        if open & (1 << NORTH) != 0 {
            self.doorway(p, 3, 1, 7, true);
        }
        if open & (1 << WEST) != 0 {
            self.water_box(p, (0, 1, 3), (1, 2, 4));
        }
        if open & (1 << EAST) != 0 {
            self.water_box(p, (6, 1, 3), (7, 2, 4));
        }
    }

    /// Salle simple (0x4f6cc20).
    fn simple(&mut self, p: &Piece, design: i32) {
        let (g, l, black, lamp) = (self.b.gray, self.b.light, self.b.black, self.b.lamp);
        let room = self.room(p).clone();
        if room.index > 24 {
            self.floor(p, 0, 0, room.is_open(DOWN));
        }
        if room.links[UP].is_none() {
            self.replace_water(p, (1, 4, 1), (6, 4, 6), g);
        }
        let flag = design != 0 && {
            let drawn = next_boolean(self.rng);
            let sides = [NORTH, SOUTH, WEST, EAST]
                .iter()
                .filter(|&&f| room.is_open(f))
                .count();
            drawn && !room.is_open(DOWN) && !room.is_open(UP) && sides > 1
        };
        match design {
            0 => {
                for (a, b, id) in [
                    ((0, 1, 0), (2, 1, 2), l),
                    ((0, 3, 0), (2, 3, 2), l),
                    ((0, 2, 0), (0, 2, 2), g),
                    ((1, 2, 0), (2, 2, 0), g),
                ] {
                    self.fill(p, a, b, id);
                }
                self.set(p, lamp, 1, 2, 1);
                for (a, b, id) in [
                    ((5, 1, 0), (7, 1, 2), l),
                    ((5, 3, 0), (7, 3, 2), l),
                    ((7, 2, 0), (7, 2, 2), g),
                    ((5, 2, 0), (6, 2, 0), g),
                ] {
                    self.fill(p, a, b, id);
                }
                self.set(p, lamp, 6, 2, 1);
                for (a, b, id) in [
                    ((0, 1, 5), (2, 1, 7), l),
                    ((0, 3, 5), (2, 3, 7), l),
                    ((0, 2, 5), (0, 2, 7), g),
                    ((1, 2, 7), (2, 2, 7), g),
                ] {
                    self.fill(p, a, b, id);
                }
                self.set(p, lamp, 1, 2, 6);
                for (a, b, id) in [
                    ((5, 1, 5), (7, 1, 7), l),
                    ((5, 3, 5), (7, 3, 7), l),
                    ((7, 2, 5), (7, 2, 7), g),
                    ((5, 2, 7), (6, 2, 7), g),
                ] {
                    self.fill(p, a, b, id);
                }
                self.set(p, lamp, 6, 2, 6);
                if room.is_open(SOUTH) {
                    self.fill(p, (3, 3, 0), (4, 3, 0), l);
                } else {
                    self.fill(p, (3, 3, 0), (4, 3, 1), l);
                    self.fill(p, (3, 2, 0), (4, 2, 0), g);
                    self.fill(p, (3, 1, 0), (4, 1, 1), l);
                }
                if room.is_open(NORTH) {
                    self.fill(p, (3, 3, 7), (4, 3, 7), l);
                } else {
                    self.fill(p, (3, 3, 6), (4, 3, 7), l);
                    self.fill(p, (3, 2, 7), (4, 2, 7), g);
                    self.fill(p, (3, 1, 6), (4, 1, 7), l);
                }
                if room.is_open(WEST) {
                    self.fill(p, (0, 3, 3), (0, 3, 4), l);
                } else {
                    self.fill(p, (0, 3, 3), (1, 3, 4), l);
                    self.fill(p, (0, 2, 3), (0, 2, 4), g);
                    self.fill(p, (0, 1, 3), (1, 1, 4), l);
                }
                if room.is_open(EAST) {
                    self.fill(p, (7, 3, 3), (7, 3, 4), l);
                } else {
                    self.fill(p, (6, 3, 3), (7, 3, 4), l);
                    self.fill(p, (7, 2, 3), (7, 2, 4), g);
                    self.fill(p, (6, 1, 3), (7, 1, 4), l);
                }
            }
            1 => {
                for (x, z) in [(2, 2), (2, 5), (5, 5), (5, 2)] {
                    self.fill(p, (x, 1, z), (x, 3, z), l);
                }
                for (x, z) in [(2, 2), (2, 5), (5, 5), (5, 2)] {
                    self.set(p, lamp, x, 2, z);
                }
                for (a, b) in [
                    ((0, 1, 0), (1, 3, 0)),
                    ((0, 1, 1), (0, 3, 1)),
                    ((0, 1, 7), (1, 3, 7)),
                    ((0, 1, 6), (0, 3, 6)),
                    ((6, 1, 7), (7, 3, 7)),
                    ((7, 1, 6), (7, 3, 6)),
                    ((6, 1, 0), (7, 3, 0)),
                    ((7, 1, 1), (7, 3, 1)),
                ] {
                    self.fill(p, a, b, l);
                }
                for (x, z) in [
                    (1, 0),
                    (0, 1),
                    (1, 7),
                    (0, 6),
                    (6, 7),
                    (7, 6),
                    (6, 0),
                    (7, 1),
                ] {
                    self.set(p, g, x, 2, z);
                }
                if !room.is_open(SOUTH) {
                    self.fill(p, (1, 3, 0), (6, 3, 0), l);
                    self.fill(p, (1, 2, 0), (6, 2, 0), g);
                    self.fill(p, (1, 1, 0), (6, 1, 0), l);
                }
                if !room.is_open(NORTH) {
                    self.fill(p, (1, 3, 7), (6, 3, 7), l);
                    self.fill(p, (1, 2, 7), (6, 2, 7), g);
                    self.fill(p, (1, 1, 7), (6, 1, 7), l);
                }
                if !room.is_open(WEST) {
                    self.fill(p, (0, 3, 1), (0, 3, 6), l);
                    self.fill(p, (0, 2, 1), (0, 2, 6), g);
                    self.fill(p, (0, 1, 1), (0, 1, 6), l);
                }
                if !room.is_open(EAST) {
                    self.fill(p, (7, 3, 1), (7, 3, 6), l);
                    self.fill(p, (7, 2, 1), (7, 2, 6), g);
                    self.fill(p, (7, 1, 1), (7, 1, 6), l);
                }
            }
            2 => {
                for (y, id) in [(1, l), (2, black), (3, l)] {
                    self.fill(p, (0, y, 0), (0, y, 7), id);
                    self.fill(p, (7, y, 0), (7, y, 7), id);
                    self.fill(p, (1, y, 0), (6, y, 0), id);
                    self.fill(p, (1, y, 7), (6, y, 7), id);
                }
                self.fill(p, (0, 1, 3), (0, 2, 4), black);
                self.fill(p, (7, 1, 3), (7, 2, 4), black);
                self.fill(p, (3, 1, 0), (4, 2, 0), black);
                self.fill(p, (3, 1, 7), (4, 2, 7), black);
                if room.is_open(SOUTH) {
                    self.doorway(p, 3, 1, 0, true);
                }
                if room.is_open(NORTH) {
                    self.doorway(p, 3, 1, 7, true);
                }
                if room.is_open(WEST) {
                    self.doorway(p, 0, 1, 3, false);
                }
                if room.is_open(EAST) {
                    self.doorway(p, 7, 1, 3, false);
                }
            }
            _ => {}
        }
        if flag {
            self.fill(p, (3, 1, 3), (4, 1, 4), l);
            self.fill(p, (3, 2, 3), (4, 2, 4), g);
            self.fill(p, (3, 3, 3), (4, 3, 4), l);
        }
    }

    /// Salle simple du haut (0x4f6ec20) : éponges mouillées tirées au hasard.
    fn simple_top(&mut self, p: &Piece) {
        let (g, l, black, sponge) = (self.b.gray, self.b.light, self.b.black, self.b.sponge);
        let room = self.room(p).clone();
        if room.index > 24 {
            self.floor(p, 0, 0, room.is_open(DOWN));
        }
        if room.links[UP].is_none() {
            self.replace_water(p, (1, 4, 1), (6, 4, 6), g);
        }
        for x in 1..=6 {
            for z in 1..=6 {
                if self.rng.next_int(3) != 0 {
                    let y = if self.rng.next_int(4) == 0 { 2 } else { 3 };
                    self.fill(p, (x, y, z), (x, 3, z), sponge);
                }
            }
        }
        for (y, id) in [(1, l), (2, black), (3, l)] {
            self.fill(p, (0, y, 0), (0, y, 7), id);
            self.fill(p, (7, y, 0), (7, y, 7), id);
            self.fill(p, (1, y, 0), (6, y, 0), id);
            self.fill(p, (1, y, 7), (6, y, 7), id);
        }
        self.fill(p, (0, 1, 3), (0, 2, 4), black);
        self.fill(p, (7, 1, 3), (7, 2, 4), black);
        self.fill(p, (3, 1, 0), (4, 2, 0), black);
        self.fill(p, (3, 1, 7), (4, 2, 7), black);
        if room.is_open(SOUTH) {
            self.doorway(p, 3, 1, 0, true);
        }
    }

    /// Les quatre murs d'un étage de 8 × 8 (`y` à `y + 2`), percés là où la salle est ouverte.
    fn double_y_level(&mut self, p: &Piece, room: &Room, y: i32) {
        let (g, l) = (self.b.gray, self.b.light);
        for (face, z) in [(SOUTH, 0), (NORTH, 7)] {
            if room.is_open(face) {
                self.fill(p, (2, y, z), (2, y + 2, z), l);
                self.fill(p, (5, y, z), (5, y + 2, z), l);
                self.fill(p, (3, y + 2, z), (4, y + 2, z), l);
            } else {
                self.fill(p, (0, y, z), (7, y + 2, z), l);
                self.fill(p, (0, y + 1, z), (7, y + 1, z), g);
            }
        }
        for (face, x) in [(WEST, 0), (EAST, 7)] {
            if room.is_open(face) {
                self.fill(p, (x, y, 2), (x, y + 2, 2), l);
                self.fill(p, (x, y, 5), (x, y + 2, 5), l);
                self.fill(p, (x, y + 2, 3), (x, y + 2, 4), l);
            } else {
                self.fill(p, (x, y, 0), (x, y + 2, 7), l);
                self.fill(p, (x, y + 1, 0), (x, y + 1, 7), g);
            }
        }
    }

    /// Salle double en hauteur (0x4f6f990).
    fn double_y(&mut self, p: &Piece) {
        let (g, l) = (self.b.gray, self.b.light);
        let room = self.room(p).clone();
        if room.index > 24 {
            // BDS lit ici le passage sud, et non le passage vers le bas.
            self.floor(p, 0, 0, room.is_open(SOUTH));
        }
        let up = self.link(&room, UP).cloned();
        if up.as_ref().is_some_and(|u| u.links[UP].is_none()) {
            self.replace_water(p, (1, 8, 1), (6, 8, 6), g);
        }
        for (a, b) in [
            ((0, 4, 0), (0, 4, 7)),
            ((7, 4, 0), (7, 4, 7)),
            ((1, 4, 0), (6, 4, 0)),
            ((1, 4, 7), (6, 4, 7)),
            ((2, 4, 1), (2, 4, 2)),
            ((1, 4, 2), (1, 4, 2)),
            ((5, 4, 1), (5, 4, 2)),
            ((6, 4, 2), (6, 4, 2)),
            ((2, 4, 5), (2, 4, 6)),
            ((1, 4, 5), (1, 4, 5)),
            ((5, 4, 5), (5, 4, 6)),
            ((6, 4, 5), (6, 4, 5)),
        ] {
            self.fill(p, a, b, l);
        }
        self.double_y_level(p, &room, 1);
        if let Some(up) = up {
            self.double_y_level(p, &up, 5);
        }
    }

    /// Salle double en x (0x4f70800).
    fn double_x(&mut self, p: &Piece) {
        let (g, l, lamp) = (self.b.gray, self.b.light, self.b.lamp);
        let room = self.room(p).clone();
        let east = self.link(&room, EAST).cloned().expect("salle est");
        if room.index > 24 {
            self.floor(p, 8, 0, east.is_open(DOWN));
            self.floor(p, 0, 0, room.is_open(DOWN));
        }
        if room.links[UP].is_none() {
            self.replace_water(p, (1, 4, 1), (7, 4, 6), g);
        }
        if east.links[UP].is_none() {
            self.replace_water(p, (8, 4, 1), (14, 4, 6), g);
        }
        for (y, id) in [(3, l), (2, g), (1, l)] {
            self.fill(p, (0, y, 0), (0, y, 7), id);
            self.fill(p, (15, y, 0), (15, y, 7), id);
            self.fill(p, (1, y, 0), (15, y, 0), id);
            self.fill(p, (1, y, 7), (14, y, 7), id);
        }
        self.fill(p, (5, 1, 0), (10, 1, 4), l);
        self.fill(p, (6, 2, 0), (9, 2, 3), g);
        self.fill(p, (5, 3, 0), (10, 3, 4), l);
        self.set(p, lamp, 6, 2, 3);
        self.set(p, lamp, 9, 2, 3);
        if room.is_open(SOUTH) {
            self.doorway(p, 3, 1, 0, true);
        }
        if room.is_open(NORTH) {
            self.doorway(p, 3, 1, 7, true);
        }
        if room.is_open(WEST) {
            self.doorway(p, 0, 1, 3, false);
        }
        if east.is_open(SOUTH) {
            self.doorway(p, 11, 1, 0, true);
        }
        if east.is_open(NORTH) {
            self.doorway(p, 11, 1, 7, true);
        }
        if east.is_open(EAST) {
            self.doorway(p, 15, 1, 3, false);
        }
    }

    /// Salle double en z (0x4f72500).
    fn double_z(&mut self, p: &Piece) {
        let (g, l, lamp) = (self.b.gray, self.b.light, self.b.lamp);
        let room = self.room(p).clone();
        let north = self.link(&room, NORTH).cloned().expect("salle nord");
        if room.index > 24 {
            self.floor(p, 0, 8, north.is_open(DOWN));
            self.floor(p, 0, 0, room.is_open(DOWN));
        }
        if room.links[UP].is_none() {
            self.replace_water(p, (1, 4, 1), (6, 4, 7), g);
        }
        if north.links[UP].is_none() {
            self.replace_water(p, (1, 4, 8), (6, 4, 14), g);
        }
        for (y, id) in [(3, l), (2, g), (1, l)] {
            self.fill(p, (0, y, 0), (0, y, 15), id);
            self.fill(p, (7, y, 0), (7, y, 15), id);
            self.fill(p, (1, y, 0), (7, y, 0), id);
            self.fill(p, (1, y, 15), (6, y, 15), id);
        }
        for (a, b) in [
            ((1, 1, 1), (1, 1, 2)),
            ((6, 1, 1), (6, 1, 2)),
            ((1, 3, 1), (1, 3, 2)),
            ((6, 3, 1), (6, 3, 2)),
            ((1, 1, 13), (1, 1, 14)),
            ((6, 1, 13), (6, 1, 14)),
            ((1, 3, 13), (1, 3, 14)),
            ((6, 3, 13), (6, 3, 14)),
            ((2, 1, 6), (2, 3, 6)),
            ((5, 1, 6), (5, 3, 6)),
            ((2, 1, 9), (2, 3, 9)),
            ((5, 1, 9), (5, 3, 9)),
            ((3, 2, 6), (4, 2, 6)),
            ((3, 2, 9), (4, 2, 9)),
            ((2, 2, 7), (2, 2, 8)),
            ((5, 2, 7), (5, 2, 8)),
        ] {
            self.fill(p, a, b, l);
        }
        for (x, z) in [(2, 5), (5, 5), (2, 10), (5, 10)] {
            self.set(p, lamp, x, 2, z);
        }
        for (x, z) in [(2, 5), (5, 5), (2, 10), (5, 10)] {
            self.set(p, l, x, 3, z);
        }
        if room.is_open(SOUTH) {
            self.doorway(p, 3, 1, 0, true);
        }
        if room.is_open(EAST) {
            self.doorway(p, 7, 1, 3, false);
        }
        if room.is_open(WEST) {
            self.doorway(p, 0, 1, 3, false);
        }
        if north.is_open(NORTH) {
            self.doorway(p, 3, 1, 15, true);
        }
        if north.is_open(WEST) {
            self.doorway(p, 0, 1, 11, false);
        }
        if north.is_open(EAST) {
            self.doorway(p, 7, 1, 11, false);
        }
    }

    /// Salle double en x et en hauteur (0x4f74600).
    fn double_xy(&mut self, p: &Piece) {
        let (g, l, lamp) = (self.b.gray, self.b.light, self.b.lamp);
        let room = self.room(p).clone();
        let east = self.link(&room, EAST).cloned().expect("salle est");
        let up = self.link(&room, UP).cloned().expect("salle haute");
        let east_up = self.link(&east, UP).cloned().expect("salle est haute");
        if room.index > 24 {
            self.floor(p, 8, 0, east.is_open(DOWN));
            self.floor(p, 0, 0, room.is_open(DOWN));
        }
        if up.links[UP].is_none() {
            self.replace_water(p, (1, 8, 1), (7, 8, 6), g);
        }
        if east_up.links[UP].is_none() {
            self.replace_water(p, (8, 8, 1), (14, 8, 6), g);
        }
        for y in 1..=7 {
            let id = if y & 3 == 2 { g } else { l };
            self.fill(p, (0, y, 0), (0, y, 7), id);
            self.fill(p, (15, y, 0), (15, y, 7), id);
            self.fill(p, (1, y, 0), (15, y, 0), id);
            self.fill(p, (1, y, 7), (14, y, 7), id);
        }
        for (a, b) in [
            ((2, 1, 3), (2, 7, 4)),
            ((3, 1, 2), (4, 7, 2)),
            ((3, 1, 5), (4, 7, 5)),
            ((13, 1, 3), (13, 7, 4)),
            ((11, 1, 2), (12, 7, 2)),
            ((11, 1, 5), (12, 7, 5)),
            ((5, 1, 3), (5, 3, 4)),
            ((10, 1, 3), (10, 3, 4)),
            ((5, 7, 2), (10, 7, 5)),
            ((5, 5, 2), (5, 7, 2)),
            ((10, 5, 2), (10, 7, 2)),
            ((5, 5, 5), (5, 7, 5)),
            ((10, 5, 5), (10, 7, 5)),
        ] {
            self.fill(p, a, b, l);
        }
        for (x, z) in [(6, 2), (9, 2), (6, 5), (9, 5)] {
            self.set(p, l, x, 6, z);
        }
        self.fill(p, (5, 4, 3), (6, 4, 4), l);
        self.fill(p, (9, 4, 3), (10, 4, 4), l);
        for (x, z) in [(5, 2), (5, 5), (10, 2), (10, 5)] {
            self.set(p, lamp, x, 4, z);
        }
        for (r, x, y) in [(&room, 0, 1), (&east, 8, 1), (&up, 0, 5), (&east_up, 8, 5)] {
            if r.is_open(SOUTH) {
                self.doorway(p, x + 3, y, 0, true);
            }
            if r.is_open(NORTH) {
                self.doorway(p, x + 3, y, 7, true);
            }
            if x == 0 && r.is_open(WEST) {
                self.doorway(p, 0, y, 3, false);
            }
            if x == 8 && r.is_open(EAST) {
                self.doorway(p, 15, y, 3, false);
            }
        }
    }

    /// Salle double en hauteur et en z (0x4f77080).
    fn double_yz(&mut self, p: &Piece) {
        let (g, l, black, lamp) = (self.b.gray, self.b.light, self.b.black, self.b.lamp);
        let room = self.room(p).clone();
        let north = self.link(&room, NORTH).cloned().expect("salle nord");
        let up = self.link(&room, UP).cloned().expect("salle haute");
        let north_up = self.link(&north, UP).cloned().expect("salle nord haute");
        if room.index > 24 {
            self.floor(p, 0, 8, north.is_open(DOWN));
            self.floor(p, 0, 0, room.is_open(DOWN));
        }
        if up.links[UP].is_none() {
            self.replace_water(p, (1, 8, 1), (6, 8, 7), g);
        }
        if north_up.links[UP].is_none() {
            self.replace_water(p, (1, 8, 8), (6, 8, 14), g);
        }
        for y in 1..=7 {
            let id = if y & 3 == 2 { g } else { l };
            self.fill(p, (0, y, 0), (0, y, 15), id);
            self.fill(p, (7, y, 0), (7, y, 15), id);
            self.fill(p, (1, y, 0), (6, y, 0), id);
            self.fill(p, (1, y, 15), (6, y, 15), id);
        }
        for y in 1..=7 {
            let id = if y == 2 || y == 6 { lamp } else { black };
            self.fill(p, (3, y, 7), (4, y, 8), id);
        }
        if room.is_open(SOUTH) {
            self.doorway(p, 3, 1, 0, true);
        }
        if room.is_open(EAST) {
            self.doorway(p, 7, 1, 3, false);
        }
        if room.is_open(WEST) {
            self.doorway(p, 0, 1, 3, false);
        }
        if north.is_open(NORTH) {
            self.doorway(p, 3, 1, 15, true);
        }
        if north.is_open(WEST) {
            self.doorway(p, 0, 1, 11, false);
        }
        if north.is_open(EAST) {
            self.doorway(p, 7, 1, 11, false);
        }
        if up.is_open(SOUTH) {
            self.doorway(p, 3, 5, 0, true);
        }
        if up.is_open(EAST) {
            self.doorway(p, 7, 5, 3, false);
            self.fill(p, (5, 4, 2), (6, 4, 5), l);
            self.fill(p, (6, 1, 2), (6, 3, 2), l);
            self.fill(p, (6, 1, 5), (6, 3, 5), l);
        }
        if up.is_open(WEST) {
            self.doorway(p, 0, 5, 3, false);
            self.fill(p, (1, 4, 2), (2, 4, 5), l);
            self.fill(p, (1, 1, 2), (1, 3, 2), l);
            self.fill(p, (1, 1, 5), (1, 3, 5), l);
        }
        if north_up.is_open(NORTH) {
            self.doorway(p, 3, 5, 15, true);
        }
        if north_up.is_open(WEST) {
            self.doorway(p, 0, 5, 11, false);
            self.fill(p, (1, 4, 10), (2, 4, 13), l);
            self.fill(p, (1, 1, 10), (1, 3, 10), l);
            self.fill(p, (1, 1, 13), (1, 3, 13), l);
        }
        if north_up.is_open(EAST) {
            self.doorway(p, 7, 5, 11, false);
            self.fill(p, (5, 4, 10), (6, 4, 13), l);
            self.fill(p, (6, 1, 10), (6, 3, 10), l);
            self.fill(p, (6, 1, 13), (6, 3, 13), l);
        }
    }

    /// Cœur (0x4f79c40) : salle de 2 × 2 × 2 cases autour du bloc d'or.
    fn core(&mut self, p: &Piece) {
        let (g, l, black, lamp, gold) = (
            self.b.gray,
            self.b.light,
            self.b.black,
            self.b.lamp,
            self.b.gold,
        );
        self.replace_water(p, (1, 8, 0), (14, 8, 14), g);
        self.fill(p, (0, 7, 0), (0, 7, 15), l);
        self.fill(p, (15, 7, 0), (15, 7, 15), l);
        self.fill(p, (1, 7, 0), (15, 7, 0), l);
        self.fill(p, (1, 7, 15), (14, 7, 15), l);
        for y in 1..=6 {
            let id = if y & 3 == 2 { g } else { l };
            for x in [0, 15] {
                self.fill(p, (x, y, 0), (x, y, 1), id);
                self.fill(p, (x, y, 6), (x, y, 9), id);
                self.fill(p, (x, y, 14), (x, y, 15), id);
            }
            self.fill(p, (1, y, 0), (1, y, 0), id);
            self.fill(p, (6, y, 0), (9, y, 0), id);
            self.fill(p, (14, y, 0), (14, y, 0), id);
            self.fill(p, (1, y, 15), (14, y, 15), id);
        }
        self.fill(p, (6, 3, 6), (9, 6, 9), black);
        self.fill(p, (7, 4, 7), (8, 5, 8), gold);
        for (x, y, z) in [
            (6, 3, 6),
            (6, 3, 9),
            (9, 3, 6),
            (9, 3, 9),
            (6, 6, 6),
            (6, 6, 9),
            (9, 6, 6),
            (9, 6, 9),
        ] {
            self.set(p, lamp, x, y, z);
        }
        for (a, b) in [
            ((5, 1, 6), (5, 2, 6)),
            ((5, 1, 9), (5, 2, 9)),
            ((10, 1, 6), (10, 2, 6)),
            ((10, 1, 9), (10, 2, 9)),
            ((6, 1, 5), (6, 2, 5)),
            ((9, 1, 5), (9, 2, 5)),
            ((6, 1, 10), (6, 2, 10)),
            ((9, 1, 10), (9, 2, 10)),
            ((5, 2, 5), (5, 6, 5)),
            ((5, 2, 10), (5, 6, 10)),
            ((10, 2, 5), (10, 6, 5)),
            ((10, 2, 10), (10, 6, 10)),
            ((5, 7, 1), (5, 7, 6)),
            ((10, 7, 1), (10, 7, 6)),
            ((5, 7, 9), (5, 7, 14)),
            ((10, 7, 9), (10, 7, 14)),
            ((1, 7, 5), (6, 7, 5)),
            ((1, 7, 10), (6, 7, 10)),
            ((9, 7, 5), (14, 7, 5)),
            ((9, 7, 10), (14, 7, 10)),
            ((2, 1, 2), (2, 1, 3)),
            ((3, 1, 2), (3, 1, 2)),
            ((13, 1, 2), (13, 1, 3)),
            ((12, 1, 2), (12, 1, 2)),
            ((2, 1, 12), (2, 1, 13)),
            ((3, 1, 13), (3, 1, 13)),
            ((13, 1, 12), (13, 1, 13)),
            ((12, 1, 13), (12, 1, 13)),
        ] {
            self.fill(p, a, b, l);
        }
    }

    /// Salle d'une aile (0x4f7a850), décor 0 ou 1.
    fn wing(&mut self, p: &Piece, design: i32) {
        let (l, black, lamp) = (self.b.light, self.b.black, self.b.lamp);
        if design == 0 {
            for i in 0..4 {
                self.fill(p, (10 - i, 3 - i, 20 - i), (12 + i, 3 - i, 20), l);
            }
            for (a, b) in [
                ((7, 0, 6), (15, 0, 16)),
                ((6, 0, 6), (6, 3, 20)),
                ((16, 0, 6), (16, 3, 20)),
                ((7, 1, 7), (7, 1, 20)),
                ((15, 1, 7), (15, 1, 20)),
                ((7, 1, 6), (9, 3, 6)),
                ((13, 1, 6), (15, 3, 6)),
                ((8, 1, 7), (9, 1, 7)),
                ((13, 1, 7), (14, 1, 7)),
                ((9, 0, 5), (13, 0, 5)),
            ] {
                self.fill(p, a, b, l);
            }
            self.fill(p, (10, 0, 7), (12, 0, 7), black);
            self.fill(p, (8, 0, 10), (8, 0, 12), black);
            self.fill(p, (14, 0, 10), (14, 0, 12), black);
            for z in [18, 15, 12, 9] {
                self.set(p, lamp, 6, 3, z);
                self.set(p, lamp, 16, 3, z);
            }
            for (x, y, z) in [
                (10, 0, 10),
                (12, 0, 10),
                (10, 0, 12),
                (12, 0, 12),
                (8, 3, 6),
                (14, 3, 6),
            ] {
                self.set(p, lamp, x, y, z);
            }
            for (x, z) in [(4, 4), (18, 4), (4, 18), (18, 18)] {
                self.set(p, l, x, 2, z);
                self.set(p, lamp, x, 1, z);
                self.set(p, l, x, 0, z);
            }
            self.set(p, l, 9, 7, 20);
            self.set(p, l, 13, 7, 20);
            self.fill(p, (6, 0, 21), (7, 4, 21), l);
            self.fill(p, (15, 0, 21), (16, 4, 21), l);
        } else if design == 1 {
            self.fill(p, (9, 3, 18), (13, 3, 20), l);
            self.fill(p, (9, 0, 18), (9, 2, 18), l);
            self.fill(p, (13, 0, 18), (13, 2, 18), l);
            for x in [9, 13] {
                self.set(p, l, x, 6, 20);
                self.set(p, lamp, x, 5, 20);
                self.set(p, l, x, 4, 20);
            }
            self.fill(p, (7, 3, 7), (15, 3, 14), l);
            for x in [10, 12] {
                self.fill(p, (x, 0, 10), (x, 6, 10), l);
                self.fill(p, (x, 0, 12), (x, 6, 12), l);
                for (y, z) in [(0, 10), (0, 12), (4, 10), (4, 12)] {
                    self.set(p, lamp, x, y, z);
                }
            }
            for (x, z) in [(8, 7), (8, 14), (14, 7), (14, 14)] {
                self.fill(p, (x, 0, z), (x, 2, z), l);
            }
            self.fill(p, (8, 3, 8), (8, 3, 13), black);
            self.fill(p, (14, 3, 8), (14, 3, 13), black);
        }
    }

    /// Penthouse (0x4f7b8b0).
    fn penthouse(&mut self, p: &Piece) {
        let (g, l, black, lamp) = (self.b.gray, self.b.light, self.b.black, self.b.lamp);
        self.fill(p, (2, -1, 2), (11, -1, 11), l);
        self.fill(p, (0, -1, 0), (1, -1, 11), g);
        self.fill(p, (12, -1, 0), (13, -1, 11), g);
        self.fill(p, (2, -1, 0), (11, -1, 1), g);
        self.fill(p, (2, -1, 12), (11, -1, 13), g);
        self.fill(p, (0, 0, 0), (0, 0, 13), l);
        self.fill(p, (13, 0, 0), (13, 0, 13), l);
        self.fill(p, (1, 0, 0), (12, 0, 0), l);
        self.fill(p, (1, 0, 13), (12, 0, 13), l);
        for i in [2, 5, 8, 11] {
            self.set(p, lamp, 0, 0, i);
            self.set(p, lamp, 13, 0, i);
            self.set(p, lamp, i, 0, 0);
        }
        self.fill(p, (2, 0, 3), (4, 0, 9), l);
        self.fill(p, (9, 0, 3), (11, 0, 9), l);
        self.fill(p, (4, 0, 9), (9, 0, 11), l);
        for (x, z) in [(5, 8), (8, 8), (10, 10), (3, 10)] {
            self.set(p, l, x, 0, z);
        }
        self.fill(p, (3, 0, 3), (3, 0, 7), black);
        self.fill(p, (10, 0, 3), (10, 0, 7), black);
        self.fill(p, (6, 0, 10), (7, 0, 10), black);
        for (x, z) in [
            (3, 2),
            (3, 5),
            (3, 8),
            (10, 2),
            (10, 5),
            (10, 8),
            (5, 10),
            (8, 10),
        ] {
            self.fill(p, (x, 0, z), (x, 2, z), l);
        }
        self.fill(p, (6, -1, 7), (7, -1, 8), black);
        self.water_box(p, (6, -1, 3), (7, -1, 4));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::worldgen::noise_chunk::GRID_LEN;

    const SEED: u64 = 4_817_747_595_384_169_343;

    fn gold_corner(m: &Monument) -> (i32, i32, i32) {
        let core = m
            .pieces
            .iter()
            .find(|p| p.kind == Kind::Core)
            .expect("cœur");
        let (ax, az) = (core.wx(7, 7), core.wz(7, 7));
        let (bx, bz) = (core.wx(8, 8), core.wz(8, 8));
        (ax.min(bx), core.bb.y0 + 4, az.min(bz))
    }

    /// Monuments des chunks (-8, -51) et (67, 8), relevés sur BDS 1.26.66.1 : orientation, boîte du bâtiment
    /// (étendue de la prismarine relevée) et place du bloc d'or du cœur.
    #[test]
    fn monuments_match_bds() {
        let a = create(SEED, -8, -51);
        assert_eq!(a.building.facing, EAST);
        let bb = &a.building.bb;
        assert_eq!((bb.x0, bb.z0, bb.x1, bb.z1), (-149, -837, -92, -780));
        assert_eq!(gold_corner(&a), (-104, 43, -797));
        let b = create(SEED, 67, 8);
        assert_eq!(b.building.facing, SOUTH);
        let bb = &b.building.bb;
        assert_eq!((bb.x0, bb.z0, bb.x1, bb.z1), (1051, 107, 1108, 164));
        assert_eq!(gold_corner(&b), (1075, 43, 152));
        for m in [&a, &b] {
            assert!(m.rooms.iter().filter(|r| r.index < 75).all(|r| r.claimed));
        }
    }

    /// Gardiens anciens du monument du chunk (67, 8) : un par aile et un au penthouse, chacun créé par un seul
    /// chunk. BDS 1.26.66.1 les a au même endroit à un ou deux blocs près pour le penthouse et la seconde aile
    /// (les gardiens nagent et se posent au fond), à 11 blocs pour la première.
    #[test]
    fn elders_follow_bds() {
        let monument = create(SEED, 67, 8);
        let mut found = Vec::new();
        for cx in 63..=71 {
            for cz in 4..=12 {
                let mut grid = vec![0u32; GRID_LEN];
                let mut canvas = Canvas::new(&mut grid, SEED, cx, cz);
                elders(&mut canvas, &monument);
                found.extend(canvas.mobs.into_iter().map(|m| m.position));
            }
        }
        found.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(
            found,
            vec![
                [1058.5, 41.0, 114.5],
                [1079.5, 53.0, 132.5],
                [1101.5, 41.0, 114.5]
            ]
        );
    }

    /// Le pilier central des salles simples dépend du générateur du chunk posé : la salle 56 du second monument
    /// l'a dans le chunk (66, 8) et pas dans (67, 8), la salle 51 dans aucun des deux (relevé de BDS).
    #[test]
    fn simple_room_pillars_follow_chunk_random() {
        let seeds = ChunkSeeds::new(SEED);
        let gray = block("minecraft:prismarine");
        for ((cx, cz), (x, z_room56, z_room51), expected) in [
            ((66, 8), (1071, 140, 132), (true, false)),
            ((67, 8), (1072, 140, 132), (false, false)),
        ] {
            let mut grid = vec![BLOCKS.water; GRID_LEN];
            let mut canvas = Canvas::new(&mut grid, SEED, cx, cz);
            build(&mut canvas, &seeds, &[(67, 8)]);
            let pillar = |z| canvas.get(x, 49, z) == Some(gray);
            assert_eq!(
                (pillar(z_room56), pillar(z_room51)),
                expected,
                "chunk {cx},{cz}"
            );
        }
    }
}

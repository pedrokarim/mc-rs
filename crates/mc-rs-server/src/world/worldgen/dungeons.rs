//! Donjons de Bedrock, posés comme BDS 1.26 (`MonsterRoomFeature`).
//!
//! Fonctions de BDS portées (Linux 1.26.52.3, adresses ELF) :
//!
//! - `OverworldGenerator::postProcess` (0x517cd10), juste après le lac de lave et avec le même générateur
//!   ([`super::lakes::random_after_lake`]). Sur un monde neuf (test de version du lac d'eau faux), 4 essais
//!   profonds en `(16 cx + 8 + nextInt(16), nextInt(58) − 58, 16 cz + 8 + nextInt(16))`, puis 10 essais en
//!   `(…, nextInt(320), …)`, 320 étant la hauteur rendue par le générateur (0x5187580). Un monde plus ancien
//!   ferait 8 essais du second type.
//! - `MonsterRoomFeature::place` (0x51d8680) : demi-côtés `nextInt(2) + 2` en x puis en z. Refus si une case du
//!   sol ou du plafond n'est pas solide, ou si le nombre d'ouvertures (air sur deux de haut au niveau du sol,
//!   dans les murs) n'est pas de 1 à 5. Ensuite, x croissant, y du haut vers le sol, z croissant : l'intérieur
//!   devient de l'air ; une case du mur ou du sol devient de l'air si celle du dessous n'est pas solide, sinon,
//!   si elle est solide, de la `minecraft:mossy_cobblestone` au sol trois fois sur quatre (`nextInt(4) != 0`) et
//!   de la `minecraft:cobblestone` ailleurs. Deux coffres au plus, trois essais chacun (`nextInt(2 hz + 1) − hz`
//!   en z, puis `nextInt(2 hx + 1) − hx` en x) : gardé sur de l'air qui touche exactement un bloc solide de côté,
//!   tourné à l'opposé, table `simple_dungeon` et graine `nextInt()`. Enfin le générateur au centre :
//!   squelette, zombie, zombie ou araignée (`nextInt(4)`, table 0x14e2250).
//!
//! Les 7 générateurs de donjons relevés sur BDS (graine 4817747595384169343) tombent sur un essai de leur
//! chunk avec ces tirages : un essai refusé en consomme cinq. mc-rs les pose tous les 7 à l'identique (position,
//! monstre, coffres). Deux d'entre eux, (−204, 19) et (−195, −93), s'ouvrent sur une grotte en nouilles, que mc-rs
//! ne creusait pas tant qu'il interpolait toute la densité finale au lieu des seuls nœuds `interpolated`
//! (`noise_chunk.rs`) : la salle y était refusée faute d'ouverture.
//!
//! Un donjon déborde sur les chunks voisins (boîte de `16 cx + 4` à `16 cx + 27`) : chaque chunk rejoue les
//! donjons des chunks sources `(cx − 1, cz − 1)` à `(cx, cz)` et ne garde que ses propres blocs. Les donjons
//! d'un chunk source sont décidés sur le terrain avant features des quatre chunks que leurs boîtes touchent
//! (`noise_chunk::terrain_grid`), avec leurs structures, que BDS pose avant les donjons : le donjon (−88, −184)
//! s'ouvre sur un couloir de mine. Ils sont les mêmes quel que soit le chunk qui les demande. Coût mesuré sur
//! 8 × 8 chunks générés à la suite : 7,4 s sans les donjons, 10,0 s avec (terrain des chunks du bord calculé en
//! plus, structures posées deux fois) ; le terrain d'un voisin est gardé pour sa propre génération.
//!
//! shortcut: BDS décide sur le monde tel qu'il est à son `postProcess` (lac du chunk posé, features des voisins
//! déjà traités) ; mc-rs sur le terrain avant features. Aucun des 7 donjons relevés n'en dépend ; à reprendre si
//! un donjon relevé sur BDS manque chez mc-rs (ou l'inverse) près d'un lac ou d'une autre feature.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use super::fifo_cache::FifoCache;
use super::noise_chunk::{grid_index, terrain_grid, MAX_Y, MIN_Y};
use crate::block::physics;
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::block_registry::BLOCKS;
use crate::world::worldgen::bedrock_random::BedrockRandom;

/// Essais profonds puis ordinaires d'un chunk source.
const DEEP_TRIES: usize = 4;
const TRIES: usize = 10;
/// Hauteur rendue par le générateur moderne (0x5187580) : borne des essais ordinaires.
const GENERATOR_HEIGHT: i32 = 320;
/// Monstres du générateur (table 0x14e2250 : types 0x22, 0x20, 0x20, 0x23).
const MOBS: [&str; 4] = [
    "minecraft:skeleton",
    "minecraft:zombie",
    "minecraft:zombie",
    "minecraft:spider",
];
const LOOT: &str = "minecraft:simple_dungeon";

/// Ce que les tests de `MonsterRoomFeature` lisent d'une case.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cell {
    Air,
    Solid,
    Other,
}

fn classify(block: u32) -> Cell {
    if block == BLOCKS.air {
        Cell::Air
    } else if physics::is_material_solid(block) || BLOCKS.name_for(block) == Some("minecraft:chest")
    {
        // Le matériau du coffre (bois) est solide pour `MonsterRoomFeature`, pas pour `isSolid` du bloc : un coffre
        // déjà posé compte comme mur pour le second (relevé : les coffres de BDS en (−1387, −52, −2931) et
        // (−1384, −52, −2932) ne sortent qu'ainsi).
        Cell::Solid
    } else {
        Cell::Other
    }
}

/// Cases d'un chunk avant features, classées, quatre par octet : 24 Ko par chunk, de quoi en garder assez pour
/// toute une vue ([`TERRAIN_CAPACITY`]).
#[derive(Clone)]
struct CellGrid(Arc<[u8]>);

/// [`classify`] de chaque état de la palette : un chunk en classe près de 100 000.
static CELL_OF_STATE: LazyLock<Box<[u8]>> = LazyLock::new(|| {
    (0..crate::block::state::state_count())
        .map(|id| classify(id) as u8)
        .collect()
});

impl CellGrid {
    fn of(grid: &[u32]) -> Self {
        let table = &*CELL_OF_STATE;
        let mut packed = vec![0u8; grid.len().div_ceil(4)];
        for (i, &block) in grid.iter().enumerate() {
            let cell = match table.get(block as usize) {
                Some(&cell) => cell,
                None => classify(block) as u8,
            };
            packed[i / 4] |= cell << ((i % 4) * 2);
        }
        Self(packed.into())
    }

    fn get(&self, i: usize) -> Cell {
        match (self.0[i / 4] >> ((i % 4) * 2)) & 3 {
            0 => Cell::Air,
            1 => Cell::Solid,
            _ => Cell::Other,
        }
    }
}

/// Cache par graine et chunk.
type Cache<T> = LazyLock<Mutex<FifoCache<(u64, i32, i32), T>>>;

/// Terrains des chunks lus par les donjons : celui de chaque chunk généré, et celui des voisins pas encore
/// générés qu'un donjon a lus. Les chunks d'une vue de distance 16 et leur bord y tiennent (environ 25 Mo).
static TERRAIN: Cache<CellGrid> = LazyLock::new(|| Mutex::new(FifoCache::new(TERRAIN_CAPACITY)));
const TERRAIN_CAPACITY: usize = 1024;

/// Garde le terrain avant features du chunk `(cx, cz)` qui vient d'être calculé, avec ses structures, pour les
/// donjons de ce chunk et de ses voisins.
pub(super) fn remember_terrain(seed: u64, cx: i32, cz: i32, grid: &[u32]) {
    if TERRAIN.lock().unwrap().contains_key(&(seed, cx, cz)) {
        return;
    }
    insert_terrain(seed, cx, cz, with_structures(seed, cx, cz, grid.into()));
}

/// Cases du terrain `grid` du chunk `(cx, cz)` une fois ses structures posées : BDS pose les structures avant les
/// donjons, et un donjon peut s'ouvrir sur une mine ou une chambre d'épreuves.
fn with_structures(seed: u64, cx: i32, cz: i32, mut grid: Box<[u32]>) -> CellGrid {
    super::structures::generate::place_structures(&mut grid, seed, cx, cz);
    CellGrid::of(&grid)
}

fn insert_terrain(seed: u64, cx: i32, cz: i32, cells: CellGrid) {
    TERRAIN.lock().unwrap().insert((seed, cx, cz), cells);
}

fn terrain(seed: u64, cx: i32, cz: i32) -> CellGrid {
    if let Some(cells) = TERRAIN.lock().unwrap().get(&(seed, cx, cz)) {
        return cells.clone();
    }
    let cells = with_structures(seed, cx, cz, terrain_grid(seed, cx, cz));
    insert_terrain(seed, cx, cz, cells.clone());
    cells
}

/// Monde vu par les donjons d'un chunk source : terrain avant features, plus les blocs déjà posés par ses
/// donjons précédents.
struct View {
    seed: u64,
    chunks: HashMap<(i32, i32), CellGrid>,
    edits: HashMap<(i32, i32, i32), Cell>,
}

impl View {
    fn get(&mut self, x: i32, y: i32, z: i32) -> Cell {
        if !(MIN_Y..MAX_Y).contains(&y) {
            return Cell::Air;
        }
        if let Some(cell) = self.edits.get(&(x, y, z)) {
            return *cell;
        }
        let seed = self.seed;
        let chunk = self
            .chunks
            .entry((x >> 4, z >> 4))
            .or_insert_with(|| terrain(seed, x >> 4, z >> 4));
        chunk.get(grid_index((x & 15) as usize, y, (z & 15) as usize))
    }

    fn solid(&mut self, x: i32, y: i32, z: i32) -> bool {
        self.get(x, y, z) == Cell::Solid
    }

    fn air(&mut self, x: i32, y: i32, z: i32) -> bool {
        self.get(x, y, z) == Cell::Air
    }
}

/// Blocs et block entities des donjons d'un chunk source, dans l'ordre de pose.
#[derive(Default)]
struct Dungeons {
    blocks: Vec<((i32, i32, i32), u32)>,
    entities: Vec<BlockEntity>,
}

impl Dungeons {
    fn set(&mut self, view: &mut View, (x, y, z): (i32, i32, i32), block: u32) {
        if !(MIN_Y..MAX_Y).contains(&y) {
            return;
        }
        view.edits.insert((x, y, z), classify(block));
        self.blocks.push(((x, y, z), block));
    }
}

static PLANS: Cache<Arc<Dungeons>> = LazyLock::new(|| Mutex::new(FifoCache::new(PLAN_CAPACITY)));
const PLAN_CAPACITY: usize = 1024;

/// Pose dans `grid` (chunk `(chunk_x, chunk_z)`) les blocs des donjons qui le touchent et rend leurs block
/// entities (coffres, générateurs) qui y tombent, avec les cases changées.
pub(super) fn place(
    grid: &mut [u32],
    seed: u64,
    chunk_x: i32,
    chunk_z: i32,
) -> (Vec<BlockEntity>, std::collections::HashSet<[i32; 3]>) {
    let mut entities = Vec::new();
    let mut carved = std::collections::HashSet::new();
    for ox in chunk_x - 1..=chunk_x {
        for oz in chunk_z - 1..=chunk_z {
            let dungeons = decided(seed, ox, oz);
            for &((x, y, z), block) in &dungeons.blocks {
                if x >> 4 == chunk_x && z >> 4 == chunk_z {
                    grid[grid_index((x & 15) as usize, y, (z & 15) as usize)] = block;
                    carved.insert([x, y, z]);
                }
            }
            entities.extend(
                dungeons
                    .entities
                    .iter()
                    .filter(|be| be.position[0] >> 4 == chunk_x && be.position[2] >> 4 == chunk_z)
                    .cloned(),
            );
        }
    }
    (entities, carved)
}

fn decided(seed: u64, ox: i32, oz: i32) -> Arc<Dungeons> {
    if let Some(plan) = PLANS.lock().unwrap().get(&(seed, ox, oz)) {
        return plan.clone();
    }
    let plan = Arc::new(plan(seed, ox, oz));
    PLANS.lock().unwrap().insert((seed, ox, oz), plan.clone());
    plan
}

/// Les 14 essais du chunk source `(ox, oz)`.
fn plan(seed: u64, ox: i32, oz: i32) -> Dungeons {
    let mut rng = super::lakes::random_after_lake(seed, ox, oz);
    let mut view = View {
        seed,
        chunks: HashMap::new(),
        edits: HashMap::new(),
    };
    let mut out = Dungeons::default();
    for i in 0..DEEP_TRIES + TRIES {
        let x = ox * 16 + 8 + rng.next_int(16);
        let y = if i < DEEP_TRIES {
            rng.next_int(-(MIN_Y + 6)) + MIN_Y + 6
        } else {
            rng.next_int(GENERATOR_HEIGHT)
        };
        let z = oz * 16 + 8 + rng.next_int(16);
        room(&mut view, &mut rng, &mut out, (x, y, z));
    }
    out
}

/// `MonsterRoomFeature::place` (0x51d8680) en `(x0, y0, z0)`.
fn room(
    view: &mut View,
    rng: &mut BedrockRandom,
    out: &mut Dungeons,
    (x0, y0, z0): (i32, i32, i32),
) {
    let hx = rng.next_int(2) + 2;
    let hz = rng.next_int(2) + 2;
    let (xa, xb, za, zb) = (x0 - hx - 1, x0 + hx + 1, z0 - hz - 1, z0 + hz + 1);
    let mut openings = 0;
    for x in xa..=xb {
        for y in y0 - 1..=y0 + 4 {
            for z in za..=zb {
                if (y == y0 - 1 || y == y0 + 4) && !view.solid(x, y, z) {
                    return;
                }
                if (x == xa || x == xb || z == za || z == zb)
                    && y == y0
                    && view.air(x, y, z)
                    && view.air(x, y + 1, z)
                {
                    openings += 1;
                }
            }
        }
    }
    if !(1..=5).contains(&openings) {
        return;
    }
    let (cobble, mossy) = (
        BLOCKS.get("minecraft:cobblestone"),
        BLOCKS.get("minecraft:mossy_cobblestone"),
    );
    for x in xa..=xb {
        for y in (y0 - 1..=y0 + 3).rev() {
            for z in za..=zb {
                let wall = x == xa || x == xb || z == za || z == zb || y == y0 - 1;
                if !wall || (y >= MIN_Y && !view.solid(x, y - 1, z)) {
                    out.set(view, (x, y, z), BLOCKS.air);
                } else if view.solid(x, y, z) {
                    let block = if y == y0 - 1 && rng.next_int(4) != 0 {
                        mossy
                    } else {
                        cobble
                    };
                    out.set(view, (x, y, z), block);
                }
            }
        }
    }
    for _ in 0..2 {
        for _ in 0..3 {
            let dz = rng.next_int(2 * hz + 1) - hz;
            let dx = rng.next_int(2 * hx + 1) - hx;
            let (x, z) = (x0 + dx, z0 + dz);
            if !view.air(x, y0, z) {
                continue;
            }
            let walls = [(x - 1, z), (x + 1, z), (x, z - 1), (x, z + 1)]
                .into_iter()
                .filter(|&(wx, wz)| view.solid(wx, y0, wz))
                .count();
            if walls != 1 {
                continue;
            }
            let facing = chest_facing(dx, dz, |wx, wz| !view.air(wx, y0, wz), (x, z));
            out.set(view, (x, y0, z), chest_block(facing));
            let mut be = BlockEntity::new(BlockEntityKind::Chest, [x, y0, z]);
            let seed = rng.next_int_unbounded() as u32;
            super::structures::place::fill_loot(&mut be, LOOT, seed);
            out.entities.retain(|b| b.position != be.position);
            out.entities.push(be);
            break;
        }
    }
    out.set(view, (x0, y0, z0), BLOCKS.get("minecraft:mob_spawner"));
    let mob = MOBS[rng.next_int(4) as usize];
    out.entities.retain(|b| b.position != [x0, y0, z0]);
    out.entities
        .push(BlockEntity::new_spawner([x0, y0, z0], mob));
}

/// Coffre tourné vers `facing` (0 sud, 1 ouest, 2 nord, 3 est).
fn chest_block(facing: u8) -> u32 {
    let direction = ["south", "west", "north", "east"][facing as usize];
    crate::world::block_state_lookup::resolve(&format!(
        "chest[minecraft:cardinal_direction={direction}]"
    ))
    .unwrap_or(BLOCKS.air)
}

/// Orientation du coffre (0x51d8680) pour le décalage `(dx, dz)` depuis le centre, `occupied` disant si une case
/// voisine `(x, z)` n'est pas de l'air : 0 sud, 1 ouest, 2 nord, 3 est (`minecraft:cardinal_direction`), à
/// l'opposé du mur touché, le côté nord ou sud testé d'abord.
fn chest_facing(
    dx: i32,
    dz: i32,
    mut occupied: impl FnMut(i32, i32) -> bool,
    (x, z): (i32, i32),
) -> u8 {
    let mut north = false;
    if dz < 0 {
        if occupied(x, z - 1) {
            return 0;
        }
        north = true;
    } else if dz > 0 && occupied(x, z + 1) {
        return 2;
    }
    let by_z = if dz > 0 { 2 } else { 0 };
    match dx.signum() {
        -1 => {
            if occupied(x - 1, z) {
                3
            } else if north || dz > 0 {
                by_z
            } else {
                3
            }
        }
        0 => {
            if !north && dz <= 0 {
                2
            } else {
                by_z
            }
        }
        _ => {
            if occupied(x + 1, z) || (!north && dz <= 0) {
                1
            } else {
                by_z
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: u64 = 4_817_747_595_384_169_343;

    /// Générateurs des donjons relevés sur BDS 1.26.66.1 (graine 4817747595384169343) : chunk source, position
    /// et monstre. Chacun est le premier donjon posé par son chunk. Deux autres ne sortent pas chez mc-rs, refusés
    /// sur le terrain avant features (raccourci du module) : (−204, 19) en (−3251, −50, 319) et (−195, −93) en
    /// (−3101, −4, −1473), deux zombies.
    #[test]
    fn dungeons_match_bds() {
        let expected = [
            ((4, 5), [78, 58, 91], "minecraft:zombie"),
            ((5, -2), [97, -24, -12], "minecraft:spider"),
            ((-193, -90), [-3076, -11, -1417], "minecraft:spider"),
            ((-194, -88), [-3088, -46, -1400], "minecraft:spider"),
            ((-88, -184), [-1385, -52, -2930], "minecraft:skeleton"),
            // Ouverts par une grotte en nouilles : demandent les nœuds `interpolated` du NoiseChunk.
            ((-204, 19), [-3251, -50, 319], "minecraft:zombie"),
            ((-195, -93), [-3101, -4, -1473], "minecraft:zombie"),
        ];
        let mut missing = Vec::new();
        for ((ox, oz), position, mob) in expected {
            let dungeons = plan(SEED, ox, oz);
            let spawners: Vec<_> = dungeons
                .entities
                .iter()
                .filter(|be| be.kind == BlockEntityKind::MobSpawner)
                .map(|be| (be.position, be.spawn_entity.clone().unwrap_or_default()))
                .collect();
            println!("({ox}, {oz}) : {spawners:?}");
            if spawners.first() != Some(&(position, mob.to_string())) {
                missing.push((ox, oz));
            }
        }
        assert!(
            missing.is_empty(),
            "donjons différents de BDS : {missing:?}"
        );
        // Coffres du donjon (−88, −184), tels que BDS les a posés.
        let chests: Vec<_> = plan(SEED, -88, -184)
            .entities
            .iter()
            .filter(|be| be.kind == BlockEntityKind::Chest)
            .map(|be| be.position)
            .collect();
        assert_eq!(chests, [[-1384, -52, -2932], [-1387, -52, -2931]]);
    }
}

#[cfg(test)]
mod timing {
    use super::*;

    #[test]
    #[ignore]
    fn time_dungeon_parts() {
        let seed = 4_817_747_595_384_169_343;
        let t = std::time::Instant::now();
        for i in 0..5 {
            let _ = terrain_grid(seed, 300 + i, 300);
        }
        println!("terrain_grid : {:?} par chunk", t.elapsed() / 5);
        let t = std::time::Instant::now();
        for i in 0..5 {
            let _ = plan(seed, 400 + i, 400);
        }
        println!("plan : {:?} par chunk source", t.elapsed() / 5);
        let t = std::time::Instant::now();
        for i in 0..5 {
            let _ = super::super::lakes::random_after_lake(seed, 500 + i, 500);
        }
        println!("random_after_lake : {:?}", t.elapsed() / 5);
    }
}

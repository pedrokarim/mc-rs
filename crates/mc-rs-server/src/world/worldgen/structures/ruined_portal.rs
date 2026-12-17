//! Portails en ruine de l'overworld (`RuinedPortalFeature` et `RuinedPortalPiece` de BDS 1.26.52.3, Linux :
//! création de la pièce 0x4e87be0, `postProcess` 0x4e88070).
//!
//! Le départ lit le biome au centre du chunk candidat, à la surface préliminaire de son coin (`0x4e87be0`).
//! La pièce est posée en entier pendant le `postProcess` du chunk candidat, avec le générateur de ce chunk,
//! dans cet ordre de tirages :
//!
//! 1. `f1 = nextFloat()` (souterrain si `f1 < 0,5`), rotation `nextInt(4)`, `f2 = nextFloat()` (miroir
//!    nord-sud si `f2 >= 0,5`), puis le gabarit : `nextFloat() >= 0,05` donne `portal_{nextInt(10) + 1}`,
//!    sinon `giant_portal_{nextInt(3) + 1}` ;
//! 2. la hauteur : surface du centre moins 1 ; dans le désert à moitié enfoui
//!    (`surface - hauteur du gabarit + nextInt(6)`) ; sous terre `nextInt` entre `-49` (70 dans les biomes
//!    de montagne) et `surface - hauteur - 2`. La boîte descend ensuite jusqu'à ce que trois de ses quatre
//!    coins du bas reposent sur un bloc solide ;
//! 3. le netherrack en losange autour du centre (rayon 14, probabilités dégressives, 5 % de magma) et ses
//!    coulures vers le bas ;
//! 4. la poche d'air (gabarit posé avec son air) : toujours sous terre, une fois sur deux hors du désert ;
//!    noyée (un coin de la boîte dans l'eau), elle est remplie d'eau ;
//! 5. le gabarit, puis les coulures sous le netherrack du fond, puis le vieillissement de **tous** les blocs de
//!    la boîte (terrain compris, coordonnée x d'abord, puis y, puis z) : pierre et briques de pierre en
//!    briques fêlées ou moussues et en escaliers, escaliers en dalles, dalles et murets moussus, netherrack en
//!    magma, obsidienne en obsidienne pleureuse, lave en magma, or en air ou en lave.
//!
//! BDS lit et écrit les chunks voisins pendant ce `postProcess` : le portail dépend du terrain de jusqu'à
//! 4 × 4 chunks. mc-rs le calcule donc une fois sur ces chunks régénérés (sans les portails, pour ne pas
//! boucler), le garde en cache et chaque chunk n'en recopie que sa part. BDS pose le portail avant les arbres,
//! la végétation et les coraux, mc-rs après : le calcul lit la décoration comme de l'air (voir
//! [`undecorated`]) et la végétation restée sur le portail est retirée.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use super::canvas::{undecorated, Canvas};
use super::place::fill_loot;
use super::template::{self, Rotation, Template, BLOCK_TABLE};
use crate::block::physics;
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::block_registry::BLOCKS;
use crate::world::block_state_lookup;
use crate::world::dimension_grid::DimGrid;
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};
use crate::world::worldgen::noise_chunk::{grid_index, BiomeProbe, MAX_Y, MIN_Y};

/// Chunks au plus entre le chunk candidat et un bloc du portail : le netherrack s'étend à 14 blocs du centre,
/// lui-même à 8 blocs au plus du coin du chunk.
pub(super) const REACH: i32 = 2;

/// Niveau de la mer de la dimension (champ `+0xac` de la dimension chez BDS) : la plage des portails
/// souterrains des biomes de montagne commence 7 blocs au-dessus.
const SEA_LEVEL: i32 = 63;

/// Probabilité de netherrack selon la distance de Manhattan au centre (plus le décalage tiré), BDS 0x1623cb8.
const SPREAD: [f32; 14] = [
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.9, 0.9, 0.8, 0.7, 0.6, 0.4, 0.2,
];

/// Blocs pleins vieillis comme de la pierre (listes de BDS 0xf429840 et 0xf4295e0, puis les comparaisons
/// isolées à `oak_double_slab` et `stone`).
const FULL_STONE: [&str; 14] = [
    "stone_bricks",
    "mossy_stone_bricks",
    "cracked_stone_bricks",
    "chiseled_stone_bricks",
    "smooth_stone_double_slab",
    "sandstone_double_slab",
    "petrified_oak_double_slab",
    "cobblestone_double_slab",
    "brick_double_slab",
    "stone_brick_double_slab",
    "quartz_double_slab",
    "nether_brick_double_slab",
    "oak_double_slab",
    "stone",
];

/// Dalles qui peuvent devenir moussues (liste de BDS 0xf4294c8, puis `oak_slab`).
const SLABS: [&str; 9] = [
    "smooth_stone_slab",
    "sandstone_slab",
    "petrified_oak_slab",
    "cobblestone_slab",
    "brick_slab",
    "stone_brick_slab",
    "quartz_slab",
    "nether_brick_slab",
    "oak_slab",
];

/// Murets qui peuvent devenir moussus (liste de BDS 0xf429a20).
const WALLS: [&str; 14] = [
    "cobblestone_wall",
    "mossy_cobblestone_wall",
    "granite_wall",
    "diorite_wall",
    "andesite_wall",
    "sandstone_wall",
    "brick_wall",
    "stone_brick_wall",
    "mossy_stone_brick_wall",
    "nether_brick_wall",
    "end_stone_brick_wall",
    "prismarine_wall",
    "red_sandstone_wall",
    "red_nether_brick_wall",
];

/// Briques des blocs pleins vieillis dans le Nether, autres que la pierre et les briques sculptées (champs `+0x78`
/// et `+0x80` de la pièce de BDS, tirés par `nextInt(3)` avec les escaliers de briques de pierre noire polie). Ordre
/// mesuré : sur le portail du chunk (37, 3) de la suite `structures`, les trois issues tombent aux mêmes cases que
/// chez BDS.
const NETHER_BRICKS: [&str; 2] = [
    "polished_blackstone_bricks",
    "cracked_polished_blackstone_bricks",
];

/// Étiquettes de biome de Bedrock lues par le portail (entrées 0, 2, 3, 5, 8, 17 et 18 de la table des
/// étiquettes connues de BDS, dans l'ordre de leur création en 0xc8b5274 : `ocean`, `desert`, `jungle`,
/// `extreme_hills`, `swamp`, `ice`, `mountain`), d'après les biomes de `bedrock-samples`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Tags {
    ocean: bool,
    desert: bool,
    jungle: bool,
    swamp: bool,
    ice: bool,
    /// `extreme_hills` ou `mountain`.
    mountain: bool,
}

/// Étiquettes du biome Bedrock qui correspond au biome Java `name` du générateur.
fn tags(name: &str) -> Tags {
    Tags {
        ocean: name.ends_with("ocean"),
        desert: name == "desert",
        jungle: matches!(name, "jungle" | "bamboo_jungle" | "sparse_jungle"),
        swamp: name == "swamp",
        ice: name == "snowy_plains",
        mountain: matches!(
            name,
            "windswept_hills" | "windswept_gravelly_hills" | "windswept_forest"
        ),
    }
}

thread_local! {
    /// Vrai pendant la régénération d'un chunk voisin pour un portail : ce chunk-là ne pose pas de portail.
    static IN_VIEW: Cell<bool> = const { Cell::new(false) };
}

/// Dimension d'un portail. BDS 1.26.52.3 (Windows, pièce 0x14835d070) suit le même code dans les deux, avec des
/// branches pour la dimension 1 : hauteur, poche d'air, mousse et blocs vieillis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Dimension {
    Overworld,
    Nether,
}

impl Dimension {
    /// Hauteurs du monde de la dimension (borne basse incluse, borne haute exclue).
    fn heights(self) -> (i32, i32) {
        match self {
            Self::Overworld => (MIN_Y, MAX_Y),
            Self::Nether => (0, crate::world::nether_terrain::HEIGHT),
        }
    }
}

/// Chunk du monde lu par un portail.
enum Terrain {
    Overworld(Box<[u32]>),
    Nether(DimGrid),
}

impl Terrain {
    fn get(&self, x: i32, y: i32, z: i32) -> u32 {
        match self {
            Self::Overworld(g) => g[grid_index((x & 15) as usize, y, (z & 15) as usize)],
            Self::Nether(g) => g.get_world(x, y, z),
        }
    }
}

/// Blocs du monde lus et écrits par un portail : chunks régénérés à la demande.
struct View {
    seed: u64,
    dimension: Dimension,
    chunks: HashMap<(i32, i32), Terrain>,
    /// Blocs posés par le portail, dans l'ordre de pose (une même case peut revenir).
    placed: Vec<((i32, i32, i32), u32)>,
    block_entities: Vec<BlockEntity>,
}

impl View {
    fn new(seed: u64, dimension: Dimension) -> Self {
        Self {
            seed,
            dimension,
            chunks: HashMap::new(),
            placed: Vec::new(),
            block_entities: Vec::new(),
        }
    }

    fn terrain(&mut self, cx: i32, cz: i32) -> &mut Terrain {
        let (seed, dimension) = (self.seed, self.dimension);
        self.chunks
            .entry((cx, cz))
            .or_insert_with(|| match dimension {
                Dimension::Overworld => {
                    let was = IN_VIEW.with(|v| v.replace(true));
                    let mut grid = super::super::noise_chunk::generate_chunk_grid(cx, cz, seed).0;
                    IN_VIEW.with(|v| v.set(was));
                    let mut known: HashMap<u32, u32> = HashMap::new();
                    for b in grid.iter_mut() {
                        *b = *known.entry(*b).or_insert_with(|| undecorated(*b));
                    }
                    Terrain::Overworld(grid)
                }
                // shortcut: terrain brut du Nether (relief, surfaces, grottes), sans forteresses, bastions ni
                // décoration. Sur le portail du chunk (9, 1) de la suite `structures` (65 % des blocs), BDS ne pose
                // pas le netherrack sur le fond de la mer de lave là où mc-rs le pose, cause non relevée (sans
                // doute la décoration du plafond des chunks voisins, déjà posée chez BDS, qui change la hauteur
                // lue) ; à reprendre en relevant ces colonnes entières sur BDS.
                Dimension::Nether => Terrain::Nether(
                    crate::world::nether_generator::base_chunk(seed, cx, cz)
                        .as_ref()
                        .clone(),
                ),
            })
    }

    fn get(&mut self, x: i32, y: i32, z: i32) -> u32 {
        let (lo, hi) = self.dimension.heights();
        if !(lo..hi).contains(&y) {
            return BLOCKS.air;
        }
        self.terrain(x >> 4, z >> 4).get(x, y, z)
    }

    fn set(&mut self, x: i32, y: i32, z: i32, block: u32) {
        let (lo, hi) = self.dimension.heights();
        if !(lo..hi).contains(&y) {
            return;
        }
        match self.terrain(x >> 4, z >> 4) {
            Terrain::Overworld(g) => {
                g[grid_index((x & 15) as usize, y, (z & 15) as usize)] = block;
            }
            Terrain::Nether(g) => g.set(x, y, z, block),
        }
        self.placed.push(((x, y, z), block));
        self.block_entities.retain(|b| b.position != [x, y, z]);
    }

    /// Case au-dessus du plus haut bloc solide de la colonne, feuillages ignorés, eau comptée si
    /// `with_water` (`BlockSource` vtable + 0x168, appelée par la pièce avec « hors océan et marais »).
    fn height(&mut self, x: i32, z: i32, with_water: bool) -> i32 {
        let (lo, hi) = self.dimension.heights();
        let terrain = self.terrain(x >> 4, z >> 4);
        // Le plafond plein du Nether est passé avant de chercher le sol : sur les portails du Nether relevés sur
        // BDS, le netherrack se pose sous la poche d'air la plus haute de la colonne. La lave ne compte pas comme
        // l'eau. Dans l'Overworld, le haut du monde est de l'air et la boucle ne fait rien.
        let mut y = hi - 1;
        while y >= lo && opaque(terrain.get(x, y, z)) {
            y -= 1;
        }
        while y >= lo {
            let b = terrain.get(x, y, z);
            if (with_water && b == BLOCKS.water) || opaque(b) {
                return y + 1;
            }
            y -= 1;
        }
        lo
    }
}

/// Plante de surface qui ne tient que sur la terre : BDS ne la pose pas sur le portail.
fn is_land_plant(b: u32) -> bool {
    b != BLOCKS.air
        && b != BLOCKS.water
        && b != BLOCKS.lava
        && undecorated(b) == BLOCKS.air
        && !physics::is_solid(b)
        && !matches!(short_name(b), "vine" | "flowing_water" | "flowing_lava")
}

/// Feuillage (matériau `Leaves` de Bedrock, que le portail ne compte jamais comme sol).
fn is_leaves(b: u32) -> bool {
    BLOCKS.name_for(b).is_some_and(|n| n.ends_with("leaves"))
}

/// Bloc solide au sens du matériau de Bedrock, feuillages exclus.
/// shortcut: le drapeau « solide » du matériau de BDS est rendu par « a une boîte de collision », à reprendre
/// si un portail relevé sur BDS se pose sur un bloc sans collision (ou au-dessus d'un bloc qui en a une).
fn opaque(b: u32) -> bool {
    b != BLOCKS.water && b != BLOCKS.lava && !is_leaves(b) && physics::is_solid(b)
}

fn short_name(b: u32) -> &'static str {
    BLOCKS
        .name_for(b)
        .map_or("", |n| n.strip_prefix("minecraft:").unwrap_or(n))
}

fn block(name: &str) -> u32 {
    BLOCKS.get(&format!("minecraft:{name}"))
}

/// Ce qu'un portail a posé : blocs (position, bloc) et block entities.
struct Built {
    blocks: Vec<((i32, i32, i32), u32)>,
    block_entities: Vec<BlockEntity>,
}

type PortalCache = HashMap<(u64, Dimension, i32, i32), Arc<Built>>;
static CACHE: LazyLock<Mutex<PortalCache>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Pose dans le `canvas` la part du portail dont le chunk candidat est `(cx, cz)`.
pub(super) fn build(canvas: &mut Canvas, probe: &BiomeProbe, seeds: &ChunkSeeds, cx: i32, cz: i32) {
    build_in(canvas, Some(probe), seeds, cx, cz);
}

/// Grille des portails du Nether : 25 chunks, écart 10, même sel que l'Overworld et tirage linéaire du MT19937
/// de Bedrock. Relevé sur les réponses de `/execute in nether … locate structure ruined_portal` de BDS 1.26.70.3
/// (49 origines de -1500 à 1500, graine 4817747595384169343) : les 49 chunks rendus sont le candidat de leur
/// région, sans test de biome.
pub(crate) const NETHER_SPREAD: super::placement::Spread =
    super::placement::Spread::linear(25, 10, 40_552_231);

/// Centre du chunk du portail du Nether le plus proche de `(x, z)` par anneaux de régions, comme `/execute in
/// nether … locate structure ruined_portal` de BDS : chaque région a son portail, sans condition de biome.
pub(crate) fn locate_nether(seed: u64, x: i32, z: i32) -> Option<(i32, i32)> {
    let s = NETHER_SPREAD;
    let (orx, orz) = (s.region_of(x >> 4), s.region_of(z >> 4));
    for ring in 0..=super::LOCATE_MAX_RING {
        for rx in orx - ring..=orx + ring {
            for rz in orz - ring..=orz + ring {
                if (rx - orx).abs() != ring && (rz - orz).abs() != ring {
                    continue;
                }
                let (cx, cz) = s.candidate(seed, rx, rz);
                return Some((cx * 16 + 8, cz * 16 + 8));
            }
        }
    }
    None
}

/// Pose dans la grille d'un chunk du Nether la part des portails dont le chunk candidat est à moins de [`REACH`]
/// chunks.
pub(crate) fn place_in_nether_chunk(
    grid: &mut DimGrid,
    cx: i32,
    cz: i32,
    seed: u64,
    block_entities: &mut Vec<BlockEntity>,
) {
    let seeds = ChunkSeeds::new(seed);
    let mut starts = Vec::new();
    let s = NETHER_SPREAD;
    for rx in s.region_of(cx - REACH)..=s.region_of(cx + REACH) {
        for rz in s.region_of(cz - REACH)..=s.region_of(cz + REACH) {
            let (sx, sz) = s.candidate(seed, rx, rz);
            if (sx - cx).abs() <= REACH && (sz - cz).abs() <= REACH {
                starts.push((sx, sz));
            }
        }
    }
    if starts.is_empty() {
        return;
    }
    let (cells, min_y, height) = grid.cells_mut();
    let mut canvas = Canvas::nether(cells, seed, cx, cz, min_y, height);
    for (sx, sz) in starts {
        build_in(&mut canvas, None, &seeds, sx, sz);
    }
    canvas.finish_shapes();
    block_entities.append(&mut canvas.block_entities);
}

/// Pose dans le `canvas` la part du portail dont le chunk candidat est `(cx, cz)` ; sans `probe`, portail du
/// Nether.
fn build_in(canvas: &mut Canvas, probe: Option<&BiomeProbe>, seeds: &ChunkSeeds, cx: i32, cz: i32) {
    if IN_VIEW.with(|v| v.get()) {
        return;
    }
    let dimension = if probe.is_some() {
        Dimension::Overworld
    } else {
        Dimension::Nether
    };
    let key = (canvas.seed, dimension, cx, cz);
    let cached = CACHE.lock().unwrap().get(&key).cloned();
    let built = match cached {
        Some(b) => b,
        None => {
            let b = Arc::new(generate(canvas.seed, probe, seeds, cx, cz));
            let mut cache = CACHE.lock().unwrap();
            // shortcut: cache vidé en entier au-delà de 256 portails, à remplacer par un LRU si un serveur
            // charge assez de terrain pour régénérer souvent les mêmes portails.
            if cache.len() >= 256 {
                cache.clear();
            }
            cache.insert(key, b.clone());
            b
        }
    };
    for &((x, y, z), b) in &built.blocks {
        if canvas.near(x, z) {
            canvas.set(x, y, z, b);
        }
    }
    // La végétation de mc-rs, posée avant le portail, perd son sol : BDS ne l'aurait pas posée.
    // shortcut: seules les plantes basses sont retirées, un arbre dont le pied est devenu du netherrack reste,
    // à reprendre quand le portail sera posé avant la décoration dans `generate_chunk_grid`.
    for &((x, y, z), _) in &built.blocks {
        let mut up = y + 1;
        while let Some(b) = canvas.get(x, up, z) {
            if !is_land_plant(b) || built.blocks.iter().any(|&(p, _)| p == (x, up, z)) {
                break;
            }
            canvas.set(x, up, z, BLOCKS.air);
            up += 1;
        }
    }
    for be in &built.block_entities {
        canvas.add_block_entity(be.clone());
    }
}

/// Boîte de la pièce (bornes incluses).
#[derive(Debug, Clone, Copy)]
struct Box3 {
    x0: i32,
    y0: i32,
    z0: i32,
    x1: i32,
    y1: i32,
    z1: i32,
}

/// Moitié haute d'un écart positif, `((n + 1) / 2)` de BDS.
fn half(n: i32) -> i32 {
    (n + 1) / 2
}

/// Construit le portail du chunk candidat `(cx, cz)` sur les chunks régénérés autour.
fn generate(seed: u64, probe: Option<&BiomeProbe>, seeds: &ChunkSeeds, cx: i32, cz: i32) -> Built {
    let nether = probe.is_none();
    let mut view = View::new(
        seed,
        if nether {
            Dimension::Nether
        } else {
            Dimension::Overworld
        },
    );
    let (x0, z0) = (cx * 16, cz * 16);
    // Les biomes du Nether ne portent aucune des étiquettes lues par le portail.
    let start = probe.map_or(Tags::default(), |p| {
        tags(p.name(x0 + 8, p.surface_y(x0, z0), z0 + 8))
    });
    // Océan ou marais : sol sous l'eau (`bVar8` de BDS).
    let floor = start.ocean || start.swamp;
    let with_water = !floor;

    let mut rng = BedrockRandom::new(seeds.at(cx, cz));
    let placement_roll = rng.next_float();
    let underground = placement_roll < 0.5;
    let rotation = Rotation::from_quarters(rng.next_int(4) as usize);
    let mirror = rng.next_float() >= 0.5;
    let h0 = view.height(x0, z0, with_water);
    let name = if rng.next_float() >= 0.05 {
        format!("ruined_portal/portal_{}", rng.next_int(10) + 1)
    } else {
        format!("ruined_portal/giant_portal_{}", rng.next_int(3) + 1)
    };
    let Some(tpl) = template::get(&name) else {
        return Built {
            blocks: Vec::new(),
            block_entities: Vec::new(),
        };
    };

    // Coin opposé du gabarit tourné (miroir nord-sud d'abord).
    let (sx, sy, sz) = tpl.size;
    let mz = if mirror { -sz } else { sz };
    let (dx, dz) = match rotation {
        Rotation::None => (sx, mz),
        Rotation::Clockwise90 => (-mz, sx),
        Rotation::Clockwise180 => (-sx, -mz),
        Rotation::CounterClockwise90 => (mz, -sx),
    };
    let mut bb = Box3 {
        x0: x0.min(x0 + dx),
        y0: h0 - 1,
        z0: z0.min(z0 + dz),
        x1: x0.max(x0 + dx),
        y1: h0 - 1 + sy,
        z1: z0.max(z0 + dz),
    };
    let h = view.height(bb.x0 + half(dx.abs()), bb.z0 + half(dz.abs()), with_water);
    let mut y = h - 1;
    if nether {
        // Dimension 1 : `nextInt(85)` au-dessus de la hauteur minimale + 15.
        y = rng.next_int(85) + view.dimension.heights().0 + 15;
    } else if !underground {
        if start.desert {
            y = bb.y0 + rng.next_int(6) + (h - bb.y1);
        }
    } else {
        let c = (
            bb.x0 + half(bb.x1 - bb.x0),
            bb.y0 + half(bb.y1 - bb.y0),
            bb.z0 + half(bb.z1 - bb.z0),
        );
        let mountain = probe.is_some_and(|p| tags(p.name(c.0, c.1, c.2)).mountain);
        let lo = if mountain { SEA_LEVEL + 7 } else { MIN_Y + 15 };
        y = y - (bb.y1 - bb.y0) - 1;
        if y > lo {
            y = rng.next_int(y - lo + 1) + lo;
        }
    }
    bb.y1 += y - bb.y0;
    bb.y0 = y;
    // Descente tant que moins de trois coins du bas reposent sur un bloc solide (l'eau compte hors océan).
    let ground = |b: u32| opaque(b) || (with_water && b == BLOCKS.water);
    let floor_y = view.dimension.heights().0;
    while floor_y + 15 < bb.y0 {
        let n = [
            (bb.x0, bb.z0),
            (bb.x0, bb.z1),
            (bb.x1, bb.z0),
            (bb.x1, bb.z1),
        ]
        .iter()
        .filter(|&&(x, z)| ground(view.get(x, bb.y0 - 1, z)))
        .count();
        if n >= 3 {
            break;
        }
        bb.y0 -= 1;
        bb.y1 -= 1;
    }

    // Netherrack autour du centre.
    let partly_buried = underground || start.desert;
    let s = (bb.x1 - bb.x0) + (bb.z1 - bb.z0) + 2;
    let shift = rng.next_int((8 - s / 4).max(1));
    let (ccx, ccz) = (bb.x0 + half(bb.x1 - bb.x0), bb.z0 + half(bb.z1 - bb.z0));
    for x in ccx - 14..=ccx + 14 {
        for z in ccz - 14..=ccz + 14 {
            let d = (x - ccx).abs() + (z - ccz).abs() + shift;
            if d >= 14 {
                continue;
            }
            if rng.next_double() >= SPREAD[d.max(0) as usize] as f64 {
                continue;
            }
            let top = view.height(x, z, with_water) - 1;
            let ny = if partly_buried { top.min(bb.y0) } else { top };
            if (bb.y0 - ny).abs() < 4 {
                let b = netherrack_or_magma(&mut rng);
                view.set(x, ny, z, b);
                drip(&mut view, &mut rng, x, ny - 1, z);
            }
        }
    }

    // Sans poche d'air : dans le Nether sous le niveau de la mer (32), sans tirage ; sinon en surface, dans le
    // désert ou si `nextFloat() >= 0,5`.
    let no_pocket = (nether && bb.y0 < crate::world::nether_surface::SEA_LEVEL)
        || (!underground && (start.desert || rng.next_float() >= 0.5));
    let air_pocket = !no_pocket;

    // Coins de la boîte dans l'eau : le portail est noyé (mousse à 0,8).
    let mut drowned = false;
    for &x in &[bb.x0, bb.x1] {
        for &yy in &[bb.y0, bb.y1] {
            for &z in &[bb.z0, bb.z1] {
                drowned |= view.get(x, yy, z) == BLOCKS.water;
            }
        }
    }
    let mossiness = if nether {
        0.0
    } else if drowned {
        0.8
    } else if start.desert {
        0.0
    } else if start.jungle {
        0.8
    } else if start.swamp {
        0.5
    } else {
        0.2
    };

    place(
        &mut view,
        &tpl,
        (x0, bb.y0, z0),
        rotation,
        mirror,
        // Poche d'air ; noyée, elle se remplit d'eau (relevé sur BDS : l'air du gabarit posé au fond de la
        // mer y est de l'eau, avec des herbiers posés ensuite).
        // shortcut: l'eau rend l'octet 5 des réglages de pose (le drapeau « noyé ») sans en avoir lu l'usage
        // dans `LegacyStructureTemplate::placeInWorld`, à reprendre si un portail noyé diffère de BDS ailleurs
        // que sur l'air.
        air_pocket.then_some(if drowned { BLOCKS.water } else { BLOCKS.air }),
        &mut rng,
    );

    // Coulures sous le netherrack du fond.
    let netherrack = block("netherrack");
    for x in bb.x0 + 1..bb.x1 {
        for z in bb.z0 + 1..bb.z1 {
            if view.get(x, bb.y0, z) == netherrack {
                drip(&mut view, &mut rng, x, bb.y0 - 1, z);
            }
        }
    }

    age(
        &mut view, &mut rng, &bb, mossiness, floor, start.ice, nether,
    );
    // shortcut: la dernière boucle de 0x4e88070 (mise à jour des blocs de la boîte qui portent un trait, sans
    // doute la forme des murets) n'est pas portée, `Canvas::finish_shapes` ne refait que escaliers, barrières
    // et vitres ; à reprendre si un muret relevé sur BDS n'a pas la même forme.

    Built {
        blocks: view.placed,
        block_entities: view.block_entities,
    }
}

/// Netherrack, ou magma si `nextFloat() < 0,05`.
fn netherrack_or_magma(rng: &mut BedrockRandom) -> u32 {
    if rng.next_float() >= 0.05 {
        block("netherrack")
    } else {
        block("magma")
    }
}

/// Coulure (0x4e8ac30) : un bloc en `(x, y, z)`, puis jusqu'à huit vers le bas, chacun avec une chance sur
/// deux.
fn drip(view: &mut View, rng: &mut BedrockRandom, x: i32, y: i32, z: i32) {
    let b = netherrack_or_magma(rng);
    view.set(x, y, z, b);
    for k in 1..=8 {
        if rng.next_float() >= 0.5 {
            return;
        }
        let b = netherrack_or_magma(rng);
        view.set(x, y - k, z, b);
    }
}

/// Pose du gabarit (`LegacyStructureTemplate::placeInWorld`) : miroir nord-sud puis rotation autour de
/// l'origine ; chaque coffre tire sa graine de butin dans `rng`. L'air du gabarit est ignoré si `air` vaut
/// `None`, remplacé par `air` sinon.
fn place(
    view: &mut View,
    tpl: &Template,
    origin: (i32, i32, i32),
    rotation: Rotation,
    mirror: bool,
    air: Option<u32>,
    rng: &mut BedrockRandom,
) {
    // La table des états donne le miroir est-ouest ; le miroir nord-sud est ce miroir suivi d'un demi-tour.
    let state_rot = if mirror {
        rotation.then(Rotation::Clockwise180)
    } else {
        rotation
    };
    for b in &tpl.blocks {
        let mut id = bedrock_slab(BLOCK_TABLE.block(b.state, state_rot, mirror));
        if id == BLOCKS.air {
            match air {
                Some(a) => id = a,
                None => continue,
            }
        }
        let (lx, lz) = if mirror {
            (b.pos.0, -b.pos.2)
        } else {
            (b.pos.0, b.pos.2)
        };
        let (rx, rz) = rotation.apply(lx, lz);
        let (x, y, z) = (origin.0 + rx, origin.1 + b.pos.1, origin.2 + rz);
        let is_chest = short_name(id) == "chest";
        let loot_seed = is_chest.then(|| rng.next_int_unbounded() as u32);
        view.set(x, y, z, id);
        if let Some(seed) = loot_seed {
            let mut be = BlockEntity::new(BlockEntityKind::Chest, [x, y, z]);
            if let Some(table) = &b.loot_table {
                fill_loot(&mut be, table, seed);
            }
            view.block_entities.push(be);
        }
    }
    // Le bloc puzzle du sol devient son état final (du netherrack sur les trois relevés de BDS).
    for j in &tpl.jigsaws {
        let id = BLOCK_TABLE.block(j.final_state, state_rot, mirror);
        let (lx, lz) = if mirror {
            (j.pos.0, -j.pos.2)
        } else {
            (j.pos.0, j.pos.2)
        };
        let (rx, rz) = rotation.apply(lx, lz);
        view.set(origin.0 + rx, origin.1 + j.pos.1, origin.2 + rz, id);
    }
}

/// Dalle de pierre des gabarits Java (`stone_slab`, convertie en `normal_stone_slab`) : à ces emplacements, BDS
/// pose une dalle de pierre lisse (`smooth_stone_slab`, simple ou double, sur les 12 relevés de la graine de
/// référence), que le vieillissement traite ensuite comme telle.
fn bedrock_slab(id: u32) -> u32 {
    let name = match short_name(id) {
        "normal_stone_slab" => "minecraft:smooth_stone_slab",
        "normal_stone_double_slab" => "minecraft:smooth_stone_double_slab",
        _ => return id,
    };
    block_state_lookup::with_name(id, name).unwrap_or(id)
}

/// Escalier `name` d'orientation `nextInt(4)` et à l'envers si `nextFloat() < 0,5` (0x4e8a9f0).
fn random_stairs(rng: &mut BedrockRandom, name: &str) -> u32 {
    let direction = rng.next_int(4);
    let upside_down = rng.next_float() < 0.5;
    stairs(name, direction, upside_down)
}

fn stairs(name: &str, direction: i32, upside_down: bool) -> u32 {
    let base = block(name);
    block_state_lookup::with_states(
        base,
        &[
            ("weirdo_direction", &direction.to_string()),
            (
                "upside_down_bit",
                if upside_down { "true" } else { "false" },
            ),
        ],
    )
    .unwrap_or(base)
}

/// Vieillissement de tous les blocs de la boîte, x puis y puis z (boucle de 0x4e88070 après la pose).
fn age(
    view: &mut View,
    rng: &mut BedrockRandom,
    bb: &Box3,
    mossiness: f32,
    floor: bool,
    cold: bool,
    nether: bool,
) {
    let lava = BLOCKS.lava;
    let is_lava = |b: u32| matches!(short_name(b), "lava" | "flowing_lava");
    for x in bb.x0..=bb.x1 {
        for y in bb.y0..=bb.y1 {
            for z in bb.z0..=bb.z1 {
                let current = view.get(x, y, z);
                let name = short_name(current);
                let new = if nether && FULL_STONE.contains(&name) {
                    // Pierre noire polie à la place de la pierre, sans le tirage à 0,5 de l'Overworld.
                    if name == "stone" {
                        let options = [
                            block("polished_blackstone"),
                            random_stairs(rng, "polished_blackstone_stairs"),
                        ];
                        options[rng.next_int(2) as usize]
                    } else if name == "chiseled_stone_bricks" {
                        block("chiseled_polished_blackstone")
                    } else {
                        let options = [
                            block(NETHER_BRICKS[0]),
                            block(NETHER_BRICKS[1]),
                            random_stairs(rng, "polished_blackstone_brick_stairs"),
                        ];
                        options[rng.next_int(3) as usize]
                    }
                } else if nether && name == "stone_brick_stairs" {
                    let direction =
                        block_state_lookup::state_int(current, "weirdo_direction").unwrap_or(0);
                    let upside_down =
                        block_state_lookup::state_int(current, "upside_down_bit") == Some(1);
                    if rng.next_float() >= 0.5 {
                        block("polished_blackstone_brick_slab")
                    } else {
                        stairs("polished_blackstone_brick_stairs", direction, upside_down)
                    }
                } else if nether && SLABS.contains(&name) {
                    block("polished_blackstone_brick_slab")
                } else if nether && WALLS.contains(&name) {
                    block("polished_blackstone_brick_wall")
                } else if nether && name == "iron_bars" {
                    block("iron_chain")
                } else if FULL_STONE.contains(&name) {
                    if rng.next_float() < 0.5 {
                        continue;
                    }
                    let cracked = [
                        block("cracked_stone_bricks"),
                        random_stairs(rng, "stone_brick_stairs"),
                    ];
                    let mossy = [
                        block("mossy_stone_bricks"),
                        random_stairs(rng, "mossy_stone_brick_stairs"),
                    ];
                    let f = rng.next_float();
                    let i = rng.next_int(2) as usize;
                    if mossiness <= f {
                        cracked[i]
                    } else {
                        mossy[i]
                    }
                } else if name == "stone_brick_stairs" {
                    let direction =
                        block_state_lookup::state_int(current, "weirdo_direction").unwrap_or(0);
                    let upside_down =
                        block_state_lookup::state_int(current, "upside_down_bit") == Some(1);
                    if rng.next_float() < 0.5 {
                        continue;
                    }
                    let plain = [block("normal_stone_slab"), block("stone_brick_slab")];
                    let mossy = [
                        stairs("mossy_stone_brick_stairs", direction, upside_down),
                        block("mossy_stone_brick_slab"),
                    ];
                    let f = rng.next_float();
                    let i = rng.next_int(2) as usize;
                    if mossiness <= f {
                        plain[i]
                    } else {
                        mossy[i]
                    }
                } else if SLABS.contains(&name) {
                    if rng.next_float() >= mossiness {
                        continue;
                    }
                    block("mossy_stone_brick_slab")
                } else if WALLS.contains(&name) {
                    if rng.next_float() >= mossiness {
                        continue;
                    }
                    block("mossy_stone_brick_wall")
                } else if name == "iron_bars" {
                    continue;
                } else if name == "netherrack" {
                    if cold || rng.next_float() as f64 >= 0.1 {
                        continue;
                    }
                    block("magma")
                } else if name == "obsidian" {
                    if rng.next_float() as f64 >= 0.2 {
                        continue;
                    }
                    block("crying_obsidian")
                } else if is_lava(current) {
                    if floor {
                        block("magma")
                    } else if cold {
                        block("netherrack")
                    } else if (rng.next_float() as f64) < 0.2 {
                        block("magma")
                    } else {
                        continue;
                    }
                } else if name == "gold_block" {
                    if rng.next_float() as f64 >= 0.3 {
                        continue;
                    }
                    let near_lava = [(-1, 0, 0), (1, 0, 0), (0, 0, -1), (0, 0, 1), (0, 1, 0)]
                        .iter()
                        .any(|&(dx, dy, dz)| is_lava(view.get(x + dx, y + dy, z + dz)));
                    if near_lava {
                        lava
                    } else {
                        BLOCKS.air
                    }
                } else {
                    continue;
                };
                view.set(x, y, z, new);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_exists() {
        for i in 1..=10 {
            assert!(template::get(&format!("ruined_portal/portal_{i}")).is_some());
        }
        for i in 1..=3 {
            assert!(template::get(&format!("ruined_portal/giant_portal_{i}")).is_some());
        }
    }

    #[test]
    fn aging_blocks_exist() {
        for name in FULL_STONE.iter().chain(&SLABS).chain(&WALLS).chain(&[
            "cracked_stone_bricks",
            "mossy_stone_bricks",
            "mossy_stone_brick_stairs",
            "mossy_stone_brick_slab",
            "mossy_stone_brick_wall",
            "normal_stone_slab",
            "crying_obsidian",
            "magma",
            "netherrack",
            "flowing_lava",
            "gold_block",
        ]) {
            let id = block(name);
            assert_eq!(short_name(id), *name, "bloc inconnu de la palette : {name}");
        }
    }

    /// Chunks d'une graine sur des plages de hauteurs, pour comparer les portails à BDS :
    /// `MCRS_DUMP_SEED=<seed> MCRS_DUMP_JOBS="<json>;<y0>;<y1>;cx,cz cx,cz|<json>;…" cargo test --release
    /// -p mc-rs-server --bin mc-rs-server dump_portal_chunks -- --ignored`. Chaque `<json>` reçoit
    /// `{"cx,cz": {"palette": [...], "ids": [...]}}`, indice `(y - y0) * 256 + x * 16 + z`. Avec
    /// `MCRS_NO_PORTAL`, le terrain sans portail, pour séparer les écarts du terrain de ceux du portail.
    #[test]
    #[ignore]
    fn dump_portal_chunks() {
        let seed: u64 = std::env::var("MCRS_DUMP_SEED").unwrap().parse().unwrap();
        IN_VIEW.with(|v| v.set(std::env::var("MCRS_NO_PORTAL").is_ok()));
        for job in std::env::var("MCRS_DUMP_JOBS").unwrap().split('|') {
            let parts: Vec<&str> = job.split(';').collect();
            let (y0, y1): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
            let mut result = serde_json::Map::new();
            for key in parts[3].split_whitespace() {
                let (cx, cz) = key.split_once(',').unwrap();
                let grid = crate::world::worldgen::noise_chunk::generate_chunk_grid(
                    cx.parse().unwrap(),
                    cz.parse().unwrap(),
                    seed,
                )
                .0;
                let mut palette: Vec<u32> = Vec::new();
                let mut ids = Vec::new();
                for y in y0..=y1 {
                    for x in 0..16usize {
                        for z in 0..16usize {
                            let b = grid[grid_index(x, y, z)];
                            let i = palette.iter().position(|&p| p == b).unwrap_or_else(|| {
                                palette.push(b);
                                palette.len() - 1
                            });
                            ids.push(i);
                        }
                    }
                }
                let names: Vec<String> = palette.iter().map(|&b| describe(b)).collect();
                result.insert(
                    key.to_string(),
                    serde_json::json!({ "palette": names, "ids": ids }),
                );
            }
            std::fs::write(parts[0], serde_json::Value::Object(result).to_string()).unwrap();
        }
    }

    fn describe(b: u32) -> String {
        let name = BLOCKS.name_for(b).unwrap_or("?").to_string();
        let mut states: Vec<String> = block_state_lookup::states_nbt(b)
            .iter()
            .map(|(k, v)| match v {
                mc_rs_nbt::NbtTag::Byte(v) => format!("{k}={v}"),
                mc_rs_nbt::NbtTag::Int(v) => format!("{k}={v}"),
                mc_rs_nbt::NbtTag::String(v) => format!("{k}={v}"),
                _ => format!("{k}=?"),
            })
            .collect();
        states.sort();
        if states.is_empty() {
            name
        } else {
            format!("{name}[{}]", states.join(","))
        }
    }

    /// Chunks rendus par `/execute in nether positioned X 64 Z run locate structure ruined_portal` de BDS 1.26.70.3,
    /// pour X et Z de -1500 à 1500 par pas de 500 (suite `structures`, harnais `locate-nether-grille`).
    #[test]
    fn nether_grid_matches_bds() {
        let seed: u64 = 4_817_747_595_384_169_343;
        let bds = [
            (-98, -94),
            (-95, -62),
            (-92, -41),
            (-88, 14),
            (-88, 28),
            (-88, 51),
            (-88, 82),
            (-74, 83),
            (-73, -39),
            (-71, 4),
            (-69, 62),
            (-64, -73),
            (-63, 39),
            (-61, -94),
            (-50, 8),
            (-48, 80),
            (-44, -95),
            (-44, -50),
            (-44, 39),
            (-41, -73),
            (-40, 63),
            (0, -46),
            (2, 78),
            (4, 60),
            (6, 29),
            (9, 1),
            (11, -93),
            (13, -68),
            (25, 36),
            (25, 86),
            (29, -62),
            (35, 61),
            (36, -38),
            (37, -90),
            (37, 3),
            (50, 26),
            (51, 5),
            (51, 79),
            (56, -72),
            (60, 58),
            (62, -39),
            (63, -92),
            (79, -65),
            (79, 5),
            (79, 86),
            (80, 54),
            (83, -50),
            (86, 29),
            (89, -95),
        ];
        let s = NETHER_SPREAD;
        for (x, z) in bds {
            assert_eq!(s.candidate(seed, s.region_of(x), s.region_of(z)), (x, z));
        }
    }

    #[test]
    fn random_stairs_keep_states() {
        let s = stairs("mossy_stone_brick_stairs", 3, true);
        assert_eq!(short_name(s), "mossy_stone_brick_stairs");
        assert_eq!(
            block_state_lookup::state_int(s, "weirdo_direction"),
            Some(3)
        );
    }
}

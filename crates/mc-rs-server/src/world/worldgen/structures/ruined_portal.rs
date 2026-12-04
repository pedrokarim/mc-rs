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

use super::canvas::Canvas;
use super::place::fill_loot;
use super::template::{self, Rotation, Template, BLOCK_TABLE};
use crate::block::physics;
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::block_registry::BLOCKS;
use crate::world::block_state_lookup;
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

/// Blocs du monde lus et écrits par un portail : chunks régénérés à la demande.
struct View {
    seed: u64,
    chunks: HashMap<(i32, i32), Box<[u32]>>,
    /// Blocs posés par le portail, dans l'ordre de pose (une même case peut revenir).
    placed: Vec<((i32, i32, i32), u32)>,
    block_entities: Vec<BlockEntity>,
}

impl View {
    fn new(seed: u64) -> Self {
        Self {
            seed,
            chunks: HashMap::new(),
            placed: Vec::new(),
            block_entities: Vec::new(),
        }
    }

    fn grid(&mut self, cx: i32, cz: i32) -> &mut Box<[u32]> {
        let seed = self.seed;
        self.chunks.entry((cx, cz)).or_insert_with(|| {
            let was = IN_VIEW.with(|v| v.replace(true));
            let mut grid = super::super::noise_chunk::generate_chunk_grid(cx, cz, seed).0;
            IN_VIEW.with(|v| v.set(was));
            let mut known: HashMap<u32, u32> = HashMap::new();
            for b in grid.iter_mut() {
                *b = *known.entry(*b).or_insert_with(|| undecorated(*b));
            }
            grid
        })
    }

    fn get(&mut self, x: i32, y: i32, z: i32) -> u32 {
        if !(MIN_Y..MAX_Y).contains(&y) {
            return BLOCKS.air;
        }
        self.grid(x >> 4, z >> 4)[grid_index((x & 15) as usize, y, (z & 15) as usize)]
    }

    fn set(&mut self, x: i32, y: i32, z: i32, block: u32) {
        if !(MIN_Y..MAX_Y).contains(&y) {
            return;
        }
        self.grid(x >> 4, z >> 4)[grid_index((x & 15) as usize, y, (z & 15) as usize)] = block;
        self.placed.push(((x, y, z), block));
        self.block_entities.retain(|b| b.position != [x, y, z]);
    }

    /// Case au-dessus du plus haut bloc solide de la colonne, feuillages ignorés, eau comptée si
    /// `with_water` (`BlockSource` vtable + 0x168, appelée par la pièce avec « hors océan et marais »).
    fn height(&mut self, x: i32, z: i32, with_water: bool) -> i32 {
        let grid = self.grid(x >> 4, z >> 4);
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        for y in (MIN_Y..MAX_Y).rev() {
            let b = grid[grid_index(lx, y, lz)];
            if (with_water && b == BLOCKS.water) || opaque(b) {
                return y + 1;
            }
        }
        MIN_Y
    }
}

/// Bloc du terrain avant la décoration : BDS pose le portail avant les arbres, la végétation et les coraux
/// (relevé sur la graine de référence : herbe et fleurs jamais posées sur le netherrack, coraux et herbiers
/// posés dessus). Le générateur de mc-rs décore d'abord ; le portail lit donc la décoration comme de l'air,
/// ou de l'eau pour la flore aquatique.
/// shortcut: décoration reconnue à son nom et à l'absence de collision, sans l'eau sous les arbres ni les
/// blocs que la décoration a remplacés (terre sous les troncs), à reprendre quand le générateur exposera sa
/// grille d'avant la décoration.
fn undecorated(b: u32) -> u32 {
    if b == BLOCKS.air || b == BLOCKS.water || b == BLOCKS.lava {
        return b;
    }
    let name = short_name(b);
    let aquatic = name.contains("coral") || matches!(name, "kelp" | "seagrass" | "sea_pickle");
    if aquatic {
        return BLOCKS.water;
    }
    let decoration = name.ends_with("_log")
        || name.ends_with("_wood")
        || name.ends_with("leaves")
        || name.ends_with("mushroom_block")
        || name.ends_with("mangrove_roots")
        || matches!(
            name,
            "vine"
                | "cocoa"
                | "bee_nest"
                | "pumpkin"
                | "melon_block"
                | "cactus"
                | "bamboo"
                | "azalea"
                | "flowering_azalea"
                | "snow_layer"
        )
        || (name != "flowing_water" && name != "flowing_lava" && !physics::is_solid(b));
    if decoration {
        BLOCKS.air
    } else {
        b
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

type PortalCache = HashMap<(u64, i32, i32), Arc<Built>>;
static CACHE: LazyLock<Mutex<PortalCache>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Pose dans le `canvas` la part du portail dont le chunk candidat est `(cx, cz)`.
pub(super) fn build(canvas: &mut Canvas, probe: &BiomeProbe, seeds: &ChunkSeeds, cx: i32, cz: i32) {
    if IN_VIEW.with(|v| v.get()) {
        return;
    }
    let key = (canvas.seed, cx, cz);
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
fn generate(seed: u64, probe: &BiomeProbe, seeds: &ChunkSeeds, cx: i32, cz: i32) -> Built {
    let mut view = View::new(seed);
    let (x0, z0) = (cx * 16, cz * 16);
    let start = tags(probe.name(x0 + 8, probe.surface_y(x0, z0), z0 + 8));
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
    if !underground {
        if start.desert {
            y = bb.y0 + rng.next_int(6) + (h - bb.y1);
        }
    } else {
        let c = (
            bb.x0 + half(bb.x1 - bb.x0),
            bb.y0 + half(bb.y1 - bb.y0),
            bb.z0 + half(bb.z1 - bb.z0),
        );
        let lo = if tags(probe.name(c.0, c.1, c.2)).mountain {
            SEA_LEVEL + 7
        } else {
            MIN_Y + 15
        };
        y = y - (bb.y1 - bb.y0) - 1;
        if y > lo {
            y = rng.next_int(y - lo + 1) + lo;
        }
    }
    bb.y1 += y - bb.y0;
    bb.y0 = y;
    // Descente tant que moins de trois coins du bas reposent sur un bloc solide (l'eau compte hors océan).
    let ground = |b: u32| opaque(b) || (with_water && b == BLOCKS.water);
    while MIN_Y + 15 < bb.y0 {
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

    let air_pocket = underground || (!start.desert && rng.next_float() < 0.5);

    // Coins de la boîte dans l'eau : le portail est noyé (mousse à 0,8).
    let mut drowned = false;
    for &x in &[bb.x0, bb.x1] {
        for &yy in &[bb.y0, bb.y1] {
            for &z in &[bb.z0, bb.z1] {
                drowned |= view.get(x, yy, z) == BLOCKS.water;
            }
        }
    }
    let mossiness = if drowned {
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

    age(&mut view, &mut rng, &bb, mossiness, floor, start.ice);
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
) {
    let lava = BLOCKS.lava;
    let is_lava = |b: u32| matches!(short_name(b), "lava" | "flowing_lava");
    for x in bb.x0..=bb.x1 {
        for y in bb.y0..=bb.y1 {
            for z in bb.z0..=bb.z1 {
                let current = view.get(x, y, z);
                let name = short_name(current);
                let new = if FULL_STONE.contains(&name) {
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

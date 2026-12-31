//! Structures puzzle de BDS portées de Java (`br::worldgen::JigsawStructure`, vtable 0xf4604f0) : chambres
//! d'épreuves et ruines de sentier. Les villages suivent l'assemblage « legacy » de Bedrock ([`super::jigsaw`]) ; ces structures-ci
//! reprennent `JigsawPlacement` de Java 1.21, avec son générateur.
//!
//! Relevé dans BDS 1.26.52.3 (Linux, adresses de l'image) :
//!
//! - générateur (`br::worldgen::WorldGenRandom`, vtable 0xf45e800) : le `java.util.Random` de Java, semé par
//!   `setLargeFeatureSeed(graine, cx, cz)` (0xd2f20d0, 0xd2e1550) ;
//! - point de départ (vtable + 0x10, 0xd2ff960) : hauteur tirée par le fournisseur de hauteurs, alias des
//!   pools (0xd33ec10), puis pièce de départ (0xd2fe510) : rotation `nextInt(4)`, élément tiré dans le pool de
//!   départ, boîte descendue pour que son bas soit à la hauteur tirée moins un ; avec une projection sur une
//!   carte de hauteurs, la hauteur tirée s'ajoute à la première hauteur libre (0xd2f0c40) au centre de la
//!   boîte ;
//! - assemblage (opérateur de la lambda, vtable 0xf460250, 0xd31b1e0) : file de pièces à priorité (priorité de
//!   pose du bloc puzzle, puis ordre d'arrivée), espace libre fait d'une boîte moins les boîtes déjà prises,
//!   blocs puzzle mélangés puis triés par priorité de sélection (0xd2eeed0).
//!
//! Les mélanges sont ceux de Java (`Util.shuffle` : `j = nextInt(i)` pour `i` de n à 2, échange de `i - 1` et
//! `j`), y compris pour les quatre rotations.

use std::collections::{BinaryHeap, HashMap};
use std::sync::{Arc, LazyLock, Mutex};

use super::canvas::Canvas;
use super::jigsaw::{
    AliasBinding, BoundingBox, ElementKind, JigsawData, Piece, PlacedJigsaw, PoolElement,
    Projection, Rule,
};
use super::place::world_pos;
use super::placement::GridStructure;
use super::template::{self, Rotation, BLOCK_TABLE};
use super::template_block_entity::from_template;
use crate::world::block_registry::BLOCKS;
use crate::world::worldgen::noise_chunk::{surfaces_of, SEA_LEVEL};
use crate::world::worldgen::rng::{position_seed, JavaRandom};

/// Bas et haut (exclu) du monde de l'overworld.
const WORLD_MIN_Y: i32 = -64;
const WORLD_MAX_Y: i32 = 320;

/// Hauteur de départ (`start_height`).
#[derive(Debug, Clone, Copy)]
pub(super) enum StartHeight {
    /// Uniforme, bornes comprises : un tirage `nextInt`.
    Uniform(i32, i32),
    /// Constante : aucun tirage.
    Constant(i32),
}

/// Adaptation du terrain aux pièces rigides (`terrain_adaptation`), barbe de Java (0xd2f06a0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Adaptation {
    /// Type 1 : `clampedMap(√(dx² + (dy/2)² + dz²), 0, 6, 1, 0)`, `dy` mesuré depuis le sol de la pièce.
    Bury,
    /// Type 4 : `0,8 × clampedMap(√(dx² + dy² + dz²) / 2, 0, 6, 1, 0)`, distances à la boîte.
    Encapsulate,
}

/// Réglages d'une structure puzzle (`JigsawStructure` de Java).
#[derive(Clone)]
pub(super) struct JigsawStructure {
    pub kind: GridStructure,
    pub data: &'static LazyLock<JigsawData>,
    pub start_pool: &'static str,
    pub max_depth: i32,
    /// `max_distance_from_center` (horizontal, vertical).
    pub max_distance: (i32, i32),
    pub start_height: StartHeight,
    /// `heightmap_projection: world_surface` : hauteur de départ relative à la surface.
    pub project_to_surface: bool,
    /// `dimension_padding` (bas, haut).
    pub padding: (i32, i32),
    pub adaptation: Adaptation,
    /// Chunks au plus entre le chunk de départ et une pièce : la distance horizontale au centre, plus l'écart
    /// entre le coin du chunk de départ et le centre de la pièce de départ.
    pub reach: i32,
}

static TRIAL_CHAMBERS_DATA: LazyLock<JigsawData> = LazyLock::new(|| {
    JigsawData::parse(
        template::data_file("pools/trial_chambers.json").expect("pools des chambres d'épreuves"),
    )
});

/// Chambres d'épreuves (0xd328f81 : pool `trial_chambers/chamber/end`, profondeur 20, hauteur de -40 à -20,
/// distance 116, marge de 10 en bas et en haut, pas de projection sur une carte de hauteurs, `encapsulate`).
pub(super) static TRIAL_CHAMBERS: JigsawStructure = JigsawStructure {
    kind: GridStructure::TrialChambers,
    data: &TRIAL_CHAMBERS_DATA,
    start_pool: "minecraft:trial_chambers/chamber/end",
    max_depth: 20,
    max_distance: (116, 116),
    start_height: StartHeight::Uniform(-40, -20),
    project_to_surface: false,
    padding: (10, 10),
    adaptation: Adaptation::Encapsulate,
    // 116 blocs plus la demi-largeur de la pièce de départ.
    reach: 9,
};

static TRAIL_RUINS_DATA: LazyLock<JigsawData> = LazyLock::new(|| {
    JigsawData::parse(
        template::data_file("pools/trail_ruins.json").expect("pools des ruines de sentier"),
    )
});

/// Ruines de sentier, décrites par les données de BDS (`structures/trail_ruins.json` de l'archive `worldgen` du
/// pack `vanilla_1.19.80`, recopiée dans `pools/trail_ruins.json`) : pool `trail_ruins/tower`, profondeur 7,
/// distance 80, hauteur -15 sous la première hauteur libre, `bury`.
pub(super) static TRAIL_RUINS: JigsawStructure = JigsawStructure {
    kind: GridStructure::TrailRuins,
    data: &TRAIL_RUINS_DATA,
    start_pool: "minecraft:trail_ruins/tower",
    max_depth: 7,
    max_distance: (80, 80),
    start_height: StartHeight::Constant(-15),
    project_to_surface: true,
    padding: (0, 0),
    adaptation: Adaptation::Bury,
    // 80 blocs plus les 3 entre le coin du chunk et le centre des tours (7 blocs de côté au plus, tournées).
    reach: 6,
};

/// Structures puzzle portées de Java, dans l'ordre où elles sont posées.
pub(super) static ALL: [&JigsawStructure; 2] = [&TRIAL_CHAMBERS, &TRAIL_RUINS];

/// Première hauteur libre de la colonne `(x, z)` sur la carte `world_surface` (0xd2f0c40, type 1 : premier bloc
/// non vide en descendant, plus un), dans le terrain du générateur sans les structures.
///
/// shortcut: l'eau ne compte qu'au niveau de la mer (`SEA_LEVEL`), comme `village::piece_height` ; à reprendre
/// si une structure projetée tombe sur un lac de l'aquifère au-dessus de la mer.
fn first_free_height(seed: u64, x: i32, z: i32) -> i32 {
    let s = surfaces_of(seed, x >> 4, z >> 4);
    (s[(x & 15) as usize][(z & 15) as usize] + 1).max(SEA_LEVEL)
}

/// Raccord entre deux pièces (`JigsawJunction`), pour l'adaptation du terrain.
#[derive(Debug, Clone, Copy)]
pub(super) struct Junction {
    pub x: i32,
    pub ground_y: i32,
    pub z: i32,
    pub delta_y: i32,
    pub rigid: bool,
}

/// Pièces d'une structure, leurs raccords et leur emprise.
#[derive(Debug)]
pub(super) struct Layout {
    pub pieces: Vec<Piece>,
    pub junctions: Vec<Vec<Junction>>,
    pub bounds: BoundingBox,
}

/// Mélange de Java (`Util.shuffle`).
fn shuffle<T>(items: &mut [T], rng: &mut JavaRandom) {
    for i in (2..=items.len()).rev() {
        let j = rng.next_int(i as i32) as usize;
        items.swap(i - 1, j);
    }
}

/// Élément tiré au poids dans une liste de `(valeur, poids)` (`WeightedRandomList.getRandom`).
fn weighted<'a, T>(items: &'a [(T, i32)], rng: &mut JavaRandom) -> Option<&'a T> {
    let total: i32 = items.iter().map(|(_, w)| w).sum();
    if total <= 0 {
        return None;
    }
    let mut r = rng.next_int(total);
    for (item, w) in items {
        r -= w;
        if r < 0 {
            return Some(item);
        }
    }
    None
}

fn resolve_alias(binding: &AliasBinding, rng: &mut JavaRandom, out: &mut HashMap<String, String>) {
    match binding {
        AliasBinding::Direct { alias, target } => {
            out.insert(alias.clone(), target.clone());
        }
        AliasBinding::Random { alias, targets } => {
            if let Some(t) = weighted(targets, rng) {
                out.insert(alias.clone(), t.clone());
            }
        }
        AliasBinding::RandomGroup { groups } => {
            if let Some(list) = weighted(groups, rng) {
                for b in list {
                    resolve_alias(b, rng, out);
                }
            }
        }
    }
}

/// Alias tirés pour la structure dont la position de départ est `pos` (`PoolAliasLookup.create`, 0xd33ec10) :
/// `java.util.Random(graine)`, puis son générateur de position (`nextLong`) placé en `pos` avec `Mth.getSeed` de
/// Java. Avec [`position_seed`], les générateurs d'épreuves de trois chambres relevées (départ au-delà de
/// x = ±686) prenaient un autre jeu de configurations que BDS (34 sur 39).
fn aliases(data: &JigsawData, seed: u64, pos: (i32, i32, i32)) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if data.aliases.is_empty() {
        return out;
    }
    let factory = JavaRandom::new(seed).next_long();
    let mut rng = JavaRandom::new(java_position_seed(pos.0, pos.1, pos.2) ^ factory);
    for b in &data.aliases {
        resolve_alias(b, &mut rng, &mut out);
    }
    out
}

/// Blocs puzzle d'un élément posé, mélangés puis triés par priorité de sélection décroissante, tri stable
/// (`getShuffledJigsawBlocks`, 0xd2eeed0).
fn shuffled_jigsaws(
    element: &PoolElement,
    pos: (i32, i32, i32),
    rot: Rotation,
    rng: &mut JavaRandom,
) -> Vec<PlacedJigsaw> {
    let mut list = element.jigsaws(pos, rot);
    shuffle(&mut list, rng);
    list.sort_by_key(|j| std::cmp::Reverse(j.selection_priority));
    list
}

/// `JigsawBlock.canAttach` : faces avant opposées, même face du haut sauf pour un raccord `rollable`, et nom
/// visé égal au nom du bloc puzzle candidat.
fn can_attach(source: &PlacedJigsaw, candidate: &PlacedJigsaw) -> bool {
    source.facing == candidate.facing.opposite()
        && (source.rollable || source.top == candidate.top)
        && source.target == candidate.name
}

/// Espace libre : une boîte moins les boîtes déjà prises (forme de vide de Java).
struct FreeSpace {
    outer: BoundingBox,
    taken: Vec<BoundingBox>,
}

impl FreeSpace {
    fn fits(&self, b: &BoundingBox) -> bool {
        let o = &self.outer;
        let inside = b.x0 >= o.x0
            && b.x1 <= o.x1
            && b.y0 >= o.y0
            && b.y1 <= o.y1
            && b.z0 >= o.z0
            && b.z1 <= o.z1;
        inside
            && !self.taken.iter().any(|t| {
                !(b.x1 < t.x0
                    || t.x1 < b.x0
                    || b.y1 < t.y0
                    || t.y1 < b.y0
                    || b.z1 < t.z0
                    || t.z1 < b.z0)
            })
    }
}

/// Pièce en attente de développement dans la file à priorité : priorité de pose, puis ordre d'arrivée.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Pending {
    priority: i32,
    order: std::cmp::Reverse<u32>,
    piece: usize,
    free: usize,
    depth: i32,
}

struct Placer<'a> {
    structure: &'a JigsawStructure,
    seed: u64,
    data: &'a JigsawData,
    aliases: &'a HashMap<String, String>,
    rng: &'a mut JavaRandom,
    pieces: Vec<Piece>,
    junctions: Vec<Vec<Junction>>,
    free: Vec<FreeSpace>,
    queue: BinaryHeap<Pending>,
    arrivals: u32,
}

impl Placer<'_> {
    fn pool_elements(&self, name: &str) -> Option<&[Arc<PoolElement>]> {
        let name = self.aliases.get(name).map_or(name, String::as_str);
        self.data.pools.get(name).map(|p| p.elements.as_slice())
    }

    /// Essaie de raccorder une pièce à chaque bloc puzzle de la pièce `index` (`tryPlacingChildren`).
    fn try_placing_children(&mut self, index: usize, free: usize, depth: i32) {
        let piece = self.pieces[index].clone();
        let rigid = piece.element.projection == Projection::Rigid;
        let seed = self.seed;
        let min_y = piece.bb.y0;
        let mut inner: Option<usize> = None;
        let jigsaws = shuffled_jigsaws(&piece.element, piece.pos, piece.rot, self.rng);
        'jigsaws: for jigsaw in &jigsaws {
            let (dx, dy, dz) = jigsaw.facing.offset();
            let target = (jigsaw.pos.0 + dx, jigsaw.pos.1 + dy, jigsaw.pos.2 + dz);
            let local_y = jigsaw.pos.1 - min_y;
            // Première hauteur libre au bloc puzzle, lue une fois au besoin (`k` de Java).
            let mut surface: Option<i32> = None;
            let Some(pool) = self.pool_elements(&jigsaw.target_pool).map(<[_]>::to_vec) else {
                continue;
            };
            let fallback_name = self
                .data
                .pools
                .get(
                    self.aliases
                        .get(&jigsaw.target_pool)
                        .map_or(jigsaw.target_pool.as_str(), String::as_str),
                )
                .and_then(|p| p.fallback.clone())
                .unwrap_or_else(|| "minecraft:empty".to_string());
            let fallback = self
                .pool_elements(&fallback_name)
                .map(<[_]>::to_vec)
                .unwrap_or_default();
            let space = if piece.bb.contains(target) {
                *inner.get_or_insert_with(|| {
                    self.free.push(FreeSpace {
                        outer: piece.bb,
                        taken: Vec::new(),
                    });
                    self.free.len() - 1
                })
            } else {
                free
            };
            let mut candidates = Vec::new();
            if depth != self.structure.max_depth {
                let mut list = pool;
                shuffle(&mut list, self.rng);
                candidates.extend(list);
            }
            let mut list = fallback;
            shuffle(&mut list, self.rng);
            candidates.extend(list);
            for candidate in &candidates {
                if matches!(candidate.kind, ElementKind::Empty) {
                    break;
                }
                let mut rotations = Rotation::ALL;
                shuffle(&mut rotations, self.rng);
                for rot in rotations {
                    let candidate_jigsaws = shuffled_jigsaws(candidate, (0, 0, 0), rot, self.rng);
                    let candidate_rigid = candidate.projection == Projection::Rigid;
                    for cj in &candidate_jigsaws {
                        if !can_attach(jigsaw, cj) {
                            continue;
                        }
                        let offset = (
                            target.0 - cj.pos.0,
                            target.1 - cj.pos.1,
                            target.2 - cj.pos.2,
                        );
                        let bb = candidate.bounding_box(offset, rot);
                        let delta_y = local_y - cj.pos.1 + dy;
                        let mut surface_y = || {
                            *surface.get_or_insert_with(|| {
                                first_free_height(seed, jigsaw.pos.0, jigsaw.pos.2)
                            })
                        };
                        let candidate_y = if rigid && candidate_rigid {
                            min_y + delta_y
                        } else {
                            surface_y() - cj.pos.1
                        };
                        let shift = candidate_y - bb.y0;
                        let mut moved = bb;
                        moved.shift_y(shift);
                        if !self.free[space].fits(&moved) {
                            continue;
                        }
                        self.free[space].taken.push(moved);
                        let ground_delta = piece.ground_delta;
                        let candidate_ground = if candidate_rigid {
                            ground_delta - delta_y
                        } else {
                            1
                        };
                        let mut child = Piece::new(
                            candidate.clone(),
                            (offset.0, offset.1 + shift, offset.2),
                            rot,
                            depth + 1,
                        );
                        child.bb = moved;
                        child.ground_delta = candidate_ground;
                        let junction_y = if rigid {
                            min_y + local_y
                        } else if candidate_rigid {
                            candidate_y + cj.pos.1
                        } else {
                            surface_y() + delta_y / 2
                        };
                        self.junctions[index].push(Junction {
                            x: target.0,
                            ground_y: junction_y - local_y + ground_delta,
                            z: target.2,
                            delta_y,
                            rigid: candidate_rigid,
                        });
                        self.pieces.push(child);
                        self.junctions.push(vec![Junction {
                            x: jigsaw.pos.0,
                            ground_y: junction_y - cj.pos.1 + candidate_ground,
                            z: jigsaw.pos.2,
                            delta_y: -delta_y,
                            rigid,
                        }]);
                        if depth < self.structure.max_depth {
                            self.arrivals += 1;
                            self.queue.push(Pending {
                                priority: jigsaw.placement_priority,
                                order: std::cmp::Reverse(self.arrivals),
                                piece: self.pieces.len() - 1,
                                free: space,
                                depth: depth + 1,
                            });
                        }
                        continue 'jigsaws;
                    }
                }
            }
        }
    }
}

/// Départ d'une structure : générateur après le tirage de la pièce de départ, pièce de départ posée, alias,
/// position de génération (centre de la boîte de départ, à la hauteur tirée).
struct Start {
    rng: JavaRandom,
    piece: Piece,
    aliases: HashMap<String, String>,
    point: (i32, i32, i32),
}

impl JigsawStructure {
    /// Pièce de départ du chunk candidat `(cx, cz)` (0xd2ff960 puis 0xd2fe510), `None` si le pool de départ
    /// tire l'élément vide ou si la pièce sort des marges du monde.
    fn start(&self, seed: u64, cx: i32, cz: i32) -> Option<Start> {
        let data: &JigsawData = self.data;
        let mut rng = JavaRandom::new(0);
        rng.set_large_feature_seed(seed, cx, cz);
        let start_y = match self.start_height {
            StartHeight::Uniform(lo, hi) => rng.next_int(hi - lo + 1) + lo,
            StartHeight::Constant(y) => y,
        };
        let pos = (cx * 16, start_y, cz * 16);
        let aliases = aliases(data, seed, pos);
        let rot = Rotation::from_quarters(rng.next_int(4) as usize);
        let pool = &data.pools.get(self.start_pool)?.elements;
        let element = pool[rng.next_int(pool.len() as i32) as usize].clone();
        if matches!(element.kind, ElementKind::Empty) {
            return None;
        }
        let mut piece = Piece::new(element, pos, rot, 0);
        let bb = piece.bb;
        // Centre de la boîte comme BDS : `x0 + (x1 - x0 + 1) / 2`.
        let centre_x = bb.x0 + (bb.x1 - bb.x0 + 1) / 2;
        let centre_z = bb.z0 + (bb.z1 - bb.z0 + 1) / 2;
        let y = if self.project_to_surface {
            start_y + first_free_height(seed, centre_x, centre_z)
        } else {
            start_y
        };
        // Le bas de la pièce de départ (hauteur au sol 1) va à la hauteur de départ moins un.
        piece.shift_y(y - (bb.y0 + piece.ground_delta));
        let (bottom, top) = self.padding;
        if piece.bb.y0 < WORLD_MIN_Y + bottom || piece.bb.y1 > WORLD_MAX_Y - top {
            return None;
        }
        Some(Start {
            rng,
            piece,
            aliases,
            point: (centre_x, y, centre_z),
        })
    }

    /// Position de génération du chunk candidat `(cx, cz)`, où BDS lit le biome de la structure.
    pub fn generation_point(&self, seed: u64, cx: i32, cz: i32) -> Option<(i32, i32, i32)> {
        self.start(seed, cx, cz).map(|s| s.point)
    }

    /// Assemble la structure du chunk candidat `(cx, cz)`.
    fn assemble(&self, seed: u64, cx: i32, cz: i32) -> Option<Layout> {
        self.expand(seed, self.start(seed, cx, cz)?)
    }

    fn expand(&self, seed: u64, start: Start) -> Option<Layout> {
        let Start {
            mut rng,
            piece,
            aliases,
            point,
        } = start;
        let (d, v) = self.max_distance;
        let (bottom, top) = self.padding;
        let outer = BoundingBox {
            x0: point.0 - d,
            y0: (point.1 - v).max(WORLD_MIN_Y + bottom),
            z0: point.2 - d,
            x1: point.0 + d,
            y1: (point.1 + v + 1).min(WORLD_MAX_Y - top) - 1,
            z1: point.2 + d,
        };
        let start_bb = piece.bb;
        let mut placer = Placer {
            structure: self,
            seed,
            data: self.data,
            aliases: &aliases,
            rng: &mut rng,
            pieces: vec![piece],
            junctions: vec![Vec::new()],
            free: vec![FreeSpace {
                outer,
                taken: vec![start_bb],
            }],
            queue: BinaryHeap::new(),
            arrivals: 0,
        };
        if self.max_depth > 0 {
            placer.queue.push(Pending {
                priority: 0,
                order: std::cmp::Reverse(0),
                piece: 0,
                free: 0,
                depth: 0,
            });
            while let Some(p) = placer.queue.pop() {
                placer.try_placing_children(p.piece, p.free, p.depth);
            }
        }
        let Placer {
            pieces, junctions, ..
        } = placer;
        let mut bounds = pieces[0].bb;
        for p in &pieces[1..] {
            bounds.x0 = bounds.x0.min(p.bb.x0);
            bounds.y0 = bounds.y0.min(p.bb.y0);
            bounds.z0 = bounds.z0.min(p.bb.z0);
            bounds.x1 = bounds.x1.max(p.bb.x1);
            bounds.y1 = bounds.y1.max(p.bb.y1);
            bounds.z1 = bounds.z1.max(p.bb.z1);
        }
        Some(Layout {
            pieces,
            junctions,
            bounds,
        })
    }

    /// Structure du chunk candidat `(cx, cz)`, assemblée au premier appel.
    pub fn layout(&'static self, seed: u64, cx: i32, cz: i32) -> Option<Arc<Layout>> {
        let key = (self as *const Self as usize, seed, cx, cz);
        if let Some(l) = LAYOUTS.lock().unwrap().get(&key) {
            return l.clone();
        }
        let layout = self.assemble(seed, cx, cz).map(Arc::new);
        let mut cache = LAYOUTS.lock().unwrap();
        if cache.len() >= LAYOUT_CAPACITY {
            cache.clear();
        }
        cache.insert(key, layout.clone());
        layout
    }

    /// Pose dans le `canvas` la part des structures `starts` (chunks candidats acceptés) qui tombe dans son
    /// chunk.
    pub fn build(&'static self, canvas: &mut Canvas, starts: &[(i32, i32)]) {
        let (cx, cz) = (canvas.chunk_x, canvas.chunk_z);
        for &(sx, sz) in starts {
            let Some(layout) = self.layout(canvas.seed, sx, sz) else {
                continue;
            };
            if !layout.bounds.near_chunk(cx, cz) {
                continue;
            }
            for piece in &layout.pieces {
                if piece.bb.near_chunk(cx, cz) {
                    place_piece(canvas, self.data, piece);
                }
            }
        }
    }
}

type LayoutCache = HashMap<(usize, u64, i32, i32), Option<Arc<Layout>>>;
static LAYOUTS: LazyLock<Mutex<LayoutCache>> = LazyLock::new(|| Mutex::new(HashMap::new()));
const LAYOUT_CAPACITY: usize = 64;

/// Bloc posé par une liste de processeurs : première règle vérifiée (`RuleProcessor` de Java), avec un
/// générateur propre à la position du bloc (0xd2be660).
fn apply_rules(rules: &[Rule], block: u32, world: u32, pos: (i32, i32, i32)) -> u32 {
    if rules.is_empty() {
        return block;
    }
    let mut rng = JavaRandom::at_position(pos.0, pos.1, pos.2);
    for rule in rules {
        let test =
            |p: &Option<super::jigsaw::BlockPredicate>, id: u32, rng: &mut JavaRandom| match p {
                None => true,
                Some(p) => p.matches(id) && p.probability.is_none_or(|pr| rng.next_float() < pr),
            };
        if test(&rule.input, block, &mut rng) && test(&rule.location, world, &mut rng) {
            return rule.output;
        }
    }
    block
}

/// Bloc plein pour `StructureTemplate.addToLists` de Java (`isCollisionShapeFullBlock`) : forme de collision de
/// BDS faite d'un seul cube entier (un mur, une marmite ou la boue n'en sont pas).
fn full_collision(block: u32) -> bool {
    matches!(
        crate::projectile::ray::collision_boxes(block),
        [b] if b.min == [0.0; 3] && b.max == [1.0; 3]
    )
}

/// `Mth.getSeed(x, y, z)` de Java : `x × 3129871` calculé sur 32 bits, puis sur 64 bits.
fn java_position_seed(x: i32, y: i32, z: i32) -> u64 {
    let l =
        (x.wrapping_mul(3_129_871) as i64 ^ (z as i64).wrapping_mul(116_129_781) ^ y as i64) as u64;
    l.wrapping_mul(l.wrapping_mul(42_317_861).wrapping_add(11)) >> 16
}

/// Blocs d'une pièce changés par les processeurs `capped` de son élément (`CappedProcessor.finalizeProcessing`),
/// par position locale dans le gabarit.
///
/// Java passe la liste entière des blocs du gabarit, une fois traitée par les autres processeurs, dans l'ordre du
/// chargement (`StructureTemplate.buildInfoList`) : blocs pleins, puis blocs de forme particulière (air compris),
/// puis blocs à étiquette `nbt` (blocs puzzle compris, retirés si leur état final est le vide de structure),
/// chaque groupe trié par y, x puis z. Le générateur est `RandomSource.create(graine).forkPositional().at(origine
/// de la pièce)` ; les indices de la liste sont mélangés (`Util.toShuffledList`), et les blocs pris dans cet
/// ordre passent dans les règles du processeur jusqu'à `limit` blocs changés.
///
/// Le générateur de position est `Mth.getSeed` de Java, multiplication de x sur 32 bits comprise : chez BDS, une
/// pièce au-delà de x = ±686 tire autrement qu'avec [`position_seed`] (mesuré sur deux ruines de sentier).
///
/// shortcut: le sable et le gravier suspects posés ici n'ont pas de block entity (mc-rs n'en a pas pour les blocs
/// à brosser), leur butin n'est pas posé ; à reprendre avec le pinceau, comme pour les pyramides du désert.
fn capped_blocks(
    seed: u64,
    data: &JigsawData,
    piece: &Piece,
    tpl: &template::Template,
) -> HashMap<(i32, i32, i32), u32> {
    let mut out = HashMap::new();
    let Some(list) = piece
        .element
        .processors
        .as_ref()
        .and_then(|p| data.capped.get(p))
    else {
        return out;
    };
    let rules = data.rules(&piece.element);
    let rot = piece.rot;
    let void = BLOCKS.get("minecraft:structure_void");
    // (groupe, position locale, état Java)
    let mut entries: Vec<(u8, (i32, i32, i32), usize)> = tpl
        .blocks
        .iter()
        .map(|b| {
            let group = if b.nbt.is_some() {
                2
            } else if full_collision(BLOCK_TABLE.block(b.state, Rotation::None, false)) {
                0
            } else {
                1
            };
            (group, b.pos, b.state)
        })
        .chain(
            tpl.jigsaws
                .iter()
                .filter(|j| BLOCK_TABLE.block(j.final_state, rot, false) != void)
                .map(|j| (2, j.pos, j.final_state)),
        )
        .collect();
    entries.sort_by_key(|&(group, (x, y, z), _)| (group, y, x, z));
    let mut blocks: Vec<u32> = entries
        .iter()
        .map(|&(_, local, state)| {
            let block = BLOCK_TABLE.block(state, rot, false);
            apply_rules(rules, block, BLOCKS.air, world_pos(piece.pos, rot, local))
        })
        .collect();
    let factory = JavaRandom::new(seed).next_long();
    for capped in list {
        if capped.limit == 0 || blocks.is_empty() {
            continue;
        }
        let (px, py, pz) = piece.pos;
        let mut rng = JavaRandom::new(java_position_seed(px, py, pz) ^ factory);
        let limit = capped.limit.min(blocks.len());
        let mut order: Vec<usize> = (0..blocks.len()).collect();
        shuffle(&mut order, &mut rng);
        let mut changed = 0;
        for k in order {
            if changed >= limit {
                break;
            }
            let pos = world_pos(piece.pos, rot, entries[k].1);
            let result = apply_rules(&capped.rules, blocks[k], BLOCKS.air, pos);
            if result != blocks[k] {
                blocks[k] = result;
                out.insert(entries[k].1, result);
                changed += 1;
            }
        }
    }
    out
}

/// Pose dans le chunk du `canvas` la part d'une pièce (`SinglePoolElement.place`) : blocs du gabarit (air
/// compris), puis blocs puzzle remplacés par leur état final, chacun passé dans les processeurs de l'élément ;
/// un bloc protégé du monde reste en place.
pub(super) fn place_piece(canvas: &mut Canvas, data: &JigsawData, piece: &Piece) {
    let ElementKind::Single(tpl) = &piece.element.kind else {
        return;
    };
    let rules = data.rules(&piece.element);
    let capped = capped_blocks(canvas.seed, data, piece, tpl);
    let protected: &[u32] = piece
        .element
        .processors
        .as_ref()
        .and_then(|p| data.protected.get(p))
        .map_or(&[], Vec::as_slice);
    let rot = piece.rot;
    let air = BLOCKS.air;
    let put = |canvas: &mut Canvas, local: (i32, i32, i32), state: usize| -> Option<u32> {
        let (x, y, z) = world_pos(piece.pos, rot, local);
        if !canvas.near(x, z) {
            return None;
        }
        // Juste au-delà du bord, le bloc n'est gardé que comme voisin (angles des escaliers, raccords).
        // shortcut: le terrain du chunk voisin y est lu comme de l'air (bloc protégé, règle sur le bloc en
        // place), à reprendre si un écart de raccord apparaît au bord d'un chunk.
        let world = canvas.get(x, y, z);
        if world.is_some_and(|w| protected.contains(&w)) {
            return None;
        }
        let block = BLOCK_TABLE.block(state, rot, false);
        if !piece.element.single && block == air {
            return None;
        }
        let block = match capped.get(&local) {
            Some(&b) => b,
            None => apply_rules(rules, block, world.unwrap_or(air), (x, y, z)),
        };
        canvas.set(x, y, z, block);
        world.map(|_| block)
    };
    for b in &tpl.blocks {
        let Some(block) = put(canvas, b.pos, b.state) else {
            continue;
        };
        let (x, y, z) = world_pos(piece.pos, rot, b.pos);
        // shortcut: graine de butin tirée de la position. BDS la tire, pour chaque conteneur qui a une table, dans
        // le générateur passé à la pose du gabarit (0xd3ad660, appel virtuel en +0x20), dont la source n'est pas
        // retrouvée : ni le générateur du chunk, ni celui de la décoration de Java (relevé sur 106 conteneurs) ;
        // à reprendre si ce générateur est retrouvé.
        if let Some(be) = from_template(b, block, [x, y, z], position_seed(x, y, z) as u32) {
            canvas.add_block_entity(be);
        }
    }
    for j in &tpl.jigsaws {
        if BLOCK_TABLE.block(j.final_state, rot, false) == BLOCKS.get("minecraft:structure_void") {
            continue;
        }
        put(canvas, j.pos, j.final_state);
    }
}

mod command;
pub(crate) use command::{placement, Request};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trial_chamber_pools_load() {
        let data: &JigsawData = &TRIAL_CHAMBERS_DATA;
        let hallway = data.pool("minecraft:trial_chambers/hallway").unwrap();
        // 24 éléments chez BDS : 15 de poids 1, 8 chambres de poids 150 (sans les rencontres de Java) et
        // `rubble_chamber` de poids 10.
        assert_eq!(hallway.elements.len(), 15 + 8 * 150 + 10);
        // Seul le pot vide est introuvable : BDS écrit son nom `EMPTY_pot`.
        let missing: Vec<&str> = data
            .pools
            .values()
            .flat_map(|p| &p.elements)
            .filter(|e| matches!(e.kind, ElementKind::Missing))
            .map(|e| e.name.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        assert_eq!(missing, ["minecraft:trial_chambers/decor/EMPTY_pot#raw"]);
        assert_eq!(data.aliases.len(), 3);
    }

    /// `Mth.getSeed` de Java, sur les 48 bits que lit `java.util.Random` : x × 3129871 déborde sur 32 bits
    /// dès |x| > 686 (valeurs calculées avec l'arithmétique de Java).
    #[test]
    fn java_position_seed_overflows_like_java() {
        const MASK: u64 = (1 << 48) - 1;
        assert_eq!(java_position_seed(1847, 53, -1403) & MASK, 832_699_246_978);
        assert_eq!(
            java_position_seed(-170, 42, 1861) & MASK,
            259_626_925_199_204
        );
        assert_eq!(
            java_position_seed(-170, 42, 1861),
            position_seed(-170, 42, 1861)
        );
        assert_ne!(
            java_position_seed(1847, 53, -1403),
            position_seed(1847, 53, -1403)
        );
    }

    #[test]
    fn trail_ruin_pools_load() {
        let data: &JigsawData = &TRAIL_RUINS_DATA;
        assert_eq!(data.pools.len(), 7);
        assert_eq!(
            data.pool("minecraft:trail_ruins/tower")
                .unwrap()
                .elements
                .len(),
            5
        );
        // Tous les gabarits des pools sont présents.
        assert!(data
            .pools
            .values()
            .flat_map(|p| &p.elements)
            .all(|e| !matches!(e.kind, ElementKind::Missing)));
        // Les sorties des processeurs sont des blocs de la palette.
        let rules = &data.processors["minecraft:trail_ruins_houses_archaeology"];
        assert_eq!(rules.len(), 3);
        assert!(rules.iter().all(|r| r.output != BLOCKS.air));
    }

    /// Emprise des blocs de trois chambres relevées sur BDS 1.26.66 (graine 4817747595384169343, tuf taillé et
    /// cuivre ciré) : elle doit être celle de l'assemblage.
    #[test]
    fn trial_chamber_bounds_match_bds() {
        let seed = 4_817_747_595_384_169_343;
        for ((cx, cz), (x0, y0, z0, x1, y1, z1)) in [
            ((-197, -93), (-3163, -46, -1540, -3072, 3, -1441)),
            ((-199, 19), (-3190, -49, 252, -3104, 10, 347)),
            ((-86, -187), (-1424, -42, -2998, -1324, 27, -2912)),
        ] {
            let b = TRIAL_CHAMBERS.layout(seed, cx, cz).unwrap().bounds;
            assert_eq!(
                (b.x0, b.y0, b.z0, b.x1, b.y1, b.z1),
                (x0, y0, z0, x1, y1, z1)
            );
        }
    }

    /// Contenu des générateurs d'épreuves des trois chambres relevées sur BDS 1.26.66 (`normal_config` des block
    /// entities) : alias tirés avec `Mth.getSeed` de Java.
    #[test]
    fn trial_spawner_aliases_match_bds() {
        let seed = 4_817_747_595_384_169_343;
        for ((cx, cz), melee, small_melee) in [
            ((-197, -93), "spider", "slime"),
            ((-199, 19), "zombie", "baby_zombie"),
            ((-86, -187), "zombie", "silverfish"),
        ] {
            let start = TRIAL_CHAMBERS.start(seed, cx, cz).unwrap();
            let target = |alias: &str| {
                let key = format!("minecraft:trial_chambers/spawner/contents/{alias}");
                start.aliases[&key].rsplit('/').next().unwrap().to_string()
            };
            assert_eq!(target("ranged"), "poison_skeleton");
            assert_eq!(target("slow_ranged"), "poison_skeleton");
            assert_eq!(target("melee"), melee);
            assert_eq!(target("small_melee"), small_melee);
        }
    }

    /// Structures puzzle portées de Java d'une graine autour de l'origine (chunk de départ, emprise, nombre de
    /// pièces), lancé à la demande pour choisir des zones à relever sur BDS : `MCRS_DUMP_SEED=<graine>
    /// MCRS_RADIUS=<chunks> MCRS_KIND=<trial_chambers | trail_ruins> cargo test --release -p mc-rs-server
    /// list_jigsaw_structures -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn list_jigsaw_structures() {
        use super::super::biome_ok;
        let seed: u64 = std::env::var("MCRS_DUMP_SEED").unwrap().parse().unwrap();
        let radius: i32 = std::env::var("MCRS_RADIUS").unwrap().parse().unwrap();
        let kind = std::env::var("MCRS_KIND").unwrap();
        let structure = ALL.iter().find(|s| s.kind.locate_name() == kind).unwrap();
        let probe = crate::world::worldgen::noise_chunk::BiomeProbe::new(seed);
        let spread = structure.kind.spread();
        for rx in spread.region_of(-radius)..=spread.region_of(radius) {
            for rz in spread.region_of(-radius)..=spread.region_of(radius) {
                let (sx, sz) = spread.candidate(seed, rx, rz);
                if !biome_ok(&probe, structure.kind, sx, sz) {
                    continue;
                }
                let Some(l) = structure.layout(seed, sx, sz) else {
                    continue;
                };
                let b = l.bounds;
                println!(
                    "{sx},{sz} pièces {} emprise x {}..{} y {}..{} z {}..{} chunks {},{} {},{}",
                    l.pieces.len(),
                    b.x0,
                    b.x1,
                    b.y0,
                    b.y1,
                    b.z0,
                    b.z1,
                    b.x0 >> 4,
                    b.z0 >> 4,
                    b.x1 >> 4,
                    b.z1 >> 4
                );
            }
        }
    }
}

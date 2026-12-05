//! Structures puzzle de BDS portées de Java (`br::worldgen::JigsawStructure`, vtable 0xf4604f0) : chambres
//! d'épreuves. Les villages suivent l'assemblage « legacy » de Bedrock ([`super::jigsaw`]) ; ces structures-ci
//! reprennent `JigsawPlacement` de Java 1.21, avec son générateur.
//!
//! Relevé dans BDS 1.26.52.3 (Linux, adresses de l'image) :
//!
//! - générateur (`br::worldgen::WorldGenRandom`, vtable 0xf45e800) : le `java.util.Random` de Java, semé par
//!   `setLargeFeatureSeed(graine, cx, cz)` (0xd2f20d0, 0xd2e1550) ;
//! - point de départ (vtable + 0x10, 0xd2ff960) : hauteur tirée par le fournisseur de hauteurs, alias des
//!   pools (0xd33ec10), puis pièce de départ (0xd2fe510) : rotation `nextInt(4)`, élément tiré dans le pool de
//!   départ, boîte descendue pour que son bas soit à la hauteur tirée moins un ;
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
use super::place::{fill_loot, world_pos};
use super::template::{self, Rotation, BLOCK_TABLE};
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::block_registry::BLOCKS;
use crate::world::worldgen::rng::{position_seed, JavaRandom};

/// Bas et haut (exclu) du monde de l'overworld.
const WORLD_MIN_Y: i32 = -64;
const WORLD_MAX_Y: i32 = 320;

/// Réglages d'une structure puzzle (`JigsawStructure` de Java).
pub(super) struct JigsawStructure {
    pub data: &'static LazyLock<JigsawData>,
    pub start_pool: &'static str,
    pub max_depth: i32,
    /// `max_distance_from_center` (horizontal et vertical).
    pub max_distance: i32,
    /// Hauteur de départ uniforme, bornes comprises.
    pub start_height: (i32, i32),
    /// `dimension_padding` (bas, haut).
    pub padding: (i32, i32),
}

static TRIAL_CHAMBERS_DATA: LazyLock<JigsawData> = LazyLock::new(|| {
    JigsawData::parse(
        template::data_file("pools/trial_chambers.json").expect("pools des chambres d'épreuves"),
    )
});

/// Chambres d'épreuves (0xd328f81 : pool `trial_chambers/chamber/end`, profondeur 20, hauteur de -40 à -20,
/// distance 116, marge de 10 en bas et en haut, pas de projection sur une carte de hauteurs).
pub(super) static TRIAL_CHAMBERS: JigsawStructure = JigsawStructure {
    data: &TRIAL_CHAMBERS_DATA,
    start_pool: "minecraft:trial_chambers/chamber/end",
    max_depth: 20,
    max_distance: 116,
    start_height: (-40, -20),
    padding: (10, 10),
};

/// Chunks au plus entre le chunk de départ et une pièce : la distance au centre plus la demi-largeur de la pièce
/// de départ.
pub(super) const REACH: i32 = 9;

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
/// `java.util.Random(graine)`, puis son générateur de position (`nextLong`) placé en `pos`.
fn aliases(data: &JigsawData, seed: u64, pos: (i32, i32, i32)) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if data.aliases.is_empty() {
        return out;
    }
    let factory = JavaRandom::new(seed).next_long();
    let mut rng = JavaRandom::new(position_seed(pos.0, pos.1, pos.2) ^ factory);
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
        let min_y = piece.bb.y0;
        let mut inner: Option<usize> = None;
        let jigsaws = shuffled_jigsaws(&piece.element, piece.pos, piece.rot, self.rng);
        'jigsaws: for jigsaw in &jigsaws {
            let (dx, dy, dz) = jigsaw.facing.offset();
            let target = (jigsaw.pos.0 + dx, jigsaw.pos.1 + dy, jigsaw.pos.2 + dz);
            let local_y = jigsaw.pos.1 - min_y;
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
                        // shortcut: seuls les éléments rigides sont gérés (tous ceux des chambres d'épreuves), à
                        // reprendre avec la hauteur de surface (`getFirstFreeHeight`) pour les ruines de sentier.
                        let candidate_y = min_y + delta_y;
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
                        } else {
                            candidate_y + cj.pos.1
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
        let (lo, hi) = self.start_height;
        let y = rng.next_int(hi - lo + 1) + lo;
        let pos = (cx * 16, y, cz * 16);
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
        // Le bas de la pièce de départ (hauteur au sol 1) va à la hauteur tirée moins un.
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
        let Start {
            mut rng,
            piece,
            aliases,
            point,
        } = self.start(seed, cx, cz)?;
        let d = self.max_distance;
        let (bottom, top) = self.padding;
        let outer = BoundingBox {
            x0: point.0 - d,
            y0: (point.1 - d).max(WORLD_MIN_Y + bottom),
            z0: point.2 - d,
            x1: point.0 + d,
            y1: (point.1 + d + 1).min(WORLD_MAX_Y - top) - 1,
            z1: point.2 + d,
        };
        let start_bb = piece.bb;
        let mut placer = Placer {
            structure: self,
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
            if !layout.bounds.touches_chunk(cx, cz) {
                continue;
            }
            for piece in &layout.pieces {
                if piece.bb.touches_chunk(cx, cz) {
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
                Some(p) => {
                    BLOCKS.name_for(id) == Some(p.block.as_str())
                        && p.probability.is_none_or(|pr| rng.next_float() < pr)
                }
            };
        if test(&rule.input, block, &mut rng) && test(&rule.location, world, &mut rng) {
            return rule.output;
        }
    }
    block
}

/// Pose dans le chunk du `canvas` la part d'une pièce (`SinglePoolElement.place`) : blocs du gabarit (air
/// compris), puis blocs puzzle remplacés par leur état final, chacun passé dans les processeurs de l'élément ;
/// un bloc protégé du monde reste en place.
fn place_piece(canvas: &mut Canvas, data: &JigsawData, piece: &Piece) {
    let ElementKind::Single(tpl) = &piece.element.kind else {
        return;
    };
    let rules = data.rules(&piece.element);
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
        if !canvas.contains(x, z) {
            return None;
        }
        let world = canvas.get(x, y, z)?;
        if protected.contains(&world) {
            return None;
        }
        let block = BLOCK_TABLE.block(state, rot, false);
        if !piece.element.single && block == air {
            return None;
        }
        let block = apply_rules(rules, block, world, (x, y, z));
        canvas.set(x, y, z, block);
        Some(block)
    };
    for b in &tpl.blocks {
        let Some(block) = put(canvas, b.pos, b.state) else {
            continue;
        };
        let Some(table) = &b.loot_table else {
            continue;
        };
        let kind = match BLOCKS.name_for(block) {
            Some("minecraft:chest") => BlockEntityKind::Chest,
            Some("minecraft:barrel") => BlockEntityKind::Barrel,
            _ => continue,
        };
        let (x, y, z) = world_pos(piece.pos, rot, b.pos);
        let mut be = BlockEntity::new(kind, [x, y, z]);
        // shortcut: graine de butin tirée de la position, et non du générateur de la pièce comme Java ; à
        // reprendre avec les block entities des chambres (générateurs d'épreuves, coffres-forts, pots).
        fill_loot(&mut be, table, position_seed(x, y, z) as u32);
        canvas.add_block_entity(be);
    }
    for j in &tpl.jigsaws {
        if BLOCK_TABLE.block(j.final_state, rot, false) == BLOCKS.get("minecraft:structure_void") {
            continue;
        }
        put(canvas, j.pos, j.final_state);
    }
}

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

    /// Chambres d'épreuves d'une graine autour de l'origine (chunk de départ, emprise, nombre de pièces), lancé
    /// à la demande pour choisir des zones à relever sur BDS : `MCRS_DUMP_SEED=<graine> MCRS_RADIUS=<chunks>
    /// cargo test --release -p mc-rs-server list_trial_chambers -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn list_trial_chambers() {
        use super::super::biome_ok;
        use super::super::placement::GridStructure;
        let seed: u64 = std::env::var("MCRS_DUMP_SEED").unwrap().parse().unwrap();
        let radius: i32 = std::env::var("MCRS_RADIUS").unwrap().parse().unwrap();
        let probe = crate::world::worldgen::noise_chunk::BiomeProbe::new(seed);
        let spread = GridStructure::TrialChambers.spread();
        for rx in spread.region_of(-radius)..=spread.region_of(radius) {
            for rz in spread.region_of(-radius)..=spread.region_of(radius) {
                let (sx, sz) = spread.candidate(seed, rx, rz);
                if !biome_ok(&probe, GridStructure::TrialChambers, sx, sz) {
                    continue;
                }
                let Some(l) = TRIAL_CHAMBERS.layout(seed, sx, sz) else {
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

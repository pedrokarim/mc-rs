//! Moteur d'éclairage, porté de PMMP `world/light/` (`LightUpdate`, `BlockLightUpdate`, `SkyLightUpdate`,
//! `LightPopulationTask`) et `world/format/LightArray.php`.
//!
//! Chaque chunk garde, par sous-chunk, la lumière des blocs et la lumière du ciel (0 à 15), et une carte des
//! hauteurs : la première hauteur, au-dessus du plus haut bloc qui arrête la lumière directe du ciel, où le ciel
//! éclaire à 15. Le client Bedrock calcule sa propre lumière : celle-ci ne sert qu'au jeu côté serveur
//! (croissance des cultures, apparition des mobs, fonte de la glace et de la neige, capteur de lumière).
//!
//! - À l'arrivée d'un chunk (lu sur disque ou généré), [`populate`] calcule toute sa lumière dans le worker
//!   qui le charge, comme `LightPopulationTask` (le chunk est éclairé seul, sans ses voisins).
//! - Quand un bloc change, [`LightUpdate::recalculate_node`] (PMMP `World::updateAllLight`) prépare les cases
//!   à revoir ; la propagation ([`LightUpdate::execute`]) se fait une fois par tick de jeu
//!   (PMMP `World::executeQueuedLightUpdates`).
//!
//! Seul l'Overworld a de la lumière du ciel (même choix que l'ancienne approximation de `BlockWorld`).

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::LazyLock;

use crate::block::physics;
use crate::world::block_registry::BLOCKS;
use crate::world::chunk_serializer::SubChunk;

/// PMMP `LightUpdate::BASE_LIGHT_FILTER` : la lumière perd au moins 1 par case.
pub const BASE_LIGHT_FILTER: u8 = 1;

/// Décalages des six faces, dans l'ordre de PMMP `Facing::OFFSET` (bas, haut, nord, sud, ouest, est) ; la face
/// opposée de `i` est `i ^ 1`.
const OFFSETS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

/// Les deux sortes de lumière.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightKind {
    Block,
    Sky,
}

/// Lumière filtrée par un état (PMMP `RuntimeBlockStateRegistry::$lightFilter` : filtre du bloc + 1, au plus
/// 15). Le filtre vient de BDS (`block/physics.rs`).
pub fn light_filter(id: u32) -> u8 {
    (physics::light_dampening(id) + BASE_LIGHT_FILTER).min(15)
}

/// Lumière émise par un état (PMMP `$light`).
pub fn light_emission(id: u32) -> u8 {
    physics::light_emission(id)
}

/// L'état arrête-t-il la lumière directe du ciel ? PMMP `Block::blocksDirectSkyLight` : tout bloc qui filtre la
/// lumière, plus les feuilles et la toile d'araignée (`Leaves`, `Cobweb`).
pub fn blocks_direct_sky_light(id: u32) -> bool {
    static DIFFUSERS: LazyLock<Vec<bool>> = LazyLock::new(|| {
        let count = crate::world::block_registry_data::PALETTE_STATE_COUNT as usize;
        (0..count as u32)
            .map(|id| {
                BLOCKS
                    .name_for(id)
                    .is_some_and(|name| name.ends_with("leaves") || name == "minecraft:web")
            })
            .collect()
    });
    physics::light_dampening(id) > 0 || DIFFUSERS.get(id as usize).copied().unwrap_or(false)
}

/// Le passage de `old` à `new` peut-il changer la lumière ? Sinon `ChunkCache::set_block` saute la mise à jour
/// (PMMP la lance à chaque bloc posé ; elle ne changerait aucune case).
pub fn changes_light(old: u32, new: u32) -> bool {
    light_filter(old) != light_filter(new)
        || light_emission(old) != light_emission(new)
        || blocks_direct_sky_light(old) != blocks_direct_sky_light(new)
}

/// Lumière d'un sous-chunk, un demi-octet par case (PMMP `LightArray`). Un tableau uniforme n'occupe pas de
/// mémoire tant qu'aucune case ne change.
#[derive(Debug, Clone)]
pub struct LightArray {
    data: Option<Box<[u8; 2048]>>,
    fill: u8,
}

impl LightArray {
    /// Tableau dont toutes les cases valent `level` (PMMP `LightArray::fill`).
    pub const fn filled(level: u8) -> Self {
        Self {
            data: None,
            fill: level,
        }
    }

    #[inline]
    fn index(x: usize, y: usize, z: usize) -> usize {
        (x << 8) | (z << 4) | y
    }

    /// Niveau d'une case (coordonnées locales 0 à 15).
    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> u8 {
        match &self.data {
            None => self.fill,
            Some(data) => {
                let i = Self::index(x, y, z);
                (data[i >> 1] >> ((i & 1) << 2)) & 0x0f
            }
        }
    }

    /// Fixe le niveau d'une case.
    #[inline]
    pub fn set(&mut self, x: usize, y: usize, z: usize, level: u8) {
        let level = level.min(15);
        let data = match &mut self.data {
            Some(data) => data,
            None if level == self.fill => return,
            None => self
                .data
                .insert(Box::new([self.fill | (self.fill << 4); 2048])),
        };
        let i = Self::index(x, y, z);
        let shift = (i & 1) << 2;
        data[i >> 1] = (data[i >> 1] & !(0x0f << shift)) | (level << shift);
    }
}

/// Lumière d'un chunk : tableaux de chaque sous-chunk de la dimension et carte des hauteurs.
#[derive(Debug, Clone)]
pub struct ChunkLight {
    pub block: Vec<LightArray>,
    pub sky: Vec<LightArray>,
    /// Par colonne (`(z << 4) | x`), hauteur à partir de laquelle le ciel éclaire directement (PMMP
    /// `HeightArray`).
    height_map: Box<[i32; 256]>,
}

impl ChunkLight {
    /// Lumière éteinte d'un chunk de `sub_chunks` sous-chunks.
    pub fn dark(sub_chunks: usize, min_y: i32) -> Self {
        Self {
            block: vec![LightArray::filled(0); sub_chunks],
            sky: vec![LightArray::filled(0); sub_chunks],
            height_map: Box::new([min_y; 256]),
        }
    }

    fn array(&self, kind: LightKind, sub: usize) -> Option<&LightArray> {
        match kind {
            LightKind::Block => self.block.get(sub),
            LightKind::Sky => self.sky.get(sub),
        }
    }

    fn array_mut(&mut self, kind: LightKind, sub: usize) -> Option<&mut LightArray> {
        match kind {
            LightKind::Block => self.block.get_mut(sub),
            LightKind::Sky => self.sky.get_mut(sub),
        }
    }

    /// Hauteur de la colonne (coordonnées locales).
    pub fn height(&self, x: usize, z: usize) -> i32 {
        self.height_map[(z << 4) | x]
    }

    pub fn set_height(&mut self, x: usize, z: usize, height: i32) {
        self.height_map[(z << 4) | x] = height;
    }
}

/// Bornes verticales d'une dimension : `min_y` compris, `max_y` exclu (PMMP `World::Y_MIN`, `World::Y_MAX`).
#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    pub min_y: i32,
    pub max_y: i32,
}

impl Bounds {
    pub fn for_dimension(dimension: i32) -> Self {
        crate::dimensions::DimensionId::from_id(dimension)
            .map(|d| Self {
                min_y: d.min_y(),
                max_y: d.max_y(),
            })
            .unwrap_or(Self {
                min_y: -64,
                max_y: 320,
            })
    }

    pub fn sub_chunks(&self) -> usize {
        ((self.max_y - self.min_y) / 16) as usize
    }

    /// Indice du sous-chunk de `y`, `None` hors des bornes.
    #[inline]
    pub fn sub(&self, y: i32) -> Option<usize> {
        (self.min_y..self.max_y)
            .contains(&y)
            .then(|| ((y - self.min_y) >> 4) as usize)
    }

    /// Y local (0 à 15) dans son sous-chunk.
    #[inline]
    pub fn local_y(&self, y: i32) -> usize {
        ((y - self.min_y) & 15) as usize
    }
}

/// Seule la lumière du ciel de l'Overworld est calculée.
pub fn has_sky_light(dimension: i32) -> bool {
    dimension == 0
}

/// Accès du moteur aux chunks (PMMP `SubChunkExplorer` sur un `ChunkManager`). Une position est valide si son
/// chunk est présent et si elle est dans les bornes verticales.
pub trait LightStore {
    fn bounds(&self) -> Bounds;
    fn has_chunk(&self, cx: i32, cz: i32) -> bool;
    /// Bloc (première couche) d'une position valide.
    fn block(&self, x: i32, y: i32, z: i32) -> u32;
    /// Lumière d'une position valide.
    fn light(&self, kind: LightKind, x: i32, y: i32, z: i32) -> u8;
    fn set_light(&mut self, kind: LightKind, x: i32, y: i32, z: i32, level: u8);
    /// Hauteur de la colonne d'un chunk présent.
    fn height(&self, x: i32, z: i32) -> i32;
    fn set_height(&mut self, x: i32, z: i32, height: i32);
    /// Plus haut bloc non vide de la colonne (PMMP `Chunk::getHighestBlockAt`).
    fn highest_block(&self, x: i32, z: i32) -> Option<i32>;

    /// Remplit tout un sous-chunk (indice `sub`) d'un chunk présent (PMMP `setBlockLightArray(LightArray::fill)`).
    fn fill_sub_chunk(&mut self, kind: LightKind, cx: i32, cz: i32, sub: usize, level: u8) {
        let base_y = self.bounds().min_y + sub as i32 * 16;
        for x in 0..16 {
            for z in 0..16 {
                for y in 0..16 {
                    self.set_light(kind, (cx << 4) + x, base_y + y, (cz << 4) + z, level);
                }
            }
        }
    }

    fn is_valid(&self, x: i32, y: i32, z: i32) -> bool {
        self.bounds().sub(y).is_some() && self.has_chunk(x >> 4, z >> 4)
    }
}

/// Hachage des positions pour les files de propagation (pas besoin de la résistance aux collisions de SipHash).
#[derive(Default)]
struct PosHasher(u64);

impl Hasher for PosHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(5) ^ b as u64).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = (value ^ (value >> 29)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        self.0 ^= self.0 >> 32;
    }
}

type PosMap<V> = HashMap<u64, V, BuildHasherDefault<PosHasher>>;

/// Clé d'une position (PMMP `World::blockHash`).
#[inline]
fn pos_key(x: i32, y: i32, z: i32) -> u64 {
    ((x as u64 & 0x3ff_ffff) << 38) | ((y as u64 & 0xfff) << 26) | (z as u64 & 0x3ff_ffff)
}

/// Face d'où une case a reçu sa lumière : la propagation ne repart pas vers elle. `NONE` pour une case posée
/// directement (PMMP `spreadVisited[...] = true`).
const NONE: u8 = u8::MAX;

/// Mise à jour de lumière en attente (PMMP `LightUpdate` et ses deux sous-classes).
#[derive(Debug)]
pub struct LightUpdate {
    kind: LightKind,
    /// Cases à fixer, dans l'ordre (PMMP `$updateNodes`, indexé par position).
    nodes: Vec<([i32; 3], u8)>,
    index: HashMap<[i32; 3], usize>,
}

impl LightUpdate {
    pub fn new(kind: LightKind) -> Self {
        Self {
            kind,
            nodes: Vec::new(),
            index: HashMap::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// PMMP `LightUpdate::setAndUpdateLight`.
    pub fn set_and_update_light(&mut self, x: i32, y: i32, z: i32, level: u8) {
        let pos = [x, y, z];
        match self.index.get(&pos) {
            Some(&i) => self.nodes[i].1 = level,
            None => {
                self.index.insert(pos, self.nodes.len());
                self.nodes.push((pos, level));
            }
        }
    }

    /// PMMP `getEffectiveLight` ; la lumière du ciel vaut 15 au-dessus du monde (`SkyLightUpdate`).
    fn effective_light(&self, store: &impl LightStore, x: i32, y: i32, z: i32) -> u8 {
        if self.kind == LightKind::Sky && y >= store.bounds().max_y {
            return 15;
        }
        if store.is_valid(x, y, z) {
            store.light(self.kind, x, y, z)
        } else {
            0
        }
    }

    /// PMMP `getHighestAdjacentLight`.
    fn highest_adjacent_light(&self, store: &impl LightStore, x: i32, y: i32, z: i32) -> u8 {
        let mut adjacent = 0;
        for [ox, oy, oz] in OFFSETS {
            adjacent = adjacent.max(self.effective_light(store, x + ox, y + oy, z + oz));
            if adjacent == 15 {
                break;
            }
        }
        adjacent
    }

    /// Le bloc d'une position a changé : prépare les cases à revoir (PMMP `recalculateNode`).
    pub fn recalculate_node(&mut self, store: &mut impl LightStore, x: i32, y: i32, z: i32) {
        match self.kind {
            LightKind::Block => self.recalculate_block_node(store, x, y, z),
            LightKind::Sky => self.recalculate_sky_node(store, x, y, z),
        }
    }

    /// PMMP `BlockLightUpdate::recalculateNode`.
    fn recalculate_block_node(&mut self, store: &impl LightStore, x: i32, y: i32, z: i32) {
        if !store.is_valid(x, y, z) {
            return;
        }
        let block = store.block(x, y, z);
        let from_neighbours =
            self.highest_adjacent_light(store, x, y, z) as i32 - light_filter(block) as i32;
        let level = (light_emission(block) as i32).max(from_neighbours);
        self.set_and_update_light(x, y, z, level as u8);
    }

    /// PMMP `SkyLightUpdate::recalculateNode`.
    fn recalculate_sky_node(&mut self, store: &mut impl LightStore, x: i32, y: i32, z: i32) {
        if !store.is_valid(x, y, z) {
            return;
        }
        let old_height = store.height(x, z);
        let source = store.block(x, y, z);
        let y_plus_one = y + 1;

        let new_height = if y_plus_one == old_height {
            // Bloc changé juste sous la hauteur : retiré, ou remplacé par un bloc qui filtre autrement.
            let height = height_of_column(store, x, z);
            store.set_height(x, z, height);
            height
        } else if y_plus_one > old_height {
            // Bloc changé au-dessus de la hauteur.
            if blocks_direct_sky_light(source) {
                store.set_height(x, z, y_plus_one);
                y_plus_one
            } else {
                // Sans effet sur la lumière directe du ciel (verre posé ou retiré, par exemple).
                return;
            }
        } else {
            old_height
        };

        if new_height >= old_height {
            for i in (old_height..y).rev() {
                // Toute la lumière dessous est retirée, le recalcul des voisins fera le reste.
                self.set_and_update_light(x, i, z, 0);
            }
            // La case posée reprend la lumière de ses voisins, pour ne pas avoir à la lire pendant la propagation.
            let level =
                self.highest_adjacent_light(store, x, y, z) as i32 - light_filter(source) as i32;
            self.set_and_update_light(x, y, z, level.max(0) as u8);
        } else {
            // La hauteur baisse : bloc retiré ou changé, le ciel éclaire la colonne.
            for i in (new_height..=y).rev() {
                self.set_and_update_light(x, i, z, 15);
            }
        }
    }

    /// Recalcule toute la lumière d'un chunk (PMMP `recalculateChunk`) ; renvoie le nombre de sources.
    pub fn recalculate_chunk(&mut self, store: &mut impl LightStore, cx: i32, cz: i32) -> usize {
        match self.kind {
            LightKind::Block => self.recalculate_block_chunk(store, cx, cz),
            LightKind::Sky => self.recalculate_sky_chunk(store, cx, cz),
        }
    }

    /// PMMP `BlockLightUpdate::recalculateChunk` : seules les cases qui émettent sont posées.
    fn recalculate_block_chunk(&mut self, store: &mut impl LightStore, cx: i32, cz: i32) -> usize {
        let bounds = store.bounds();
        let mut sources = 0;
        for sub in 0..bounds.sub_chunks() {
            let base_y = bounds.min_y + sub as i32 * 16;
            store.fill_sub_chunk(LightKind::Block, cx, cz, sub, 0);
            for lx in 0..16 {
                for lz in 0..16 {
                    for ly in 0..16 {
                        let (x, y, z) = ((cx << 4) + lx, base_y + ly, (cz << 4) + lz);
                        let light = light_emission(store.block(x, y, z));
                        if light > 0 {
                            self.set_and_update_light(x, y, z, light);
                            sources += 1;
                        }
                    }
                }
            }
        }
        sources
    }

    /// PMMP `SkyLightUpdate::recalculateChunk`.
    fn recalculate_sky_chunk(&mut self, store: &mut impl LightStore, cx: i32, cz: i32) -> usize {
        let bounds = store.bounds();
        let (base_x, base_z) = (cx << 4, cz << 4);
        let mut highest = bounds.min_y;
        for lx in 0..16 {
            for lz in 0..16 {
                let height = height_of_column(store, base_x + lx, base_z + lz);
                store.set_height(base_x + lx, base_z + lz, height);
                highest = highest.max(height);
            }
        }

        // `setAndUpdateLight` ne propage pas depuis une case qui a déjà la valeur voulue : les sous-chunks qui
        // contiennent une hauteur partent de 0, ceux d'au-dessus sont pleins.
        let lowest_clear_sub = (highest + 1 - bounds.min_y + 15).div_euclid(16);
        let lowest_clear_y = bounds.min_y + lowest_clear_sub * 16;
        for sub in 0..bounds.sub_chunks() {
            let level = if (sub as i32) < lowest_clear_sub {
                0
            } else {
                15
            };
            store.fill_sub_chunk(LightKind::Sky, cx, cz, sub, level);
        }

        let mut sources = 0;
        for lx in 0..16 {
            for lz in 0..16 {
                let (x, z) = (base_x + lx, base_z + lz);
                let current = store.height(x, z);
                if current == bounds.max_y {
                    // Bloc qui filtre la lumière tout en haut : éclairé depuis au-dessus du monde, que la propagation
                    // ne lit pas.
                    let y = current - 1;
                    let block = store.block(x, y, z);
                    let level = 15i32 - light_filter(block) as i32;
                    self.set_and_update_light(x, y, z, level.max(0) as u8);
                    continue;
                }
                let mut max_adjacent = bounds.min_y;
                if lx != 0 {
                    max_adjacent = max_adjacent.max(store.height(x - 1, z));
                }
                if lx != 15 {
                    max_adjacent = max_adjacent.max(store.height(x + 1, z));
                }
                if lz != 0 {
                    max_adjacent = max_adjacent.max(store.height(x, z - 1));
                }
                if lz != 15 {
                    max_adjacent = max_adjacent.max(store.height(x, z + 1));
                }
                // Les deux cases du haut entre la hauteur et celle du voisin le plus haut ne propageraient rien
                // de plus (PMMP).
                let column_end = current.max(max_adjacent - 2);
                for y in current..=column_end {
                    self.set_and_update_light(x, y, z, 15);
                    sources += 1;
                }
                for y in column_end + 1..lowest_clear_y {
                    store.set_light(LightKind::Sky, x, y, z, 15);
                }
            }
        }
        sources
    }

    /// Propage les changements préparés (PMMP `LightUpdate::execute`) ; renvoie le nombre de cases traitées.
    pub fn execute(&mut self, store: &mut impl LightStore) -> usize {
        let kind = self.kind;
        let mut removal_queue: std::collections::VecDeque<([i32; 3], u8)> = Default::default();
        let mut removal_visited: PosMap<()> = PosMap::default();
        let mut spread_queue: std::collections::VecDeque<[i32; 3]> = Default::default();
        let mut spread_visited: PosMap<u8> = PosMap::default();

        // PMMP `prepareNodes`.
        for ([x, y, z], new_level) in std::mem::take(&mut self.nodes) {
            if !store.is_valid(x, y, z) {
                continue;
            }
            let old_level = store.light(kind, x, y, z);
            if old_level == new_level {
                continue;
            }
            store.set_light(kind, x, y, z, new_level);
            let key = pos_key(x, y, z);
            if old_level < new_level {
                spread_visited.insert(key, NONE);
                spread_queue.push_back([x, y, z]);
            } else {
                removal_visited.insert(key, ());
                removal_queue.push_back(([x, y, z], old_level));
            }
        }
        self.index.clear();

        let mut touched = 0;
        while let Some(([x, y, z], old_adjacent)) = removal_queue.pop_front() {
            touched += 1;
            for [ox, oy, oz] in OFFSETS {
                let (cx, cy, cz) = (x + ox, y + oy, z + oz);
                if !store.is_valid(cx, cy, cz) {
                    continue;
                }
                // PMMP `computeRemoveLight`.
                let current = store.light(kind, cx, cy, cz);
                let key = pos_key(cx, cy, cz);
                if current != 0 && current < old_adjacent {
                    store.set_light(kind, cx, cy, cz, 0);
                    if removal_visited.insert(key, ()).is_none() && current > 1 {
                        removal_queue.push_back(([cx, cy, cz], current));
                    }
                } else if current >= old_adjacent && !spread_visited.contains_key(&key) {
                    spread_visited.insert(key, NONE);
                    spread_queue.push_back([cx, cy, cz]);
                }
            }
        }

        while let Some([x, y, z]) = spread_queue.pop_front() {
            touched += 1;
            let from = spread_visited.remove(&pos_key(x, y, z)).unwrap_or(NONE);
            if !store.is_valid(x, y, z) {
                continue;
            }
            let level = store.light(kind, x, y, z);
            if level == 0 {
                continue;
            }
            for (side, [ox, oy, oz]) in OFFSETS.into_iter().enumerate() {
                if from == side as u8 {
                    // Pas de retour vers la face qui a apporté la lumière.
                    continue;
                }
                let (cx, cy, cz) = (x + ox, y + oy, z + oz);
                if !store.is_valid(cx, cy, cz) {
                    continue;
                }
                // PMMP `computeSpreadLight`.
                let current = store.light(kind, cx, cy, cz) as i32;
                let potential = level as i32 - light_filter(store.block(cx, cy, cz)) as i32;
                if current < potential {
                    store.set_light(kind, cx, cy, cz, potential as u8);
                    let key = pos_key(cx, cy, cz);
                    if potential > 1 && !spread_visited.contains_key(&key) {
                        spread_visited.insert(key, (side ^ 1) as u8);
                        spread_queue.push_back([cx, cy, cz]);
                    }
                }
            }
        }
        touched
    }
}

/// Hauteur d'une colonne (PMMP `SkyLightUpdate::recalculateHeightMapColumn`) : au-dessus du plus haut bloc qui
/// arrête la lumière directe du ciel, ou le bas du monde.
fn height_of_column(store: &impl LightStore, x: i32, z: i32) -> i32 {
    let bounds = store.bounds();
    let Some(top) = store.highest_block(x, z) else {
        return bounds.min_y;
    };
    (bounds.min_y..=top)
        .rev()
        .find(|&y| blocks_direct_sky_light(store.block(x, y, z)))
        .map_or(bounds.min_y, |y| y + 1)
}

/// Un chunk seul, pour le calcul de sa lumière à l'arrivée (PMMP `SimpleChunkManager` d'un seul chunk dans
/// `LightPopulationTask`).
struct ColumnStore<'a> {
    cx: i32,
    cz: i32,
    bounds: Bounds,
    sub_chunks: &'a [SubChunk],
    light: &'a mut ChunkLight,
}

impl ColumnStore<'_> {
    #[inline]
    fn local(&self, x: i32, y: i32, z: i32) -> (usize, usize, usize, usize) {
        (
            ((y - self.bounds.min_y) >> 4) as usize,
            (x & 15) as usize,
            self.bounds.local_y(y),
            (z & 15) as usize,
        )
    }
}

impl LightStore for ColumnStore<'_> {
    fn bounds(&self) -> Bounds {
        self.bounds
    }

    fn has_chunk(&self, cx: i32, cz: i32) -> bool {
        cx == self.cx && cz == self.cz
    }

    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        let (sub, lx, ly, lz) = self.local(x, y, z);
        self.sub_chunks
            .get(sub)
            .map_or(BLOCKS.air, |s| s.get_block(lx, ly, lz))
    }

    fn light(&self, kind: LightKind, x: i32, y: i32, z: i32) -> u8 {
        let (sub, lx, ly, lz) = self.local(x, y, z);
        self.light.array(kind, sub).map_or(0, |a| a.get(lx, ly, lz))
    }

    fn set_light(&mut self, kind: LightKind, x: i32, y: i32, z: i32, level: u8) {
        let (sub, lx, ly, lz) = self.local(x, y, z);
        if let Some(array) = self.light.array_mut(kind, sub) {
            array.set(lx, ly, lz, level);
        }
    }

    fn height(&self, x: i32, z: i32) -> i32 {
        self.light.height((x & 15) as usize, (z & 15) as usize)
    }

    fn set_height(&mut self, x: i32, z: i32, height: i32) {
        self.light
            .set_height((x & 15) as usize, (z & 15) as usize, height);
    }

    fn highest_block(&self, x: i32, z: i32) -> Option<i32> {
        highest_block_in(self.sub_chunks, self.bounds, x, z)
    }

    fn fill_sub_chunk(&mut self, kind: LightKind, _cx: i32, _cz: i32, sub: usize, level: u8) {
        if let Some(array) = self.light.array_mut(kind, sub) {
            *array = LightArray::filled(level);
        }
    }
}

/// Plus haut bloc non vide d'une colonne de sous-chunks.
pub fn highest_block_in(sub_chunks: &[SubChunk], bounds: Bounds, x: i32, z: i32) -> Option<i32> {
    let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
    let air = BLOCKS.air;
    for (sub, chunk) in sub_chunks
        .iter()
        .enumerate()
        .take(bounds.sub_chunks())
        .rev()
    {
        if let Some(ly) = (0..16).rev().find(|&ly| chunk.get_block(lx, ly, lz) != air) {
            return Some(bounds.min_y + sub as i32 * 16 + ly as i32);
        }
    }
    None
}

/// Calcule toute la lumière d'un chunk arrivé (PMMP `LightPopulationTask::onRun`), sans ses voisins.
pub fn populate(sub_chunks: &[SubChunk], cx: i32, cz: i32, dimension: i32) -> ChunkLight {
    let bounds = Bounds::for_dimension(dimension);
    let mut light = ChunkLight::dark(bounds.sub_chunks(), bounds.min_y);
    // Sous-chunks sans aucun émetteur : la passe des blocs n'a rien à poser (PMMP regarde la palette).
    let has_emitters = sub_chunks
        .iter()
        .any(|s| s.blocks.iter().any(|&id| light_emission(id) > 0));
    let mut store = ColumnStore {
        cx,
        cz,
        bounds,
        sub_chunks,
        light: &mut light,
    };
    if has_emitters {
        let mut update = LightUpdate::new(LightKind::Block);
        update.recalculate_chunk(&mut store, cx, cz);
        update.execute(&mut store);
    }
    if has_sky_light(dimension) {
        let mut update = LightUpdate::new(LightKind::Sky);
        update.recalculate_chunk(&mut store, cx, cz);
        update.execute(&mut store);
    }
    light
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plusieurs chunks en mémoire, pour les tests de mise à jour.
    struct TestWorld {
        bounds: Bounds,
        chunks: HashMap<(i32, i32), (Vec<SubChunk>, ChunkLight)>,
    }

    impl TestWorld {
        fn new(chunks: &[(i32, i32)]) -> Self {
            let bounds = Bounds::for_dimension(0);
            let mut map = HashMap::new();
            for &(cx, cz) in chunks {
                let subs = (0..bounds.sub_chunks())
                    .map(|_| SubChunk::new_air(BLOCKS.air))
                    .collect();
                map.insert((cx, cz), (subs, ChunkLight::dark(bounds.sub_chunks(), -64)));
            }
            Self {
                bounds,
                chunks: map,
            }
        }

        fn put(&mut self, x: i32, y: i32, z: i32, id: u32) {
            let sub = self.bounds.sub(y).unwrap();
            let ly = self.bounds.local_y(y);
            let (subs, _) = self.chunks.get_mut(&(x >> 4, z >> 4)).unwrap();
            subs[sub].set_block((x & 15) as usize, ly, (z & 15) as usize, id);
        }

        fn populate_all(&mut self) {
            let keys: Vec<_> = self.chunks.keys().copied().collect();
            for (cx, cz) in keys {
                let (subs, light) = self.chunks.get_mut(&(cx, cz)).unwrap();
                *light = populate(subs, cx, cz, 0);
            }
        }

        /// Change un bloc et met la lumière à jour (PMMP `World::setBlockAt` puis la fin du tick).
        fn set(&mut self, x: i32, y: i32, z: i32, id: u32) {
            self.put(x, y, z, id);
            let mut sky = LightUpdate::new(LightKind::Sky);
            let mut block = LightUpdate::new(LightKind::Block);
            sky.recalculate_node(self, x, y, z);
            block.recalculate_node(self, x, y, z);
            sky.execute(self);
            block.execute(self);
        }

        fn sky(&self, x: i32, y: i32, z: i32) -> u8 {
            self.light(LightKind::Sky, x, y, z)
        }

        fn block_light(&self, x: i32, y: i32, z: i32) -> u8 {
            self.light(LightKind::Block, x, y, z)
        }
    }

    impl LightStore for TestWorld {
        fn bounds(&self) -> Bounds {
            self.bounds
        }
        fn has_chunk(&self, cx: i32, cz: i32) -> bool {
            self.chunks.contains_key(&(cx, cz))
        }
        fn block(&self, x: i32, y: i32, z: i32) -> u32 {
            let (subs, _) = &self.chunks[&(x >> 4, z >> 4)];
            subs[self.bounds.sub(y).unwrap()].get_block(
                (x & 15) as usize,
                self.bounds.local_y(y),
                (z & 15) as usize,
            )
        }
        fn light(&self, kind: LightKind, x: i32, y: i32, z: i32) -> u8 {
            let (_, light) = &self.chunks[&(x >> 4, z >> 4)];
            light.array(kind, self.bounds.sub(y).unwrap()).unwrap().get(
                (x & 15) as usize,
                self.bounds.local_y(y),
                (z & 15) as usize,
            )
        }
        fn set_light(&mut self, kind: LightKind, x: i32, y: i32, z: i32, level: u8) {
            let (sub, ly) = (self.bounds.sub(y).unwrap(), self.bounds.local_y(y));
            let (_, light) = self.chunks.get_mut(&(x >> 4, z >> 4)).unwrap();
            light.array_mut(kind, sub).unwrap().set(
                (x & 15) as usize,
                ly,
                (z & 15) as usize,
                level,
            );
        }
        fn height(&self, x: i32, z: i32) -> i32 {
            self.chunks[&(x >> 4, z >> 4)]
                .1
                .height((x & 15) as usize, (z & 15) as usize)
        }
        fn set_height(&mut self, x: i32, z: i32, height: i32) {
            self.chunks
                .get_mut(&(x >> 4, z >> 4))
                .unwrap()
                .1
                .set_height((x & 15) as usize, (z & 15) as usize, height);
        }
        fn highest_block(&self, x: i32, z: i32) -> Option<i32> {
            highest_block_in(&self.chunks[&(x >> 4, z >> 4)].0, self.bounds, x, z)
        }
    }

    /// Sol de pierre plein jusqu'à `top` compris.
    fn ground(world: &mut TestWorld, chunks: &[(i32, i32)], top: i32) {
        for &(cx, cz) in chunks {
            for x in 0..16 {
                for z in 0..16 {
                    for y in -64..=top {
                        world.put((cx << 4) + x, y, (cz << 4) + z, BLOCKS.stone);
                    }
                }
            }
        }
    }

    #[test]
    fn light_array_packs_nibbles() {
        let mut array = LightArray::filled(15);
        assert_eq!(array.get(3, 4, 5), 15);
        array.set(3, 4, 5, 7);
        array.set(3, 5, 5, 2);
        assert_eq!(array.get(3, 4, 5), 7);
        assert_eq!(array.get(3, 5, 5), 2);
        assert_eq!(array.get(0, 0, 0), 15);
    }

    #[test]
    fn open_sky_is_full_above_ground_and_dark_below() {
        let chunks = [(0, 0)];
        let mut world = TestWorld::new(&chunks);
        ground(&mut world, &chunks, 63);
        world.populate_all();
        assert_eq!(world.height(5, 5), 64);
        assert_eq!(world.sky(5, 64, 5), 15);
        assert_eq!(world.sky(5, 200, 5), 15);
        assert_eq!(world.sky(5, 63, 5), 0);
        assert_eq!(world.sky(5, 0, 5), 0);
    }

    #[test]
    fn torch_light_decreases_by_one_per_block() {
        let chunks = [(0, 0)];
        let mut world = TestWorld::new(&chunks);
        ground(&mut world, &chunks, 63);
        let torch = BLOCKS.get("minecraft:torch");
        world.put(8, 64, 8, torch);
        world.populate_all();
        assert_eq!(light_emission(torch), 14);
        assert_eq!(world.block_light(8, 64, 8), 14);
        assert_eq!(world.block_light(9, 64, 8), 13);
        assert_eq!(world.block_light(12, 64, 8), 10);
        assert_eq!(world.block_light(8, 70, 8), 8);
        // La pierre arrête la lumière.
        assert_eq!(world.block_light(8, 63, 8), 0);
    }

    #[test]
    fn roof_shades_and_removal_relights() {
        let chunks = [(0, 0)];
        let mut world = TestWorld::new(&chunks);
        ground(&mut world, &chunks, 63);
        world.populate_all();
        // Toit de pierre de 5 × 5 au-dessus de (8, 64, 8).
        for x in 6..=10 {
            for z in 6..=10 {
                world.set(x, 67, z, BLOCKS.stone);
            }
        }
        assert_eq!(world.height(8, 8), 68);
        // Le centre reçoit la lumière par les côtés : 15 au bord, moins 1 par case vers l'intérieur.
        assert_eq!(world.sky(8, 64, 8), 12);
        assert_eq!(world.sky(8, 66, 8), 12);
        assert_eq!(world.sky(6, 66, 8), 14);
        // Retrait du toit : le ciel revient.
        for x in 6..=10 {
            for z in 6..=10 {
                world.set(x, 67, z, BLOCKS.air);
            }
        }
        assert_eq!(world.height(8, 8), 64);
        assert_eq!(world.sky(8, 64, 8), 15);
    }

    #[test]
    fn closed_room_is_dark_and_a_torch_lights_it_then_goes_out() {
        let chunks = [(0, 0)];
        let mut world = TestWorld::new(&chunks);
        ground(&mut world, &chunks, 80);
        // Salle creusée de 3 × 3 × 3 sous la surface.
        for x in 7..=9 {
            for y in 70..=72 {
                for z in 7..=9 {
                    world.put(x, y, z, BLOCKS.air);
                }
            }
        }
        world.populate_all();
        assert_eq!(world.sky(8, 71, 8), 0);
        assert_eq!(world.block_light(8, 71, 8), 0);
        let torch = BLOCKS.get("minecraft:torch");
        world.set(8, 70, 8, torch);
        assert_eq!(world.block_light(8, 70, 8), 14);
        assert_eq!(world.block_light(9, 72, 9), 10);
        world.set(8, 70, 8, BLOCKS.air);
        assert_eq!(world.block_light(8, 70, 8), 0);
        assert_eq!(world.block_light(9, 72, 9), 0);
    }

    #[test]
    fn light_crosses_chunk_borders_on_update() {
        let chunks = [(0, 0), (1, 0)];
        let mut world = TestWorld::new(&chunks);
        ground(&mut world, &chunks, 63);
        world.populate_all();
        let torch = BLOCKS.get("minecraft:torch");
        // Torche contre le bord est du chunk (0, 0), dans l'ombre d'aucun toit : lumière des blocs seule.
        world.set(15, 64, 8, torch);
        assert_eq!(world.block_light(16, 64, 8), 13);
        assert_eq!(world.block_light(20, 64, 8), 9);
    }

    #[test]
    fn generated_terrain_is_lit_from_above() {
        let (count, payload, _) =
            crate::world::worldgen::noise_chunk::generate_noise_chunk(3, -2, 1234);
        let (subs, _) =
            crate::world::chunk_serializer::parse_chunk_payload(&payload, count, BLOCKS.air);
        let started = std::time::Instant::now();
        let light = populate(&subs, 3, -2, 0);
        eprintln!("lumière d'un chunk généré : {:?}", started.elapsed());
        let bounds = Bounds::for_dimension(0);
        for x in 0..16 {
            for z in 0..16 {
                let height = light.height(x, z);
                let top = highest_block_in(&subs, bounds, x as i32, z as i32).unwrap();
                assert!(height > bounds.min_y && height <= top + 1);
                // Au-dessus de la hauteur, le ciel éclaire à 15.
                let sub = bounds.sub(height).unwrap();
                assert_eq!(light.sky[sub].get(x, bounds.local_y(height), z), 15);
            }
        }
        assert_eq!(light.sky[bounds.sub_chunks() - 1].get(0, 15, 0), 15);
    }

    #[test]
    fn leaves_and_cobweb_block_direct_sky_light() {
        assert!(blocks_direct_sky_light(BLOCKS.get("minecraft:oak_leaves")));
        assert!(blocks_direct_sky_light(BLOCKS.get("minecraft:web")));
        assert!(blocks_direct_sky_light(BLOCKS.stone));
        assert!(!blocks_direct_sky_light(BLOCKS.air));
        assert!(!blocks_direct_sky_light(BLOCKS.get("minecraft:glass")));
        assert_eq!(light_filter(BLOCKS.air), 1);
        assert_eq!(light_filter(BLOCKS.stone), 15);
    }
}

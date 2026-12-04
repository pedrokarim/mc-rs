//! Mises à jour des blocs d'une dimension, port de PMMP `World::tick` (partie blocs) :
//!
//! 1. mises à jour programmées échues (`scheduledBlockUpdateQueue`, `Block::onScheduledUpdate`) ;
//! 2. mises à jour des voisins (`neighbourBlockUpdateQueue`, `Block::onNearbyBlockChange`) : chaque bloc modifié
//!    et ses six voisins, file vidée dans le même tick (cascade) ;
//! 3. ticks aléatoires (`World::tickChunks` / `tickChunk`) des chunks proches des joueurs.
//!
//! Les liquides (`liquid_flow.rs`) passent par les deux premières étapes comme les autres blocs.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};

use rand::Rng;

use super::behavior;
use super::world::{BlockWorld, Effects, Rules};
use crate::world::chunk_cache::ChunkCache;

/// Blocs tirés par sous-chunk et par tick quand `randomTickSpeed` vaut 1. La règle de Bedrock n'est qu'une
/// vitesse relative (1 par défaut) ; PMMP et dragonfly, serveurs Bedrock, tirent 3 blocs par sous-chunk
/// (`World::DEFAULT_TICKED_BLOCKS_PER_SUBCHUNK_PER_TICK`).
pub const BLOCKS_PER_SUBCHUNK: i32 = 3;

/// Garde-fou : mises à jour de voisins traitées au plus par tick (le reste attend le tick suivant).
const MAX_NEIGHBOUR_UPDATES_PER_TICK: usize = 65_536;

/// État des mises à jour de blocs d'une dimension, rangé dans son `ChunkCache` (PMMP : propriétés de `World`).
#[derive(Default)]
pub struct BlockUpdates {
    pub tick: u64,
    /// Échéance, rang d'insertion, position : deux mises à jour du même tick passent dans l'ordre où elles ont
    /// été programmées, comme vanilla (horloge de deux observateurs : 6 ticks sur BDS).
    queue: BinaryHeap<Reverse<(u64, u64, [i32; 3])>>,
    scheduled: u64,
    due: HashMap<[i32; 3], u64>,
    neighbours: VecDeque<[i32; 3]>,
    /// Par chunk et par sous-chunk : contient-il un bloc à ticks aléatoires (0 inconnu, 1 non, 2 oui) ? Évite
    /// de tirer des blocs dans les sous-chunks qui n'en ont aucun (PMMP saute de même les sous-chunks vides).
    tickable: HashMap<(i32, i32), Vec<u8>>,
    /// Même drapeau pour les blocs qui émettent de la lumière : la lumière des blocs n'est cherchée que près d'un
    /// sous-chunk qui en contient (lu depuis `BlockWorld`, d'où la cellule).
    emitters: std::cell::RefCell<HashMap<(i32, i32), Vec<u8>>>,
    /// Blocs dont l'état a changé (position, ancien état), relevés par `ChunkCache::set_block` : observateurs,
    /// fil de redstone retiré, sources éteintes (`crate::block::redstone::on_state_change`).
    pub state_changes: Vec<([i32; 3], u32)>,
    /// État passager du moteur de redstone (récepteurs alimentés, torches grillées).
    pub redstone: crate::block::redstone::RedstoneState,
    pub effects: Effects,
    pub rules: Rules,
    /// Gestionnaire d'événements du serveur (croissance, propagation, formation, feu), branché au démarrage.
    pub events: Option<std::sync::Arc<std::sync::Mutex<crate::event::EventManager>>>,
}

impl BlockUpdates {
    /// PMMP `World::scheduleDelayedBlockUpdate` : garde l'échéance la plus proche.
    pub fn schedule(&mut self, pos: [i32; 3], delay: u64) {
        let at = self.tick + delay;
        if self.due.get(&pos).is_some_and(|&t| t <= at) {
            return;
        }
        self.due.insert(pos, at);
        self.scheduled += 1;
        self.queue.push(Reverse((at, self.scheduled, pos)));
    }

    /// Retire la mise à jour programmée d'une position (bloc déplacé ou remplacé).
    pub fn unschedule(&mut self, pos: [i32; 3]) {
        self.due.remove(&pos);
    }

    /// Mise à jour programmée en attente à cette position.
    pub fn is_scheduled(&self, pos: [i32; 3]) -> bool {
        self.due.contains_key(&pos)
    }

    /// Nombre de mises à jour programmées en attente.
    pub fn pending(&self) -> usize {
        self.due.len()
    }

    /// Le sous-chunk de `pos` (indice `sub`) a changé : il faudra revoir s'il contient des blocs à ticks
    /// aléatoires ou des blocs lumineux. Appelé par `ChunkCache::set_block` à chaque écriture.
    pub fn forget_tickable(&mut self, pos: [i32; 3], sub: usize) {
        let chunk = (pos[0].div_euclid(16), pos[2].div_euclid(16));
        if let Some(flag) = self.tickable.get_mut(&chunk).and_then(|f| f.get_mut(sub)) {
            *flag = UNKNOWN;
        }
        if let Some(flag) = self
            .emitters
            .get_mut()
            .get_mut(&chunk)
            .and_then(|f| f.get_mut(sub))
        {
            *flag = UNKNOWN;
        }
    }

    /// Le sous-chunk `sub` du chunk contient-il un bloc qui émet de la lumière ? `compute` le cherche quand le
    /// drapeau est inconnu ; à n'appeler que pour un chunk chargé.
    pub fn has_emitters(
        &self,
        chunk: (i32, i32),
        sub: usize,
        compute: impl FnOnce() -> bool,
    ) -> bool {
        let mut map = self.emitters.borrow_mut();
        let flags = map.entry(chunk).or_default();
        if flags.len() <= sub {
            flags.resize(sub + 1, UNKNOWN);
        }
        if flags[sub] == UNKNOWN {
            flags[sub] = if compute() { SOME } else { NONE };
        }
        flags[sub] == SOME
    }

    /// Effets accumulés depuis le dernier appel (vidés).
    pub fn take_effects(&mut self) -> Effects {
        std::mem::take(&mut self.effects)
    }
}

/// Un tick de jeu des blocs d'une dimension. `players` : chunks où se trouvent les joueurs de la dimension.
pub fn tick(cache: &mut ChunkCache, players: &[(i32, i32)]) {
    cache.block_updates.tick += 1;
    scheduled_updates(cache);
    neighbour_updates(cache);
    crate::block::redstone::tick(cache, players);
    neighbour_updates(cache);
    random_ticks(cache, players);
}

fn scheduled_updates(cache: &mut ChunkCache) {
    let now = cache.block_updates.tick;
    loop {
        let updates = &mut cache.block_updates;
        let Some(&Reverse((at, _, pos))) = updates.queue.peek() else {
            break;
        };
        if at > now {
            break;
        }
        updates.queue.pop();
        if updates.due.get(&pos) != Some(&at) {
            continue;
        }
        updates.due.remove(&pos);
        let mut world = BlockWorld::new(cache);
        if !world.is_loaded(pos) {
            continue;
        }
        let id = world.get(pos);
        if crate::liquid_flow::Liquid::from_id(id).is_some() {
            crate::liquid_flow::scheduled_update(&mut world, pos);
        } else {
            behavior::on_scheduled_update(&mut world, pos, id);
        }
        // Les observateurs voient le changement tout de suite, avant la mise à jour programmée suivante (Allay :
        // pendant `setBlockState`).
        state_changes(cache);
    }
}

/// Changements d'état relevés par `ChunkCache::set_block` : observateurs, sources éteintes, block entities.
fn state_changes(cache: &mut ChunkCache) {
    for (pos, old) in std::mem::take(&mut cache.block_updates.state_changes) {
        let mut world = BlockWorld::new(cache);
        crate::block::redstone::on_state_change(&mut world, pos, old);
        crate::block::container::on_state_change(&mut world, pos, old);
    }
}

/// PMMP `tryAddToNeighbourUpdateQueue` (bloc modifié et ses six voisins), puis la file vidée.
fn neighbour_updates(cache: &mut ChunkCache) {
    let mut queued: HashSet<[i32; 3]> = cache.block_updates.neighbours.iter().copied().collect();
    let mut processed = 0;
    loop {
        state_changes(cache);
        for changed in cache.take_changes() {
            for d in NEIGHBOURHOOD {
                let pos = [changed[0] + d[0], changed[1] + d[1], changed[2] + d[2]];
                if queued.insert(pos) {
                    cache.block_updates.neighbours.push_back(pos);
                }
            }
        }
        if processed >= MAX_NEIGHBOUR_UPDATES_PER_TICK {
            break;
        }
        let Some(pos) = cache.block_updates.neighbours.pop_front() else {
            break;
        };
        queued.remove(&pos);
        processed += 1;
        let mut world = BlockWorld::new(cache);
        if !world.is_loaded(pos) {
            continue;
        }
        let id = world.get(pos);
        if crate::liquid_flow::Liquid::from_id(id).is_some() {
            crate::liquid_flow::nearby_block_change(&mut world, pos);
        } else {
            behavior::on_nearby_block_change(&mut world, pos, id);
        }
    }
}

const NEIGHBOURHOOD: [[i32; 3]; 7] = [
    [0, 0, 0],
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

const UNKNOWN: u8 = 0;
const NONE: u8 = 1;
const SOME: u8 = 2;

/// PMMP `World::tickChunks` : chunks à moins de `tick_radius` d'un joueur, dont les huit voisins sont chargés
/// (`isChunkTickable`), puis `tickChunk` : `3 × randomTickSpeed` blocs tirés par sous-chunk qui contient au moins
/// un bloc à ticks aléatoires.
fn random_ticks(cache: &mut ChunkCache, players: &[(i32, i32)]) {
    let speed = cache.block_updates.rules.random_tick_speed;
    if speed <= 0 || players.is_empty() {
        return;
    }
    let per_subchunk = BLOCKS_PER_SUBCHUNK.saturating_mul(speed);
    let radius = cache.block_updates.rules.tick_radius;
    let mut chunks: Vec<(i32, i32)> = Vec::new();
    let mut seen = HashSet::new();
    for &(px, pz) in players {
        for cx in px - radius..=px + radius {
            for cz in pz - radius..=pz + radius {
                if seen.insert((cx, cz)) {
                    chunks.push((cx, cz));
                }
            }
        }
    }
    let mut rng = rand::thread_rng();
    let mut targets: Vec<([i32; 3], u32)> = Vec::new();
    for (cx, cz) in chunks {
        let tickable =
            (-1..=1).all(|dx| (-1..=1).all(|dz| cache.is_loaded((cx + dx) * 16, (cz + dz) * 16)));
        if !tickable {
            continue;
        }
        let Some(count) = cache.sub_chunk_count(cx, cz) else {
            continue;
        };
        let mut flags = cache
            .block_updates
            .tickable
            .remove(&(cx, cz))
            .unwrap_or_default();
        flags.resize(count, UNKNOWN);
        for (index, flag) in flags.iter_mut().enumerate() {
            if *flag == UNKNOWN {
                *flag = if cache.sub_chunk_any(cx, cz, index, behavior::ticks_randomly) {
                    SOME
                } else {
                    NONE
                };
            }
            if *flag == SOME {
                cache.sample_sub_chunk(cx, cz, index, per_subchunk, &mut rng, |pos, id| {
                    if behavior::ticks_randomly(id) {
                        targets.push((pos, id));
                    }
                });
            }
        }
        cache.block_updates.tickable.insert((cx, cz), flags);
    }
    for (pos, id) in targets {
        let mut world = BlockWorld::new(cache);
        // Un tick précédent du même tour a pu changer ce bloc.
        if world.get(pos) == id {
            behavior::on_random_tick(&mut world, pos, id);
        }
    }
}

/// Tirage d'une position locale (x, y, z) de sous-chunk, PMMP `tickChunk` (12 bits par bloc).
pub fn random_local(rng: &mut impl Rng) -> (usize, usize, usize) {
    let k: u16 = rng.gen();
    (
        (k & 15) as usize,
        ((k >> 4) & 15) as usize,
        ((k >> 8) & 15) as usize,
    )
}

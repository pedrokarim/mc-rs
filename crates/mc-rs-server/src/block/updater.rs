//! Mises à jour des blocs d'une dimension, port de PMMP `World::tick` (partie blocs) :
//!
//! 1. mises à jour programmées échues (`scheduledBlockUpdateQueue`, `Block::onScheduledUpdate`) ;
//! 2. mises à jour des voisins (`neighbourBlockUpdateQueue`, `Block::onNearbyBlockChange`) : chaque bloc modifié
//!    et ses six voisins, file vidée dans le même tick (cascade) ;
//! 3. ticks aléatoires des chunks proches des joueurs, selon le tirage de BDS.
//!
//! Les liquides (`liquid_flow.rs`) passent par les deux premières étapes comme les autres blocs.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};

use rand::Rng;

use super::behavior;
use super::facing::Facing;
use super::world::{BlockWorld, Effects, Rules};
use crate::world::chunk_cache::ChunkCache;
use crate::world::{block_registry::BLOCKS, chunk_serializer::SubChunk};

/// Garde-fou : mises à jour de voisins traitées au plus par tick (le reste attend le tick suivant).
const MAX_NEIGHBOUR_UPDATES_PER_TICK: usize = 65_536;

/// État des mises à jour de blocs d'une dimension, rangé dans son `ChunkCache` (PMMP : propriétés de `World`).
#[derive(Default)]
pub struct BlockUpdates {
    pub tick: u64,
    /// Vrai pendant le tick de jeu des blocs. Hors de lui (paquets des joueurs, reçus entre deux ticks), les
    /// échéances partent du tick qui vient : BDS traite les actions du joueur dans le tick suivant (bouton de
    /// pierre relâché 20 ticks après l'appui, banc de parité `survie-redstone/bouton-pierre`).
    pub in_tick: bool,
    /// Échéance, rang d'insertion, position : deux mises à jour du même tick passent dans l'ordre où elles ont
    /// été programmées, comme vanilla (horloge de deux observateurs : 6 ticks sur BDS).
    queue: BinaryHeap<Reverse<(u64, u64, [i32; 3])>>,
    scheduled: u64,
    due: HashMap<[i32; 3], u64>,
    /// Liquid updates, apart from `queue`: BDS 1.26.70.3 keeps every date a liquid was woken for, not only the nearest
    /// one, which is what makes a pool dry faster than it spreads (`liquides/source-retiree`).
    liquid_queue: BinaryHeap<Reverse<(u64, u64, [i32; 3])>>,
    liquid_due: HashSet<([i32; 3], u64)>,
    /// Chunk of the liquid update that changed a block in this tick. A liquid woken from another chunk flows one tick
    /// early, as BDS does (`liquides/commande-eau-coulante`: 4 ticks instead of 5 across a chunk border).
    flow_origin: HashMap<[i32; 3], (i32, i32)>,
    woken_across: HashSet<[i32; 3]>,
    neighbours: VecDeque<[i32; 3]>,
    /// État des sous-chunks. Les sous-chunks vides au sommet bornent le tirage.
    tickable: HashMap<(i32, i32), Vec<SectionTicks>>,
    /// Blocs dont l'état a changé (position, ancien état), relevés par `ChunkCache::set_block` : observateurs,
    /// fil de redstone retiré, sources éteintes (`crate::block::redstone::on_state_change`).
    pub state_changes: Vec<([i32; 3], u32)>,
    /// Blocs posés sans mise à jour d'eux-mêmes : leurs voisins sont prévenus, pas eux. Un liquide posé par
    /// `/setblock` ne coule pas chez BDS 1.26.66.1 tant qu'un voisin ne change pas (banc de parité,
    /// `survie-liquides/galet`, `pierre`, `eau-infinie`).
    pub no_self_update: HashSet<[i32; 3]>,
    /// Blocs posés par une commande (`/setblock`, `/fill`) depuis le dernier tick : BDS ne met à jour que leurs
    /// voisins. Une mise à jour qui ne vient que de ce changement passe par `behavior::on_command_placed`
    /// (`block::support`).
    pub command_placed: HashSet<[i32; 3]>,
    /// Provenance des mises à jour de voisins en attente, par position : un bit par face du voisin changé
    /// (indice de `Facing`), `SELF_UPDATE` pour le bloc lui-même, `COMMAND_UPDATE` pour le bloc posé par commande.
    sources: HashMap<[i32; 3], u16>,
    /// Blocs tombés faute d'appui dont la particule est partie, retirés au tick suivant (`BlockWorld::break_naturally`).
    pub pending_pops: Vec<PendingPop>,
    /// État passager du moteur de redstone (récepteurs alimentés, torches grillées).
    pub redstone: crate::block::redstone::RedstoneState,
    pub effects: Effects,
    pub rules: Rules,
    /// Joueurs de la dimension au début du tick (`block::server::tick`).
    pub players: Vec<super::world::TickPlayer>,
    /// Gestionnaire d'événements du serveur (croissance, propagation, formation, feu), branché au démarrage.
    pub events: Option<std::sync::Arc<std::sync::Mutex<crate::event::EventManager>>>,
}

/// Bloc qui tombe en deux temps, comme chez BDS 1.26.70.3 (suite `appui`, `panneaux/casse-support`) : particule de
/// destruction au tick où l'appui manque, bloc retiré et objets lâchés au tick suivant, où ses voisins sont prévenus
/// à leur tour (porte : moitié basse puis moitié haute, un tick plus tard).
#[derive(Debug, Clone, Copy)]
pub struct PendingPop {
    pub pos: [i32; 3],
    /// État vu à la particule : un bloc d'un autre type entre-temps ne tombe plus.
    pub id: u32,
    /// Ce qui reste et ce qui tombe au retrait.
    pub kind: PopKind,
    /// Tick où le bloc est retiré : le suivant. BDS traite commandes et actions des joueurs dans son tick, envoie
    /// le changement et la particule à la fin de ce tick et retire le bloc au tick d'après. mc-rs envoie le
    /// changement fait entre deux ticks avec le tick de jeu suivant (`block::server::drain`), où il décide la
    /// chute : le retrait part un tick plus tard, comme chez BDS (`appui/cacao` : une cinquantaine de ms entre la
    /// particule et l'air chez BDS 1.26.70.3).
    pub due: u64,
}

/// Fin d'une chute en deux temps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopKind {
    /// Objets du bloc cassé à la main, comportement `on_break`.
    Natural,
    /// Plante aquatique hors de l'eau : remplacée par une source d'eau.
    ToWater,
    /// Pot décoré brisé par un projectile : ses faces et son contenu, son `shatter_pot`.
    ShatterPot,
}

impl BlockUpdates {
    /// PMMP `World::scheduleDelayedBlockUpdate` : garde l'échéance la plus proche.
    pub fn schedule(&mut self, pos: [i32; 3], delay: u64) {
        let at = self.now() + delay;
        if self.due.get(&pos).is_some_and(|&t| t <= at) {
            return;
        }
        self.due.insert(pos, at);
        self.scheduled += 1;
        self.queue.push(Reverse((at, self.scheduled, pos)));
    }

    pub fn is_due(&self, pos: [i32; 3]) -> bool {
        self.due.get(&pos).is_some_and(|&at| at <= self.tick)
    }

    /// Wakes the liquid at `pos` in `delay` ticks, besides the updates it already waits for.
    pub fn schedule_liquid(&mut self, pos: [i32; 3], delay: u64) {
        let at = self.now() + delay;
        if self.liquid_due.insert((pos, at)) {
            self.scheduled += 1;
            self.liquid_queue.push(Reverse((at, self.scheduled, pos)));
        }
    }

    /// Tick auquel appartient ce qui se passe maintenant : le tick en cours, ou le suivant entre deux ticks.
    pub fn now(&self) -> u64 {
        if self.in_tick {
            self.tick
        } else {
            self.tick + 1
        }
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
        self.due.len() + self.liquid_due.len()
    }

    /// Le sous-chunk de `pos` peut avoir changé de hauteur utile ou de blocs à ticks aléatoires.
    pub fn forget_tickable(&mut self, pos: [i32; 3], sub: usize) {
        let chunk = (pos[0].div_euclid(16), pos[2].div_euclid(16));
        if let Some(flag) = self.tickable.get_mut(&chunk).and_then(|f| f.get_mut(sub)) {
            *flag = SectionTicks::Unknown;
        }
    }

    /// Le chunk est déchargé : sa liste de sous-chunks à ticks aléatoires est oubliée (PMMP `World::unloadChunk`,
    /// `registeredTickingChunks`). Les mises à jour programmées restent en file et sont sautées tant que le
    /// chunk n'est pas chargé, comme chez PMMP.
    pub fn forget_chunk(&mut self, chunk: (i32, i32)) {
        self.tickable.remove(&chunk);
    }

    /// Effets accumulés depuis le dernier appel (vidés).
    pub fn take_effects(&mut self) -> Effects {
        std::mem::take(&mut self.effects)
    }
}

/// Un tick de jeu des blocs d'une dimension. `players` : chunks où se trouvent les joueurs de la dimension.
pub fn tick(cache: &mut ChunkCache, players: &[(i32, i32)]) {
    cache.block_updates.tick += 1;
    cache.block_updates.in_tick = true;
    cache.release_generation_ticks();
    pending_pops(cache);
    // Évaluation du circuit de redstone avant les mises à jour programmées : l'impulsion de 2 ticks d'un
    // observateur y est toujours vue (BDS). Les répéteurs de 1 tick et les comparateurs qui y voient leur entrée
    // changer passent dans les mises à jour programmées qui suivent.
    if crate::block::redstone::begin_eval(cache) {
        neighbour_updates(cache);
        crate::block::redstone::end_eval(cache);
    }
    scheduled_updates(cache);
    liquid_updates(cache);
    neighbour_updates(cache);
    cache.block_updates.flow_origin.clear();
    crate::block::redstone::tick(cache, players);
    neighbour_updates(cache);
    {
        let _phase = crate::timings::phase("random_ticks");
        random_ticks(cache, players);
    }
    // Fours, alambics, balises (PMMP `World::tick` : `Tile::onUpdate` après les blocs).
    crate::station::tick(cache, players);
    // Coffres-forts des chambres d'épreuve (`vault`).
    let chunks = crate::block::redstone::ticking_chunks(cache, players);
    crate::block::vault::tick(cache, &chunks);
    // Générateurs d'épreuve.
    crate::block::trial_spawner::tick(cache, &chunks);
    neighbour_updates(cache);
    // Un bloc posé par commande que le circuit de redstone prévient lui-même (levier, répéteur) garde jusqu'à la
    // fin du tick la provenance « commande » de ses propres mises à jour.
    cache.block_updates.command_placed.clear();
    // PMMP `World::doTick` : la lumière se propage en fin de tick.
    cache.execute_light_updates();
    cache.block_updates.in_tick = false;
}

/// Retire les blocs tombés dont le tick est venu (`PendingPop`).
fn pending_pops(cache: &mut ChunkCache) {
    let now = cache.block_updates.tick;
    let (pops, later): (Vec<_>, Vec<_>) = std::mem::take(&mut cache.block_updates.pending_pops)
        .into_iter()
        .partition(|pop| pop.due <= now);
    cache.block_updates.pending_pops = later;
    let mut world = BlockWorld::new(cache);
    for pop in pops {
        if !world.is_loaded(pop.pos) {
            continue;
        }
        // L'état peut avoir changé entre-temps (connexions d'un chorus) : seul un autre bloc annule la chute.
        let id = world.get(pop.pos);
        if super::state::same_type(id, pop.id) {
            world.remove_popped(PendingPop { id, ..pop });
        }
    }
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

fn chunk_of(pos: [i32; 3]) -> (i32, i32) {
    (pos[0] >> 4, pos[2] >> 4)
}

/// Liquid updates of the tick, in the order they were asked for.
fn liquid_updates(cache: &mut ChunkCache) {
    let now = cache.block_updates.tick;
    loop {
        let updates = &mut cache.block_updates;
        match updates.liquid_queue.peek() {
            Some(&Reverse((at, ..))) if at <= now => {}
            _ => break,
        }
        let Some(Reverse((at, _, pos))) = updates.liquid_queue.pop() else {
            break;
        };
        updates.liquid_due.remove(&(pos, at));
        let effects = &updates.effects;
        let (blocks, liquids) = (effects.changed.len(), effects.liquid_changed.len());
        let mut world = BlockWorld::new(cache);
        if !world.is_loaded(pos) {
            continue;
        }
        crate::liquid_flow::scheduled_update(&mut world, pos);
        let updates = &mut cache.block_updates;
        let written = updates.effects.changed[blocks..].iter().map(|&(p, _)| p);
        let written = written.chain(updates.effects.liquid_changed[liquids..].iter().copied());
        for changed in written {
            updates.flow_origin.insert(changed, chunk_of(pos));
        }
        state_changes(cache);
    }
}

/// Changements d'état relevés par `ChunkCache::set_block` : observateurs, sources éteintes, block entities.
fn state_changes(cache: &mut ChunkCache) {
    for (pos, old) in std::mem::take(&mut cache.block_updates.state_changes) {
        let mut world = BlockWorld::new(cache);
        crate::block::redstone::on_state_change(&mut world, pos, old);
        crate::commands::blocks::on_change(&mut world, pos, old);
        crate::block::container::on_state_change(&mut world, pos, old);
        crate::block::sign::on_state_change(&mut world, pos, old);
        crate::block::shelf::on_state_change(&mut world, pos, old);
        crate::block::vault::on_state_change(&mut world, pos, old);
        crate::block::brushable::on_state_change(&mut world, pos, old);
        crate::block::trial_spawner::on_state_change(&mut world, pos, old);
    }
}

/// PMMP `tryAddToNeighbourUpdateQueue` (bloc modifié et ses six voisins), puis la file vidée.
fn neighbour_updates(cache: &mut ChunkCache) {
    let mut queued: HashSet<[i32; 3]> = cache.block_updates.neighbours.iter().copied().collect();
    let mut processed = 0;
    loop {
        state_changes(cache);
        for changed in cache.take_changes() {
            // Producteur de redstone changé : ses voisins attendent l'évaluation du circuit.
            if cache.block_updates.redstone.quiet.remove(&changed) {
                continue;
            }
            let changed_id = cache.get_block(changed[0], changed[1], changed[2]);
            let updates = &mut cache.block_updates;
            let skip_self = updates.no_self_update.remove(&changed);
            let by_command = updates.command_placed.contains(&changed);
            let origin = updates.flow_origin.get(&changed).copied();
            let pair = by_command
                .then(|| super::support::command_pair_partner(changed, changed_id))
                .flatten();
            for (d, source) in NEIGHBOURHOOD.iter().zip(SOURCES) {
                if skip_self && source == SELF_UPDATE {
                    continue;
                }
                let source = if by_command && source == SELF_UPDATE {
                    COMMAND_UPDATE
                } else {
                    source
                };
                let pos = [changed[0] + d[0], changed[1] + d[1], changed[2] + d[2]];
                // Les deux moitiés d'une porte ou d'une plante double posées par `/setblock` ne se mettent pas à
                // jour l'une l'autre : elles restent en l'air chez BDS (`appui/porte`). Les blocs d'un même `/fill`
                // se mettent à jour entre eux (fils raccordés, `survie-redstone/plaque`).
                if pair == Some(pos) && updates.command_placed.contains(&pos) {
                    continue;
                }
                if origin.is_some_and(|chunk| chunk != chunk_of(pos)) {
                    updates.woken_across.insert(pos);
                }
                *updates.sources.entry(pos).or_insert(0) |= source;
                if queued.insert(pos) {
                    updates.neighbours.push_back(pos);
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
        let sources = cache.block_updates.sources.remove(&pos).unwrap_or(0);
        let early = u64::from(cache.block_updates.woken_across.remove(&pos));
        let mut world = BlockWorld::new(cache);
        if !world.is_loaded(pos) {
            continue;
        }
        let id = world.get(pos);
        if crate::liquid_flow::Liquid::from_id(id).is_some() {
            crate::liquid_flow::nearby_block_change(&mut world, pos, early);
        } else {
            if sources == COMMAND_UPDATE {
                behavior::on_command_placed(&mut world, pos, id);
            } else if reacts(id, sources) {
                behavior::on_nearby_block_change(&mut world, pos, id);
            }
            if crate::liquid_flow::is_waterlogged(&world, pos) {
                crate::liquid_flow::nearby_block_change(&mut world, pos, early);
            }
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

/// Mise à jour du bloc lui-même, après son propre changement.
const SELF_UPDATE: u16 = 1 << 6;
/// Mise à jour du bloc lui-même, posé par une commande.
const COMMAND_UPDATE: u16 = 1 << 7;

/// Provenance de chaque entrée de `NEIGHBOURHOOD`, vue du bloc mis à jour : le bloc changé est sous lui quand il
/// est mis à jour par le décalage `[0, 1, 0]`, etc.
const SOURCES: [u16; 7] = [
    SELF_UPDATE,
    1 << Facing::Up as u16,
    1 << Facing::Down as u16,
    1 << Facing::South as u16,
    1 << Facing::North as u16,
    1 << Facing::East as u16,
    1 << Facing::West as u16,
];

/// Le bloc réagit-il aux changements venus de `sources` ? Les blocs qui ne vérifient que leur appui
/// (`support::support_side_only`) ignorent les autres faces ; une provenance inconnue (0) compte toujours.
fn reacts(id: u32, sources: u16) -> bool {
    if sources == 0 || sources & (SELF_UPDATE | COMMAND_UPDATE) != 0 {
        return true;
    }
    match super::support::support_side_only(id) {
        Some(face) => sources & (1 << face as u16) != 0,
        None => true,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SectionTicks {
    Unknown,
    Empty,
    Idle,
    Active,
}

impl SectionTicks {
    fn classify(section: &SubChunk) -> Self {
        let mut occupied = false;
        for &id in &section.blocks {
            if id != BLOCKS.air {
                if behavior::ticks_randomly(id) {
                    return Self::Active;
                }
                occupied = true;
            }
        }
        if occupied
            || section
                .liquid
                .as_deref()
                .is_some_and(|layer| layer.iter().any(|&id| id != BLOCKS.air))
        {
            Self::Idle
        } else {
            Self::Empty
        }
    }

    fn may_tick(self) -> bool {
        matches!(self, Self::Unknown | Self::Active)
    }
}

/// Chunks à moins de `tick_radius` d'un joueur, dont les huit voisins sont chargés
/// (PMMP `World::isChunkTickable`). Le budget de tirage se calcule ensuite par chunk, comme BDS.
fn random_ticks(cache: &mut ChunkCache, players: &[(i32, i32)]) {
    let speed = cache.block_updates.rules.random_tick_speed;
    if speed <= 0 || players.is_empty() {
        return;
    }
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
    for (cx, cz) in chunks {
        let tickable =
            (-1..=1).all(|dx| (-1..=1).all(|dz| cache.is_loaded((cx + dx) * 16, (cz + dz) * 16)));
        if !tickable {
            continue;
        }
        random_tick_chunk(cache, (cx, cz), speed, &mut rng);
    }
}

fn random_tick_chunk(cache: &mut ChunkCache, chunk: (i32, i32), speed: i32, rng: &mut impl Rng) {
    let mut flags = cache
        .block_updates
        .tickable
        .remove(&chunk)
        .unwrap_or_default();
    let Some(sections) = cache.chunk_sections(chunk) else {
        return;
    };
    flags.resize(sections.len(), SectionTicks::Unknown);
    for (flag, section) in flags.iter_mut().zip(sections) {
        if *flag == SectionTicks::Unknown {
            *flag = SectionTicks::classify(section);
        }
    }
    let occupied_height = flags
        .iter()
        .rposition(|&flag| flag != SectionTicks::Empty)
        .map_or(0, |index| index as i32 + 1);
    let active = flags.contains(&SectionTicks::Active);
    cache.block_updates.tickable.insert(chunk, flags);
    if !active {
        return;
    }

    let (min_y, _) = cache.y_bounds();
    for _ in 0..random_tick_budget(occupied_height, speed) {
        let [x, y, z] = random_tick_position(rng.gen(), occupied_height * 16);
        let may_tick = cache
            .block_updates
            .tickable
            .get(&chunk)
            .and_then(|flags| flags.get(y as usize / 16))
            .is_none_or(|flag| flag.may_tick());
        if !may_tick {
            continue;
        }
        let pos = [chunk.0 * 16 + x, min_y + y, chunk.1 * 16 + z];
        let id = cache
            .peek_block(pos[0], pos[1], pos[2])
            .unwrap_or(BLOCKS.air);
        if behavior::ticks_randomly(id) {
            behavior::on_random_tick(&mut BlockWorld::new(cache), pos, id);
        }
    }
}

/// BDS 1.26.52.3 Linux (`0x0cae5041`) et 1.26.66.1 (`0x0d098291`, adresses image).
/// Le facteur 2,5 est tronqué après multiplication par la hauteur en sous-chunks, puis le budget
/// est multiplié par la règle.
fn random_tick_budget(occupied_sections: i32, speed: i32) -> i32 {
    (occupied_sections * 5 / 2).saturating_mul(speed)
}

/// BDS (`0x0cae56ff`). Y part du bas de la dimension, avec le même reste de division
/// quand les 14 bits de hauteur ne couvrent pas un multiple entier de la colonne.
fn random_tick_position(draw: u32, height: i32) -> [i32; 3] {
    [
        ((draw >> 2) & 15) as i32,
        ((draw >> 18) as i32) % height,
        ((draw >> 10) & 15) as i32,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::mock::StepRng;

    #[test]
    fn random_tick_budget_rounds_before_applying_the_rule() {
        assert_eq!(random_tick_budget(0, 3), 0);
        assert_eq!(random_tick_budget(1, 3), 6);
        assert_eq!(random_tick_budget(2, 3), 15);
        assert_eq!(random_tick_budget(17, 160), 6720);
    }

    #[test]
    fn random_tick_y_spans_the_column_from_the_dimension_floor() {
        let draw = (264 << 18) | (7 << 10) | (12 << 2);
        assert_eq!(random_tick_position(draw, 272), [12, 264, 7]);
        assert_eq!(random_tick_position(draw, 256), [12, 8, 7]);
    }

    #[test]
    fn random_ticks_ignore_empty_sections_above_the_last_block_or_liquid() {
        let mut cache = crate::block::testing::flat_cache("random-tick-height");
        cache.set_block(0, -56, 0, BLOCKS.get("minecraft:farmland"));

        let draws = |cache: &mut ChunkCache| {
            let mut rng = StepRng::new(0, 1);
            random_tick_chunk(cache, (0, 0), 1, &mut rng);
            rng.gen::<u32>()
        };
        assert_eq!(draws(&mut cache), 2);
        cache.set_block(0, 223, 0, BLOCKS.get("minecraft:stone"));
        assert_eq!(draws(&mut cache), 45);
        cache.set_block(0, 223, 0, BLOCKS.air);
        assert_eq!(draws(&mut cache), 2);
        cache.set_liquid(0, 223, 0, BLOCKS.water);
        assert_eq!(draws(&mut cache), 45);
        cache.set_liquid(0, 223, 0, BLOCKS.air);
        assert_eq!(draws(&mut cache), 2);
    }
}

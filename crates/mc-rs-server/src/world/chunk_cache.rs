use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{mpsc, Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use tracing::{debug, error, info};

use super::block_registry::BLOCKS;
use super::chunk_serializer::{self, SubChunk};
use super::chunk_workers::{ChunkWorkers, Priority};
use super::light::{Bounds, LightKind, LightStore, LightUpdate};
use super::storage::WorldStorage;
use super::terrain_generator;

/// Shared LevelDB handle. The 3 dimension caches (overworld/nether/end) all point
/// to the SAME database (vanilla on-disk format, dimension encoded in the key).
/// A single LevelDB lock file exists, so sharing via `Arc<Mutex>` is mandatory.
pub type SharedStorage = Arc<Mutex<WorldStorage>>;

/// A column of blocks in memory (16x16xN).
pub struct ChunkColumn {
    pub x: i32,
    pub z: i32,
    /// Decompressed sub-chunks with actual runtime IDs.
    pub sub_chunks: Vec<SubChunk>,
    /// Serialized biome data (24 biome sections).
    pub biome_data: Vec<u8>,
    /// Cached network payload, invalidated on block changes.
    pub network_payload: Vec<u8>,
    /// True if network_payload needs to be rebuilt from sub_chunks.
    pub payload_dirty: bool,
    /// Number of sub-chunks to send to the client.
    pub sub_chunk_count: u32,
    /// Cache du LevelChunk packet déjà compressé en Zlib (shared batch),
    /// prêt à être passé à `prepare_for_send` (encryption per-player).
    /// Évite N compressions Zlib quand N joueurs chargent le même chunk.
    /// Invalidé à chaque set_block en même temps que `payload_dirty`.
    pub cached_zlib_batch: Option<Vec<u8>>,
    /// Block entities de la colonne (coffres, spawners, panneaux…). Inclus dans le
    /// payload réseau (après le border byte) et persistés en LevelDB (clé '1').
    pub block_entities: Vec<crate::block_entities::BlockEntity>,
    /// Lumière des blocs et du ciel (`world/light.rs`), calculée à l'arrivée du chunk.
    pub light: super::light::ChunkLight,
    /// Créatures des structures d'un chunk qui vient d'être généré, à créer une fois
    /// ([`ChunkCache::take_structure_mobs`]) ; vide pour un chunk lu sur le disque.
    pub structure_mobs: Vec<super::worldgen::structures::StructureMob>,
    /// Entités sauvegardées dans ce chunk, lues à son chargement (`entity_storage`).
    pub stored_actors: Vec<crate::entity_storage::StoredActor>,
    /// Liquides posés par la génération qui attendent leur première mise à jour (sources de lave du Nether) :
    /// programmés quand les huit chunks voisins sont chargés ([`ChunkCache::release_generation_ticks`]),
    /// sauvegardés avec le chunk d'ici là.
    pub liquid_ticks: Vec<[i32; 3]>,
    /// Tuiles à renvoyer en `BlockActorData` après le premier envoi du chunk à un joueur
    /// ([`tiles_refreshed_on_load`]) ; vide pour un chunk généré.
    pub refresh_tiles: Vec<[i32; 3]>,
}

/// Tuiles qu'un chunk lu sur le disque renvoie une fois en `BlockActorData`, peu après son envoi au joueur.
/// Relevé sur BDS 1.26.70.3 (harnais `panneaux/texte-sauvegarde`, sondes de redémarrage, de reconnexion et
/// d'absence) : panneaux, panneaux suspendus et étagères, à chaque chargement du chunk depuis le disque (après
/// un redémarrage, une reconnexion, une absence assez longue pour qu'il soit déchargé), une seule fois même si
/// le chunk est renvoyé ensuite ; jamais pour les coffres, fours, bannières et pots de fleurs.
fn tiles_refreshed_on_load(block_entities: &[crate::block_entities::BlockEntity]) -> Vec<[i32; 3]> {
    use crate::block_entities::BlockEntityKind;
    block_entities
        .iter()
        .filter(|be| {
            matches!(
                be.kind,
                BlockEntityKind::Sign | BlockEntityKind::HangingSign | BlockEntityKind::Shelf
            )
        })
        .map(|be| be.position)
        .collect()
}

impl ChunkColumn {
    /// Get the network-ready payload, rebuilding if needed.
    pub fn get_network_payload(&mut self) -> &[u8] {
        if self.payload_dirty {
            self.network_payload = chunk_serializer::rebuild_network_payload(
                &self.sub_chunks,
                &self.biome_data,
                &self.block_entities,
            );
            self.payload_dirty = false;
            // Le payload a changé → invalider la batch Zlib cachée.
            self.cached_zlib_batch = None;
        }
        &self.network_payload
    }

    /// Paquet LevelChunk de la colonne, encodé et compressé en Zlib une fois pour tous les joueurs (voir
    /// `cached_zlib_batch`), prêt pour `prepare_for_send`.
    pub fn level_chunk_zlib_batch(&mut self, dimension_id: i32) -> &[u8] {
        if self.payload_dirty || self.cached_zlib_batch.is_none() {
            let payload = self.get_network_payload().to_vec();
            let packet = mc_rs_proto::packets::chunks::LevelChunk {
                chunk_x: self.x,
                chunk_z: self.z,
                dimension_id,
                sub_chunk_count: self.sub_chunk_count,
                sub_chunk_limit: None,
                cache_enabled: false,
                payload,
            };
            self.cached_zlib_batch = Some(crate::connection::encode_shared_batch(
                mc_rs_proto::packets::packet_id::LEVEL_CHUNK,
                &packet.encode(),
                mc_rs_proto::batch::CompressionAlgorithm::Zlib,
            ));
        }
        self.cached_zlib_batch.as_deref().unwrap_or_default()
    }
}

mod access;
mod column_state;
mod load;
mod persist;

use load::*;

/// Un chunk sérialisé au format de la LevelDB, prêt à être écrit.
struct ChunkRecord {
    cx: i32,
    cz: i32,
    sub_chunks: Vec<Vec<u8>>,
    biome_data: Vec<u8>,
    block_entities: Vec<u8>,
    liquid_ticks: Vec<[i32; 3]>,
}

impl ChunkRecord {
    fn of(cx: i32, cz: i32, chunk: &ChunkColumn) -> Self {
        let kept_sub_chunks = usize::min(chunk.sub_chunks.len(), chunk.sub_chunk_count as usize);
        Self {
            cx,
            cz,
            sub_chunks: chunk
                .sub_chunks
                .iter()
                .take(kept_sub_chunks)
                .map(SubChunk::serialize)
                .collect(),
            biome_data: chunk.biome_data.clone(),
            block_entities: crate::block_entities::serialize_le(&chunk.block_entities),
            liquid_ticks: chunk.liquid_ticks.clone(),
        }
    }

    fn write(&self, storage: &mut WorldStorage, dim: i32) {
        let (cx, cz) = (self.cx, self.cz);
        storage.save_chunk_version(dim, cx, cz);
        storage.save_finalization(dim, cx, cz);
        storage.save_biome_data(dim, cx, cz, &self.biome_data);
        storage.save_block_entities(dim, cx, cz, &self.block_entities);
        storage.save_generation_ticks(dim, cx, cz, &self.liquid_ticks);
        for (i, serialized) in self.sub_chunks.iter().enumerate() {
            storage.save_sub_chunk(dim, cx, cz, i as u8, serialized);
        }
        let max_sub_chunks = crate::dimensions::DimensionId::from_id(dim)
            .map(|d| d.sub_chunk_count() as usize)
            .unwrap_or(24);
        for y_index in self.sub_chunks.len()..max_sub_chunks {
            storage.delete_sub_chunk(dim, cx, cz, y_index as u8);
        }
    }
}

/// Les chunks modifiés d'une dimension, sérialisés, à écrire dans la LevelDB partagée.
struct DirtySave {
    storage: SharedStorage,
    dimension: i32,
    records: Vec<ChunkRecord>,
    serialized_in: Duration,
    /// Numéro de cette sauvegarde, publié dans `written` une fois écrite (voir `ChunkCache::in_flight`).
    generation: u64,
    written: Arc<AtomicU64>,
}

impl DirtySave {
    fn write(self) {
        let started = Instant::now();
        let Ok(mut storage) = self.storage.lock() else {
            error!("LevelDB empoisonnée : sauvegarde perdue");
            return;
        };
        for record in &self.records {
            record.write(&mut storage, self.dimension);
        }
        storage.flush();
        self.written
            .fetch_max(self.generation, AtomicOrdering::Release);
        if !self.records.is_empty() {
            info!(
                "Saved {} dirty chunks (sérialisés en {} ms, écrits en {} ms)",
                self.records.len(),
                self.serialized_in.as_millis(),
                started.elapsed().as_millis()
            );
        }
    }
}

/// Demande d'un chunk confiée aux workers.
#[derive(Debug, Clone, Copy)]
struct PendingChunk {
    /// Meilleure priorité demandée (distance au carré, en chunks, au joueur le plus proche qui l'attend).
    priority: Priority,
    /// Dernière demande : la file d'un joueur redemande à chaque envoi les chunks qu'elle attend.
    requested: Instant,
    /// Un worker le charge ou le génère.
    running: bool,
}

/// Une demande que personne n'a renouvelée depuis ce délai est abandonnée si aucun worker ne l'a commencée :
/// le joueur est parti, ou des chunks plus proches de lui sont passés devant. PMMP rejette de même la
/// population d'un chunk qui n'a plus de chargeur (`World::unregisterChunkLoader`).
const ABANDON_REQUEST_AFTER: Duration = Duration::from_secs(2);

/// Chunks chargés ou générés sur place, dans le thread appelant, par un cache qui a des workers : une lecture
/// de bloc dans un chunk absent (`get_block`), en général depuis la boucle principale. Affiché par `/timings`.
static INLINE_LOADS: AtomicU64 = AtomicU64::new(0);

/// Chunks déchargés depuis le démarrage, toutes dimensions ([`ChunkCache::unload_unused`]).
static UNLOADED: AtomicU64 = AtomicU64::new(0);

/// Chunks générés (absents de la LevelDB) depuis le démarrage, toutes dimensions.
static GENERATED: AtomicU64 = AtomicU64::new(0);

/// Temps passé à produire les chunks de [`GENERATED`], lumière comprise, en nanosecondes, tous threads
/// confondus.
static GENERATION_NANOS: AtomicU64 = AtomicU64::new(0);

/// Chunks générés depuis le démarrage et temps total passé à les générer. Lu par `/genbench`.
pub fn generation_totals() -> (u64, Duration) {
    (
        GENERATED.load(AtomicOrdering::Relaxed),
        Duration::from_nanos(GENERATION_NANOS.load(AtomicOrdering::Relaxed)),
    )
}

/// Total de [`UNLOADED`] depuis le démarrage.
pub fn unloaded_chunks() -> u64 {
    UNLOADED.load(AtomicOrdering::Relaxed)
}

/// Total de [`INLINE_LOADS`] depuis le démarrage.
pub fn inline_loads() -> u64 {
    INLINE_LOADS.load(AtomicOrdering::Relaxed)
}

/// Au début d'une tâche : vrai si le chunk est encore à faire et que cette tâche le prend. Faux pour une tâche
/// en double (chunk déjà pris ou inséré) et pour une demande abandonnée, retirée ici.
fn claim_pending(cache: &Weak<Mutex<ChunkCache>>, cx: i32, cz: i32) -> bool {
    let Some(cache) = cache.upgrade() else {
        return false;
    };
    let Ok(mut cache) = cache.lock() else {
        return false;
    };
    if cache.chunks.contains_key(&(cx, cz)) {
        cache.pending.remove(&(cx, cz));
        return false;
    }
    let Some(pending) = cache.pending.get_mut(&(cx, cz)) else {
        return false;
    };
    if pending.running {
        return false;
    }
    if pending.requested.elapsed() > ABANDON_REQUEST_AFTER {
        cache.pending.remove(&(cx, cz));
        return false;
    }
    pending.running = true;
    true
}

/// Délai avant de décharger un chunk que plus rien n'utilise (PMMP `World::unloadChunks` : 30 s).
const UNLOAD_DELAY: Duration = Duration::from_secs(30);
/// Chunks déchargés au plus par passe et par dimension (PMMP `World::unloadChunks` : 96 par tick).
const MAX_UNLOADS_PER_PASS: usize = 96;

/// Lien d'un cache vers les workers : la file des tâches et le cache lui-même (en référence faible, pour
/// que les tâches en attente n'empêchent pas sa destruction).
struct WorkerLink {
    workers: ChunkWorkers,
    cache: Weak<Mutex<ChunkCache>>,
}

fn fallback_biome_data() -> Vec<u8> {
    let biome = chunk_serializer::serialize_biome_section_single(1);
    let mut biome_data = Vec::with_capacity(biome.len() * 24);
    for _ in 0..24 {
        biome_data.extend_from_slice(&biome);
    }
    biome_data
}

/// Biome (identifiant vanilla `"minecraft:..."`) du worldgen moderne « noise »
/// à une position monde. Reproduit EXACTEMENT la passe de génération du chunk
/// (`ClimateSampler::sample(x>>2, y>>2, z>>2)` → `BiomeParameters::find`), via
/// les seules API **publiques** de `world::worldgen` — donc le biome est
/// identique à celui que voit le joueur, sans dépendre des internes du worldgen
/// (édités par ailleurs). La table climatique ne dépend pas du seed → static
/// globale ; le router de densité en dépend → caché et reconstruit au
/// changement de seed (construction coûteuse).
///
/// Le worldgen nomme les biomes « à la Java » (`badlands`, `snowy_plains`…),
/// alors que la table de tags `biomes_vanilla` utilise les noms Bedrock legacy
/// (`mesa`, `ice_plains`…). Le pont entre les deux est l'**ID réseau Bedrock**
/// (`bedrock_ids`, mapping Geyser validé) → `biome::biome_identifier`.
fn noise_biome_identifier(seed: u64, x: i32, y: i32, z: i32) -> &'static str {
    use crate::world::worldgen::climate::{ClimateSampler, OverworldBiomes};
    use crate::world::worldgen::density::{self, NoiseRouter};
    use std::sync::{LazyLock, Mutex};

    static BIOMES: LazyLock<OverworldBiomes> =
        LazyLock::new(crate::world::worldgen::climate::load_overworld);
    static ROUTER: LazyLock<Mutex<(u64, Option<NoiseRouter>)>> =
        LazyLock::new(|| Mutex::new((0, None)));

    let bedrock_id = {
        let mut guard = ROUTER.lock().unwrap();
        if guard.1.is_none() || guard.0 != seed {
            *guard = (seed, Some(density::build_overworld(seed)));
        }
        let climate = ClimateSampler::from_router(guard.1.as_ref().unwrap());
        let idx = BIOMES.params.find(&climate.sample(x >> 2, y >> 2, z >> 2));
        BIOMES.bedrock_ids[idx as usize]
    };
    // Pont ID Bedrock → identifiant legacy connu de `biomes_vanilla`. Les
    // biomes non couverts (rares, ex. certains caves/1.21) retombent sur
    // plains : pas de tag spécifique, mais identifiant valide.
    super::biome::biome_identifier(bedrock_id).unwrap_or("minecraft:plains")
}

/// In-memory chunk cache with LevelDB persistence.
pub struct ChunkCache {
    chunks: HashMap<(i32, i32), ChunkColumn>,
    dirty: HashSet<(i32, i32)>,
    /// Positions modifiées par `set_block` / `set_liquid` depuis le dernier `take_changes` : le moteur de
    /// liquides en déduit les liquides voisins à mettre à jour (vanilla : mise à jour des voisins).
    changes: Vec<[i32; 3]>,
    storage: Option<SharedStorage>,
    seed: u64,
    generator: String,
    /// Numeric dimension id (0=overworld, 1=nether, 2=end) — used for LevelDB keys
    /// and the per-chunk `dimension_id` sent on the wire.
    dimension: i32,
    /// Chunks confiés aux workers et pas encore insérés.
    pending: HashMap<(i32, i32), PendingChunk>,
    /// Chunks que plus rien n'utilise, avec l'instant où ils ont cessé de servir (PMMP `World::$unloadQueue`).
    unload_queue: HashMap<(i32, i32), Instant>,
    /// Chunks confiés au thread d'écriture, avec le numéro de leur dernière sauvegarde. Un chunk n'est déchargé,
    /// et un chunk déchargé (entités écrites à son déchargement) n'est relu, qu'une fois celle-ci écrite : relu
    /// trop tôt depuis la LevelDB, il reviendrait sans ses modifications.
    in_flight: HashMap<(i32, i32), u64>,
    /// Numéro de la dernière sauvegarde préparée.
    save_generation: u64,
    /// Numéro de la dernière sauvegarde écrite, publié par le thread d'écriture.
    saved_generation: Arc<AtomicU64>,
    /// Créatures des structures des chunks générés depuis le dernier [`Self::take_structure_mobs`].
    structure_mobs: Vec<super::worldgen::structures::StructureMob>,
    /// Entités sauvegardées des chunks chargés depuis le dernier [`Self::take_stored_actors`].
    stored_actors: Vec<crate::entity_storage::StoredActor>,
    /// Chunks chargés dont des liquides de la génération attendent leur première mise à jour
    /// ([`ChunkColumn::liquid_ticks`]).
    generation_ticks: HashSet<(i32, i32)>,
    /// Workers de chargement et de génération ; sans eux, `request_chunk` charge sur place.
    workers: Option<WorkerLink>,
    /// Thread d'écriture des sauvegardes, commun aux trois dimensions ; sans lui, elles s'écrivent sur place.
    pub(super) saver: Option<ChunkWorkers>,
    /// Démarrage du monde pour les clés des entités (`entity_storage`), lu une fois à l'ouverture.
    actor_world_start: u32,
    /// Mises à jour programmées, file des voisins, règles et effets des blocs de cette dimension
    /// (`crate::block::updater`).
    pub block_updates: crate::block::updater::BlockUpdates,
    /// Mises à jour de lumière préparées par `set_block`, propagées une fois par tick de jeu (PMMP
    /// `World::$skyLightUpdate`, `World::$blockLightUpdate`).
    sky_light_update: LightUpdate,
    block_light_update: LightUpdate,
}

/// Les chunks en mémoire d'une dimension, vus par le moteur d'éclairage (PMMP `SubChunkExplorer` sur `World`).
struct CacheLightStore<'a> {
    chunks: &'a mut HashMap<(i32, i32), ChunkColumn>,
    bounds: Bounds,
}

impl CacheLightStore<'_> {
    fn column(&self, x: i32, z: i32) -> &ChunkColumn {
        &self.chunks[&(x >> 4, z >> 4)]
    }

    fn column_mut(&mut self, x: i32, z: i32) -> &mut ChunkColumn {
        self.chunks.get_mut(&(x >> 4, z >> 4)).unwrap()
    }
}

impl LightStore for CacheLightStore<'_> {
    fn bounds(&self) -> Bounds {
        self.bounds
    }

    fn has_chunk(&self, cx: i32, cz: i32) -> bool {
        self.chunks.contains_key(&(cx, cz))
    }

    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        let sub = ((y - self.bounds.min_y) >> 4) as usize;
        self.column(x, z)
            .sub_chunks
            .get(sub)
            .map_or(BLOCKS.air, |s| {
                s.get_block((x & 15) as usize, self.bounds.local_y(y), (z & 15) as usize)
            })
    }

    fn light(&self, kind: LightKind, x: i32, y: i32, z: i32) -> u8 {
        let sub = ((y - self.bounds.min_y) >> 4) as usize;
        let light = &self.column(x, z).light;
        let arrays = match kind {
            LightKind::Block => &light.block,
            LightKind::Sky => &light.sky,
        };
        arrays.get(sub).map_or(0, |a| {
            a.get((x & 15) as usize, self.bounds.local_y(y), (z & 15) as usize)
        })
    }

    fn set_light(&mut self, kind: LightKind, x: i32, y: i32, z: i32, level: u8) {
        let sub = ((y - self.bounds.min_y) >> 4) as usize;
        let local_y = self.bounds.local_y(y);
        let light = &mut self.column_mut(x, z).light;
        let arrays = match kind {
            LightKind::Block => &mut light.block,
            LightKind::Sky => &mut light.sky,
        };
        if let Some(array) = arrays.get_mut(sub) {
            array.set((x & 15) as usize, local_y, (z & 15) as usize, level);
        }
    }

    fn height(&self, x: i32, z: i32) -> i32 {
        self.column(x, z)
            .light
            .height((x & 15) as usize, (z & 15) as usize)
    }

    fn set_height(&mut self, x: i32, z: i32, height: i32) {
        self.column_mut(x, z)
            .light
            .set_height((x & 15) as usize, (z & 15) as usize, height);
    }

    fn highest_block(&self, x: i32, z: i32) -> Option<i32> {
        super::light::highest_block_in(&self.column(x, z).sub_chunks, self.bounds, x, z)
    }
}

impl ChunkCache {
    /// Open the shared LevelDB at `world_dir`, or `None` if it can't be opened
    /// (the server then runs purely generative, no persistence).
    pub fn open_shared_storage(world_dir: &Path) -> Option<SharedStorage> {
        match WorldStorage::open(world_dir) {
            Ok(s) => {
                info!("World storage opened at {:?}", world_dir);
                Some(Arc::new(Mutex::new(s)))
            }
            Err(e) => {
                info!("No world storage (will generate all chunks): {}", e);
                None
            }
        }
    }

    /// Create a new overworld chunk cache that owns a freshly opened LevelDB.
    /// Convenience for the single-world path; multi-dimension setups use
    /// [`Self::with_shared_storage`] so all 3 caches share one database.
    pub fn new(world_dir: &Path, seed: u64, generator: &str) -> Self {
        let storage = Self::open_shared_storage(world_dir);
        Self::with_shared_storage(storage, seed, generator, 0)
    }

    /// Create a cache for a given dimension, backed by a shared LevelDB handle.
    pub fn with_shared_storage(
        storage: Option<SharedStorage>,
        seed: u64,
        generator: &str,
        dimension: i32,
    ) -> Self {
        let actor_world_start = storage
            .as_ref()
            .and_then(|s| s.lock().ok().map(|s| s.actors.world_start()))
            .unwrap_or(0);
        Self {
            chunks: HashMap::new(),
            dirty: HashSet::new(),
            changes: Vec::new(),
            storage,
            seed,
            generator: generator.to_lowercase(),
            dimension,
            pending: HashMap::new(),
            unload_queue: HashMap::new(),
            in_flight: HashMap::new(),
            save_generation: 0,
            saved_generation: Arc::new(AtomicU64::new(0)),
            structure_mobs: Vec::new(),
            stored_actors: Vec::new(),
            generation_ticks: HashSet::new(),
            workers: None,
            saver: None,
            actor_world_start,
            block_updates: Default::default(),
            sky_light_update: LightUpdate::new(LightKind::Sky),
            block_light_update: LightUpdate::new(LightKind::Block),
        }
    }

    /// Branche les workers de chargement et de génération sur `cache`.
    pub fn attach_workers(cache: &Arc<Mutex<ChunkCache>>, workers: ChunkWorkers) {
        if let Ok(mut guard) = cache.lock() {
            guard.workers = Some(WorkerLink {
                workers,
                cache: Arc::downgrade(cache),
            });
        }
    }

    /// Vrai si le chunk est en mémoire, prêt à être envoyé. Sinon, il est confié aux workers et la réponse est
    /// faux ; sans workers, il est chargé ou généré sur place. PMMP : `World::requestChunkPopulation`, appelé par
    /// `Player::requestChunks`.
    ///
    /// `priority` est la distance au carré, en chunks, entre le chunk et le joueur qui le demande : les workers
    /// prennent d'abord les plus proches, tous joueurs confondus. Un chunk déjà confié n'est confié à nouveau que
    /// si la priorité s'améliore (le joueur s'en est approché) ; la tâche en double s'arrête d'elle-même. Chaque
    /// appel renouvelle la demande (voir [`ABANDON_REQUEST_AFTER`]).
    pub fn request_chunk(&mut self, cx: i32, cz: i32, priority: Priority) -> bool {
        if self.chunks.contains_key(&(cx, cz)) {
            return true;
        }
        if self.held_for_writing(cx, cz) {
            return false;
        }
        let now = Instant::now();
        if let Some(pending) = self.pending.get_mut(&(cx, cz)) {
            pending.requested = now;
            if pending.running || priority >= pending.priority {
                return false;
            }
        }
        let Some(link) = &self.workers else {
            self.ensure_chunk_loaded(cx, cz);
            return true;
        };
        let target = link.cache.clone();
        let storage = self.storage.clone();
        let generator = self.generator.clone();
        let (seed, dim) = (self.seed, self.dimension);
        let job = Box::new(move || {
            if !claim_pending(&target, cx, cz) {
                return;
            }
            // Ni le cache ni la LevelDB ne sont tenus pendant la génération.
            let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let (mut column, generated) =
                    load_or_generate(storage.as_ref(), dim, &generator, seed, cx, cz);
                // Compression faite ici plutôt qu'au premier envoi, dans la boucle principale.
                column.level_chunk_zlib_batch(dim);
                // Un chunk généré est aussi écrit ici : la sauvegarde automatique, dans la boucle
                // principale, ne sérialise plus que les chunks modifiés (224 ms pour 197 chunks générés,
                // 40-PERFORMANCE.md). Pas de flush : l'écriture est dans le journal de la LevelDB.
                let written = generated
                    && storage
                        .as_ref()
                        .is_some_and(|storage| match storage.lock() {
                            Ok(mut storage) => {
                                ChunkRecord::of(cx, cz, &column).write(&mut storage, dim);
                                true
                            }
                            Err(_) => false,
                        });
                (column, generated && !written)
            }));
            let Some(cache) = target.upgrade() else {
                return;
            };
            let Ok(mut cache) = cache.lock() else {
                return;
            };
            cache.pending.remove(&(cx, cz));
            match built {
                Ok((column, unsaved)) => cache.insert_column(cx, cz, column, unsaved),
                Err(_) => error!(
                    "Échec du chargement du chunk ({cx}, {cz}) de la dimension {dim}, redemandé au prochain envoi"
                ),
            }
        });
        if link.workers.submit_with_priority(priority, job) {
            self.pending.insert(
                (cx, cz),
                PendingChunk {
                    priority,
                    requested: now,
                    running: false,
                },
            );
            false
        } else {
            self.pending.remove(&(cx, cz));
            self.ensure_chunk_loaded(cx, cz);
            true
        }
    }

    /// Demandes en attente des workers (chunks confiés et pas encore insérés).
    pub fn pending_requests(&self) -> usize {
        self.pending.len()
    }

    /// Insère un chunk chargé ou généré, sauf s'il est déjà en mémoire (chargé sur place entre-temps, et
    /// peut-être déjà modifié : on garde celui-là). `unsaved` : généré et pas encore écrit dans la LevelDB.
    fn insert_column(&mut self, cx: i32, cz: i32, mut column: ChunkColumn, unsaved: bool) {
        if self.chunks.contains_key(&(cx, cz)) {
            return;
        }
        self.structure_mobs.append(&mut column.structure_mobs);
        self.stored_actors.append(&mut column.stored_actors);
        if !column.liquid_ticks.is_empty() {
            self.generation_ticks.insert((cx, cz));
        }
        self.chunks.insert((cx, cz), column);
        if unsaved && self.storage.is_some() {
            self.dirty.insert((cx, cz));
            crate::map::exploration::note_generated(self.dimension, cx, cz);
        }
    }

    /// Créatures des structures des chunks générés depuis le dernier appel, à créer une seule fois : un chunk
    /// relu sur le disque n'en rend plus.
    pub fn take_structure_mobs(&mut self) -> Vec<super::worldgen::structures::StructureMob> {
        std::mem::take(&mut self.structure_mobs)
    }

    /// Remet en attente des créatures de structures prises par [`Self::take_structure_mobs`] et pas encore créées.
    pub fn defer_structure_mobs(
        &mut self,
        mut mobs: Vec<super::worldgen::structures::StructureMob>,
    ) {
        self.structure_mobs.append(&mut mobs);
    }

    /// Programme la première mise à jour des liquides posés par la génération (sources de lave du Nether), sans
    /// délai, dans chaque chunk dont les huit voisins sont chargés : la lave coule alors dans tous les sens.
    /// Comme BDS, la mise à jour n'est faite que si le bloc est encore un liquide. Le chunk est ensuite
    /// réécrit sans eux. Appelé au début de chaque tick de jeu des blocs.
    pub fn release_generation_ticks(&mut self) {
        if self.generation_ticks.is_empty() {
            return;
        }
        let ready: Vec<(i32, i32)> = self
            .generation_ticks
            .iter()
            .copied()
            .filter(|&(cx, cz)| {
                (-1..=1).all(|dx| (-1..=1).all(|dz| self.chunks.contains_key(&(cx + dx, cz + dz))))
            })
            .collect();
        for chunk in ready {
            self.generation_ticks.remove(&chunk);
            let Some(column) = self.chunks.get_mut(&chunk) else {
                continue;
            };
            let ticks = std::mem::take(&mut column.liquid_ticks);
            for pos in ticks {
                let id = self.get_block(pos[0], pos[1], pos[2]);
                if crate::liquid_flow::Liquid::from_id(id).is_some() {
                    self.block_updates.schedule(pos, 0);
                }
            }
            if self.storage.is_some() {
                self.dirty.insert(chunk);
            }
        }
    }

    /// Entités sauvegardées des chunks chargés depuis le dernier appel, à remettre dans le monde
    /// (`entity_storage::spawn_loaded`).
    pub fn take_stored_actors(&mut self) -> Vec<crate::entity_storage::StoredActor> {
        std::mem::take(&mut self.stored_actors)
    }

    /// La base LevelDB partagée par les dimensions, s'il y en a une.
    pub fn storage(&self) -> Option<SharedStorage> {
        self.storage.clone()
    }

    /// Démarrage du monde, partie haute des clés d'entités écrites par cette session.
    pub fn actor_world_start(&self) -> u32 {
        self.actor_world_start
    }

    /// Exécute `job` sur le thread d'écriture, après les sauvegardes de chunks déjà en file (sur place sans
    /// lui), et attend sa fin si `wait` (arrêt du serveur).
    pub fn run_on_saver(&self, job: super::chunk_workers::Job, wait: bool) {
        let Some(saver) = &self.saver else {
            job();
            return;
        };
        if !wait {
            if !saver.submit(job) {
                error!("Thread d'écriture arrêté : sauvegarde perdue");
            }
            return;
        }
        let (done, finished) = mpsc::channel();
        if saver.submit(Box::new(move || {
            job();
            let _ = done.send(());
        })) {
            let _ = finished.recv();
        } else {
            error!("Thread d'écriture arrêté : sauvegarde perdue");
        }
    }
}

#[cfg(test)]
mod tests;

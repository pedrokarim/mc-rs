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

/// Charge un chunk de la LevelDB ou le génère, sans toucher au cache : appelé par la boucle principale
/// (chargement sur place) comme par les workers. Le booléen est vrai pour un chunk généré (à sauvegarder).
fn load_or_generate(
    storage: Option<&SharedStorage>,
    dim: i32,
    generator: &str,
    seed: u64,
    cx: i32,
    cz: i32,
) -> (ChunkColumn, bool) {
    let started = Instant::now();
    let (mut column, generated) = match storage.and_then(|s| load_stored(s, dim, cx, cz)) {
        Some(column) => (column, false),
        None => (generate(generator, seed, cx, cz), true),
    };
    // PMMP `LightPopulationTask` : la lumière n'est pas sauvegardée, elle est recalculée à chaque arrivée.
    column.light = super::light::populate(&column.sub_chunks, cx, cz, dim);
    if generated {
        GENERATED.fetch_add(1, AtomicOrdering::Relaxed);
        GENERATION_NANOS.fetch_add(
            u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX),
            AtomicOrdering::Relaxed,
        );
    }
    // Entités du chunk, même généré : une entité a pu être sauvegardée dans un chunk jamais écrit.
    if let Some(Ok(mut s)) = storage.map(|s| s.lock()) {
        column.stored_actors = crate::entity_storage::read_chunk(&mut s, dim, cx, cz);
    }
    (column, generated)
}

/// Chunk lu dans la LevelDB, `None` s'il n'y est pas.
fn load_stored(storage_arc: &SharedStorage, dim: i32, cx: i32, cz: i32) -> Option<ChunkColumn> {
    let mut storage = storage_arc.lock().unwrap();
    if !storage.has_chunk(dim, cx, cz) {
        return None;
    }
    let stored_sub_chunks = storage.load_sub_chunks(dim, cx, cz);
    if stored_sub_chunks.is_empty() {
        return None;
    }
    debug!(
        "Loaded chunk ({}, {}) from LevelDB ({} sub-chunks)",
        cx,
        cz,
        stored_sub_chunks.len()
    );
    // Reconstruct from stored sub-chunk data
    let mut payload = Vec::with_capacity(4096);
    for (_y_idx, data) in &stored_sub_chunks {
        payload.extend_from_slice(data);
    }
    let mut biome_data = storage
        .load_biome_data(dim, cx, cz)
        .unwrap_or_else(fallback_biome_data);
    // Biomes sauvegardés avec l'ancien format (sections de 64
    // cases) : convertis une fois et réécrits sur disque.
    if let Some(upgraded) = chunk_serializer::upgrade_legacy_biome_data(&biome_data) {
        storage.save_biome_data(dim, cx, cz, &upgraded);
        biome_data = upgraded;
    }
    payload.extend_from_slice(&biome_data);
    payload.push(0); // border blocks

    let block_entities = storage
        .load_block_entities(dim, cx, cz)
        .map(|d| crate::block_entities::parse_le(&d))
        .unwrap_or_default();
    let liquid_ticks = storage.load_generation_ticks(dim, cx, cz);
    // Le décodage se fait sans tenir la LevelDB, partagée par les trois dimensions.
    drop(storage);

    let sub_count = stored_sub_chunks.len() as u32;
    let (sub_chunks, _) = chunk_serializer::parse_chunk_payload(&payload, sub_count, BLOCKS.air);
    let refresh_tiles = tiles_refreshed_on_load(&block_entities);

    Some(ChunkColumn {
        x: cx,
        z: cz,
        sub_chunks,
        biome_data,
        network_payload: payload,
        // Reconstruire le payload avec les block entities si présentes.
        payload_dirty: !block_entities.is_empty(),
        sub_chunk_count: sub_count,
        cached_zlib_batch: None,
        block_entities,
        light: super::light::ChunkLight::dark(0, 0),
        structure_mobs: Vec::new(),
        stored_actors: Vec::new(),
        liquid_ticks,
        refresh_tiles,
    })
}

/// Génère un chunk avec le générateur configuré. Le Nether (forteresse) et le générateur `noise`
/// (structures) émettent des block entities.
fn generate(generator: &str, seed: u64, cx: i32, cz: i32) -> ChunkColumn {
    let mut structure_mobs = Vec::new();
    let mut liquid_ticks = Vec::new();
    let (sub_count, payload, block_entities) = match generator {
        "flat" => {
            let (c, p) = super::flat_generator::generate_flat_chunk();
            (c, p, Vec::new())
        }
        "noise" => {
            let (c, p, b, mobs) =
                super::worldgen::noise_chunk::generate_noise_chunk_with_mobs(cx, cz, seed);
            structure_mobs = mobs;
            (c, p, b)
        }
        // Nether : terrain + décoration + forteresse (avec coffres/spawners).
        "nether" => {
            let chunk = super::nether_generator::generate_nether_chunk(cx, cz, seed);
            structure_mobs = chunk.mobs;
            liquid_ticks = chunk.liquid_ticks;
            (chunk.sub_chunk_count, chunk.payload, chunk.block_entities)
        }
        // End : relief, piliers, cités (avec coffres) et décoration.
        "end" => super::end_generator::generate_end_chunk(cx, cz, seed),
        _ => {
            let (c, p) = terrain_generator::generate_terrain_chunk(cx, cz, seed);
            (c, p, Vec::new())
        }
    };

    let (sub_chunks, biome_data) =
        chunk_serializer::parse_chunk_payload(&payload, sub_count, BLOCKS.air);

    ChunkColumn {
        x: cx,
        z: cz,
        sub_chunks,
        biome_data,
        network_payload: payload,
        // Reconstruire le payload avec les block entities si présentes.
        payload_dirty: !block_entities.is_empty(),
        sub_chunk_count: sub_count,
        cached_zlib_batch: None,
        block_entities,
        light: super::light::ChunkLight::dark(0, 0),
        structure_mobs,
        stored_actors: Vec::new(),
        liquid_ticks,
        refresh_tiles: Vec::new(),
    }
}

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

    /// Set the dimension this cache belongs to (builder style).
    pub fn with_dimension(mut self, dimension: i32) -> Self {
        self.dimension = dimension;
        self
    }

    /// The numeric dimension id of this cache.
    pub fn dimension(&self) -> i32 {
        self.dimension
    }

    /// Get a chunk, loading from disk or generating if needed.
    pub fn get_chunk(&mut self, cx: i32, cz: i32) -> &ChunkColumn {
        self.ensure_chunk_loaded(cx, cz);
        self.chunks.get(&(cx, cz)).unwrap()
    }

    /// Get a mutable reference to a chunk.
    pub fn get_chunk_mut(&mut self, cx: i32, cz: i32) -> &mut ChunkColumn {
        self.ensure_chunk_loaded(cx, cz);
        self.chunks.get_mut(&(cx, cz)).unwrap()
    }

    /// Ensure a chunk is loaded in the cache (sur place, dans le thread appelant).
    fn ensure_chunk_loaded(&mut self, cx: i32, cz: i32) {
        if self.chunks.contains_key(&(cx, cz)) {
            return;
        }
        // Écriture en file sur un chunk déchargé : le thread d'écriture la finit en quelques millisecondes.
        while self.held_for_writing(cx, cz) {
            std::thread::sleep(Duration::from_millis(1));
        }
        if self.workers.is_some() {
            INLINE_LOADS.fetch_add(1, AtomicOrdering::Relaxed);
            debug!(
                "chunk ({cx}, {cz}) de la dimension {} chargé sur place, hors des workers",
                self.dimension
            );
        }
        let (column, generated) = load_or_generate(
            self.storage.as_ref(),
            self.dimension,
            &self.generator,
            self.seed,
            cx,
            cz,
        );
        self.insert_column(cx, cz, column, generated);
    }

    /// Bornes Y (min_y, hauteur) de la dimension de ce cache. Les sub-chunks sont
    /// indexés depuis `min_y` : overworld -64 (24 sections), nether 0 (8), end 0 (16).
    pub(crate) fn y_bounds(&self) -> (i32, i32) {
        crate::dimensions::DimensionId::from_id(self.dimension)
            .map(|d| (d.min_y(), d.max_y() - d.min_y()))
            .unwrap_or((-64, 384))
    }

    /// Get a block's runtime ID at world coordinates.
    pub fn get_block(&mut self, world_x: i32, world_y: i32, world_z: i32) -> u32 {
        let cx = world_x.div_euclid(16);
        let cz = world_z.div_euclid(16);
        let local_x = world_x.rem_euclid(16) as usize;
        let (min_y, height) = self.y_bounds();
        let local_y_offset = world_y - min_y;
        let local_z = world_z.rem_euclid(16) as usize;

        if !(0..height).contains(&local_y_offset) {
            return BLOCKS.air;
        }

        let sub_idx = local_y_offset as usize / 16;
        let local_y = local_y_offset as usize % 16;

        self.ensure_chunk_loaded(cx, cz);
        let chunk = self.chunks.get(&(cx, cz)).unwrap();

        if sub_idx >= chunk.sub_chunks.len() {
            return BLOCKS.air;
        }

        chunk.sub_chunks[sub_idx].get_block(local_x, local_y, local_z)
    }

    /// Identifiant de biome (`"minecraft:forest"`, …) au point monde, calculé
    /// selon le **générateur actif** pour correspondre au biome réellement
    /// généré et visible par le joueur (comme Bedrock, qui teste le biome du
    /// bloc de spawn). Pour les tags vanilla, voir `crate::biomes_vanilla`.
    /// Utilisé par le spawner pour le filtrage par biome.
    pub fn biome_identifier_at(&self, world_x: i32, world_y: i32, world_z: i32) -> &'static str {
        match self.generator.as_str() {
            // Worldgen moderne : biome climatique (mêmes API publiques que la
            // génération du chunk → biome identique à celui que voit le joueur).
            "noise" => noise_biome_identifier(self.seed, world_x, world_y, world_z),
            // Flat : tout en plaines.
            "flat" => "minecraft:plains",
            // Nether : biome de la colonne, comme les chunks générés. End : un seul biome.
            "nether" => super::biome::biome_identifier(super::nether_generator::biome_at(
                self.seed, world_x, world_z,
            ))
            .unwrap_or("minecraft:hell"),
            "end" => "minecraft:the_end",
            // Générateur Simplex hérité.
            _ => {
                let id = terrain_generator::get_biome_at(world_x, world_z, self.seed);
                super::biome::biome_identifier(id).unwrap_or("minecraft:plains")
            }
        }
    }

    /// Graine du monde.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Nom du générateur de la dimension (`noise`, `flat`, `nether`…).
    pub fn generator(&self) -> &str {
        &self.generator
    }

    /// La dimension utilise le générateur plat.
    pub fn is_flat(&self) -> bool {
        self.generator == "flat"
    }

    /// Set a block's runtime ID at world coordinates.
    /// Marks the chunk as dirty and invalidates the network payload cache.
    pub fn set_block(&mut self, world_x: i32, world_y: i32, world_z: i32, runtime_id: u32) {
        let cx = world_x.div_euclid(16);
        let cz = world_z.div_euclid(16);
        let local_x = world_x.rem_euclid(16) as usize;
        let (min_y, height) = self.y_bounds();
        let local_y_offset = world_y - min_y;
        let local_z = world_z.rem_euclid(16) as usize;

        if !(0..height).contains(&local_y_offset) {
            return;
        }

        let sub_idx = local_y_offset as usize / 16;
        let local_y = local_y_offset as usize % 16;

        self.ensure_chunk_loaded(cx, cz);
        let chunk = self.chunks.get_mut(&(cx, cz)).unwrap();

        // Extend sub_chunks if needed
        while chunk.sub_chunks.len() <= sub_idx {
            chunk.sub_chunks.push(SubChunk::new_air(BLOCKS.air));
        }
        if sub_idx as u32 >= chunk.sub_chunk_count {
            chunk.sub_chunk_count = sub_idx as u32 + 1;
        }

        let sub = &mut chunk.sub_chunks[sub_idx];
        let old = sub.get_block(local_x, local_y, local_z);
        sub.set_block(local_x, local_y, local_z, runtime_id);
        self.changes.push([world_x, world_y, world_z]);
        if old != runtime_id {
            self.block_updates
                .state_changes
                .push(([world_x, world_y, world_z], old));
        }
        // Un bloc qui ne peut pas contenir d'eau perd celle de la seconde couche (BDS). L'air, que BDS
        // déclare capable d'en contenir, la perd aussi : un bloc retiré qui doit laisser son eau passe
        // par `break_block`.
        if runtime_id == BLOCKS.air || !crate::block_liquid::can_contain_liquid(runtime_id) {
            sub.set_liquid(local_x, local_y, local_z, BLOCKS.air);
        }
        chunk.payload_dirty = true;
        chunk.cached_zlib_batch = None;
        self.dirty.insert((cx, cz));
        self.block_updates
            .forget_tickable([world_x, world_y, world_z], sub_idx);
        if old != runtime_id && super::light::changes_light(old, runtime_id) {
            self.update_all_light(world_x, world_y, world_z);
        }
    }

    /// Le bloc d'une position a changé : prépare la mise à jour de la lumière (PMMP `World::updateAllLight`).
    fn update_all_light(&mut self, x: i32, y: i32, z: i32) {
        let mut store = CacheLightStore {
            chunks: &mut self.chunks,
            bounds: Bounds::for_dimension(self.dimension),
        };
        if super::light::has_sky_light(self.dimension) {
            self.sky_light_update.recalculate_node(&mut store, x, y, z);
        }
        self.block_light_update
            .recalculate_node(&mut store, x, y, z);
    }

    /// Propage les mises à jour de lumière en attente (PMMP `World::executeQueuedLightUpdates`, une fois par tick
    /// de jeu).
    pub fn execute_light_updates(&mut self) {
        if self.sky_light_update.is_empty() && self.block_light_update.is_empty() {
            return;
        }
        let mut store = CacheLightStore {
            chunks: &mut self.chunks,
            bounds: Bounds::for_dimension(self.dimension),
        };
        self.block_light_update.execute(&mut store);
        self.sky_light_update.execute(&mut store);
    }

    /// Lumière des blocs à une position (PMMP `World::getBlockLightAt`) ; 0 si son chunk n'est pas en mémoire.
    pub fn block_light_at(&self, x: i32, y: i32, z: i32) -> u8 {
        self.light_at(LightKind::Block, x, y, z)
    }

    /// Lumière du ciel sans la baisse due à l'heure (PMMP `World::getPotentialBlockSkyLightAt`) : 15 au-dessus du
    /// monde, 0 hors de l'Overworld ou si le chunk n'est pas en mémoire.
    pub fn potential_sky_light_at(&self, x: i32, y: i32, z: i32) -> u8 {
        if !super::light::has_sky_light(self.dimension) {
            return 0;
        }
        if y >= Bounds::for_dimension(self.dimension).max_y {
            return 15;
        }
        self.light_at(LightKind::Sky, x, y, z)
    }

    /// Lumière la plus forte à une position, ciel réduit selon l'heure (PMMP `World::getFullLightAt`).
    pub fn full_light_at(&self, x: i32, y: i32, z: i32, sky_reduction: u8) -> u8 {
        let sky = self
            .potential_sky_light_at(x, y, z)
            .saturating_sub(sky_reduction);
        if sky < 15 {
            sky.max(self.block_light_at(x, y, z))
        } else {
            sky
        }
    }

    /// Le point est au-dessus de la hauteur qui bloque la lumière directe dans sa colonne.
    pub(crate) fn can_see_sky(&self, [x, y, z]: [i32; 3]) -> bool {
        let bounds = Bounds::for_dimension(self.dimension);
        y >= bounds.min_y
            && (y >= bounds.max_y
                || self.chunks.get(&(x >> 4, z >> 4)).is_some_and(|chunk| {
                    y >= chunk.light.height((x & 15) as usize, (z & 15) as usize)
                }))
    }

    fn light_at(&self, kind: LightKind, x: i32, y: i32, z: i32) -> u8 {
        let bounds = Bounds::for_dimension(self.dimension);
        let Some(sub) = bounds.sub(y) else {
            return 0;
        };
        let Some(column) = self.chunks.get(&(x >> 4, z >> 4)) else {
            return 0;
        };
        let arrays = match kind {
            LightKind::Block => &column.light.block,
            LightKind::Sky => &column.light.sky,
        };
        arrays.get(sub).map_or(0, |a| {
            a.get((x & 15) as usize, bounds.local_y(y), (z & 15) as usize)
        })
    }

    /// `set_block` sans mise à jour des voisins (PMMP `World::setBlock($pos, $block, update: false)`).
    pub fn set_block_without_update(&mut self, world_x: i32, world_y: i32, world_z: i32, id: u32) {
        self.set_block(world_x, world_y, world_z, id);
        if self.changes.last() == Some(&[world_x, world_y, world_z]) {
            self.changes.pop();
        }
    }

    /// Retire le bloc d'une position : il reste la source d'eau qu'il contenait (waterlogging, comme BDS),
    /// sinon de l'air. Renvoie le bloc restant ; la seconde couche est vidée.
    pub fn break_block(&mut self, world_x: i32, world_y: i32, world_z: i32) -> u32 {
        let left = self.get_liquid(world_x, world_y, world_z);
        self.set_block(world_x, world_y, world_z, left);
        self.set_liquid(world_x, world_y, world_z, BLOCKS.air);
        left
    }

    /// Liquide de la seconde couche (eau d'un bloc waterlogged) aux coordonnées monde ; air sinon.
    pub fn get_liquid(&mut self, world_x: i32, world_y: i32, world_z: i32) -> u32 {
        let Some((cx, cz, sub_idx, lx, ly, lz)) = self.locate(world_x, world_y, world_z) else {
            return BLOCKS.air;
        };
        self.ensure_chunk_loaded(cx, cz);
        let chunk = self.chunks.get(&(cx, cz)).unwrap();
        chunk
            .sub_chunks
            .get(sub_idx)
            .map_or(BLOCKS.air, |sub| sub.get_liquid(lx, ly, lz))
    }

    /// Fixe le liquide de la seconde couche aux coordonnées monde (air pour l'enlever).
    pub fn set_liquid(&mut self, world_x: i32, world_y: i32, world_z: i32, runtime_id: u32) {
        let Some((cx, cz, sub_idx, lx, ly, lz)) = self.locate(world_x, world_y, world_z) else {
            return;
        };
        self.ensure_chunk_loaded(cx, cz);
        let chunk = self.chunks.get_mut(&(cx, cz)).unwrap();
        while chunk.sub_chunks.len() <= sub_idx {
            chunk.sub_chunks.push(SubChunk::new_air(BLOCKS.air));
        }
        if sub_idx as u32 >= chunk.sub_chunk_count {
            chunk.sub_chunk_count = sub_idx as u32 + 1;
        }
        chunk.sub_chunks[sub_idx].set_liquid(lx, ly, lz, runtime_id);
        self.block_updates
            .forget_tickable([world_x, world_y, world_z], sub_idx);
        self.changes.push([world_x, world_y, world_z]);
        chunk.payload_dirty = true;
        chunk.cached_zlib_batch = None;
        self.dirty.insert((cx, cz));
    }

    /// Positions modifiées depuis le dernier appel à [`Self::take_changes`], sans les vider.
    pub fn pending_changes(&self) -> &[[i32; 3]] {
        &self.changes
    }

    /// Positions modifiées depuis le dernier appel (vidées).
    pub fn take_changes(&mut self) -> Vec<[i32; 3]> {
        std::mem::take(&mut self.changes)
    }

    /// Demande la mise à jour des voisins de `pos` sans changer de bloc (PMMP
    /// `World::notifyNeighbourBlockUpdate`).
    pub fn notify_neighbours(&mut self, pos: [i32; 3]) {
        self.changes.push(pos);
    }

    /// Column `(cx, cz)` if it is in memory, without loading or generating it.
    pub fn loaded_chunk(&self, cx: i32, cz: i32) -> Option<&ChunkColumn> {
        self.chunks.get(&(cx, cz))
    }

    /// Vrai si le chunk contenant la colonne est en mémoire (sans le charger ni le générer).
    pub fn is_loaded(&self, world_x: i32, world_z: i32) -> bool {
        self.chunks
            .contains_key(&(world_x.div_euclid(16), world_z.div_euclid(16)))
    }

    /// Vrai si lire la colonne ne charge rien sur le thread appelant : son chunk est en mémoire, ou le cache n'a pas
    /// de workers et charge sur place par conception (outils, tests ; voir [`Self::request_chunk`]).
    pub fn readable(&self, world_x: i32, world_z: i32) -> bool {
        self.workers.is_none() || self.is_loaded(world_x, world_z)
    }

    /// Vrai si `world_y` est dans les bornes de hauteur de la dimension.
    pub fn in_height(&self, world_y: i32) -> bool {
        let (min_y, height) = self.y_bounds();
        (min_y..min_y + height).contains(&world_y)
    }

    /// Chunk, sous-chunk et coordonnées locales d'une position monde ; `None` hors des bornes Y.
    fn locate(
        &self,
        world_x: i32,
        world_y: i32,
        world_z: i32,
    ) -> Option<(i32, i32, usize, usize, usize, usize)> {
        let (min_y, height) = self.y_bounds();
        let offset = world_y - min_y;
        if !(0..height).contains(&offset) {
            return None;
        }
        Some((
            world_x.div_euclid(16),
            world_z.div_euclid(16),
            offset as usize / 16,
            world_x.rem_euclid(16) as usize,
            offset as usize % 16,
            world_z.rem_euclid(16) as usize,
        ))
    }

    /// Bloc à une position si son chunk est en mémoire, sans jamais le charger ni le générer.
    pub fn peek_block(&self, world_x: i32, world_y: i32, world_z: i32) -> Option<u32> {
        let (cx, cz, sub_idx, lx, ly, lz) = self.locate(world_x, world_y, world_z)?;
        let chunk = self.chunks.get(&(cx, cz))?;
        Some(
            chunk
                .sub_chunks
                .get(sub_idx)
                .map_or(BLOCKS.air, |sub| sub.get_block(lx, ly, lz)),
        )
    }

    /// Liquide de la seconde couche si le chunk est en mémoire, sans le charger.
    pub fn peek_liquid(&self, world_x: i32, world_y: i32, world_z: i32) -> Option<u32> {
        let (cx, cz, sub_idx, lx, ly, lz) = self.locate(world_x, world_y, world_z)?;
        let chunk = self.chunks.get(&(cx, cz))?;
        Some(
            chunk
                .sub_chunks
                .get(sub_idx)
                .map_or(BLOCKS.air, |sub| sub.get_liquid(lx, ly, lz)),
        )
    }

    /// Plus haut Y couvert par les sous-chunks en mémoire de la colonne (rien au-dessus que de l'air).
    pub fn highest_loaded_y(&self, world_x: i32, world_z: i32) -> i32 {
        let (min_y, _) = self.y_bounds();
        let count = self
            .chunks
            .get(&(world_x.div_euclid(16), world_z.div_euclid(16)))
            .map_or(0, |c| c.sub_chunks.len()) as i32;
        min_y + count * 16 - 1
    }

    pub(crate) fn chunk_sections(&self, chunk: (i32, i32)) -> Option<&[SubChunk]> {
        self.chunks
            .get(&chunk)
            .map(|chunk| chunk.sub_chunks.as_slice())
    }

    /// Indice du sous-chunk qui contient la hauteur `world_y`.
    pub fn sub_chunk_index(&self, world_y: i32) -> usize {
        let (min_y, _) = self.y_bounds();
        ((world_y - min_y).max(0) / 16) as usize
    }

    /// Récupère et **consomme** le butin du block entity (coffre) à `(wx,wy,wz)` :
    /// renvoie ses items et les vide (vanilla : loot consommé à la 1re ouverture).
    /// Le chunk est marqué dirty pour persister le coffre vidé. `None` si aucun butin.
    pub fn take_block_entity_loot(
        &mut self,
        wx: i32,
        wy: i32,
        wz: i32,
    ) -> Option<Vec<mc_rs_proto::packets::player::ItemStack>> {
        use mc_rs_proto::packets::player::ItemStack;
        let cx = wx.div_euclid(16);
        let cz = wz.div_euclid(16);
        self.ensure_chunk_loaded(cx, cz);
        let chunk = self.chunks.get_mut(&(cx, cz))?;
        let be = chunk
            .block_entities
            .iter_mut()
            .find(|b| b.position == [wx, wy, wz])?;
        if be.items.iter().all(|i| i.is_air()) {
            return None;
        }
        let n = be.items.len();
        let items = std::mem::replace(&mut be.items, vec![ItemStack::AIR; n]);
        self.dirty.insert((cx, cz));
        Some(items)
    }

    /// Block entity d'une position, s'il y en a un (chunk chargé).
    pub fn block_entity(&self, pos: [i32; 3]) -> Option<&crate::block_entities::BlockEntity> {
        self.chunks
            .get(&(pos[0].div_euclid(16), pos[2].div_euclid(16)))?
            .block_entities
            .iter()
            .find(|b| b.position == pos)
    }

    /// Block entity modifiable d'une position (chunk chargé) ; le chunk est marqué à sauvegarder.
    pub fn block_entity_mut(
        &mut self,
        pos: [i32; 3],
    ) -> Option<&mut crate::block_entities::BlockEntity> {
        let key = (pos[0].div_euclid(16), pos[2].div_euclid(16));
        let chunk = self.chunks.get_mut(&key)?;
        let be = chunk
            .block_entities
            .iter_mut()
            .find(|b| b.position == pos)?;
        self.dirty.insert(key);
        Some(be)
    }

    /// Positions des block entities d'un type dans les chunks chargés de la liste.
    pub fn block_entity_positions(
        &self,
        chunks: &[(i32, i32)],
        kinds: &[crate::block_entities::BlockEntityKind],
    ) -> Vec<[i32; 3]> {
        let mut out = Vec::new();
        for key in chunks {
            if let Some(chunk) = self.chunks.get(key) {
                out.extend(
                    chunk
                        .block_entities
                        .iter()
                        .filter(|b| kinds.contains(&b.kind))
                        .map(|b| b.position),
                );
            }
        }
        out
    }

    /// Pose ou remplace le block entity de sa position ; le chunk sera sauvegardé et renvoyé aux joueurs.
    pub fn set_block_entity(&mut self, be: crate::block_entities::BlockEntity) {
        let key = (be.position[0].div_euclid(16), be.position[2].div_euclid(16));
        let Some(chunk) = self.chunks.get_mut(&key) else {
            return;
        };
        chunk.block_entities.retain(|b| b.position != be.position);
        chunk.block_entities.push(be);
        chunk.payload_dirty = true;
        self.dirty.insert(key);
    }

    /// Retire le block entity d'une position.
    pub fn remove_block_entity(&mut self, pos: [i32; 3]) {
        let key = (pos[0].div_euclid(16), pos[2].div_euclid(16));
        if let Some(chunk) = self.chunks.get_mut(&key) {
            let before = chunk.block_entities.len();
            chunk.block_entities.retain(|b| b.position != pos);
            if chunk.block_entities.len() != before {
                chunk.payload_dirty = true;
                self.dirty.insert(key);
            }
        }
    }

    /// Positions des spawners de mobs (block entities `MobSpawner`) dans les chunks
    /// **chargés**, avec leur entité (`minecraft:blaze`…). Pour le tick des spawners.
    pub fn mob_spawner_positions(&self) -> Vec<([i32; 3], String)> {
        let mut out = Vec::new();
        for chunk in self.chunks.values() {
            for be in &chunk.block_entities {
                if be.kind == crate::block_entities::BlockEntityKind::MobSpawner {
                    if let Some(entity) = &be.spawn_entity {
                        out.push((be.position, entity.clone()));
                    }
                }
            }
        }
        out
    }

    /// Save one chunk immediately for durability-sensitive updates such as block edits.
    pub fn save_chunk_now(&mut self, cx: i32, cz: i32) -> bool {
        let dim = self.dimension;
        let Some(storage_arc) = self.storage.as_ref() else {
            return false;
        };
        let Some(chunk) = self.chunks.get(&(cx, cz)) else {
            return false;
        };

        {
            let mut storage = storage_arc.lock().unwrap();
            ChunkRecord::of(cx, cz, chunk).write(&mut storage, dim);
            storage.flush();
        }
        self.dirty.remove(&(cx, cz));
        true
    }

    /// Mark a chunk as modified (needs saving).
    pub fn mark_dirty(&mut self, cx: i32, cz: i32) {
        self.dirty.insert((cx, cz));
    }

    /// Save all dirty chunks to LevelDB.
    /// Sauvegarde les chunks modifiés et attend qu'ils soient écrits (arrêt du serveur, `/save-all`). Avec un
    /// thread d'écriture, la sauvegarde passe derrière celles qu'il a déjà en file.
    pub fn save_dirty(&mut self) {
        let Some(save) = self.take_dirty_save() else {
            return;
        };
        match &self.saver {
            Some(saver) => {
                let (done, written) = mpsc::channel();
                let submitted = saver.submit(Box::new(move || {
                    save.write();
                    let _ = done.send(());
                }));
                if submitted {
                    let _ = written.recv();
                } else {
                    error!("Thread d'écriture des chunks arrêté : sauvegarde perdue");
                }
            }
            None => save.write(),
        }
    }

    /// Sauvegarde les chunks modifiés sans attendre leur écriture, confiée au thread d'écriture (écrits sur
    /// place sans lui). Un chunk en attente d'écriture n'est pas déchargé ([`Self::unload_unused`]) : il n'est
    /// donc jamais relu depuis la LevelDB avant d'y être.
    pub fn save_dirty_in_background(&mut self) {
        let Some(save) = self.take_dirty_save() else {
            return;
        };
        match &self.saver {
            Some(saver) => {
                if !saver.submit(Box::new(move || save.write())) {
                    error!("Thread d'écriture des chunks arrêté : sauvegarde perdue");
                }
            }
            None => save.write(),
        }
    }

    /// Sérialise les chunks modifiés et vide la liste ; `None` sans LevelDB. Une sauvegarde sans chunk
    /// modifié vide quand même le journal de la LevelDB, où les workers écrivent les chunks générés.
    fn take_dirty_save(&mut self) -> Option<DirtySave> {
        let Some(storage) = self.storage.clone() else {
            self.dirty.clear();
            return None;
        };
        let started = Instant::now();
        self.save_generation += 1;
        let generation = self.save_generation;
        let records: Vec<ChunkRecord> = self
            .dirty
            .drain()
            .filter_map(|(cx, cz)| {
                self.in_flight.insert((cx, cz), generation);
                self.chunks
                    .get(&(cx, cz))
                    .map(|chunk| ChunkRecord::of(cx, cz, chunk))
            })
            .collect();
        Some(DirtySave {
            storage,
            dimension: self.dimension,
            records,
            serialized_in: started.elapsed(),
            generation,
            written: Arc::clone(&self.saved_generation),
        })
    }

    /// Décharge les chunks que plus rien n'utilise depuis [`UNLOAD_DELAY`] (PMMP `World::unloadChunks`), au
    /// plus [`MAX_UNLOADS_PER_PASS`]. `in_use` : chunks autour des joueurs de la dimension et des entités, et
    /// chunks du point d'apparition. Un chunk modifié attend que sa sauvegarde soit écrite ; sans LevelDB, rien
    /// n'est déchargé (les modifications seraient perdues). Les mises à jour de lumière en attente lisent les
    /// chunks voisins : la passe attend qu'elles soient faites. Renvoie le nombre de chunks déchargés.
    pub fn unload_unused(
        &mut self,
        in_use: &HashSet<(i32, i32)>,
        now: Instant,
    ) -> HashSet<(i32, i32)> {
        let mut unloaded = HashSet::new();
        if self.storage.is_none() {
            self.unload_queue.clear();
            return unloaded;
        }
        let chunks = &self.chunks;
        self.unload_queue
            .retain(|chunk, _| !in_use.contains(chunk) && chunks.contains_key(chunk));
        for chunk in self.chunks.keys() {
            if !in_use.contains(chunk) {
                self.unload_queue.entry(*chunk).or_insert(now);
            }
        }
        if !self.sky_light_update.is_empty() || !self.block_light_update.is_empty() {
            return unloaded;
        }
        let saved = self.saved_generation.load(AtomicOrdering::Acquire);
        self.in_flight.retain(|_, generation| *generation > saved);
        let mut due: Vec<((i32, i32), Instant)> = self
            .unload_queue
            .iter()
            .filter(|(_, since)| now.saturating_duration_since(**since) >= UNLOAD_DELAY)
            .map(|(chunk, since)| (*chunk, *since))
            .collect();
        due.sort_unstable_by_key(|(_, since)| *since);
        for (chunk, _) in due {
            if unloaded.len() >= MAX_UNLOADS_PER_PASS {
                break;
            }
            if self.dirty.contains(&chunk) || self.in_flight.contains_key(&chunk) {
                continue;
            }
            self.chunks.remove(&chunk);
            self.unload_queue.remove(&chunk);
            self.generation_ticks.remove(&chunk);
            self.block_updates.forget_chunk(chunk);
            unloaded.insert(chunk);
        }
        if !unloaded.is_empty() {
            UNLOADED.fetch_add(unloaded.len() as u64, AtomicOrdering::Relaxed);
            debug!(
                "{} chunks déchargés de la dimension {}, {} en mémoire",
                unloaded.len(),
                self.dimension,
                self.chunks.len()
            );
        }
        unloaded
    }

    /// Réserve une écriture sur les chunks déchargés `chunks` (entités écrites à leur déchargement) : ils ne
    /// sont pas relus avant qu'elle soit faite. Renvoie ce que la tâche d'écriture appelle après l'écriture ;
    /// elle passe par [`Self::run_on_saver`], après les sauvegardes déjà en file, dans l'ordre des numéros.
    pub fn hold_until_written(&mut self, chunks: &[(i32, i32)]) -> impl FnOnce() + Send + 'static {
        self.save_generation += 1;
        let generation = self.save_generation;
        for chunk in chunks {
            self.in_flight.insert(*chunk, generation);
        }
        let written = Arc::clone(&self.saved_generation);
        move || {
            written.fetch_max(generation, AtomicOrdering::Release);
        }
    }

    /// Chunk absent dont une écriture est encore en file ([`Self::hold_until_written`]).
    fn held_for_writing(&self, cx: i32, cz: i32) -> bool {
        self.in_flight.get(&(cx, cz)).is_some_and(|generation| {
            *generation > self.saved_generation.load(AtomicOrdering::Acquire)
        })
    }

    /// Get the number of cached chunks.
    pub fn cached_count(&self) -> usize {
        self.chunks.len()
    }

    /// Get the number of dirty chunks.
    pub fn dirty_count(&self) -> usize {
        self.dirty.len()
    }
}
mod column_state;
#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    const WORKER_TIMEOUT: Duration = Duration::from_secs(30);

    #[test]
    fn signs_and_shelves_are_refreshed_after_a_load() {
        use crate::block_entities::{BlockEntity, BlockEntityKind};
        let tiles = [
            BlockEntity::new(BlockEntityKind::Sign, [0, 200, 2]),
            BlockEntity::new(BlockEntityKind::Chest, [2, 200, 4]),
            BlockEntity::new(BlockEntityKind::HangingSign, [5, 200, 4]),
            BlockEntity::new(BlockEntityKind::Banner, [6, 200, 4]),
            BlockEntity::new(BlockEntityKind::Shelf, [1, 200, -2]),
        ];
        assert_eq!(
            tiles_refreshed_on_load(&tiles),
            vec![[0, 200, 2], [5, 200, 4], [1, 200, -2]]
        );
    }

    /// Débit du générateur `noise` sur les 797 chunks d'une arrivée à la distance de vue 16, dans l'ordre où le
    /// joueur les demande, sur `GEN_THREADS` threads (14 par défaut, les workers d'une machine à 16 threads).
    /// L'empreinte des chunks produits doit rester la même d'un changement de performance à l'autre et quel que
    /// soit le nombre de threads. En release :
    /// `cargo test --release -p mc-rs-server noise_generation_throughput -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn noise_generation_throughput() {
        use std::hash::{Hash, Hasher};
        use std::sync::atomic::AtomicUsize;

        let threads: usize = std::env::var("GEN_THREADS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(14);
        let mut chunks = Vec::new();
        for dx in -16i32..=16 {
            for dz in -16i32..=16 {
                if dx * dx + dz * dz <= 256 {
                    chunks.push((dx * dx + dz * dz, dx, dz));
                }
            }
        }
        chunks.sort();
        let next = AtomicUsize::new(0);
        let fingerprint = AtomicU64::new(0);
        let started = Instant::now();
        std::thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| {
                    while let Some(&(_, x, z)) =
                        chunks.get(next.fetch_add(1, AtomicOrdering::Relaxed))
                    {
                        let column = generate("noise", 6729646923917737240, x, z);
                        let mut hasher = std::collections::hash_map::DefaultHasher::new();
                        (x, z, &column.network_payload, column.block_entities.len())
                            .hash(&mut hasher);
                        fingerprint.fetch_xor(hasher.finish(), AtomicOrdering::Relaxed);
                    }
                });
            }
        });
        let seconds = started.elapsed().as_secs_f64();
        eprintln!(
            "{} chunks sur {threads} threads en {seconds:.2} s, {:.0} chunks/s, empreinte {:016x}",
            chunks.len(),
            chunks.len() as f64 / seconds,
            fingerprint.load(AtomicOrdering::Relaxed)
        );
    }

    fn keep_request_fresh(cache: &mut ChunkCache, pos: (i32, i32)) {
        // Le test fixe quelles demandes expirent, même si le worker tarde à les prendre.
        cache.pending.get_mut(&pos).unwrap().requested = Instant::now() + WORKER_TIMEOUT;
    }

    fn wait_for_chunk_jobs(worker: &ChunkWorkers) {
        // Avec un seul worker, cette tâche passe après toutes celles déjà soumises.
        let (done, finished) = mpsc::channel();
        assert!(worker.submit_with_priority(
            Priority::MAX,
            Box::new(move || {
                let _ = done.send(());
            }),
        ));
        finished
            .recv_timeout(WORKER_TIMEOUT)
            .expect("le worker n'a pas terminé les demandes de chunks");
    }

    /// Waterlogging (BDS) : un bloc gorgé d'eau cassé laisse sa source ; un bloc qui ne peut pas contenir
    /// d'eau perd celle de la seconde couche.
    #[test]
    fn waterlogged_block_leaves_water_when_broken() {
        let mut cache = ChunkCache::new(&temp_world_dir("waterlog"), 1, "flat");
        let stairs = BLOCKS.get("minecraft:oak_stairs");
        cache.set_block(1, 70, 1, stairs);
        cache.set_liquid(1, 70, 1, BLOCKS.water);
        assert_eq!(cache.get_liquid(1, 70, 1), BLOCKS.water);
        assert_eq!(cache.break_block(1, 70, 1), BLOCKS.water);
        assert_eq!(cache.get_block(1, 70, 1), BLOCKS.water);
        assert_eq!(cache.get_liquid(1, 70, 1), BLOCKS.air);

        cache.set_block(2, 70, 2, stairs);
        cache.set_liquid(2, 70, 2, BLOCKS.water);
        cache.set_block(2, 70, 2, BLOCKS.stone);
        assert_eq!(cache.get_liquid(2, 70, 2), BLOCKS.air);
        assert_eq!(cache.break_block(2, 70, 2), BLOCKS.air);
    }

    /// Un chunk demandé aux workers n'est pas prêt tout de suite, n'est confié qu'une fois, puis arrive
    /// identique à celui généré sur place (et compressé d'avance).
    #[test]
    fn requested_chunk_is_built_by_workers() {
        let cache = Arc::new(Mutex::new(ChunkCache::with_shared_storage(
            None, 7, "normal", 0,
        )));
        let worker = ChunkWorkers::start(1);
        ChunkCache::attach_workers(&cache, worker.clone());
        {
            let mut guard = cache.lock().unwrap();
            assert!(!guard.request_chunk(3, -2, 4));
            assert!(!guard.request_chunk(3, -2, 4));
            assert_eq!(guard.pending.len(), 1);
            keep_request_fresh(&mut guard, (3, -2));
        }
        wait_for_chunk_jobs(&worker);
        let async_payload = {
            let mut guard = cache.lock().unwrap();
            assert!(guard.pending.is_empty());
            let chunk = guard.chunks.get_mut(&(3, -2)).expect("chunk jamais inséré");
            assert!(chunk.cached_zlib_batch.is_some());
            chunk.get_network_payload().to_vec()
        };

        let mut direct = ChunkCache::with_shared_storage(None, 7, "normal", 0);
        assert!(
            direct.request_chunk(3, -2, 0),
            "sans workers, chargé sur place"
        );
        assert_eq!(
            direct.get_chunk_mut(3, -2).get_network_payload(),
            &async_payload[..]
        );
    }

    /// Une demande que personne n'a renouvelée n'est pas faite : le worker la retire sans générer le chunk.
    /// Une demande renouvelée avec une meilleure priorité est confiée une seconde fois, et la tâche en double
    /// ne refait pas le chunk.
    #[test]
    fn abandoned_request_is_dropped_and_closer_request_is_resubmitted() {
        let workers = ChunkWorkers::start(1);
        let (release, gate) = mpsc::channel::<()>();
        assert!(workers.submit(Box::new(move || {
            let _ = gate.recv();
        })));
        let cache = Arc::new(Mutex::new(ChunkCache::with_shared_storage(
            None, 7, "flat", 0,
        )));
        ChunkCache::attach_workers(&cache, workers.clone());
        {
            let mut guard = cache.lock().unwrap();
            assert!(!guard.request_chunk(10, 10, 50));
            assert!(!guard.request_chunk(1, 1, 9));
            assert!(!guard.request_chunk(1, 1, 2));
            assert_eq!(guard.pending[&(1, 1)].priority, 2);
            guard.pending.get_mut(&(10, 10)).unwrap().requested =
                Instant::now() - ABANDON_REQUEST_AFTER * 2;
            keep_request_fresh(&mut guard, (1, 1));
        }
        release.send(()).unwrap();
        wait_for_chunk_jobs(&workers);
        let guard = cache.lock().unwrap();
        assert!(guard.pending.is_empty());
        assert!(guard.chunks.contains_key(&(1, 1)));
        assert!(!guard.chunks.contains_key(&(10, 10)));
    }

    /// Déchargement (PMMP `World::unloadChunks`) : un chunk inutilisé part après 30 s, pas avant ; un chunk
    /// utilisé reste ; un chunk modifié attend que sa sauvegarde soit écrite ; il se relit ensuite avec ses
    /// modifications.
    #[test]
    fn unused_chunks_are_unloaded_after_delay_once_saved() {
        let mut cache = ChunkCache::new(&temp_world_dir("unload"), 1, "flat");
        let stone = BLOCKS.get("minecraft:stone");
        cache.get_block(0, 0, 0);
        cache.get_block(40, 0, 0);
        cache.get_block(80, 70, 0);
        // Sans workers, un chunk généré est à sauvegarder : il l'est ici, avant la modification.
        cache.save_dirty();
        cache.set_block(80, 70, 0, stone);
        let in_use: HashSet<(i32, i32)> = [(0, 0)].into();
        let start = Instant::now();
        // Lumière en attente : la passe n'en décharge aucun (elle lit les chunks voisins).
        let later = start + UNLOAD_DELAY + Duration::from_secs(1);
        cache.unload_unused(&in_use, start);
        assert_eq!(cache.unload_unused(&in_use, later).len(), 0);
        cache.execute_light_updates();
        // (2, 0) part ; (5, 0) est modifié et pas encore sauvegardé.
        assert_eq!(cache.unload_unused(&in_use, later).len(), 1);
        assert!(cache.chunks.contains_key(&(0, 0)));
        assert!(!cache.chunks.contains_key(&(2, 0)));
        assert!(cache.chunks.contains_key(&(5, 0)));
        // Sauvegarde préparée mais pas écrite : le chunk reste.
        let save = cache.take_dirty_save().unwrap();
        assert_eq!(cache.unload_unused(&in_use, later).len(), 0);
        save.write();
        assert_eq!(cache.unload_unused(&in_use, later).len(), 1);
        assert!(!cache.chunks.contains_key(&(5, 0)));
        assert_eq!(
            cache.get_block(80, 70, 0),
            stone,
            "relu avec sa modification"
        );
    }

    /// Sans LevelDB, rien n'est déchargé : les modifications seraient perdues.
    #[test]
    fn chunks_without_storage_are_never_unloaded() {
        let mut cache = ChunkCache::with_shared_storage(None, 1, "flat", 0);
        cache.get_block(0, 0, 0);
        let later = Instant::now() + UNLOAD_DELAY * 2;
        cache.unload_unused(&HashSet::new(), Instant::now());
        assert!(cache.unload_unused(&HashSet::new(), later).is_empty());
        assert_eq!(cache.cached_count(), 1);
    }

    /// Mesure (ignorée) : temps de génération de 64 chunks « noise » sur place, puis par les workers, et
    /// temps passé dans `request_chunk` par l'appelant (la boucle principale en jeu). `MCRS_THREADS` fixe le
    /// nombre de workers (défaut : `ChunkWorkers::default_threads`).
    /// `cargo test --release -p mc-rs-server -- --ignored measure_chunk_workers --nocapture`
    #[test]
    #[ignore]
    fn measure_chunk_workers() {
        use std::time::Instant;
        let seed = 4817747595384169343;
        let coords: Vec<(i32, i32)> = (0..64).map(|i| (i % 8 + 40, i / 8 + 40)).collect();
        // Router et données chargés une fois, hors mesure.
        ChunkCache::with_shared_storage(None, seed, "noise", 0).request_chunk(0, 0, 0);

        let mut inline = ChunkCache::with_shared_storage(None, seed, "noise", 0);
        let start = Instant::now();
        for &(cx, cz) in &coords {
            inline.request_chunk(cx, cz, 0);
        }
        let inline_time = start.elapsed();

        let cache = Arc::new(Mutex::new(ChunkCache::with_shared_storage(
            None, seed, "noise", 0,
        )));
        let threads: usize = std::env::var("MCRS_THREADS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(ChunkWorkers::default_threads);
        ChunkCache::attach_workers(&cache, ChunkWorkers::start(threads));
        let start = Instant::now();
        let mut caller = std::time::Duration::ZERO;
        loop {
            let t = Instant::now();
            let ready = {
                let mut guard = cache.lock().unwrap();
                coords
                    .iter()
                    .filter(|&&(cx, cz)| guard.request_chunk(cx, cz, 0))
                    .count()
            };
            caller += t.elapsed();
            if ready == coords.len() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let worker_time = start.elapsed();
        println!(
            "64 chunks : sur place {:?} ({:?} par chunk) ; {} workers {:?} ; appelant bloqué {:?}",
            inline_time,
            inline_time / 64,
            threads,
            worker_time,
            caller
        );
    }

    fn temp_world_dir(name: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("mc-rs-{name}-{unique}"))
    }

    /// Les sources de lave posées par la génération du Nether attendent leurs huit voisins, sont sauvegardées
    /// avec le chunk d'ici là, puis coulent : la chute de lave du chunk (2, -4), relevée dans un monde de
    /// BDS 1.26.66.1 où un joueur est resté (graine 4817747595384169343).
    #[test]
    fn nether_springs_wait_for_neighbours_then_flow() {
        let seed = 4_817_747_595_384_169_343;
        let world_dir = temp_world_dir("nether-springs");
        let ticks = {
            let storage = ChunkCache::open_shared_storage(&world_dir);
            let mut cache = ChunkCache::with_shared_storage(storage, seed, "nether", 1);
            cache.ensure_chunk_loaded(2, -4);
            let ticks = cache.get_chunk(2, -4).liquid_ticks.clone();
            assert!(!ticks.is_empty(), "le chunk (2, -4) a des sources de lave");
            crate::block::updater::tick(&mut cache, &[]);
            assert_eq!(
                cache.get_chunk(2, -4).liquid_ticks,
                ticks,
                "voisins absents"
            );
            assert!(cache.save_chunk_now(2, -4));
            ticks
        };
        let storage = ChunkCache::open_shared_storage(&world_dir);
        let mut cache = ChunkCache::with_shared_storage(storage, seed, "nether", 1);
        cache.ensure_chunk_loaded(2, -4);
        assert_eq!(
            cache.get_chunk(2, -4).liquid_ticks,
            ticks,
            "relues sur le disque"
        );
        for dx in -1..=1 {
            for dz in -1..=1 {
                cache.ensure_chunk_loaded(2 + dx, -4 + dz);
            }
        }
        let lava_before = count_lava(&mut cache, 2, -4);
        for _ in 0..100 {
            crate::block::updater::tick(&mut cache, &[]);
        }
        assert!(cache.get_chunk(2, -4).liquid_ticks.is_empty());
        assert!(
            count_lava(&mut cache, 2, -4) > lava_before,
            "la lave a coulé"
        );
        let _ = std::fs::remove_dir_all(&world_dir);
    }

    fn count_lava(cache: &mut ChunkCache, cx: i32, cz: i32) -> usize {
        let mut n = 0;
        for y in 0..128 {
            for x in 0..16 {
                for z in 0..16 {
                    let id = cache.get_block(cx * 16 + x, y, cz * 16 + z);
                    if crate::liquid_flow::Liquid::from_id(id).is_some() {
                        n += 1;
                    }
                }
            }
        }
        n
    }

    #[test]
    fn noise_biome_identifier_is_known_to_vanilla_data() {
        // Le biome lu pour le spawn (générateur "noise") doit être un
        // identifiant vanilla connu de `biomes_vanilla` — sinon le filtrage par
        // biome (`biome_allows`) lirait des tags vides et serait inopérant.
        let cache = ChunkCache::new(&temp_world_dir("biome-noise"), 12345, "noise");
        let mut found_tagged = false;
        for (x, z) in [(0, 0), (512, -512), (-2000, 3000), (10000, 10000)] {
            let id = cache.biome_identifier_at(x, 72, z);
            assert!(
                id.starts_with("minecraft:"),
                "identifiant de biome inattendu: {id}"
            );
            let data = crate::biomes_vanilla::for_biome(id)
                .unwrap_or_else(|| panic!("biome {id} inconnu de biomes_vanilla"));
            if !data.tags.is_empty() {
                found_tagged = true;
            }
        }
        assert!(found_tagged, "au moins un biome doit porter des tags");
    }

    #[test]
    fn test_chunk_persists_block_changes_and_biome_data() {
        let world_dir = temp_world_dir("chunk-cache");
        let original_payload = {
            let mut cache = ChunkCache::new(&world_dir, 42, "normal");
            cache.set_block(0, 80, 0, BLOCKS.pumpkin);
            let payload = {
                let chunk = cache.get_chunk_mut(0, 0);
                chunk.get_network_payload().to_vec()
            };
            assert!(cache.save_chunk_now(0, 0));
            payload
        };

        let mut reloaded = ChunkCache::new(&world_dir, 42, "normal");
        let block = reloaded.get_block(0, 80, 0);
        let reloaded_payload = {
            let chunk = reloaded.get_chunk_mut(0, 0);
            chunk.get_network_payload().to_vec()
        };

        assert_eq!(block, BLOCKS.pumpkin);
        assert_eq!(reloaded_payload, original_payload);

        fs::remove_dir_all(&world_dir).ok();
    }

    /// Régression : `get_block`/`set_block` doivent utiliser le `min_y` de la
    /// dimension. Un bug historique offsetait toujours de +64 (overworld), ce qui
    /// désalignait les lectures Nether/End de 4 sub-chunks (joueur TP dans le vide).
    #[test]
    fn block_access_is_dimension_y_aligned() {
        // Nether (min_y 0, hauteur 128) : pas d'offset overworld.
        let mut nether = ChunkCache::with_shared_storage(None, 1, "nether", 1);
        nether.set_block(3, 70, 3, BLOCKS.bedrock);
        assert_eq!(nether.get_block(3, 70, 3), BLOCKS.bedrock);
        // y=70 ≠ y=6 : si le bug +64 revenait, set@70 écrirait là où get@6 lit.
        assert_ne!(nether.get_block(3, 6, 3), BLOCKS.bedrock);
        // Hors bornes Nether (≥128) → air.
        assert_eq!(nether.get_block(3, 200, 3), BLOCKS.air);

        // End (min_y 0, hauteur 256) : l'île centrale générée est solide vers y56,
        // et le vide (y0) est de l'air — exactement ce que safe_arrival doit voir.
        let mut end = ChunkCache::with_shared_storage(None, 1, "end", 2);
        assert_eq!(end.get_block(0, 56, 0), BLOCKS.get("minecraft:end_stone"));
        assert_eq!(end.get_block(0, 5, 0), BLOCKS.air);

        // Overworld : comportement inchangé (offset -64).
        let mut ow = ChunkCache::with_shared_storage(None, 1, "flat", 0);
        ow.set_block(1, 200, 1, BLOCKS.pumpkin);
        assert_eq!(ow.get_block(1, 200, 1), BLOCKS.pumpkin);
    }

    /// Blocs et biomes de chunks du Nether ou de l'End, au format de `scripts/dev/dimension_blocks.py`
    /// (`{"cx,cz": {"palette", "ids" (ordre y, x, z), "biomes" (y = 8 + 16 k, ordre k, x, z)}}`), pour comparer
    /// la génération à BDS. Variables : `MCRS_DUMP_SEED`, `MCRS_DUMP_DIM` (1 ou 2), `MCRS_DUMP_CHUNKS`
    /// (`"cx,cz cx,cz…"`), `MCRS_DUMP_OUT`, `MCRS_DUMP_STATES=1` pour garder les états. Avec
    /// `MCRS_DUMP_TICKS=n`, les chunks et une bordure d'un chunk sont chargés dans un cache qui joue `n` ticks
    /// de jeu des blocs avant la lecture (liquides posés par la génération), comme un monde de BDS où un joueur
    /// est resté.
    #[test]
    #[ignore]
    fn dump_dimension_chunks() {
        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k}"));
        let seed: u64 = env("MCRS_DUMP_SEED").parse().unwrap();
        let dim: i32 = env("MCRS_DUMP_DIM").parse().unwrap();
        let states = std::env::var("MCRS_DUMP_STATES").is_ok();
        let generator = if dim == 1 { "nether" } else { "end" };
        let height = if dim == 1 { 128 } else { 256 };
        let describe = |b: u32| {
            let name = BLOCKS
                .name_for(b)
                .unwrap_or("?")
                .trim_start_matches("minecraft:")
                .to_string();
            if !states {
                return name;
            }
            let mut parts: Vec<String> = crate::world::block_state_lookup::states_nbt(b)
                .iter()
                .map(|(k, v)| match v {
                    mc_rs_nbt::NbtTag::Byte(v) => format!("{k}={v}"),
                    mc_rs_nbt::NbtTag::Int(v) => format!("{k}={v}"),
                    mc_rs_nbt::NbtTag::String(v) => format!("{k}={v}"),
                    _ => format!("{k}=?"),
                })
                .collect();
            parts.sort();
            if parts.is_empty() {
                name
            } else {
                format!("{name}[{}]", parts.join(","))
            }
        };
        let ticks: Option<u64> = std::env::var("MCRS_DUMP_TICKS")
            .ok()
            .map(|v| v.parse().unwrap());
        let chunks: Vec<(String, i32, i32)> = env("MCRS_DUMP_CHUNKS")
            .split_whitespace()
            .map(|key| {
                let (cx, cz) = key.split_once(',').unwrap();
                (key.to_string(), cx.parse().unwrap(), cz.parse().unwrap())
            })
            .collect();
        let mut cache = ChunkCache::with_shared_storage(None, seed, generator, dim);
        if let Some(ticks) = ticks {
            for &(_, cx, cz) in &chunks {
                for dx in -1..=1 {
                    for dz in -1..=1 {
                        cache.ensure_chunk_loaded(cx + dx, cz + dz);
                    }
                }
            }
            for _ in 0..ticks {
                crate::block::updater::tick(&mut cache, &[]);
            }
        }
        let mut result = serde_json::Map::new();
        for (key, cx, cz) in chunks {
            let generated;
            let column = if ticks.is_some() {
                cache.get_chunk(cx, cz)
            } else {
                generated = generate(generator, seed, cx, cz);
                &generated
            };
            for m in &column.structure_mobs {
                let [x, y, z] = m.position;
                println!(
                    "MOB {} {x} {y} {z} {}",
                    m.identifier,
                    m.event.clone().unwrap_or_default()
                );
            }
            let mut names: Vec<String> = Vec::new();
            let mut ids = Vec::with_capacity(height * 256);
            for y in 0..height {
                for x in 0..16usize {
                    for z in 0..16usize {
                        let b = column.sub_chunks[y >> 4].get_block(x, y & 15, z);
                        let name = describe(b);
                        let i = names.iter().position(|n| *n == name).unwrap_or_else(|| {
                            names.push(name);
                            names.len() - 1
                        });
                        ids.push(i);
                    }
                }
            }
            let biomes: Vec<u32> =
                super::chunk_serializer::decode_biome_storages(&column.biome_data)
                    .unwrap_or_default()
                    .iter()
                    .take(height / 16)
                    .flat_map(|section| {
                        (0..256).map(move |c| section[((c >> 4) << 8) | ((c & 15) << 4) | 8])
                    })
                    .collect();
            result.insert(
                key.to_string(),
                serde_json::json!({ "palette": names, "ids": ids, "biomes": biomes }),
            );
        }
        std::fs::write(
            env("MCRS_DUMP_OUT"),
            serde_json::Value::Object(result).to_string(),
        )
        .unwrap();
    }

    /// Surface de l'Overworld d'un rectangle de chunks, pour dessiner une carte vue du dessus
    /// (`scripts/dev/render_surface_map.py`, illustrations de la documentation) et la comparer à BDS. Variables :
    /// `MCRS_DUMP_SEED`, `MCRS_DUMP_RECT` (`"cx1,cz1,cx2,cz2"`, bornes comprises), `MCRS_DUMP_OUT`,
    /// `MCRS_DUMP_GENERATOR` (`noise` par défaut). Sortie : `{"x0", "z0", "width", "height", "palette",
    /// "top", "y", "water", "biome"}`, une valeur par colonne, ligne par ligne (z puis x) : bloc le plus haut
    /// qui n'est pas de l'air, sa hauteur, la profondeur d'eau au-dessus du fond, l'identifiant du biome.
    #[test]
    #[ignore]
    fn dump_surface_map() {
        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k}"));
        let seed: u64 = env("MCRS_DUMP_SEED").parse().unwrap();
        let generator = std::env::var("MCRS_DUMP_GENERATOR").unwrap_or_else(|_| "noise".into());
        let rect: Vec<i32> = env("MCRS_DUMP_RECT")
            .split(',')
            .map(|v| v.trim().parse().unwrap())
            .collect();
        let (cx1, cz1, cx2, cz2) = (rect[0], rect[1], rect[2], rect[3]);
        let width = ((cx2 - cx1 + 1) * 16) as usize;
        let height = ((cz2 - cz1 + 1) * 16) as usize;
        let mut palette: Vec<String> = Vec::new();
        let mut top = vec![0usize; width * height];
        let mut ys = vec![0i32; width * height];
        let mut water = vec![0i32; width * height];
        let mut biome = vec![0u32; width * height];
        let water_id = BLOCKS.water;
        for cz in cz1..=cz2 {
            for cx in cx1..=cx2 {
                let column = generate(&generator, seed, cx, cz);
                let sections = column.sub_chunks.len();
                // 24 sections : l'Overworld de -64 à 319 ; 16 : l'ancien format de 0 à 255.
                let min_y = if sections > 16 { -64 } else { 0 };
                let biomes = super::chunk_serializer::decode_biome_storages(&column.biome_data)
                    .unwrap_or_default();
                for x in 0..16usize {
                    for z in 0..16usize {
                        let mut y = sections * 16;
                        let mut found = BLOCKS.air;
                        let mut depth = 0;
                        while y > 0 {
                            y -= 1;
                            let b = column.sub_chunks[y >> 4].get_block(x, y & 15, z);
                            if b == BLOCKS.air {
                                continue;
                            }
                            if b == water_id {
                                depth += 1;
                                continue;
                            }
                            found = b;
                            break;
                        }
                        let name = BLOCKS
                            .name_for(found)
                            .unwrap_or("?")
                            .trim_start_matches("minecraft:")
                            .to_string();
                        let index = palette.iter().position(|n| *n == name).unwrap_or_else(|| {
                            palette.push(name);
                            palette.len() - 1
                        });
                        let gx = (cx - cx1) as usize * 16 + x;
                        let gz = (cz - cz1) as usize * 16 + z;
                        let i = gz * width + gx;
                        top[i] = index;
                        ys[i] = y as i32 + min_y;
                        water[i] = depth;
                        biome[i] = biomes
                            .get((y + depth as usize).min(sections * 16 - 1) >> 4)
                            .map(|section| section[(x << 8) | (z << 4) | 8])
                            .unwrap_or(0);
                    }
                }
            }
        }
        let out = serde_json::json!({
            "x0": cx1 * 16, "z0": cz1 * 16, "width": width, "height": height,
            "palette": palette, "top": top, "y": ys, "water": water, "biome": biome,
        });
        std::fs::write(env("MCRS_DUMP_OUT"), out.to_string()).unwrap();
    }
}

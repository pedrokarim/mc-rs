use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, Weak};
use tracing::{debug, error, info};

use super::block_registry::BLOCKS;
use super::chunk_serializer::{self, SubChunk};
use super::chunk_workers::ChunkWorkers;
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
    if let Some(column) = storage.and_then(|s| load_stored(s, dim, cx, cz)) {
        return (column, false);
    }
    (generate(generator, seed, cx, cz), true)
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
    // Le décodage se fait sans tenir la LevelDB, partagée par les trois dimensions.
    drop(storage);

    let sub_count = stored_sub_chunks.len() as u32;
    let (sub_chunks, _) = chunk_serializer::parse_chunk_payload(&payload, sub_count, BLOCKS.air);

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
    })
}

/// Génère un chunk avec le générateur configuré. Seul le Nether émet des block entities (forteresse) pour
/// l'instant.
fn generate(generator: &str, seed: u64, cx: i32, cz: i32) -> ChunkColumn {
    let (sub_count, payload, block_entities) = match generator {
        "flat" => {
            let (c, p) = super::flat_generator::generate_flat_chunk();
            (c, p, Vec::new())
        }
        "noise" => {
            let (c, p) = super::worldgen::noise_chunk::generate_noise_chunk(cx, cz, seed);
            (c, p, Vec::new())
        }
        // Nether : terrain + décoration + forteresse (avec coffres/spawners).
        "nether" => super::nether_generator::generate_nether_chunk(cx, cz, seed),
        // End : île centrale flottante + piliers d'obsidienne + vide.
        "end" => {
            let (c, p) = super::end_generator::generate_end_chunk(cx, cz, seed);
            (c, p, Vec::new())
        }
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
    }
}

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
    pending: HashSet<(i32, i32)>,
    /// Workers de chargement et de génération ; sans eux, `request_chunk` charge sur place.
    workers: Option<WorkerLink>,
    /// Mises à jour programmées, file des voisins, règles et effets des blocs de cette dimension
    /// (`crate::block::updater`).
    pub block_updates: crate::block::updater::BlockUpdates,
}

impl ChunkCache {
    fn persist_chunk(storage: &mut WorldStorage, dim: i32, cx: i32, cz: i32, chunk: &ChunkColumn) {
        storage.save_chunk_version(dim, cx, cz);
        storage.save_finalization(dim, cx, cz);
        storage.save_biome_data(dim, cx, cz, &chunk.biome_data);
        storage.save_block_entities(
            dim,
            cx,
            cz,
            &crate::block_entities::serialize_le(&chunk.block_entities),
        );

        let kept_sub_chunks = usize::min(chunk.sub_chunks.len(), chunk.sub_chunk_count as usize);
        for (i, sub) in chunk.sub_chunks.iter().take(kept_sub_chunks).enumerate() {
            let serialized = sub.serialize();
            storage.save_sub_chunk(dim, cx, cz, i as u8, &serialized);
        }

        let max_sub_chunks = crate::dimensions::DimensionId::from_id(dim)
            .map(|d| d.sub_chunk_count() as usize)
            .unwrap_or(24);
        for y_index in kept_sub_chunks..max_sub_chunks {
            storage.delete_sub_chunk(dim, cx, cz, y_index as u8);
        }
    }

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
        Self {
            chunks: HashMap::new(),
            dirty: HashSet::new(),
            changes: Vec::new(),
            storage,
            seed,
            generator: generator.to_lowercase(),
            dimension,
            pending: HashSet::new(),
            workers: None,
            block_updates: Default::default(),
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

    /// Vrai si le chunk est en mémoire, prêt à être envoyé. Sinon, il est confié aux workers (une seule fois
    /// tant qu'il n'est pas prêt) et la réponse est faux ; sans workers, il est chargé ou généré sur place.
    /// PMMP : `World::requestChunkPopulation`, appelé par `Player::requestChunks`.
    pub fn request_chunk(&mut self, cx: i32, cz: i32) -> bool {
        if self.chunks.contains_key(&(cx, cz)) {
            return true;
        }
        if self.pending.contains(&(cx, cz)) {
            return false;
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
            // Ni le cache ni la LevelDB ne sont tenus pendant la génération.
            let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let (mut column, generated) =
                    load_or_generate(storage.as_ref(), dim, &generator, seed, cx, cz);
                // Compression faite ici plutôt qu'au premier envoi, dans la boucle principale.
                column.level_chunk_zlib_batch(dim);
                (column, generated)
            }));
            let Some(cache) = target.upgrade() else {
                return;
            };
            let Ok(mut cache) = cache.lock() else {
                return;
            };
            cache.pending.remove(&(cx, cz));
            match built {
                Ok((column, generated)) => cache.insert_column(cx, cz, column, generated),
                Err(_) => error!(
                    "Échec du chargement du chunk ({cx}, {cz}) de la dimension {dim}, redemandé au prochain envoi"
                ),
            }
        });
        if link.workers.submit(job) {
            self.pending.insert((cx, cz));
            false
        } else {
            self.ensure_chunk_loaded(cx, cz);
            true
        }
    }

    /// Insère un chunk chargé ou généré, sauf s'il est déjà en mémoire (chargé sur place entre-temps, et
    /// peut-être déjà modifié : on garde celui-là).
    fn insert_column(&mut self, cx: i32, cz: i32, column: ChunkColumn, generated: bool) {
        if self.chunks.contains_key(&(cx, cz)) {
            return;
        }
        self.chunks.insert((cx, cz), column);
        if generated && self.storage.is_some() {
            self.dirty.insert((cx, cz));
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
    fn y_bounds(&self) -> (i32, i32) {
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
            // Dimensions (placeholder jusqu'à DIM-E / DIM-G).
            "nether" => "minecraft:nether_wastes",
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
        self.changes.push([world_x, world_y, world_z]);
        chunk.payload_dirty = true;
        chunk.cached_zlib_batch = None;
        self.dirty.insert((cx, cz));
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

    /// Vrai si le chunk contenant la colonne est en mémoire (sans le charger ni le générer).
    pub fn is_loaded(&self, world_x: i32, world_z: i32) -> bool {
        self.chunks
            .contains_key(&(world_x.div_euclid(16), world_z.div_euclid(16)))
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

    /// Nombre de sous-chunks d'un chunk chargé.
    pub fn sub_chunk_count(&self, cx: i32, cz: i32) -> Option<usize> {
        self.chunks
            .get(&(cx, cz))
            .map(|chunk| chunk.sub_chunks.len())
    }

    /// Un bloc du sous-chunk vérifie `pred` (parcours des 4 096 cases).
    pub fn sub_chunk_any(
        &self,
        cx: i32,
        cz: i32,
        index: usize,
        pred: impl Fn(u32) -> bool,
    ) -> bool {
        self.chunks
            .get(&(cx, cz))
            .and_then(|chunk| chunk.sub_chunks.get(index))
            .is_some_and(|sub| sub.blocks.iter().any(|&id| pred(id)))
    }

    /// Tire `count` positions au hasard dans un sous-chunk (PMMP `World::tickChunk`) et passe chacune, avec son
    /// bloc, à `visit`.
    pub fn sample_sub_chunk(
        &self,
        cx: i32,
        cz: i32,
        index: usize,
        count: i32,
        rng: &mut impl rand::Rng,
        mut visit: impl FnMut([i32; 3], u32),
    ) {
        let Some(sub) = self
            .chunks
            .get(&(cx, cz))
            .and_then(|chunk| chunk.sub_chunks.get(index))
        else {
            return;
        };
        let (min_y, _) = self.y_bounds();
        for _ in 0..count {
            let (x, y, z) = crate::block::updater::random_local(rng);
            visit(
                [
                    cx * 16 + x as i32,
                    min_y + index as i32 * 16 + y as i32,
                    cz * 16 + z as i32,
                ],
                sub.get_block(x, y, z),
            );
        }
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
            Self::persist_chunk(&mut storage, dim, cx, cz, chunk);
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
    pub fn save_dirty(&mut self) {
        if self.dirty.is_empty() {
            return;
        }

        let dim = self.dimension;
        let Some(storage_arc) = self.storage.clone() else {
            self.dirty.clear();
            return;
        };

        let dirty_coords: Vec<(i32, i32)> = self.dirty.drain().collect();
        let mut saved = 0;

        let mut storage = storage_arc.lock().unwrap();
        for (cx, cz) in &dirty_coords {
            if let Some(chunk) = self.chunks.get(&(*cx, *cz)) {
                Self::persist_chunk(&mut storage, dim, *cx, *cz, chunk);
                saved += 1;
            }
        }

        storage.flush();
        if saved > 0 {
            info!("Saved {} dirty chunks", saved);
        }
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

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
        ChunkCache::attach_workers(&cache, ChunkWorkers::start(2));
        {
            let mut guard = cache.lock().unwrap();
            assert!(!guard.request_chunk(3, -2));
            assert!(!guard.request_chunk(3, -2));
            assert!(guard.pending.len() <= 1);
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !cache.lock().unwrap().request_chunk(3, -2) {
            assert!(std::time::Instant::now() < deadline, "chunk jamais prêt");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mut guard = cache.lock().unwrap();
        assert!(guard.pending.is_empty());
        assert!(guard.get_chunk_mut(3, -2).cached_zlib_batch.is_some());
        let async_payload = guard.get_chunk_mut(3, -2).get_network_payload().to_vec();

        let mut direct = ChunkCache::with_shared_storage(None, 7, "normal", 0);
        assert!(
            direct.request_chunk(3, -2),
            "sans workers, chargé sur place"
        );
        assert_eq!(
            direct.get_chunk_mut(3, -2).get_network_payload(),
            &async_payload[..]
        );
    }

    /// Mesure (ignorée) : temps de génération de 64 chunks « noise » sur place, puis par les workers, et
    /// temps passé dans `request_chunk` par l'appelant (la boucle principale en jeu).
    /// `cargo test --release -p mc-rs-server -- --ignored measure_chunk_workers --nocapture`
    #[test]
    #[ignore]
    fn measure_chunk_workers() {
        use std::time::Instant;
        let seed = 4817747595384169343;
        let coords: Vec<(i32, i32)> = (0..64).map(|i| (i % 8 + 40, i / 8 + 40)).collect();
        // Router et données chargés une fois, hors mesure.
        ChunkCache::with_shared_storage(None, seed, "noise", 0).request_chunk(0, 0);

        let mut inline = ChunkCache::with_shared_storage(None, seed, "noise", 0);
        let start = Instant::now();
        for &(cx, cz) in &coords {
            inline.request_chunk(cx, cz);
        }
        let inline_time = start.elapsed();

        let cache = Arc::new(Mutex::new(ChunkCache::with_shared_storage(
            None, seed, "noise", 0,
        )));
        let threads = ChunkWorkers::default_threads();
        ChunkCache::attach_workers(&cache, ChunkWorkers::start(threads));
        let start = Instant::now();
        let mut caller = std::time::Duration::ZERO;
        loop {
            let t = Instant::now();
            let ready = {
                let mut guard = cache.lock().unwrap();
                coords
                    .iter()
                    .filter(|&&(cx, cz)| guard.request_chunk(cx, cz))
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
}

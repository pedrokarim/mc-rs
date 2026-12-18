//! `Worlds` — l'ensemble des 3 dimensions (overworld / nether / end).
//!
//! Les 3 [`ChunkCache`] partagent **une seule** base LevelDB (format vanilla Bedrock,
//! la dimension est encodée dans la clé — cf. `storage.rs` + `26-DIMENSIONS-CADRAGE.md`).
//! Un seul lock file LevelDB existe, d'où le `SharedStorage` (`Arc<Mutex<WorldStorage>>`)
//! partagé entre les caches.
//!
//! Câblage runtime (DIM-C) : `main()` détient un `Worlds`. Chaque `Connection` réassigne
//! son `chunk_cache` vers `worlds.get(current_dimension)` lors d'un transfert (DIM-D), de
//! sorte que tout le code chunk per-connexion opère automatiquement sur le bon monde.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use super::chunk_cache::{ChunkCache, SharedStorage};
use super::default_spawn::DefaultSpawn;
use super::player_roster::PlayerRoster;
use super::portal_records::PortalRecords;
use super::position_tracking::PositionTracking;

/// Identifiant de générateur pour chaque dimension : celui de l'Overworld vient de la configuration, le Nether et
/// l'End ont toujours le leur (voir `ChunkCache::ensure_chunk_loaded`).
const NETHER_GENERATOR: &str = "nether";
const END_GENERATOR: &str = "end";

/// Rayon, en chunks, de la zone générée autour du point d'apparition d'un monde neuf (PMMP
/// `WorldManager::generateWorld` : `selectChunks(8, …)`, environ 200 chunks).
const SPAWN_REGION_RADIUS: i32 = 8;
/// Intervalle entre deux renouvellements des demandes de la zone d'apparition, sous le délai d'abandon des
/// demandes (`ChunkCache::request_chunk`, 2 s).
const SPAWN_REGION_POLL: std::time::Duration = std::time::Duration::from_millis(250);

#[derive(Clone)]
pub struct Worlds {
    overworld: Arc<Mutex<ChunkCache>>,
    nether: Arc<Mutex<ChunkCache>>,
    end: Arc<Mutex<ChunkCache>>,
    /// Portails du Nether connus, toutes dimensions.
    portals: Arc<Mutex<PortalRecords>>,
    /// Magnétites des boussoles liées, toutes dimensions.
    position_tracking: Arc<Mutex<PositionTracking>>,
    /// Joueurs en jeu et leur sommeil.
    roster: PlayerRoster,
    /// Point d'apparition de l'Overworld quand le monde n'en a pas, cherché hors de la boucle.
    default_spawn: Arc<DefaultSpawn>,
}

impl Worlds {
    /// Ouvre la LevelDB partagée une fois et crée les 3 caches de dimension.
    pub fn new(world_dir: &Path, seed: u64, overworld_generator: &str) -> Self {
        let storage = ChunkCache::open_shared_storage(world_dir);
        let mut worlds = Self::from_shared_storage(storage.clone(), seed, overworld_generator);
        let actor_world_start = worlds
            .overworld
            .lock()
            .map(|cache| cache.actor_world_start())
            .unwrap_or(0);
        crate::map::exploration::set_world(seed, actor_world_start, storage);
        worlds.portals = Arc::new(Mutex::new(PortalRecords::load(Some(world_dir))));
        worlds.position_tracking = Arc::new(Mutex::new(PositionTracking::load(Some(world_dir))));
        worlds
    }

    /// Construit les 3 caches autour d'un storage déjà ouvert (ou `None` = génératif pur).
    pub fn from_shared_storage(
        storage: Option<SharedStorage>,
        seed: u64,
        overworld_generator: &str,
    ) -> Self {
        let mk = |generator: &str, dim: i32| {
            Arc::new(Mutex::new(ChunkCache::with_shared_storage(
                storage.clone(),
                seed,
                generator,
                dim,
            )))
        };
        Self {
            overworld: mk(overworld_generator, 0),
            nether: mk(NETHER_GENERATOR, 1),
            end: mk(END_GENERATOR, 2),
            portals: Arc::new(Mutex::new(PortalRecords::load(None))),
            position_tracking: Arc::new(Mutex::new(PositionTracking::load(None))),
            roster: PlayerRoster::default(),
            default_spawn: Arc::default(),
        }
    }

    /// Le cache overworld (dimension primaire — la game loop l'utilise par défaut).
    pub fn overworld(&self) -> &Arc<Mutex<ChunkCache>> {
        &self.overworld
    }

    /// Cache d'une dimension par id numérique. Les ids inconnus retombent sur l'overworld.
    pub fn get(&self, dim: i32) -> &Arc<Mutex<ChunkCache>> {
        match dim {
            1 => &self.nether,
            2 => &self.end,
            _ => &self.overworld,
        }
    }

    pub fn portals(&self) -> &Arc<Mutex<PortalRecords>> {
        &self.portals
    }

    pub fn position_tracking(&self) -> &Arc<Mutex<PositionTracking>> {
        &self.position_tracking
    }

    pub fn roster(&self) -> &PlayerRoster {
        &self.roster
    }

    /// Column of the default world spawn chosen by the climate search (`noise` generator), once it is found.
    pub fn default_spawn_column(&self) -> Option<(i32, i32)> {
        self.default_spawn.column()
    }

    /// Point d'apparition par défaut de l'Overworld (monde sans `/setworldspawn`), `None` tant que la recherche
    /// n'est pas finie ; le premier appel la lance sur un thread à part ([`DefaultSpawn`]).
    pub fn default_spawn(&self) -> Option<[f32; 3]> {
        self.default_spawn.get(&self.overworld)
    }

    /// Comme [`Self::default_spawn`], en attendant la fin de la recherche.
    pub fn wait_default_spawn(&self) -> [f32; 3] {
        self.default_spawn.wait(&self.overworld)
    }

    /// Génère en tâche de fond la zone autour du point d'apparition d'un monde neuf, comme PMMP
    /// (`WorldManager::generateWorld`) : le premier joueur trouve ces chunks prêts au lieu d'attendre leur
    /// génération (BDS a de même du terrain prêt à l'arrivée). `world_spawn` est le point posé par
    /// `/setworldspawn`, sinon celui cherché par [`DefaultSpawn`]. Les demandes passent par les workers, aux
    /// côtés de celles des joueurs, et sont renouvelées jusqu'à ce que toute la zone soit prête.
    pub fn prepare_spawn_region(&self, world_spawn: Option<[f32; 3]>) {
        let worlds = self.clone();
        let spawned = std::thread::Builder::new()
            .name("spawn-region".into())
            .spawn(move || {
                let spawn = world_spawn.unwrap_or_else(|| worlds.wait_default_spawn());
                let (center_x, center_z) = ((spawn[0].floor() as i32) >> 4, (spawn[2].floor() as i32) >> 4);
                let mut missing =
                    super::chunk_selector::select_chunks(SPAWN_REGION_RADIUS, center_x, center_z);
                let total = missing.len();
                let started = Instant::now();
                tracing::info!("Zone d'apparition : génération de {total} chunks autour du chunk ({center_x}, {center_z})");
                while !missing.is_empty() {
                    if let Ok(mut cache) = worlds.overworld.lock() {
                        missing.retain(|&(x, z)| {
                            let (dx, dz) = (x - center_x, z - center_z);
                            !cache.request_chunk(x, z, (dx * dx + dz * dz).unsigned_abs())
                        });
                    } else {
                        return;
                    }
                    if !missing.is_empty() {
                        std::thread::sleep(SPAWN_REGION_POLL);
                    }
                }
                tracing::info!(
                    "Zone d'apparition prête : {total} chunks en {} ms",
                    started.elapsed().as_millis()
                );
            });
        if let Err(e) = spawned {
            tracing::warn!("Zone d'apparition non préparée : thread non lancé ({e})");
        }
    }

    /// Clone l'`Arc` du cache d'une dimension (pour réassigner `Connection.chunk_cache`).
    pub fn arc(&self, dim: i32) -> Arc<Mutex<ChunkCache>> {
        Arc::clone(self.get(dim))
    }

    /// Confie le chargement et la génération des chunks demandés par les joueurs à `threads` workers
    /// (0 : nombre par défaut, `ChunkWorkers::default_threads`), partagés par les trois dimensions.
    /// Renvoie le nombre de threads de génération lancés (`threads` à 0 : selon les cœurs de la machine).
    pub fn start_chunk_workers(&self, threads: usize) -> usize {
        let threads = if threads == 0 {
            super::chunk_workers::ChunkWorkers::default_threads()
        } else {
            threads
        };
        let workers = super::chunk_workers::ChunkWorkers::start(threads);
        let saver = super::chunk_workers::ChunkWorkers::start_saver();
        for cache in self.all() {
            ChunkCache::attach_workers(cache, workers.clone());
            if let Ok(mut c) = cache.lock() {
                c.saver = Some(saver.clone());
            }
        }
        threads
    }

    /// Sauve les chunks modifiés de toutes les dimensions (autosave + shutdown).
    pub fn save_all_dirty(&self) {
        for cache in [&self.overworld, &self.nether, &self.end] {
            if let Ok(mut c) = cache.lock() {
                c.save_dirty();
            }
        }
    }

    /// Sauvegarde automatique : les chunks modifiés sont sérialisés ici, puis écrits dans la LevelDB par le
    /// thread d'écriture, sans retenir l'appelant (la boucle principale).
    pub fn save_all_dirty_in_background(&self) {
        for cache in [&self.overworld, &self.nether, &self.end] {
            if let Ok(mut c) = cache.lock() {
                c.save_dirty_in_background();
            }
        }
    }

    /// Décharge dans chaque dimension les chunks qui ne sont plus dans `in_use` (indice = dimension) depuis
    /// 30 s ([`ChunkCache::unload_unused`]). Renvoie les chunks déchargés de chaque dimension.
    pub fn unload_unused(&self, in_use: &[HashSet<(i32, i32)>; 3]) -> [HashSet<(i32, i32)>; 3] {
        let now = Instant::now();
        std::array::from_fn(|dim| {
            self.get(dim as i32)
                .lock()
                .map(|mut cache| cache.unload_unused(&in_use[dim], now))
                .unwrap_or_default()
        })
    }

    /// Itère les 3 caches (utilitaire pour des opérations cross-dimension).
    pub fn all(&self) -> [&Arc<Mutex<ChunkCache>>; 3] {
        [&self.overworld, &self.nether, &self.end]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_routes_by_dimension_id() {
        // Caches purement génératifs (pas de storage, pas d'I/O disque).
        let worlds = Worlds::from_shared_storage(None, 1, "flat");
        assert_eq!(worlds.get(0).lock().unwrap().dimension(), 0);
        assert_eq!(worlds.get(1).lock().unwrap().dimension(), 1);
        assert_eq!(worlds.get(2).lock().unwrap().dimension(), 2);
        // Id inconnu → overworld.
        assert_eq!(worlds.get(99).lock().unwrap().dimension(), 0);
    }
}

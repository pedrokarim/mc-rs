//! Threads de chargement et de génération des chunks, hors de la boucle principale.
//!
//! Équivalent de l'`AsyncPool` de PMMP (`scheduler/AsyncPool.php`), où `World::requestChunkPopulation`
//! confie la génération à des workers (`PopulationTask`) et où le joueur ne reçoit un chunk qu'une fois
//! celui-ci prêt (`Player::requestChunks`). Ici, la file des chunks d'un joueur demande les chunks absents à
//! [`ChunkCache::request_chunk`](super::chunk_cache::ChunkCache::request_chunk), qui y poste une tâche ;
//! le worker lit la LevelDB ou génère le chunk sans tenir le verrou du cache, puis l'y insère.
//!
//! Avant, un chunk absent était généré dans la boucle principale (environ 90 ms pour le générateur
//! « noise »), ce qui figeait tout le serveur pendant qu'un joueur explorait.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use tracing::{error, info};

/// Nombre de workers de génération lancés par le dernier [`ChunkWorkers::start`] (0 : aucun). Lu par
/// `/genbench`.
static GENERATION_THREADS: AtomicUsize = AtomicUsize::new(0);

/// Workers de chargement et de génération en service, 0 sans workers.
pub fn generation_threads() -> usize {
    GENERATION_THREADS.load(Ordering::Relaxed)
}

/// Une tâche : charger ou générer un chunk, puis l'insérer dans son cache.
pub type Job = Box<dyn FnOnce() + Send>;

/// Priorité d'une tâche : la plus petite passe d'abord, à égalité dans l'ordre d'arrivée.
pub type Priority = u32;

/// Tâche en file, ordonnée par (priorité, numéro d'arrivée).
struct Queued {
    priority: Priority,
    seq: u64,
    job: Job,
}

impl PartialEq for Queued {
    fn eq(&self, other: &Self) -> bool {
        (self.priority, self.seq) == (other.priority, other.seq)
    }
}

impl Eq for Queued {}

impl PartialOrd for Queued {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Queued {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.priority, self.seq).cmp(&(other.priority, other.seq))
    }
}

#[derive(Default)]
struct State {
    queue: BinaryHeap<Reverse<Queued>>,
    seq: u64,
    /// Plus aucun `ChunkWorkers` : les workers finissent la file puis s'arrêtent.
    closed: bool,
    /// Workers encore en vie.
    alive: usize,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    ready: Condvar,
}

/// Ferme la file quand le dernier `ChunkWorkers` disparaît.
struct Handle(Arc<Shared>);

impl Drop for Handle {
    fn drop(&mut self) {
        if let Ok(mut state) = self.0.state.lock() {
            state.closed = true;
        }
        self.0.ready.notify_all();
    }
}

/// Point d'entrée des workers, clonable (un par cache de dimension).
///
/// La file est à priorité : la boucle des joueurs demande d'abord les chunks les plus proches d'eux
/// ([`ChunkCache::request_chunk`](super::chunk_cache::ChunkCache::request_chunk)), et un chunk où un joueur
/// va entrer ne doit pas attendre derrière les chunks lointains des autres joueurs. À priorité égale, l'ordre
/// d'arrivée est gardé (le thread d'écriture en dépend).
#[derive(Clone)]
pub struct ChunkWorkers {
    handle: Arc<Handle>,
}

impl ChunkWorkers {
    /// Lance `threads` workers (au moins un). Ils s'arrêtent quand le dernier `ChunkWorkers` est détruit,
    /// après avoir vidé la file.
    pub fn start(threads: usize) -> Self {
        let threads = threads.max(1);
        info!("{threads} workers de chargement et de génération des chunks");
        GENERATION_THREADS.store(threads, Ordering::Relaxed);
        Self::spawn(threads, "chunk-worker", true)
    }

    /// Lance le thread unique d'écriture des chunks dans la LevelDB. Un seul thread garde l'ordre des
    /// sauvegardes : une sauvegarde plus ancienne d'un chunk ne peut pas passer après une plus récente.
    pub fn start_saver() -> Self {
        Self::spawn(1, "chunk-saver", false)
    }

    /// `background` : threads sous la priorité normale, derrière la boucle principale et le réseau.
    fn spawn(threads: usize, name: &str, background: bool) -> Self {
        let shared = Arc::new(Shared::default());
        for index in 0..threads {
            let worker = Arc::clone(&shared);
            if let Ok(mut state) = shared.state.lock() {
                state.alive += 1;
            }
            let spawned = std::thread::Builder::new()
                .name(format!("{name}-{index}"))
                .spawn(move || {
                    // Les tests de génération en parallèle tournent à priorité normale.
                    if background && !cfg!(test) {
                        crate::scheduling::lower_current_thread_priority();
                    }
                    run(&worker)
                });
            if let Err(e) = spawned {
                if let Ok(mut state) = shared.state.lock() {
                    state.alive -= 1;
                }
                error!("Impossible de lancer le thread {name}-{index} : {e}");
            }
        }
        Self {
            handle: Arc::new(Handle(shared)),
        }
    }

    /// Nombre de workers par défaut : les cœurs moins deux (la boucle principale et RakNet), au moins un,
    /// comme l'`async-workers: auto` de PMMP (`Server.php`). L'ancien plafond de 4 limitait le générateur
    /// « noise » (150 à 200 ms par chunk) à une vingtaine de chunks par seconde pour tout le serveur : dix
    /// joueurs en vol attendaient leurs chunks (40-PERFORMANCE.md).
    pub fn default_threads() -> usize {
        std::thread::available_parallelism()
            .map(|n| n.get().saturating_sub(2))
            .unwrap_or(1)
            .max(1)
    }

    /// Poste une tâche en fin de file (priorité 0, ordre d'arrivée) ; faux si tous les workers sont arrêtés.
    pub fn submit(&self, job: Job) -> bool {
        self.submit_with_priority(0, job)
    }

    /// Poste une tâche de priorité `priority` (la plus petite passe d'abord) ; faux si tous les workers sont
    /// arrêtés.
    pub fn submit_with_priority(&self, priority: Priority, job: Job) -> bool {
        let shared = &self.handle.0;
        let Ok(mut state) = shared.state.lock() else {
            return false;
        };
        if state.alive == 0 {
            return false;
        }
        let seq = state.seq;
        state.seq += 1;
        state.queue.push(Reverse(Queued { priority, seq, job }));
        drop(state);
        shared.ready.notify_one();
        true
    }
}

/// Décompte le worker à sa sortie, même sur une panique d'une tâche.
struct AliveGuard<'a>(&'a Shared);

impl Drop for AliveGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.0.state.lock() {
            state.alive -= 1;
        }
    }
}

fn run(shared: &Shared) {
    let _alive = AliveGuard(shared);
    loop {
        // Le verrou n'est tenu que le temps de prendre une tâche : les workers les exécutent en parallèle.
        let job = {
            let Ok(mut state) = shared.state.lock() else {
                return;
            };
            loop {
                if let Some(Reverse(queued)) = state.queue.pop() {
                    break queued.job;
                }
                if state.closed {
                    return;
                }
                state = match shared.ready.wait(state) {
                    Ok(state) => state,
                    Err(_) => return,
                };
            }
        };
        job();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    const WORKER_TIMEOUT: Duration = Duration::from_secs(5);

    #[test]
    fn jobs_run_on_workers() {
        let workers = ChunkWorkers::start(2);
        let (done, finished) = mpsc::channel();
        for _ in 0..8 {
            let done = done.clone();
            assert!(workers.submit(Box::new(move || {
                let _ = done.send(());
            })));
        }
        drop(done);
        for _ in 0..8 {
            finished
                .recv_timeout(WORKER_TIMEOUT)
                .expect("tâche non exécutée");
        }
    }

    /// Un seul worker, occupé : les tâches en attente partent par priorité, puis dans leur ordre d'arrivée.
    #[test]
    fn jobs_run_by_priority_then_arrival() {
        let workers = ChunkWorkers::start(1);
        let (release, gate) = mpsc::channel::<()>();
        assert!(workers.submit(Box::new(move || {
            let _ = gate.recv();
        })));
        let (done, finished) = mpsc::channel();
        for (priority, label) in [(5, "c"), (1, "a"), (5, "d"), (2, "b")] {
            let done = done.clone();
            assert!(workers.submit_with_priority(
                priority,
                Box::new(move || {
                    let _ = done.send(label);
                }),
            ));
        }
        drop(done);
        release.send(()).unwrap();
        for expected in ["a", "b", "c", "d"] {
            assert_eq!(
                finished
                    .recv_timeout(WORKER_TIMEOUT)
                    .expect("tâche non exécutée"),
                expected
            );
        }
    }

    /// La file est vidée avant l'arrêt des workers (sauvegardes en attente à l'arrêt du serveur).
    #[test]
    fn queue_drained_after_last_handle_dropped() {
        let workers = ChunkWorkers::start(1);
        let (release, gate) = mpsc::channel::<()>();
        assert!(workers.submit(Box::new(move || {
            let _ = gate.recv();
        })));
        let (done, finished) = mpsc::channel();
        for _ in 0..4 {
            let done = done.clone();
            assert!(workers.submit(Box::new(move || {
                let _ = done.send(());
            })));
        }
        drop(done);
        drop(workers);
        release.send(()).unwrap();
        for _ in 0..4 {
            finished
                .recv_timeout(WORKER_TIMEOUT)
                .expect("tâche perdue à la fermeture de la file");
        }
    }
}

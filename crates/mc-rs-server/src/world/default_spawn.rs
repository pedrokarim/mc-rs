//! Point d'apparition par défaut de l'Overworld, quand le monde n'en a pas (pas de `/setworldspawn`) : cherché
//! une seule fois, sur un thread à part, dans des chunks chargés ou générés par les workers.
//!
//! La recherche se faisait dans `Connection::new`, sur la boucle principale, à chaque connexion : jusqu'à
//! 289 chunks chargés ou générés sur place, le cache tenu tout du long. Le 6 décembre, sur un monde « noise »
//! dont l'origine est dans l'eau, la boucle est restée bloquée 15 s à l'arrivée du vrai client. PMMP
//! (`World::requestSafeSpawn`) attend de même que le chunk du point d'apparition soit généré avant de chercher
//! un sol, sans retenir la boucle ; la boucle principale de mc-rs garde les nouveaux pairs en attente tant que
//! le point n'est pas trouvé (`server.rs`, `accept_peers`).

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use tracing::{info, warn};

use super::block_registry::BLOCKS;
use super::chunk_cache::ChunkCache;
use super::terrain_generator;
use crate::connection::PLAYER_EYE_HEIGHT;

/// Pas entre deux points essayés, en blocs, sur des carrés de plus en plus grands autour de l'origine.
const SEARCH_STEP: i32 = 8;
/// Demi-côté du plus grand carré essayé, en blocs.
const MAX_RADIUS: i32 = 128;
/// Carrés suivants demandés d'avance aux workers.
const LOOKAHEAD: usize = 2;
/// Attente entre deux regards sur les chunks demandés aux workers.
const POLL: Duration = Duration::from_millis(2);

/// Le point d'apparition par défaut d'un monde, partagé par les clones de `Worlds`.
#[derive(Default)]
pub struct DefaultSpawn {
    started: AtomicBool,
    value: OnceLock<[f32; 3]>,
    /// Column of the world spawn on the `noise` generator, set with `value`: BDS announces it as `(x, 32767, z)`.
    column: OnceLock<Option<(i32, i32)>>,
}

impl DefaultSpawn {
    /// Le point s'il est déjà trouvé. Le premier appel lance la recherche dans `cache` (l'Overworld).
    pub fn get(self: &Arc<Self>, cache: &Arc<Mutex<ChunkCache>>) -> Option<[f32; 3]> {
        if let Some(spawn) = self.value.get() {
            return Some(*spawn);
        }
        self.start(cache);
        self.value.get().copied()
    }

    /// Column of the world spawn chosen by the climate search (`noise` generator only), once the point is found.
    pub fn column(&self) -> Option<(i32, i32)> {
        self.column.get().copied().flatten()
    }

    /// Le point, en attendant la fin de la recherche s'il le faut. La boucle principale ne crée une connexion
    /// qu'une fois le point trouvé : cette attente ne sert que si l'ordre change un jour.
    pub fn wait(self: &Arc<Self>, cache: &Arc<Mutex<ChunkCache>>) -> [f32; 3] {
        loop {
            if let Some(spawn) = self.get(cache) {
                return spawn;
            }
            std::thread::sleep(POLL);
        }
    }

    fn start(self: &Arc<Self>, cache: &Arc<Mutex<ChunkCache>>) {
        if self.started.swap(true, Ordering::AcqRel) {
            return;
        }
        let this = Arc::clone(self);
        let shared = Arc::clone(cache);
        let spawned = std::thread::Builder::new()
            .name("default-spawn".into())
            .spawn(move || {
                let cache = shared;
                let started = Instant::now();
                let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| search(&cache)));
                let (spawn, chunks, column) = match found {
                    Ok(found) => found,
                    Err(_) => {
                        let seed = cache.lock().map(|c| c.seed()).unwrap_or(0);
                        warn!("Recherche du point d'apparition interrompue : point du générateur");
                        (terrain_generator::find_spawn_position(seed), 0, None)
                    }
                };
                let _ = this.column.set(column);
                info!(
                    "Point d'apparition par défaut : ({:.1}, {:.1}, {:.1}), {chunks} chunks lus en {} ms",
                    spawn[0],
                    spawn[1] - PLAYER_EYE_HEIGHT,
                    spawn[2],
                    started.elapsed().as_millis()
                );
                let _ = this.value.set(spawn);
            });
        if let Err(e) = spawned {
            warn!(
                "Thread de recherche du point d'apparition non lancé ({e}) : recherche sur place"
            );
            let (spawn, _, column) = search(cache);
            let _ = self.column.set(column);
            let _ = self.value.set(spawn);
        }
    }
}

/// Position des yeux d'un joueur debout sur le bloc `(world_x, world_y, world_z)`.
pub fn make_spawn_position(world_x: i32, world_y: i32, world_z: i32) -> [f32; 3] {
    let feet_y = (world_y + 1) as f32;
    [
        world_x as f32 + 0.5,
        feet_y + PLAYER_EYE_HEIGHT,
        world_z as f32 + 0.5,
    ]
}

/// Plus haut bloc solide de la colonne qui a deux blocs d'air au-dessus. Lit les chunks par `get_block` : un
/// chunk absent est chargé sur place, à éviter sur la boucle principale.
pub fn find_surface_in_loaded_world(
    cache: &mut ChunkCache,
    world_x: i32,
    world_z: i32,
) -> Option<i32> {
    for world_y in (-64..=319).rev() {
        let block_id = cache.get_block(world_x, world_y, world_z);
        if block_id == BLOCKS.air || block_id == BLOCKS.water {
            continue;
        }
        // Exclure les non-solides (bamboo, fleurs, herbes, torches, vines…)
        // pour éviter un spawn perché sur un bambou ou une touffe d'herbe.
        let name = BLOCKS.name_for(block_id).unwrap_or("");
        if !crate::block_attachment::is_solid_support(name) {
            continue;
        }
        let head = cache.get_block(world_x, world_y + 1, world_z);
        let head_above = cache.get_block(world_x, world_y + 2, world_z);
        if head == BLOCKS.air && head_above == BLOCKS.air {
            return Some(world_y);
        }
    }

    None
}

/// Points essayés à la distance `radius` de l'origine, dans l'ordre de la recherche.
fn ring(radius: i32) -> Vec<(i32, i32)> {
    if radius == 0 {
        return vec![(0, 0)];
    }
    (-radius..=radius)
        .step_by(SEARCH_STEP as usize)
        .flat_map(|edge| {
            [
                (-radius, edge),
                (radius, edge),
                (edge, -radius),
                (edge, radius),
            ]
        })
        .collect()
}

/// Chunks des points d'un carré, sans doublon.
fn chunks_of(points: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut chunks: Vec<(i32, i32)> = points
        .iter()
        .map(|&(x, z)| (x.div_euclid(16), z.div_euclid(16)))
        .collect();
    chunks.sort_unstable();
    chunks.dedup();
    chunks
}

/// Premier point au-dessus du niveau de la mer (Y > 62) en partant de l'origine, sinon le plus haut sol vu.
/// Les chunks d'un carré sont demandés ensemble aux workers, avec ceux des [`LOOKAHEAD`] carrés suivants, puis
/// lus sous un seul verrou du cache, tous en mémoire. Renvoie aussi le nombre de chunks lus.
fn search(cache: &Arc<Mutex<ChunkCache>>) -> ([f32; 3], usize, Option<(i32, i32)>) {
    let noise_seed = cache
        .lock()
        .ok()
        .filter(|c| c.generator() == "noise")
        .map(|c| c.seed());
    if let Some(seed) = noise_seed {
        let column = super::worldgen::noise_chunk::spawn_column(seed);
        let (spawn, chunks) = search_around_column(cache, column);
        return (spawn, chunks, Some(column));
    }
    let (spawn, chunks) = search_squares(cache);
    (spawn, chunks, None)
}

/// Largest distance, in blocks, from the climate column to the column where the player arrives.
const ARRIVAL_RADIUS: i32 = 16;

/// Ground of a column where a player arriving at the world spawn can stand: the first block with a collision box from
/// the top, plants and leaf litter passed through. A column under leaves, on a log or in a liquid has none, like the
/// column of seed 1 under an oak, which BDS leaves for another one.
fn clear_ground(cache: &mut ChunkCache, world_x: i32, world_z: i32) -> Option<i32> {
    for world_y in (-64..=319).rev() {
        let block_id = cache.get_block(world_x, world_y, world_z);
        if block_id == BLOCKS.air {
            continue;
        }
        let name = BLOCKS.name_for(block_id).unwrap_or("");
        if name.contains("water") || name.contains("lava") {
            return None;
        }
        if !crate::block::physics::is_solid(block_id) {
            continue;
        }
        if name.contains("leaves") || name.ends_with("_log") || name.ends_with("_wood") {
            return None;
        }
        return Some(world_y);
    }
    None
}

/// Point where a player arrives at the world spawn of the `noise` generator: on the climate column, one block above
/// its ground, as BDS (11 seeds at the bench). When the column is covered, the nearest clear column around it.
/// shortcut: BDS draws the clear column at random (seed 1: (164, 165) then (176, 165) for the column (163, 170));
/// mc-rs takes the nearest one, to measure again if a rule shows up over more seeds whose column is under a tree
fn search_around_column(cache: &Arc<Mutex<ChunkCache>>, column: (i32, i32)) -> ([f32; 3], usize) {
    let (cx, cz) = column;
    let chunks: Vec<(i32, i32)> = ((cx - ARRIVAL_RADIUS) >> 4..=(cx + ARRIVAL_RADIUS) >> 4)
        .flat_map(|x| {
            ((cz - ARRIVAL_RADIUS) >> 4..=(cz + ARRIVAL_RADIUS) >> 4).map(move |z| (x, z))
        })
        .collect();
    let mut guard = loop {
        let Ok(mut guard) = cache.lock() else {
            return (make_spawn_position(cx, 63, cz), 0);
        };
        let mut ready = true;
        for &(x, z) in &chunks {
            ready &= guard.request_chunk(x, z, 0);
        }
        if ready {
            break guard;
        }
        drop(guard);
        std::thread::sleep(POLL);
    };
    for radius in 0..=ARRIVAL_RADIUS {
        let mut ring: Vec<(i32, i32)> = (-radius..=radius)
            .flat_map(|dx| (-radius..=radius).map(move |dz| (dx, dz)))
            .filter(|&(dx, dz)| dx.abs().max(dz.abs()) == radius)
            .collect();
        ring.sort_by_key(|&(dx, dz)| (dx * dx + dz * dz, dx, dz));
        for (dx, dz) in ring {
            if let Some(ground) = clear_ground(&mut guard, cx + dx, cz + dz) {
                return (make_spawn_position(cx + dx, ground, cz + dz), chunks.len());
            }
        }
    }
    let ground = find_surface_in_loaded_world(&mut guard, cx, cz).unwrap_or(63);
    (make_spawn_position(cx, ground, cz), chunks.len())
}

/// Search of the other generators: squares around the origin, as before the climate search.
fn search_squares(cache: &Arc<Mutex<ChunkCache>>) -> ([f32; 3], usize) {
    let rings: Vec<(i32, Vec<(i32, i32)>)> = (0..=MAX_RADIUS)
        .step_by(SEARCH_STEP as usize)
        .map(|radius| (radius, ring(radius)))
        .collect();
    let ring_chunks: Vec<Vec<(i32, i32)>> =
        rings.iter().map(|(_, points)| chunks_of(points)).collect();
    let mut read: HashSet<(i32, i32)> = HashSet::new();
    let mut fallback: Option<(i32, i32, i32)> = None;
    for (index, (radius, points)) in rings.iter().enumerate() {
        let mut guard = loop {
            let Ok(mut guard) = cache.lock() else {
                return (terrain_generator::find_spawn_position(0), read.len());
            };
            // Priorité 0 : avant les chunks des joueurs, qui attendent ce point pour entrer. Les carrés
            // suivants passent juste après, pour que les workers travaillent pendant la lecture de celui-ci.
            let mut ready = true;
            for &(cx, cz) in &ring_chunks[index] {
                ready &= guard.request_chunk(cx, cz, 0);
            }
            for (ahead, chunks) in ring_chunks
                .iter()
                .skip(index + 1)
                .take(LOOKAHEAD)
                .enumerate()
            {
                for &(cx, cz) in chunks {
                    guard.request_chunk(cx, cz, ahead as u32 + 1);
                }
            }
            if ready {
                break guard;
            }
            drop(guard);
            std::thread::sleep(POLL);
        };
        read.extend(&ring_chunks[index]);
        for &(world_x, world_z) in points {
            let Some(surface_y) = find_surface_in_loaded_world(&mut guard, world_x, world_z) else {
                continue;
            };
            if *radius == 0 || fallback.is_none_or(|(_, best_y, _)| surface_y > best_y) {
                fallback = Some((world_x, surface_y, world_z));
            }
            if surface_y > 62 {
                return (make_spawn_position(world_x, surface_y, world_z), read.len());
            }
        }
    }
    match fallback {
        Some((world_x, surface_y, world_z)) => {
            (make_spawn_position(world_x, surface_y, world_z), read.len())
        }
        None => {
            let seed = cache.lock().map(|c| c.seed()).unwrap_or(0);
            (terrain_generator::find_spawn_position(seed), read.len())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Même ordre de points que la recherche d'origine : l'origine, puis chaque carré, côté par côté.
    #[test]
    fn ring_visits_origin_then_squares() {
        assert_eq!(ring(0), vec![(0, 0)]);
        let square = ring(8);
        assert_eq!(&square[..4], &[(-8, -8), (8, -8), (-8, -8), (-8, 8)]);
        assert_eq!(square.len(), 12);
    }

    /// Monde plat sans LevelDB : sol à Y = -61 partout, rien au-dessus de la mer, le plus haut sol vu est le
    /// premier, l'origine.
    #[test]
    fn flat_world_falls_back_to_origin() {
        let worlds = super::super::worlds::Worlds::from_shared_storage(None, 1, "flat");
        let (spawn, chunks, _) = search(worlds.overworld());
        assert_eq!(spawn[0], 0.5);
        assert_eq!(spawn[2], 0.5);
        assert_eq!(chunks, 17 * 17, "carrés lus jusqu'au rayon maximal");
    }

    /// Arrival on the `noise` generator: the climate column, feet one block above its ground, as measured on BDS
    /// 1.26.70.3 (`Respawn` of the player arriving on a new world: bench seed (0, 69, 0), seed 12 (-13, 72, -38),
    /// seed 21 (-251, 98, 157)).
    #[test]
    fn noise_world_arrives_on_the_climate_column() {
        for (seed, column, feet) in [
            (4_817_747_595_384_169_343u64, (0, 0), 69),
            (12, (-13, -38), 72),
            (21, (-251, 157), 98),
        ] {
            let worlds = super::super::worlds::Worlds::from_shared_storage(None, seed, "noise");
            let (spawn, _, found) = search(worlds.overworld());
            assert_eq!(found, Some(column), "seed {seed}");
            assert_eq!(
                spawn,
                make_spawn_position(column.0, feet - 1, column.1),
                "seed {seed}"
            );
        }
    }

    /// La recherche tourne sur son thread : `get` ne bloque pas, `wait` rend le même point que la recherche.
    #[test]
    fn background_search_gives_the_searched_point() {
        let worlds = super::super::worlds::Worlds::from_shared_storage(None, 1, "flat");
        let _ = worlds.default_spawn();
        let spawn = worlds.wait_default_spawn();
        assert_eq!(worlds.default_spawn(), Some(spawn));
        assert_eq!(spawn, make_spawn_position(0, -61, 0));
    }
}

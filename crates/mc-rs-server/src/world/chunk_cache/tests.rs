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
                while let Some(&(_, x, z)) = chunks.get(next.fetch_add(1, AtomicOrdering::Relaxed))
                {
                    let column = generate("noise", 6729646923917737240, x, z);
                    let mut hasher = std::collections::hash_map::DefaultHasher::new();
                    (x, z, &column.network_payload, column.block_entities.len()).hash(&mut hasher);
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
        let biomes: Vec<u32> = super::chunk_serializer::decode_biome_storages(&column.biome_data)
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

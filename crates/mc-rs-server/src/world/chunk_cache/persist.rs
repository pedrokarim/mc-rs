//! Block entities, saves and unloading of the columns.

use super::*;

impl ChunkCache {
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
    pub(super) fn take_dirty_save(&mut self) -> Option<DirtySave> {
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
    pub(super) fn held_for_writing(&self, cx: i32, cz: i32) -> bool {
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

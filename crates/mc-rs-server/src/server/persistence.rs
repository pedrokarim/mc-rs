//! Saves of the world and the players, and unloading of the chunks.

use super::*;

impl Server {
    /// Last save before the process exits.
    pub(super) fn save_and_stop(&mut self) {
        info!("Server stopping...");
        // Save all dirty chunks across every dimension
        crate::watchdog::checkpoint(13); // shutdown_save
        self.worlds.save_all_dirty();
        crate::entity_storage::save_all(
            &self.worlds,
            &crate::entity_storage::Entities {
                mobs: &mut self.mob_entities,
                items: &mut self.item_entities,
                passive: &mut self.passive_entities,
                projectiles: &mut self.projectiles,
                blocks: &mut self.block_entities,
            },
            true,
        );
        // level.dat snapshot
        let level = crate::level_dat::LevelData {
            seed: self.world_seed,
            generator: self.config.world.generator.clone(),
            time: self.world_state.time,
            world_spawn: self.server_state.world_spawn,
            difficulty: Some(self.server_state.effective_difficulty()),
            game_rules: Some(self.server_state.game_rules.saved()),
            is_raining: self.world_state.is_raining,
            is_thundering: self.world_state.is_thundering,
            last_played_unix: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            world_name: self.config.world.name.clone(),
            current_tick: self.world_state.age,
        };
        if let Err(e) = level.save(&self.world_dir) {
            warn!("level.dat save failed: {e}");
        } else {
            info!("level.dat saved");
        }
        // Save all connected players
        for conn in self.connections.values() {
            if let Some(ref key) = conn.save_key {
                let save = conn.save_data();
                let _ = player_data::save_player(&self.world_dir, key, &save);
            }
        }
        info!("World and player data saved.");
    }

    /// Periodic save of the changed chunks and entities.
    pub(super) fn autosave(&mut self) {
        // Sauvegarde automatique toutes les 1500 ticks serveur (15 s) des chunks modifiés. Seule la
        // sérialisation reste dans la boucle : l'écriture dans la LevelDB et son flush (jusqu'à
        // 800 ms quand des joueurs explorent, 40-PERFORMANCE.md) passent au thread d'écriture.
        self.auto_save_counter += 1;
        if self.server_state.auto_save_enabled && self.auto_save_counter >= 1500 {
            self.auto_save_counter = 0;
            self.worlds.save_all_dirty_in_background();
            crate::entity_storage::save_all(
                &self.worlds,
                &crate::entity_storage::Entities {
                    mobs: &mut self.mob_entities,
                    items: &mut self.item_entities,
                    passive: &mut self.passive_entities,
                    projectiles: &mut self.projectiles,
                    blocks: &mut self.block_entities,
                },
                false,
            );
        }
    }

    /// Chunks nothing uses any more, once per second.
    pub(super) fn unload_chunks(&mut self) {
        // Déchargement des chunks que plus rien n'utilise, une fois par seconde (PMMP `World::doTick` →
        // `unloadChunks`, après 30 s sans chargeur).
        self.chunk_unload_counter += 1;
        if self.chunk_unload_counter >= 100 {
            self.chunk_unload_counter = 0;
            let in_use = chunks_in_use(
                &self.connections,
                &self.mob_entities,
                &self.item_entities,
                &self.passive_entities,
                self.projectiles
                    .unsaved_positions()
                    .chain(self.block_entities.positions()),
                self.server_state
                    .world_spawn
                    .or_else(|| self.worlds.default_spawn()),
            );
            let unloaded = self.worlds.unload_unused(&in_use);
            for (dim, chunks) in unloaded.iter().enumerate() {
                if chunks.is_empty() {
                    continue;
                }
                let Ok(mut cache) = self.worlds.get(dim as i32).lock() else {
                    continue;
                };
                let removed = crate::entity_storage::unload_chunks(
                    &mut cache,
                    chunks,
                    &mut crate::entity_storage::Entities {
                        mobs: &mut self.mob_entities,
                        items: &mut self.item_entities,
                        passive: &mut self.passive_entities,
                        projectiles: &mut self.projectiles,
                        blocks: &mut self.block_entities,
                    },
                );
                drop(cache);
                for id in removed {
                    let remove = RemoveEntity {
                        entity_unique_id: id,
                    }
                    .encode();
                    broadcast_entity_remove_culled(
                        &mut self.connections,
                        &mut self.raknet,
                        id,
                        &remove,
                    );
                }
            }
        }
    }
}

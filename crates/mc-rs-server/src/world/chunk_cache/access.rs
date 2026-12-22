//! Blocks, light and liquids of the loaded columns.

use super::*;

impl ChunkCache {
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
    pub(super) fn ensure_chunk_loaded(&mut self, cx: i32, cz: i32) {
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
            "nether" => super::super::biome::biome_identifier(
                super::super::nether_generator::biome_at(self.seed, world_x, world_z),
            )
            .unwrap_or("minecraft:hell"),
            "end" => "minecraft:the_end",
            // Générateur Simplex hérité.
            _ => {
                let id = terrain_generator::get_biome_at(world_x, world_z, self.seed);
                super::super::biome::biome_identifier(id).unwrap_or("minecraft:plains")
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
        if old != runtime_id && super::super::light::changes_light(old, runtime_id) {
            self.update_all_light(world_x, world_y, world_z);
        }
    }

    /// Le bloc d'une position a changé : prépare la mise à jour de la lumière (PMMP `World::updateAllLight`).
    fn update_all_light(&mut self, x: i32, y: i32, z: i32) {
        let mut store = CacheLightStore {
            chunks: &mut self.chunks,
            bounds: Bounds::for_dimension(self.dimension),
        };
        if super::super::light::has_sky_light(self.dimension) {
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
        if !super::super::light::has_sky_light(self.dimension) {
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

    /// Whether the chunk of the column is in memory and its saved entities were handed over to the world
    /// ([`Self::take_stored_actors`]): an entity last seen there and still out of the world no longer exists.
    pub fn actors_returned(&self, world_x: i32, world_z: i32) -> bool {
        let chunk = (
            self.dimension,
            world_x.div_euclid(16),
            world_z.div_euclid(16),
        );
        self.is_loaded(world_x, world_z) && self.stored_actors.iter().all(|a| a.chunk != chunk)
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
}

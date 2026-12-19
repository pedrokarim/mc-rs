use tracing::debug;

use mc_rs_proto::batch::CompressionAlgorithm;
use mc_rs_proto::packets::chunks::*;
use mc_rs_proto::packets::packet_id;

use super::{Connection, ConnectionState, CHUNKS_PER_TICK};

mod failures;
pub use failures::failed_sub_chunks;

/// Chunks absents demandés d'avance aux workers par joueur et par envoi : assez pour occuper les 14 workers
/// entre deux envois (un tick de jeu, 50 ms, pour un chunk qui en coûte 100 à 130 sur une machine chargée),
/// assez peu pour ne pas générer pour rien les chunks d'une zone que le joueur quitte. À 16, les workers
/// attendaient les demandes et le chargement plafonnait à 50 chunks par seconde.
const MAX_CHUNK_REQUESTS_AHEAD: usize = 64;

/// Chunk prêt à partir : paquet Zlib partagé entre les joueurs, ou payload à compresser pour ce joueur.
enum ReadyChunk {
    SharedZlib(Vec<u8>),
    /// Sub-chunk request mode: biomes only, the client then asks for the sub-chunks up to `limit`.
    Requested {
        limit: i32,
        payload: Vec<u8>,
    },
    Payload {
        sub_chunk_count: u32,
        payload: Vec<u8>,
    },
}

impl Connection {
    /// Reorder the chunk load queue: spiral from player position, unload distant chunks.
    /// Called when the player changes chunk or periodically.
    pub fn order_chunks(&mut self) {
        self.chunk_load_queue.clear();
        let cx = self.last_chunk_x;
        let cz = self.last_chunk_z;
        let r = self.view_distance;
        let r_sq = r * r;

        // Collect all chunks in circular view distance, sorted by distance
        let mut candidates: Vec<(i32, i32, i32)> = Vec::new();
        for dx in -r..=r {
            for dz in -r..=r {
                let dist_sq = dx * dx + dz * dz;
                if dist_sq <= r_sq {
                    let chunk = (cx + dx, cz + dz);
                    if !self.sent_chunks.contains(&chunk) {
                        candidates.push((cx + dx, cz + dz, dist_sq));
                    }
                }
            }
        }

        // Sort by distance (nearest first = spiral-like)
        candidates.sort_by_key(|&(_, _, d)| d);

        for (x, z, _) in candidates {
            self.chunk_load_queue.push_back((x, z));
        }

        // Unload chunks outside view distance (+2 margin)
        let unload_r_sq = (r + 2) * (r + 2);
        let old: Vec<(i32, i32)> = self
            .sent_chunks
            .iter()
            .filter(|&&(sx, sz)| {
                let dx = sx - cx;
                let dz = sz - cz;
                dx * dx + dz * dz > unload_r_sq
            })
            .copied()
            .collect();
        for chunk in old {
            self.sent_chunks.remove(&chunk);
        }
    }

    /// Send up to CHUNKS_PER_TICK chunks from the queue.
    /// Called from the main tick loop, not from packet handlers.
    /// Returns response packets to send to this player.
    pub fn send_queued_chunks(&mut self) -> Vec<Vec<u8>> {
        // PMMP-style countdown: doChunkRequests() { if(nextChunkOrderRun-- <= 0) { orderChunks(); } }
        if self.chunk_order_countdown != u32::MAX {
            if self.chunk_order_countdown == 0 {
                self.order_chunks();
                self.chunk_order_countdown = u32::MAX; // idle until next trigger

                debug!(
                    "[{}] order_chunks: queue={}, sent_chunks={}, pos=({},{}), view_distance={}",
                    self.addr,
                    self.chunk_load_queue.len(),
                    self.sent_chunks.len(),
                    self.last_chunk_x,
                    self.last_chunk_z,
                    self.view_distance,
                );

                // Send NetworkChunkPublisherUpdate when there are chunks to load/unload
                if !self.chunk_load_queue.is_empty() {
                    let ncpu = NetworkChunkPublisherUpdate {
                        position: [
                            self.position[0] as i32,
                            self.position[1] as i32,
                            self.position[2] as i32,
                        ],
                        radius: (self.view_distance * 16) as u32,
                    };
                    let mut responses = vec![self.encode_compressed_packet(
                        packet_id::NETWORK_CHUNK_PUBLISHER_UPDATE,
                        &ncpu.encode(),
                    )];
                    // Send chunks in same batch
                    responses.extend(self.send_chunk_batch());
                    return responses;
                }
            } else {
                self.chunk_order_countdown -= 1;
            }
        }

        // Still send queued chunks even if no reorder happened
        self.send_chunk_batch()
    }

    /// Send a small batch of chunks from the load queue.
    ///
    /// Seuls les chunks déjà en mémoire partent ; les autres sont demandés aux workers
    /// (`ChunkCache::request_chunk`) et restent en tête de file, dans leur ordre, jusqu'à ce qu'ils soient
    /// prêts. La boucle principale n'attend donc jamais une génération (PMMP `Player::requestChunks`).
    pub(super) fn send_chunk_batch(&mut self) -> Vec<Vec<u8>> {
        let mut responses = Vec::new();
        let mut sent = 0;
        let queue_before = self.chunk_load_queue.len();
        let mut waiting = Vec::new();

        while sent < CHUNKS_PER_TICK && waiting.len() < MAX_CHUNK_REQUESTS_AHEAD {
            let Some((cx, cz)) = self.chunk_load_queue.pop_front() else {
                break;
            };
            if self.sent_chunks.contains(&(cx, cz)) {
                continue;
            }

            // Fast path : si le client utilise Zlib (le défaut wire), on partage
            // un batch pré-compressé par chunk via cached_zlib_batch. Tous les
            // joueurs qui chargent le même chunk évitent N compressions Zlib —
            // seul `prepare_for_send` (encryption per-player) s'applique.
            // Fallback : autres algos (Snappy/None, rares) → compression per-player.
            let conn_zlib = matches!(self.compression_algo, CompressionAlgorithm::Zlib);
            let mut refreshed = Vec::new();
            let ready = {
                let mut cache = self.chunk_cache.lock().unwrap();
                let (dx, dz) = (cx - self.last_chunk_x, cz - self.last_chunk_z);
                let priority = (dx * dx + dz * dz).unsigned_abs();
                if !cache.request_chunk(cx, cz, priority) {
                    None
                } else if self.config.sub_chunk_requests {
                    refreshed = refreshed_tiles(&mut cache, cx, cz);
                    let col = cache.get_chunk_mut(cx, cz);
                    Some(request_mode_chunk(col))
                } else if conn_zlib {
                    refreshed = refreshed_tiles(&mut cache, cx, cz);
                    let col = cache.get_chunk_mut(cx, cz);
                    Some(ReadyChunk::SharedZlib(
                        col.level_chunk_zlib_batch(self.current_dimension).to_vec(),
                    ))
                } else {
                    refreshed = refreshed_tiles(&mut cache, cx, cz);
                    let col = cache.get_chunk_mut(cx, cz);
                    Some(ReadyChunk::Payload {
                        sub_chunk_count: col.sub_chunk_count,
                        payload: col.get_network_payload().to_vec(),
                    })
                }
            };
            match ready {
                None => {
                    waiting.push((cx, cz));
                    continue;
                }
                // BUG phase7 corrigé : NE PAS appeler prepare_for_send ici.
                // Le main loop fait `conn.prepare_for_send(resp)` sur CHAQUE
                // élément retourné par `send_queued_chunks`. Encrypter ici
                // = double encryption → client rejette les chunks → bloqué
                // en "chargement du serveur". Bisect 9ff9455 vs c9d8bae a
                // localisé la régression sur 0023946 (phase7).
                Some(ReadyChunk::SharedZlib(raw_batch)) => responses.push(raw_batch),
                Some(ReadyChunk::Requested { limit, payload }) => {
                    let chunk_pkt = LevelChunk {
                        chunk_x: cx,
                        chunk_z: cz,
                        dimension_id: self.current_dimension,
                        sub_chunk_count: 0,
                        sub_chunk_limit: Some(limit),
                        cache_enabled: false,
                        payload,
                    };
                    responses.push(
                        self.encode_compressed_packet(packet_id::LEVEL_CHUNK, &chunk_pkt.encode()),
                    );
                }
                Some(ReadyChunk::Payload {
                    sub_chunk_count,
                    payload,
                }) => {
                    let chunk_pkt = LevelChunk {
                        chunk_x: cx,
                        chunk_z: cz,
                        dimension_id: self.current_dimension,
                        sub_chunk_count,
                        sub_chunk_limit: None,
                        cache_enabled: false,
                        payload,
                    };
                    responses.push(
                        self.encode_compressed_packet(packet_id::LEVEL_CHUNK, &chunk_pkt.encode()),
                    );
                }
            }
            for (pos, nbt) in refreshed {
                let mut writer = mc_rs_proto::io::ProtoWriter::with_capacity(nbt.len() + 12);
                writer.write_var_i32(pos[0]);
                writer.write_var_i32(pos[1]);
                writer.write_var_i32(pos[2]);
                writer.write_raw(&nbt);
                responses.push(
                    self.encode_compressed_packet(
                        packet_id::BLOCK_ACTOR_DATA,
                        &writer.into_bytes(),
                    ),
                );
            }
            self.sent_chunks.insert((cx, cz));
            self.chunks_streamed += 1;
            sent += 1;
        }
        // Les chunks en préparation reprennent leur place en tête de file (les plus proches d'abord).
        for chunk in waiting.into_iter().rev() {
            self.chunk_load_queue.push_front(chunk);
        }

        if sent > 0 {
            debug!(
                "[{}] send_chunk_batch: sent={}, queue_before={}, queue_after={}, sent_chunks_total={}, countdown={}",
                self.addr,
                sent,
                queue_before,
                self.chunk_load_queue.len(),
                self.sent_chunks.len(),
                self.chunk_order_countdown,
            );
        }

        responses
    }

    /// `SubChunkRequest`: the requested sub-chunks of columns in memory, in one `SubChunk` packet, as BDS 1.26.70.3
    /// answers the client after a `LevelChunk` in request mode (suite `connexion`: one answer per request, 24
    /// entries, blob cache off).
    pub(super) fn handle_sub_chunk_request(
        &mut self,
        reader: &mut mc_rs_proto::io::ProtoReader,
    ) -> Vec<Vec<u8>> {
        let request = match SubChunkRequest::decode(reader) {
            Ok(request) => request,
            Err(e) => {
                debug!("[{}] SubChunkRequest illisible : {e}", self.addr);
                return Vec::new();
            }
        };
        let bounds = crate::world::light::Bounds::for_dimension(self.current_dimension);
        let min_index = bounds.min_y >> 4;
        let count = bounds.sub_chunks() as i32;
        let mut heights: std::collections::HashMap<(i32, i32), ColumnHeights> = Default::default();
        let entries: Vec<SubChunkEntry> = {
            let cache = self.chunk_cache.lock().unwrap();
            let entries: Vec<SubChunkEntry> = request
                .offsets
                .iter()
                .map(|&offset| {
                    let error = |result| SubChunkEntry {
                        offset,
                        result,
                        payload: None,
                        height_map: SubChunkHeightMap::NoData,
                        render_height_map: None,
                    };
                    // shortcut: an outdated request from the previous dimension gets WrongDimension for each entry
                    // (dragonfly answers an empty list), not measured on BDS; to revisit with a harness that changes
                    // dimension while sub-chunks are being requested
                    if request.dimension != self.current_dimension {
                        return error(SubChunkResult::WrongDimension);
                    }
                    let cx = request.center[0] + i32::from(offset[0]);
                    let y = request.center[1] + i32::from(offset[1]);
                    let cz = request.center[2] + i32::from(offset[2]);
                    let index = y - min_index;
                    if !(0..count).contains(&index) {
                        return error(SubChunkResult::IndexOutOfBounds);
                    }
                    let Some(col) = cache.loaded_chunk(cx, cz) else {
                        return error(SubChunkResult::LevelChunkDoesntExist);
                    };
                    let column_heights = heights
                        .entry((cx, cz))
                        .or_insert_with(|| column_heights(col, bounds.min_y));
                    sub_chunk_entry(col, offset, index as usize, y, column_heights)
                })
                .collect();
            failures::report(self, &cache, &request, &entries);
            entries
        };
        let packet = SubChunk {
            dimension: request.dimension,
            center: request.center,
            entries,
        };
        vec![self.encode_compressed_packet(packet_id::SUB_CHUNK, &packet.encode())]
    }

    pub fn should_stream_chunks(&self) -> bool {
        matches!(
            self.state,
            ConnectionState::PreSpawn | ConnectionState::SpawnResponse | ConnectionState::InGame
        )
    }
}

/// `LevelChunk` of a column in sub-chunk request mode, as BDS 1.26.70.3 sends it (suite `connexion`): biomes and
/// the border byte, no sub-chunk and no block entity (they go with their sub-chunk), limit set to the number of
/// sub-chunks up to the highest non-empty one.
fn request_mode_chunk(col: &crate::world::chunk_cache::ChunkColumn) -> ReadyChunk {
    let limit = col
        .sub_chunks
        .iter()
        .rposition(|sub| !sub.is_empty())
        .map_or(0, |i| i + 1) as i32;
    let mut payload = Vec::with_capacity(col.biome_data.len() + 1);
    payload.extend_from_slice(&col.biome_data);
    payload.push(0);
    ReadyChunk::Requested { limit, payload }
}

/// Heights of a column's 256 block columns (index `z * 16 + x`), for the height maps of its sub-chunks.
struct ColumnHeights {
    /// One block above the highest block that stops direct sky light, the bottom of the world if there is none.
    /// BDS's height map skips the blocks that let light through: a column topped with short grass or a tall flower
    /// has the height of the block under it (suite `connexion`, 12 581 columns out of 63 744 where the top block is
    /// such a plant).
    light: [i32; 256],
    /// Same, through water: BDS's render height map stops on the floor under water, its height map on the surface
    /// (suite `connexion`, the 8 sub-chunks out of 300 where BDS sends a render height map of its own).
    // shortcut: only water is skipped, lava and the other liquids were not seen in a relevé; to revisit with a
    // harness over a lava lake
    render: [i32; 256],
}

fn column_heights(col: &crate::world::chunk_cache::ChunkColumn, min_y: i32) -> ColumnHeights {
    use crate::world::light::blocks_direct_sky_light;
    let water = crate::world::block_registry::BLOCKS.water;
    let flowing_water = crate::world::block_registry::BLOCKS.get("minecraft:flowing_water");
    let mut heights = ColumnHeights {
        light: [min_y; 256],
        render: [min_y; 256],
    };
    for x in 0..16 {
        for z in 0..16 {
            let mut light = None;
            'column: for (index, sub) in col.sub_chunks.iter().enumerate().rev() {
                for ly in (0..16).rev() {
                    let block = sub.get_block(x, ly, z);
                    if !blocks_direct_sky_light(block) {
                        continue;
                    }
                    let y = min_y + (index as i32) * 16 + ly as i32 + 1;
                    light.get_or_insert(y);
                    if block != water && block != flowing_water {
                        heights.render[(z << 4) | x] = y;
                        break 'column;
                    }
                }
            }
            heights.light[(z << 4) | x] = light.unwrap_or(min_y);
        }
    }
    heights
}

/// Height map of the sub-chunk at `y` (sub-chunk index): per block column, the height relative to the bottom of the
/// sub-chunk, 16 above it, -1 below it; "all too high" or "all too low" when every column is.
fn sub_chunk_height_map(heights: &[i32; 256], y: i32) -> SubChunkHeightMap {
    let base = y * 16;
    let mut rows = Box::new([[0i8; 16]; 16]);
    let (mut above, mut below) = (true, true);
    for z in 0..16 {
        for x in 0..16 {
            let relative = heights[(z << 4) | x] - base;
            rows[z][x] = if relative > 15 {
                below = false;
                16
            } else if relative < 0 {
                above = false;
                -1
            } else {
                above = false;
                below = false;
                relative as i8
            };
        }
    }
    if above {
        SubChunkHeightMap::AllTooHigh
    } else if below {
        SubChunkHeightMap::AllTooLow
    } else {
        SubChunkHeightMap::HasData(rows)
    }
}

/// One entry of a `SubChunk` answer: the serialized sub-chunk (format 9) followed by the network NBT of its block
/// entities, `SuccessAllAir` without data for an empty one, and its height map.
fn sub_chunk_entry(
    col: &crate::world::chunk_cache::ChunkColumn,
    offset: [i8; 3],
    index: usize,
    y: i32,
    heights: &ColumnHeights,
) -> SubChunkEntry {
    let height_map = sub_chunk_height_map(&heights.light, y);
    let render = sub_chunk_height_map(&heights.render, y);
    let render_height_map = (render != height_map).then_some(render);
    let sub = col.sub_chunks.get(index).filter(|sub| !sub.is_empty());
    let Some(sub) = sub else {
        return SubChunkEntry {
            offset,
            result: SubChunkResult::SuccessAllAir,
            payload: None,
            height_map,
            render_height_map,
        };
    };
    let mut payload = sub.serialize_indexed(y as i8);
    let tiles: Vec<_> = col
        .block_entities
        .iter()
        .filter(|be| be.position[1].div_euclid(16) == y)
        .cloned()
        .collect();
    if !tiles.is_empty() {
        payload.extend_from_slice(&crate::block_entities::serialize_network(&tiles));
    }
    SubChunkEntry {
        offset,
        result: SubChunkResult::Success,
        payload: Some(payload),
        height_map,
        render_height_map,
    }
}

/// Tuiles d'un chunk lu sur le disque à renvoyer après son premier envoi (`ChunkColumn::refresh_tiles`) : NBT
/// réseau de chacune, la liste est vidée. BDS les envoie un ou deux ticks après le `LevelChunk`, ici juste après.
// shortcut: renvoyées au seul joueur qui reçoit le chunk le premier, BDS les envoie à tous les joueurs proches ;
// à reprendre si un harnais à deux joueurs le relève.
fn refreshed_tiles(
    cache: &mut crate::world::chunk_cache::ChunkCache,
    cx: i32,
    cz: i32,
) -> Vec<([i32; 3], Vec<u8>)> {
    let col = cache.get_chunk_mut(cx, cz);
    let positions = std::mem::take(&mut col.refresh_tiles);
    positions
        .into_iter()
        .filter_map(|pos| {
            col.block_entities
                .iter()
                .find(|be| be.position == pos)
                .map(|be| (pos, be.network_nbt()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Heights as BDS 1.26.70.3 writes them (suite `connexion`): 16 above the sub-chunk, -1 below it, the height
    /// relative to its bottom otherwise.
    #[test]
    fn sub_chunk_height_map_follows_bds() {
        let mut heights = [70; 256];
        heights[1] = 80;
        // Sub-chunk 4 (y 64 to 79): 6 for most columns, 16 for the column that goes above it.
        let SubChunkHeightMap::HasData(rows) = sub_chunk_height_map(&heights, 4) else {
            panic!("height map with data expected");
        };
        assert_eq!(rows[0][0], 6);
        assert_eq!(rows[0][1], 16);
        // Sub-chunk 5 (y 80 to 95): -1 except the column that reaches its bottom.
        let SubChunkHeightMap::HasData(rows) = sub_chunk_height_map(&heights, 5) else {
            panic!("height map with data expected");
        };
        assert_eq!(rows[0][0], -1);
        assert_eq!(rows[0][1], 0);
        assert_eq!(
            sub_chunk_height_map(&heights, 3),
            SubChunkHeightMap::AllTooHigh
        );
        assert_eq!(
            sub_chunk_height_map(&heights, 6),
            SubChunkHeightMap::AllTooLow
        );
    }
}

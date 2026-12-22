//! Blocks written by /setblock, /fill and /clone.

use super::super::block_writes::{self, BlockGrid, Broken};
use super::*;
use crate::block::bed;

impl ExecutionContext<'_> {
    pub(super) fn set_blocks(
        &mut self,
        changes: &[([i32; 3], u32)],
        batch: bool,
        destroy: bool,
    ) -> u32 {
        // `flowing_water` and `flowing_lava`: BDS writes the still form, then lets it flow (`blocs-masse/techniques`).
        let (changes, flowing) = still_liquids(changes);
        let changes = changes.as_slice();
        // Écriture sous un seul verrou ; les envois suivent, verrou relâché.
        let drops = self.server_state.game_rules.bool("doTileDrops");
        let (writes, broken_drops, bed_entities, command_tiles) = {
            let Ok(mut cache) = self.chunk_cache.lock() else {
                return 0;
            };
            let requested = changes;
            let watered = changes_in_water(&mut cache, changes);
            let changes = watered.as_slice();
            let mut writes = {
                let mut grid = CacheGrid(&mut cache);
                block_writes::apply(&mut grid, changes, batch, destroy)
            };
            // A column that came out as air is sent even over air.
            if !batch && watered != requested && writes.entries.is_empty() {
                writes
                    .entries
                    .extend(watered.iter().map(|&(pos, id)| (pos, id, 3)));
            }
            for pos in &flowing {
                cache.block_updates.no_self_update.remove(pos);
            }
            // Drops des blocs cassés, lus dans leur tuile avant qu'elle parte (lit : un seul, de sa couleur ; BDS :
            // méta 14 pour un lit posé par commande).
            let mut rng = rand::thread_rng();
            let tool = crate::block_break::HeldTool::hand();
            let broken_drops: Vec<Vec<ItemStack>> = writes
                .broken
                .iter()
                .map(|b| {
                    if drops {
                        crate::block::tiles::drop_stacks(
                            cache.block_entity(b.pos),
                            b.previous,
                            &tool,
                            &mut rng,
                        )
                    } else {
                        Vec::new()
                    }
                })
                .collect();
            for &pos in &writes.removed_beds {
                cache.remove_block_entity(pos);
            }
            // Étagère et panneau posés par commande : tuile neuve, envoyée comme BDS (`on_command_set`).
            let scaffolding_steps = {
                let mut world = crate::block::world::BlockWorld::new(&mut cache);
                for &(pos, _) in changes {
                    crate::block::shelf::on_command_set(&mut world, pos);
                    crate::block::sign::on_command_set(&mut world, pos);
                    crate::block::jukebox::on_command_set(&mut world, pos);
                    if !batch {
                        crate::block::support::command_place_sound(&mut world, pos);
                    }
                }
                if batch {
                    crate::block::families::scaffolding::after_fill(&mut world, changes)
                } else {
                    Vec::new()
                }
            };
            // Le paquet d'un `/fill` porte l'état final de chaque bloc ; un échafaudage recalculé y est précédé de
            // ses états intermédiaires, aux drapeaux 3 (BDS 1.26.70.3, `blocs-restes/fill-echafaudage`).
            if !scaffolding_steps.is_empty() {
                let mut entries =
                    Vec::with_capacity(writes.entries.len() + scaffolding_steps.len());
                for &(pos, _, flags) in &writes.entries {
                    if let Some((_, states)) = scaffolding_steps.iter().find(|(p, _)| *p == pos) {
                        entries.extend(states.iter().map(|&state| (pos, state, 3)));
                    }
                    entries.push((pos, cache.get_block(pos[0], pos[1], pos[2]), flags));
                }
                writes.entries = entries;
            }
            if !batch {
                writes.entries = writes
                    .entries
                    .iter()
                    .flat_map(|&entry| {
                        let (pos, id, flags) = entry;
                        if flowing.contains(&pos) {
                            // BDS: flags 2, then 3 (`blocs-masse/techniques`).
                            return vec![(pos, id, 2), (pos, id, 3)];
                        }
                        let short = crate::block::state::short_name(id);
                        let twice = crate::block::support::command_sent_twice(short);
                        vec![(pos, id, flags); if twice { 2 } else { 1 }]
                    })
                    .collect();
            }
            // Autres blocs à tuile : la tuile neuve relevée sur BDS, avec l'UpdateBlock (`command_tiles`).
            let mut command_tiles = Vec::new();
            for &(pos, _) in changes {
                let id = cache.get_block(pos[0], pos[1], pos[2]);
                if let Some(tile) = crate::block::command_tiles::packets(pos, id) {
                    command_tiles.extend(tile.now);
                    cache.block_updates.effects.next_tick.extend(tile.next_tick);
                }
            }
            let bed_entities = place_beds(&mut cache, &writes.beds);
            (writes, broken_drops, bed_entities, command_tiles)
        };
        if writes.entries.is_empty() {
            return writes.changed;
        }
        self.drop_broken(&writes.broken, broken_drops);
        // Un UpdateBlock pour une seule écriture de `/setblock`, sinon un UpdateSubChunkBlocks par sous-chunk
        // (`/fill`, `/clone`, lit, bloc cassé puis posé), puis les block entities des lits posés.
        if batch || writes.entries.len() > 1 {
            self.pending_block_updates
                .extend(sub_chunk_updates(&writes.entries));
        } else {
            let (pos, block, flags) = writes.entries[0];
            let packet = mc_rs_proto::packets::world::UpdateBlock {
                position: pos,
                runtime_id: block,
                flags,
                layer: 0,
            };
            self.pending_block_updates
                .push((packet_id::UPDATE_BLOCK, packet.encode()));
        }
        self.pending_block_updates.extend(
            bed_entities
                .into_iter()
                .map(|(_, nbt)| (packet_id::BLOCK_ACTOR_DATA, nbt)),
        );
        self.pending_block_updates.extend(command_tiles);
        writes.changed
    }

    /// Particles and drops of the blocks a command broke.
    fn drop_broken(&mut self, broken_blocks: &[Broken], broken_drops: Vec<Vec<ItemStack>>) {
        for (broken, stacks) in broken_blocks.iter().zip(broken_drops) {
            let pos = broken.pos;
            let center = [
                pos[0] as f32 + 0.5,
                pos[1] as f32 + 0.5,
                pos[2] as f32 + 0.5,
            ];
            // LevelEvent ParticlesDestroyBlock (2001), donnée = bloc cassé.
            let particles =
                crate::world::tick::encode_level_event(2001, center, broken.previous as i32);
            self.broadcast_compressed(packet_id::LEVEL_EVENT, &particles);
            // Tête de lit cassée : le pied part avec ParticlesDestroyBlockNoSound (2021) à sa position entière ;
            // un pied cassé emporte la tête sans rien (relevés `destroy_again`, `destroy_foot`).
            if let Some((other, other_id)) = broken.other_half {
                if bed::is_head(broken.previous) {
                    let at = other.map(|v| v as f32);
                    let event = crate::world::tick::encode_level_event(2021, at, other_id as i32);
                    self.broadcast_compressed(packet_id::LEVEL_EVENT, &event);
                }
            }
            for stack in stacks {
                self.spawn_world_item_entity(PendingItemEntitySpawn::with_scatter(stack, center));
            }
        }
    }
}

/// Le monde de la commande, vu par `block_writes`.
struct CacheGrid<'c>(&'c mut ChunkCache);
impl BlockGrid for CacheGrid<'_> {
    fn get(&mut self, pos: [i32; 3]) -> u32 {
        self.0.get_block(pos[0], pos[1], pos[2])
    }
    fn set(&mut self, pos: [i32; 3], id: u32) {
        self.0.set_block(pos[0], pos[1], pos[2], id);
        if crate::block::families::bubble::is_column(id) {
            self.0.set_liquid(pos[0], pos[1], pos[2], BLOCKS.water);
        }
        // BDS ne met à jour que les voisins du bloc posé (`block::support`) ; un liquide posé ne coule
        // pas avant un changement de ses voisins.
        if crate::liquid_flow::Liquid::from_id(id).is_some() {
            self.0.block_updates.no_self_update.insert(pos);
        } else {
            self.0.block_updates.command_placed.insert(pos);
        }
    }
}

/// Block a command writes at a position.
type BlockChange = ([i32; 3], u32);

/// The changes with `flowing_water` and `flowing_lava` in their still form, and the positions that must flow.
fn still_liquids(changes: &[BlockChange]) -> (Vec<BlockChange>, Vec<[i32; 3]>) {
    let mut flowing = Vec::new();
    let still = changes
        .iter()
        .map(|&(pos, id)| match crate::liquid_flow::Liquid::from_id(id) {
            Some(liquid) if !liquid.still => {
                flowing.push(pos);
                let still = crate::liquid_flow::Liquid {
                    still: true,
                    ..liquid
                };
                (pos, still.id())
            }
            _ => (pos, id),
        })
        .collect();
    (still, flowing)
}

/// The changes with air instead of a bubble column where there is no water: BDS 1.26.70.3 only sends the air
/// (`blocs-masse/techniques`).
fn changes_in_water(cache: &mut ChunkCache, changes: &[BlockChange]) -> Vec<BlockChange> {
    let mut changes = changes.to_vec();
    for (pos, id) in &mut changes {
        if !crate::block::families::bubble::is_column(*id) {
            continue;
        }
        let [x, y, z] = *pos;
        let wet = [cache.get_block(x, y, z), cache.get_liquid(x, y, z)]
            .into_iter()
            .filter_map(crate::liquid_flow::Liquid::from_id)
            .any(|l| l.kind == crate::liquid_flow::Kind::Water && l.is_source());
        if !wet {
            *id = BLOCKS.air;
        }
    }
    changes
}

/// Block entities of the beds a command placed, with the packet of each one.
fn place_beds(cache: &mut ChunkCache, beds: &[[i32; 3]]) -> Vec<([i32; 3], Vec<u8>)> {
    // Lit posé par commande : block entity rouge sur chaque moitié (BDS).
    let mut bed_entities = Vec::new();
    for &pos in beds {
        if !bed::is_bed(cache.get_block(pos[0], pos[1], pos[2])) {
            continue;
        }
        cache.set_block_entity(bed::block_entity(pos, bed::DEFAULT_COLOR));
        if let Some(be) = cache.block_entity(pos) {
            // Tuile envoyée par BDS 1.26.70.3 au `/setblock` d'un lit : `BlockEntityVersion` à 0, sans
            // `isMovable` (`blocs-tuiles`).
            let mut tile = be.to_compound();
            tile.remove("isMovable");
            tile.insert("BlockEntityVersion".into(), mc_rs_nbt::NbtTag::Int(0));
            let mut nbt = Vec::new();
            mc_rs_nbt::write_nbt_network(&mut nbt, &mc_rs_nbt::NbtRoot::new("", tile));
            bed_entities.push((pos, block_actor_data(pos, &nbt)));
        }
    }
    if !bed_entities.is_empty() {
        // BDS renvoie au tick suivant les lits posés, en drapeaux 4, avec leurs block entities.
        let mut seen = std::collections::HashSet::new();
        let resend: Vec<_> = bed_entities
            .iter()
            .filter(|(pos, _)| seen.insert(*pos))
            .map(|(pos, nbt)| {
                let id = cache.get_block(pos[0], pos[1], pos[2]);
                ((*pos, id, 4), nbt.clone())
            })
            .collect();
        let entries: Vec<_> = resend.iter().map(|(e, _)| *e).collect();
        let packets = &mut cache.block_updates.effects.next_tick;
        packets.extend(sub_chunk_updates(&entries));
        packets.extend(
            resend
                .into_iter()
                .map(|(_, nbt)| (packet_id::BLOCK_ACTOR_DATA, nbt)),
        );
    }
    bed_entities
}

/// UpdateSubChunkBlocks des écritures, un par sous-chunk, dans l'ordre des écritures.
fn sub_chunk_updates(entries: &[([i32; 3], u32, u32)]) -> Vec<(u32, Vec<u8>)> {
    let mut groups: Vec<(
        [i32; 3],
        Vec<mc_rs_proto::packets::world::SubChunkBlockChange>,
    )> = Vec::new();
    for &(pos, block, flags) in entries {
        let origin = [pos[0] & !15, pos[1] & !15, pos[2] & !15];
        let change = mc_rs_proto::packets::world::SubChunkBlockChange {
            position: pos,
            runtime_id: block,
            flags,
            synced_entity_unique_id: mc_rs_proto::packets::world::NO_SYNCED_ENTITY,
            synced_type: 0,
        };
        match groups.iter_mut().find(|(o, _)| *o == origin) {
            Some((_, standard)) => standard.push(change),
            None => groups.push((origin, vec![change])),
        }
    }
    groups
        .into_iter()
        .map(|(origin, standard)| {
            let packet = mc_rs_proto::packets::world::UpdateSubChunkBlocks {
                sub_chunk_origin: origin,
                standard,
                extra: Vec::new(),
            };
            (packet_id::UPDATE_SUB_CHUNK_BLOCKS, packet.encode())
        })
        .collect()
}

/// Charge utile d'un BlockActorData : position en trois VarInt32 puis NBT réseau (comme
/// `BlockWorld::send_block_entity`).
fn block_actor_data(pos: [i32; 3], nbt: &[u8]) -> Vec<u8> {
    let mut writer = mc_rs_proto::io::ProtoWriter::with_capacity(nbt.len() + 12);
    writer.write_var_i32(pos[0]);
    writer.write_var_i32(pos[1]);
    writer.write_var_i32(pos[2]);
    writer.write_raw(nbt);
    writer.into_bytes()
}

//! Explosions applied to the world, the players and the mobs.

use super::*;

/// Applique l'explosion d'un mob (creeper) ou d'un cristal de l'End : détruit les blocs cassables
/// (broadcast UpdateBlock), inflige les dégâts radiaux aux joueurs (réutilise le
/// chemin combat) et retire le mob. Réutilise `explosion::Explosion`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_mob_explosion(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut ItemEntityManager,
    passive_entities: &mut crate::passive_entities::PassiveEntityManager,
    mob_entities: &mut crate::mob_entities::MobEntityManager,
    chunk_cache: &std::sync::Arc<std::sync::Mutex<ChunkCache>>,
    source: crate::explosion::ExplosionSource,
    attacker_runtime_id: u64,
    center: [f32; 3],
) {
    apply_explosion(
        connections,
        raknet,
        item_entities,
        passive_entities,
        mob_entities,
        chunk_cache,
        crate::explosion::Explosion::new(source, center),
        attacker_runtime_id,
    );
}

/// Blocs mis à l'air (UpdateBlock à chaque joueur de la dimension), puis objets lâchés : fin d'une explosion ou des
/// blocs cassés par un wither.
pub(crate) fn broadcast_destroyed_blocks(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut ItemEntityManager,
    dimension: i32,
    destroyed: &[[i32; 3]],
    drops: Vec<([f32; 3], mc_rs_proto::packets::player::ItemStack)>,
) {
    let air = crate::world::block_registry::BLOCKS.air;
    for b in destroyed {
        let payload = mc_rs_proto::packets::world::UpdateBlock {
            position: *b,
            runtime_id: air,
            flags: 3, // FLAG_NEIGHBORS | FLAG_NETWORK
            layer: 0,
        }
        .encode();
        for (addr, conn) in connections.iter_mut() {
            if conn.is_in_game() && conn.current_dimension == dimension {
                let pkt = conn.encode_compressed_packet(packet_id::UPDATE_BLOCK, &payload);
                let prep = conn.prepare_for_send(pkt);
                raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, true);
            }
        }
    }
    for (position, item) in drops {
        spawn_and_broadcast_item_entity(
            "explosion",
            connections,
            raknet,
            item_entities,
            PendingItemEntitySpawn::with_scatter(item, position).with_dimension(dimension),
        );
    }
}

/// Blocs cassés par un wither 20 ticks après un coup (`mob_wither::BlockBreak`) : tout bloc cassable de la zone,
/// chacun lâchant ses objets comme sous une explosion, sans regroupement (BDS 1.26.70.3 : 93 pierres cassées,
/// 93 objets). Rien si `mobGriefing` est faux.
pub(crate) fn apply_wither_block_breaks(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut ItemEntityManager,
    chunk_cache: &std::sync::Arc<std::sync::Mutex<ChunkCache>>,
    mob_griefing: bool,
    breaks: Vec<crate::mob_wither::BlockBreak>,
) {
    if !mob_griefing {
        return;
    }
    for area in breaks {
        let mut drops = Vec::new();
        let destroyed = {
            let Ok(mut cache) = chunk_cache.lock() else {
                return;
            };
            let mut blocks = Vec::new();
            for x in area.min[0]..=area.max[0] {
                for y in area.min[1]..=area.max[1] {
                    for z in area.min[2]..=area.max[2] {
                        if crate::explosion::breaks(cache.get_block(x, y, z)) {
                            blocks.push([x, y, z]);
                        }
                    }
                }
            }
            crate::explosion::destroy_blocks(&mut cache, &blocks, 1.0, false, &mut drops);
            blocks
        };
        broadcast_destroyed_blocks(
            connections,
            raknet,
            item_entities,
            area.dimension,
            &destroyed,
            drops,
        );
    }
}

/// Explosion `explosion` from the entity `attacker_runtime_id` (removed from the world if it is a mob): particle,
/// sound, blocks broken if `break_blocks`, damage to players.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_explosion(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut ItemEntityManager,
    passive_entities: &mut crate::passive_entities::PassiveEntityManager,
    mob_entities: &mut crate::mob_entities::MobEntityManager,
    chunk_cache: &std::sync::Arc<std::sync::Mutex<ChunkCache>>,
    explosion: crate::explosion::Explosion,
    attacker_runtime_id: u64,
) {
    use mc_rs_proto::packets::world::{LevelEvent, LevelSoundEvent};
    let source = explosion.source;
    let center = explosion.center;

    let dimension = chunk_cache.lock().map_or(0, |c| c.dimension());

    // 1) Compute the destroyed blocks and set them to air (under the lock, no network I/O).
    // mobGriefing rule: a creeper or wither explosion breaks no block.
    let griefing = explosion.break_blocks
        && (mob_entities.mob_griefing
            || !matches!(
                source,
                crate::explosion::ExplosionSource::Creeper
                    | crate::explosion::ExplosionSource::Wither
                    | crate::explosion::ExplosionSource::Ghast
            ));
    // Dropped items: one in `radius` per broken block (BDS 1.26.70.3, creeper: 9 items for 24 blocks;
    // harness `survie-regles/creeper-decroissance`).
    let mut drops = Vec::new();
    let destroyed: Vec<[i32; 3]> = if let (true, Ok(mut cache)) = (griefing, chunk_cache.lock()) {
        let mut result = explosion.compute_result(|x, y, z| {
            Some(crate::explosion::blast_resistance(cache.get_block(x, y, z)))
        });
        result
            .blocks_destroyed
            .retain(|b| crate::explosion::breaks(cache.get_block(b[0], b[1], b[2])));
        crate::explosion::destroy_blocks(
            &mut cache,
            &result.blocks_destroyed,
            1.0 / explosion.radius,
            true,
            &mut drops,
        );
        // Ghast fireball (`causes_fire`): fire on a third of the cells hit, where air rests on a
        // block (BDS 1.26.70.3, `volants-restes/ghast-tirs`: fire at ground level around the explosion).
        let mut w = crate::block::world::BlockWorld::new(&mut cache);
        for &pos in &result.fire_positions {
            crate::block::families::fire::set_fire(&mut w, pos);
        }
        result.blocks_destroyed
    } else {
        Vec::new()
    };

    // Audiovisual effects: particle and explosion sound (BedrockProtocol IDs). Particle data: the
    // power, measured on BDS 1.26.66.1 for the creeper (3, mobs_movement.json), the end crystal (6) and the
    // top of a spike rebuilt by the dragon respawn (5).
    let particle_data = explosion.radius as i32;
    let particle = LevelEvent {
        event_id: LevelEvent::PARTICLE_EXPLODE,
        position: center,
        event_data: particle_data,
    }
    .encode();
    broadcast_packet_dim(
        connections,
        raknet,
        dimension,
        packet_id::LEVEL_EVENT,
        &particle,
    );
    // Particles of the destroyed blocks (`LevelEventGeneric` 2026), which BDS 1.26.66.1 adds to every explosion
    // after the particle: centre, radius, then each destroyed block.
    // shortcut: blocks in mc-rs's computation order, not BDS's (different rolls), revisit with the exact port of
    // the explosion rays
    let blocks = mc_rs_proto::packets::world::LevelEventGeneric::block_explosion(
        center,
        explosion.radius,
        &destroyed,
    )
    .encode();
    broadcast_packet_dim(
        connections,
        raknet,
        dimension,
        packet_id::LEVEL_EVENT_GENERIC,
        &blocks,
    );
    let boom = LevelSoundEvent::world_sound(LevelSoundEvent::EXPLODE, center).encode();
    broadcast_packet_dim(
        connections,
        raknet,
        dimension,
        packet_id::LEVEL_SOUND_EVENT,
        &boom,
    );

    // 2) Broadcast UpdateBlock for each destroyed block, then the dropped items.
    broadcast_destroyed_blocks(
        connections,
        raknet,
        item_entities,
        dimension,
        &destroyed,
        drops,
    );

    // 3) Radial damage to the players of the dimension (knockback from the explosion centre). The end crystal hurts
    // like an exploding block: cause 10 without attacker, `death.attack.explosion.by.bed` (`dragon/cristal-frappe` on
    // BDS 1.26.70.3).
    if source == crate::explosion::ExplosionSource::EndCrystal {
        let hit = crate::block::entities::Hit {
            dimension,
            source_id: attacker_runtime_id,
            source_position: center,
            damage: crate::block::entities::Damage::Explosion {
                center,
                size: explosion.radius * 2.0,
                by_block: true,
            },
        };
        for conn in connections.values_mut() {
            if !conn.is_in_game() || conn.current_dimension != dimension {
                continue;
            }
            if let Some(damage) = explosion.bds_entity_damage(conn.feet_position()) {
                conn.apply_block_entity_hit(&hit, damage);
            }
        }
        return;
    }
    let targets: Vec<(u64, f32)> = connections
        .values()
        .filter(|c| c.is_in_game() && c.current_dimension == dimension)
        .filter_map(|c| {
            explosion
                .entity_damage(c.position)
                .map(|d| (c.entity_runtime_id, d))
        })
        .collect();
    for (rid, dmg) in targets {
        apply_mob_attack_to_player(
            connections,
            raknet,
            item_entities,
            passive_entities,
            mob_entities,
            attacker_runtime_id,
            center,
            rid,
            crate::event::entity::DamageCause::EntityExplosion,
            dmg,
            None,
            None,
        );
    }

    // 4) The creeper dies in its explosion: removal and RemoveEntity broadcast. An exploding wither stays, like the
    // ghast whose fireball explodes far from it.
    let stays = source == crate::explosion::ExplosionSource::Ghast
        || mob_entities
            .get(attacker_runtime_id)
            .is_some_and(|m| m.kind == crate::mob_entities::MobKind::Wither);
    let removed = if stays {
        None
    } else {
        mob_entities.remove(attacker_runtime_id)
    };
    if let Some(removed) = removed {
        let remove_bytes = removed.remove_packet();
        broadcast_entity_remove_culled(
            connections,
            raknet,
            removed.base.entity_unique_id,
            &remove_bytes,
        );
    }
}

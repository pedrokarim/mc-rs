//! World time, blocks, spawning and the dragon fight, once per tick.

use super::*;

impl Server {
    /// Day cycle, weather and beds.
    pub(super) fn tick_world_time(&mut self) {
        // World tick (day/night cycle, weather)
        let world_packets = self.world_state.tick();
        for wp in world_packets {
            match wp {
                WorldPacket::ClockSync(time, paused) => {
                    let time_bytes = crate::world_clock::sync_state(time, paused);
                    for (addr, conn) in self.connections.iter_mut() {
                        if conn.is_in_game() {
                            let pkt = conn.encode_compressed_packet(
                                packet_id::SYNC_WORLD_CLOCKS,
                                &time_bytes,
                            );
                            let prepared = conn.prepare_for_send(pkt);
                            self.raknet.send_to_session(
                                addr,
                                prepared,
                                Reliability::ReliableOrdered,
                                false,
                            );
                        }
                    }
                }
                WorldPacket::LevelEvent(event, data) => {
                    let payload = crate::world::tick::encode_level_event(event, [0.0; 3], data);
                    for (addr, conn) in self.connections.iter_mut() {
                        if conn.is_in_game() {
                            let pkt =
                                conn.encode_compressed_packet(packet_id::LEVEL_EVENT, &payload);
                            let prepared = conn.prepare_for_send(pkt);
                            self.raknet.send_to_session(
                                addr,
                                prepared,
                                Reliability::ReliableOrdered,
                                false,
                            );
                        }
                    }
                }
            }
        }

        // Lits : nuit sautée quand assez de joueurs dorment.
        self.sleep_clock.tick(
            &mut self.connections,
            &mut self.world_state,
            self.server_state
                .game_rules
                .int("playersSleepingPercentage"),
        );
    }

    /// Health, effects, hunger and environment damage of each player.
    pub(super) fn tick_players(&mut self) {
        for (addr, conn) in self.connections.iter_mut() {
            if !conn.is_in_game() {
                continue;
            }
            let mut packets = conn.tick_window_resends();
            packets.extend(conn.tick_game_state());
            for pkt in packets {
                let prepared = conn.prepare_for_send(pkt);
                self.raknet
                    .send_to_session(addr, prepared, Reliability::ReliableOrdered, false);
            }
        }
    }

    /// Scheduled updates, neighbours and random ticks of the blocks.
    pub(super) fn tick_blocks(&mut self) {
        let rules = crate::block::server::rules(
            &self.server_state.game_rules,
            self.world_state.time,
            &self.world_state,
            self.server_state.effective_difficulty(),
            self.config.server.view_distance,
            self.config.server.tick_distance(),
        );
        let players: Vec<(i32, i32, i32)> = self
            .connections
            .values()
            .filter(|c| c.is_in_game())
            .map(|c| {
                (
                    c.current_dimension,
                    (c.position[0].floor() as i32) >> 4,
                    (c.position[2].floor() as i32) >> 4,
                )
            })
            .collect();
        let entities = crate::block::server::entity_boxes(
            self.connections
                .values()
                .filter(|c| c.is_in_game())
                .map(|c| {
                    let p = c.position;
                    (c.current_dimension, [p[0], p[1] - 1.621, p[2]])
                }),
            self.mob_entities.all(),
            self.item_entities.all(),
            self.projectiles.positions(),
        );
        let tick_players: Vec<(i32, crate::block::world::TickPlayer)> = self
            .connections
            .values()
            .filter(|c| c.is_in_game())
            .map(|c| {
                (
                    c.current_dimension,
                    crate::block::world::TickPlayer {
                        runtime_id: c.entity_runtime_id,
                        unique_id: c.entity_unique_id,
                        eyes: c.position,
                        creative: c.gamemode == 1,
                        spectator: c.gamemode == 3,
                        omen: {
                            use crate::effects::EffectKind;
                            let effects = &c.player.effects;
                            if effects.has(EffectKind::TrialOmen) {
                                Some(crate::block::world::Omen::Trial)
                            } else {
                                effects.get(EffectKind::BadOmen).map(|e| {
                                    crate::block::world::Omen::Bad {
                                        amplifier: e.amplifier,
                                    }
                                })
                            }
                        },
                    },
                )
            })
            .collect();
        crate::block::server::tick(&self.worlds, &rules, &players, &tick_players, &entities);
    }

    /// Packets, orbs, mobs and explosions the blocks produced.
    pub(super) fn apply_block_effects(&mut self, world_gametick_fired: bool) {
        // Les explosions amorcent les wagonnets à TNT à portée (`tnt_minecart.rs`) et détruisent orbes et
        // objets au sol (`object_entities.rs`).
        let effects = send_block_effects(
            &self.worlds,
            &mut self.connections,
            &mut self.raknet,
            &mut self.item_entities,
            &mut self.projectiles,
            &mut self.block_entities,
            world_gametick_fired,
        );
        for (dimension, position, xp) in effects.orbs {
            spawn_and_broadcast_xp_orb(
                &mut self.connections,
                &mut self.raknet,
                &mut self.passive_entities,
                dimension,
                position,
                xp,
            );
        }
        for (dimension, position) in effects.notes {
            crate::entity_interact::allay::hear_note(&mut self.mob_entities, dimension, position);
        }
        for (dimension, position) in effects.silverfish {
            let mut world = crate::player::world::World {
                connections: &mut self.connections,
                raknet: &mut self.raknet,
                item_entities: &mut self.item_entities,
                passive_entities: &mut self.passive_entities,
                mob_entities: &mut self.mob_entities,
            };
            crate::effect_reactions::silverfish_from_block(&mut world, dimension, position);
        }
        for unique_id in effects.discarded_mobs {
            let runtime_id = self
                .mob_entities
                .all()
                .find(|m| m.base.entity_unique_id == unique_id)
                .map(|m| m.base.entity_runtime_id);
            if let Some(mob) = runtime_id.and_then(|id| self.mob_entities.remove(id)) {
                let remove = mob.remove_packet();
                broadcast_entity_packet_culled(
                    &mut self.connections,
                    &mut self.raknet,
                    unique_id,
                    packet_id::REMOVE_ACTOR,
                    &remove,
                );
            }
        }
        for r in effects.item_spawners {
            let (dimension, packets) = self.ominous_item_spawners.spawn(
                r.dimension,
                r.position,
                r.item,
                &mut rand::thread_rng(),
            );
            send_to_dimension(&mut self.connections, &mut self.raknet, dimension, &packets);
        }
        for request in effects.trial_mobs {
            let mut world = crate::player::world::World {
                connections: &mut self.connections,
                raknet: &mut self.raknet,
                item_entities: &mut self.item_entities,
                passive_entities: &mut self.passive_entities,
                mob_entities: &mut self.mob_entities,
            };
            crate::block::trial_spawner::mobs::spawn(
                &mut world,
                &self.worlds,
                request,
                self.server_state.effective_difficulty(),
            );
        }
        if world_gametick_fired {
            self.announce_lost_containers();
        }
        for (dimension, center, radius) in effects.explosions {
            self.tnt_minecarts.on_explosion(dimension, center, radius);
            crate::object_entities::blast(
                dimension,
                center,
                radius,
                &mut self.passive_entities,
                &mut self.item_entities,
                &mut self.connections,
                &mut self.raknet,
            );
        }
    }

    /// Lodestones and bundles that no longer exist.
    pub(super) fn announce_lost_containers(&mut self) {
        // Magnétites des boussoles liées disparues : `Destroy` à tous les joueurs (`position_tracking.rs`).
        let destroyed = self
            .worlds
            .position_tracking()
            .lock()
            .map(|mut tracking| tracking.check_destroyed(&self.worlds))
            .unwrap_or_default();
        for payload in destroyed {
            for (addr, conn) in self.connections.iter_mut() {
                if !conn.is_in_game() {
                    continue;
                }
                let packet = conn.encode_compressed_packet(
                    mc_rs_proto::packets::packet_id::POSITION_TRACKING_DB_SERVER_BROADCAST,
                    &payload,
                );
                let prepared = conn.prepare_for_send(packet);
                self.raknet
                    .send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
            }
        }
        // Sacs disparus : ContainerRegistryCleanup toutes les 300 ticks (`bundle.rs`).
        let held = self.connections.values().flat_map(|conn| {
            let inv = &conn.inventory;
            inv.slots
                .iter()
                .chain(&inv.armor)
                .chain([&inv.offhand, &inv.cursor])
                .chain(&inv.craft_grid)
                .chain(&inv.trade_input)
                .chain(&inv.window)
                .chain(&inv.station)
                .map(|wrapper| &wrapper.item)
                .chain(&inv.ender_chest)
        });
        let on_ground = self.item_entities.all().map(|entity| &entity.item);
        if let Some(payload) = crate::bundle::cleanup_tick(held.chain(on_ground)) {
            for (addr, conn) in self.connections.iter_mut() {
                if !conn.is_in_game() {
                    continue;
                }
                let packet = conn.encode_compressed_packet(
                    mc_rs_proto::packets::packet_id::CONTAINER_REGISTRY_CLEANUP,
                    &payload,
                );
                let prepared = conn.prepare_for_send(packet);
                self.raknet
                    .send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
            }
        }
    }

    /// Natural spawning, spawners, structures, loaded entities and /summon.
    pub(super) fn tick_spawning(&mut self) {
        // Spawner naturel mob — utilise spawn_rules_vanilla.
        // Tick par dimension active : chaque monde spawne ses propres mobs
        // (overworld toujours + toute dimension où se trouve un joueur).
        let mut rng = rand::thread_rng();
        let mob_spawning = self.server_state.game_rules.bool("doMobSpawning");
        let difficulty = self.server_state.effective_difficulty();
        let phantom_players = if mob_spawning && self.server_state.game_rules.bool("doInsomnia") {
            crate::mob_spawner::phantom::players(self.connections.values())
        } else {
            Vec::new()
        };
        for dim in active_dimensions(&self.connections) {
            if let (true, Ok(mut cache)) = (mob_spawning, self.worlds.get(dim).lock()) {
                crate::mob_spawner::tick(
                    &mut rng,
                    &self.registry,
                    &mut cache,
                    &mut self.mob_entities,
                    difficulty,
                    &mut self.world_state,
                    &self.server_state.command_state.mob_events,
                    &phantom_players,
                );
                // Spawners (block entities) : forteresse → blazes.
                crate::mob_spawner::tick_spawners(
                    &mut rng,
                    &self.registry,
                    &mut cache,
                    &mut self.mob_entities,
                    difficulty,
                );
            }
        }
        // Créatures des structures des chunks générés (`structure_mobs.rs`).
        for dim in active_dimensions(&self.connections) {
            if let Ok(mut cache) = self.worlds.get(dim).lock() {
                crate::structure_mobs::spawn_pending(
                    &mut cache,
                    &mut self.mob_entities,
                    difficulty,
                    mob_spawning,
                );
                let loaded = crate::entity_storage::spawn_loaded(
                    &mut cache,
                    &mut crate::entity_storage::Entities {
                        mobs: &mut self.mob_entities,
                        items: &mut self.item_entities,
                        passive: &mut self.passive_entities,
                        projectiles: &mut self.projectiles,
                        blocks: &mut self.block_entities,
                    },
                );
                for orb in loaded.orbs {
                    broadcast_xp_orb(
                        &mut self.connections,
                        &mut self.raknet,
                        &mut self.passive_entities,
                        orb,
                    );
                }
                for b in loaded.broadcasts {
                    send_to_dimension(
                        &mut self.connections,
                        &mut self.raknet,
                        b.dimension,
                        &b.packets,
                    );
                }
            }
        }

        crate::summon::spawn_pending(
            std::mem::take(&mut self.server_state.command_state.summons),
            &mut crate::summon::World {
                connections: &mut self.connections,
                raknet: &mut self.raknet,
                block_entities: &mut self.block_entities,
                dragon_fight: &mut self.dragon_fight,
                passive_entities: &mut self.passive_entities,
                projectiles: &mut self.projectiles,
                lightning: &mut self.lightning,
            },
        );
        self.lightning.tick(&mut crate::lightning::World {
            connections: &mut self.connections,
            raknet: &mut self.raknet,
            mob_entities: &mut self.mob_entities,
            item_entities: &mut self.item_entities,
            worlds: &self.worlds,
            difficulty,
        });
    }

    /// Ender dragon fight and the crystals of its spikes.
    pub(super) fn tick_dragon_fight(&mut self) {
        // Combat de l'ender dragon (`dragon_fight_manager.rs`).
        crate::dragon_fight_manager::place_requested_crystals(
            &mut self.connections,
            &self.mob_entities,
            &mut self.dragon_fight,
        );
        let end_has_players = self
            .connections
            .values()
            .any(|c| c.is_in_game() && c.current_dimension == 2);
        let dragon = self.dragon_fight.dragon_runtime_id().map(|rid| {
            self.mob_entities
                .all()
                .find(|m| m.base.entity_runtime_id == rid)
                .map(|m| m.base.position)
        });
        let mut effects = Vec::new();
        if let Ok(mut end) = self.worlds.get(2).lock() {
            effects = self.dragon_fight.tick(
                end_has_players,
                dragon.flatten(),
                &mut end,
                self.world_seed,
                self.server_state.game_rules.bool("doMobSpawning"),
            );
            if dragon.is_some_and(|p| p.is_none()) {
                effects.extend(self.dragon_fight.on_dragon_died(&mut end));
                info!("[dragon] dragon tué : portail de sortie rallumé");
            }
        }
        crate::dragon_fight_effects::apply(
            effects,
            &mut self.dragon_fight,
            &mut self.connections,
            &mut self.raknet,
            &mut self.item_entities,
            &mut self.passive_entities,
            &mut self.mob_entities,
            &|dimension| self.worlds.arc(dimension),
        );
        show_end_crystals(
            &mut self.connections,
            &mut self.raknet,
            self.dragon_fight.crystals(),
        );
    }
}

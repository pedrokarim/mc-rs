//! Chunks sent, items, orbs, movements, bosses and projectiles, once per tick.

use super::*;

impl Server {
    /// Queued chunks of each player.
    pub(super) fn send_chunks(&mut self, game_tick: bool) {
        for (addr, conn) in self.connections.iter_mut() {
            if game_tick && conn.should_stream_chunks() {
                let chunk_responses = conn.send_queued_chunks();
                for resp in chunk_responses {
                    let prepared = conn.prepare_for_send(resp);
                    self.raknet.send_to_session(
                        addr,
                        prepared,
                        Reliability::ReliableOrdered,
                        false,
                    );
                }
                // `/genbench` : relevé et barre d'action, juste après l'envoi des chunks du tick.
                for resp in crate::gen_bench::on_game_tick(*addr, conn) {
                    let prepared = conn.prepare_for_send(resp);
                    self.raknet.send_to_session(
                        addr,
                        prepared,
                        Reliability::ReliableOrdered,
                        false,
                    );
                }
            }
        }
        if game_tick {
            crate::gen_bench::end_if_player_left(&self.connections);
        }
    }

    /// Dropped items of each active dimension: movement, removal, pickup.
    pub(super) fn tick_items(&mut self) {
        // Items : chaque dimension active contre son propre monde.
        let mut item_tick_result = crate::item_entities::TickResult::default();
        for dim in active_dimensions(&self.connections) {
            let Ok(mut cache) = self.worlds.get(dim).lock() else {
                continue;
            };
            let mut result = self.item_entities.tick(&self.registry, &mut cache);
            drop(cache);
            for update in result.movement_updates.drain(..) {
                self.pending_moves.push(crate::entity_moves::PendingMove {
                    add_packet_id: packet_id::ADD_ITEM_ACTOR,
                    add_packet: update.add_packet,
                    move_packet: update.move_packet,
                    motion_packet: update.motion_packet,
                    entity_unique_id: update.entity_unique_id,
                    position: update.entity_position,
                    dimension: dim,
                });
            }
            item_tick_result.despawned.append(&mut result.despawned);
            item_tick_result.spawned.append(&mut result.spawned);
            item_tick_result
                .fire_changes
                .append(&mut result.fire_changes);
            item_tick_result
                .pickup_candidates
                .append(&mut result.pickup_candidates);
        }

        for entity in item_tick_result.despawned {
            let remove_bytes = entity.remove_packet();
            broadcast_entity_remove_culled(
                &mut self.connections,
                &mut self.raknet,
                entity.entity_unique_id,
                &remove_bytes,
            );
        }

        for entity in item_tick_result.spawned {
            broadcast_new_item_entity(
                "burnt bundle",
                &mut self.connections,
                &mut self.raknet,
                &entity,
            );
        }
        for (entity_unique_id, payload) in item_tick_result.fire_changes {
            broadcast_entity_packet_culled(
                &mut self.connections,
                &mut self.raknet,
                entity_unique_id,
                packet_id::SET_ACTOR_DATA,
                &payload,
            );
        }

        // BDS ramasse les objets d'un même tick dans l'ordre de leur création : neuf objets jetés puis
        // ramassés ensemble retrouvent leurs cases (suite `objets`, harnais `ramassage-*`).
        item_tick_result
            .pickup_candidates
            .sort_by_key(|pickup| pickup.entity_runtime_id);
        for pickup in item_tick_result.pickup_candidates {
            self.pick_up_item(pickup);
        }
    }

    /// One item picked up by a player.
    pub(super) fn pick_up_item(&mut self, pickup: crate::item_entities::PickupCandidate) {
        let Some(entity) = self
            .item_entities
            .all()
            .find(|entity| entity.entity_runtime_id == pickup.entity_runtime_id)
            .cloned()
        else {
            return;
        };

        let collected = if let Some(conn) = self.connections.get_mut(&pickup.player_addr) {
            // PMMP `Inventory::addItem()` via le manager — déclenche
            // le listener (track + pending_sync) pour chaque slot
            // modifié. Le sync wire est ensuite émis par
            // `tick_inventory_flush()`.
            let added = conn.pick_up_item(entity.item.clone());
            if added {
                let sync_pkts: Vec<Vec<u8>> = conn
                    .tick_inventory_flush()
                    .into_iter()
                    .map(|p| conn.prepare_for_send(p))
                    .collect();
                Some((conn.entity_runtime_id, sync_pkts))
            } else {
                None
            }
        } else {
            None
        };

        let Some((collector_runtime_id, sync_packets)) = collected else {
            return;
        };

        let Some(removed_entity) = self.item_entities.remove(pickup.entity_runtime_id) else {
            return;
        };

        info!(
            "[{}] Picked up item entity {} (item_id={})",
            pickup.player_addr, removed_entity.entity_runtime_id, removed_entity.item.id,
        );

        for packet in sync_packets {
            self.raknet.send_to_session(
                &pickup.player_addr,
                packet,
                Reliability::ReliableOrdered,
                true,
            );
        }

        let take_bytes = TakeItemActor {
            item_actor_runtime_id: removed_entity.entity_runtime_id,
            taker_actor_runtime_id: collector_runtime_id,
        }
        .encode();
        let remove_bytes = removed_entity.remove_packet();

        // Culling : seuls les joueurs qui voyaient l'item entity
        // doivent recevoir TakeItemActor + Remove. Pour les autres,
        // l'entity_id leur est inconnu, donc le client ignorerait
        // ces paquets (ou pire, génèrerait un warning).
        for (addr, conn) in self.connections.iter_mut() {
            if !conn.is_in_game() {
                continue;
            }
            if !conn
                .visible_entities
                .remove(&removed_entity.entity_unique_id)
            {
                continue;
            }
            let take_pkt = conn.encode_compressed_packet(packet_id::TAKE_ITEM_ACTOR, &take_bytes);
            let take_prepared = conn.prepare_for_send(take_pkt);
            self.raknet
                .send_to_session(addr, take_prepared, Reliability::ReliableOrdered, true);

            let remove_pkt = conn.encode_compressed_packet(packet_id::REMOVE_ACTOR, &remove_bytes);
            let remove_prepared = conn.prepare_for_send(remove_pkt);
            self.raknet
                .send_to_session(addr, remove_prepared, Reliability::ReliableOrdered, true);
        }
    }

    /// Experience orbs: attraction, expiry and pickup.
    pub(super) fn tick_xp_orbs(&mut self) {
        // --- Tick des orbes d'XP : attraction vers le joueur proche,
        // ramassage (→ XP crédité), expiration. Tick serveur (100 TPS). ---
        let orb_players: Vec<(u64, i32, [f32; 3])> = self
            .connections
            .values()
            .filter(|c| c.is_in_game())
            .map(|c| (c.entity_runtime_id, c.current_dimension, c.position))
            .collect();
        let find_closest = |pos: [f32; 3], dim: i32| -> Option<(u64, f32, [f32; 3])> {
            orb_players
                .iter()
                .filter(|(_, pdim, _)| *pdim == dim)
                .map(|(rid, _, ppos)| {
                    let dx = ppos[0] - pos[0];
                    let dy = ppos[1] - pos[1];
                    let dz = ppos[2] - pos[2];
                    (*rid, (dx * dx + dy * dy + dz * dz).sqrt(), *ppos)
                })
                .filter(|(_, d, _)| *d <= crate::passive_entities::XP_ORB_ATTRACT_RANGE)
                .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        };
        let is_solid = |dim: i32, [x, y, z]: [i32; 3]| {
            self.worlds.get(dim).lock().is_ok_and(|cache| {
                cache.peek_block(x, y, z).is_some_and(|id| {
                    crate::block::physics::support(id, crate::block::facing::Facing::Up).is_full()
                })
            })
        };
        let burns = |dim: i32, [x, y, z]: [i32; 3]| {
            self.worlds.get(dim).lock().is_ok_and(|cache| {
                cache
                    .peek_block(x, y, z)
                    .is_some_and(|id| crate::item_entities::burning::block_heat(id) > 0)
            })
        };
        let orb_tick = self
            .passive_entities
            .tick_xp_orbs(find_closest, is_solid, burns);
        // Mouvements (attraction) → MoveActorAbsolute aux joueurs qui la voient.
        for (uid, _pos, move_pkt) in orb_tick.movements {
            for (addr, conn) in self.connections.iter_mut() {
                if conn.is_in_game() && conn.visible_entities.contains(&uid) {
                    let pkt =
                        conn.encode_compressed_packet(packet_id::MOVE_ACTOR_ABSOLUTE, &move_pkt);
                    let prep = conn.prepare_for_send(pkt);
                    self.raknet
                        .send_to_session(addr, prep, Reliability::ReliableOrdered, false);
                }
            }
        }
        // Expirations → RemoveActor.
        for (uid, remove_pkt) in orb_tick.despawns {
            broadcast_entity_remove_culled(
                &mut self.connections,
                &mut self.raknet,
                uid,
                &remove_pkt,
            );
        }
        // Ramassages → RemoveActor + crédit XP au joueur (les attributs
        // XP désynchronisés partent au prochain `tick_game_state`).
        for (player_rid, xp, uid, remove_pkt) in orb_tick.pickups {
            broadcast_entity_remove_culled(
                &mut self.connections,
                &mut self.raknet,
                uid,
                &remove_pkt,
            );
            if let Some(conn) = self
                .connections
                .values_mut()
                .find(|c| c.entity_runtime_id == player_rid)
            {
                conn.pick_up_experience_orb(xp);
            }
        }
    }

    /// Hearts, leashes, mounts, villagers and raids.
    pub(super) fn tick_entity_interactions(&mut self, world_gametick_fired: bool) {
        // Règles de jeu lues par les mobs : butin et dégâts au terrain.
        self.mob_entities.mob_loot = self.server_state.game_rules.bool("doMobLoot");
        self.mob_entities.entity_drops = self.server_state.game_rules.bool("doEntityDrops");
        self.mob_entities.mob_griefing = self.server_state.game_rules.bool("mobGriefing");
        // Spike crystals still standing: the dragon takes its outer ring and its odds from them.
        self.mob_entities.end_crystals = self
            .dragon_fight
            .crystals()
            .iter()
            .filter(|c| c.spike.is_some() && c.dimension == 2)
            .count() as u32;
        // Interactions avec les entités : cœurs, laisses, montures, villageois.
        crate::entity_interact::tick(&mut crate::entity_interact::Ctx {
            connections: &mut self.connections,
            raknet: &mut self.raknet,
            mobs: &mut self.mob_entities,
            items: &mut self.item_entities,
            passive: &mut self.passive_entities,
            server_state: &self.server_state,
        });
        // Présages et raids des villages (`crate::raid::raids`), au rythme du jeu.
        if world_gametick_fired {
            self.world_state.raids.tick(
                &mut crate::entity_interact::Ctx {
                    connections: &mut self.connections,
                    raknet: &mut self.raknet,
                    mobs: &mut self.mob_entities,
                    items: &mut self.item_entities,
                    passive: &mut self.passive_entities,
                    server_state: &self.server_state,
                },
                &mut self.projectiles,
                &self.worlds,
            );
        }
    }

    /// Movements of the mobs and items, once per game tick.
    pub(super) fn send_entity_moves(&mut self) {
        let alive: std::collections::HashSet<i64> = self
            .mob_entities
            .all()
            .map(|m| m.base.entity_unique_id)
            .chain(self.item_entities.all().map(|i| i.entity_unique_id))
            .collect();
        for m in self.pending_moves.take(|id| alive.contains(&id)) {
            broadcast_entity_movement_culled(
                &mut self.connections,
                &mut self.raknet,
                &m.add_packet,
                m.add_packet_id,
                EntityMovementPackets {
                    movement: (packet_id::MOVE_ACTOR_ABSOLUTE, &m.move_packet),
                    motion: Some(&m.motion_packet),
                },
                m.entity_unique_id,
                m.position,
                m.dimension,
            );
        }
    }

    /// TNT and hopper minecarts.
    pub(super) fn tick_minecarts(&mut self) {
        // Mèche et chute des wagonnets à TNT, après le mouvement des mobs (`tnt_minecart.rs`).
        self.tnt_minecarts.tick(&mut crate::tnt_minecart::World {
            connections: &mut self.connections,
            raknet: &mut self.raknet,
            mob_entities: &mut self.mob_entities,
            worlds: &self.worlds,
        });
        for (dimension, center, radius) in self.tnt_minecarts.take_blasts() {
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
        // Objets au sol aspirés par les wagonnets à entonnoir (`hopper_minecart.rs`).
        crate::hopper_minecart::tick(&mut crate::hopper_minecart::World {
            connections: &mut self.connections,
            raknet: &mut self.raknet,
            mob_entities: &mut self.mob_entities,
            item_entities: &mut self.item_entities,
            worlds: &self.worlds,
        });
    }

    /// Boss bars shown and hidden.
    pub(super) fn sync_boss_bars(&mut self) {
        // Pas de son d'ambiance envoyé par le serveur : chez BDS 1.26.66.1 (33 captures), le client le
        // joue seul d'après les métadonnées 108 à 110 de l'AddActor.

        // Barres de boss : SHOW (porte la santé) aux joueurs de la dimension de chaque boss vivant,
        // HIDE à ceux qui la voyaient et ne sont plus avec lui (boss disparu ou joueur parti).
        // BDS 1.26.70.3 renvoie le SHOW du wither toutes les secondes (harnais `wither`), et pendant son
        // animation de mort avec une vie nulle.
        // shortcut: cadence et titre de la barre du dragon non relevés (ceux du wither appliqués) ; à mesurer avec un harnais du combat contre le dragon.
        let period =
            crate::mob_wither::BOSS_BAR_PERIOD * crate::tick_clock::SERVER_TICKS_PER_GAME_TICK;
        let resend = self.server_tick.is_multiple_of(period);
        let mut bosses: Vec<(i64, i32, Vec<u8>)> = self
            .mob_entities
            .all()
            .filter(|m| m.kind.is_boss())
            .map(|m| {
                let hp = (m.health() / m.max_health().max(1.0)).clamp(0.0, 1.0);
                let show = crate::visuals::boss_show(
                    m.base.entity_unique_id,
                    m.kind.boss_bar_title(),
                    hp,
                    m.kind.boss_bar_color(),
                );
                (m.base.entity_unique_id, m.base.dimension, show)
            })
            .collect();
        bosses.extend(
            self.mob_entities
                .dying_withers()
                .map(|(unique, dimension)| {
                    let kind = crate::mob_entities::MobKind::Wither;
                    let show = crate::visuals::boss_show(
                        unique,
                        kind.boss_bar_title(),
                        0.0,
                        kind.boss_bar_color(),
                    );
                    (unique, dimension, show)
                }),
        );
        let mut current: std::collections::HashSet<(SocketAddr, i64)> =
            std::collections::HashSet::new();
        for (addr, conn) in self.connections.iter_mut() {
            if !conn.is_in_game() {
                continue;
            }
            for (uid, dim, show) in &bosses {
                if *dim != conn.current_dimension {
                    continue;
                }
                current.insert((*addr, *uid));
                if !resend && self.shown_bosses.contains(&(*addr, *uid)) {
                    continue;
                }
                let pkt = conn.encode_compressed_packet(packet_id::BOSS_EVENT, show);
                let prep = conn.prepare_for_send(pkt);
                self.raknet
                    .send_to_session(addr, prep, Reliability::ReliableOrdered, false);
            }
        }
        // Boss disparu (mort, retiré) : pas de HIDE, BDS 1.26.70.3 n'en envoie pas (harnais `wither`).
        for (addr, uid) in self
            .shown_bosses
            .difference(&current)
            .filter(|(_, uid)| bosses.iter().any(|(boss, _, _)| boss == uid))
        {
            if let Some(conn) = self.connections.get_mut(addr) {
                let bytes = crate::visuals::boss_hide(*uid);
                let pkt = conn.encode_compressed_packet(packet_id::BOSS_EVENT, &bytes);
                let prep = conn.prepare_for_send(pkt);
                self.raknet
                    .send_to_session(addr, prep, Reliability::ReliableOrdered, false);
            }
        }
        self.shown_bosses = current;
    }

    /// Projectiles, then the requests of the players and the non-living entities.
    pub(super) fn tick_projectiles(&mut self, game_tick: bool) {
        if game_tick {
            let (broadcasts, releases) = self.ominous_item_spawners.tick();
            for (dimension, packets) in broadcasts {
                send_to_dimension(&mut self.connections, &mut self.raknet, dimension, &packets);
            }
            for r in releases {
                use crate::ominous_item_spawner::Released;
                match crate::ominous_item_spawner::release(r, &mut rand::thread_rng()) {
                    Released::Projectile(p) => self.projectiles.summon(*p),
                    Released::Item(spawn, sound) => {
                        let dimension = spawn.dimension;
                        spawn_and_broadcast_item_entity(
                            "ominous_item_spawner",
                            &mut self.connections,
                            &mut self.raknet,
                            &mut self.item_entities,
                            spawn,
                        );
                        send_to_dimension(
                            &mut self.connections,
                            &mut self.raknet,
                            dimension,
                            &[sound],
                        );
                    }
                }
            }
        }
        let mut world = crate::player::world::World {
            connections: &mut self.connections,
            raknet: &mut self.raknet,
            item_entities: &mut self.item_entities,
            passive_entities: &mut self.passive_entities,
            mob_entities: &mut self.mob_entities,
        };
        self.projectiles.tick(
            &self.worlds,
            &mut world,
            &self.world_state,
            &mut self.lightning,
        );
        world.flush();
        for (dimension, explosion, owner) in self.projectiles.take_charge_explosions() {
            apply_explosion(
                &mut self.connections,
                &mut self.raknet,
                &mut self.item_entities,
                &mut self.passive_entities,
                &mut self.mob_entities,
                &self.worlds.arc(dimension),
                explosion,
                owner.unwrap_or(u64::MAX),
            );
        }
        let mut world = crate::player::world::World {
            connections: &mut self.connections,
            raknet: &mut self.raknet,
            item_entities: &mut self.item_entities,
            passive_entities: &mut self.passive_entities,
            mob_entities: &mut self.mob_entities,
        };
        if game_tick {
            crate::effect_reactions::apply_pending(&mut world, &self.worlds);
        }
        // Entités non vivantes : demandes des commandes, puis la liste que leurs sélecteurs liront
        // (`object_entities.rs`).
        let mut objects = crate::object_entities::Stores {
            block_entities: &mut self.block_entities,
            dragon_fight: &mut self.dragon_fight,
            passive_entities: &mut self.passive_entities,
            projectiles: &mut self.projectiles,
            lightning: &mut self.lightning,
            ominous_item_spawners: &mut self.ominous_item_spawners,
        };
        objects.apply(
            std::mem::take(&mut self.server_state.command_state.object_actions),
            &mut self.connections,
            &mut self.raknet,
            &mut self.tnt_minecarts,
        );
        self.server_state.command_state.objects =
            objects.snapshot(&self.server_state.command_state.summons);
    }
}

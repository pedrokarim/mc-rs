//! Events of the RakNet sessions: packets received, disconnections.

use super::*;

impl Server {
    /// Handles the pending events of every session.
    pub(super) fn process_peer_events(&mut self) {
        let addrs: Vec<SocketAddr> = self.peers.keys().copied().collect();
        for addr in addrs {
            let (pending_events, receiver_disconnected) = {
                let Some(peer) = self.peers.get_mut(&addr) else {
                    continue;
                };
                let mut pending_events = Vec::new();
                let receiver_disconnected = loop {
                    match peer.event_rx.try_recv() {
                        Ok(event) => pending_events.push(event),
                        Err(tokio::sync::mpsc::error::TryRecvError::Empty) => break false,
                        Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => break true,
                    }
                };
                (pending_events, receiver_disconnected)
            };

            for event in pending_events {
                match event {
                    SessionEvent::Connected => {
                        info!("[{}] RakNet session fully connected", addr);
                    }
                    SessionEvent::Packet(data) => {
                        // Un lot est traité par segments : chaque commande s'exécute avant les paquets qui la suivent
                        // (`Connection::handle_deferred_packets`).
                        let mut first_segment = true;
                        loop {
                            // Extract data from connection (scoped borrow)
                            let (
                                responses,
                                entered_pre_spawn,
                                broadcasts,
                                join_info,
                                pending_commands,
                                pending_console_commands,
                                item_spawns,
                                xp_drops,
                                pending_entity_attacks,
                            ) = {
                                let Some(conn) = self.connections.get_mut(&addr) else {
                                    break;
                                };
                                let was_in_game = conn.is_in_game();
                                let was_pre_spawn = conn.is_pre_spawn();
                                // Statut d'opérateur dès que le nom est connu : les capacités envoyées avant
                                // l'apparition (UpdateAbilities) en dépendent.
                                if !was_in_game {
                                    if let Some(name) = conn.display_name.as_deref() {
                                        conn.is_op = self.server_state.joins_as_op(name);
                                    }
                                }

                                let responses = if std::mem::take(&mut first_segment) {
                                    conn.handle_raw_batch(&data)
                                } else {
                                    conn.handle_deferred_packets()
                                };
                                let responses: Vec<Vec<u8>> = responses
                                    .into_iter()
                                    .map(|r| conn.prepare_for_send(r))
                                    .collect();

                                let entered_pre_spawn = !was_pre_spawn && conn.is_pre_spawn();
                                let join_info = if !was_in_game && conn.is_in_game() {
                                    Some((
                                        conn.display_name.clone().unwrap_or_default(),
                                        conn.uuid.map(|u| *u.as_bytes()).unwrap_or([0u8; 16]),
                                        conn.xuid.clone().unwrap_or_default(),
                                        conn.entity_runtime_id,
                                        conn.position,
                                    ))
                                } else {
                                    None
                                };

                                self.registry.update_position(
                                    &addr,
                                    conn.position,
                                    conn.pitch,
                                    conn.yaw,
                                    conn.head_yaw,
                                );
                                self.registry.set_dimension(&addr, conn.current_dimension);

                                let broadcasts = conn.take_broadcasts();
                                let pending_commands = conn.take_pending_commands();
                                let pending_console_commands = conn.take_pending_console_commands();
                                // Objets et orbes nés des actions du joueur : dans SA dimension.
                                let dim = conn.current_dimension;
                                let item_spawns: Vec<PendingItemEntitySpawn> =
                                    std::mem::take(&mut conn.pending_item_spawns)
                                        .into_iter()
                                        .map(|s| s.with_dimension(dim))
                                        .collect();
                                let xp_drops: Vec<(i32, [f32; 3], u32)> =
                                    std::mem::take(&mut conn.pending_xp_drops)
                                        .into_iter()
                                        .map(|(p, xp)| (dim, p, xp))
                                        .collect();
                                let pending_entity_attacks = conn.take_pending_entity_attacks();

                                (
                                    responses,
                                    entered_pre_spawn,
                                    broadcasts,
                                    join_info,
                                    pending_commands,
                                    pending_console_commands,
                                    item_spawns,
                                    xp_drops,
                                    pending_entity_attacks,
                                )
                            };
                            // Borrow of conn dropped here

                            // Send responses to this player
                            for response in responses {
                                self.raknet.send_to_session(
                                    &addr,
                                    response,
                                    Reliability::ReliableOrdered,
                                    true,
                                );
                            }
                            // Commandes disponibles, à la suite des paquets d'avant l'apparition.
                            if entered_pre_spawn {
                                ExecutionContext::new(
                                    CommandSource::Console,
                                    &self.command_system,
                                    &mut self.connections,
                                    &mut self.peers,
                                    &mut self.raknet,
                                    &mut self.registry,
                                    &mut self.item_entities,
                                    &mut self.mob_entities,
                                    &mut self.world_state,
                                    &mut self.server_state,
                                    &self.chunk_cache,
                                    &mut self.should_stop,
                                )
                                .sync_available_commands_for_addr(addr);
                                // Puis, comme BDS, la recherche du point d'apparition et le son d'apparition.
                                if let Some(connection) = self.connections.get_mut(&addr) {
                                    for packet in connection.prepared_after_commands_packets() {
                                        self.raknet.send_to_session(
                                            &addr,
                                            packet,
                                            Reliability::ReliableOrdered,
                                            true,
                                        );
                                    }
                                }
                            }

                            // If player just joined, broadcast to others
                            if let Some((name, uuid, xuid, runtime_id, position)) = join_info {
                                let unique_id = crate::player_registry::unique_id_of(runtime_id);
                                let player_gamemode =
                                    self.connections.get(&addr).map(|c| c.gamemode).unwrap_or(0);
                                let is_op = self.server_state.joins_as_op(&name);
                                if let Some(connection) = self.connections.get_mut(&addr) {
                                    connection.is_op = is_op;
                                }
                                self.registry.players.insert(
                                    addr,
                                    crate::player_registry::PlayerInfo {
                                        addr,
                                        name: name.clone(),
                                        uuid,
                                        xuid: xuid.clone(),
                                        runtime_id,
                                        unique_id,
                                        position,
                                        pitch: 0.0,
                                        yaw: 0.0,
                                        head_yaw: 0.0,
                                        gamemode: player_gamemode,
                                        dimension: self
                                            .connections
                                            .get(&addr)
                                            .map(|c| c.current_dimension)
                                            .unwrap_or(0),
                                    },
                                );

                                // Liste des joueurs dans les deux sens ; les entités suivent au prochain tick de jeu
                                // (`player/presence.rs`).
                                crate::player::presence::on_join(
                                    &mut self.connections,
                                    &mut self.raknet,
                                    addr,
                                );

                                info!(
                                    "[{}] {} joined the game (runtime_id={}, unique_id={})",
                                    addr, name, runtime_id, unique_id
                                );

                                // PMMP `PlayerJoinEvent`. Fire pour les plugins.
                                if let Ok(mut ev_mgr) = self.event_manager.lock() {
                                    let mut ev = crate::event::player::PlayerJoinEvent {
                                        player_addr: addr,
                                        display_name: name.clone(),
                                        xuid: xuid.clone(),
                                        entity_runtime_id: runtime_id,
                                        position,
                                        gamemode: player_gamemode,
                                        join_message: format!("{} joined the game", name),
                                    };
                                    ev_mgr.call(&mut ev);
                                }
                                // PMMP `Player::onPostJoin` : message d'arrivée à tous, comme BDS.
                                let joined = mc_rs_proto::packets::combat::text_translation(
                                    "§e%multiplayer.player.joined",
                                    std::slice::from_ref(&name),
                                );
                                broadcast_packet_all(
                                    &mut self.connections,
                                    &mut self.raknet,
                                    packet_id::TEXT,
                                    &joined,
                                );

                                // Au join : envoyer Add seulement pour les entités
                                // dans le rayon de vue du nouveau joueur. Le scan
                                // périodique gérera l'entrée des autres entités si le
                                // joueur se déplace.
                                if let Some(joined_conn) = self.connections.get_mut(&addr) {
                                    for entity in self.item_entities.all() {
                                        if !entity_culling::is_within_view_for(
                                            joined_conn,
                                            entity.position,
                                        ) {
                                            continue;
                                        }
                                        joined_conn
                                            .visible_entities
                                            .insert(entity.entity_unique_id);
                                        let pkt = joined_conn.encode_compressed_packet(
                                            packet_id::ADD_ITEM_ACTOR,
                                            &entity.add_actor_packet(),
                                        );
                                        let prepared = joined_conn.prepare_for_send(pkt);
                                        self.raknet.send_to_session(
                                            &addr,
                                            prepared,
                                            Reliability::ReliableOrdered,
                                            true,
                                        );
                                    }
                                    for entity in self.mob_entities.all() {
                                        if !entity_culling::is_within_view_for(
                                            joined_conn,
                                            entity.base.position,
                                        ) {
                                            continue;
                                        }
                                        joined_conn
                                            .visible_entities
                                            .insert(entity.base.entity_unique_id);
                                        let pkt = joined_conn.encode_compressed_packet(
                                            packet_id::ADD_ACTOR,
                                            &entity.add_actor_packet(),
                                        );
                                        let prepared = joined_conn.prepare_for_send(pkt);
                                        self.raknet.send_to_session(
                                            &addr,
                                            prepared,
                                            Reliability::ReliableOrdered,
                                            true,
                                        );
                                    }
                                }

                                // Les autres joueurs voient le nouveau nom dans leurs commandes ; le nouveau
                                // a reçu sa liste à la fin des paquets d'avant l'apparition.
                                ExecutionContext::new(
                                    CommandSource::Console,
                                    &self.command_system,
                                    &mut self.connections,
                                    &mut self.peers,
                                    &mut self.raknet,
                                    &mut self.registry,
                                    &mut self.item_entities,
                                    &mut self.mob_entities,
                                    &mut self.world_state,
                                    &mut self.server_state,
                                    &self.chunk_cache,
                                    &mut self.should_stop,
                                )
                                .sync_available_commands_for_others(addr);
                            }

                            // Broadcast packets to all OTHER connections.
                            // Multi-packet batching : tous les broadcasts du tick d'un même
                            // joueur source sont coalescés en UN seul batch par algo, puis
                            // prepare_for_send (encryption per-player) à chaque destinataire.
                            // Pré-calcule les batches Zlib/Snappy/None à la demande.
                            // Culling par distance : si le joueur source est hors du rayon de
                            // vue d'un destinataire, on saute tous les broadcasts de ce tick
                            // (move/set_actor_data/block break sont liés à sa position).
                            let source_pos = self.connections.get(&addr).map(|c| c.position);
                            if !broadcasts.is_empty() {
                                let mut batch_zlib: Option<Vec<u8>> = None;
                                let mut batch_snappy: Option<Vec<u8>> = None;
                                let mut batch_none: Option<Vec<u8>> = None;
                                let build_batch =
                                    |algo: mc_rs_proto::batch::CompressionAlgorithm| {
                                        let pkts: Vec<Vec<u8>> = broadcasts
                                            .iter()
                                            .map(|(id, payload)| {
                                                crate::connection::dump_outgoing_packet(
                                                    *id, payload,
                                                );
                                                mc_rs_proto::codec::encode_packet(*id, payload)
                                            })
                                            .collect();
                                        let batch_payload =
                                            mc_rs_proto::batch::encode_batch(&pkts, algo, 1);
                                        let mut result =
                                            Vec::with_capacity(1 + batch_payload.len());
                                        result.push(0xFE);
                                        result.extend_from_slice(&batch_payload);
                                        result
                                    };
                                for (other_addr, other_conn) in self.connections.iter_mut() {
                                    // Une connexion encore en login n'a pas négocié la compression : un
                                    // lot de jeu lui ferait échouer la connexion.
                                    if *other_addr == addr || !other_conn.is_in_game() {
                                        continue;
                                    }
                                    if let Some(spos) = source_pos {
                                        let radius = entity_culling::entity_view_radius_blocks(
                                            other_conn.view_distance,
                                        );
                                        if entity_culling::dist_sq_xz(spos, other_conn.position)
                                            > radius * radius
                                        {
                                            continue;
                                        }
                                    }
                                    let shared = match other_conn.compression_algo {
                                        mc_rs_proto::batch::CompressionAlgorithm::Zlib => {
                                            batch_zlib
                                                .get_or_insert_with(|| {
                                                    build_batch(
                                                mc_rs_proto::batch::CompressionAlgorithm::Zlib,
                                            )
                                                })
                                                .clone()
                                        }
                                        mc_rs_proto::batch::CompressionAlgorithm::Snappy => {
                                            batch_snappy
                                                .get_or_insert_with(|| {
                                                    build_batch(
                                            mc_rs_proto::batch::CompressionAlgorithm::Snappy,
                                        )
                                                })
                                                .clone()
                                        }
                                        mc_rs_proto::batch::CompressionAlgorithm::None => {
                                            batch_none
                                                .get_or_insert_with(|| {
                                                    build_batch(
                                                mc_rs_proto::batch::CompressionAlgorithm::None,
                                            )
                                                })
                                                .clone()
                                        }
                                    };
                                    let prepared = other_conn.prepare_for_send(shared);
                                    self.raknet.send_to_session(
                                        other_addr,
                                        prepared,
                                        Reliability::ReliableOrdered,
                                        true,
                                    );
                                }
                            }

                            for command in pending_commands {
                                // Monde de la dimension du joueur : un /fill lancé dans le Nether y change les blocs, comme BDS.
                                let Some(player_cache) = self
                                    .connections
                                    .get(&addr)
                                    .map(|c| Arc::clone(&c.chunk_cache))
                                else {
                                    break;
                                };
                                dispatch_command_line(
                                    CommandSource::Player(addr),
                                    &command.line,
                                    command.origin.as_ref(),
                                    command.quiet,
                                    &self.command_system,
                                    &mut self.connections,
                                    &mut self.peers,
                                    &mut self.raknet,
                                    &mut self.registry,
                                    &mut self.item_entities,
                                    &mut self.mob_entities,
                                    &mut self.world_state,
                                    &mut self.server_state,
                                    &player_cache,
                                    &mut self.should_stop,
                                );
                            }

                            // Emote relayée aux autres joueurs de la dimension (`connection/requests.rs`).
                            // shortcut: tous les joueurs de la dimension, pas seulement ceux qui voient l'émetteur ; à
                            // restreindre quand un harnais mesure deux joueurs éloignés
                            let emote = self
                                .connections
                                .get_mut(&addr)
                                .and_then(|c| c.take_emote().map(|e| (e, c.current_dimension)));
                            if let Some((emote, dimension)) = emote {
                                let payload = emote.encode();
                                for (other, conn) in self.connections.iter_mut() {
                                    if *other != addr
                                        && conn.is_in_game()
                                        && conn.current_dimension == dimension
                                    {
                                        let packet = conn
                                            .encode_compressed_packet(packet_id::EMOTE, &payload);
                                        let prepared = conn.prepare_for_send(packet);
                                        self.raknet.send_to_session(
                                            other,
                                            prepared,
                                            Reliability::ReliableOrdered,
                                            true,
                                        );
                                    }
                                }
                            }

                            // Entité choisie (ActorPickRequest) et permissions demandées (RequestPermissions), qui
                            // ont besoin des entités et des autres joueurs (`connection/requests.rs`).
                            let (actor_pick, permission_requests, sender_is_op) = self
                                .connections
                                .get_mut(&addr)
                                .map_or((None, Vec::new(), false), |c| {
                                    (c.take_actor_pick(), c.take_permission_requests(), c.is_op)
                                });
                            if let Some(unique) = actor_pick {
                                let kind = self
                                    .mob_entities
                                    .find_by_unique(unique)
                                    .map(|mob| mob.base.actor_type.clone());
                                if let (Some(kind), Some(connection)) =
                                    (kind, self.connections.get_mut(&addr))
                                {
                                    for packet in connection.pick_entity_item(&kind) {
                                        self.raknet.send_to_session(
                                            &addr,
                                            packet,
                                            Reliability::ReliableOrdered,
                                            true,
                                        );
                                    }
                                }
                            }
                            let mut pending_console_commands = pending_console_commands;
                            // Seul un opérateur change les permissions d'un joueur.
                            for request in permission_requests.into_iter().filter(|_| sender_is_op)
                            {
                                let target = self
                                    .connections
                                    .values()
                                    .find(|c| c.entity_unique_id == request.target_unique_id)
                                    .and_then(|c| c.display_name.clone());
                                if let Some(command) = target.and_then(|name| {
                                    crate::connection::requests::permission_command(
                                        request.permission_level,
                                        &name,
                                    )
                                }) {
                                    pending_console_commands.push(command);
                                }
                            }

                            // Commandes `as: console` des menus Menu Forge, et permissions demandées.
                            for command in pending_console_commands {
                                dispatch_command_line(
                                    CommandSource::Console,
                                    &command,
                                    None,
                                    false,
                                    &self.command_system,
                                    &mut self.connections,
                                    &mut self.peers,
                                    &mut self.raknet,
                                    &mut self.registry,
                                    &mut self.item_entities,
                                    &mut self.mob_entities,
                                    &mut self.world_state,
                                    &mut self.server_state,
                                    &self.chunk_cache,
                                    &mut self.should_stop,
                                );
                            }

                            let log_context = addr.to_string();
                            for spawn in item_spawns {
                                spawn_and_broadcast_item_entity(
                                    &log_context,
                                    &mut self.connections,
                                    &mut self.raknet,
                                    &mut self.item_entities,
                                    spawn,
                                );
                            }

                            // XP des blocs cassés : PMMP `World::dropExperience`, une orbe par part de
                            // `ExperienceOrb::splitIntoOrbSizes`.
                            for (dimension, position, xp) in xp_drops {
                                for size in crate::passive_entities::split_into_orb_sizes(xp) {
                                    spawn_and_broadcast_xp_orb(
                                        &mut self.connections,
                                        &mut self.raknet,
                                        &mut self.passive_entities,
                                        dimension,
                                        position,
                                        size,
                                    );
                                }
                            }

                            // BDS 1.26.66.1 renvoie tout l'inventaire (fenêtres 0, 120, 124 et 119) au tick qui suit
                            // chaque coup porté, poing compris, touché ou non, usure de l'arme comprise
                            // (`armor_window.json`, `armor.json`). PMMP ne le fait pas.
                            let resync_inventory =
                                pending_entity_attacks.iter().any(|a| a.action_type == 1);
                            for attack in pending_entity_attacks {
                                const ACTION_ATTACK: u32 = 1;
                                if attack.action_type != ACTION_ATTACK {
                                    continue;
                                }
                                // Bateau, wagonnet, porte-armure : abîmés ou cassés par `entity_interact`.
                                if crate::entity_interact::on_attack(
                                    &mut crate::entity_interact::Ctx {
                                        connections: &mut self.connections,
                                        raknet: &mut self.raknet,
                                        mobs: &mut self.mob_entities,
                                        items: &mut self.item_entities,
                                        passive: &mut self.passive_entities,
                                        server_state: &self.server_state,
                                    },
                                    addr,
                                    attack.target_runtime_id,
                                ) {
                                    continue;
                                }

                                // Coup sur un autre joueur : `Player::attackEntity` (`player/world.rs`).
                                let target_is_player =
                                    self.connections.iter().any(|(other_addr, c)| {
                                        *other_addr != addr
                                            && c.entity_runtime_id == attack.target_runtime_id
                                            && c.is_in_game()
                                    });
                                if target_is_player {
                                    crate::player::world::World {
                                        connections: &mut self.connections,
                                        raknet: &mut self.raknet,
                                        item_entities: &mut self.item_entities,
                                        passive_entities: &mut self.passive_entities,
                                        mob_entities: &mut self.mob_entities,
                                    }
                                    .player_attack_entity(addr, attack.target_runtime_id);
                                    continue;
                                }

                                // Cristal de l'End : un coup le détruit (`destroy_end_crystal`), dans le monde du joueur qui
                                // le frappe, celui où il le voit.
                                let is_crystal =
                                    self.dragon_fight.is_crystal(attack.target_runtime_id);
                                if let Some(world) =
                                    self.connections.get(&addr).map(|c| c.chunk_cache.clone())
                                {
                                    let end = self.dragon_fight.end_world();
                                    let worlds = move |dimension: i32| {
                                        if dimension == 2 {
                                            end.clone()
                                        } else {
                                            world.clone()
                                        }
                                    };
                                    if is_crystal
                                        && crate::dragon_fight_effects::destroy_end_crystal(
                                            attack.target_runtime_id,
                                            &mut self.dragon_fight,
                                            &mut self.connections,
                                            &mut self.raknet,
                                            &mut self.item_entities,
                                            &mut self.passive_entities,
                                            &mut self.mob_entities,
                                            &worlds,
                                        )
                                    {
                                        continue;
                                    }
                                }
                                // Cristal indestructible (pilier refait pendant la réapparition du dragon).
                                if is_crystal {
                                    continue;
                                }

                                // Coup sur un mob : `Player::attackEntity` (`player/world.rs`).
                                crate::player::world::World {
                                    connections: &mut self.connections,
                                    raknet: &mut self.raknet,
                                    item_entities: &mut self.item_entities,
                                    passive_entities: &mut self.passive_entities,
                                    mob_entities: &mut self.mob_entities,
                                }
                                .player_attack_entity(addr, attack.target_runtime_id);
                            }
                            if resync_inventory {
                                if let Some(conn) = self.connections.get_mut(&addr) {
                                    conn.inventory_manager.request_sync_all();
                                }
                            }

                            // Clics droits, survol, montures, poses d'objets, commerce.
                            crate::entity_interact::process_player(
                                &mut crate::entity_interact::Ctx {
                                    connections: &mut self.connections,
                                    raknet: &mut self.raknet,
                                    mobs: &mut self.mob_entities,
                                    items: &mut self.item_entities,
                                    passive: &mut self.passive_entities,
                                    server_state: &self.server_state,
                                },
                                addr,
                            );
                            if !self
                                .connections
                                .get(&addr)
                                .is_some_and(Connection::has_deferred_packets)
                            {
                                break;
                            }
                        }
                    }
                    SessionEvent::Disconnected => {
                        // Descend de sa monture, lâche ses laisses, ferme son commerce.
                        crate::entity_interact::on_player_leave(
                            &mut crate::entity_interact::Ctx {
                                connections: &mut self.connections,
                                raknet: &mut self.raknet,
                                mobs: &mut self.mob_entities,
                                items: &mut self.item_entities,
                                passive: &mut self.passive_entities,
                                server_state: &self.server_state,
                            },
                            addr,
                        );
                        // Save player data before removing
                        if let Some(conn) = self.connections.get_mut(&addr) {
                            // `Player::onPostDisconnect` : le lit est libéré, la fenêtre fermée (cases d'un poste
                            // rendues avant la sauvegarde).
                            conn.stop_sleep();
                            conn.close_current_window(&mut Vec::new());
                            conn.release_sign();
                            if let Some(ref key) = conn.save_key {
                                let save_data = conn.save_data();
                                if let Err(e) = player_data::save_player(
                                    &crate::config::world_dir(&self.server_state.world_name),
                                    key,
                                    &save_data,
                                ) {
                                    warn!("Failed to save player data: {}", e);
                                }
                            }
                        }

                        // Entité et entrée de liste retirées tout de suite chez les autres (`player/presence.rs`).
                        crate::player::presence::on_leave(
                            &mut self.connections,
                            &mut self.raknet,
                            addr,
                        );
                        let mut left_name = None;
                        if let Some(player_info) = self.registry.remove(&addr) {
                            info!("[{}] {} left the game", addr, player_info.name);
                            left_name = Some(player_info.name.clone());

                            // PMMP `PlayerQuitEvent` pour les plugins.
                            if let Ok(mut ev_mgr) = self.event_manager.lock() {
                                let mut ev = crate::event::player::PlayerQuitEvent {
                                    player_addr: addr,
                                    display_name: player_info.name.clone(),
                                    xuid: player_info.xuid.clone(),
                                    entity_runtime_id: player_info.runtime_id,
                                    quit_message: format!("{} left the game", player_info.name),
                                    quit_reason: "Client Disconnect".to_string(),
                                };
                                ev_mgr.call(&mut ev);
                            }

                            let mut command_runtime = ExecutionContext::new(
                                CommandSource::Console,
                                &self.command_system,
                                &mut self.connections,
                                &mut self.peers,
                                &mut self.raknet,
                                &mut self.registry,
                                &mut self.item_entities,
                                &mut self.mob_entities,
                                &mut self.world_state,
                                &mut self.server_state,
                                &self.chunk_cache,
                                &mut self.should_stop,
                            );
                            command_runtime.sync_available_commands_for_all();
                        } else {
                            info!("[{}] Disconnected", addr);
                        }

                        if let Some(conn) = self.connections.remove(&addr) {
                            conn.leave_roster();
                        }
                        self.peers.remove(&addr);
                        // PMMP `Player::onPostDisconnect` : message de départ aux joueurs restants.
                        if let Some(name) = left_name {
                            let left = mc_rs_proto::packets::combat::text_translation(
                                "§e%multiplayer.player.left",
                                &[name],
                            );
                            broadcast_packet_all(
                                &mut self.connections,
                                &mut self.raknet,
                                packet_id::TEXT,
                                &left,
                            );
                        }
                        break;
                    }
                }
            }

            if receiver_disconnected && self.peers.contains_key(&addr) {
                crate::player::presence::on_leave(&mut self.connections, &mut self.raknet, addr);
                if let Some(player_info) = self.registry.remove(&addr) {
                    info!("[{}] {} connection lost", addr, player_info.name);
                }
                if let Some(conn) = self.connections.get_mut(&addr) {
                    conn.stop_sleep();
                    conn.close_current_window(&mut Vec::new());
                }
                if let Some(conn) = self.connections.remove(&addr) {
                    conn.leave_roster();
                }
                self.peers.remove(&addr);
            }
        }
    }
}

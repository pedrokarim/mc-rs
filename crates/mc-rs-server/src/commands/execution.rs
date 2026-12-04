//! Contexte d'exécution réel : accès aux connexions, au monde et à l'état du serveur.

use super::*;

/// Position cible (position des yeux) lors d'un changement de dimension.
/// OW↔Nether applique le ratio 1:8 (cf. `dimensions::nether_portal_coordinate`) ;
/// vers l'End → plateforme. Y choisis pour atterrir sur le sol placeholder (DIM-D) ;
/// affinés quand les vrais générateurs/portails arriveront (DIM-E→H).
pub(super) fn dimension_target_position(from: i32, to: i32, pos: [f32; 3]) -> [f32; 3] {
    match (from, to) {
        (0, 1) => [pos[0] / 8.0, 3.0, pos[2] / 8.0],
        (1, 0) => [pos[0] * 8.0, 100.0, pos[2] * 8.0],
        (_, 2) => [8.5, 3.0, 8.5],
        (2, _) => [pos[0], 100.0, pos[2]],
        _ => [pos[0], 3.0, pos[2]],
    }
}

pub struct ExecutionContext<'a> {
    pub source: CommandSource,
    pub command_system: &'a ServerCommandSystem,
    pub connections: &'a mut HashMap<SocketAddr, Connection>,
    pub peers: &'a mut HashMap<SocketAddr, RakNetPeer>,
    pub raknet: &'a mut RakNetServer,
    pub registry: &'a mut PlayerRegistry,
    pub item_entities: &'a mut ItemEntityManager,
    pub mob_entities: &'a mut MobEntityManager,
    pub world_state: &'a mut WorldState,
    pub server_state: &'a mut ServerState,
    pub plugin_manager: &'a Arc<Mutex<PluginManager>>,
    pub chunk_cache: &'a Arc<Mutex<ChunkCache>>,
    pub should_stop: &'a mut bool,
    /// Buffer de capture pour RCON : `send_feedback`/`broadcast_chat`/`broadcast_action`
    /// y poussent leur message au lieu d'utiliser le réseau quand
    /// `source == CommandSource::Rcon`. Vide pour les autres sources.
    pub rcon_output: Vec<String>,
}

impl ExecutionContext<'_> {
    #[allow(clippy::too_many_arguments)]
    pub fn new<'a>(
        source: CommandSource,
        command_system: &'a ServerCommandSystem,
        connections: &'a mut HashMap<SocketAddr, Connection>,
        peers: &'a mut HashMap<SocketAddr, RakNetPeer>,
        raknet: &'a mut RakNetServer,
        registry: &'a mut PlayerRegistry,
        item_entities: &'a mut ItemEntityManager,
        mob_entities: &'a mut MobEntityManager,
        world_state: &'a mut WorldState,
        server_state: &'a mut ServerState,
        plugin_manager: &'a Arc<Mutex<PluginManager>>,
        chunk_cache: &'a Arc<Mutex<ChunkCache>>,
        should_stop: &'a mut bool,
    ) -> ExecutionContext<'a> {
        ExecutionContext {
            source,
            command_system,
            connections,
            peers,
            raknet,
            registry,
            item_entities,
            mob_entities,
            world_state,
            server_state,
            plugin_manager,
            chunk_cache,
            should_stop,
            rcon_output: Vec::new(),
        }
    }

    /// Remet la réponse d'une commande à son origine : `CommandOutput` pour un joueur (origine de la
    /// requête renvoyée telle quelle, type `alloutput`, comme BDS), journal pour la console, tampon
    /// pour RCON.
    pub fn deliver_output(
        &mut self,
        source: CommandSource,
        request: Option<&CommandOrigin>,
        out: super::CommandOutputBuffer,
    ) {
        match source {
            CommandSource::Player(addr) => {
                if out.lines.is_empty() {
                    return;
                }
                let feedback = !matches!(
                    self.gamerule_get("sendcommandfeedback"),
                    Some(crate::game_rules::GameRuleValue::Bool(false))
                );
                if !feedback && !out.has_error() {
                    return;
                }
                let origin = request.cloned().unwrap_or_else(|| CommandOrigin {
                    player_unique_id: self
                        .connections
                        .get(&addr)
                        .map(|c| c.entity_runtime_id as i64)
                        .unwrap_or(0),
                    ..CommandOrigin::player()
                });
                let packet = mc_rs_proto::packets::commands::CommandOutput {
                    origin,
                    output_type: "alloutput".to_string(),
                    success_count: out.success_count,
                    messages: out
                        .lines
                        .into_iter()
                        .map(
                            |line| mc_rs_proto::packets::commands::CommandOutputMessage {
                                message: line.message,
                                success: line.success,
                                parameters: line.params,
                            },
                        )
                        .collect(),
                    data_set: None,
                };
                self.send_compressed(addr, packet_id::COMMAND_OUTPUT, &packet.encode());
            }
            CommandSource::Console => {
                for line in out.lines {
                    let text = super::lang::render(&line.message, &line.params);
                    if line.success {
                        info!("{text}");
                    } else {
                        tracing::warn!("{text}");
                    }
                }
            }
            CommandSource::Rcon => {
                for line in out.lines {
                    self.rcon_output
                        .push(super::lang::render(&line.message, &line.params));
                }
            }
        }
    }

    /// Diffuse les changements du tableau des scores et le sauvegarde.
    pub fn flush_world_changes(&mut self) {
        for packet in self.server_state.scoreboard.take_packets() {
            self.broadcast_compressed(packet.id, &packet.payload);
        }
        let world_dir = crate::config::world_dir(&self.server_state.world_name);
        if let Err(error) = self.server_state.scoreboard.save_if_dirty(&world_dir) {
            tracing::warn!("scoreboard.json non écrit : {error}");
        }
    }

    fn source_addr(&self) -> Option<SocketAddr> {
        match self.source {
            CommandSource::Player(addr) => Some(addr),
            CommandSource::Console | CommandSource::Rcon => None,
        }
    }

    fn online_player_names(&self) -> Vec<String> {
        let mut values = self
            .connections
            .values()
            .filter(|connection| connection.is_in_game())
            .filter_map(|connection| connection.display_name.clone())
            .collect::<Vec<_>>();
        values.sort();
        values.dedup();
        values
    }

    fn permission_state(&self) -> PermissionState {
        let is_op = match self.source {
            CommandSource::Player(addr) => self
                .connections
                .get(&addr)
                .map(|connection| connection.is_op)
                .unwrap_or(false),
            CommandSource::Console | CommandSource::Rcon => true,
        };
        PermissionState {
            explicit: HashMap::new(),
            is_op,
        }
    }

    fn send_prepared(&mut self, addr: SocketAddr, packet: Vec<u8>) {
        if let Some(connection) = self.connections.get_mut(&addr) {
            let prepared = connection.prepare_for_send(packet);
            self.raknet
                .send_to_session(&addr, prepared, Reliability::ReliableOrdered, true);
        }
    }

    fn send_compressed(&mut self, addr: SocketAddr, packet_id: u32, payload: &[u8]) {
        if let Some(connection) = self.connections.get_mut(&addr) {
            let packet = connection.encode_compressed_packet(packet_id, payload);
            let prepared = connection.prepare_for_send(packet);
            self.raknet
                .send_to_session(&addr, prepared, Reliability::ReliableOrdered, true);
        }
    }

    fn broadcast_compressed(&mut self, packet_id: u32, payload: &[u8]) {
        let addrs = self
            .connections
            .iter()
            .filter_map(|(addr, connection)| connection.is_in_game().then_some(*addr))
            .collect::<Vec<_>>();

        for addr in addrs {
            self.send_compressed(addr, packet_id, payload);
        }
    }

    fn spawn_world_item_entity(&mut self, spawn: PendingItemEntitySpawn) {
        let entity = self.item_entities.spawn(spawn);
        let add_bytes = entity.add_actor_packet();
        // Culling : seuls les joueurs proches reçoivent l'Add ; les autres
        // entreront dans la vue via le scan périodique si le joueur s'en
        // approche.
        let entity_uid = entity.entity_unique_id;
        let entity_pos = entity.position;
        let targets: Vec<std::net::SocketAddr> = self
            .connections
            .iter_mut()
            .filter_map(|(addr, conn)| {
                if !conn.is_in_game() {
                    return None;
                }
                if !crate::entity_culling::is_within_view_for(conn, entity_pos) {
                    return None;
                }
                conn.visible_entities.insert(entity_uid);
                Some(*addr)
            })
            .collect();
        for addr in targets {
            self.send_compressed(addr, packet_id::ADD_ITEM_ACTOR, &add_bytes);
        }
    }

    fn update_connection_permissions(&mut self, name: &str) {
        let normalized = normalize_name(name);
        for connection in self.connections.values_mut() {
            let should_be_op = connection
                .display_name
                .as_deref()
                .is_some_and(|display_name| normalize_name(display_name) == normalized)
                && self.server_state.is_op(name);
            if should_be_op {
                connection.is_op = true;
            } else if connection
                .display_name
                .as_deref()
                .is_some_and(|display_name| normalize_name(display_name) == normalized)
            {
                connection.is_op = false;
            }
        }
    }

    fn sync_available_commands_for_addr(&mut self, addr: SocketAddr) {
        let Some(is_op) = self.connections.get(&addr).map(|c| c.is_op) else {
            return;
        };
        let viewer = ViewerContext {
            addr,
            permissions: &self.command_system.permissions,
            connections: self.connections,
        };
        let extras = self.command_system.map.definitions().filter(|definition| {
            definition.permissions.is_empty()
                || definition
                    .permissions
                    .iter()
                    .any(|permission| viewer.sender_has_permission(permission))
        });
        let soft = AvailableSoftEnums {
            viewer: &viewer,
            server_state: self.server_state,
            mob_entities: self.mob_entities,
        };
        let packet = super::catalog::build_packet(is_op, extras, &soft).encode();
        self.send_compressed(addr, packet_id::AVAILABLE_COMMANDS, &packet);
    }
}

/// Valeurs des énumérations dynamiques envoyées à un joueur.
struct AvailableSoftEnums<'a> {
    viewer: &'a ViewerContext<'a>,
    server_state: &'a ServerState,
    mob_entities: &'a MobEntityManager,
}

impl super::catalog::SoftEnumValues for AvailableSoftEnums<'_> {
    fn values(&self, name: &str) -> Option<Vec<String>> {
        match name {
            "ScoreboardObjectives" => Some(
                self.server_state
                    .scoreboard
                    .objectives
                    .keys()
                    .cloned()
                    .collect(),
            ),
            "TagValues" => {
                let mut tags: Vec<String> = self
                    .viewer
                    .connections
                    .values()
                    .flat_map(|c| c.tags.iter().cloned())
                    .chain(
                        self.mob_entities
                            .all()
                            .flat_map(|m| m.base.tags.iter().cloned()),
                    )
                    .collect();
                tags.sort();
                tags.dedup();
                Some(tags)
            }
            // Les autres énumérations vanilla gardent les valeurs relevées sur BDS.
            _ if super::catalog::vanilla().soft_enum_index(name).is_some() => None,
            _ => Some(self.viewer.soft_enum_values(name)),
        }
    }
}

struct ViewerContext<'a> {
    addr: SocketAddr,
    permissions: &'a PermissionRegistry,
    connections: &'a HashMap<SocketAddr, Connection>,
}

impl CommandSender for ViewerContext<'_> {
    fn sender_name(&self) -> &str {
        self.connections
            .get(&self.addr)
            .and_then(|connection| connection.display_name.as_deref())
            .unwrap_or("Player")
    }

    fn sender_is_player(&self) -> bool {
        true
    }

    fn sender_position(&self) -> [f32; 3] {
        self.connections
            .get(&self.addr)
            .map(|connection| connection.position)
            .unwrap_or([0.0, 0.0, 0.0])
    }

    fn sender_entity_id(&self) -> Option<u64> {
        self.connections
            .get(&self.addr)
            .map(|connection| connection.entity_runtime_id)
    }

    fn sender_is_op(&self) -> bool {
        self.connections
            .get(&self.addr)
            .map(|connection| connection.is_op)
            .unwrap_or(false)
    }

    fn sender_has_permission(&self, permission: &str) -> bool {
        self.permissions.has_permission(
            &PermissionState {
                explicit: HashMap::new(),
                is_op: self.sender_is_op(),
            },
            permission,
        )
    }
}

impl SoftEnumSource for ViewerContext<'_> {
    fn soft_enum_values(&self, name: &str) -> Vec<String> {
        match name.to_ascii_lowercase().as_str() {
            "online_players" => {
                let mut values = self
                    .connections
                    .values()
                    .filter(|connection| connection.is_in_game())
                    .filter_map(|connection| connection.display_name.clone())
                    .collect::<Vec<_>>();
                values.sort();
                values.dedup();
                values
            }
            // Le client Bedrock vanilla affiche une icône à côté de chaque
            // valeur si le nom court correspond à un item connu (acacia_boat,
            // dirt, ...). On envoie sans le préfixe `minecraft:`.
            "item" => crate::item_registry::all_entries()
                .into_iter()
                .map(|(full_name, _)| {
                    full_name
                        .strip_prefix("minecraft:")
                        .unwrap_or(full_name)
                        .to_string()
                })
                .collect(),
            "effect" => crate::effects::EffectKind::all_names()
                .iter()
                .map(|name| (*name).to_string())
                .collect(),
            "enchantment" => crate::enchantments::EnchantmentKind::all_names()
                .iter()
                .map(|name| (*name).to_string())
                .collect(),
            "entitytype" => crate::mob_entities::MobKind::all_names()
                .iter()
                .map(|name| (*name).to_string())
                .collect(),
            mf::MENU_ENUM => crate::menu_forge::shared().menu_ids(),
            _ => Vec::new(),
        }
    }
}

impl CommandSender for ExecutionContext<'_> {
    fn sender_name(&self) -> &str {
        match self.source {
            CommandSource::Player(addr) => self
                .connections
                .get(&addr)
                .and_then(|connection| connection.display_name.as_deref())
                .unwrap_or("Player"),
            CommandSource::Console => "Console",
            CommandSource::Rcon => "Rcon",
        }
    }

    fn sender_is_player(&self) -> bool {
        matches!(self.source, CommandSource::Player(_))
    }

    fn sender_position(&self) -> [f32; 3] {
        self.source_addr()
            .and_then(|addr| {
                self.connections
                    .get(&addr)
                    .map(|connection| connection.position)
            })
            .unwrap_or([0.0, 0.0, 0.0])
    }

    fn sender_entity_id(&self) -> Option<u64> {
        self.source_addr().and_then(|addr| {
            self.connections
                .get(&addr)
                .map(|connection| connection.entity_runtime_id)
        })
    }

    fn sender_is_op(&self) -> bool {
        match self.source {
            CommandSource::Player(addr) => self
                .connections
                .get(&addr)
                .map(|connection| connection.is_op)
                .unwrap_or(false),
            CommandSource::Console | CommandSource::Rcon => true,
        }
    }

    fn sender_has_permission(&self, permission: &str) -> bool {
        if matches!(self.source, CommandSource::Console | CommandSource::Rcon) {
            return true;
        }
        self.command_system
            .permissions
            .has_permission(&self.permission_state(), permission)
    }
}

impl SoftEnumSource for ExecutionContext<'_> {
    fn soft_enum_values(&self, name: &str) -> Vec<String> {
        if name.eq_ignore_ascii_case("online_players") {
            self.online_player_names()
        } else if name.eq_ignore_ascii_case(mf::MENU_ENUM) {
            crate::menu_forge::shared().menu_ids()
        } else {
            Vec::new()
        }
    }
}

impl ExecutionContext<'_> {
    fn save_player_state(&self, addr: SocketAddr) {
        if let Some(connection) = self.connections.get(&addr) {
            if let Some(ref xuid) = connection.xuid {
                let save = player_data::PlayerSaveData::from_runtime(
                    connection.position,
                    [connection.yaw, connection.pitch],
                    connection.gamemode,
                    20.0,
                    20.0,
                    connection.spawn_position,
                    connection.current_dimension,
                    &connection.inventory,
                );
                let _ = player_data::save_player(
                    &crate::config::world_dir(&self.server_state.world_name),
                    xuid,
                    &save,
                );
            }
        }
    }

    fn remove_player_from_world(
        &mut self,
        addr: SocketAddr,
        send_disconnect: Option<(DisconnectReason, String)>,
    ) {
        if let Some((reason, message)) = send_disconnect {
            if self.connections.contains_key(&addr) {
                let disconnect = Disconnect {
                    reason,
                    message: Some(message),
                }
                .encode();
                self.send_compressed(addr, packet_id::DISCONNECT, &disconnect);
            }
        }

        self.save_player_state(addr);

        // Entité et entrée de liste retirées chez les autres (`player/presence.rs`).
        crate::player::presence::on_leave(self.connections, self.raknet, addr);
        self.registry.remove(&addr);

        self.connections.remove(&addr);
        self.peers.remove(&addr);
    }
}

impl ServerCommandRuntime for ExecutionContext<'_> {
    fn sender_addr(&self) -> Option<SocketAddr> {
        self.source_addr()
    }

    fn send_feedback(&mut self, message: &str) {
        match self.source {
            CommandSource::Player(addr) => self.send_message(addr, message),
            CommandSource::Console => info!("[CONSOLE] {message}"),
            CommandSource::Rcon => self.rcon_output.push(message.to_string()),
        }
    }

    fn send_message(&mut self, addr: SocketAddr, message: &str) {
        let packet = self
            .connections
            .get(&addr)
            .map(|connection| connection.encode_system_message(message))
            .unwrap_or_else(|| Text::system(message));
        self.send_prepared(addr, packet);
    }

    fn broadcast_chat(&mut self, source: &str, message: &str) {
        if matches!(self.source, CommandSource::Rcon) {
            self.rcon_output.push(format!("<{source}> {message}"));
        }
        let packet = Text::chat(source, message, "");
        self.broadcast_compressed(packet_id::TEXT, &packet);
    }

    fn broadcast_action(&mut self, source: &str, message: &str) {
        if matches!(self.source, CommandSource::Rcon) {
            self.rcon_output.push(format!("* {source} {message}"));
        }
        let formatted = format!("* {} {}", source, message);
        let packet = Text::system(&formatted);
        self.broadcast_compressed(packet_id::TEXT, &packet);
    }

    fn open_sender_menu(&mut self) {
        let Some(addr) = self.source_addr() else {
            self.send_feedback("Console cannot open the in-game menu.");
            return;
        };
        let Some(connection) = self.connections.get_mut(&addr) else {
            return;
        };
        // Hub Menu Forge s’il est exporté ; sinon l’ancien formulaire, gardé en repli.
        let batch = if crate::menu_forge::shared().serves_menu_command("hub") {
            match connection.open_menu_forge("hub") {
                Ok(batch) => batch,
                Err(error) => {
                    tracing::warn!("[menu-forge] {error} : ancien hub");
                    connection.build_hub_form_batch()
                }
            }
        } else {
            connection.build_hub_form_batch()
        };
        let prepared = connection.prepare_for_send(batch);
        self.raknet
            .send_to_session(&addr, prepared, Reliability::ReliableOrdered, true);
    }

    fn open_sender_panel(&mut self, panel: &str) -> Result<(), String> {
        let Some(addr) = self.source_addr() else {
            return Err("Console cannot open the in-game menu.".into());
        };
        let Some(connection) = self.connections.get_mut(&addr) else {
            return Err("Sender connection not found.".into());
        };
        // `/menu legacy` : ancien hub ; sinon le menu Menu Forge du même nom s’il est exporté.
        let batch = if panel == menu::LEGACY_PANEL {
            connection.build_hub_form_batch()
        } else if crate::menu_forge::shared().serves_menu_command(panel) {
            connection.open_menu_forge(panel)?
        } else {
            connection
                .build_demo_panel_batch(panel)
                .ok_or_else(|| format!("Unknown panel: {panel}"))?
        };
        let prepared = connection.prepare_for_send(batch);
        self.raknet
            .send_to_session(&addr, prepared, Reliability::ReliableOrdered, true);
        Ok(())
    }

    fn open_sender_menu_forge(&mut self, menu: &str) -> Result<(), String> {
        let Some(addr) = self.source_addr() else {
            return Err("La console ne peut pas ouvrir de menu.".into());
        };
        let Some(connection) = self.connections.get_mut(&addr) else {
            return Err("Connexion du joueur introuvable.".into());
        };
        let batch = connection.open_menu_forge(menu)?;
        let prepared = connection.prepare_for_send(batch);
        self.raknet
            .send_to_session(&addr, prepared, Reliability::ReliableOrdered, true);
        Ok(())
    }

    fn reload_menu_forge(&mut self) -> Result<String, String> {
        crate::menu_forge::shared().reload()
    }

    fn menu_forge_menus(&self) -> Vec<String> {
        crate::menu_forge::shared().menu_ids()
    }

    fn show_sender_biome(&mut self) {
        let Some(position) = self.source_addr().and_then(|addr| {
            self.connections
                .get(&addr)
                .map(|connection| connection.position)
        }) else {
            self.send_feedback("Console must target a player to inspect a biome.");
            return;
        };
        let world_x = position[0].floor() as i32;
        let world_z = position[2].floor() as i32;
        let debug =
            terrain_generator::get_biome_debug_info(world_x, world_z, self.server_state.world_seed);
        let biome_def = biome::get_biome(debug.biome_id);
        self.send_feedback(&format!(
            "Biome: {} (id={}) | temp={:.3} rain={:.3} | surface_y={} | terrain={:.0}..{:.0} | chunk=({}, {})",
            biome::biome_name(debug.biome_id),
            debug.biome_id,
            debug.temperature,
            debug.rainfall,
            debug.surface_y,
            biome_def.min_elevation,
            biome_def.max_elevation,
            world_x.div_euclid(16),
            world_z.div_euclid(16),
        ));
    }

    fn exec_origin(&self) -> super::ExecOrigin {
        let spawn = self.world_spawn();
        let spawn = [spawn[0] as f64, spawn[1] as f64, spawn[2] as f64];
        match self.source {
            CommandSource::Player(addr) => {
                let Some(connection) = self.connections.get(&addr) else {
                    return super::ExecOrigin::console(super::OriginKind::Console, spawn);
                };
                let eye = connection.position;
                super::ExecOrigin {
                    kind: super::OriginKind::Player(addr),
                    executor: Some(connection.entity_runtime_id),
                    executor_addr: Some(addr),
                    executor_is_player: true,
                    name: connection.display_name.clone().unwrap_or_default(),
                    position: [
                        eye[0] as f64,
                        eye[1] as f64 - super::context::PLAYER_EYE_HEIGHT,
                        eye[2] as f64,
                    ],
                    rotation: [connection.yaw, connection.pitch],
                    dimension: connection.current_dimension,
                    anchor_eyes: false,
                    initiator: Some(connection.entity_runtime_id),
                    is_op: connection.is_op,
                }
            }
            CommandSource::Console => super::ExecOrigin::console(super::OriginKind::Console, spawn),
            CommandSource::Rcon => super::ExecOrigin::console(super::OriginKind::Rcon, spawn),
        }
    }

    fn selector_entities(&self) -> Vec<SelectorEntity> {
        let mut entities = Vec::new();
        for player in self.registry.players.values() {
            let connection = self.connections.get(&player.addr);
            let mut entity =
                SelectorEntity::new(player.entity_id as u64, "minecraft:player", player.position);
            entity.unique_id = player.entity_id;
            entity.name = Some(player.name.clone());
            entity.families = vec!["player".to_string()];
            entity.rotation = [player.yaw, player.pitch];
            entity.dimension = player.dimension;
            entity.gamemode = Some(player.gamemode);
            if let Some(connection) = connection {
                // Le registre garde la position des yeux ; les sélecteurs mesurent depuis les pieds.
                entity.position = [
                    connection.position[0],
                    connection.position[1] - super::context::PLAYER_EYE_HEIGHT as f32,
                    connection.position[2],
                ];
                entity.level = Some(
                    connection
                        .attributes
                        .must_get(crate::attribute::ids::EXPERIENCE_LEVEL)
                        .current_value as i32,
                );
                let mut tags: Vec<String> = connection.tags.iter().cloned().collect();
                tags.sort();
                entity.tags = tags;
            }
            entities.push(entity);
        }
        for item in self.item_entities.all() {
            let mut entity =
                SelectorEntity::new(item.entity_runtime_id, "minecraft:item", item.position);
            entity.unique_id = item.entity_unique_id;
            entity.dimension = item.dimension;
            entity.size = [0.25, 0.25];
            entity.families = vec!["item".to_string()];
            entity.display = Some("Item".to_string());
            entities.push(entity);
        }
        for mob in self.mob_entities.all() {
            let base = &mob.base;
            let mut entity =
                SelectorEntity::new(base.entity_runtime_id, &base.actor_type, base.position);
            entity.unique_id = base.entity_unique_id;
            entity.name = base
                .metadata
                .iter()
                .find_map(|(key, _, value)| match value {
                    mc_rs_proto::packets::player::MetadataValue::String(name)
                        if *key == 4 && !name.is_empty() =>
                    {
                        Some(name.clone())
                    }
                    _ => None,
                });
            entity.families = crate::entities_vanilla::families(&entity.entity_type).to_vec();
            entity.display = Some(base.display_name.clone());
            entity.rotation = [base.yaw, base.pitch];
            entity.dimension = base.dimension;
            let (width, height) = mob.kind.size();
            entity.size = [width, height];
            entity.tags = base.tags.clone();
            entities.push(entity);
        }
        entities
    }

    fn selector_score(&self, entity: &SelectorEntity, objective: &str) -> Option<i32> {
        self.server_state
            .scoreboard
            .score(objective, &super::scores::participant_of(entity))
    }

    fn selector_item_count(
        &self,
        entity: &SelectorEntity,
        filter: &mc_rs_command::HasItemFilter,
    ) -> u32 {
        let Some(addr) = self.player_addr_by_entity(entity.id) else {
            return 0;
        };
        let Some(connection) = self.connections.get(&addr) else {
            return 0;
        };
        super::inventory_query::count_items(&connection.inventory, filter)
    }

    fn random_index(&mut self, upper: usize) -> usize {
        if upper == 0 {
            0
        } else {
            rand::random::<usize>() % upper
        }
    }

    fn player_addr_by_entity(&self, entity_id: u64) -> Option<SocketAddr> {
        self.registry
            .players
            .values()
            .find(|player| player.entity_id as u64 == entity_id)
            .map(|player| player.addr)
    }

    fn teleport_player(&mut self, addr: SocketAddr, position: [f32; 3]) {
        if let Some(connection) = self.connections.get_mut(&addr) {
            let packets = connection.teleport_to(position);
            self.registry.update_position(
                &addr,
                position,
                connection.pitch,
                connection.yaw,
                connection.head_yaw,
            );
            for packet in packets {
                self.send_prepared(addr, packet);
            }
        }
    }

    fn set_player_gamemode(&mut self, addr: SocketAddr, mode: i32) {
        if let Some(connection) = self.connections.get_mut(&addr) {
            let packets = connection.apply_gamemode_packets(mode);
            if let Some(player) = self.registry.players.get_mut(&addr) {
                player.gamemode = mode;
            }
            for packet in packets {
                self.send_prepared(addr, packet);
            }
        }
    }

    fn change_player_dimension(&mut self, addr: SocketAddr, dimension: i32) {
        if let Some(connection) = self.connections.get_mut(&addr) {
            let from = connection.current_dimension;
            let position = dimension_target_position(from, dimension, connection.position);
            let packets = connection.change_dimension(dimension, position, true);
            self.registry.update_position(
                &addr,
                position,
                connection.pitch,
                connection.yaw,
                connection.head_yaw,
            );
            for packet in packets {
                self.send_prepared(addr, packet);
            }
        }
    }

    fn player_dimension(&self, addr: SocketAddr) -> Option<i32> {
        self.connections
            .get(&addr)
            .map(|connection| connection.current_dimension)
    }

    fn player_position(&self, addr: SocketAddr) -> Option<[f32; 3]> {
        self.connections
            .get(&addr)
            .map(|connection| connection.position)
    }

    fn player_name(&self, addr: SocketAddr) -> Option<String> {
        self.connections
            .get(&addr)
            .and_then(|connection| connection.display_name.clone())
    }

    fn player_gamemode(&self, addr: SocketAddr) -> Option<i32> {
        self.connections
            .get(&addr)
            .map(|connection| connection.gamemode)
    }

    fn clear_inventory(&mut self, addr: SocketAddr) {
        if let Some(connection) = self.connections.get_mut(&addr) {
            connection.inventory.clear();
            for packet in connection.prepared_inventory_sync_packets() {
                self.raknet
                    .send_to_session(&addr, packet, Reliability::ReliableOrdered, true);
            }
        }
    }

    fn give_item(&mut self, addr: SocketAddr, item: ItemStack) -> Result<(), String> {
        if let Some(connection) = self.connections.get_mut(&addr) {
            connection
                .inventory
                .add_item(item)
                .ok_or_else(|| "Inventory is full.".to_string())?;
            for packet in connection.prepared_inventory_sync_packets() {
                self.raknet
                    .send_to_session(&addr, packet, Reliability::ReliableOrdered, true);
            }
            Ok(())
        } else {
            Err("Player is offline.".to_string())
        }
    }

    fn spawn_mob(&mut self, mob_name: &str, position: [f32; 3]) -> Result<u64, String> {
        let kind =
            MobKind::parse(mob_name).ok_or_else(|| format!("Unknown mob type: {mob_name}"))?;
        // Le mob apparaît dans la dimension du sender (console = overworld).
        let dim = self
            .sender_addr()
            .and_then(|a| self.connections.get(&a))
            .map(|c| c.current_dimension)
            .unwrap_or(0);
        let entity = self.mob_entities.spawn(kind, position);
        let runtime_id = entity.base.entity_runtime_id;
        self.mob_entities.set_dimension(runtime_id, dim);
        let add_bytes = entity.add_actor_packet();
        let entity_uid = entity.base.entity_unique_id;
        let entity_pos = entity.base.position;
        let targets: Vec<std::net::SocketAddr> = self
            .connections
            .iter_mut()
            .filter_map(|(addr, conn)| {
                if !conn.is_in_game() {
                    return None;
                }
                // Même dimension uniquement (pas de fuite inter-dimension).
                if conn.current_dimension != dim {
                    return None;
                }
                if !crate::entity_culling::is_within_view_for(conn, entity_pos) {
                    return None;
                }
                conn.visible_entities.insert(entity_uid);
                Some(*addr)
            })
            .collect();
        for addr in targets {
            self.send_compressed(addr, packet_id::ADD_ACTOR, &add_bytes);
        }
        Ok(runtime_id)
    }

    fn kill_player(&mut self, addr: SocketAddr) {
        if let Some(connection) = self.connections.get_mut(&addr) {
            connection.position = connection.spawn_position;
            let packets = connection.teleport_to(connection.spawn_position);
            for packet in packets {
                self.send_prepared(addr, packet);
            }
            self.send_message(addr, "You died!");
        }
    }

    fn remove_entity(&mut self, entity_id: u64) -> Result<(), String> {
        if let Some(entity) = self.item_entities.remove(entity_id) {
            let remove_packet = entity.remove_packet();
            let uid = entity.entity_unique_id;
            let targets: Vec<std::net::SocketAddr> = self
                .connections
                .iter_mut()
                .filter_map(|(addr, conn)| {
                    if !conn.is_in_game() {
                        return None;
                    }
                    if !conn.visible_entities.remove(&uid) {
                        return None;
                    }
                    Some(*addr)
                })
                .collect();
            for addr in targets {
                self.send_compressed(addr, packet_id::REMOVE_ACTOR, &remove_packet);
            }
            return Ok(());
        }
        if let Some(entity) = self.mob_entities.remove(entity_id) {
            let position = entity.base.position;
            let drops = entity.kind.default_loot();
            let remove_packet = entity.remove_packet();
            let uid = entity.base.entity_unique_id;
            let targets: Vec<std::net::SocketAddr> = self
                .connections
                .iter_mut()
                .filter_map(|(addr, conn)| {
                    if !conn.is_in_game() {
                        return None;
                    }
                    if !conn.visible_entities.remove(&uid) {
                        return None;
                    }
                    Some(*addr)
                })
                .collect();
            for addr in targets {
                self.send_compressed(addr, packet_id::REMOVE_ACTOR, &remove_packet);
            }
            for drop in drops {
                self.spawn_world_item_entity(PendingItemEntitySpawn::stationary(drop, position));
            }
            return Ok(());
        }
        Err("Entity could not be removed.".to_string())
    }

    fn set_time(&mut self, time: i32) {
        self.world_state.set_time(time);
        let packet = encode_set_time(time);
        self.broadcast_compressed(packet_id::SET_TIME, &packet);
    }

    fn current_time(&self) -> i32 {
        self.world_state.time
    }

    fn set_weather(&mut self, rain: bool, thunder: bool) {
        self.world_state.set_weather(rain, thunder);
    }

    fn add_player_xp(&mut self, addr: SocketAddr, amount: i32) -> Result<i32, String> {
        let Some(connection) = self.connections.get_mut(&addr) else {
            return Err("Player not connected".into());
        };
        let (level, _progress) = if amount >= 0 {
            crate::attribute::ExperienceManager::add_xp(&mut connection.attributes, amount)
        } else {
            crate::attribute::ExperienceManager::remove_xp(&mut connection.attributes, -amount)
        };
        Ok(level)
    }

    fn spawn_particle(&mut self, position: [f32; 3], particle_name: &str) {
        let bytes = crate::visuals::SpawnParticleEffect::at(position, particle_name);
        self.broadcast_compressed(packet_id::SPAWN_PARTICLE_EFFECT, &bytes);
    }

    fn boss_show(&mut self, title: &str, health_percent: f32) {
        // Server boss = id -1 (PMMP convention pour boss "fictif" non lié à entity).
        let bytes = crate::visuals::boss_show(
            -1,
            title,
            health_percent.clamp(0.0, 1.0),
            crate::visuals::boss_color::PURPLE,
        );
        self.broadcast_compressed(packet_id::BOSS_EVENT, &bytes);
    }
    fn boss_hide(&mut self) {
        let bytes = crate::visuals::boss_hide(-1);
        self.broadcast_compressed(packet_id::BOSS_EVENT, &bytes);
    }
    fn boss_set_title(&mut self, title: &str) {
        let bytes = crate::visuals::boss_update_title(-1, title);
        self.broadcast_compressed(packet_id::BOSS_EVENT, &bytes);
    }
    fn boss_set_health(&mut self, health_percent: f32) {
        let bytes = crate::visuals::boss_update_health(-1, health_percent.clamp(0.0, 1.0));
        self.broadcast_compressed(packet_id::BOSS_EVENT, &bytes);
    }
    fn scoreboard_set(&mut self, objective: &str, player: &str, score: i32) {
        let board = &mut self.server_state.scoreboard;
        if !board.has_objective(objective) {
            let _ = board.add_objective(objective, "dummy", None);
        }
        let participant = crate::scoreboard::Participant::Player {
            name: player.to_string(),
        };
        let _ = board.set_score(objective, &participant, score);
    }

    fn apply_held_enchant(
        &mut self,
        addr: SocketAddr,
        enchant_id: u8,
        level: u8,
    ) -> Result<(), String> {
        let Some(connection) = self.connections.get_mut(&addr) else {
            return Err("Player not connected".into());
        };
        let slot = connection.inventory.held_slot as usize;
        let held = &mut connection.inventory.slots[slot];
        if held.item.is_air() {
            return Err("Held item is empty".into());
        }
        held.item.extra_data =
            crate::enchantments::build_extra_data_with_enchant(enchant_id, level);
        let cur = held.item.clone();
        connection.inventory_manager.set_slot(
            &mut connection.inventory,
            crate::inventory_manager::InvKey::Main,
            slot,
            cur,
        );
        let sync_pkts: Vec<Vec<u8>> = connection
            .tick_inventory_flush()
            .into_iter()
            .map(|p| connection.prepare_for_send(p))
            .collect();
        for packet in sync_pkts {
            self.send_prepared(addr, packet);
        }
        Ok(())
    }

    fn apply_player_effect(
        &mut self,
        addr: SocketAddr,
        effect_id: i32,
        duration_ticks: i32,
        amplifier: u8,
    ) -> Result<(), String> {
        let Some(connection) = self.connections.get_mut(&addr) else {
            return Err("Player not connected".into());
        };
        // Send Bedrock MobEffectPacket (event=ADD).
        let event_id = if duration_ticks <= 0 {
            mc_rs_proto::packets::world::MobEffect::EVENT_REMOVE
        } else {
            mc_rs_proto::packets::world::MobEffect::EVENT_ADD
        };
        let pkt = mc_rs_proto::packets::world::MobEffect {
            actor_runtime_id: connection.entity_runtime_id,
            event_id,
            effect_id,
            amplifier: amplifier as i32,
            particles: true,
            duration_ticks,
            tick: 0,
            ambient: false,
        };
        let bytes = connection.encode_compressed_packet(packet_id::MOB_EFFECT, &pkt.encode());
        let prepared = connection.prepare_for_send(bytes);
        self.send_prepared(addr, prepared);
        tracing::info!(
            "/effect applied: addr={addr} effect_id={effect_id} duration={duration_ticks} amplifier={amplifier}"
        );
        Ok(())
    }

    fn set_difficulty(&mut self, difficulty: i32) {
        self.server_state.persistent.difficulty = Some(difficulty);
        for connection in self.connections.values_mut() {
            connection.current_difficulty = difficulty;
        }
        let packet = SetDifficulty {
            difficulty: difficulty as u32,
        }
        .encode();
        self.broadcast_compressed(packet_id::SET_DIFFICULTY, &packet);
        let _ = self.server_state.save();
    }

    fn current_difficulty(&self) -> i32 {
        self.server_state.effective_difficulty(0)
    }

    fn set_default_gamemode(&mut self, gamemode: i32) {
        self.server_state.persistent.default_gamemode = Some(gamemode);
        for connection in self.connections.values_mut() {
            connection.world_gamemode = gamemode;
        }
        let _ = self.server_state.save();
    }

    fn current_default_gamemode(&self) -> i32 {
        self.server_state.effective_default_gamemode(0)
    }

    fn stop_server(&mut self) {
        *self.should_stop = true;
    }

    fn save_world(&mut self) -> Result<(), String> {
        self.chunk_cache
            .lock()
            .map_err(|_| "Chunk cache is poisoned.".to_string())?
            .save_dirty();
        let _ = self.server_state.save();
        // level.dat snapshot — sauve uniquement les champs accessibles ici.
        // Le path complet n'est pas dispo dans ExecutionContext, donc autosave
        // de level.dat se fait dans main.rs (qui a world_dir + config).
        Ok(())
    }

    fn set_auto_save(&mut self, enabled: bool) {
        self.server_state.auto_save_enabled = enabled;
    }

    fn auto_save_enabled(&self) -> bool {
        self.server_state.auto_save_enabled
    }

    fn kick(&mut self, addr: SocketAddr, reason: &str) {
        self.remove_player_from_world(addr, Some((DisconnectReason::Kicked, reason.to_string())));
        self.sync_available_commands_for_all();
    }

    fn transfer(&mut self, addr: SocketAddr, host: &str, port: u16) {
        let packet = Transfer {
            address: host.to_string(),
            port,
            reload_world: false,
        }
        .encode();
        self.send_compressed(addr, packet_id::TRANSFER, &packet);
        self.remove_player_from_world(addr, None);
        self.sync_available_commands_for_all();
    }

    fn set_player_spawn(&mut self, addr: SocketAddr, pos: [f32; 3]) -> Result<(), String> {
        if let Some(connection) = self.connections.get_mut(&addr) {
            connection.spawn_position = pos;
            let block_pos = [
                pos[0].floor() as i32,
                pos[1].floor() as i32,
                pos[2].floor() as i32,
            ];
            let packet = SetSpawnPosition {
                spawn_type: 0,
                position: block_pos,
                dimension: 0,
                spawn_position: block_pos,
            }
            .encode();
            self.send_compressed(addr, packet_id::SET_SPAWN_POSITION, &packet);
            Ok(())
        } else {
            Err("Player is offline.".to_string())
        }
    }

    fn player_spawn(&self, addr: SocketAddr) -> Option<[f32; 3]> {
        self.connections
            .get(&addr)
            .map(|connection| connection.spawn_position)
    }

    fn set_world_spawn(&mut self, pos: [f32; 3]) {
        self.server_state.world_spawn = Some(pos);
        let block_pos = [
            pos[0].floor() as i32,
            pos[1].floor() as i32,
            pos[2].floor() as i32,
        ];
        let packet = SetSpawnPosition {
            spawn_type: 1,
            position: block_pos,
            dimension: 0,
            spawn_position: block_pos,
        }
        .encode();
        self.broadcast_compressed(packet_id::SET_SPAWN_POSITION, &packet);
        let world_dir = crate::config::world_dir(&self.server_state.world_name);
        if let Err(e) = crate::level_dat::LevelData::save_world_spawn(&world_dir, Some(pos)) {
            tracing::warn!(
                "Spawn du monde non enregistré dans {} : {e}",
                world_dir.display()
            );
        }
    }

    fn world_spawn(&self) -> [f32; 3] {
        self.server_state.world_spawn.unwrap_or([0.5, 64.0, 0.5])
    }

    fn op(&mut self, name: &str) {
        self.server_state.set_op(name, true);
        self.update_connection_permissions(name);
        let _ = self.server_state.save();
        self.sync_available_commands_for_all();
    }

    fn deop(&mut self, name: &str) {
        self.server_state.set_op(name, false);
        self.update_connection_permissions(name);
        let _ = self.server_state.save();
        self.sync_available_commands_for_all();
    }

    fn list_ops(&self) -> Vec<String> {
        self.server_state.persistent.ops.iter().cloned().collect()
    }

    fn set_whitelist_enabled(&mut self, enabled: bool) {
        self.server_state.persistent.whitelist_enabled = enabled;
        let _ = self.server_state.save();
    }

    fn whitelist_enabled(&self) -> bool {
        self.server_state.persistent.whitelist_enabled
    }

    fn whitelist_entries(&self) -> Vec<String> {
        self.server_state
            .persistent
            .whitelist
            .iter()
            .cloned()
            .collect()
    }

    fn whitelist_add(&mut self, name: &str) {
        self.server_state.set_whitelist_entry(name, true);
        let _ = self.server_state.save();
    }

    fn whitelist_remove(&mut self, name: &str) {
        self.server_state.set_whitelist_entry(name, false);
        let _ = self.server_state.save();
    }

    fn ban_name(&mut self, name: &str) {
        self.server_state.set_name_ban(name, true);
        if let Some(addr) = self.connections.iter().find_map(|(addr, connection)| {
            connection
                .display_name
                .as_deref()
                .is_some_and(|display_name| normalize_name(display_name) == normalize_name(name))
                .then_some(*addr)
        }) {
            self.kick(addr, "You have been banned from this server.");
        }
        let _ = self.server_state.save();
    }

    fn pardon_name(&mut self, name: &str) {
        self.server_state.set_name_ban(name, false);
        let _ = self.server_state.save();
    }

    fn banned_names(&self) -> Vec<String> {
        self.server_state
            .persistent
            .banned_names
            .iter()
            .cloned()
            .collect()
    }

    fn ban_ip(&mut self, ip: &str) {
        self.server_state.set_ip_ban(ip, true);
        let _ = self.server_state.save();
    }

    fn pardon_ip(&mut self, ip: &str) {
        self.server_state.set_ip_ban(ip, false);
        let _ = self.server_state.save();
    }

    fn banned_ips(&self) -> Vec<String> {
        self.server_state
            .persistent
            .banned_ips
            .iter()
            .cloned()
            .collect()
    }

    fn player_ip(&self, addr: SocketAddr) -> Option<String> {
        self.connections
            .contains_key(&addr)
            .then_some(addr.ip().to_string())
    }

    fn send_title(&mut self, addr: SocketAddr, action: TitlePacketAction) {
        let packet = match action {
            TitlePacketAction::Clear => SetTitle::simple(SetTitle::TYPE_CLEAR, ""),
            TitlePacketAction::Reset => SetTitle::simple(SetTitle::TYPE_RESET, ""),
            TitlePacketAction::Title(text) => SetTitle::simple(SetTitle::TYPE_TITLE, text),
            TitlePacketAction::Subtitle(text) => SetTitle::simple(SetTitle::TYPE_SUBTITLE, text),
            TitlePacketAction::Actionbar(text) => SetTitle::simple(SetTitle::TYPE_ACTIONBAR, text),
            TitlePacketAction::Times {
                fade_in,
                stay,
                fade_out,
            } => SetTitle::times(fade_in, stay, fade_out),
        }
        .encode();
        self.send_compressed(addr, packet_id::SET_TITLE, &packet);
    }

    fn sync_available_commands_for_all(&mut self) {
        let addrs = self
            .connections
            .iter()
            .filter_map(|(addr, connection)| connection.is_in_game().then_some(*addr))
            .collect::<Vec<_>>();
        for addr in addrs {
            self.sync_available_commands_for_addr(addr);
        }
    }

    fn server_motd(&self) -> &str {
        &self.server_state.server_motd
    }

    fn world_name(&self) -> &str {
        &self.server_state.world_name
    }

    fn world_load(&self) -> Option<(usize, usize)> {
        let chunks = self.chunk_cache.lock().ok()?.cached_count();
        Some((
            chunks,
            self.mob_entities.all().count() + self.item_entities.all().count(),
        ))
    }

    fn world_seed(&self) -> u64 {
        self.server_state.world_seed
    }

    fn run_command(&mut self, line: &str) -> Result<(), String> {
        let system = self.command_system;
        let label = mc_rs_command::parse_command_line(line)
            .map_err(|error| error.to_string())?
            .label;
        if system.map.command_owner(&label).is_some() {
            return Err(format!(
                "/{label} appartient à un plugin et ne peut pas être lancée par un plugin"
            ));
        }
        // Lancée par un plugin : même moteur que les joueurs, réponse rendue en texte.
        let mut cx = super::CommandCx::new(self.exec_origin());
        super::engine::run_line(system, self, &mut cx, line);
        let errors: Vec<String> = cx
            .out
            .lines
            .iter()
            .filter(|l| !l.success)
            .map(|l| super::lang::render(&l.message, &l.params))
            .collect();
        let source = self.source;
        self.deliver_output(source, None, cx.out);
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join(
                "
",
            ))
        }
    }

    /// Nom de bloc, avec ou sans états (`wheat[growth=7]`, cf. `block_state_lookup`).
    fn resolve_block_name(&self, name: &str) -> Option<u32> {
        crate::world::block_state_lookup::resolve(name)
    }

    fn set_world_block(&mut self, x: i32, y: i32, z: i32, block_id: u32) -> bool {
        // Mutation chunk_cache sous lock séparé pour ne pas tenir le guard
        // pendant les envois réseau (cf comment dans main.rs ligne ~1980).
        let changed = if let Ok(mut cache) = self.chunk_cache.lock() {
            let prev = cache.get_block(x, y, z);
            if prev == block_id {
                false
            } else {
                cache.set_block(x, y, z, block_id);
                true
            }
        } else {
            return false;
        };
        if !changed {
            return false;
        }
        // Broadcast UpdateBlock à tous les joueurs in_game. flags = NETWORK |
        // NEIGHBORS = 3 (déclenche aussi physics check côté client).
        let update = mc_rs_proto::packets::world::UpdateBlock {
            position: [x, y, z],
            runtime_id: block_id,
            flags: 3,
            layer: 0,
        }
        .encode();
        let addrs: Vec<SocketAddr> = self
            .connections
            .iter()
            .filter_map(|(addr, conn)| conn.is_in_game().then_some(*addr))
            .collect();
        for addr in addrs {
            self.send_compressed(addr, packet_id::UPDATE_BLOCK, &update);
        }
        true
    }

    fn world_block_at(&self, x: i32, y: i32, z: i32) -> u32 {
        if let Ok(mut cache) = self.chunk_cache.lock() {
            cache.get_block(x, y, z)
        } else {
            crate::world::block_registry::BLOCKS.air
        }
    }

    fn gamerule_list(&self) -> Vec<(String, crate::game_rules::GameRuleValue)> {
        self.server_state
            .game_rules
            .iter()
            .map(|(name, value)| (name.to_string(), value.clone()))
            .collect()
    }

    fn gamerule_get(&self, name: &str) -> Option<crate::game_rules::GameRuleValue> {
        self.server_state.game_rules.get(name).cloned()
    }

    fn tellraw_send(&mut self, addr: SocketAddr, encoded_text_payload: &[u8]) {
        self.send_compressed(addr, packet_id::TEXT, encoded_text_payload);
    }

    fn play_sound(
        &mut self,
        targets: &[SocketAddr],
        sound: &str,
        position: [f32; 3],
        volume: f32,
        pitch: f32,
    ) {
        let payload = mc_rs_proto::packets::world::PlaySound {
            sound_name: sound.to_string(),
            position,
            volume,
            pitch,
        }
        .encode();
        let recipients: Vec<SocketAddr> = if targets.is_empty() {
            self.connections
                .iter()
                .filter_map(|(addr, conn)| conn.is_in_game().then_some(*addr))
                .collect()
        } else {
            targets.to_vec()
        };
        for addr in recipients {
            self.send_compressed(addr, packet_id::PLAY_SOUND, &payload);
        }
    }

    fn player_tag_add(&mut self, addr: SocketAddr, tag: &str) -> bool {
        let Some(conn) = self.connections.get_mut(&addr) else {
            return false;
        };
        conn.tags.insert(tag.to_string())
    }

    fn player_tag_remove(&mut self, addr: SocketAddr, tag: &str) -> bool {
        let Some(conn) = self.connections.get_mut(&addr) else {
            return false;
        };
        conn.tags.remove(tag)
    }

    fn player_tag_list(&self, addr: SocketAddr) -> Vec<String> {
        let Some(conn) = self.connections.get(&addr) else {
            return Vec::new();
        };
        let mut tags: Vec<String> = conn.tags.iter().cloned().collect();
        tags.sort();
        tags
    }

    fn spawn_item_world(&mut self, position: [f32; 3], item: ItemStack) {
        self.spawn_world_item_entity(crate::item_entities::PendingItemEntitySpawn::stationary(
            item, position,
        ));
    }

    fn roll_chest_loot_drops(&self, table_name: &str) -> Vec<(String, u32)> {
        let normalized = if table_name.contains(':') {
            table_name.to_string()
        } else {
            format!("minecraft:{table_name}")
        };
        crate::loot_table::roll_chest_loot(&normalized)
    }

    fn actor_event_broadcast(&mut self, runtime_entity_id: u64, event_id: u32, data: i32) {
        let payload = crate::combat_packets::encode_actor_event(runtime_entity_id, event_id, data);
        let addrs: Vec<SocketAddr> = self
            .connections
            .iter()
            .filter_map(|(addr, conn)| conn.is_in_game().then_some(*addr))
            .collect();
        for addr in addrs {
            self.send_compressed(addr, packet_id::ACTOR_EVENT, &payload);
        }
    }

    fn first_entity_runtime_id(&self, token: &str) -> Option<u64> {
        // Pour @s sur sender player, on retourne directement le sender.
        // Pour les autres tokens, on prend le premier match dans selector_entities.
        super::helpers::resolve_token(self, token)
            .ok()?
            .first()
            .map(|e| e.id)
    }

    fn set_player_ability(
        &mut self,
        addr: SocketAddr,
        ability: &str,
        value: bool,
    ) -> Result<(), String> {
        use mc_rs_proto::packets::player::ability;
        let bit = match ability.to_ascii_lowercase().as_str() {
            "mayfly" | "may_fly" | "allowflight" => ability::ALLOW_FLIGHT,
            "fly" | "flying" => ability::FLYING,
            "noclip" | "no_clip" => ability::NO_CLIP,
            "invulnerable" | "godmode" => ability::INVULNERABLE,
            "mute" | "muted" => ability::MUTED,
            "worldbuilder" | "world_builder" => ability::WORLD_BUILDER,
            "build" => ability::BUILD,
            "mine" => ability::MINE,
            "doorsandswitches" | "doors_and_switches" => ability::DOORS_AND_SWITCHES,
            "opencontainers" | "open_containers" => ability::OPEN_CONTAINERS,
            "attackplayers" | "attack_players" => ability::ATTACK_PLAYERS,
            "attackmobs" | "attack_mobs" => ability::ATTACK_MOBS,
            "operator" | "op" => ability::OPERATOR,
            "teleport" => ability::TELEPORT,
            "infiniteresources" | "infinite_resources" => ability::INFINITE_RESOURCES,
            "lightning" => ability::LIGHTNING,
            other => {
                return Err(format!("Unknown ability: {other}"));
            }
        };

        let Some(conn) = self.connections.get_mut(&addr) else {
            return Err("Player not connected.".into());
        };
        let is_op = conn.is_op;
        let mut abilities = match conn.gamemode {
            1 => mc_rs_proto::packets::player::UpdateAbilities::default_creative(
                conn.entity_runtime_id as i64,
                is_op,
            ),
            3 => mc_rs_proto::packets::player::UpdateAbilities::default_spectator(
                conn.entity_runtime_id as i64,
                is_op,
            ),
            _ => mc_rs_proto::packets::player::UpdateAbilities::default_survival(
                conn.entity_runtime_id as i64,
                is_op,
            ),
        };
        if let Some(layer) = abilities.layers.first_mut() {
            layer.abilities_set |= bit;
            if value {
                layer.abilities_values |= bit;
            } else {
                layer.abilities_values &= !bit;
            }
        }
        let payload = abilities.encode();
        self.send_compressed(addr, packet_id::UPDATE_ABILITIES, &payload);
        Ok(())
    }

    fn reload_server_state(&mut self) -> Result<(), String> {
        // Recharge uniquement la partie persistante (ops/whitelist/bans) depuis
        // server-state.json. On garde les champs ephemeral en l'état (motd,
        // world_name, seed, max_players, scoreboards, game_rules).
        let new_state = crate::server_state::ServerState::load(
            self.server_state.server_motd.clone(),
            self.server_state.world_name.clone(),
            self.server_state.world_seed,
            self.server_state.max_players,
        );
        self.server_state.persistent = new_state.persistent;
        // Resync permissions des connexions selon le nouvel état des ops.
        let addrs: Vec<SocketAddr> = self.connections.keys().copied().collect();
        for addr in addrs {
            if let Some(conn) = self.connections.get_mut(&addr) {
                let name = conn.display_name.clone().unwrap_or_default();
                conn.is_op = self.server_state.is_op(&name);
            }
        }
        Ok(())
    }

    fn damage_player(&mut self, addr: SocketAddr, amount: f32) -> Result<bool, String> {
        let Some(conn) = self.connections.get_mut(&addr) else {
            return Err("Player not connected.".into());
        };
        // attack_entity gère i-frames + event dispatch. cause::Custom car
        // /damage est une source admin générique.
        let mut ev_guard = conn
            .events
            .lock()
            .map_err(|_| "Event manager poisoned.".to_string())?;
        let outcome = crate::combat::attack_entity(
            &mut ev_guard,
            conn.entity_runtime_id,
            conn.position,
            &mut conn.attributes,
            &mut conn.combat,
            crate::event::entity::DamageCause::Custom,
            amount,
            None,
            None,
            0.0,
        );
        drop(ev_guard);
        Ok(outcome.died)
    }

    fn replace_player_slot(
        &mut self,
        addr: SocketAddr,
        inv_key: crate::inventory_manager::InvKey,
        slot_index: usize,
        item: ItemStack,
    ) -> Result<(), String> {
        let Some(connection) = self.connections.get_mut(&addr) else {
            return Err("Player not connected.".into());
        };
        // Vérifie que le slot existe — bornes selon InvKey :
        let bounds_ok = match inv_key {
            crate::inventory_manager::InvKey::Main => slot_index < 36,
            crate::inventory_manager::InvKey::Armor => slot_index < 4,
            crate::inventory_manager::InvKey::Offhand => slot_index < 1,
            _ => false,
        };
        if !bounds_ok {
            return Err(format!("Slot {slot_index} out of range for {inv_key:?}"));
        }
        connection
            .inventory_manager
            .set_slot(&mut connection.inventory, inv_key, slot_index, item);
        // Flush sync wire au joueur — même pattern que /enchant l.1325.
        let sync_pkts: Vec<Vec<u8>> = connection
            .tick_inventory_flush()
            .into_iter()
            .map(|p| connection.prepare_for_send(p))
            .collect();
        for packet in sync_pkts {
            self.send_prepared(addr, packet);
        }
        Ok(())
    }

    fn stop_sound(&mut self, targets: &[SocketAddr], sound: Option<&str>) {
        let stop_all = sound.is_none();
        let payload = mc_rs_proto::packets::world::StopSound {
            sound_name: sound.unwrap_or("").to_string(),
            stop_all,
            stop_legacy_music: false,
        }
        .encode();
        let recipients: Vec<SocketAddr> = if targets.is_empty() {
            self.connections
                .iter()
                .filter_map(|(addr, conn)| conn.is_in_game().then_some(*addr))
                .collect()
        } else {
            targets.to_vec()
        };
        for addr in recipients {
            self.send_compressed(addr, packet_id::STOP_SOUND, &payload);
        }
    }

    fn gamerule_set(
        &mut self,
        name: &str,
        value: crate::game_rules::GameRuleValue,
    ) -> Result<(), String> {
        let key = name.to_ascii_lowercase();
        // On exige que le rule existe déjà (refuse les rules inconnues : pas
        // de typos silencieuses) ET que le type matche.
        let existing = self
            .server_state
            .game_rules
            .get(&key)
            .ok_or_else(|| format!("Unknown game rule: {name}"))?;
        let type_ok = matches!(
            (existing, &value),
            (
                crate::game_rules::GameRuleValue::Bool(_),
                crate::game_rules::GameRuleValue::Bool(_)
            ) | (
                crate::game_rules::GameRuleValue::Int(_),
                crate::game_rules::GameRuleValue::Int(_)
            ) | (
                crate::game_rules::GameRuleValue::Float(_),
                crate::game_rules::GameRuleValue::Float(_)
            )
        );
        if !type_ok {
            return Err(format!("Value type doesn't match rule '{name}'"));
        }
        self.server_state.game_rules.set(&key, value.clone());

        // Broadcast GameRulesChanged contenant uniquement le rule mis à jour
        // (PMMP fait pareil — Network.php envoie un diff, pas le set complet),
        // sous son nom réseau en camelCase comme BDS.
        let network_name = self
            .server_state
            .game_rules
            .canonical_name(&key)
            .unwrap_or(&key)
            .to_string();
        let wire_rule = crate::game_rules::wire_rule(&network_name, &value);
        let payload = mc_rs_proto::packets::world::GameRulesChanged {
            rules: vec![wire_rule],
        }
        .encode();
        let addrs: Vec<SocketAddr> = self
            .connections
            .iter()
            .filter_map(|(addr, conn)| conn.is_in_game().then_some(*addr))
            .collect();
        for addr in addrs {
            self.send_compressed(addr, packet_id::GAME_RULES_CHANGED, &payload);
        }
        Ok(())
    }

    fn online_players(&self) -> usize {
        self.registry.count()
    }

    fn max_players(&self) -> u32 {
        self.server_state.max_players
    }

    fn execute_plugin_command(
        &mut self,
        plugin_name: &str,
        command_name: &str,
        invocation: &CommandInvocation,
    ) -> Result<(), CommandDispatchError> {
        let plugin_manager = Arc::clone(self.plugin_manager);
        let mut manager = plugin_manager.lock().map_err(|_| {
            CommandDispatchError::Message("Plugin manager lock is poisoned.".to_string())
        })?;
        manager
            .execute_command(plugin_name, command_name, invocation, self)
            .map_err(CommandDispatchError::Message)
    }

    fn plugin_names(&self) -> Vec<String> {
        // `try_lock` : appelée depuis une commande lancée par un plugin (`run_command`), le gestionnaire est
        // déjà verrouillé par ce plugin ; attendre le verrou bloquerait le serveur.
        self.plugin_manager
            .try_lock()
            .map(|manager| manager.plugin_names())
            .unwrap_or_default()
    }

    fn visible_command_names(&self) -> Vec<String> {
        let mut commands = self
            .command_system
            .map
            .definitions()
            .filter(|definition| {
                definition.permissions.is_empty()
                    || definition
                        .permissions
                        .iter()
                        .any(|permission| self.sender_has_permission(permission))
            })
            .map(|definition| definition.name.clone())
            .collect::<Vec<_>>();
        commands.sort();
        commands
    }
}

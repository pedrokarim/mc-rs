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
    /// Blocs changés par la commande (`set_blocks`), envoyés après sa réponse : BDS envoie le
    /// CommandOutput puis l'UpdateBlock, diffusé en fin de tick (relevé, suite blocknames).
    pending_block_updates: Vec<(u32, Vec<u8>)>,
}

impl Drop for ExecutionContext<'_> {
    fn drop(&mut self) {
        self.flush_block_updates();
    }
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
        server_state.scoreboard.sync_online(
            registry
                .players
                .values()
                .map(|player| (player.name.clone(), player.entity_id)),
        );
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
            pending_block_updates: Vec::new(),
        }
    }

    /// Diffuse les changements de blocs mis de côté par `set_blocks`, aux joueurs du monde changé.
    pub fn flush_block_updates(&mut self) {
        let pending = std::mem::take(&mut self.pending_block_updates);
        if pending.is_empty() {
            return;
        }
        // Avec le changement du monde, au tick de jeu qui suit (`block::server::drain`) : BDS 1.26.70.3 envoie
        // l'UpdateBlock d'un `/setblock` après le CommandOutput, à la fin de son tick (suite `blocs-masse`).
        if let Ok(mut cache) = self.chunk_cache.lock() {
            cache.block_updates.effects.leading.extend(pending);
        }
    }

    /// Statistique `SlashCommand` d'une commande lancée par un joueur, envoyée par BDS 1.26.66.1 juste avant le
    /// CommandOutput, même quand `sendCommandFeedback` le supprime : nom canonique, réussites, clés des
    /// messages d'erreur jointes par « ; ». Rien si la commande ne s'est pas exécutée.
    pub fn send_slash_command_event(&mut self, addr: SocketAddr, cx: &super::CommandCx) {
        let Some(name) = &cx.command_name else {
            return;
        };
        let Some(actor_unique_id) = self.connections.get(&addr).map(|c| c.entity_unique_id) else {
            return;
        };
        let errors: Vec<&str> = cx
            .out
            .lines
            .iter()
            .filter(|l| !l.success)
            .map(|l| l.message.as_str())
            .collect();
        let event = mc_rs_proto::packets::telemetry::SlashCommandEvent {
            actor_unique_id,
            success_count: cx.out.success_count as i32,
            error_count: errors.len() as i32,
            command_name: name.clone(),
            error_list: errors.join(";"),
        };
        self.send_compressed(addr, packet_id::LEGACY_TELEMETRY_EVENT, &event.encode());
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
                        .map(|c| c.entity_unique_id)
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
                // `sendCommandFeedback` à faux : BDS 1.26.66.1 n'écrit plus les réponses réussies dans sa
                // console, même celle du `gamerule` qui vient de la couper (banc de parité,
                // `survie-regles/commandes-muettes`).
                let feedback = !matches!(
                    self.gamerule_get("sendcommandfeedback"),
                    Some(crate::game_rules::GameRuleValue::Bool(false))
                );
                for line in out.lines.into_iter().filter(|l| feedback || !l.success) {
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
        self.flush_block_updates();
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

    /// Envoie un paquet aux joueurs qui voient l'entité.
    fn send_to_viewers(&mut self, unique_id: i64, packet_id: u32, payload: &[u8]) {
        let targets: Vec<SocketAddr> = self
            .connections
            .iter()
            .filter(|(_, c)| c.is_in_game() && c.visible_entities.contains(&unique_id))
            .map(|(addr, _)| *addr)
            .collect();
        for addr in targets {
            self.send_compressed(addr, packet_id, payload);
        }
    }

    /// Dégâts à un mob : santé, mort, butin (chemin des attaques du joueur, `main.rs`).
    fn apply_mob_damage(
        &mut self,
        runtime_id: u64,
        damage: f32,
        attacker: Option<u64>,
        cause: crate::event::entity::DamageCause,
    ) {
        let Some(unique) = self
            .mob_entities
            .get(runtime_id)
            .map(|m| m.base.entity_unique_id)
        else {
            return;
        };
        let looting = crate::player_looting_level(self.connections, attacker);
        let Some(result) = self
            .mob_entities
            .apply_attack(runtime_id, damage, attacker, cause, looting)
        else {
            return;
        };
        if let Some(hurt) = &result.hurt_packet {
            self.send_to_viewers(unique, packet_id::ACTOR_EVENT, hurt);
        }
        if let Some(update) = result.update_attributes_packet {
            self.send_to_viewers(unique, packet_id::UPDATE_ATTRIBUTES, &update);
        }
        for (id, bytes) in &result.death_packets {
            self.send_to_viewers(unique, *id, bytes);
        }
        // Le RemoveActor part à la fin de l'animation de mort (`MobEntityManager::corpses`).
        if result.died {
            self.server_state.scoreboard.forget_entity(unique);
        }
        if let Some(position) = result.death_position {
            for drop in result.drops {
                self.spawn_world_item_entity(PendingItemEntitySpawn::with_scatter(drop, position));
            }
        }
    }

    /// Suite d'un effet de statut sur un mob (`mob_effects`) : paquets aux joueurs qui le voient, puis coups.
    fn send_mob_effect_outcome(
        &mut self,
        runtime_id: u64,
        outcome: Option<crate::mob_entities::EffectOutcome>,
    ) -> bool {
        let Some(outcome) = outcome else {
            return false;
        };
        let unique = runtime_id as i64;
        for (id, bytes) in &outcome.packets {
            self.send_to_viewers(unique, *id, bytes);
        }
        for (amount, cause) in outcome.damage {
            self.apply_mob_damage(runtime_id, amount, None, cause);
        }
        true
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

    /// Statut d'opérateur du joueur `name` mis à jour sur sa connexion. Un joueur en jeu dont le statut change
    /// reçoit ses capacités (UpdateAbilities : permissions de commande et du joueur), sans nouvelle liste de
    /// commandes, comme BDS 1.26.70.3 (harnais `administration/op-console` et `deop-console`).
    fn update_connection_permissions(&mut self, name: &str) {
        let normalized = normalize_name(name);
        let is_op = self.server_state.is_op(name);
        let mut changed = Vec::new();
        for (addr, connection) in self.connections.iter_mut() {
            let same_player = connection
                .display_name
                .as_deref()
                .is_some_and(|display_name| normalize_name(display_name) == normalized);
            if same_player && connection.is_op != is_op {
                connection.is_op = is_op;
                if connection.is_in_game() {
                    changed.push((*addr, connection.abilities(connection.gamemode).encode()));
                }
            }
        }
        for (addr, abilities) in changed {
            self.send_compressed(addr, packet_id::UPDATE_ABILITIES, &abilities);
        }
    }

    /// Liste des commandes renvoyée aux joueurs en jeu, sauf `addr`.
    pub(crate) fn sync_available_commands_for_others(&mut self, addr: SocketAddr) {
        let addrs = self
            .connections
            .iter()
            .filter_map(|(other, connection)| {
                (connection.is_in_game() && *other != addr).then_some(*other)
            })
            .collect::<Vec<_>>();
        for other in addrs {
            self.sync_available_commands_for_addr(other);
        }
    }

    pub(crate) fn sync_available_commands_for_addr(&mut self, addr: SocketAddr) {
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

    /// Fait descendre le mob `rider` de sa monture (`/ride … stop_riding`, `evict_riders`).
    fn dismount_mob(&mut self, rider: u64) -> bool {
        let Some(vehicle) =
            crate::entity_interact::mob_riding::vehicle_of(self.mob_entities, rider)
        else {
            return false;
        };
        let Some(link) = crate::entity_interact::mob_riding::dismount(
            self.mob_entities,
            rider,
            self.chunk_cache.lock().ok().as_deref_mut(),
        ) else {
            return false;
        };
        let mut passive = crate::passive_entities::PassiveEntityManager::new();
        crate::entity_interact::mob_riding::announce(
            &mut crate::entity_interact::Ctx {
                connections: self.connections,
                raknet: self.raknet,
                mobs: self.mob_entities,
                items: self.item_entities,
                passive: &mut passive,
                server_state: self.server_state,
            },
            rider,
            vehicle,
            link,
        );
        true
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
                // Le joueur qui reçoit sa liste avant d'apparaître y figure déjà.
                let mut values = self
                    .connections
                    .values()
                    .filter(|connection| connection.is_in_game() || connection.is_pre_spawn())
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
    /// Auteur d'un coup (`/damage … entity <source>`) : un joueur ou un mob, `None` sinon.
    fn attacker_of(&self, entity_id: u64) -> Option<crate::player::damage::Attacker> {
        if let Some(addr) = self.player_addr_by_entity(entity_id) {
            return self.connections.get(&addr).map(|c| c.as_attacker());
        }
        let mob = self.mob_entities.get(entity_id)?;
        Some(crate::player::damage::Attacker {
            runtime_id: entity_id,
            position: mob.base.position,
            kind: crate::player::damage::AttackerKind::Mob {
                actor_type: mob.kind.actor_type().to_string(),
            },
        })
    }

    fn save_player_state(&self, addr: SocketAddr) {
        if let Some(connection) = self.connections.get(&addr) {
            if let Some(ref key) = connection.save_key {
                let save = connection.save_data();
                let _ = player_data::save_player(
                    &crate::config::world_dir(&self.server_state.world_name),
                    key,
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

        if let Some(conn) = self.connections.remove(&addr) {
            conn.leave_roster();
        }
        self.peers.remove(&addr);
    }

    /// Entité non vivante de ce tick : demande `action` et met la copie des sélecteurs à jour. Une entité de
    /// `/summon` pas encore créée change sa demande.
    fn object_command(
        &mut self,
        entity_id: u64,
        action: crate::object_entities::ObjectAction,
    ) -> bool {
        use crate::object_entities::ObjectAction;
        let state = &mut self.server_state.command_state;
        if let Some(i) = state
            .summons
            .iter()
            .position(|s| s.unique_id as u64 == entity_id)
        {
            match action {
                ObjectAction::Kill(_) => {
                    state.summons.remove(i);
                }
                ObjectAction::Teleport { feet, .. } => state.summons[i].feet = feet,
                ObjectAction::PrimeTntMinecart(_) => return false,
            }
        } else if !state.objects.iter().any(|o| o.id == entity_id) {
            return false;
        } else {
            state.object_actions.push(action.clone());
        }
        match action {
            ObjectAction::Kill(_) => state.objects.retain(|o| o.id != entity_id),
            ObjectAction::Teleport { feet, .. } => {
                if let Some(object) = state.objects.iter_mut().find(|o| o.id == entity_id) {
                    object.position = feet;
                }
            }
            ObjectAction::PrimeTntMinecart(_) => {}
        }
        true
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

    fn exec_origin(&self) -> super::ExecOrigin {
        let spawn = super::context::spawn_feet(self.world_spawn());
        match self.source {
            CommandSource::Player(addr) => {
                let Some(connection) = self.connections.get(&addr) else {
                    return super::ExecOrigin::console(super::OriginKind::Console, spawn);
                };
                super::ExecOrigin {
                    kind: super::OriginKind::Player(addr),
                    executor: Some(connection.entity_runtime_id),
                    executor_addr: Some(addr),
                    executor_is_player: true,
                    name: connection.display_name.clone().unwrap_or_default(),
                    position: super::context::feet_of_eyes(connection.position),
                    rotation: [connection.yaw, connection.pitch],
                    dimension: connection.current_dimension,
                    anchor_eyes: false,
                    // `@initiator` ne vise personne hors d'un dialogue de PNJ (relevé sur BDS).
                    initiator: None,
                    is_op: connection.is_op,
                    permission_level: u8::from(connection.is_op),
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
                entity.position =
                    super::context::feet_of_eyes(connection.position).map(|v| v as f32);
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
            // BDS nomme un item au sol par le nom de son objet (« Raw Porkchop »).
            entity.display = Some(
                crate::item_registry::item_name_by_id(item.item.id)
                    .map(super::names::item_name)
                    .unwrap_or_else(|| "Item".to_string()),
            );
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
        // Entités non vivantes (`object_entities.rs`), puis celles de `/summon` demandées depuis la dernière copie.
        let objects = &self.server_state.command_state.objects;
        entities.extend(objects.iter().cloned());
        entities.extend(
            self.server_state
                .command_state
                .summons
                .iter()
                .filter(|s| !objects.iter().any(|o| o.unique_id == s.unique_id))
                .map(|s| crate::object_entities::selector_entity(&s.object())),
        );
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

    fn give_item(&mut self, addr: SocketAddr, item: ItemStack) -> Result<(), String> {
        if let Some(connection) = self.connections.get_mut(&addr) {
            let requested = item.count;
            if connection.inventory.add_item(item) == requested {
                return Err("Inventory is full.".to_string());
            }
            for packet in connection.prepared_inventory_sync_packets() {
                self.raknet
                    .send_to_session(&addr, packet, Reliability::ReliableOrdered, true);
            }
            Ok(())
        } else {
            Err("Player is offline.".to_string())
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
        // BDS n'envoie plus de SetTime : l'état de l'horloge part à chaque `/time` (`world_clock`).
        let packet = crate::world_clock::sync_state(self.world_state.time);
        self.broadcast_compressed(packet_id::SYNC_WORLD_CLOCKS, &packet);
    }

    fn current_time(&self) -> i32 {
        self.world_state.time
    }

    fn set_weather(&mut self, rain: bool, thunder: bool) {
        for (event, data) in self.world_state.set_weather(rain, thunder) {
            let payload = crate::world::tick::encode_level_event(event, [0.0; 3], data);
            self.broadcast_compressed(packet_id::LEVEL_EVENT, &payload);
        }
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

    fn set_difficulty(&mut self, difficulty: i32) {
        self.server_state.set_difficulty(difficulty);
        for connection in self.connections.values_mut() {
            connection.current_difficulty = difficulty;
        }
        let packet = SetDifficulty {
            difficulty: difficulty as u32,
        }
        .encode();
        self.broadcast_compressed(packet_id::SET_DIFFICULTY, &packet);
    }

    fn current_difficulty(&self) -> i32 {
        self.server_state.effective_difficulty()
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

    fn cheats_allowed(&self) -> bool {
        self.server_state.allow_cheats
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
            connection.has_personal_spawn = true;
            connection.spawn_dimension = connection.current_dimension;
            connection.spawn_anchor = None;
            let block_pos = [
                pos[0].floor() as i32,
                pos[1].floor() as i32,
                pos[2].floor() as i32,
            ];
            // Comme BDS : position du joueur, dimension courante, position de monde « absente »
            // (`i32::MIN` sur les trois axes).
            let packet = SetSpawnPosition {
                spawn_type: 0,
                position: block_pos,
                dimension: connection.current_dimension,
                spawn_position: [i32::MIN; 3],
            }
            .encode();
            self.send_compressed(addr, packet_id::SET_SPAWN_POSITION, &packet);
            Ok(())
        } else {
            Err("Player is offline.".to_string())
        }
    }

    fn clear_player_spawn(&mut self, addr: SocketAddr) -> Result<(), String> {
        let world_spawn = self.server_state.world_spawn;
        let connection = self
            .connections
            .get_mut(&addr)
            .ok_or_else(|| "Player is offline.".to_string())?;
        // BDS 1.26.70.3 n'envoie rien au joueur (harnais `survie-regles/ancre-nether`).
        connection.spawn_position =
            world_spawn.unwrap_or_else(|| connection.worlds.wait_default_spawn());
        connection.has_personal_spawn = false;
        connection.spawn_dimension = 0;
        connection.spawn_anchor = None;
        Ok(())
    }

    fn set_world_spawn(&mut self, pos: [f32; 3]) {
        let block_pos = [
            pos[0].floor() as i32,
            pos[1].floor() as i32,
            pos[2].floor() as i32,
        ];
        // Le point d'apparition gardé est celui des yeux, au centre du bloc, comme la position d'un
        // joueur (`Connection::new` le reprend tel quel) ; SetSpawnPosition porte le bloc des pieds.
        let pos = [
            block_pos[0] as f32 + 0.5,
            block_pos[1] as f32 + crate::connection::PLAYER_EYE_HEIGHT,
            block_pos[2] as f32 + 0.5,
        ];
        self.server_state.world_spawn = Some(pos);
        for connection in self.connections.values_mut() {
            connection.world_spawn_block = Some(block_pos);
            if !connection.has_personal_spawn {
                connection.spawn_position = pos;
            }
        }
        let packet = SetSpawnPosition {
            spawn_type: 1,
            position: block_pos,
            dimension: 0,
            spawn_position: [i32::MIN; 3],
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
    }

    fn deop(&mut self, name: &str) {
        self.server_state.set_op(name, false);
        self.update_connection_permissions(name);
        let _ = self.server_state.save();
    }

    fn list_ops(&self) -> Vec<String> {
        self.server_state.persistent.ops.iter().cloned().collect()
    }

    fn set_whitelist_enabled(&mut self, enabled: bool) {
        self.server_state.persistent.whitelist_enabled = enabled;
        let _ = self.server_state.save();
    }

    fn online_mode(&self) -> bool {
        self.server_state.online_mode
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
        self.flush_block_updates();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join(
                "
",
            ))
        }
    }

    fn world_block_at(&self, x: i32, y: i32, z: i32) -> u32 {
        if let Ok(mut cache) = self.chunk_cache.lock() {
            cache.get_block(x, y, z)
        } else {
            crate::world::block_registry::BLOCKS.air
        }
    }

    fn biome_tags_at(&self, x: i32, y: i32, z: i32) -> &'static [String] {
        self.chunk_cache
            .lock()
            .map(|cache| crate::entity_properties::biome_tags_at(&cache, x, y, z))
            .unwrap_or(&[])
    }

    fn container_slots(&self, pos: [i32; 3]) -> Option<Vec<ItemStack>> {
        use crate::block::container;
        let mut cache = self.chunk_cache.lock().ok()?;
        let w = crate::block::world::BlockWorld::new(&mut cache);
        let size = container::size(container::kind_of(w.get(pos))?);
        let mut slots = container::inventory(&w, pos)
            .map(<[ItemStack]>::to_vec)
            .unwrap_or_default();
        slots.resize(size, ItemStack::AIR);
        Some(slots)
    }

    fn set_container_slot(
        &mut self,
        pos: [i32; 3],
        slot: usize,
        item: ItemStack,
    ) -> Result<(), String> {
        let mut cache = self
            .chunk_cache
            .lock()
            .map_err(|_| "monde verrouillé".to_string())?;
        crate::block::container::replace_slot(&mut cache, pos, slot, item)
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
        let mut abilities = conn.abilities(conn.gamemode);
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
        self.server_state.reload_persistent();
        // Resync permissions des connexions selon le nouvel état des ops.
        let addrs: Vec<SocketAddr> = self.connections.keys().copied().collect();
        for addr in addrs {
            if let Some(conn) = self.connections.get_mut(&addr) {
                let name = conn.display_name.clone().unwrap_or_default();
                conn.is_op = self.server_state.joins_as_op(&name);
            }
        }
        Ok(())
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
        // `send_prepared` chiffre lui-même : chiffrer ici aussi fausse la somme de contrôle et le
        // client ferme la connexion.
        let sync_pkts = connection.tick_inventory_flush();
        for packet in sync_pkts {
            self.send_prepared(addr, packet);
        }
        Ok(())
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
        self.server_state.set_game_rule(&key, value.clone());
        // Chaque joueur garde sa copie des règles (lue par `connection/health.rs`).
        for connection in self.connections.values_mut() {
            connection.game_rules.set(&key, value.clone());
        }
        // Règles appliquées par la boucle du monde.
        match (key.as_str(), &value) {
            ("dodaylightcycle", crate::game_rules::GameRuleValue::Bool(on)) => {
                self.world_state.do_daylight_cycle = *on;
            }
            ("doweathercycle", crate::game_rules::GameRuleValue::Bool(on)) => {
                self.world_state.do_weather_cycle = *on;
            }
            _ => {}
        }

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

    fn send_packet(&mut self, addr: SocketAddr, packet_id: u32, payload: &[u8]) {
        self.send_compressed(addr, packet_id, payload);
    }

    fn broadcast_packet(&mut self, packet_id: u32, payload: &[u8]) {
        self.broadcast_compressed(packet_id, payload);
    }

    fn scoreboard(&mut self) -> &mut crate::scoreboard::Scoreboard {
        &mut self.server_state.scoreboard
    }

    fn scoreboard_view(&self) -> &crate::scoreboard::Scoreboard {
        &self.server_state.scoreboard
    }

    fn command_state(&mut self) -> &mut super::CommandState {
        &mut self.server_state.command_state
    }

    fn player_xuid(&self, addr: SocketAddr) -> String {
        self.connections
            .get(&addr)
            .and_then(|c| c.xuid.clone())
            .unwrap_or_default()
    }

    fn teleport_entity(
        &mut self,
        entity_id: u64,
        feet: [f64; 3],
        rotation: Option<[f32; 2]>,
        dimension: Option<i32>,
    ) -> bool {
        if let Some(addr) = self.player_addr_by_entity(entity_id) {
            let Some(connection) = self.connections.get_mut(&addr) else {
                return false;
            };
            if let Some([yaw, pitch]) = rotation {
                connection.yaw = yaw;
                connection.head_yaw = yaw;
                connection.pitch = pitch;
            }
            let feet = [feet[0] as f32, feet[1] as f32, feet[2] as f32];
            let eyes = [
                feet[0],
                feet[1] + crate::connection::PLAYER_EYE_HEIGHT,
                feet[2],
            ];
            let packets = match dimension {
                Some(dim) if dim != connection.current_dimension => {
                    connection.change_dimension(dim, eyes, true)
                }
                // MovePlayer de `/tp` relevé sur BDS : cause « commande », `OnGround` faux.
                _ => connection.teleport_by_command(feet),
            };
            self.registry.update_position(
                &addr,
                connection.position,
                connection.pitch,
                connection.yaw,
                connection.head_yaw,
            );
            for packet in packets {
                self.send_prepared(addr, packet);
            }
            return true;
        }
        let position = [feet[0] as f32, feet[1] as f32, feet[2] as f32];
        if let Some(mob) = self.mob_entities.get_mut(entity_id) {
            mob.base.position = position;
            if let Some([yaw, pitch]) = rotation {
                mob.base.yaw = yaw;
                mob.base.head_yaw = yaw;
                mob.base.body_yaw = yaw;
                mob.base.pitch = pitch;
            }
            if let Some(dim) = dimension {
                mob.base.dimension = dim;
            }
            let packet = mob.base.move_absolute_packet(false, true);
            let uid = mob.base.entity_unique_id;
            self.send_to_viewers(uid, packet_id::MOVE_ACTOR_ABSOLUTE, &packet);
            return true;
        }
        if let Some(item) = self.item_entities.get_mut(entity_id) {
            item.position = position;
            if let Some(dim) = dimension {
                item.dimension = dim;
            }
            let packet = item.move_absolute_packet(false);
            let uid = item.entity_unique_id;
            self.send_to_viewers(uid, packet_id::MOVE_ACTOR_ABSOLUTE, &packet);
            return true;
        }
        // shortcut: une entité non vivante ne change pas de dimension par `/tp` (BDS non relevé), à reprendre avec
        // un relevé de `/tp @e[type=tnt]` vers une autre dimension
        self.object_command(
            entity_id,
            crate::object_entities::ObjectAction::Teleport {
                runtime_id: entity_id,
                feet: position,
            },
        )
    }

    fn entity_tag(&mut self, entity_id: u64, tag: &str, add: bool) -> bool {
        if let Some(addr) = self.player_addr_by_entity(entity_id) {
            let Some(connection) = self.connections.get_mut(&addr) else {
                return false;
            };
            return if add {
                connection.tags.insert(tag.to_string())
            } else {
                connection.tags.remove(tag)
            };
        }
        if let Some(mob) = self.mob_entities.get_mut(entity_id) {
            let tags = &mut mob.base.tags;
            let present = tags.iter().any(|t| t == tag);
            return match (add, present) {
                (true, false) => {
                    tags.push(tag.to_string());
                    true
                }
                (false, true) => {
                    tags.retain(|t| t != tag);
                    true
                }
                _ => false,
            };
        }
        // shortcut: les items au sol n'ont pas de liste de tags, à ajouter si un monde en a besoin.
        false
    }

    fn kill_entity(&mut self, entity_id: u64) -> bool {
        if let Some(addr) = self.player_addr_by_entity(entity_id) {
            let Some(connection) = self.connections.get_mut(&addr) else {
                return false;
            };
            if !connection.is_alive() {
                return false;
            }
            // PMMP `KillCommand` : dégâts `SUICIDE` de 1000, qui passent outre le mode de jeu.
            let mut source = crate::player::damage::DamageSource::new(
                crate::event::entity::DamageCause::Suicide,
                1000.0,
            );
            connection.attack(&mut source);
            // BDS 1.26.66.1 diffuse le message de mort avant la réponse de la commande : il part tout
            // de suite au lieu d'attendre la boucle principale.
            let mut death_messages = Vec::new();
            connection
                .player
                .out
                .requests
                .retain(|request| match request {
                    crate::player::WorldRequest::BroadcastText(payload) => {
                        death_messages.push(payload.clone());
                        false
                    }
                    _ => true,
                });
            let killed = !source.cancelled;
            for payload in death_messages {
                self.broadcast_compressed(packet_id::TEXT, &payload);
            }
            return killed;
        }
        if self.mob_entities.get(entity_id).is_some() {
            let max = self
                .mob_entities
                .get(entity_id)
                .map(|m| m.kind.max_health())
                .unwrap_or(20.0);
            self.apply_mob_damage(
                entity_id,
                max.max(1.0) * 1000.0,
                None,
                crate::event::entity::DamageCause::Suicide,
            );
            return true;
        }
        // TNT, cristal, orbe, projectile, éclair : BDS 1.26.66.1 n'envoie que le RemoveActor.
        if self.object_command(
            entity_id,
            crate::object_entities::ObjectAction::Kill(entity_id),
        ) {
            return true;
        }
        self.remove_entity(entity_id).is_ok()
    }

    fn damage_entity(
        &mut self,
        entity_id: u64,
        amount: f32,
        cause: &str,
        damager: Option<u64>,
    ) -> bool {
        if let Some(addr) = self.player_addr_by_entity(entity_id) {
            let attacker = damager.and_then(|id| self.attacker_of(id));
            let cause = super::vanilla::damage_cause(cause);
            let mut source = match attacker {
                Some(attacker) => {
                    crate::player::damage::DamageSource::by_entity(attacker, cause, amount, 0, 0)
                }
                None => crate::player::damage::DamageSource::new(cause, amount),
            };
            // `Connection::attack` (PMMP `Player::attack`) : créatif et spectateur, temps
            // d'invulnérabilité, armure, effets, événement des extensions.
            let Some(conn) = self.connections.get_mut(&addr) else {
                return false;
            };
            conn.attack(&mut source);
            return !source.cancelled;
        }
        let damager_kind = damager
            .and_then(|id| self.mob_entities.get(id))
            .map(|m| m.kind);
        if let Some(mob) = self.mob_entities.get_mut(entity_id) {
            use crate::event::entity::DamageCause;
            let cause = super::vanilla::damage_cause(cause);
            // Wither en charge, ou frappé par un mort-vivant : « commands.damage.failed » chez BDS 1.26.70.3
            // (`wither/charge-invulnerable`, `wither/insensible`).
            if crate::mob_wither::ignores_damage(mob, cause, damager_kind) {
                return false;
            }
            // Wagonnet à TNT touché par le feu : la mèche s'allume, il n'est pas détruit (BDS 1.26.66.1).
            if mob.kind == MobKind::TntMinecart
                && matches!(
                    cause,
                    DamageCause::Fire | DamageCause::FireTick | DamageCause::Lava
                )
            {
                self.server_state.command_state.object_actions.push(
                    crate::object_entities::ObjectAction::PrimeTntMinecart(entity_id),
                );
                return true;
            }
            self.apply_mob_damage(entity_id, amount, damager, cause);
            return true;
        }
        false
    }

    fn summon_entity(
        &mut self,
        entity_type: &str,
        feet: [f64; 3],
        rotation: [f32; 2],
        dimension: i32,
        name: Option<&str>,
        event: Option<&str>,
    ) -> Result<u64, String> {
        if !crate::entities_vanilla::is_summonable(entity_type) {
            return Err(format!("{entity_type} n'est pas invocable"));
        }
        if let Some(kind) = crate::summon::SummonKind::parse(entity_type) {
            let unique_id = crate::player_registry::next_entity_id();
            self.server_state
                .command_state
                .summons
                .push(crate::summon::Summon {
                    kind,
                    unique_id,
                    feet: feet.map(|v| v as f32),
                    dimension,
                });
            return Ok(unique_id as u64);
        }
        let kind = MobKind::parse(entity_type)
            .ok_or_else(|| format!("{entity_type} : entité sans type de mob"))?;
        let position = [feet[0] as f32, feet[1] as f32, feet[2] as f32];
        let mut rng = rand::thread_rng();
        let mut entity =
            if crate::entity_interact::villager_life::summoned_baby(kind, event, &mut rng) {
                self.mob_entities.spawn_baby(kind, position)
            } else {
                self.mob_entities.spawn(kind, position)
            };
        let runtime_id = entity.base.entity_runtime_id;
        if let Ok(cache) = self.chunk_cache.lock() {
            let [x, y, z] = feet.map(|v| v.floor() as i32);
            let tags = crate::entity_properties::biome_tags_at(&cache, x, y, z);
            crate::entity_interact::villager_life::apply_spawn_event(
                &mut entity,
                event,
                tags,
                &mut rng,
            );
            entity.spawned_in_world(tags, self.current_difficulty());
        }
        crate::raid::captain::apply_spawn_event(&mut entity, event, self.current_difficulty());
        entity.roll_health();
        let slime_size = kind
            .is_slime()
            .then(|| crate::mob_entities::MobEntityManager::slime_size_for_event(event))
            .flatten();
        if let Some(size) = slime_size {
            entity.apply_slime_size(size);
        }
        entity.base.yaw = rotation[0];
        entity.base.head_yaw = rotation[0];
        entity.base.body_yaw = rotation[0];
        entity.base.pitch = rotation[1];
        entity.base.dimension = dimension;
        if let Some(name) = name.filter(|n| !n.is_empty()) {
            super::vanilla::set_name_tag(&mut entity.base.metadata, name);
        }
        if let Some(stored) = self.mob_entities.get_mut(runtime_id) {
            stored.base = entity.base.clone();
            stored.equipment = entity.equipment.clone();
            stored.state = entity.state.clone();
            if let Some(size) = slime_size {
                stored.apply_slime_size(size);
            }
        }
        use crate::entity_interact::mob_riding;
        let mounted = if kind == MobKind::ZombieHorse && event == Some(mob_riding::SPAWN_WITH_RIDER)
        {
            mob_riding::spawn_zombie_rider(self.mob_entities, runtime_id, self.current_difficulty())
        } else {
            None
        };
        if mounted.is_some() {
            entity = self
                .mob_entities
                .get(runtime_id)
                .expect("monture créée")
                .clone();
        }
        let (targets, mut packets) = crate::mob_network::announce_spawn(self.connections, &entity);
        // BDS 1.26.70.3 (`sons-melee`): a mob summoned with a spawn event other than `minecraft:entity_spawned` makes
        // no `spawn` sound (six species with `as_adult`, `spawn_adult` or `spawn_skilled_adult`).
        if event.is_some_and(|e| e != "minecraft:entity_spawned") {
            packets.retain(|(id, _)| *id != packet_id::LEVEL_SOUND_EVENT);
        }
        if let Some(addr) = self.source_addr() {
            let player = self.connections.get(&addr).map(|c| c.entity_runtime_id);
            let event = player.and_then(|p| {
                entity.entity_spawn_event(p, crate::mob_entities::SpawnOrigin::Summon)
            });
            if let Some(event) = event {
                self.send_compressed(addr, packet_id::ACTOR_EVENT, &event);
            }
        }
        for addr in targets {
            for (id, bytes) in &packets {
                self.send_compressed(addr, *id, bytes);
            }
        }
        if let Some((rider_id, link)) = mounted {
            if let Some(rider) = self.mob_entities.get(rider_id) {
                let (targets, packets) =
                    crate::mob_network::announce_spawn(self.connections, rider);
                let link_packet = mc_rs_proto::packets::entity::SetActorLink { link }.encode();
                for addr in targets {
                    for (id, bytes) in &packets {
                        self.send_compressed(addr, *id, bytes);
                    }
                    self.send_compressed(addr, packet_id::SET_ACTOR_LINK, &link_packet);
                }
            }
        }
        Ok(runtime_id)
    }

    fn give_items(&mut self, addr: SocketAddr, item: ItemStack, total: u32) -> Result<(), String> {
        let Some(connection) = self.connections.get_mut(&addr) else {
            return Err("Player is offline.".to_string());
        };
        let max_stack = crate::item_registry::item_name_by_id(item.id)
            .map(crate::stack_sizes::max_stack_size)
            .unwrap_or(64)
            .max(1) as u32;
        let mut left = total;
        // Compléter les piles existantes, puis les cases vides (barre d'abord).
        for entry in connection.inventory.slots.iter_mut().take(36) {
            if left == 0 {
                break;
            }
            let slot = &mut entry.item;
            if !slot.is_air()
                && slot.id == item.id
                && slot.meta == item.meta
                && slot.extra_data == item.extra_data
                && (slot.count as u32) < max_stack
            {
                let add = left.min(max_stack - slot.count as u32);
                slot.count += add as u16;
                left -= add;
            }
        }
        for i in 0..36 {
            if left == 0 {
                break;
            }
            if connection.inventory.slots[i].item.is_air() {
                let add = left.min(max_stack);
                let mut stack = item.clone();
                stack.count = add as u16;
                crate::bundle::assign_id(&mut stack);
                // BDS 1.26.70.3 sends each given bundle's (empty) content after the inventory (suite `sacs`).
                if let Some(id) = crate::bundle::id_of(&stack) {
                    connection.inventory_manager.request_bundle_content(id);
                }
                let stack_id = connection.inventory.next_stack_id();
                connection.inventory.slots[i] =
                    mc_rs_proto::packets::player::ItemStackWrapper::new(stack, stack_id);
                left -= add;
            }
        }
        for packet in connection.prepared_inventory_sync_packets() {
            self.raknet
                .send_to_session(&addr, packet, Reliability::ReliableOrdered, true);
        }
        // BDS 1.26.70.3 joue `pop` aux yeux du joueur servi, sans acteur (suite `objets`, harnais `pile-*`).
        let (eyes, unique_id) = (connection.position, connection.entity_unique_id);
        let pop = mc_rs_proto::packets::world::LevelSoundEvent::non_actor(
            mc_rs_proto::packets::world::LevelSoundEvent::POP,
            eyes,
        )
        .encode();
        self.send_compressed(addr, packet_id::LEVEL_SOUND_EVENT, &pop);
        self.send_to_viewers(unique_id, packet_id::LEVEL_SOUND_EVENT, &pop);
        // Ce qui ne rentre pas est perdu : BDS n'envoie aucun AddItemActor après un /give qui
        // dépasse la place libre (relevé, suite probe).
        Ok(())
    }

    fn clear_items(
        &mut self,
        addr: SocketAddr,
        item: Option<(i32, Option<i32>)>,
        max: Option<i32>,
    ) -> u32 {
        let Some(connection) = self.connections.get_mut(&addr) else {
            return 0;
        };
        let matches = |stack: &ItemStack| {
            !stack.is_air()
                && item.is_none_or(|(id, data)| {
                    stack.id == id && data.is_none_or(|d| d < 0 || stack.meta as i32 == d)
                })
        };
        let worn_before: [bool; 4] =
            std::array::from_fn(|i| !connection.inventory.armor[i].item.is_air());
        let inventory = &mut connection.inventory;
        let mut slots: Vec<&mut mc_rs_proto::packets::player::ItemStackWrapper> =
            inventory.slots.iter_mut().collect();
        slots.extend(inventory.armor.iter_mut());
        slots.push(&mut inventory.offhand);
        let count_only = max == Some(0);
        let mut budget = match max {
            Some(m) if m > 0 => m as u32,
            _ => u32::MAX,
        };
        let mut removed = 0u32;
        for slot in slots {
            if budget == 0 {
                break;
            }
            if !matches(&slot.item) {
                continue;
            }
            let have = slot.item.count as u32;
            if count_only {
                removed += have;
                continue;
            }
            let take = have.min(budget);
            removed += take;
            budget -= take;
            if take == have {
                slot.item = ItemStack::AIR;
            } else {
                slot.item.count -= take as u16;
            }
        }
        if removed > 0 && !count_only {
            let emptied: Vec<usize> = (0..4)
                .filter(|&i| worn_before[i] && connection.inventory.armor[i].item.is_air())
                .collect();
            for packet in connection.prepared_clear_sync_packets(&emptied) {
                self.raknet
                    .send_to_session(&addr, packet, Reliability::ReliableOrdered, true);
            }
        }
        removed
    }

    fn held_item(&self, addr: SocketAddr) -> Option<ItemStack> {
        let connection = self.connections.get(&addr)?;
        connection
            .inventory
            .slots
            .get(connection.inventory.held_slot as usize)
            .map(|s| s.item.clone())
    }

    fn player_held_slot(&self, addr: SocketAddr) -> usize {
        self.connections
            .get(&addr)
            .map(|c| c.inventory.held_slot as usize)
            .unwrap_or(0)
    }

    fn set_held_item(&mut self, addr: SocketAddr, item: ItemStack) {
        let Some(connection) = self.connections.get_mut(&addr) else {
            return;
        };
        let slot = connection.inventory.held_slot as usize;
        connection.inventory_manager.set_slot(
            &mut connection.inventory,
            crate::inventory_manager::InvKey::Main,
            slot,
            item,
        );
        // `send_prepared` chiffre lui-même.
        let packets = connection.tick_inventory_flush();
        for packet in packets {
            self.send_prepared(addr, packet);
        }
    }

    fn player_slot_item(
        &self,
        addr: SocketAddr,
        inv_key: crate::inventory_manager::InvKey,
        slot: usize,
    ) -> Option<ItemStack> {
        use crate::inventory_manager::InvKey;
        let inventory = &self.connections.get(&addr)?.inventory;
        let wrapper = match inv_key {
            InvKey::Main => inventory.slots.get(slot)?,
            InvKey::Armor => inventory.armor.get(slot)?,
            InvKey::Offhand => &inventory.offhand,
            _ => return None,
        };
        Some(wrapper.item.clone())
    }

    fn player_effects(&self, addr: SocketAddr) -> Vec<crate::effects::EffectInstance> {
        self.connections
            .get(&addr)
            .map(|c| c.player.effects.all().to_vec())
            .unwrap_or_default()
    }

    fn add_player_effect(
        &mut self,
        addr: SocketAddr,
        effect: crate::effects::EffectInstance,
    ) -> bool {
        self.connections
            .get_mut(&addr)
            .is_some_and(|c| c.add_effect(effect))
    }

    fn mob_effects(&self, entity_id: u64) -> Vec<crate::effects::EffectInstance> {
        self.mob_entities.effects_of(entity_id)
    }

    fn add_mob_effect(&mut self, entity_id: u64, effect: crate::effects::EffectInstance) -> bool {
        let outcome = self.mob_entities.add_effect(entity_id, effect, 1.0);
        self.send_mob_effect_outcome(entity_id, outcome)
    }

    fn remove_mob_effect(&mut self, entity_id: u64, kind: crate::effects::EffectKind) -> bool {
        let outcome = self.mob_entities.remove_effect(entity_id, kind);
        self.send_mob_effect_outcome(entity_id, outcome)
    }

    fn mob_slot_item(&self, entity_id: u64, slot_type: &str) -> Option<Option<ItemStack>> {
        let mob = self.mob_entities.get(entity_id)?;
        if slot_type == "slot.inventory" {
            // La réserve d'une case de l'allay (`minecraft:inventory`).
            return (mob.kind == crate::mob_entities::MobKind::Allay)
                .then(|| mob.state.chest_items.first().cloned());
        }
        let mut equipment = mob.equipment.clone();
        equipment.slot_mut(slot_type).map(|item| item.take())
    }

    fn replace_mob_slot(&mut self, entity_id: u64, slot_type: &str, item: ItemStack) -> bool {
        let Some(mob) = self.mob_entities.get_mut(entity_id) else {
            return false;
        };
        if slot_type == "slot.inventory" {
            if mob.kind != crate::mob_entities::MobKind::Allay {
                return false;
            }
            mob.state.chest_items = if item.is_air() {
                Vec::new()
            } else {
                vec![item]
            };
            return true;
        }
        let Some(slot) = mob.equipment.slot_mut(slot_type) else {
            return false;
        };
        *slot = (!item.is_air()).then_some(item);
        let unique = mob.base.entity_unique_id;
        let packets = mob.equipment.slot_packets(entity_id, slot_type);
        for (id, bytes) in &packets {
            self.send_to_viewers(unique, *id, bytes);
        }
        true
    }

    fn remove_player_effect(&mut self, addr: SocketAddr, kind: crate::effects::EffectKind) -> bool {
        let Some(connection) = self.connections.get_mut(&addr) else {
            return false;
        };
        let active = connection.player.effects.has(kind);
        connection.remove_effect(kind);
        active
    }

    fn add_player_levels(&mut self, addr: SocketAddr, levels: i32) -> Result<i32, String> {
        let Some(connection) = self.connections.get_mut(&addr) else {
            return Err("Player not connected".into());
        };
        let attribute = connection
            .attributes
            .must_get_mut(crate::attribute::ids::EXPERIENCE_LEVEL);
        let level = (attribute.current_value as i32 + levels).clamp(0, 24791);
        attribute.set_value(level as f32, true);
        Ok(level)
    }

    fn start_riding(&mut self, rider: u64, ride: u64) -> bool {
        let Some(addr) = self.player_addr_by_entity(rider) else {
            // Mob passager (`entity_interact::mob_riding`).
            let Some(link) =
                crate::entity_interact::mob_riding::mount(self.mob_entities, rider, ride)
            else {
                return false;
            };
            let mut passive = crate::passive_entities::PassiveEntityManager::new();
            crate::entity_interact::mob_riding::announce(
                &mut crate::entity_interact::Ctx {
                    connections: self.connections,
                    raknet: self.raknet,
                    mobs: self.mob_entities,
                    items: self.item_entities,
                    passive: &mut passive,
                    server_state: self.server_state,
                },
                rider,
                ride,
                link,
            );
            return true;
        };
        if self
            .connections
            .get(&addr)
            .is_none_or(|c| c.entity_link.vehicle.is_some())
        {
            return false;
        }
        let Some(mob) = self.mob_entities.get(ride) else {
            return false;
        };
        let has_seat = mob.state.riders.len() < crate::entity_interact::plan::seat_count(mob.kind);
        if crate::entity_interact::plan::ride_text(mob).is_none() || !has_seat {
            return false;
        }
        // La monte n'utilise pas les entités passives : un gestionnaire vide suffit.
        let mut passive = crate::passive_entities::PassiveEntityManager::new();
        crate::entity_interact::riding::mount(
            &mut crate::entity_interact::Ctx {
                connections: self.connections,
                raknet: self.raknet,
                mobs: self.mob_entities,
                items: self.item_entities,
                passive: &mut passive,
                server_state: self.server_state,
            },
            addr,
            ride,
        );
        self.connections
            .get(&addr)
            .is_some_and(|c| c.entity_link.vehicle == Some(ride))
    }

    fn stop_riding(&mut self, rider: u64) -> bool {
        let Some(addr) = self.player_addr_by_entity(rider) else {
            return self.dismount_mob(rider);
        };
        if self
            .connections
            .get(&addr)
            .is_none_or(|c| c.entity_link.vehicle.is_none())
        {
            return false;
        }
        let mut passive = crate::passive_entities::PassiveEntityManager::new();
        crate::entity_interact::riding::dismount(
            &mut crate::entity_interact::Ctx {
                connections: self.connections,
                raknet: self.raknet,
                mobs: self.mob_entities,
                items: self.item_entities,
                passive: &mut passive,
                server_state: self.server_state,
            },
            addr,
        );
        true
    }

    fn evict_riders(&mut self, ride: u64) -> bool {
        let mob_riders = crate::entity_interact::mob_riding::mob_riders(self.mob_entities, ride);
        // Tous descendent (pas de `any`, qui s'arrêterait au premier).
        let evicted_mobs = mob_riders
            .into_iter()
            .map(|rider| self.dismount_mob(rider))
            .filter(|done| *done)
            .count()
            > 0;
        let riders: Vec<SocketAddr> = self
            .connections
            .iter()
            .filter(|(_, c)| c.entity_link.vehicle == Some(ride))
            .map(|(addr, _)| *addr)
            .collect();
        for addr in &riders {
            let mut passive = crate::passive_entities::PassiveEntityManager::new();
            crate::entity_interact::riding::dismount(
                &mut crate::entity_interact::Ctx {
                    connections: self.connections,
                    raknet: self.raknet,
                    mobs: self.mob_entities,
                    items: self.item_entities,
                    passive: &mut passive,
                    server_state: self.server_state,
                },
                *addr,
            );
        }
        !riders.is_empty() || evicted_mobs
    }

    fn drop_items(&mut self, position: [f64; 3], dimension: i32, items: Vec<ItemStack>) {
        // `/loot spawn` sur BDS 1.26.70.3 (suites `butin-*`) : objets au coin du bloc visé, avec l'élan d'un objet
        // lâché.
        let position = position.map(|v| v.floor() as f32);
        for item in items {
            self.spawn_world_item_entity(
                PendingItemEntitySpawn::with_scatter(item, position).with_dimension(dimension),
            );
        }
    }

    fn set_blocks(&mut self, changes: &[([i32; 3], u32)], batch: bool, destroy: bool) -> u32 {
        use super::block_writes::{self, BlockGrid};
        use crate::block::bed;

        /// Le monde de la commande, vu par `block_writes`.
        struct CacheGrid<'c>(&'c mut crate::world::chunk_cache::ChunkCache);
        impl BlockGrid for CacheGrid<'_> {
            fn get(&mut self, pos: [i32; 3]) -> u32 {
                self.0.get_block(pos[0], pos[1], pos[2])
            }
            fn set(&mut self, pos: [i32; 3], id: u32) {
                self.0.set_block(pos[0], pos[1], pos[2], id);
                // BDS ne met à jour que les voisins du bloc posé (`block::support`) ; un liquide posé ne coule
                // pas avant un changement de ses voisins.
                if crate::liquid_flow::Liquid::from_id(id).is_some() {
                    self.0.block_updates.no_self_update.insert(pos);
                } else {
                    self.0.block_updates.command_placed.insert(pos);
                }
            }
        }

        // Écriture sous un seul verrou ; les envois suivent, verrou relâché.
        let drops = self.server_state.game_rules.bool("doTileDrops");
        let (writes, broken_drops, bed_entities, command_tiles) = {
            let Ok(mut cache) = self.chunk_cache.lock() else {
                return 0;
            };
            let mut writes = {
                let mut grid = CacheGrid(&mut cache);
                block_writes::apply(&mut grid, changes, batch, destroy)
            };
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
                        let short = crate::block::state::short_name(entry.1);
                        let count = if crate::block::support::command_sent_twice(short) {
                            2
                        } else {
                            1
                        };
                        std::iter::repeat_n(entry, count)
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
            // Lit posé par commande : block entity rouge sur chaque moitié (BDS).
            let mut bed_entities = Vec::new();
            for &pos in &writes.beds {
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
            (writes, broken_drops, bed_entities, command_tiles)
        };
        if writes.entries.is_empty() {
            return writes.changed;
        }
        for (broken, stacks) in writes.broken.iter().zip(broken_drops) {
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

    fn world_state(&mut self) -> &mut crate::world::tick::WorldState {
        self.world_state
    }

    fn game_tick(&self) -> u64 {
        self.server_state.command_state.game_tick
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

    fn reload_config(&mut self) -> Result<(), String> {
        let path = "server.toml";
        if !std::path::Path::new(path).exists() {
            return Err(format!("{path} absent"));
        }
        let (config, notes) = crate::config::ServerConfig::load(path);
        notes.flush();
        // shortcut: seuls le MOTD et le nombre de joueurs maximum changent à chaud ; port, monde, distance de vue et générateur demandent un redémarrage, à reprendre si l'un d'eux doit changer à chaud.
        self.server_state.server_motd = config.server.motd.clone();
        self.set_max_players(config.server.max_players);
        tracing::info!(
            "server.toml relu : motd « {} », {} joueurs maximum",
            config.server.motd,
            config.server.max_players
        );
        Ok(())
    }

    fn set_max_players(&mut self, max: u32) {
        self.server_state.max_players = max;
        self.server_state.slots.set_max(max);
        let mut motd = self.raknet.motd();
        motd.name = self.server_state.server_motd.clone();
        motd.max_players = max;
        self.raknet.set_motd(motd);
    }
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

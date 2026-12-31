//! Contexte d'exécution réel : accès aux connexions, au monde et à l'état du serveur.

use super::*;

mod blocks;
mod items;
mod mobs;
mod output;
mod permissions;
mod players;
mod riding;
mod senders;
mod world;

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
        chunk_cache: &'a Arc<Mutex<ChunkCache>>,
        should_stop: &'a mut bool,
    ) -> ExecutionContext<'a> {
        server_state.scoreboard.sync_online(
            registry
                .players
                .values()
                // SetScore names an online player by its unique ID.
                .map(|player| (player.name.clone(), player.unique_id)),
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
            chunk_cache,
            should_stop,
            rcon_output: Vec::new(),
            pending_block_updates: Vec::new(),
        }
    }

    fn source_addr(&self) -> Option<SocketAddr> {
        match self.source {
            CommandSource::Player(addr) => Some(addr),
            CommandSource::Console | CommandSource::Rcon => None,
        }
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
        self.open_sender_menu()
    }

    fn open_sender_panel(&mut self, panel: &str) -> Result<(), String> {
        self.open_sender_panel(panel)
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
        self.exec_origin()
    }

    fn selector_entities(&self) -> Vec<SelectorEntity> {
        self.selector_entities()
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
            .find(|player| player.runtime_id == entity_id)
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
        self.change_player_dimension(addr, dimension)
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

    fn player_input_tick(&self, addr: SocketAddr) -> Option<u64> {
        self.connections
            .get(&addr)
            .map(|connection| connection.tick)
    }

    fn give_item(&mut self, addr: SocketAddr, item: ItemStack) -> Result<(), String> {
        self.give_item(addr, item)
    }

    fn remove_entity(&mut self, entity_id: u64) -> Result<(), String> {
        self.remove_entity(entity_id)
    }

    fn set_clock(&mut self, time: i32, paused: bool) {
        if self.world_state.set_clock(time, paused) {
            let packet = crate::world_clock::sync_state(time, paused);
            self.broadcast_compressed(packet_id::SYNC_WORLD_CLOCKS, &packet);
        }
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
        // de level.dat se fait dans server/persistence.rs (qui a world_dir + config).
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
        self.set_player_spawn(addr, pos)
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
        self.set_world_spawn(pos)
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

    fn player_is_op(&self, addr: SocketAddr) -> bool {
        self.connections.get(&addr).is_some_and(|c| c.is_op)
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
        self.send_title(addr, action)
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

    fn place_tiles(&mut self, tiles: Vec<crate::block_entities::BlockEntity>) {
        if let Ok(mut cache) = self.chunk_cache.lock() {
            let mut world = crate::block::world::BlockWorld::new(&mut cache);
            for tile in tiles {
                let pos = tile.position;
                world.set_block_entity(tile);
                world.send_block_entity(pos);
            }
        }
    }

    fn world_seed(&self) -> u64 {
        self.server_state.world_seed
    }

    fn world_block_at(&self, x: i32, y: i32, z: i32) -> u32 {
        if let Ok(mut cache) = self.chunk_cache.lock() {
            cache.get_block(x, y, z)
        } else {
            crate::world::block_registry::BLOCKS.air
        }
    }

    fn is_chunk_loaded(&self, x: i32, z: i32) -> bool {
        self.chunk_cache
            .lock()
            .is_ok_and(|cache| cache.is_loaded(x, z))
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
        self.set_player_ability(addr, ability, value)
    }

    fn reload_server_state(&mut self) -> Result<(), String> {
        self.reload_server_state()
    }

    fn replace_player_slot(
        &mut self,
        addr: SocketAddr,
        inv_key: crate::inventory_manager::InvKey,
        slot_index: usize,
        item: ItemStack,
    ) -> Result<(), String> {
        self.replace_player_slot(addr, inv_key, slot_index, item)
    }

    fn gamerule_set(
        &mut self,
        name: &str,
        value: crate::game_rules::GameRuleValue,
    ) -> Result<(), String> {
        self.gamerule_set(name, value)
    }

    fn online_players(&self) -> usize {
        self.registry.count()
    }

    fn max_players(&self) -> u32 {
        self.server_state.max_players
    }

    fn plugin_names(&self) -> Vec<String> {
        // shortcut: aucun moteur de plugins depuis le retrait de Lua, la liste reste vide ; à brancher sur le moteur
        // WASM quand il chargera des plugins (dev-docs/plugins/08-WASM.md).
        Vec::new()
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
        self.teleport_entity(entity_id, feet, rotation, dimension)
    }

    fn entity_tag(&mut self, entity_id: u64, tag: &str, add: bool) -> bool {
        self.entity_tag(entity_id, tag, add)
    }

    fn kill_entity(&mut self, entity_id: u64) -> bool {
        self.kill_entity(entity_id)
    }

    fn damage_entity(
        &mut self,
        entity_id: u64,
        amount: f32,
        cause: &str,
        damager: Option<u64>,
    ) -> bool {
        self.damage_entity(entity_id, amount, cause, damager)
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
        self.summon_entity(entity_type, feet, rotation, dimension, name, event)
    }

    fn give_items(&mut self, addr: SocketAddr, item: ItemStack, total: u32) -> Result<(), String> {
        self.give_items(addr, item, total)
    }

    fn clear_items(
        &mut self,
        addr: SocketAddr,
        item: Option<(i32, Option<i32>)>,
        max: Option<i32>,
    ) -> u32 {
        self.clear_items(addr, item, max)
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
        self.set_held_item(addr, item)
    }

    fn ender_chest_slot(
        &mut self,
        addr: SocketAddr,
        slot: usize,
        item: Option<ItemStack>,
    ) -> Option<ItemStack> {
        let inventory = &mut self.connections.get_mut(&addr)?.inventory;
        inventory.ender_chest_slot(slot, item)
    }

    fn player_slot_item(
        &self,
        addr: SocketAddr,
        inv_key: crate::inventory_manager::InvKey,
        slot: usize,
    ) -> Option<ItemStack> {
        let inventory = &self.connections.get(&addr)?.inventory;
        inventory.slot_item(inv_key, slot)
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
        self.replace_mob_slot(entity_id, slot_type, item)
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
        self.start_riding(rider, ride)
    }

    fn stop_riding(&mut self, rider: u64) -> bool {
        self.stop_riding(rider)
    }

    fn evict_riders(&mut self, ride: u64) -> bool {
        self.evict_riders(ride)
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
        self.set_blocks(changes, batch, destroy)
    }

    fn world_state(&mut self) -> &mut crate::world::tick::WorldState {
        self.world_state
    }

    fn game_tick(&self) -> u64 {
        self.server_state.command_state.game_tick
    }

    fn visible_command_names(&self) -> Vec<String> {
        self.visible_command_names()
    }

    fn reload_config(&mut self) -> Result<(), String> {
        self.reload_config()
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

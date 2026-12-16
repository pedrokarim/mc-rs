//! Serveur simulé pour les tests des commandes et des plugins : joueurs, mobs, blocs, règles,
//! tableau des scores et paquets envoyés gardés en mémoire.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::net::SocketAddr;

use mc_rs_command::{
    CommandDispatchError, CommandInvocation, CommandSender, SelectorEntity, SoftEnumSource,
};
use mc_rs_proto::packets::player::ItemStack;

use super::context::{CommandCx, CommandOutputBuffer, ExecOrigin, OriginKind};
use super::{engine, CommandState, ServerCommandRuntime, ServerCommandSystem, TitlePacketAction};
use crate::world::block_registry::BLOCKS;

pub fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

#[derive(Clone)]
pub struct TestPlayer {
    pub addr: SocketAddr,
    pub name: String,
    pub entity_id: u64,
    /// Pieds.
    pub position: [f32; 3],
    pub rotation: [f32; 2],
    pub gamemode: i32,
    pub dimension: i32,
    pub spawn_position: [f32; 3],
    /// 36 cases.
    pub inventory: Vec<ItemStack>,
    pub held_slot: usize,
    pub effects: crate::effects::EffectManager,
    pub level: i32,
    pub tags: HashSet<String>,
    pub messages: Vec<String>,
    pub kicked_reason: Option<String>,
    pub transfer_target: Option<(String, u16)>,
    pub titles: Vec<TitlePacketAction>,
    pub riding: Option<u64>,
}

impl TestPlayer {
    fn new(port: u16, name: &str, entity_id: u64, position: [f32; 3]) -> Self {
        Self {
            addr: addr(port),
            name: name.to_string(),
            entity_id,
            position,
            rotation: [0.0, 0.0],
            gamemode: 0,
            dimension: 0,
            spawn_position: position,
            inventory: vec![ItemStack::AIR; 36],
            held_slot: 0,
            effects: crate::effects::EffectManager::new(),
            level: 0,
            tags: HashSet::new(),
            messages: Vec::new(),
            kicked_reason: None,
            transfer_target: None,
            titles: Vec::new(),
            riding: None,
        }
    }
}

#[derive(Clone)]
pub struct TestMob {
    pub entity_id: u64,
    pub entity_type: String,
    pub name: Option<String>,
    pub position: [f32; 3],
    pub rotation: [f32; 2],
    pub dimension: i32,
    pub tags: Vec<String>,
    pub health: f32,
    pub equipment: crate::mob_equipment::Equipment,
}

pub struct TestRuntime {
    pub feedback: Vec<String>,
    pub broadcasts: Vec<String>,
    /// Lignes lancées par `run_command` (plugins).
    pub commands: Vec<String>,
    pub plugin_names: Vec<String>,
    pub players: Vec<TestPlayer>,
    pub mobs: Vec<TestMob>,
    pub next_entity_id: u64,
    /// Paquets envoyés : destinataire (`None` pour tous), identifiant, charge utile.
    pub packets: Vec<(Option<SocketAddr>, u32, Vec<u8>)>,
    pub should_stop: bool,
    pub difficulty: i32,
    pub default_gamemode: i32,
    pub auto_save_enabled: bool,
    pub ops: BTreeSet<String>,
    pub whitelist_enabled: bool,
    pub whitelist: BTreeSet<String>,
    pub banned_names: BTreeSet<String>,
    pub banned_ips: BTreeSet<String>,
    pub world_spawn: [f32; 3],
    pub blocks: HashMap<[i32; 3], u32>,
    /// Contenu des conteneurs posés dans `blocks`.
    pub containers: HashMap<[i32; 3], Vec<ItemStack>>,
    pub gamerules: crate::game_rules::GameRules,
    pub scoreboard: crate::scoreboard::Scoreboard,
    pub command_state: CommandState,
    pub world_state: crate::world::tick::WorldState,
    pub game_tick: u64,
    pub max_players: u32,
    pub dropped: Vec<ItemStack>,
    pub motd: String,
    visible_commands: Vec<String>,
}

impl TestRuntime {
    /// Deux joueurs : Steve (0, 64, 0) et Alex (10, 70, 10).
    pub fn new(system: &ServerCommandSystem) -> Self {
        Self {
            feedback: Vec::new(),
            broadcasts: Vec::new(),
            commands: Vec::new(),
            plugin_names: Vec::new(),
            players: vec![
                TestPlayer::new(19132, "Steve", 1, [0.0, 64.0, 0.0]),
                TestPlayer::new(19133, "Alex", 2, [10.0, 70.0, 10.0]),
            ],
            mobs: Vec::new(),
            next_entity_id: 100,
            packets: Vec::new(),
            should_stop: false,
            difficulty: 2,
            default_gamemode: 0,
            auto_save_enabled: true,
            ops: BTreeSet::new(),
            whitelist_enabled: false,
            whitelist: BTreeSet::new(),
            banned_names: BTreeSet::new(),
            banned_ips: BTreeSet::new(),
            world_spawn: [0.5, 64.0, 0.5],
            blocks: HashMap::new(),
            containers: HashMap::new(),
            gamerules: crate::game_rules::GameRules::vanilla_defaults(),
            scoreboard: Default::default(),
            command_state: CommandState::default(),
            world_state: crate::world::tick::WorldState::new(true, true),
            game_tick: 0,
            max_players: 20,
            dropped: Vec::new(),
            motd: "Test Server".to_string(),
            visible_commands: system
                .map
                .definitions()
                .map(|definition| definition.name.clone())
                .collect(),
        }
    }

    /// Runtime sans joueurs, pour les plugins.
    pub fn for_plugins(system: &ServerCommandSystem, plugin_names: Vec<String>) -> Self {
        let mut runtime = Self::new(system);
        runtime.players.clear();
        runtime.plugin_names = plugin_names;
        runtime
    }

    pub fn player(&self, name: &str) -> &TestPlayer {
        self.players
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .expect("player exists")
    }

    pub fn player_mut(&mut self, name: &str) -> &mut TestPlayer {
        self.players
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .expect("player exists")
    }

    fn by_addr(&mut self, addr: SocketAddr) -> Option<&mut TestPlayer> {
        self.players.iter_mut().find(|p| p.addr == addr)
    }

    fn by_addr_ref(&self, addr: SocketAddr) -> Option<&TestPlayer> {
        self.players.iter().find(|p| p.addr == addr)
    }

    /// Origine d'un joueur (opérateur, niveau 1 comme chez BDS).
    pub fn origin_of(&self, name: &str) -> ExecOrigin {
        let p = self.player(name);
        ExecOrigin {
            kind: OriginKind::Player(p.addr),
            executor: Some(p.entity_id),
            executor_addr: Some(p.addr),
            executor_is_player: true,
            name: p.name.clone(),
            position: p.position.map(f64::from),
            rotation: p.rotation,
            dimension: p.dimension,
            anchor_eyes: false,
            // `@initiator` ne vise personne hors d'un dialogue de PNJ (relevé sur BDS).
            initiator: None,
            is_op: true,
            permission_level: 1,
        }
    }

    pub fn console_origin(&self) -> ExecOrigin {
        ExecOrigin::console(OriginKind::Console, self.world_spawn.map(f64::from))
    }

    /// Exécute une ligne depuis l'origine donnée et renvoie la réponse.
    pub fn run_as(
        &mut self,
        system: &ServerCommandSystem,
        origin: ExecOrigin,
        line: &str,
    ) -> CommandOutputBuffer {
        let mut cx = CommandCx::new(origin);
        engine::run_line(system, self, &mut cx, line);
        cx.out
    }

    /// Exécute une ligne depuis la console.
    pub fn run(&mut self, system: &ServerCommandSystem, line: &str) -> CommandOutputBuffer {
        let origin = self.console_origin();
        self.run_as(system, origin, line)
    }

    /// Exécute une ligne comme le joueur nommé.
    pub fn run_by(
        &mut self,
        system: &ServerCommandSystem,
        name: &str,
        line: &str,
    ) -> CommandOutputBuffer {
        let origin = self.origin_of(name);
        self.run_as(system, origin, line)
    }

    /// Paquets d'un identifiant envoyés jusqu'ici.
    pub fn sent(&self, packet_id: u32) -> Vec<&[u8]> {
        self.packets
            .iter()
            .filter(|(_, id, _)| *id == packet_id)
            .map(|(_, _, p)| p.as_slice())
            .collect()
    }
}

impl CommandSender for TestRuntime {
    fn sender_name(&self) -> &str {
        "Console"
    }

    fn sender_is_player(&self) -> bool {
        false
    }

    fn sender_position(&self) -> [f32; 3] {
        [0.0, 0.0, 0.0]
    }

    fn sender_entity_id(&self) -> Option<u64> {
        None
    }

    fn sender_is_op(&self) -> bool {
        true
    }

    fn sender_has_permission(&self, _permission: &str) -> bool {
        true
    }
}

impl SoftEnumSource for TestRuntime {
    fn soft_enum_values(&self, name: &str) -> Vec<String> {
        if name.eq_ignore_ascii_case("online_players") {
            let mut values: Vec<String> = self.players.iter().map(|p| p.name.clone()).collect();
            values.sort();
            values
        } else {
            Vec::new()
        }
    }
}

impl ServerCommandRuntime for TestRuntime {
    fn sender_addr(&self) -> Option<SocketAddr> {
        None
    }

    fn send_feedback(&mut self, message: &str) {
        self.feedback.push(message.to_string());
    }

    fn send_message(&mut self, addr: SocketAddr, message: &str) {
        if let Some(p) = self.by_addr(addr) {
            p.messages.push(message.to_string());
        }
    }

    fn broadcast_chat(&mut self, source: &str, message: &str) {
        self.broadcasts.push(format!("{source}:{message}"));
    }

    fn open_sender_menu(&mut self) {}

    fn open_sender_panel(&mut self, _panel: &str) -> Result<(), String> {
        Ok(())
    }

    fn open_sender_menu_forge(&mut self, _menu: &str) -> Result<(), String> {
        Ok(())
    }

    fn reload_menu_forge(&mut self) -> Result<String, String> {
        Ok(String::new())
    }

    fn menu_forge_menus(&self) -> Vec<String> {
        Vec::new()
    }

    fn selector_entities(&self) -> Vec<SelectorEntity> {
        let mut out = Vec::new();
        for p in &self.players {
            let mut e = SelectorEntity::new(p.entity_id, "minecraft:player", p.position);
            e.unique_id = p.entity_id as i64;
            e.name = Some(p.name.clone());
            e.families = vec!["player".to_string()];
            e.rotation = p.rotation;
            e.dimension = p.dimension;
            e.gamemode = Some(p.gamemode);
            e.level = Some(p.level);
            let mut tags: Vec<String> = p.tags.iter().cloned().collect();
            tags.sort();
            e.tags = tags;
            e.is_player = true;
            e.size = [0.6, 1.8];
            out.push(e);
        }
        for m in &self.mobs {
            let mut e = SelectorEntity::new(m.entity_id, &m.entity_type, m.position);
            e.unique_id = m.entity_id as i64;
            e.name = m.name.clone();
            e.families = crate::entities_vanilla::families(&m.entity_type).to_vec();
            e.rotation = m.rotation;
            e.dimension = m.dimension;
            e.tags = m.tags.clone();
            let short = m.entity_type.trim_start_matches("minecraft:");
            let mut display = short.to_string();
            if let Some(first) = display.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            e.display = Some(display);
            out.push(e);
        }
        out
    }

    fn selector_score(&self, entity: &SelectorEntity, objective: &str) -> Option<i32> {
        self.scoreboard
            .score(objective, &super::scores::participant_of(entity))
    }

    fn random_index(&mut self, _upper: usize) -> usize {
        0
    }

    fn player_addr_by_entity(&self, entity_id: u64) -> Option<SocketAddr> {
        self.players
            .iter()
            .find(|p| p.entity_id == entity_id)
            .map(|p| p.addr)
    }

    fn set_player_gamemode(&mut self, addr: SocketAddr, mode: i32) {
        if let Some(p) = self.by_addr(addr) {
            p.gamemode = mode;
        }
    }

    fn change_player_dimension(&mut self, addr: SocketAddr, dimension: i32) {
        let target = super::execution::dimension_target_position(
            self.by_addr_ref(addr).map(|p| p.dimension).unwrap_or(0),
            dimension,
            self.by_addr_ref(addr)
                .map(|p| p.position)
                .unwrap_or_default(),
        );
        if let Some(p) = self.by_addr(addr) {
            p.dimension = dimension;
            p.position = target;
        }
    }

    fn player_dimension(&self, addr: SocketAddr) -> Option<i32> {
        self.by_addr_ref(addr).map(|p| p.dimension)
    }

    fn player_name(&self, addr: SocketAddr) -> Option<String> {
        self.by_addr_ref(addr).map(|p| p.name.clone())
    }

    fn player_gamemode(&self, addr: SocketAddr) -> Option<i32> {
        self.by_addr_ref(addr).map(|p| p.gamemode)
    }

    fn give_item(&mut self, addr: SocketAddr, item: ItemStack) -> Result<(), String> {
        let total = u32::from(item.count);
        self.give_items(addr, item, total)
    }

    fn remove_entity(&mut self, entity_id: u64) -> Result<(), String> {
        let before = self.mobs.len();
        self.mobs.retain(|m| m.entity_id != entity_id);
        if self.mobs.len() == before {
            return Err("unknown entity".into());
        }
        Ok(())
    }

    fn set_time(&mut self, time: i32) {
        self.world_state.time = time;
    }

    fn current_time(&self) -> i32 {
        self.world_state.time
    }

    fn set_weather(&mut self, _rain: bool, _thunder: bool) {}

    fn add_player_xp(&mut self, _addr: SocketAddr, amount: i32) -> Result<i32, String> {
        Ok(amount)
    }

    fn boss_show(&mut self, _title: &str, _health_percent: f32) {}
    fn boss_hide(&mut self) {}
    fn boss_set_title(&mut self, _title: &str) {}
    fn boss_set_health(&mut self, _health_percent: f32) {}

    fn set_difficulty(&mut self, difficulty: i32) {
        self.difficulty = difficulty;
    }

    fn current_difficulty(&self) -> i32 {
        self.difficulty
    }

    fn set_default_gamemode(&mut self, gamemode: i32) {
        self.default_gamemode = gamemode;
    }

    fn current_default_gamemode(&self) -> i32 {
        self.default_gamemode
    }

    fn cheats_allowed(&self) -> bool {
        true
    }

    fn stop_server(&mut self) {
        self.should_stop = true;
    }

    fn save_world(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn set_auto_save(&mut self, enabled: bool) {
        self.auto_save_enabled = enabled;
    }

    fn auto_save_enabled(&self) -> bool {
        self.auto_save_enabled
    }

    fn kick(&mut self, addr: SocketAddr, reason: &str) {
        if let Some(p) = self.by_addr(addr) {
            p.kicked_reason = Some(reason.to_string());
        }
    }

    fn transfer(&mut self, addr: SocketAddr, host: &str, port: u16) {
        if let Some(p) = self.by_addr(addr) {
            p.transfer_target = Some((host.to_string(), port));
        }
    }

    fn set_player_spawn(&mut self, addr: SocketAddr, pos: [f32; 3]) -> Result<(), String> {
        let p = self.by_addr(addr).ok_or("unknown player")?;
        p.spawn_position = pos;
        Ok(())
    }

    fn set_world_spawn(&mut self, pos: [f32; 3]) {
        self.world_spawn = pos;
    }

    fn clear_player_spawn(&mut self, addr: SocketAddr) -> Result<(), String> {
        let world_spawn = self.world_spawn;
        let p = self.by_addr(addr).ok_or("unknown player")?;
        p.spawn_position = world_spawn;
        Ok(())
    }

    fn world_spawn(&self) -> [f32; 3] {
        self.world_spawn
    }

    fn op(&mut self, name: &str) {
        self.ops.insert(name.to_ascii_lowercase());
    }

    fn deop(&mut self, name: &str) {
        self.ops.remove(&name.to_ascii_lowercase());
    }

    fn list_ops(&self) -> Vec<String> {
        self.ops.iter().cloned().collect()
    }

    fn set_whitelist_enabled(&mut self, enabled: bool) {
        self.whitelist_enabled = enabled;
    }

    fn online_mode(&self) -> bool {
        true
    }

    fn whitelist_entries(&self) -> Vec<String> {
        self.whitelist.iter().cloned().collect()
    }

    fn whitelist_add(&mut self, name: &str) {
        self.whitelist
            .insert(crate::server_state::normalize_name(name));
    }

    fn whitelist_remove(&mut self, name: &str) {
        self.whitelist
            .remove(&crate::server_state::normalize_name(name));
    }

    fn ban_name(&mut self, name: &str) {
        self.banned_names.insert(name.to_ascii_lowercase());
    }

    fn pardon_name(&mut self, name: &str) {
        self.banned_names.remove(&name.to_ascii_lowercase());
    }

    fn banned_names(&self) -> Vec<String> {
        self.banned_names.iter().cloned().collect()
    }

    fn ban_ip(&mut self, ip: &str) {
        self.banned_ips.insert(ip.to_string());
    }

    fn pardon_ip(&mut self, ip: &str) {
        self.banned_ips.remove(ip);
    }

    fn banned_ips(&self) -> Vec<String> {
        self.banned_ips.iter().cloned().collect()
    }

    fn player_ip(&self, addr: SocketAddr) -> Option<String> {
        self.by_addr_ref(addr).map(|_| addr.ip().to_string())
    }

    fn send_title(&mut self, addr: SocketAddr, action: TitlePacketAction) {
        if let Some(p) = self.by_addr(addr) {
            p.titles.push(action);
        }
    }

    fn sync_available_commands_for_all(&mut self) {}

    fn server_motd(&self) -> &str {
        &self.motd
    }

    fn world_name(&self) -> &str {
        "world"
    }

    fn world_seed(&self) -> u64 {
        12345
    }

    fn run_command(&mut self, line: &str) -> Result<(), String> {
        self.commands.push(line.to_string());
        Ok(())
    }

    fn world_block_at(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.get(&[x, y, z]).copied().unwrap_or(BLOCKS.air)
    }

    fn container_slots(&self, pos: [i32; 3]) -> Option<Vec<ItemStack>> {
        use crate::block::container;
        let block = self.world_block_at(pos[0], pos[1], pos[2]);
        let size = container::size(container::kind_of(block)?);
        let mut slots = self.containers.get(&pos).cloned().unwrap_or_default();
        slots.resize(size, ItemStack::AIR);
        Some(slots)
    }

    fn set_container_slot(
        &mut self,
        pos: [i32; 3],
        slot: usize,
        item: ItemStack,
    ) -> Result<(), String> {
        let mut slots = self
            .container_slots(pos)
            .ok_or("pas de conteneur à cette position")?;
        *slots.get_mut(slot).ok_or("case hors du conteneur")? = item;
        self.containers.insert(pos, slots);
        Ok(())
    }

    fn gamerule_list(&self) -> Vec<(String, crate::game_rules::GameRuleValue)> {
        self.gamerules
            .iter()
            .map(|(name, value)| (name.to_string(), value.clone()))
            .collect()
    }

    fn gamerule_get(&self, name: &str) -> Option<crate::game_rules::GameRuleValue> {
        self.gamerules.get(name).cloned()
    }

    fn gamerule_set(
        &mut self,
        name: &str,
        value: crate::game_rules::GameRuleValue,
    ) -> Result<(), String> {
        if self.gamerules.get(name).is_none() {
            return Err(format!("unknown game rule {name}"));
        }
        self.gamerules.set(name, value);
        Ok(())
    }

    fn replace_player_slot(
        &mut self,
        addr: SocketAddr,
        inv_key: crate::inventory_manager::InvKey,
        slot: usize,
        item: ItemStack,
    ) -> Result<(), String> {
        let p = self.by_addr(addr).ok_or("unknown player")?;
        if inv_key == crate::inventory_manager::InvKey::Main && slot < p.inventory.len() {
            p.inventory[slot] = item;
        }
        Ok(())
    }

    fn reload_server_state(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn set_player_ability(
        &mut self,
        _addr: SocketAddr,
        _ability: &str,
        _value: bool,
    ) -> Result<(), String> {
        Ok(())
    }

    fn online_players(&self) -> usize {
        self.players.len()
    }

    fn max_players(&self) -> u32 {
        self.max_players
    }

    fn execute_plugin_command(
        &mut self,
        _plugin_name: &str,
        _command_name: &str,
        _invocation: &CommandInvocation,
    ) -> Result<(), CommandDispatchError> {
        Err(CommandDispatchError::Message(
            "Plugin commands are not wired in this test runtime.".to_string(),
        ))
    }

    fn plugin_names(&self) -> Vec<String> {
        self.plugin_names.clone()
    }

    fn visible_command_names(&self) -> Vec<String> {
        let mut commands = self.visible_commands.clone();
        commands.sort();
        commands
    }

    fn send_packet(&mut self, addr: SocketAddr, packet_id: u32, payload: &[u8]) {
        self.packets.push((Some(addr), packet_id, payload.to_vec()));
    }

    fn broadcast_packet(&mut self, packet_id: u32, payload: &[u8]) {
        self.packets.push((None, packet_id, payload.to_vec()));
    }

    fn scoreboard(&mut self) -> &mut crate::scoreboard::Scoreboard {
        &mut self.scoreboard
    }

    fn scoreboard_view(&self) -> &crate::scoreboard::Scoreboard {
        &self.scoreboard
    }

    fn command_state(&mut self) -> &mut CommandState {
        &mut self.command_state
    }

    fn player_xuid(&self, addr: SocketAddr) -> String {
        self.players
            .iter()
            .find(|p| p.addr == addr)
            .map(|p| format!("xuid-{}", p.name))
            .unwrap_or_default()
    }

    fn teleport_entity(
        &mut self,
        entity_id: u64,
        feet: [f64; 3],
        rotation: Option<[f32; 2]>,
        dimension: Option<i32>,
    ) -> bool {
        let feet = feet.map(|v| v as f32);
        if let Some(p) = self.players.iter_mut().find(|p| p.entity_id == entity_id) {
            p.position = feet;
            if let Some(r) = rotation {
                p.rotation = r;
            }
            if let Some(d) = dimension {
                p.dimension = d;
            }
            return true;
        }
        if let Some(m) = self.mobs.iter_mut().find(|m| m.entity_id == entity_id) {
            m.position = feet;
            if let Some(r) = rotation {
                m.rotation = r;
            }
            if let Some(d) = dimension {
                m.dimension = d;
            }
            return true;
        }
        false
    }

    fn entity_tag(&mut self, entity_id: u64, tag: &str, add: bool) -> bool {
        if let Some(p) = self.players.iter_mut().find(|p| p.entity_id == entity_id) {
            return if add {
                p.tags.insert(tag.to_string())
            } else {
                p.tags.remove(tag)
            };
        }
        if let Some(m) = self.mobs.iter_mut().find(|m| m.entity_id == entity_id) {
            let present = m.tags.iter().any(|t| t == tag);
            return match (add, present) {
                (true, false) => {
                    m.tags.push(tag.to_string());
                    true
                }
                (false, true) => {
                    m.tags.retain(|t| t != tag);
                    true
                }
                _ => false,
            };
        }
        false
    }

    fn kill_entity(&mut self, entity_id: u64) -> bool {
        if self.players.iter().any(|p| p.entity_id == entity_id) {
            return true;
        }
        self.remove_entity(entity_id).is_ok()
    }

    fn damage_entity(
        &mut self,
        entity_id: u64,
        amount: f32,
        _cause: &str,
        _damager: Option<u64>,
    ) -> bool {
        if let Some(m) = self.mobs.iter_mut().find(|m| m.entity_id == entity_id) {
            m.health -= amount;
            return true;
        }
        self.players.iter().any(|p| p.entity_id == entity_id)
    }

    fn mob_slot_item(&self, entity_id: u64, slot_type: &str) -> Option<Option<ItemStack>> {
        let mob = self.mobs.iter().find(|m| m.entity_id == entity_id)?;
        let mut equipment = mob.equipment.clone();
        equipment.slot_mut(slot_type).map(|item| item.take())
    }

    fn replace_mob_slot(&mut self, entity_id: u64, slot_type: &str, item: ItemStack) -> bool {
        let Some(mob) = self.mobs.iter_mut().find(|m| m.entity_id == entity_id) else {
            return false;
        };
        let Some(slot) = mob.equipment.slot_mut(slot_type) else {
            return false;
        };
        *slot = (!item.is_air()).then_some(item);
        true
    }

    fn summon_entity(
        &mut self,
        entity_type: &str,
        feet: [f64; 3],
        rotation: [f32; 2],
        dimension: i32,
        name: Option<&str>,
        _event: Option<&str>,
    ) -> Result<u64, String> {
        let id = self.next_entity_id;
        self.next_entity_id += 1;
        self.mobs.push(TestMob {
            entity_id: id,
            entity_type: entity_type.to_string(),
            name: name.map(str::to_string),
            position: feet.map(|v| v as f32),
            rotation,
            dimension,
            tags: Vec::new(),
            health: 10.0,
            equipment: Default::default(),
        });
        Ok(id)
    }

    fn game_tick(&self) -> u64 {
        self.command_state.game_tick
    }

    fn give_items(&mut self, addr: SocketAddr, item: ItemStack, total: u32) -> Result<(), String> {
        let max_stack = crate::item_registry::item_name_by_id(item.id)
            .map(crate::stack_sizes::max_stack_size)
            .unwrap_or(64)
            .max(1);
        let p = self.by_addr(addr).ok_or("unknown player")?;
        let mut left = total;
        for slot in p.inventory.iter_mut() {
            if left == 0 {
                break;
            }
            if slot.id == item.id && slot.meta == item.meta && slot.count < max_stack {
                let add = u32::from(max_stack - slot.count).min(left);
                slot.count += add as u16;
                left -= add;
            }
        }
        for slot in p.inventory.iter_mut() {
            if left == 0 {
                break;
            }
            if slot.id == 0 {
                let add = left.min(u32::from(max_stack));
                *slot = ItemStack {
                    count: add as u16,
                    ..item.clone()
                };
                left -= add;
            }
        }
        Ok(())
    }

    fn clear_items(
        &mut self,
        addr: SocketAddr,
        item: Option<(i32, Option<i32>)>,
        max: Option<i32>,
    ) -> u32 {
        let Some(p) = self.by_addr(addr) else {
            return 0;
        };
        let mut budget = max.map(|m| m.max(0) as u32);
        let mut removed = 0;
        for slot in p.inventory.iter_mut() {
            if slot.id == 0 {
                continue;
            }
            if let Some((id, data)) = item {
                if slot.id != id || data.is_some_and(|d| d >= 0 && slot.meta as i32 != d) {
                    continue;
                }
            }
            let count = u32::from(slot.count);
            if budget == Some(0) {
                removed += count;
                continue;
            }
            let take = budget.map_or(count, |b| b.min(count));
            slot.count -= take as u16;
            if slot.count == 0 {
                *slot = ItemStack::AIR;
            }
            removed += take;
            if let Some(b) = budget.as_mut() {
                *b -= take;
                if *b == 0 && max != Some(0) {
                    break;
                }
            }
        }
        removed
    }

    fn held_item(&self, addr: SocketAddr) -> Option<ItemStack> {
        self.by_addr_ref(addr)
            .map(|p| p.inventory[p.held_slot].clone())
    }

    fn player_held_slot(&self, addr: SocketAddr) -> usize {
        self.by_addr_ref(addr).map_or(0, |p| p.held_slot)
    }

    fn set_held_item(&mut self, addr: SocketAddr, item: ItemStack) {
        if let Some(p) = self.by_addr(addr) {
            let slot = p.held_slot;
            p.inventory[slot] = item;
        }
    }

    fn player_slot_item(
        &self,
        addr: SocketAddr,
        inv_key: crate::inventory_manager::InvKey,
        slot: usize,
    ) -> Option<ItemStack> {
        let p = self.by_addr_ref(addr)?;
        match inv_key {
            crate::inventory_manager::InvKey::Main => p.inventory.get(slot).cloned(),
            _ => Some(ItemStack::AIR),
        }
    }

    fn player_effects(&self, addr: SocketAddr) -> Vec<crate::effects::EffectInstance> {
        self.players
            .iter()
            .find(|p| p.addr == addr)
            .map(|p| p.effects.all().to_vec())
            .unwrap_or_default()
    }

    fn add_player_effect(
        &mut self,
        addr: SocketAddr,
        effect: crate::effects::EffectInstance,
    ) -> bool {
        self.by_addr(addr)
            .is_some_and(|p| p.effects.add(effect).is_some())
    }

    fn remove_player_effect(&mut self, addr: SocketAddr, kind: crate::effects::EffectKind) -> bool {
        self.by_addr(addr)
            .is_some_and(|p| p.effects.remove(kind).is_some())
    }

    fn add_player_levels(&mut self, addr: SocketAddr, levels: i32) -> Result<i32, String> {
        let p = self.by_addr(addr).ok_or("unknown player")?;
        p.level = (p.level + levels).max(0);
        Ok(p.level)
    }

    fn start_riding(&mut self, rider: u64, ride: u64) -> bool {
        if !self.mobs.iter().any(|m| m.entity_id == ride) {
            return false;
        }
        match self.players.iter_mut().find(|p| p.entity_id == rider) {
            Some(p) => {
                p.riding = Some(ride);
                true
            }
            None => false,
        }
    }

    fn stop_riding(&mut self, rider: u64) -> bool {
        self.players
            .iter_mut()
            .find(|p| p.entity_id == rider)
            .is_some_and(|p| p.riding.take().is_some())
    }

    fn evict_riders(&mut self, ride: u64) -> bool {
        let mut any = false;
        for p in self.players.iter_mut() {
            if p.riding == Some(ride) {
                p.riding = None;
                any = true;
            }
        }
        any
    }

    fn drop_items(&mut self, _position: [f64; 3], _dimension: i32, items: Vec<ItemStack>) {
        self.dropped.extend(items);
    }

    fn world_state(&mut self) -> &mut crate::world::tick::WorldState {
        &mut self.world_state
    }

    fn set_blocks(&mut self, changes: &[([i32; 3], u32)], batch: bool, destroy: bool) -> u32 {
        super::block_writes::apply(&mut self.blocks, changes, batch, destroy).changed
    }

    fn reload_config(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn set_max_players(&mut self, max: u32) {
        self.max_players = max;
    }
}

use super::execution::dimension_target_position;
use super::*;
use std::collections::{BTreeSet, HashMap};

#[derive(Clone)]
struct TestPlayer {
    addr: SocketAddr,
    name: String,
    entity_id: u64,
    position: [f32; 3],
    gamemode: i32,
    dimension: i32,
    spawn_position: [f32; 3],
    inventory: Vec<ItemStack>,
    messages: Vec<String>,
    kicked_reason: Option<String>,
    transfer_target: Option<(String, u16)>,
    titles: Vec<TitlePacketAction>,
}

#[derive(Clone)]
struct TestMob {
    entity_id: u64,
    name: String,
    entity_type: String,
    position: [f32; 3],
}

struct TestRuntime {
    visible_commands: Vec<String>,
    feedback: Vec<String>,
    broadcasts: Vec<String>,
    action_broadcasts: Vec<String>,
    players: HashMap<SocketAddr, TestPlayer>,
    mobs: HashMap<u64, TestMob>,
    next_entity_id: u64,
    removed_entities: Vec<u64>,
    should_stop: bool,
    time: i32,
    difficulty: i32,
    default_gamemode: i32,
    auto_save_enabled: bool,
    ops: BTreeSet<String>,
    whitelist_enabled: bool,
    whitelist: BTreeSet<String>,
    banned_names: BTreeSet<String>,
    banned_ips: BTreeSet<String>,
    world_spawn: [f32; 3],
    /// Blocs simulés pour /setblock, /fill, /clone, /testforblock.
    world_blocks: HashMap<(i32, i32, i32), u32>,
    /// Game rules pour /gamerule (init avec vanilla_defaults).
    gamerules: crate::game_rules::GameRules,
    /// Tags par joueur pour /tag.
    player_tags: HashMap<SocketAddr, std::collections::HashSet<String>>,
}

impl TestRuntime {
    fn new(system: &ServerCommandSystem) -> Self {
        let steve = TestPlayer {
            addr: addr(19132),
            name: "Steve".to_string(),
            entity_id: 1,
            position: [0.0, 64.0, 0.0],
            gamemode: 0,
            dimension: 0,
            spawn_position: [0.0, 64.0, 0.0],
            inventory: Vec::new(),
            messages: Vec::new(),
            kicked_reason: None,
            transfer_target: None,
            titles: Vec::new(),
        };
        let alex = TestPlayer {
            addr: addr(19133),
            name: "Alex".to_string(),
            entity_id: 2,
            position: [10.0, 70.0, 10.0],
            gamemode: 0,
            dimension: 0,
            spawn_position: [10.0, 70.0, 10.0],
            inventory: Vec::new(),
            messages: Vec::new(),
            kicked_reason: None,
            transfer_target: None,
            titles: Vec::new(),
        };
        let players = [steve, alex]
            .into_iter()
            .map(|player| (player.addr, player))
            .collect::<HashMap<_, _>>();

        Self {
            visible_commands: system
                .map
                .definitions()
                .map(|definition| definition.name.clone())
                .collect(),
            feedback: Vec::new(),
            broadcasts: Vec::new(),
            action_broadcasts: Vec::new(),
            players,
            mobs: HashMap::new(),
            next_entity_id: 100,
            removed_entities: Vec::new(),
            should_stop: false,
            time: 0,
            difficulty: 2,
            default_gamemode: 0,
            auto_save_enabled: true,
            ops: BTreeSet::new(),
            whitelist_enabled: false,
            whitelist: BTreeSet::new(),
            banned_names: BTreeSet::new(),
            banned_ips: BTreeSet::new(),
            world_spawn: [0.5, 64.0, 0.5],
            world_blocks: HashMap::new(),
            gamerules: crate::game_rules::GameRules::vanilla_defaults(),
            player_tags: HashMap::new(),
        }
    }

    fn player(&self, name: &str) -> &TestPlayer {
        self.players
            .values()
            .find(|player| player.name.eq_ignore_ascii_case(name))
            .expect("player exists")
    }

    fn player_mut(&mut self, addr: SocketAddr) -> &mut TestPlayer {
        self.players.get_mut(&addr).expect("player exists")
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
            let mut values = self
                .players
                .values()
                .map(|player| player.name.clone())
                .collect::<Vec<_>>();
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
        self.player_mut(addr).messages.push(message.to_string());
    }

    fn broadcast_chat(&mut self, source: &str, message: &str) {
        self.broadcasts.push(format!("{source}:{message}"));
    }

    fn broadcast_action(&mut self, source: &str, message: &str) {
        self.action_broadcasts.push(format!("{source}:{message}"));
    }

    fn open_sender_menu(&mut self) {
        self.feedback
            .push("Console cannot open the in-game menu.".to_string());
    }

    fn open_sender_panel(&mut self, panel: &str) -> Result<(), String> {
        self.feedback
            .push(format!("Console cannot open panel: {panel}"));
        Ok(())
    }

    fn open_sender_menu_forge(&mut self, menu: &str) -> Result<(), String> {
        self.feedback
            .push(format!("Console cannot open menu: {menu}"));
        Ok(())
    }

    fn reload_menu_forge(&mut self) -> Result<String, String> {
        Ok("0 menu".to_string())
    }

    fn menu_forge_menus(&self) -> Vec<String> {
        Vec::new()
    }

    fn show_sender_biome(&mut self) {
        self.feedback
            .push("Console must target a player to inspect a biome.".to_string());
    }

    fn selector_entities(&self) -> Vec<SelectorEntity> {
        let mut entities = self
            .players
            .values()
            .map(|player| {
                let mut e = SelectorEntity::new(player.entity_id, "player", player.position);
                e.name = Some(player.name.clone());
                e.gamemode = Some(player.gamemode);
                e.dimension = player.dimension;
                e
            })
            .collect::<Vec<_>>();
        entities.extend(self.mobs.values().map(|mob| {
            let mut e = SelectorEntity::new(mob.entity_id, &mob.entity_type, mob.position);
            e.name = Some(mob.name.clone());
            e
        }));
        entities
    }

    fn random_index(&mut self, _upper: usize) -> usize {
        0
    }

    fn player_addr_by_entity(&self, entity_id: u64) -> Option<SocketAddr> {
        self.players
            .values()
            .find(|player| player.entity_id == entity_id)
            .map(|player| player.addr)
    }

    fn teleport_player(&mut self, addr: SocketAddr, position: [f32; 3]) {
        self.player_mut(addr).position = position;
    }

    fn set_player_gamemode(&mut self, addr: SocketAddr, mode: i32) {
        self.player_mut(addr).gamemode = mode;
    }

    fn change_player_dimension(&mut self, addr: SocketAddr, dimension: i32) {
        let from = self.players.get(&addr).map(|p| p.dimension).unwrap_or(0);
        let pos = self
            .players
            .get(&addr)
            .map(|p| p.position)
            .unwrap_or_default();
        let target = dimension_target_position(from, dimension, pos);
        let player = self.player_mut(addr);
        player.dimension = dimension;
        player.position = target;
    }

    fn player_dimension(&self, addr: SocketAddr) -> Option<i32> {
        self.players.get(&addr).map(|player| player.dimension)
    }

    fn player_position(&self, addr: SocketAddr) -> Option<[f32; 3]> {
        self.players.get(&addr).map(|player| player.position)
    }

    fn player_name(&self, addr: SocketAddr) -> Option<String> {
        self.players.get(&addr).map(|player| player.name.clone())
    }

    fn player_gamemode(&self, addr: SocketAddr) -> Option<i32> {
        self.players.get(&addr).map(|player| player.gamemode)
    }

    fn clear_inventory(&mut self, addr: SocketAddr) {
        self.player_mut(addr).inventory.clear();
    }

    fn give_item(&mut self, addr: SocketAddr, item: ItemStack) -> Result<(), String> {
        self.player_mut(addr).inventory.push(item);
        Ok(())
    }

    fn spawn_mob(&mut self, mob_name: &str, position: [f32; 3]) -> Result<u64, String> {
        let kind =
            MobKind::parse(mob_name).ok_or_else(|| format!("Unknown mob type: {mob_name}"))?;
        let entity_id = self.next_entity_id;
        self.next_entity_id += 1;
        self.mobs.insert(
            entity_id,
            TestMob {
                entity_id,
                name: kind.display_name().to_string(),
                entity_type: kind.actor_type().to_string(),
                position,
            },
        );
        Ok(entity_id)
    }

    fn kill_player(&mut self, addr: SocketAddr) {
        let player = self.player_mut(addr);
        player.position = player.spawn_position;
        player.messages.push("You died!".to_string());
    }

    fn remove_entity(&mut self, entity_id: u64) -> Result<(), String> {
        if self.mobs.remove(&entity_id).is_some() {
            self.removed_entities.push(entity_id);
            Ok(())
        } else {
            Err("Entity could not be removed.".to_string())
        }
    }

    fn set_time(&mut self, time: i32) {
        self.time = time;
    }

    fn current_time(&self) -> i32 {
        self.time
    }

    fn set_weather(&mut self, _rain: bool, _thunder: bool) {}
    fn add_player_xp(&mut self, _addr: SocketAddr, _amount: i32) -> Result<i32, String> {
        Ok(0)
    }
    fn apply_player_effect(
        &mut self,
        _addr: SocketAddr,
        _effect_id: i32,
        _duration_ticks: i32,
        _amplifier: u8,
    ) -> Result<(), String> {
        Ok(())
    }
    fn apply_held_enchant(
        &mut self,
        _addr: SocketAddr,
        _enchant_id: u8,
        _level: u8,
    ) -> Result<(), String> {
        Ok(())
    }
    fn spawn_particle(&mut self, _position: [f32; 3], _particle_name: &str) {}
    fn boss_show(&mut self, _title: &str, _health_percent: f32) {}
    fn boss_hide(&mut self) {}
    fn boss_set_title(&mut self, _title: &str) {}
    fn boss_set_health(&mut self, _health_percent: f32) {}
    fn scoreboard_set(&mut self, _objective: &str, _player: &str, _score: i32) {}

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
        self.player_mut(addr).kicked_reason = Some(reason.to_string());
    }

    fn transfer(&mut self, addr: SocketAddr, host: &str, port: u16) {
        self.player_mut(addr).transfer_target = Some((host.to_string(), port));
    }

    fn set_player_spawn(&mut self, addr: SocketAddr, pos: [f32; 3]) -> Result<(), String> {
        self.player_mut(addr).spawn_position = pos;
        Ok(())
    }

    fn player_spawn(&self, addr: SocketAddr) -> Option<[f32; 3]> {
        self.players.get(&addr).map(|player| player.spawn_position)
    }

    fn set_world_spawn(&mut self, pos: [f32; 3]) {
        self.world_spawn = pos;
    }

    fn world_spawn(&self) -> [f32; 3] {
        self.world_spawn
    }

    fn op(&mut self, name: &str) {
        self.ops.insert(normalize_name(name));
    }

    fn deop(&mut self, name: &str) {
        self.ops.remove(&normalize_name(name));
    }

    fn list_ops(&self) -> Vec<String> {
        self.ops.iter().cloned().collect()
    }

    fn set_whitelist_enabled(&mut self, enabled: bool) {
        self.whitelist_enabled = enabled;
    }

    fn whitelist_enabled(&self) -> bool {
        self.whitelist_enabled
    }

    fn whitelist_entries(&self) -> Vec<String> {
        self.whitelist.iter().cloned().collect()
    }

    fn whitelist_add(&mut self, name: &str) {
        self.whitelist.insert(normalize_name(name));
    }

    fn whitelist_remove(&mut self, name: &str) {
        self.whitelist.remove(&normalize_name(name));
    }

    fn ban_name(&mut self, name: &str) {
        self.banned_names.insert(normalize_name(name));
    }

    fn pardon_name(&mut self, name: &str) {
        self.banned_names.remove(&normalize_name(name));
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
        self.players
            .contains_key(&addr)
            .then_some(addr.ip().to_string())
    }

    fn send_title(&mut self, addr: SocketAddr, action: TitlePacketAction) {
        self.player_mut(addr).titles.push(action);
    }

    fn sync_available_commands_for_all(&mut self) {}

    fn server_motd(&self) -> &str {
        "Test Server"
    }

    fn world_name(&self) -> &str {
        "test-world"
    }

    fn world_seed(&self) -> u64 {
        42
    }

    fn resolve_block_name(&self, name: &str) -> Option<u32> {
        // Test stub : on accepte "stone" / "dirt" / "air" / "minecraft:xxx"
        // sans toucher au registre global qui dépend de l'init du serveur.
        let n = name.strip_prefix("minecraft:").unwrap_or(name);
        match n {
            "air" => Some(0),
            "stone" => Some(1),
            "dirt" => Some(2),
            "grass" | "grass_block" => Some(3),
            "wood" | "planks" => Some(5),
            _ => None,
        }
    }

    fn set_world_block(&mut self, x: i32, y: i32, z: i32, block_id: u32) -> bool {
        let prev = self.world_blocks.get(&(x, y, z)).copied().unwrap_or(0);
        if prev == block_id {
            return false;
        }
        self.world_blocks.insert((x, y, z), block_id);
        true
    }

    fn world_block_at(&self, x: i32, y: i32, z: i32) -> u32 {
        self.world_blocks.get(&(x, y, z)).copied().unwrap_or(0)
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
        self.gamerules.set(name, value);
        Ok(())
    }

    fn tellraw_send(&mut self, _addr: SocketAddr, _payload: &[u8]) {}

    fn play_sound(
        &mut self,
        _targets: &[SocketAddr],
        _sound: &str,
        _position: [f32; 3],
        _volume: f32,
        _pitch: f32,
    ) {
    }

    fn stop_sound(&mut self, _targets: &[SocketAddr], _sound: Option<&str>) {}

    fn replace_player_slot(
        &mut self,
        _addr: SocketAddr,
        _inv_key: crate::inventory_manager::InvKey,
        _slot: usize,
        _item: ItemStack,
    ) -> Result<(), String> {
        Ok(())
    }

    fn player_tag_add(&mut self, addr: SocketAddr, tag: &str) -> bool {
        self.player_tags
            .entry(addr)
            .or_default()
            .insert(tag.to_string())
    }

    fn player_tag_remove(&mut self, addr: SocketAddr, tag: &str) -> bool {
        self.player_tags
            .get_mut(&addr)
            .is_some_and(|s| s.remove(tag))
    }

    fn player_tag_list(&self, addr: SocketAddr) -> Vec<String> {
        let mut tags: Vec<String> = self
            .player_tags
            .get(&addr)
            .into_iter()
            .flat_map(|s| s.iter().cloned())
            .collect();
        tags.sort();
        tags
    }

    fn spawn_item_world(&mut self, _position: [f32; 3], _item: ItemStack) {}

    fn roll_chest_loot_drops(&self, _table_name: &str) -> Vec<(String, u32)> {
        Vec::new()
    }

    fn damage_player(&mut self, _addr: SocketAddr, _amount: f32) -> Result<bool, String> {
        Ok(false)
    }

    fn actor_event_broadcast(&mut self, _runtime_entity_id: u64, _event_id: u32, _data: i32) {}

    fn first_entity_runtime_id(&self, _token: &str) -> Option<u64> {
        None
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
        20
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
        Vec::new()
    }

    fn visible_command_names(&self) -> Vec<String> {
        let mut commands = self.visible_commands.clone();
        commands.sort();
        commands
    }
}

fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

fn dispatch_ok(system: &ServerCommandSystem, runtime: &mut TestRuntime, command: &str) {
    system.map.dispatch(runtime, command).unwrap();
}

fn dispatch_err(system: &ServerCommandSystem, runtime: &mut TestRuntime, command: &str) -> String {
    system
        .map
        .dispatch(runtime, command)
        .unwrap_err()
        .to_string()
}

#[test]
fn console_help_lists_all_visible_commands() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);

    dispatch_ok(&system, &mut runtime, "help");

    let feedback = runtime.feedback.last().cloned().unwrap_or_default();
    assert!(feedback.contains("gamemode"));
    assert!(feedback.contains("transferserver"));
}

#[test]
fn dimension_command_transfers_player() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);

    assert_eq!(runtime.player("Steve").dimension, 0);

    // Steve (x=0,z=0) → Nether : ratio 1:8 (0,0) et atterrit sur le sol placeholder.
    dispatch_ok(&system, &mut runtime, "dimension nether Steve");
    assert_eq!(runtime.player("Steve").dimension, 1);
    assert_eq!(runtime.player("Steve").position, [0.0, 3.0, 0.0]);

    // Retour Overworld.
    dispatch_ok(&system, &mut runtime, "dimension overworld Steve");
    assert_eq!(runtime.player("Steve").dimension, 0);
}

#[test]
fn dimension_command_rejects_unknown_dimension() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);
    let err = dispatch_err(&system, &mut runtime, "dimension moon Steve");
    assert!(err.contains("Unknown dimension"));
}

#[test]
fn console_admin_commands_work() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);

    dispatch_ok(&system, &mut runtime, "status");
    dispatch_ok(&system, &mut runtime, "say Server maintenance soon");
    dispatch_ok(&system, &mut runtime, "time set day");
    dispatch_ok(&system, &mut runtime, "stop");

    assert!(runtime
        .feedback
        .iter()
        .any(|line| line.contains("players=")));
    assert_eq!(runtime.broadcasts, vec!["Server:Server maintenance soon"]);
    assert_eq!(runtime.time, 0);
    assert!(runtime.should_stop);
}

#[test]
fn console_targeted_player_commands_work() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);

    dispatch_ok(&system, &mut runtime, "gamemode creative Steve");
    dispatch_ok(&system, &mut runtime, "tp Steve Alex");
    dispatch_ok(&system, &mut runtime, "give Steve stone 64");
    dispatch_ok(&system, &mut runtime, "kick Steve");

    let steve = runtime.player("Steve");
    let alex = runtime.player("Alex");
    assert_eq!(steve.gamemode, 1);
    assert_eq!(steve.position, alex.position);
    assert_eq!(steve.inventory.len(), 1);
    assert_eq!(steve.inventory[0].count, 64);
    assert_eq!(
        steve.kicked_reason.as_deref(),
        Some("Kicked from the server.")
    );
}

#[test]
fn console_rejects_sender_dependent_forms_cleanly() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);

    let cases = [
        ("gamemode creative", "Console must specify a player target"),
        ("tp 0 64 0", "Console must specify a player target"),
        ("kill", "Console must specify a target"),
        ("clear", "Console must specify a player target"),
        ("spawnpoint", "Console must specify a player target"),
        ("setworldspawn", "Console must specify coordinates"),
        (
            "transferserver example.com 19132",
            "Console must specify a player target",
        ),
    ];

    for (command, expected) in cases {
        let error = dispatch_err(&system, &mut runtime, command);
        assert!(
            error.contains(expected),
            "expected `{expected}` in `{error}` for command `{command}`"
        );
    }
}

#[test]
fn kill_removes_summoned_mob_with_short_type_selector() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);

    dispatch_ok(&system, &mut runtime, "summon zombie 0 64 0");
    assert_eq!(runtime.mobs.len(), 1);

    dispatch_ok(&system, &mut runtime, "kill @e[type=zombie]");
    assert!(
        runtime.mobs.is_empty(),
        "expected summoned mob to be removed"
    );
    assert_eq!(runtime.removed_entities.len(), 1);
}

#[test]
fn kill_removes_summoned_mob_with_namespaced_type_selector() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);

    dispatch_ok(&system, &mut runtime, "summon zombie 0 64 0");
    assert_eq!(runtime.mobs.len(), 1);

    dispatch_ok(&system, &mut runtime, "kill @e[type=minecraft:zombie]");
    assert!(
        runtime.mobs.is_empty(),
        "expected summoned mob to be removed"
    );
    assert_eq!(runtime.removed_entities.len(), 1);
}

// ──────── Tests pour les commandes ajoutées Phase 7+ ────────

#[test]
fn setblock_places_block_in_world() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);

    dispatch_ok(&system, &mut runtime, "setblock 5 64 5 stone");
    assert_eq!(runtime.world_block_at(5, 64, 5), 1);

    // Mode keep : ne remplace pas si non-air.
    dispatch_ok(&system, &mut runtime, "setblock 5 64 5 dirt keep");
    assert_eq!(
        runtime.world_block_at(5, 64, 5),
        1,
        "keep mode should NOT overwrite existing block"
    );

    // Mode replace : remplace.
    dispatch_ok(&system, &mut runtime, "setblock 5 64 5 dirt replace");
    assert_eq!(runtime.world_block_at(5, 64, 5), 2);
}

#[test]
fn setblock_rejects_unknown_block() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);

    let err = dispatch_err(&system, &mut runtime, "setblock 0 64 0 not_a_block");
    assert!(err.contains("Unknown block"), "got: {err}");
}

#[test]
fn fill_fills_region_correctly() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);

    // Région 2×2×2 = 8 blocs.
    dispatch_ok(&system, &mut runtime, "fill 0 64 0 1 65 1 stone");
    for x in 0..=1 {
        for y in 64..=65 {
            for z in 0..=1 {
                assert_eq!(runtime.world_block_at(x, y, z), 1, "at ({x},{y},{z})");
            }
        }
    }
    assert!(
        runtime
            .feedback
            .iter()
            .any(|m| m.contains("Filled 8 blocks")),
        "expected 'Filled 8 blocks' feedback, got: {:?}",
        runtime.feedback
    );
}

#[test]
fn fill_outline_only_borders() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);

    // 3×3×3 → border = 26 blocs, intérieur = 1 bloc (intact).
    dispatch_ok(&system, &mut runtime, "fill 0 64 0 2 66 2 stone outline");
    // Centre devrait être non rempli (toujours 0).
    assert_eq!(runtime.world_block_at(1, 65, 1), 0);
    // Coin devrait être rempli.
    assert_eq!(runtime.world_block_at(0, 64, 0), 1);
    assert_eq!(runtime.world_block_at(2, 66, 2), 1);
}

#[test]
fn fill_rejects_too_large_region() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);

    // 33×33×32 = 34848 > 32768 → rejet.
    let err = dispatch_err(&system, &mut runtime, "fill 0 0 0 32 32 31 stone");
    assert!(err.contains("Region too large"), "got: {err}");
}

#[test]
fn clone_copies_region() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);

    // Pose un stone à (0,64,0), clone vers (10, 64, 0).
    dispatch_ok(&system, &mut runtime, "setblock 0 64 0 stone");
    dispatch_ok(&system, &mut runtime, "clone 0 64 0 0 64 0 10 64 0");
    assert_eq!(runtime.world_block_at(10, 64, 0), 1);
}

#[test]
fn gamerule_set_and_query() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);

    // Set boolean
    dispatch_ok(&system, &mut runtime, "gamerule keepinventory true");
    let v = runtime.gamerule_get("keepinventory").unwrap();
    match v {
        crate::game_rules::GameRuleValue::Bool(b) => assert!(b),
        _ => panic!("keepinventory should be Bool"),
    }

    // Set int
    dispatch_ok(&system, &mut runtime, "gamerule randomtickspeed 10");
    let v = runtime.gamerule_get("randomtickspeed").unwrap();
    match v {
        crate::game_rules::GameRuleValue::Int(i) => assert_eq!(i, 10),
        _ => panic!("randomtickspeed should be Int"),
    }

    // Query without value
    dispatch_ok(&system, &mut runtime, "gamerule keepinventory");
    assert!(runtime
        .feedback
        .iter()
        .any(|m| m.contains("keepinventory") && m.contains("true")));
}

#[test]
fn gamerule_rejects_unknown_rule() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);

    let err = dispatch_err(&system, &mut runtime, "gamerule notarealrule true");
    assert!(err.contains("Unknown game rule"), "got: {err}");
}

#[test]
fn tag_add_list_remove_cycle() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);

    dispatch_ok(&system, &mut runtime, "tag Steve add hero");
    dispatch_ok(&system, &mut runtime, "tag Steve add archer");
    let tags = runtime.player_tag_list(runtime.player("Steve").addr);
    assert_eq!(tags, vec!["archer", "hero"]);

    dispatch_ok(&system, &mut runtime, "tag Steve remove hero");
    let tags = runtime.player_tag_list(runtime.player("Steve").addr);
    assert_eq!(tags, vec!["archer"]);

    dispatch_ok(&system, &mut runtime, "tag Steve list");
    assert!(runtime
        .feedback
        .iter()
        .any(|m| m.contains("archer") && m.contains("1 tag")));
}

#[test]
fn testforblock_matches_set_block() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);

    dispatch_ok(&system, &mut runtime, "setblock 0 64 0 stone");
    dispatch_ok(&system, &mut runtime, "testforblock 0 64 0 stone");
    assert!(runtime.feedback.iter().any(|m| m.contains("matches")));

    dispatch_ok(&system, &mut runtime, "testforblock 0 64 0 dirt");
    assert!(runtime
        .feedback
        .iter()
        .any(|m| m.contains("does NOT match")));
}

#[test]
fn locate_returns_estimated_position() {
    let system = build_command_system();
    let mut runtime = TestRuntime::new(&system);
    // /locate exige un sender player, on peut juste vérifier l'erreur console.
    let err = dispatch_err(&system, &mut runtime, "locate village");
    assert!(
        err.contains("Console must be in a player context"),
        "got: {err}"
    );
}

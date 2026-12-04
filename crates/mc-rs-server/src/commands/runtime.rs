//! Interface entre les commandes et le serveur.

use super::*;

pub const SERVER_VERSION: &str = "mc-rs 0.1.0";

#[derive(Debug, Clone)]
pub enum TitlePacketAction {
    Clear,
    Reset,
    Title(String),
    Subtitle(String),
    Actionbar(String),
    Times {
        fade_in: i32,
        stay: i32,
        fade_out: i32,
    },
}

pub trait ServerCommandRuntime: CommandSender + SoftEnumSource {
    fn sender_addr(&self) -> Option<SocketAddr>;
    fn send_feedback(&mut self, message: &str);
    fn send_message(&mut self, addr: SocketAddr, message: &str);
    fn broadcast_chat(&mut self, source: &str, message: &str);
    fn broadcast_action(&mut self, source: &str, message: &str);
    fn open_sender_menu(&mut self);
    fn open_sender_panel(&mut self, panel: &str) -> Result<(), String>;
    /// Ouvre au joueur le menu Menu Forge `menu` (`/mf open`).
    fn open_sender_menu_forge(&mut self, menu: &str) -> Result<(), String>;
    /// Relit le descripteur Menu Forge (`/mf reload`) : résumé ou erreur.
    fn reload_menu_forge(&mut self) -> Result<String, String>;
    /// Identifiants des menus Menu Forge chargés, triés.
    fn menu_forge_menus(&self) -> Vec<String>;
    fn show_sender_biome(&mut self);
    /// Origine d'exécution de l'expéditeur (position, rotation, dimension).
    fn exec_origin(&self) -> super::context::ExecOrigin {
        let p = self.sender_position();
        let position = [p[0] as f64, p[1] as f64, p[2] as f64];
        match self.sender_addr() {
            Some(addr) => super::context::ExecOrigin {
                kind: super::context::OriginKind::Player(addr),
                executor: self.sender_entity_id(),
                executor_addr: Some(addr),
                executor_is_player: true,
                name: self.sender_name().to_string(),
                position,
                rotation: [0.0, 0.0],
                dimension: 0,
                anchor_eyes: false,
                initiator: self.sender_entity_id(),
                is_op: self.sender_is_op(),
            },
            None => {
                super::context::ExecOrigin::console(super::context::OriginKind::Console, position)
            }
        }
    }
    /// Entités vues par les sélecteurs (joueurs, mobs, items au sol).
    fn selector_entities(&self) -> Vec<SelectorEntity>;
    /// Score d'une entité (`scores={…}`) ; `None` sans score.
    fn selector_score(&self, _entity: &SelectorEntity, _objective: &str) -> Option<i32> {
        None
    }
    /// Items d'un joueur correspondant au filtre `hasitem`.
    fn selector_item_count(
        &self,
        _entity: &SelectorEntity,
        _filter: &mc_rs_command::HasItemFilter,
    ) -> u32 {
        0
    }
    /// Permission d'entrée d'un joueur (`haspermission`) : `Some(true)` si activée.
    fn selector_input_permission(
        &self,
        _entity: &SelectorEntity,
        _permission: &str,
    ) -> Option<bool> {
        Some(true)
    }
    fn random_index(&mut self, upper: usize) -> usize;
    fn player_addr_by_entity(&self, entity_id: u64) -> Option<SocketAddr>;
    fn teleport_player(&mut self, addr: SocketAddr, position: [f32; 3]);
    fn set_player_gamemode(&mut self, addr: SocketAddr, mode: i32);
    /// Transfère un joueur vers une dimension (0=overworld, 1=nether, 2=end).
    fn change_player_dimension(&mut self, addr: SocketAddr, dimension: i32);
    /// Dimension courante d'un joueur (None si hors-ligne).
    fn player_dimension(&self, addr: SocketAddr) -> Option<i32>;
    fn player_position(&self, addr: SocketAddr) -> Option<[f32; 3]>;
    fn player_name(&self, addr: SocketAddr) -> Option<String>;
    fn player_gamemode(&self, addr: SocketAddr) -> Option<i32>;
    fn clear_inventory(&mut self, addr: SocketAddr);
    fn give_item(&mut self, addr: SocketAddr, item: ItemStack) -> Result<(), String>;
    fn spawn_mob(&mut self, mob_name: &str, position: [f32; 3]) -> Result<u64, String>;
    fn kill_player(&mut self, addr: SocketAddr);
    fn remove_entity(&mut self, entity_id: u64) -> Result<(), String>;
    fn set_time(&mut self, time: i32);
    fn current_time(&self) -> i32;
    fn set_weather(&mut self, rain: bool, thunder: bool);
    /// Ajoute `amount` XP (positif) ou retire (négatif) au joueur. Retourne
    /// le nouveau level après application.
    fn add_player_xp(&mut self, addr: SocketAddr, amount: i32) -> Result<i32, String>;
    /// Applique un effet potion sur le joueur. `effect_id` = PMMP MobEffectIds,
    /// `duration_ticks` (20/s), `amplifier` (0 = I, 1 = II, ...).
    fn apply_player_effect(
        &mut self,
        addr: SocketAddr,
        effect_id: i32,
        duration_ticks: i32,
        amplifier: u8,
    ) -> Result<(), String>;
    /// Spawn une particule à la position donnée pour tous les joueurs.
    fn spawn_particle(&mut self, position: [f32; 3], particle_name: &str);
    /// Affiche un boss bar serveur-wide avec titre + health (0..1).
    fn boss_show(&mut self, title: &str, health_percent: f32);
    fn boss_hide(&mut self);
    fn boss_set_title(&mut self, title: &str);
    fn boss_set_health(&mut self, health_percent: f32);
    /// Set un score sur un objectif (créé si nécessaire), display = sidebar.
    fn scoreboard_set(&mut self, objective: &str, player: &str, score: i32);
    /// Ajoute un enchantement au held item du joueur (NBT `ench` list).
    fn apply_held_enchant(
        &mut self,
        addr: SocketAddr,
        enchant_id: u8,
        level: u8,
    ) -> Result<(), String>;
    fn set_difficulty(&mut self, difficulty: i32);
    fn current_difficulty(&self) -> i32;
    fn set_default_gamemode(&mut self, gamemode: i32);
    fn current_default_gamemode(&self) -> i32;
    fn stop_server(&mut self);
    fn save_world(&mut self) -> Result<(), String>;
    fn set_auto_save(&mut self, enabled: bool);
    fn auto_save_enabled(&self) -> bool;
    fn kick(&mut self, addr: SocketAddr, reason: &str);
    fn transfer(&mut self, addr: SocketAddr, host: &str, port: u16);
    fn set_player_spawn(&mut self, addr: SocketAddr, pos: [f32; 3]) -> Result<(), String>;
    fn player_spawn(&self, addr: SocketAddr) -> Option<[f32; 3]>;
    fn set_world_spawn(&mut self, pos: [f32; 3]);
    fn world_spawn(&self) -> [f32; 3];
    fn op(&mut self, name: &str);
    fn deop(&mut self, name: &str);
    fn list_ops(&self) -> Vec<String>;
    fn set_whitelist_enabled(&mut self, enabled: bool);
    fn whitelist_enabled(&self) -> bool;
    fn whitelist_entries(&self) -> Vec<String>;
    fn whitelist_add(&mut self, name: &str);
    fn whitelist_remove(&mut self, name: &str);
    fn ban_name(&mut self, name: &str);
    fn pardon_name(&mut self, name: &str);
    fn banned_names(&self) -> Vec<String>;
    fn ban_ip(&mut self, ip: &str);
    fn pardon_ip(&mut self, ip: &str);
    fn banned_ips(&self) -> Vec<String>;
    fn player_ip(&self, addr: SocketAddr) -> Option<String>;
    fn send_title(&mut self, addr: SocketAddr, action: TitlePacketAction);
    fn sync_available_commands_for_all(&mut self);
    fn server_motd(&self) -> &str;
    fn world_name(&self) -> &str;
    /// Chunks en mémoire et entités (mobs, items) du monde principal, pour `/status` (PMMP `StatusCommand` :
    /// `getLoadedChunks`, `getEntities`).
    fn world_load(&self) -> Option<(usize, usize)> {
        None
    }
    fn world_seed(&self) -> u64;
    /// Résout un nom de bloc (`minecraft:stone`, `stone`, …) vers son network_id
    /// canonique. Retourne `None` si inconnu.
    fn resolve_block_name(&self, name: &str) -> Option<u32>;
    /// Lance une autre commande au nom du même expéditeur (`run_command` des plugins). Les commandes
    /// enregistrées par un plugin sont refusées : le gestionnaire de plugins est déjà verrouillé.
    fn run_command(&mut self, _line: &str) -> Result<(), String> {
        Err("commandes imbriquées indisponibles ici".into())
    }
    /// Pose un bloc et broadcast `UpdateBlock` à tous les joueurs in_game.
    /// Retourne `true` si la valeur du bloc a changé.
    fn set_world_block(&mut self, x: i32, y: i32, z: i32, block_id: u32) -> bool;
    fn world_block_at(&self, x: i32, y: i32, z: i32) -> u32;
    /// Renvoie tous les game rules courants (name, value).
    fn gamerule_list(&self) -> Vec<(String, crate::game_rules::GameRuleValue)>;
    /// Renvoie la valeur d'un game rule par nom (case-insensitive).
    fn gamerule_get(&self, name: &str) -> Option<crate::game_rules::GameRuleValue>;
    /// Set un game rule. Le type doit matcher (Bool→Bool etc.). Broadcast
    /// `GameRulesChanged` aux joueurs in_game. Retourne `Err` si rule
    /// inconnue ou type incompatible.
    fn gamerule_set(
        &mut self,
        name: &str,
        value: crate::game_rules::GameRuleValue,
    ) -> Result<(), String>;
    /// Envoie un Text packet brut (déjà encodé) à un joueur — pour /tellraw.
    fn tellraw_send(&mut self, addr: SocketAddr, encoded_text_payload: &[u8]);
    /// Joue un son côté client. Si `targets` est vide, broadcast à tous.
    fn play_sound(
        &mut self,
        targets: &[SocketAddr],
        sound: &str,
        position: [f32; 3],
        volume: f32,
        pitch: f32,
    );
    /// Arrête un son (ou tous si `sound == None`).
    fn stop_sound(&mut self, targets: &[SocketAddr], sound: Option<&str>);
    /// Remplace un slot précis dans l'inventaire d'un joueur. Sync via
    /// InventoryManager pour broadcast correct au client.
    fn replace_player_slot(
        &mut self,
        addr: SocketAddr,
        inv_key: crate::inventory_manager::InvKey,
        slot_index: usize,
        item: ItemStack,
    ) -> Result<(), String>;
    /// Ajoute un tag à un joueur. Retourne `true` si nouveau.
    fn player_tag_add(&mut self, addr: SocketAddr, tag: &str) -> bool;
    /// Retire un tag d'un joueur. Retourne `true` si retiré.
    fn player_tag_remove(&mut self, addr: SocketAddr, tag: &str) -> bool;
    /// Liste les tags d'un joueur (alphabétique pour /tag list).
    fn player_tag_list(&self, addr: SocketAddr) -> Vec<String>;
    /// Spawn un item entity au sol (PendingItemEntitySpawn::stationary) — pour /loot.
    fn spawn_item_world(&mut self, position: [f32; 3], item: ItemStack);
    /// Roll une chest loot table par nom (ex `minecraft:simple_dungeon`) et
    /// renvoie les drops résolus (name, count).
    fn roll_chest_loot_drops(&self, table_name: &str) -> Vec<(String, u32)>;
    /// Inflige `amount` HP de dégâts à un joueur via combat::attack_entity.
    /// Retourne true si le joueur est mort suite au dégât.
    fn damage_player(&mut self, addr: SocketAddr, amount: f32) -> Result<bool, String>;
    /// Broadcast un ActorEvent (event_id + data) pour une entité — pour /event.
    fn actor_event_broadcast(&mut self, runtime_entity_id: u64, event_id: u32, data: i32);
    /// Récupère le runtime entity ID pour un selector unique (premier match).
    fn first_entity_runtime_id(&self, token: &str) -> Option<u64>;
    /// Recharge l'état persistant (ops/whitelist/bans) depuis disque. Note :
    /// ne reload PAS server.toml, ni les chunks, ni les plugins déjà chargés.
    fn reload_server_state(&mut self) -> Result<(), String>;
    /// Toggle un flag d'ability (mayfly, mute, worldbuilder…) sur un joueur.
    /// Envoie un UpdateAbilities one-shot. Pas persistant : un changement de
    /// gamemode reset les abilities aux defaults.
    fn set_player_ability(
        &mut self,
        addr: SocketAddr,
        ability: &str,
        value: bool,
    ) -> Result<(), String>;
    fn online_players(&self) -> usize;
    fn max_players(&self) -> u32;
    fn execute_plugin_command(
        &mut self,
        plugin_name: &str,
        command_name: &str,
        invocation: &CommandInvocation,
    ) -> Result<(), CommandDispatchError>;
    fn plugin_names(&self) -> Vec<String>;
    fn visible_command_names(&self) -> Vec<String>;
}

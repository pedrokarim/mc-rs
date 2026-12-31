//! Interface entre les commandes et le serveur.

use super::*;

/// Nom et version du serveur, lus dans `[workspace.package]` du `Cargo.toml` racine (dev-docs/43-VERSIONS.md).
pub const SERVER_VERSION: &str = concat!("mc-rs ", env!("CARGO_PKG_VERSION"));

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
    fn open_sender_menu(&mut self);
    fn open_sender_panel(&mut self, panel: &str) -> Result<(), String>;
    /// Ouvre au joueur le menu Menu Forge `menu` (`/mf open`).
    fn open_sender_menu_forge(&mut self, menu: &str) -> Result<(), String>;
    /// Relit le descripteur Menu Forge (`/mf reload`) : résumé ou erreur.
    fn reload_menu_forge(&mut self) -> Result<String, String>;
    /// Identifiants des menus Menu Forge chargés, triés.
    fn menu_forge_menus(&self) -> Vec<String>;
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
                eyes_anchor: crate::commands::context::PLAYER_EYES_ANCHOR,
                // `@initiator` ne vise personne hors d'un dialogue de PNJ (relevé sur BDS).
                initiator: None,
                is_op: self.sender_is_op(),
                permission_level: u8::from(self.sender_is_op()),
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
    fn set_player_gamemode(&mut self, addr: SocketAddr, mode: i32);
    /// Transfère un joueur vers une dimension (0=overworld, 1=nether, 2=end).
    fn change_player_dimension(&mut self, addr: SocketAddr, dimension: i32);
    /// Dimension courante d'un joueur (None si hors-ligne).
    fn player_dimension(&self, addr: SocketAddr) -> Option<i32>;
    fn player_name(&self, addr: SocketAddr) -> Option<String>;
    fn player_gamemode(&self, addr: SocketAddr) -> Option<i32>;
    /// Tick of the player's last processed `PlayerAuthInput`, the `PlayerInputTick` that BDS puts in the packets
    /// about the player (UpdatePlayerGameType); never the server's own tick counter.
    fn player_input_tick(&self, addr: SocketAddr) -> Option<u64>;
    fn give_item(&mut self, addr: SocketAddr, item: ItemStack) -> Result<(), String>;
    fn remove_entity(&mut self, entity_id: u64) -> Result<(), String>;
    /// Time and pause of the clock (`/time`, `/daylock`); the state goes to the players when it changes.
    fn set_clock(&mut self, time: i32, paused: bool);
    fn current_time(&self) -> i32;
    fn set_weather(&mut self, rain: bool, thunder: bool);
    /// Ajoute `amount` XP (positif) ou retire (négatif) au joueur. Retourne
    /// le nouveau level après application.
    fn add_player_xp(&mut self, addr: SocketAddr, amount: i32) -> Result<i32, String>;
    /// Affiche un boss bar serveur-wide avec titre + health (0..1).
    fn boss_show(&mut self, title: &str, health_percent: f32);
    fn boss_hide(&mut self);
    fn boss_set_title(&mut self, title: &str);
    fn boss_set_health(&mut self, health_percent: f32);
    fn set_difficulty(&mut self, difficulty: i32);
    fn current_difficulty(&self) -> i32;
    fn set_default_gamemode(&mut self, gamemode: i32);
    fn current_default_gamemode(&self) -> i32;
    /// Commandes de triche permises (`[gameplay] allow_cheats`).
    fn cheats_allowed(&self) -> bool;
    fn stop_server(&mut self);
    fn save_world(&mut self) -> Result<(), String>;
    fn set_auto_save(&mut self, enabled: bool);
    fn auto_save_enabled(&self) -> bool;
    fn kick(&mut self, addr: SocketAddr, reason: &str);
    fn transfer(&mut self, addr: SocketAddr, host: &str, port: u16);
    fn set_player_spawn(&mut self, addr: SocketAddr, pos: [f32; 3]) -> Result<(), String>;
    /// `/clearspawnpoint` : le joueur n'a plus de point propre, il réapparaît au point du monde.
    fn clear_player_spawn(&mut self, addr: SocketAddr) -> Result<(), String>;
    fn set_world_spawn(&mut self, pos: [f32; 3]);
    fn world_spawn(&self) -> [f32; 3];
    fn op(&mut self, name: &str);
    fn deop(&mut self, name: &str);
    fn list_ops(&self) -> Vec<String>;
    /// The connected player has operator rights, given by name or by default.
    fn player_is_op(&self, addr: SocketAddr) -> bool;
    fn set_whitelist_enabled(&mut self, enabled: bool);
    /// Authentification Xbox exigée (`[server] online_mode`).
    fn online_mode(&self) -> bool;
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
    fn place_tiles(&mut self, _tiles: Vec<crate::block_entities::BlockEntity>) {}
    fn world_block_at(&self, x: i32, y: i32, z: i32) -> u32;
    /// The chunk of this column is in memory. BDS answers that a block is out of the world when it is not.
    fn is_chunk_loaded(&self, _x: i32, _z: i32) -> bool {
        true
    }
    /// Tags du biome au point donné (vides si le monde ne les connaît pas).
    fn biome_tags_at(&self, _x: i32, _y: i32, _z: i32) -> &'static [String] {
        &[]
    }
    /// Cases du conteneur (coffre, tonneau, entonnoir…) en `pos`, vides comprises ; `None` si le bloc
    /// n'en est pas un.
    fn container_slots(&self, pos: [i32; 3]) -> Option<Vec<ItemStack>>;
    /// Remplace une case du conteneur en `pos` (`block::container::replace_slot`).
    fn set_container_slot(
        &mut self,
        pos: [i32; 3],
        slot: usize,
        item: ItemStack,
    ) -> Result<(), String>;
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
    /// Remplace un slot précis dans l'inventaire d'un joueur. Sync via
    /// InventoryManager pour broadcast correct au client.
    fn replace_player_slot(
        &mut self,
        addr: SocketAddr,
        inv_key: crate::inventory_manager::InvKey,
        slot_index: usize,
        item: ItemStack,
    ) -> Result<(), String>;
    /// A slot of the player's ender chest: puts `item` there when given, and returns what the slot held (`None`
    /// for a player or slot that does not exist).
    // shortcut: an ender chest open at that moment keeps its own copy and writes it back when closed, so the
    // change is lost; to redo when the open window reads the player's ender chest directly.
    fn ender_chest_slot(
        &mut self,
        addr: SocketAddr,
        slot: usize,
        item: Option<ItemStack>,
    ) -> Option<ItemStack>;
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
    fn plugin_names(&self) -> Vec<String>;
    fn visible_command_names(&self) -> Vec<String>;

    // --- Primitives du moteur vanilla ---

    /// Envoie un paquet (charge utile déjà encodée) à un joueur.
    fn send_packet(&mut self, addr: SocketAddr, packet_id: u32, payload: &[u8]);
    /// Envoie un paquet à tous les joueurs en jeu.
    fn broadcast_packet(&mut self, packet_id: u32, payload: &[u8]);
    /// Tableau des scores du monde.
    fn scoreboard(&mut self) -> &mut crate::scoreboard::Scoreboard;
    /// Tableau des scores, en lecture.
    fn scoreboard_view(&self) -> &crate::scoreboard::Scoreboard;
    /// État des commandes (fonctions, programmations, zones chargées, verrous d'entrée).
    fn command_state(&mut self) -> &mut super::CommandState;
    /// XUID d'un joueur (vide hors ligne ou sans compte).
    fn player_xuid(&self, addr: SocketAddr) -> String;
    /// Déplace une entité (joueur, mob, item) : pieds, rotation `[lacet, tangage]`, dimension. Faux si
    /// l'entité n'existe pas.
    fn teleport_entity(
        &mut self,
        entity_id: u64,
        feet: [f64; 3],
        rotation: Option<[f32; 2]>,
        dimension: Option<i32>,
    ) -> bool;
    /// Ajoute (`add`) ou retire un tag d'une entité ; vrai si la liste a changé.
    fn entity_tag(&mut self, entity_id: u64, tag: &str, add: bool) -> bool;
    /// Tue une entité (joueur : santé à zéro ; mob : mort et butin ; item : retrait). Faux si
    /// l'entité n'existe pas ou ne peut pas mourir.
    fn kill_entity(&mut self, entity_id: u64) -> bool;
    /// Inflige des dégâts (`cause` : nom de `/damage`) ; vrai si les dégâts sont appliqués.
    fn damage_entity(
        &mut self,
        entity_id: u64,
        amount: f32,
        cause: &str,
        damager: Option<u64>,
    ) -> bool;
    /// Fait apparaître une entité (identifiant `minecraft:…`) ; identifiant d'exécution.
    /// Invoque une entité ; `event` est l'événement d'apparition (`/summon … <événement>`).
    fn summon_entity(
        &mut self,
        entity_type: &str,
        feet: [f64; 3],
        rotation: [f32; 2],
        dimension: i32,
        name: Option<&str>,
        event: Option<&str>,
    ) -> Result<u64, String>;
    /// Ticks de jeu écoulés depuis le démarrage.
    fn game_tick(&self) -> u64;
    /// Donne `total` items (piles limitées à la taille maximale de l'item) ; ce qui ne rentre pas
    /// est perdu, comme chez BDS.
    fn give_items(&mut self, addr: SocketAddr, item: ItemStack, total: u32) -> Result<(), String>;
    /// Retire des items de l'inventaire (cases, armure, main secondaire) : tous, ou ceux d'un
    /// identifiant (et d'une valeur de données) ; `max` borne le nombre retiré, 0 ne fait que
    /// compter. Renvoie le nombre retiré (ou compté).
    fn clear_items(
        &mut self,
        addr: SocketAddr,
        item: Option<(i32, Option<i32>)>,
        max: Option<i32>,
    ) -> u32;
    /// Item tenu en main.
    fn held_item(&self, addr: SocketAddr) -> Option<ItemStack>;
    /// Case de la barre tenue en main.
    fn player_held_slot(&self, addr: SocketAddr) -> usize;
    /// Remplace l'item tenu en main.
    fn set_held_item(&mut self, addr: SocketAddr, item: ItemStack);
    /// Item d'une case d'un inventaire du joueur.
    fn player_slot_item(
        &self,
        addr: SocketAddr,
        inv_key: crate::inventory_manager::InvKey,
        slot: usize,
    ) -> Option<ItemStack>;
    /// Effets actifs d'un joueur.
    fn player_effects(&self, addr: SocketAddr) -> Vec<crate::effects::EffectInstance>;
    /// `Living::addEffect` : paquet MobEffect et effets de bord compris ; faux si un effet plus
    /// fort ou plus long est déjà actif (`EffectCollection::canAdd`).
    fn add_player_effect(
        &mut self,
        addr: SocketAddr,
        effect: crate::effects::EffectInstance,
    ) -> bool;
    /// Retire un effet ; faux s'il n'était pas actif.
    fn remove_player_effect(&mut self, addr: SocketAddr, kind: crate::effects::EffectKind) -> bool;
    /// Effets actifs d'un mob (`mob_effects`).
    fn mob_effects(&self, _entity_id: u64) -> Vec<crate::effects::EffectInstance> {
        Vec::new()
    }
    /// `/effect` sur un mob ; faux si ce n'est pas un mob suivi ou s'il refuse l'effet.
    fn add_mob_effect(&mut self, _entity_id: u64, _effect: crate::effects::EffectInstance) -> bool {
        false
    }
    /// Retire un effet d'un mob ; faux s'il n'était pas actif.
    fn remove_mob_effect(&mut self, _entity_id: u64, _kind: crate::effects::EffectKind) -> bool {
        false
    }
    /// Case d'équipement d'un mob suivi (`/replaceitem entity`) : `None` si l'entité n'est pas un mob suivi
    /// ou si l'emplacement n'existe pas, `Some(None)` pour une case vide.
    fn mob_slot_item(&self, _entity_id: u64, _slot_type: &str) -> Option<Option<ItemStack>> {
        None
    }
    /// Pose un objet (l'air vide la case) dans une case d'équipement d'un mob et le montre aux joueurs qui le
    /// voient ; faux si ce n'est pas un mob suivi ou si l'emplacement n'existe pas.
    fn replace_mob_slot(&mut self, _entity_id: u64, _slot_type: &str, _item: ItemStack) -> bool {
        false
    }
    /// Ajoute (ou retire) des niveaux d'expérience ; nouveau niveau.
    fn add_player_levels(&mut self, addr: SocketAddr, levels: i32) -> Result<i32, String>;
    /// Fait monter le joueur `rider` sur l'entité `ride` (règles du clic droit : selle, places
    /// libres) ; faux si la monture refuse.
    fn start_riding(&mut self, rider: u64, ride: u64) -> bool;
    /// Fait descendre `rider` de sa monture ; faux s'il ne montait rien.
    fn stop_riding(&mut self, rider: u64) -> bool;
    /// Fait descendre tous les passagers de `ride` ; faux s'il n'en avait aucun.
    fn evict_riders(&mut self, ride: u64) -> bool;
    /// Pose des items au sol (sans éparpillement), dans une dimension.
    fn drop_items(&mut self, position: [f64; 3], dimension: i32, items: Vec<ItemStack>);
    /// Heure, météo et horloge du monde.
    fn world_state(&mut self) -> &mut crate::world::tick::WorldState;
    /// Pose des blocs (`/setblock`, `/fill`, `/clone`) et renvoie le nombre de blocs changés. Comme
    /// BDS : `batch` envoie un UpdateSubChunkBlocks par sous-chunk (sinon un UpdateBlock par bloc) ;
    /// `destroy` casse d'abord les blocs remplacés (particules, drops si `doTileDrops`).
    fn set_blocks(&mut self, changes: &[([i32; 3], u32)], batch: bool, destroy: bool) -> u32;
    /// Relit `server.toml` (`/reload all`) et applique ce qui peut changer à chaud (MOTD, joueurs
    /// maximum).
    fn reload_config(&mut self) -> Result<(), String>;
    /// Change le nombre maximal de joueurs (`/setmaxplayers`).
    fn set_max_players(&mut self, max: u32);
}

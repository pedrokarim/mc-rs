//! Événements du serveur passés aux plugins Lua (`register_event`), comme les écouteurs de PocketMine-MP.
//!
//! Chaque événement porte le nom de sa classe PocketMine-MP (`PlayerJoinEvent`, `BlockBreakEvent`…) ; le
//! suffixe `Event` peut être omis. Le gestionnaire Lua reçoit une table : les champs marqués « modifiable »
//! dans [`EVENTS`] sont relus après lui, et `cancelled = true` annule un événement annulable. Les plugins
//! sont appelés dans leur ordre de chargement, et chacun voit les modifications des précédents.
//!
//! Le pont s'inscrit dans l'[`EventManager`] du serveur, à la priorité `Normal`. Ce que le gestionnaire
//! demande au serveur (`broadcast`, `run_command`) part au tick de jeu suivant
//! ([`crate::plugin::PluginManager::take_deferred`]).

use std::sync::{Arc, Mutex};

use mlua::{Lua, Table};
use tracing::debug;

use crate::event::block::{BlockBreakEvent, BlockPlaceEvent};
use crate::event::player::{
    PlayerChatEvent, PlayerDeathEvent, PlayerJoinEvent, PlayerQuitEvent, PlayerRespawnEvent,
};
use crate::event::{Event, EventManager, EventPriority};
use crate::plugin::PluginManager;

/// Événements que `register_event` accepte, avec les champs de leur table (modifiables entre crochets).
pub const EVENTS: &[(&str, &str)] = &[
    ("PlayerJoinEvent", "player, xuid, x, y, z, gamemode"),
    ("PlayerQuitEvent", "player, xuid, reason"),
    ("PlayerChatEvent", "player, [message], [cancelled]"),
    (
        "BlockBreakEvent",
        "player, x, y, z, block, [xp], [cancelled]",
    ),
    (
        "BlockPlaceEvent",
        "player, x, y, z, block, replaced, [cancelled]",
    ),
    (
        "PlayerDeathEvent",
        "player, message, [keep_inventory], [keep_xp], [xp]",
    ),
    ("PlayerRespawnEvent", "player, [x], [y], [z]"),
];

/// Nom PocketMine-MP d'un événement accepté (`PlayerJoin` ou `PlayerJoinEvent`), sans tenir compte de la casse.
pub fn canonical_name(name: &str) -> Option<&'static str> {
    let name = name.trim();
    EVENTS.iter().map(|(n, _)| *n).find(|known| {
        known.eq_ignore_ascii_case(name)
            || known
                .strip_suffix("Event")
                .is_some_and(|short| short.eq_ignore_ascii_case(name))
    })
}

/// Un événement du serveur, vu d'un plugin Lua.
pub trait LuaEvent: Event {
    const NAME: &'static str;
    fn to_table(&self, lua: &Lua) -> mlua::Result<Table>;
    /// Relit les champs modifiables.
    fn read_back(&mut self, table: &Table) -> mlua::Result<()>;
}

fn block_name(runtime_id: u32) -> &'static str {
    crate::player::blocks::state_name(runtime_id).unwrap_or("minecraft:unknown")
}

fn set_position(table: &Table, [x, y, z]: [f32; 3]) -> mlua::Result<()> {
    table.set("x", x)?;
    table.set("y", y)?;
    table.set("z", z)
}

fn set_block_position(table: &Table, [x, y, z]: [i32; 3]) -> mlua::Result<()> {
    table.set("x", x)?;
    table.set("y", y)?;
    table.set("z", z)
}

impl LuaEvent for PlayerJoinEvent {
    const NAME: &'static str = "PlayerJoinEvent";
    fn to_table(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        t.set("player", self.display_name.as_str())?;
        t.set("xuid", self.xuid.as_str())?;
        set_position(&t, self.position)?;
        t.set("gamemode", self.gamemode)?;
        Ok(t)
    }
    fn read_back(&mut self, _: &Table) -> mlua::Result<()> {
        Ok(())
    }
}

impl LuaEvent for PlayerQuitEvent {
    const NAME: &'static str = "PlayerQuitEvent";
    fn to_table(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        t.set("player", self.display_name.as_str())?;
        t.set("xuid", self.xuid.as_str())?;
        t.set("reason", self.quit_reason.as_str())?;
        Ok(t)
    }
    fn read_back(&mut self, _: &Table) -> mlua::Result<()> {
        Ok(())
    }
}

impl LuaEvent for PlayerChatEvent {
    const NAME: &'static str = "PlayerChatEvent";
    fn to_table(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        t.set("player", self.sender_name.as_str())?;
        t.set("message", self.message.as_str())?;
        t.set("cancelled", self.cancelled)?;
        Ok(t)
    }
    fn read_back(&mut self, t: &Table) -> mlua::Result<()> {
        self.message = t.get("message")?;
        self.cancelled = t.get("cancelled")?;
        Ok(())
    }
}

impl LuaEvent for BlockBreakEvent {
    const NAME: &'static str = "BlockBreakEvent";
    fn to_table(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        t.set("player", self.player_name.as_str())?;
        set_block_position(&t, self.position)?;
        t.set("block", block_name(self.old_block_runtime_id))?;
        t.set("xp", self.xp_drop)?;
        t.set("cancelled", self.cancelled)?;
        Ok(t)
    }
    fn read_back(&mut self, t: &Table) -> mlua::Result<()> {
        self.xp_drop = t.get("xp")?;
        self.cancelled = t.get("cancelled")?;
        Ok(())
    }
}

impl LuaEvent for BlockPlaceEvent {
    const NAME: &'static str = "BlockPlaceEvent";
    fn to_table(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        t.set("player", self.player_name.as_str())?;
        set_block_position(&t, self.position)?;
        t.set("block", block_name(self.block_runtime_id))?;
        t.set("replaced", block_name(self.replaced_block_runtime_id))?;
        t.set("cancelled", self.cancelled)?;
        Ok(t)
    }
    fn read_back(&mut self, t: &Table) -> mlua::Result<()> {
        self.cancelled = t.get("cancelled")?;
        Ok(())
    }
}

impl LuaEvent for PlayerDeathEvent {
    const NAME: &'static str = "PlayerDeathEvent";
    fn to_table(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        t.set("player", self.player_name.as_str())?;
        t.set("message", self.death_message.as_str())?;
        t.set("keep_inventory", self.keep_inventory)?;
        t.set("keep_xp", self.keep_xp)?;
        t.set("xp", self.xp_drop)?;
        Ok(t)
    }
    fn read_back(&mut self, t: &Table) -> mlua::Result<()> {
        self.keep_inventory = t.get("keep_inventory")?;
        self.keep_xp = t.get("keep_xp")?;
        self.xp_drop = t.get("xp")?;
        Ok(())
    }
}

impl LuaEvent for PlayerRespawnEvent {
    const NAME: &'static str = "PlayerRespawnEvent";
    fn to_table(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        t.set("player", self.player_name.as_str())?;
        set_position(&t, self.respawn_position)?;
        Ok(t)
    }
    fn read_back(&mut self, t: &Table) -> mlua::Result<()> {
        self.respawn_position = [t.get("x")?, t.get("y")?, t.get("z")?];
        Ok(())
    }
}

fn bridge_one<E: LuaEvent>(events: &mut EventManager, plugins: &Arc<Mutex<PluginManager>>) {
    let plugins = Arc::clone(plugins);
    events.register(EventPriority::Normal, false, move |ev: &mut E| {
        // shortcut: un événement levé pendant qu'un plugin s'exécute (commande lancée par `run_command`) ne lui
        // est pas passé, le gestionnaire de plugins étant déjà verrouillé ; à reprendre si un plugin doit voir
        // les effets de ses propres commandes.
        match plugins.try_lock() {
            Ok(mut manager) => manager.dispatch_event(ev),
            Err(_) => debug!("{} not passed to plugins: plugin manager busy", E::NAME),
        }
    });
}

/// Inscrit le pont de chaque événement de [`EVENTS`] dans le gestionnaire d'événements du serveur.
pub fn bridge(events: &mut EventManager, plugins: &Arc<Mutex<PluginManager>>) {
    bridge_one::<PlayerJoinEvent>(events, plugins);
    bridge_one::<PlayerQuitEvent>(events, plugins);
    bridge_one::<PlayerChatEvent>(events, plugins);
    bridge_one::<BlockBreakEvent>(events, plugins);
    bridge_one::<BlockPlaceEvent>(events, plugins);
    bridge_one::<PlayerDeathEvent>(events, plugins);
    bridge_one::<PlayerRespawnEvent>(events, plugins);
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::net::SocketAddr;
    use std::path::PathBuf;

    use super::*;
    use crate::commands::build_command_system;
    use crate::plugin::{DeferredAction, PluginLoadOrder};
    use crate::world::block_registry::BLOCKS;

    fn addr() -> SocketAddr {
        "127.0.0.1:19132".parse().unwrap()
    }

    fn temp_dir() -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("mc-rs-plugin-events-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    /// Serveur minimal : un plugin (un dossier par entrée de `plugins`) et le pont des événements.
    fn server(
        plugins: &[(&str, &str, &str, Option<&str>)],
    ) -> (EventManager, Arc<Mutex<PluginManager>>) {
        let root = temp_dir();
        let plugins_dir = root.join("plugins");
        for (dir, manifest, main, config) in plugins {
            let plugin_dir = plugins_dir.join(dir);
            fs::create_dir_all(&plugin_dir).unwrap();
            fs::write(plugin_dir.join("plugin.yml"), manifest).unwrap();
            fs::write(plugin_dir.join("main.lua"), main).unwrap();
            if let Some(config) = config {
                fs::write(plugin_dir.join("config.yml"), config).unwrap();
            }
        }
        let mut manager = PluginManager::load_from_dir(&plugins_dir, &root.join("plugin_data"));
        let mut system = build_command_system();
        manager.enable_plugins(PluginLoadOrder::PostWorld, &mut system);
        let manager = Arc::new(Mutex::new(manager));
        let mut events = EventManager::new();
        bridge(&mut events, &manager);
        (events, manager)
    }

    fn one_plugin(main: &str) -> (EventManager, Arc<Mutex<PluginManager>>) {
        server(&[(
            "p",
            "name: P\nversion: 1.0.0\nmain: main.lua\napi: 1.0.0",
            main,
            None,
        )])
    }

    fn broadcasts(manager: &Arc<Mutex<PluginManager>>) -> Vec<String> {
        manager
            .lock()
            .unwrap()
            .take_deferred()
            .into_iter()
            .filter_map(|action| match action {
                DeferredAction::Broadcast { message, .. } => Some(message),
                DeferredAction::RunCommand { .. } => None,
            })
            .collect()
    }

    fn join(name: &str) -> PlayerJoinEvent {
        PlayerJoinEvent {
            player_addr: addr(),
            display_name: name.into(),
            xuid: "123".into(),
            entity_runtime_id: 1,
            position: [1.0, 64.0, 2.0],
            gamemode: 0,
            join_message: String::new(),
        }
    }

    fn chat(message: &str) -> PlayerChatEvent {
        PlayerChatEvent {
            player_addr: addr(),
            sender_name: "Steve".into(),
            message: message.into(),
            format: String::new(),
            cancelled: false,
        }
    }

    fn block_break(x: i32) -> BlockBreakEvent {
        BlockBreakEvent {
            player_addr: addr(),
            player_name: "Steve".into(),
            position: [x, 64, 0],
            old_block_runtime_id: BLOCKS.stone,
            new_block_runtime_id: BLOCKS.air,
            drops: Vec::new(),
            xp_drop: 0,
            cancelled: false,
        }
    }

    fn block_place(x: i32) -> BlockPlaceEvent {
        BlockPlaceEvent {
            player_addr: addr(),
            player_name: "Steve".into(),
            position: [x, 64, 0],
            block_runtime_id: BLOCKS.stone,
            replaced_block_runtime_id: BLOCKS.air,
            cancelled: false,
        }
    }

    fn death() -> PlayerDeathEvent {
        PlayerDeathEvent {
            player_addr: addr(),
            player_name: "Steve".into(),
            death_message: "death.attack.generic".into(),
            drops: Vec::new(),
            xp_drop: 7,
            keep_inventory: false,
            keep_xp: false,
        }
    }

    #[test]
    fn names_follow_pmmp_with_or_without_suffix() {
        assert_eq!(canonical_name("PlayerJoinEvent"), Some("PlayerJoinEvent"));
        assert_eq!(canonical_name("blockbreak"), Some("BlockBreakEvent"));
        assert_eq!(canonical_name("PlayerMoveEvent"), None);
    }

    #[test]
    fn player_join_reaches_the_handler() {
        let (mut events, manager) = one_plugin(
            r#"register_event("PlayerJoin", function(e)
                 broadcast(e.player .. " " .. e.xuid .. " " .. e.x .. " " .. e.y .. " " .. e.gamemode)
               end)"#,
        );
        events.call(&mut join("Steve"));
        assert_eq!(broadcasts(&manager), vec!["Steve 123 1.0 64.0 0"]);
    }

    #[test]
    fn player_quit_carries_the_reason() {
        let (mut events, manager) = one_plugin(
            r#"register_event("PlayerQuitEvent", function(e) broadcast(e.player .. ": " .. e.reason) end)"#,
        );
        events.call(&mut PlayerQuitEvent {
            player_addr: addr(),
            display_name: "Steve".into(),
            xuid: "123".into(),
            entity_runtime_id: 1,
            quit_message: String::new(),
            quit_reason: "Client Disconnect".into(),
        });
        assert_eq!(broadcasts(&manager), vec!["Steve: Client Disconnect"]);
    }

    #[test]
    fn player_chat_can_be_edited_or_cancelled() {
        let (mut events, _manager) = one_plugin(
            r#"register_event("PlayerChat", function(e)
                 if e.message == "secret" then e.cancelled = true else e.message = e.message .. "!" end
               end)"#,
        );
        let mut edited = chat("salut");
        events.call(&mut edited);
        assert_eq!(edited.message, "salut!");
        assert!(!edited.cancelled);
        let mut refused = chat("secret");
        events.call(&mut refused);
        assert!(refused.cancelled);
    }

    #[test]
    fn block_break_gives_the_block_name_and_can_be_cancelled() {
        let (mut events, manager) = one_plugin(
            r#"register_event("BlockBreak", function(e)
                 broadcast(e.block)
                 if e.x < 0 then e.cancelled = true end
                 e.xp = 3
               end)"#,
        );
        let mut kept = block_break(-1);
        events.call(&mut kept);
        assert!(kept.cancelled);
        let mut broken = block_break(1);
        events.call(&mut broken);
        assert!(!broken.cancelled);
        assert_eq!(broken.xp_drop, 3);
        assert_eq!(
            broadcasts(&manager),
            vec!["minecraft:stone", "minecraft:stone"]
        );
    }

    #[test]
    fn block_place_can_be_cancelled() {
        let (mut events, manager) = one_plugin(
            r#"register_event("BlockPlace", function(e)
                 broadcast(e.block .. " sur " .. e.replaced)
                 e.cancelled = e.x == 5
               end)"#,
        );
        let mut refused = block_place(5);
        events.call(&mut refused);
        assert!(refused.cancelled);
        let mut placed = block_place(6);
        events.call(&mut placed);
        assert!(!placed.cancelled);
        assert_eq!(broadcasts(&manager).len(), 2);
    }

    #[test]
    fn player_death_keeps_inventory_when_asked() {
        let (mut events, _manager) = one_plugin(
            r#"register_event("PlayerDeath", function(e)
                 if e.message == "death.attack.generic" then
                   e.keep_inventory = true
                   e.xp = 0
                 end
               end)"#,
        );
        let mut ev = death();
        events.call(&mut ev);
        assert!(ev.keep_inventory);
        assert!(!ev.keep_xp);
        assert_eq!(ev.xp_drop, 0);
    }

    #[test]
    fn player_respawn_position_can_be_moved() {
        let (mut events, _manager) =
            one_plugin(r#"register_event("PlayerRespawn", function(e) e.y = e.y + 10 end)"#);
        let mut ev = PlayerRespawnEvent {
            player_addr: addr(),
            player_name: "Steve".into(),
            respawn_position: [0.5, 64.0, 0.5],
        };
        events.call(&mut ev);
        assert_eq!(ev.respawn_position, [0.5, 74.0, 0.5]);
    }

    /// Plugins appelés dans leur ordre de chargement ; une annulation arrête la chaîne (`handleCancelled` faux).
    #[test]
    fn cancelled_event_stops_at_the_cancelling_plugin() {
        let manifest_a = "name: A\nversion: 1.0.0\nmain: main.lua\napi: 1.0.0";
        let manifest_b = "name: B\nversion: 1.0.0\nmain: main.lua\napi: 1.0.0\ndepend: [A]";
        let (mut events, manager) = server(&[
            (
                "a",
                manifest_a,
                r#"register_event("PlayerChat", function(e) broadcast("A") e.cancelled = true end)"#,
                None,
            ),
            (
                "b",
                manifest_b,
                r#"register_event("PlayerChat", function(e) broadcast("B") end)"#,
                None,
            ),
        ]);
        let mut ev = chat("salut");
        events.call(&mut ev);
        assert!(ev.cancelled);
        assert_eq!(broadcasts(&manager), vec!["A"]);
    }

    /// Un nom inconnu est refusé à l'inscription (journal) sans faire échouer le plugin.
    #[test]
    fn unknown_event_name_is_ignored() {
        let (mut events, manager) = one_plugin(
            r#"register_event("PlayerFly", function(e) broadcast("jamais") end)
               register_event("PlayerJoin", function(e) broadcast("ok") end)"#,
        );
        events.call(&mut join("Steve"));
        assert_eq!(broadcasts(&manager), vec!["ok"]);
    }

    /// Le plugin d'exemple livré dans `plugins/event-guard/`.
    #[test]
    fn bundled_event_guard_plugin_works() {
        let manifest = include_str!("../../../plugins/event-guard/plugin.yml")
            .replace("enabled: false", "enabled: true");
        let (mut events, manager) = server(&[(
            "event-guard",
            &manifest,
            include_str!("../../../plugins/event-guard/main.lua"),
            Some(include_str!("../../../plugins/event-guard/config.yml")),
        )]);
        events.call(&mut join("Steve"));
        assert_eq!(broadcasts(&manager), vec!["Bienvenue, Steve !"]);
        let mut refused = chat("un MotInterdit ici");
        events.call(&mut refused);
        assert!(refused.cancelled);
        let mut inside = block_break(3);
        events.call(&mut inside);
        assert!(inside.cancelled);
        let mut outside = block_place(40);
        events.call(&mut outside);
        assert!(!outside.cancelled);
        let mut died = death();
        events.call(&mut died);
        assert!(died.keep_inventory && died.keep_xp);
    }
}

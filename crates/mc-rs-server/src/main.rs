#[allow(dead_code)]
pub mod actor_types;
pub mod ai;
#[allow(dead_code)]
pub mod armor;
#[allow(dead_code)]
pub mod attribute;
pub mod bds_packets;
#[allow(dead_code)]
pub mod biomes_registry;
pub mod biomes_vanilla;
pub mod block;
pub mod block_attachment;
#[allow(dead_code)]
pub mod block_break;
#[allow(dead_code)]
pub mod block_entities;
pub mod block_liquid;
#[allow(dead_code)]
pub mod brewing;
pub mod bundle;
#[allow(dead_code)]
pub mod combat_packets;
#[allow(dead_code)]
mod commands;
#[allow(dead_code)]
mod config;
#[allow(dead_code)]
mod connection;
mod console_bridge;
#[allow(dead_code)]
pub mod crafting;
pub mod creative_content;
#[allow(dead_code)]
pub mod dimensions;
pub mod dragon_fight_effects;
pub mod dragon_fight_manager;
#[allow(dead_code)]
pub mod durability;
#[allow(dead_code)]
pub mod dyes;
mod effect_reactions;
#[allow(dead_code)]
pub mod effects;
#[allow(dead_code)]
pub mod enchantments;
#[allow(dead_code)]
pub mod entities_vanilla;
#[allow(dead_code)]
mod entity;
pub mod entity_culling;
mod entity_interact;
pub mod entity_moves;
pub mod entity_properties;
mod entity_storage;
#[allow(dead_code)]
pub mod event;
#[allow(dead_code)]
pub mod explosion;
#[allow(dead_code)]
pub mod form_api;
#[allow(dead_code)]
pub mod game_rules;
mod gen_bench;
mod hopper_minecart;
#[allow(dead_code)]
pub mod inventory;
mod inventory_dump;
#[allow(dead_code)]
pub mod inventory_manager;
#[allow(dead_code)]
mod item_entities;
pub mod item_extra_data;
#[allow(dead_code)]
mod item_migration_data;
mod item_registry;
mod item_upgrade;
pub mod items_vanilla;
pub mod level_dat;
mod lightning;
#[allow(dead_code)]
pub mod liquid_flow;
pub mod liquids;
pub mod logging;
pub mod loot_table;
pub mod mace;
mod map;
#[allow(dead_code)]
mod menu_forge;
#[allow(dead_code)]
pub mod mineshaft;
mod mob_beehive;
pub mod mob_crossbow;
pub mod mob_definitions;
pub mod mob_effects;
mod mob_entities;
pub mod mob_equipment;
#[allow(dead_code)]
pub mod mob_hp;
pub mod mob_metadata;
pub mod mob_network;
pub mod mob_physics;
pub mod mob_projectiles;
pub mod mob_push;
#[allow(dead_code)]
pub mod mob_spawner;
pub mod mob_spells;
pub mod mob_teleport;
pub mod mob_vs_mob;
pub mod mob_water;
pub mod mob_wither;
#[allow(dead_code)]
pub mod mob_xp;
#[allow(dead_code)]
pub mod nether_portal;
pub mod nethernet;
mod object_entities;
mod ominous_item_spawner;
#[allow(dead_code)]
pub mod pack_encoder;
pub mod painting;
#[allow(dead_code)]
pub mod passive_entities;
#[allow(dead_code)]
pub mod player;
pub mod player_data;
#[allow(dead_code)]
pub mod player_registry;
pub mod player_slots;
#[allow(dead_code)]
mod plugin;
mod plugin_events;
#[allow(dead_code)]
pub mod position;
pub mod projectile;
#[allow(dead_code)]
pub mod query_protocol;
mod raid;
#[allow(dead_code)]
pub mod rcon;
pub mod recipe_unlocks;
pub mod recipes_bds;
#[allow(dead_code)]
pub mod resource_pack;
mod scheduling;
#[allow(dead_code)]
pub mod scoreboard;
#[allow(dead_code)]
mod server_state;
mod shutdown_signals;
#[allow(dead_code)]
pub mod skins;
#[allow(dead_code)]
pub mod sleep;
pub mod spawn_egg_list;
pub mod spawn_rules_vanilla;
#[allow(dead_code)]
pub mod stack_sizes;
pub mod station;
mod structure_mobs;
pub mod summon;
pub mod tick_clock;
pub mod timings;
mod tnt_minecart;
#[allow(dead_code)]
pub mod torch;
pub mod trim_data;
#[allow(dead_code)]
pub mod vector_math;
#[allow(dead_code)]
pub mod visuals;
#[allow(dead_code)]
pub mod watchdog;
#[allow(dead_code)]
mod world;
mod world_clock;
pub mod xbox_auth;
pub mod zombification;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use mc_rs_crypto::ecdh::ServerKeyPair;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::*;
use mc_rs_raknet::motd::Motd;
use mc_rs_raknet::protocol::datagram::Reliability;
use mc_rs_raknet::session::SessionEvent;
use mc_rs_raknet::RakNetServer;
use tokio::time::Duration;
use tracing::{error, info, warn};

use crate::commands::{
    build_command_system, dispatch_command_line, CommandSource, ExecutionContext,
    ServerCommandRuntime, ServerCommandSystem,
};
use crate::config::ServerConfig;
use crate::connection::Connection;
use crate::item_entities::{hex_preview, ItemEntityManager, PendingItemEntitySpawn};
use crate::mob_entities::MobEntityManager;
use crate::player_registry::PlayerRegistry;
use crate::plugin::{PluginLoadOrder, PluginManager};
use crate::server_state::ServerState;
use crate::world::chunk_cache::ChunkCache;
use crate::world::tick::{WorldPacket, WorldState};

#[tokio::main]
async fn main() {
    // La config pilote la section [logging] — on la charge AVANT l'init de
    // tracing. ServerConfig::load est silencieux et renvoie des notes à
    // émettre une fois le logger prêt.
    let (config, bootstrap_notes) = ServerConfig::load("server.toml");
    let console_args = crate::console_bridge::ConsoleArgs::parse(std::env::args().skip(1));

    // Broadcast channel logs → webui (créé AVANT logging::init pour que les
    // tout premiers logs du boot soient captés). Un receiver est consommé par
    // chaque client WebSocket `/ws/logs`.
    let (webui_log_tx, _) = tokio::sync::broadcast::channel::<mc_rs_webui::LogLine>(1024);
    let webui_log_tx_for_logging = config.webui.enabled.then(|| webui_log_tx.clone());

    // Le guard doit rester vivant toute la durée du process (flush au Drop).
    // Console du terminal : chaque ligne tapée y entre, comme les commandes du webui et de RCON ; elle
    // part avant le journal pour que le logo précède la première ligne.
    let (console_tx, mut console_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let (console, console_notes) =
        crate::console_bridge::start(&config, &console_args, console_tx.clone());
    let _console_guard = crate::console_bridge::ShutdownGuard(console.clone());
    let _log_guard =
        crate::logging::init(&config.logging, webui_log_tx_for_logging, Some(&console));
    crate::logging::install_panic_hook(config.logging.directory.clone());
    crate::watchdog::start(config.logging.directory.clone());

    info!("MC-RS Server starting...");
    for note in &console_notes {
        warn!("{note}");
    }
    crate::scheduling::opt_out_of_power_throttling();
    bootstrap_notes.flush();
    crate::spawn_rules_vanilla::load_behavior_packs(&config.world.behavior_packs);
    let world_dir = config.world_dir();
    let level = crate::level_dat::LevelData::load(&world_dir);
    crate::player_data::warn_legacy_players_dir();
    let (world_seed, new_world) = config.resolve_world_seed(&world_dir);
    let mut server_state = ServerState::load(&config, world_seed, level.as_ref());
    let conn_config = config.connection_config(
        world_seed,
        server_state.slots.clone(),
        server_state.allowlist_gate.clone(),
    );
    // Règles de jeu : BDS les garde dans le level.dat du monde et les relit à chaque démarrage, sans clé de
    // server.properties pour les changer (suite de parité `redemarrage`). Les clés `pvp`, `do_daylight_cycle`
    // et `do_weather_cycle` de server.toml ne donnent que les valeurs de départ d'un monde qui n'a pas encore
    // de règles sauvegardées, comme `level-seed` chez BDS ; ensuite, `/gamerule` les change.
    match level.as_ref().and_then(|data| data.game_rules.as_ref()) {
        Some(saved) => server_state.game_rules.restore(saved),
        None => {
            for (rule, on) in [
                ("pvp", config.gameplay.pvp),
                ("doDayLightCycle", config.gameplay.do_daylight_cycle),
                ("doWeatherCycle", config.gameplay.do_weather_cycle),
            ] {
                server_state
                    .game_rules
                    .set(rule, crate::game_rules::GameRuleValue::Bool(on));
            }
        }
    }
    let plugin_manager = Arc::new(Mutex::new(PluginManager::load_from_dir(
        std::path::Path::new(&config.plugins.directory),
        std::path::Path::new("plugin_data"),
    )));
    let mut command_system = build_command_system();
    if let Ok(mut manager) = plugin_manager.lock() {
        manager.register_permissions(&mut command_system.permissions);
        manager.enable_plugins(PluginLoadOrder::Startup, &mut command_system);
    } else {
        warn!("Plugin manager lock is poisoned during startup; plugins are disabled.");
    }

    // Generate server keypair (reused across all connections)
    let server_keypair = Arc::new(ServerKeyPair::generate());
    info!("Server EC keypair generated");

    // Charge les resource packs du dossier de la section `[resource_pack]` (dossiers + .mcpack),
    // puis le pack exporté par Menu Forge (dossier de la section `[menu_forge]`).
    // Arc partagé entre toutes les connexions : on ne clone pas les bytes.
    let mut packs =
        crate::resource_pack::discover_packs(std::path::Path::new(&config.resource_pack.directory));
    let (menu_forge_runtime, menu_forge_pack) =
        crate::menu_forge::load_at_startup(config.menu_forge.settings());
    crate::menu_forge::install(menu_forge_runtime);
    packs.extend(menu_forge_pack);
    let resource_packs = Arc::new(packs);
    info!("Loaded {} resource pack(s)", resource_packs.len());
    server_state.command_state.resource_packs = resource_packs
        .iter()
        .map(crate::commands::PackSummary::of_resource_pack)
        .collect();

    // Generate server GUID
    let server_guid: i64 = rand::random();

    // Build MOTD
    let motd = Motd {
        name: config.server.motd.clone(),
        protocol_version: mc_rs_proto::CURRENT_PROTOCOL as u32,
        version_string: mc_rs_proto::MINECRAFT_VERSION.to_string(),
        online_players: 0,
        max_players: config.server.max_players,
        server_guid,
        world_name: config.world.name.clone(),
        gamemode: config.gameplay.gamemode_display().to_string(),
        // mc-rs n'ouvre qu'un socket IPv4 : il annonce ce port dans les deux champs de BDS.
        port_v4: config.server.port,
        port_v6: config.server.port,
    };

    // Bind RakNet server
    let addr: SocketAddr = format!("0.0.0.0:{}", config.server.port).parse().unwrap();
    let mut raknet = match RakNetServer::bind(addr, motd, server_guid).await {
        Ok(s) => s,
        Err(e) => {
            error!("Failed to bind: {}", e);
            return;
        }
    };

    info!("Server listening on {} — waiting for connections", addr);
    let mut nethernet = crate::nethernet::start(&config, &raknet).await;

    // Connection tracking
    let mut connections: HashMap<SocketAddr, Connection> = HashMap::new();
    let mut peers: HashMap<SocketAddr, mc_rs_raknet::RakNetPeer> = HashMap::new();
    let mut registry = PlayerRegistry::new();
    let mut item_entities = ItemEntityManager::new();
    let mut block_entities = crate::block::entities::BlockEntities::new();
    let mut mob_entities = MobEntityManager::new();
    let mut crafting_manager = crate::crafting::CraftingManager::default();
    let recipes = crate::recipes_bds::register_all(&mut crafting_manager);
    tracing::info!(
        "Loaded BDS {} recipes: {} shaped + {} shapeless ({} cooking) + {} user-data + {} smithing + {} potion mixes",
        recipes.bds_version,
        recipes.shaped,
        recipes.shapeless,
        recipes.furnace,
        recipes.user_data_shapeless,
        recipes.smithing,
        recipes.potion_mixes
    );
    if !recipes.skipped.is_empty() {
        tracing::warn!(
            "{} recette(s) BDS omises : {:?}",
            recipes.skipped.len(),
            recipes.skipped
        );
    }
    let crafting_manager = crafting_manager;
    // Static recipe DB — utilisé par InventoryManager::try_match_recipe
    // sans avoir besoin de passer la référence à chaque appel.
    let _ = crate::crafting::RECIPE_DB.set(crafting_manager.clone());
    // Payload CraftingData (S→C) encodé une fois, envoyé à chaque PreSpawn.
    let crafting_data_payload = crafting_manager.encode_crafting_data();
    let total_recipes = crafting_manager.shaped.len()
        + crafting_manager.shapeless.len()
        + crafting_manager.user_data_shapeless.len()
        + crafting_manager.smithing_transform.len()
        + crafting_manager.smithing_trim.len();
    tracing::info!(
        "Encoded CraftingData packet: {} recipes, {} bytes",
        total_recipes,
        crafting_data_payload.len()
    );
    let _ = crate::crafting::CRAFTING_DATA_PAYLOAD.set(crafting_data_payload);
    // Passive entities (TNT / FallingBlock / XPOrb) — spawned via commands or events.
    let mut passive_entities = crate::passive_entities::PassiveEntityManager::new();
    // Projectiles et nuages d'effet lancés par les joueurs.
    let mut projectiles = crate::projectile::ProjectileManager::new();
    // Ominous item spawners of the trial spawners (`ominous_item_spawner.rs`).
    let mut ominous_item_spawners = crate::ominous_item_spawner::OminousItemSpawnerManager::new();
    // Éclairs et wagonnets à TNT de `/summon` (`lightning.rs`, `tnt_minecart.rs`).
    let mut lightning = crate::lightning::Lightning::new();
    let mut tnt_minecarts = crate::tnt_minecart::TntMinecarts::new();
    // Event manager partagé (tous les Connection le clonent).
    let event_manager: Arc<std::sync::Mutex<crate::event::EventManager>> =
        Arc::new(std::sync::Mutex::new(crate::event::EventManager::new()));

    // Broadcast channel events webui — créé tôt pour que les event handlers
    // puissent le capturer dans leurs closures avant que la main loop ne parte.
    let (webui_event_tx, _) = tokio::sync::broadcast::channel::<mc_rs_webui::WebEvent>(256);

    // Webui event bridge : priority Monitor (read-only observer, dernier dans la
    // chaîne PMMP). Converti chaque event serveur en WebEvent et push dans le
    // broadcast. `try_send` via broadcast : si aucun client, le send est no-op.
    if config.webui.enabled {
        use crate::event::player::{
            PlayerChatEvent, PlayerDeathEvent, PlayerGameModeChangeEvent, PlayerJoinEvent,
            PlayerQuitEvent,
        };
        use crate::event::EventPriority;
        if let Ok(mut mgr) = event_manager.lock() {
            let tx = webui_event_tx.clone();
            mgr.register(
                EventPriority::Monitor,
                true,
                move |ev: &mut PlayerJoinEvent| {
                    let _ = tx.send(mc_rs_webui::WebEvent::PlayerJoin {
                        name: ev.display_name.clone(),
                        addr: ev.player_addr.to_string(),
                        xuid: ev.xuid.clone(),
                    });
                },
            );
            let tx = webui_event_tx.clone();
            mgr.register(
                EventPriority::Monitor,
                true,
                move |ev: &mut PlayerQuitEvent| {
                    let _ = tx.send(mc_rs_webui::WebEvent::PlayerQuit {
                        name: ev.display_name.clone(),
                        addr: ev.player_addr.to_string(),
                    });
                },
            );
            let tx = webui_event_tx.clone();
            mgr.register(
                EventPriority::Monitor,
                true,
                move |ev: &mut PlayerChatEvent| {
                    let _ = tx.send(mc_rs_webui::WebEvent::PlayerChat {
                        name: ev.sender_name.clone(),
                        message: ev.message.clone(),
                    });
                },
            );
            let tx = webui_event_tx.clone();
            mgr.register(
                EventPriority::Monitor,
                true,
                move |ev: &mut PlayerDeathEvent| {
                    let _ = tx.send(mc_rs_webui::WebEvent::PlayerDeath {
                        name: ev.death_message.clone(),
                        cause: "unknown".to_string(),
                    });
                },
            );
            let tx = webui_event_tx.clone();
            mgr.register(
                EventPriority::Monitor,
                true,
                move |ev: &mut PlayerGameModeChangeEvent| {
                    let _ = tx.send(mc_rs_webui::WebEvent::PlayerGamemodeChange {
                        name: ev.player_addr.to_string(),
                        new_mode: ev.new_gamemode,
                    });
                },
            );
        }
    }
    let mut world_state = WorldState::new(
        server_state.game_rules.bool("doDayLightCycle"),
        server_state.game_rules.bool("doWeatherCycle"),
    );
    // Nuit passée en dormant (`sleep.rs`).
    let mut sleep_clock = crate::sleep::SleepClock::default();

    // Restore level.dat metadata si présent (sinon reste sur défauts).
    if let Some(level) = level {
        world_state.time = level.time;
        world_state.age = level.current_tick;
        world_state.restore_weather(level.is_raining, level.is_thundering);
        tracing::info!(
            "Restored level.dat : time={}, rain={}, thunder={}",
            level.time,
            level.is_raining,
            level.is_thundering
        );
    }

    // Les 3 mondes (overworld / nether / end) partageant une seule LevelDB.
    let worlds = crate::world::worlds::Worlds::new(&world_dir, world_seed, &config.world.generator);
    // Villages sauvegardés avec le monde (`entity_storage::villages`).
    if let Some(storage) = worlds
        .overworld()
        .lock()
        .ok()
        .and_then(|cache| cache.storage())
    {
        if let Ok(mut storage) = storage.lock() {
            mob_entities.villages = crate::entity_storage::villages::load(&mut storage);
            // Cartes sauvegardées avec le monde (`map`).
            crate::map::load(&mut storage);
        }
    }
    // Combat de l'ender dragon : état du `DragonFight` de BDS, sauvegardé avec le monde.
    let mut dragon_fight = crate::dragon_fight_manager::DragonFightManager::load(
        Some(&world_dir),
        world_seed,
        worlds.arc(2),
    );
    // Chunks demandés par les joueurs : chargés et générés par des workers, hors de la boucle principale.
    let chunk_worker_threads = worlds.start_chunk_workers(config.world.generation_threads);
    // Point d'apparition d'un monde sans `/setworldspawn` : cherché dès maintenant, sur un thread à part.
    if server_state.world_spawn.is_none() {
        worlds.default_spawn();
    }
    if new_world {
        worlds.prepare_spawn_region(server_state.world_spawn);
    }
    crate::block::server::attach_events(&worlds, &event_manager);
    // L'overworld est la dimension primaire que la game loop ticke par défaut.
    let chunk_cache = worlds.arc(0);
    if let Ok(mut manager) = plugin_manager.lock() {
        manager.enable_plugins(PluginLoadOrder::PostWorld, &mut command_system);
    } else {
        warn!("Plugin manager lock is poisoned before POSTWORLD enable; plugins are disabled.");
    }
    console.set_commands(crate::commands::console_commands(&command_system));
    // Événements du serveur passés aux gestionnaires `register_event` des plugins.
    if let Ok(mut events) = event_manager.lock() {
        crate::plugin_events::bridge(&mut events, &plugin_manager);
    }
    let mut auto_save_counter: u32 = 0;
    let mut chunk_unload_counter: u32 = 0;
    // Compteur pour le scan périodique de visibilité d'entités. Tourne à 5 Hz
    // (toutes les 20 server ticks à 100 TPS) pour capter les transitions
    // entrée/sortie de vue des entités stationnaires quand un joueur se
    // déplace. Les entités mobiles sont déjà gérées par leur MovementUpdate.
    let mut entity_visibility_scan_counter: u32 = 0;
    // Ids (unique) des boss dont la barre est actuellement affichée (pour HIDE).
    let mut shown_bosses: std::collections::HashSet<(SocketAddr, i64)> =
        std::collections::HashSet::new();
    crate::shutdown_signals::spawn(console_tx.clone());

    // Cadence des ticks serveur (100 TPS = 10 ms), un tick de jeu tous les cinq : `tick_clock.rs` (PMMP
    // `Server::tickProcessor`). Un compteur unique décide du tick de jeu pour tout le serveur.
    let tick_clock =
        crate::tick_clock::TickClock::start(Duration::from_millis(config.server.tick_rate));
    let mut server_tick: u64 = 0;
    let mut pending_moves = crate::entity_moves::PendingMoves::default();
    let mut should_stop = false;
    let mut console_input_open = true;
    let mut webui_tps_tracker = mc_rs_webui::metrics::TpsTracker::new();
    let mut webui_snapshot_counter: u32 = 0;
    let webui_system_probe = mc_rs_webui::metrics::BackgroundSystemProbe::spawn();
    // Ring-buffer push tous les 100 server ticks (~1 Hz à 100 TPS).
    let mut webui_history_counter: u32 = 0;

    // ── Web admin panel (mc-rs-webui) ──
    // Channels + snapshot partagés avec le crate webui. La main loop met à
    // jour le snapshot ~20 Hz, push les events+logs dans les broadcasts.
    let webui_snapshot =
        std::sync::Arc::new(tokio::sync::RwLock::new(mc_rs_webui::ServerSnapshot {
            motd: config.server.motd.clone(),
            world_name: config.world.name.clone(),
            max_players: config.server.max_players,
            gamemode: config.gameplay.gamemode_id(),
            difficulty: server_state.effective_difficulty(),
            boot_instant: Some(std::time::Instant::now()),
            uptime_start_unix: chrono::Utc::now().timestamp(),
            ..Default::default()
        }));

    let webui_task = if config.webui.enabled {
        let handle = mc_rs_webui::WebUiHandle::new(
            console_tx.clone(),
            webui_snapshot.clone(),
            webui_event_tx.clone(),
            webui_log_tx.clone(),
        );
        info!(
            "[webui] web admin panel enabled — http://{}",
            config.webui.bind
        );
        Some(mc_rs_webui::serve(handle, config.webui.clone()))
    } else {
        None
    };
    console.attach_host(crate::console_bridge::ServerHost {
        snapshot: webui_snapshot.clone(),
    });
    drop(webui_task); // detach — la tâche vit tant que le process tourne

    // ── Query (GameSpy 4) ──
    // Comme PocketMine-MP, sur le port du jeu : RakNet passe les paquets `FE FD` à `query_protocol`. Un
    // autre port ouvre un socket à part. La boucle principale tient `query_snapshot` à jour.
    let query_snapshot =
        std::sync::Arc::new(std::sync::RwLock::new(crate::query_protocol::QueryStatus {
            motd: config.server.motd.clone(),
            gametype: crate::query_protocol::gametype(config.gameplay.gamemode_id()).to_string(),
            map: config.world.name.clone(),
            num_players: 0,
            max_players: config.server.max_players,
            host_port: config.server.port,
            host_ip: "0.0.0.0".to_string(),
            player_names: Vec::new(),
            plugins: String::new(),
            server_engine: format!("MC-RS {}", env!("CARGO_PKG_VERSION")),
            whitelist: false,
            version: mc_rs_proto::MINECRAFT_VERSION.to_string(),
        }));

    if config.query.enabled {
        let snapshot = query_snapshot.clone();
        let handler = std::sync::Arc::new(crate::query_protocol::QueryHandler::new(move || {
            snapshot
                .read()
                .map(|s| s.clone())
                .unwrap_or_else(|poisoned| poisoned.into_inner().clone())
        }));
        let port = config.query.port;
        if port == 0 || port == config.server.port {
            let shared = handler.clone();
            raknet.set_raw_handler(std::sync::Arc::new(move |packet, peer| {
                shared.handle(packet, peer)
            }));
            info!("[query] answering on the game port {}", config.server.port);
        } else {
            let bind = format!("{}:{}", config.query.address, port);
            match crate::query_protocol::start_dedicated(&bind, handler) {
                Ok(()) => info!("[query] listening on {}", bind),
                Err(e) => warn!("[query] failed to bind {}: {e}", bind),
            }
        }
    }

    // ── RCON Source-format (TCP) ──
    // rcon::start tourne dans des threads std (TcpListener bloquant) ; on bridge
    // le std::mpsc::Receiver vers un tokio::sync::mpsc pour pouvoir l'attendre
    // dans le tokio::select! de la main loop.
    let mut rcon_rx: Option<tokio::sync::mpsc::UnboundedReceiver<crate::rcon::RconCommand>> = None;
    if config.rcon.enabled {
        if config.rcon.password.is_empty() {
            warn!("[rcon] enabled=true mais password vide — RCON désactivé pour sécurité");
        } else {
            let bind = format!("{}:{}", config.rcon.address, config.rcon.port);
            match crate::rcon::start(&bind, config.rcon.password.clone()) {
                Ok(std_rx) => {
                    let (tokio_tx, tokio_rx) = tokio::sync::mpsc::unbounded_channel();
                    std::thread::spawn(move || {
                        while let Ok(cmd) = std_rx.recv() {
                            if tokio_tx.send(cmd).is_err() {
                                break;
                            }
                        }
                    });
                    rcon_rx = Some(tokio_rx);
                }
                Err(e) => warn!("[rcon] failed to bind {}: {e}", bind),
            }
        }
    }

    loop {
        crate::watchdog::checkpoint(0); // loop-top
        if should_stop {
            info!("Server stopping...");
            if let Ok(mut manager) = plugin_manager.lock() {
                manager.disable_all(&mut command_system);
            } else {
                warn!("Plugin manager lock is poisoned during shutdown.");
            }
            // Save all dirty chunks across every dimension
            crate::watchdog::checkpoint(13); // shutdown_save
            worlds.save_all_dirty();
            crate::entity_storage::save_all(
                &worlds,
                &crate::entity_storage::Entities {
                    mobs: &mut mob_entities,
                    items: &mut item_entities,
                    passive: &mut passive_entities,
                    projectiles: &mut projectiles,
                    blocks: &mut block_entities,
                },
                true,
            );
            // level.dat snapshot
            let level = crate::level_dat::LevelData {
                seed: world_seed,
                generator: config.world.generator.clone(),
                time: world_state.time,
                world_spawn: server_state.world_spawn,
                difficulty: Some(server_state.effective_difficulty()),
                game_rules: Some(server_state.game_rules.saved()),
                is_raining: world_state.is_raining,
                is_thundering: world_state.is_thundering,
                last_played_unix: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0),
                world_name: config.world.name.clone(),
                current_tick: world_state.age,
            };
            if let Err(e) = level.save(&world_dir) {
                warn!("level.dat save failed: {e}");
            } else {
                info!("level.dat saved");
            }
            // Save all connected players
            for conn in connections.values() {
                if let Some(ref xuid) = conn.xuid {
                    let save = conn.save_data();
                    let _ = player_data::save_player(&world_dir, xuid, &save);
                }
            }
            info!("World and player data saved.");
            break;
        }
        // Pairs RakNet créés au tour précédent et connexions NetherNet inscrites.
        crate::watchdog::checkpoint(2); // accept_peers

        // Sans `/setworldspawn`, un pair attend dans `raknet` que le point par défaut soit trouvé, hors de la
        // boucle (`world::default_spawn`) ; ses paquets restent dans son canal.
        let spawn_known = server_state.world_spawn.is_some() || worlds.default_spawn().is_some();
        while let Some(peer) = spawn_known.then(|| raknet.accept()).flatten() {
            let addr = peer.addr;
            info!("New peer: {}", addr);
            let mut conn = Connection::new(
                addr,
                Arc::clone(&server_keypair),
                worlds.clone(),
                Arc::clone(&conn_config),
                server_state.world_spawn,
                server_state.effective_default_gamemode(conn_config.default_gamemode),
                server_state.effective_difficulty(),
                server_state.game_rules.clone(),
                false,
                Arc::clone(&event_manager),
                Arc::clone(&resource_packs),
            );
            conn.set_transport(peer.transport.clone());
            connections.insert(addr, conn);
            peers.insert(addr, peer);
        }
        tokio::select! {
            // Receive UDP packets (this awaits until data arrives)
            result = raknet.recv_and_process() => {
                crate::watchdog::checkpoint(1); // recv_and_process
                let recv_start = std::time::Instant::now();
                let _phase = crate::timings::phase("network_receive");
                if !result {
                    continue;
                }

                // Process events from all peers
                crate::watchdog::checkpoint(3); // process_peer_events@recv
                process_peer_events(
                    &mut peers,
                    &mut connections,
                    &mut raknet,
                    &mut registry,
                    &mut item_entities,
                    &mut passive_entities,
                    &mut mob_entities,
                    &mut world_state,
                    &mut server_state,
                    &plugin_manager,
                    &command_system,
                    &chunk_cache,
                    &mut should_stop,
                    &event_manager,
                    &mut dragon_fight,
                );
                drop(_phase);
                crate::timings::get().on_receive(std::time::Instant::now(), recv_start.elapsed());
            }

            // Tick sessions periodically
            _ = tick_clock.tick() => {
                // Heartbeat watchdog : bumpé ICI (et pas en haut de boucle) car
                // c'est le VRAI progrès du jeu. Si l'arm `recv` spin et affame
                // ce tick (bug Windows UDP CONNRESET), ou si une phase du tick
                // se bloque, le heartbeat gèle → watchdog déclenche.
                crate::watchdog::beat();
                crate::watchdog::checkpoint(4); // webui_snapshot / tick start
                let tick_start = std::time::Instant::now();
                server_tick += 1;
                // Un seul tick de jeu par période de cinq ticks serveur, pour tout le serveur.
                let game_tick = server_tick.is_multiple_of(crate::tick_clock::SERVER_TICKS_PER_GAME_TICK);
                let current_tps = {
                    let mut timings = crate::timings::get();
                    if game_tick {
                        timings.on_game_tick(tick_start);
                    }
                    timings.skipped_server_ticks += u64::from(tick_clock.take_dropped());
                    timings.tps()
                };
                webui_tps_tracker.on_tick();
                webui_snapshot_counter = webui_snapshot_counter.wrapping_add(1);
                let webui_phase = crate::timings::phase("webui");

                // Snapshot update ~20 Hz (tous les 5 server ticks à 100 TPS).
                if webui_snapshot_counter.is_multiple_of(5) {
                    let players_snap: Vec<mc_rs_webui::PlayerSnapshot> = registry
                        .players
                        .values()
                        .map(|p| mc_rs_webui::PlayerSnapshot {
                            addr: p.addr.to_string(),
                            name: p.name.clone(),
                            uuid: p.uuid,
                            xuid: p.xuid.clone(),
                            entity_id: p.entity_id as u64,
                            position: p.position,
                            yaw: p.yaw,
                            pitch: p.pitch,
                            head_yaw: p.head_yaw,
                            gamemode: p.gamemode,
                        })
                        .collect();
                    let chunks_loaded = chunk_cache.lock().map(|c| c.cached_count()).unwrap_or(0);
                    let world_time = world_state.time as i64;
                    let weather = if world_state.is_thundering {
                        "thunder"
                    } else if world_state.is_raining {
                        "rain"
                    } else {
                        "clear"
                    }
                    .to_string();
                    let item_count = item_entities.all().count() as u32;
                    let mob_count = mob_entities.all().count() as u32;
                    let passive_count = (passive_entities.tnt.len()
                        + passive_entities.falling_blocks.len()
                        + passive_entities.xp_orbs.len())
                        as u32;
                    let sessions = raknet.session_count() as u32;
                    // Live values (peuvent changer via commandes /difficulty, /gamemode, etc.)
                    let live_difficulty = server_state.effective_difficulty();
                    let live_gamemode = server_state
                        .persistent
                        .default_gamemode
                        .unwrap_or_else(|| config.gameplay.gamemode_id());
                    // Snapshot Query : reflète num_players + player_names temps réel.
                    // Ping RakNet et signalisation NetherNet : joueurs placés, comme BDS (suite `refus-plein`).
                    let placed = server_state.slots.taken();
                    let mut motd = raknet.motd();
                    if motd.online_players != placed {
                        motd.online_players = placed;
                        raknet.set_motd(motd);
                    }
                    if let Ok(mut qs) = query_snapshot.write() {
                        qs.num_players = players_snap.len() as u32;
                        qs.player_names = players_snap.iter().map(|p| p.name.clone()).collect();
                        qs.gametype = crate::query_protocol::gametype(live_gamemode).to_string();
                        qs.max_players = server_state.max_players;
                        qs.whitelist = server_state.persistent.whitelist_enabled;
                    }
                    if let Ok(mut snap) = webui_snapshot.try_write() {
                        snap.tps = current_tps;
                        snap.total_ticks = webui_tps_tracker.total_ticks();
                        snap.chunks_loaded = chunks_loaded;
                        snap.world_time = world_time;
                        snap.weather = weather;
                        snap.difficulty = live_difficulty;
                        snap.gamemode = live_gamemode;
                        snap.entities = mc_rs_webui::snapshot::EntityStats {
                            players: players_snap.len() as u32,
                            mobs: mob_count,
                            items: item_count,
                            passive: passive_count,
                        };
                        snap.net.active_sessions = sessions;
                        snap.players = players_snap;
                    }
                }

                // Push history rings ~1 Hz (tous les 100 server ticks à 100 TPS).
                webui_history_counter = webui_history_counter.wrapping_add(1);
                if webui_history_counter.is_multiple_of(100) {
                    let mut sys = webui_system_probe.latest();
                    // Threads du serveur affichés par le panneau : workers tokio, génération et écriture des chunks.
                    sys.tokio_workers = tokio::runtime::Handle::current().metrics().num_workers() as u32;
                    sys.chunk_workers = chunk_worker_threads as u32 + 1;
                    let now_unix = chrono::Utc::now().timestamp();
                    if let Ok(mut snap) = webui_snapshot.try_write() {
                        snap.system = sys;
                        // Collecte toutes les valeurs dans des locaux avant d'emprunter
                        // les rings mutablement (borrow checker).
                        let v_tps = snap.tps;
                        let v_players = snap.players.len() as f32;
                        let v_chunks = snap.chunks_loaded as f32;
                        let v_mem = snap.system.mem_mb;
                        let v_cpu = snap.system.cpu_percent;
                        let v_bi = snap.net.bytes_in_per_sec as f32;
                        let v_bo = snap.net.bytes_out_per_sec as f32;
                        let v_ent = (snap.entities.mobs
                            + snap.entities.items
                            + snap.entities.passive
                            + snap.entities.players) as f32;
                        snap.history_tps.push(v_tps, now_unix);
                        snap.history_players.push(v_players, now_unix);
                        snap.history_chunks.push(v_chunks, now_unix);
                        snap.history_mem_mb.push(v_mem, now_unix);
                        snap.history_cpu_percent.push(v_cpu, now_unix);
                        snap.history_bytes_in_per_sec.push(v_bi, now_unix);
                        snap.history_bytes_out_per_sec.push(v_bo, now_unix);
                        snap.history_entities_total.push(v_ent, now_unix);
                    }
                }

                drop(webui_phase);
                crate::watchdog::checkpoint(5); // raknet.tick_sessions
                let phase = crate::timings::phase("raknet");
                raknet.tick_sessions();
                drop(phase);
                let phase = crate::timings::phase("world_time");

                crate::watchdog::checkpoint(6); // world_tick
                // World tick (day/night cycle, weather)
                let world_packets = world_state.tick();
                for wp in world_packets {
                    match wp {
                        WorldPacket::ClockSync(time) => {
                            let time_bytes = crate::world_clock::sync_state(time);
                            for (addr, conn) in connections.iter_mut() {
                                if conn.is_in_game() {
                                    let pkt = conn.encode_compressed_packet(
                                        packet_id::SYNC_WORLD_CLOCKS,
                                        &time_bytes,
                                    );
                                    let prepared = conn.prepare_for_send(pkt);
                                    raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, false);
                                }
                            }
                        }
                        WorldPacket::LevelEvent(event, data) => {
                            let payload = crate::world::tick::encode_level_event(event, [0.0; 3], data);
                            for (addr, conn) in connections.iter_mut() {
                                if conn.is_in_game() {
                                    let pkt = conn.encode_compressed_packet(packet_id::LEVEL_EVENT, &payload);
                                    let prepared = conn.prepare_for_send(pkt);
                                    raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, false);
                                }
                            }
                        }
                    }
                }

                // Lits : nuit sautée quand assez de joueurs dorment.
                sleep_clock.tick(
                    &mut connections,
                    &mut world_state,
                    server_state.game_rules.int("playersSleepingPercentage"),
                );

                drop(phase);

                // Commandes : fonctions de `tick.json` et programmations de `/schedule`, une fois par tick de jeu.
                if game_tick {
                    let _phase = crate::timings::phase("commands");
                    commands::run_game_tick(
                        &command_system,
                        &mut connections,
                        &mut peers,
                        &mut raknet,
                        &mut registry,
                        &mut item_entities,
                        &mut mob_entities,
                        &mut world_state,
                        &mut server_state,
                        &plugin_manager,
                        &chunk_cache,
                        &mut should_stop,
                    );
                }

                crate::watchdog::checkpoint(7); // game_tick
                // Game tick (20 TPS = 1 game tick / 5 server ticks), le même pour tous les joueurs et pour le monde.
                // Santé, effets, faim, dégâts de l'environnement (`connection/health.rs`).
                let world_gametick_fired = game_tick;
                if game_tick {
                    let _phase = crate::timings::phase("players");
                    for (addr, conn) in connections.iter_mut() {
                        if !conn.is_in_game() {
                            continue;
                        }
                        let mut packets = conn.tick_window_resends();
                        packets.extend(conn.tick_game_state());
                        for pkt in packets {
                            let prepared = conn.prepare_for_send(pkt);
                            raknet.send_to_session(
                                addr,
                                prepared,
                                Reliability::ReliableOrdered,
                                false,
                            );
                        }
                    }
                }

                // Blocs (PMMP `World::tick` : mises à jour programmées, voisins, ticks aléatoires), puis envoi
                // de ce qu'ils ont produit, interactions des joueurs comprises.
                let phase = crate::timings::phase("blocks");
                if world_gametick_fired {
                    let rules = crate::block::server::rules(
                        &server_state.game_rules,
                        world_state.time,
                        &world_state,
                        server_state.effective_difficulty(),
                        config.server.view_distance,
                    );
                    let players: Vec<(i32, i32, i32)> = connections
                        .values()
                        .filter(|c| c.is_in_game())
                        .map(|c| {
                            (
                                c.current_dimension,
                                (c.position[0].floor() as i32) >> 4,
                                (c.position[2].floor() as i32) >> 4,
                            )
                        })
                        .collect();
                    let entities = crate::block::server::entity_boxes(
                        connections.values().filter(|c| c.is_in_game()).map(|c| {
                            let p = c.position;
                            (c.current_dimension, [p[0], p[1] - 1.621, p[2]])
                        }),
                        mob_entities.all(),
                        item_entities.all(),
                        projectiles.positions(),
                    );
                    let tick_players: Vec<(i32, crate::block::world::TickPlayer)> = connections
                        .values()
                        .filter(|c| c.is_in_game())
                        .map(|c| {
                            (
                                c.current_dimension,
                                crate::block::world::TickPlayer {
                                    runtime_id: c.entity_runtime_id,
                                    unique_id: c.entity_unique_id,
                                    eyes: c.position,
                                    creative: c.gamemode == 1,
                                    spectator: c.gamemode == 3,
                                    omen: {
                                        use crate::effects::EffectKind;
                                        let effects = &c.player.effects;
                                        if effects.has(EffectKind::TrialOmen) {
                                            Some(crate::block::world::Omen::Trial)
                                        } else {
                                            effects.get(EffectKind::BadOmen).map(|e| {
                                                crate::block::world::Omen::Bad {
                                                    amplifier: e.amplifier,
                                                }
                                            })
                                        }
                                    },
                                },
                            )
                        })
                        .collect();
                    crate::block::server::tick(&worlds, &rules, &players, &tick_players, &entities);
                }
                drop(phase);
                let phase = crate::timings::phase("block_effects");
                // Les explosions amorcent les wagonnets à TNT à portée (`tnt_minecart.rs`) et détruisent orbes et
                // objets au sol (`object_entities.rs`).
                let effects = send_block_effects(
                    &worlds,
                    &mut connections,
                    &mut raknet,
                    &mut item_entities,
                    &mut projectiles,
                    &mut block_entities,
                    world_gametick_fired,
                );
                for (dimension, position, xp) in effects.orbs {
                    spawn_and_broadcast_xp_orb(
                        &mut connections,
                        &mut raknet,
                        &mut passive_entities,
                        dimension,
                        position,
                        xp,
                    );
                }
                for (dimension, position) in effects.notes {
                    crate::entity_interact::allay::hear_note(&mut mob_entities, dimension, position);
                }
                for (dimension, position) in effects.silverfish {
                    let mut world = crate::player::world::World {
                        connections: &mut connections,
                        raknet: &mut raknet,
                        item_entities: &mut item_entities,
                        passive_entities: &mut passive_entities,
                        mob_entities: &mut mob_entities,
                    };
                    crate::effect_reactions::silverfish_from_block(&mut world, dimension, position);
                }
                for unique_id in effects.discarded_mobs {
                    let runtime_id = mob_entities
                        .all()
                        .find(|m| m.base.entity_unique_id == unique_id)
                        .map(|m| m.base.entity_runtime_id);
                    if let Some(mob) = runtime_id.and_then(|id| mob_entities.remove(id)) {
                        let remove = mob.remove_packet();
                        broadcast_entity_packet_culled(
                            &mut connections,
                            &mut raknet,
                            unique_id,
                            packet_id::REMOVE_ACTOR,
                            &remove,
                        );
                    }
                }
                for r in effects.item_spawners {
                    let (dimension, packets) = ominous_item_spawners.spawn(
                        r.dimension,
                        r.position,
                        r.item,
                        &mut rand::thread_rng(),
                    );
                    send_to_dimension(&mut connections, &mut raknet, dimension, &packets);
                }
                for request in effects.trial_mobs {
                    let mut world = crate::player::world::World {
                        connections: &mut connections,
                        raknet: &mut raknet,
                        item_entities: &mut item_entities,
                        passive_entities: &mut passive_entities,
                        mob_entities: &mut mob_entities,
                    };
                    crate::block::trial_spawner::mobs::spawn(
                        &mut world,
                        &worlds,
                        request,
                        server_state.effective_difficulty(),
                    );
                }
                // Magnétites des boussoles liées disparues : `Destroy` à tous les joueurs (`position_tracking.rs`).
                if world_gametick_fired {
                    let destroyed = worlds
                        .position_tracking()
                        .lock()
                        .map(|mut tracking| tracking.check_destroyed(&worlds))
                        .unwrap_or_default();
                    for payload in destroyed {
                        for (addr, conn) in connections.iter_mut() {
                            if !conn.is_in_game() {
                                continue;
                            }
                            let packet = conn.encode_compressed_packet(
                                mc_rs_proto::packets::packet_id::POSITION_TRACKING_DB_SERVER_BROADCAST,
                                &payload,
                            );
                            let prepared = conn.prepare_for_send(packet);
                            raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
                        }
                    }
                }
                // Sacs disparus : ContainerRegistryCleanup toutes les 300 ticks (`bundle.rs`).
                if world_gametick_fired {
                    let held = connections.values().flat_map(|conn| {
                        let inv = &conn.inventory;
                        inv.slots
                            .iter()
                            .chain(&inv.armor)
                            .chain([&inv.offhand, &inv.cursor])
                            .chain(&inv.craft_grid)
                            .chain(&inv.trade_input)
                            .chain(&inv.window)
                            .chain(&inv.station)
                            .map(|wrapper| &wrapper.item)
                            .chain(&inv.ender_chest)
                    });
                    let on_ground = item_entities.all().map(|entity| &entity.item);
                    if let Some(payload) = crate::bundle::cleanup_tick(held.chain(on_ground)) {
                        for (addr, conn) in connections.iter_mut() {
                            if !conn.is_in_game() {
                                continue;
                            }
                            let packet = conn.encode_compressed_packet(
                                mc_rs_proto::packets::packet_id::CONTAINER_REGISTRY_CLEANUP,
                                &payload,
                            );
                            let prepared = conn.prepare_for_send(packet);
                            raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
                        }
                    }
                }
                for (dimension, center, radius) in effects.explosions {
                    tnt_minecarts.on_explosion(dimension, center, radius);
                    crate::object_entities::blast(
                        dimension,
                        center,
                        radius,
                        &mut passive_entities,
                        &mut item_entities,
                        &mut connections,
                        &mut raknet,
                    );
                }
                drop(phase);
                // Ordonnanceur des plugins : il compte en ticks de jeu (20 par seconde), comme le
                // `TaskScheduler` de PocketMine-MP.
                let phase = crate::timings::phase("plugins");
                if game_tick {
                    let deferred = match plugin_manager.lock() {
                        Ok(mut manager) => {
                            manager.tick_scheduler();
                            manager.take_deferred()
                        }
                        Err(_) => Vec::new(),
                    };
                    // Demandes faites hors d'une commande (tâches, événements) : exécutées par la console, une
                    // fois le gestionnaire de plugins libéré (une commande peut lever des événements).
                    if !deferred.is_empty() {
                        let mut runtime = ExecutionContext::new(
                            CommandSource::Console,
                            &command_system,
                            &mut connections,
                            &mut peers,
                            &mut raknet,
                            &mut registry,
                            &mut item_entities,
                            &mut mob_entities,
                            &mut world_state,
                            &mut server_state,
                            &plugin_manager,
                            &chunk_cache,
                            &mut should_stop,
                        );
                        for action in deferred {
                            match action {
                                crate::plugin::DeferredAction::Broadcast { source, message } => {
                                    runtime.broadcast_chat(&source, &message);
                                }
                                crate::plugin::DeferredAction::RunCommand { plugin, line } => {
                                    if let Err(error) = runtime.run_command(&line) {
                                        warn!("Plugin {plugin}: /{line} : {error}");
                                    }
                                }
                            }
                        }
                    }
                }
                drop(phase);

                let phase = crate::timings::phase("spawning");
                if world_gametick_fired {
                    // Spawner naturel mob — utilise spawn_rules_vanilla.
                    // Tick par dimension active : chaque monde spawne ses propres mobs
                    // (overworld toujours + toute dimension où se trouve un joueur).
                    let mut rng = rand::thread_rng();
                    let mob_spawning = server_state.game_rules.bool("doMobSpawning");
                    let difficulty = server_state.effective_difficulty();
                    let phantom_players = if mob_spawning && server_state.game_rules.bool("doInsomnia") {
                        crate::mob_spawner::phantom::players(connections.values())
                    } else {
                        Vec::new()
                    };
                    for dim in active_dimensions(&connections) {
                        if let (true, Ok(mut cache)) = (mob_spawning, worlds.get(dim).lock()) {
                            crate::mob_spawner::tick(
                                &mut rng,
                                &registry,
                                &mut cache,
                                &mut mob_entities,
                                difficulty,
                                &mut world_state,
                                &server_state.command_state.mob_events,
                                &phantom_players,
                            );
                            // Spawners (block entities) : forteresse → blazes.
                            crate::mob_spawner::tick_spawners(
                                &mut rng,
                                &registry,
                                &mut cache,
                                &mut mob_entities,
                                difficulty,
                            );
                        }
                    }
                    // Créatures des structures des chunks générés (`structure_mobs.rs`).
                    for dim in active_dimensions(&connections) {
                        if let Ok(mut cache) = worlds.get(dim).lock() {
                            crate::structure_mobs::spawn_pending(&mut cache, &mut mob_entities, difficulty, mob_spawning);
                            let loaded = crate::entity_storage::spawn_loaded(
                                &mut cache,
                                &mut crate::entity_storage::Entities {
                                    mobs: &mut mob_entities,
                                    items: &mut item_entities,
                                    passive: &mut passive_entities,
                                    projectiles: &mut projectiles,
                                    blocks: &mut block_entities,
                                },
                            );
                            for orb in loaded.orbs {
                                broadcast_xp_orb(&mut connections, &mut raknet, &mut passive_entities, orb);
                            }
                            for b in loaded.broadcasts {
                                send_to_dimension(&mut connections, &mut raknet, b.dimension, &b.packets);
                            }
                        }
                    }

                    crate::summon::spawn_pending(
                        std::mem::take(&mut server_state.command_state.summons),
                        &mut crate::summon::World {
                            connections: &mut connections,
                            raknet: &mut raknet,
                            block_entities: &mut block_entities,
                            dragon_fight: &mut dragon_fight,
                            passive_entities: &mut passive_entities,
                            projectiles: &mut projectiles,
                            lightning: &mut lightning,
                        },
                    );
                    lightning.tick(&mut crate::lightning::World {
                        connections: &mut connections,
                        raknet: &mut raknet,
                        mob_entities: &mut mob_entities,
                        item_entities: &mut item_entities,
                        worlds: &worlds,
                        difficulty,
                    });
                    // Combat de l'ender dragon (`dragon_fight_manager.rs`).
                    crate::dragon_fight_manager::place_requested_crystals(
                        &mut connections,
                        &mob_entities,
                        &mut dragon_fight,
                    );
                    let end_has_players = connections
                        .values()
                        .any(|c| c.is_in_game() && c.current_dimension == 2);
                    let dragon = dragon_fight.dragon_runtime_id().map(|rid| {
                        mob_entities
                            .all()
                            .find(|m| m.base.entity_runtime_id == rid)
                            .map(|m| m.base.position)
                    });
                    let mut effects = Vec::new();
                    if let Ok(mut end) = worlds.get(2).lock() {
                        effects = dragon_fight.tick(
                            end_has_players,
                            dragon.flatten(),
                            &mut end,
                            world_seed,
                            server_state.game_rules.bool("doMobSpawning"),
                        );
                        if dragon.is_some_and(|p| p.is_none()) {
                            effects.extend(dragon_fight.on_dragon_died(&mut end));
                            info!("[dragon] dragon tué : portail de sortie rallumé");
                        }
                    }
                    crate::dragon_fight_effects::apply(
                        effects,
                        &mut dragon_fight,
                        &mut connections,
                        &mut raknet,
                        &mut item_entities,
                        &mut passive_entities,
                        &mut mob_entities,
                        &|dimension| worlds.arc(dimension),
                    );
                    show_end_crystals(&mut connections, &mut raknet, dragon_fight.crystals());
                }

                drop(phase);
                // Tick-based chunk sending (rate limited, spiral order). Une fois par tick de jeu, comme
                // `Player::doChunkRequests` de PMMP, `CHUNKS_PER_TICK` chunks par joueur au plus. À chaque tick
                // serveur (100 par seconde), le compte à rebours de `order_chunks` s'écoulait cinq fois trop vite ;
                // avec trente joueurs en vol, le p99 des commandes est passé de 2,9 à 1,4 s (40-PERFORMANCE.md).
                let phase = crate::timings::phase("chunk_send");
                for (addr, conn) in connections.iter_mut() {
                    if game_tick && conn.should_stream_chunks() {
                        let chunk_responses = conn.send_queued_chunks();
                        for resp in chunk_responses {
                            let prepared = conn.prepare_for_send(resp);
                            raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, false);
                        }
                        // `/genbench` : relevé et barre d'action, juste après l'envoi des chunks du tick.
                        for resp in crate::gen_bench::on_game_tick(*addr, conn) {
                            let prepared = conn.prepare_for_send(resp);
                            raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, false);
                        }
                    }
                }
                if game_tick {
                    crate::gen_bench::end_if_player_left(&connections);
                }

                drop(phase);
                crate::watchdog::checkpoint(10); // item_tick
                let phase = crate::timings::phase("items");
                // Items : chaque dimension active contre son propre monde.
                let mut item_tick_result = crate::item_entities::TickResult {
                    despawned: Vec::new(),
                    pickup_candidates: Vec::new(),
                    movement_updates: Vec::new(),
                };
                for dim in active_dimensions(&connections) {
                    let Ok(mut cache) = worlds.get(dim).lock() else {
                        continue;
                    };
                    let mut result = item_entities.tick(&registry, &mut cache);
                    drop(cache);
                    for update in result.movement_updates.drain(..) {
                        pending_moves.push(crate::entity_moves::PendingMove {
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
                    item_tick_result
                        .pickup_candidates
                        .append(&mut result.pickup_candidates);
                }

                for entity in item_tick_result.despawned {
                    let remove_bytes = entity.remove_packet();
                    broadcast_entity_remove_culled(
                        &mut connections,
                        &mut raknet,
                        entity.entity_unique_id,
                        &remove_bytes,
                    );
                }

                // BDS ramasse les objets d'un même tick dans l'ordre de leur création : neuf objets jetés puis
                // ramassés ensemble retrouvent leurs cases (suite `objets`, harnais `ramassage-*`).
                item_tick_result
                    .pickup_candidates
                    .sort_by_key(|pickup| pickup.entity_runtime_id);
                for pickup in item_tick_result.pickup_candidates {
                    let Some(entity) = item_entities
                        .all()
                        .find(|entity| entity.entity_runtime_id == pickup.entity_runtime_id)
                        .cloned()
                    else {
                        continue;
                    };

                    let collected = if let Some(conn) = connections.get_mut(&pickup.player_addr) {
                        // PMMP `Inventory::addItem()` via le manager — déclenche
                        // le listener (track + pending_sync) pour chaque slot
                        // modifié. Le sync wire est ensuite émis par
                        // `tick_inventory_flush()`.
                        let added = conn
                            .inventory_manager
                            .add_item_to_main(&mut conn.inventory, entity.item.clone());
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
                        continue;
                    };

                    let Some(removed_entity) = item_entities.remove(pickup.entity_runtime_id) else {
                        continue;
                    };

                    info!(
                        "[{}] Picked up item entity {} (item_id={})",
                        pickup.player_addr,
                        removed_entity.entity_runtime_id,
                        removed_entity.item.id,
                    );

                    for packet in sync_packets {
                        raknet.send_to_session(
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
                    for (addr, conn) in connections.iter_mut() {
                        if !conn.is_in_game() {
                            continue;
                        }
                        if !conn.visible_entities.remove(&removed_entity.entity_unique_id) {
                            continue;
                        }
                        let take_pkt = conn.encode_compressed_packet(
                            packet_id::TAKE_ITEM_ACTOR,
                            &take_bytes,
                        );
                        let take_prepared = conn.prepare_for_send(take_pkt);
                        raknet.send_to_session(
                            addr,
                            take_prepared,
                            Reliability::ReliableOrdered,
                            true,
                        );

                        let remove_pkt = conn.encode_compressed_packet(
                            packet_id::REMOVE_ACTOR,
                            &remove_bytes,
                        );
                        let remove_prepared = conn.prepare_for_send(remove_pkt);
                        raknet.send_to_session(
                            addr,
                            remove_prepared,
                            Reliability::ReliableOrdered,
                            true,
                        );
                    }
                }

                drop(phase);
                let phase = crate::timings::phase("xp_orbs");
                // --- Tick des orbes d'XP : attraction vers le joueur proche,
                // ramassage (→ XP crédité), expiration. Tick serveur (100 TPS). ---
                {
                    let orb_players: Vec<(u64, i32, [f32; 3])> = connections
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
                            .filter(|(_, d, _)| {
                                *d <= crate::passive_entities::XP_ORB_ATTRACT_RANGE
                            })
                            .min_by(|a, b| {
                                a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal)
                            })
                    };
                    let is_solid = |dim: i32, [x, y, z]: [i32; 3]| {
                        worlds.get(dim).lock().is_ok_and(|cache| {
                            cache.peek_block(x, y, z).is_some_and(|id| {
                                crate::block::physics::support(id, crate::block::facing::Facing::Up)
                                    .is_full()
                            })
                        })
                    };
                    let orb_tick = passive_entities.tick_xp_orbs(find_closest, is_solid);
                    // Mouvements (attraction) → MoveActorAbsolute aux joueurs qui la voient.
                    for (uid, _pos, move_pkt) in orb_tick.movements {
                        for (addr, conn) in connections.iter_mut() {
                            if conn.is_in_game() && conn.visible_entities.contains(&uid) {
                                let pkt = conn.encode_compressed_packet(
                                    packet_id::MOVE_ACTOR_ABSOLUTE,
                                    &move_pkt,
                                );
                                let prep = conn.prepare_for_send(pkt);
                                raknet.send_to_session(
                                    addr,
                                    prep,
                                    Reliability::ReliableOrdered,
                                    false,
                                );
                            }
                        }
                    }
                    // Expirations → RemoveActor.
                    for (uid, remove_pkt) in orb_tick.despawns {
                        broadcast_entity_remove_culled(
                            &mut connections,
                            &mut raknet,
                            uid,
                            &remove_pkt,
                        );
                    }
                    // Ramassages → RemoveActor + crédit XP au joueur (les attributs
                    // XP désynchronisés partent au prochain `tick_game_state`).
                    for (player_rid, xp, uid, remove_pkt) in orb_tick.pickups {
                        broadcast_entity_remove_culled(
                            &mut connections,
                            &mut raknet,
                            uid,
                            &remove_pkt,
                        );
                        if let Some(conn) = connections
                            .values_mut()
                            .find(|c| c.entity_runtime_id == player_rid)
                        {
                            conn.pick_up_experience_orb(xp);
                        }
                    }
                }

                drop(phase);
                let phase = crate::timings::phase("entity_interact");
                // Règles de jeu lues par les mobs : butin et dégâts au terrain.
                mob_entities.mob_loot = server_state.game_rules.bool("doMobLoot");
                mob_entities.entity_drops = server_state.game_rules.bool("doEntityDrops");
                mob_entities.mob_griefing = server_state.game_rules.bool("mobGriefing");
                // Spike crystals still standing: the dragon takes its outer ring and its odds from them.
                mob_entities.end_crystals = dragon_fight
                    .crystals()
                    .iter()
                    .filter(|c| c.spike.is_some() && c.dimension == 2)
                    .count() as u32;
                // Interactions avec les entités : cœurs, laisses, montures, villageois.
                crate::entity_interact::tick(&mut crate::entity_interact::Ctx {
                    connections: &mut connections,
                    raknet: &mut raknet,
                    mobs: &mut mob_entities,
                    items: &mut item_entities,
                    passive: &mut passive_entities,
                    server_state: &server_state,
                });
                // Présages et raids des villages (`crate::raid::raids`), au rythme du jeu.
                if world_gametick_fired {
                    world_state.raids.tick(
                        &mut crate::entity_interact::Ctx {
                            connections: &mut connections,
                            raknet: &mut raknet,
                            mobs: &mut mob_entities,
                            items: &mut item_entities,
                            passive: &mut passive_entities,
                            server_state: &server_state,
                        },
                        &mut projectiles,
                        &worlds,
                    );
                }

                drop(phase);
                crate::watchdog::checkpoint(9); // mob_tick
                let phase = crate::timings::phase("mobs");
                // Fix deadlock : on NE tient PAS le guard `chunk_cache` pendant
                // les envois réseau (raknet.send_to_session). On collecte le
                // résultat du tick sous lock, on relâche le guard, PUIS on
                // émet les paquets. Tenir un std::sync::Mutex pendant un appel
                // réseau potentiellement bloquant est une cause de gel.
                // Snapshot des joueurs en jeu pour l'IA des mobs (sensors).
                // Dégâts mêlée/flèche des mobs mis à l'échelle selon la difficulté.
                let difficulty = server_state.effective_difficulty();
                let dmg_mult = difficulty_damage_multiplier(difficulty);
                mob_entities.difficulty = difficulty;
                // Jour (sun-burning des zombies/skeletons) : hors plage de nuit Bedrock.
                let is_day = crate::world::tick::is_daytime(world_state.time);
                // IA des mobs + flèches, tickées PAR dimension active : chaque monde
                // contre son propre cache, avec seulement SES joueurs (ciblage correct).
                for tick_dim in active_dimensions(&connections) {
                    let dim_cache_arc = worlds.arc(tick_dim);
                    let player_snapshots: Vec<crate::ai::PlayerSnapshot> = connections
                        .values()
                        .filter(|c| c.is_in_game() && c.current_dimension == tick_dim)
                        .map(|c| crate::ai::PlayerSnapshot {
                            runtime_id: c.entity_runtime_id,
                            // Pieds du joueur : l'IA ajoute elle-même la hauteur des yeux.
                            position: c.feet_position(),
                            gamemode: c.gamemode,
                            alive: c
                                .attributes
                                .must_get(crate::attribute::ids::HEALTH)
                                .current_value
                                > 0.0,
                            held_item: c
                                .inventory
                                .slots
                                .get(c.inventory.held_slot as usize)
                                .map(|s| s.item.id)
                                .unwrap_or(0),
                            look_dir: {
                                // Vecteur de visée (convention Bedrock yaw/pitch).
                                let (sy, cy) = c.yaw.to_radians().sin_cos();
                                let (sp, cp) = c.pitch.to_radians().sin_cos();
                                [-sy * cp, -sp, cy * cp]
                            },
                            mob: false,
                        })
                        .collect();
                if game_tick {
                    for conn in connections.values_mut().filter(|c| c.current_dimension == tick_dim) {
                        if std::mem::take(&mut conn.player.shoulder_drop) {
                            mob_entities.drop_shoulders(conn.entity_runtime_id);
                        }
                    }
                }
                // IA et physique des mobs au tick de jeu (20 par seconde), comme Bedrock.
                // Le soleil ne brûle les morts-vivants que dans l'Overworld.
                let mob_tick_result = match dim_cache_arc.lock() {
                    Ok(mut cache) if game_tick => Some(mob_entities.tick(
                        &mut cache,
                        &player_snapshots,
                        is_day && tick_dim == 0,
                    )),
                    _ => None,
                };
                if let Some(tick_result) = mob_tick_result {
                    crate::mob_network::broadcast(
                        &mut connections,
                        &mut raknet,
                        &mut mob_entities,
                        tick_dim,
                    );
                    // Attaques mob→joueur (drainées hors du tick, comme les
                    // syncedActions d'Allay) : on réutilise le chemin combat PvP.
                    for effect in tick_result.attack_requests {
                        match effect {
                            crate::ai::AiEffect::Attack {
                                attacker_runtime_id,
                                attacker_position,
                                target_runtime_id,
                                damage,
                                kinetic,
                            } => {
                                // Coup de mêlée : ActorEvent 4 (`ARM_SWING`), comme BDS 1.26.66.1
                                // (suite survie-combat), et pas un Animate.
                                // Le coup au contact du slime (`area_attack`) n'a pas d'ARM_SWING chez BDS.
                                let contact = mob_entities
                                    .get(attacker_runtime_id)
                                    .is_some_and(|m| crate::ai::slime::moves_by_jumps(m.kind));
                                if kinetic.is_none() {
                                    if !contact {
                                        let swing = crate::combat_packets::encode_actor_event(
                                            attacker_runtime_id,
                                            crate::combat_packets::actor_event::ARM_SWING,
                                            0,
                                        );
                                        broadcast_packet_dim(
                                            &mut connections,
                                            &mut raknet,
                                            tick_dim,
                                            packet_id::ACTOR_EVENT,
                                            &swing,
                                        );
                                    }
                                    // Le zombie joue `attack` à mi-hauteur de sa boîte, coup paré ou non (BDS
                                    // 1.26.70.3 : `bouclier/pare-zombie`, `zombie-de-dos`,
                                    // `survie-combat/zombie-attaque` ; le zombie-villageois ne le joue pas).
                                    if let Some(sound) = mob_entities
                                        .get(attacker_runtime_id)
                                        .and_then(crate::mob_entities::melee_attack_sound)
                                    {
                                        broadcast_packet_dim(
                                            &mut connections,
                                            &mut raknet,
                                            tick_dim,
                                            packet_id::LEVEL_SOUND_EVENT,
                                            &sound,
                                        );
                                    }
                                }
                                // Cible qui est un mob (villageois visé par un zombie) : coup porté au mob.
                                if mob_entities.get(target_runtime_id).is_some() {
                                    crate::mob_vs_mob::strike(
                                        &mut mob_entities,
                                        &mut connections,
                                        &mut raknet,
                                        &mut item_entities,
                                        attacker_runtime_id,
                                        target_runtime_id,
                                        damage,
                                        difficulty,
                                    );
                                    continue;
                                }
                                let (fire, effect) = if kinetic.is_none() {
                                    (
                                        mob_entities.fire_spread_seconds(attacker_runtime_id, difficulty),
                                        mob_entities.attack_effect(attacker_runtime_id, difficulty),
                                    )
                                } else {
                                    (None, None)
                                };
                                let landed = apply_mob_attack_to_player(
                                    &mut connections,
                                    &mut raknet,
                                    &mut item_entities,
                                    &mut passive_entities,
                                    &mut mob_entities,
                                    attacker_runtime_id,
                                    attacker_position,
                                    target_runtime_id,
                                    crate::event::entity::DamageCause::EntityAttack,
                                    damage * dmg_mult,
                                    None,
                                    kinetic,
                                );
                                if let Some(conn) = connections
                                    .values_mut()
                                    .find(|c| landed && c.entity_runtime_id == target_runtime_id)
                                {
                                    if let Some(seconds) = fire {
                                        conn.set_on_fire(seconds);
                                    }
                                    if let Some(effect) = effect {
                                        conn.add_effect(effect);
                                    }
                                }
                            }
                            crate::ai::AiEffect::Explode {
                                attacker_runtime_id,
                                center,
                            } => {
                                apply_mob_explosion(
                                    &mut connections,
                                    &mut raknet,
                                    &mut item_entities,
                                    &mut passive_entities,
                                    &mut mob_entities,
                                    &dim_cache_arc,
                                    crate::explosion::ExplosionSource::Creeper,
                                    attacker_runtime_id,
                                    center,
                                );
                            }
                            crate::ai::AiEffect::DragonFlame { dragon, at } => {
                                crate::mob_projectiles::dragon_flame(
                                    &mut projectiles,
                                    dragon,
                                    at,
                                    tick_dim,
                                );
                            }
                            shot @ (crate::ai::AiEffect::ShootArrow { .. }
                            | crate::ai::AiEffect::ShootFireball { .. }) => {
                                let sounds = crate::mob_projectiles::launch(
                                    &mut projectiles,
                                    &mob_entities,
                                    &connections,
                                    &shot,
                                    tick_dim,
                                    dmg_mult,
                                );
                                for sound in &sounds {
                                    broadcast_packet_dim(
                                        &mut connections,
                                        &mut raknet,
                                        tick_dim,
                                        packet_id::LEVEL_SOUND_EVENT,
                                        sound,
                                    );
                                }
                            }
                        }
                    }
                    // Crocs d'évocateur : paquets de la dimension, puis coups aux joueurs (dégâts magiques,
                    // recul depuis l'évocateur comme chez BDS).
                    for (dimension, id, bytes) in tick_result.dimension_packets {
                        broadcast_packet_dim(&mut connections, &mut raknet, dimension, id, &bytes);
                    }
                    for hit in tick_result.fang_hits {
                        apply_mob_attack_to_player(
                            &mut connections,
                            &mut raknet,
                            &mut item_entities,
                            &mut passive_entities,
                            &mut mob_entities,
                            hit.owner,
                            hit.owner_position,
                            hit.player,
                            crate::event::entity::DamageCause::Magic,
                            crate::mob_spells::FANG_DAMAGE,
                            None,
                            None,
                        );
                    }
                    // Corps des mobs morts, au bout de l'animation de mort : RemoveActor, puis XP.
                    for (dimension, bytes) in tick_result.sounds {
                        broadcast_packet_dim(
                            &mut connections,
                            &mut raknet,
                            dimension,
                            packet_id::LEVEL_SOUND_EVENT,
                            &bytes,
                        );
                    }
                    for corpse in tick_result.corpses_removed {
                        // Monture d'un perroquet d'épaule : le joueur lui-même, qui ne figure pas dans ses entités
                        // visibles. Destinataires relevés avant le retrait du corps, qui l'en ôte.
                        let shoulder_viewers: Vec<SocketAddr> = corpse
                            .dismount
                            .as_ref()
                            .filter(|link| {
                                connections
                                    .values()
                                    .any(|c| c.entity_unique_id == link.ridden_unique_id)
                            })
                            .map(|link| {
                                connections
                                    .iter()
                                    .filter(|(_, c)| {
                                        c.is_in_game()
                                            && (c.entity_unique_id == link.ridden_unique_id
                                                || c.visible_entities.contains(&corpse.unique))
                                    })
                                    .map(|(addr, _)| *addr)
                                    .collect()
                            })
                            .unwrap_or_default();
                        // Fin de la mort du wither : second ActorEvent de mort, dernière explosion, puis retrait et
                        // butin (BDS 1.26.70.3, harnais `wither/mort`).
                        let wither = corpse.wither;
                        if let Some(dying) = &wither {
                            broadcast_entity_packet_culled(
                                &mut connections,
                                &mut raknet,
                                corpse.unique,
                                packet_id::ACTOR_EVENT,
                                &crate::combat_packets::death_animation(dying.runtime_id),
                            );
                            apply_mob_explosion(
                                &mut connections,
                                &mut raknet,
                                &mut item_entities,
                                &mut passive_entities,
                                &mut mob_entities,
                                &dim_cache_arc,
                                crate::explosion::ExplosionSource::Wither,
                                dying.runtime_id,
                                dying.explosion_center(),
                            );
                        }
                        broadcast_entity_remove_culled(
                            &mut connections,
                            &mut raknet,
                            corpse.unique,
                            &corpse.remove,
                        );
                        if let Some(dying) = wither {
                            for drop in dying.drops {
                                spawn_and_broadcast_item_entity(
                                    "mob-death",
                                    &mut connections,
                                    &mut raknet,
                                    &mut item_entities,
                                    PendingItemEntitySpawn::with_scatter(drop, dying.position)
                                        .with_dimension(corpse.dimension),
                                );
                            }
                        }
                        if let Some(link) = corpse.dismount {
                            let ridden = link.ridden_unique_id;
                            let payload = mc_rs_proto::packets::entity::SetActorLink { link }.encode();
                            if shoulder_viewers.is_empty() {
                                broadcast_entity_packet_culled(
                                    &mut connections,
                                    &mut raknet,
                                    ridden,
                                    packet_id::SET_ACTOR_LINK,
                                    &payload,
                                );
                            }
                            for addr in &shoulder_viewers {
                                if let Some(conn) = connections.get_mut(addr) {
                                    let pkt = conn.encode_compressed_packet(packet_id::SET_ACTOR_LINK, &payload);
                                    let prep = conn.prepare_for_send(pkt);
                                    raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, true);
                                }
                            }
                        }
                        // Villageois relevé en zombie-villageois, zombie-villageois guéri : le remplaçant apparaît
                        // juste après le RemoveActor, comme chez BDS.
                        if let Some(replacement) = corpse.replacement {
                            crate::zombification::spawn_replacement(
                                &mut connections,
                                &mut raknet,
                                &mut mob_entities,
                                *replacement,
                            );
                        }
                        // Orbes de tailles PMMP `splitIntoOrbSizes`, comme BDS 1.26.70.3 (wither : 37, 7, 3 et 3).
                        if let Some((position, xp)) = corpse.xp {
                            for size in crate::passive_entities::split_into_orb_sizes(xp) {
                                spawn_and_broadcast_xp_orb(
                                    &mut connections,
                                    &mut raknet,
                                    &mut passive_entities,
                                    corpse.dimension,
                                    position,
                                    size,
                                );
                            }
                        }
                    }
                    // Retrait des mobs trop éloignés ou incompatibles avec la difficulté paisible.
                    for mob in tick_result.despawned {
                        let remove_bytes = mob.remove_packet();
                        broadcast_entity_remove_culled(
                            &mut connections,
                            &mut raknet,
                            mob.base.entity_unique_id,
                            &remove_bytes,
                        );
                    }
                    // Effets de statut des mobs (`mob_effects`) : MobEffect, métadonnées, attributs.
                    for (unique, id, bytes) in tick_result.viewer_packets {
                        broadcast_entity_packet_culled(&mut connections, &mut raknet, unique, id, &bytes);
                    }
                    apply_wither_block_breaks(
                        &mut connections,
                        &mut raknet,
                        &mut item_entities,
                        &dim_cache_arc,
                        mob_entities.mob_griefing,
                        tick_result.wither_block_breaks,
                    );
                    // Explosions des withers : fin de charge, moitié de vie (avec ses wither squelettes).
                    for (runtime_id, center) in tick_result.wither_explosions {
                        let half = mob_entities
                            .get(runtime_id)
                            .and_then(|m| crate::mob_wither::half_skeletons(m, center).map(|h| (h, m.base.dimension)));
                        apply_mob_explosion(
                            &mut connections,
                            &mut raknet,
                            &mut item_entities,
                            &mut passive_entities,
                            &mut mob_entities,
                            &dim_cache_arc,
                            crate::explosion::ExplosionSource::Wither,
                            runtime_id,
                            center,
                        );
                        if let Some(((count, at), dimension)) = half {
                            let difficulty = mob_entities.difficulty;
                            for _ in 0..count {
                                let mut skeleton = mob_entities
                                    .spawn(crate::mob_entities::MobKind::WitherSkeleton, at);
                                skeleton.spawned_in_world(&[], difficulty);
                                skeleton.base.dimension = dimension;
                                if let Some(stored) = mob_entities.get_mut(skeleton.base.entity_runtime_id) {
                                    stored.base = skeleton.base;
                                    stored.equipment = skeleton.equipment;
                                }
                            }
                        }
                    }
                    // Changements de flag (ONFIRE du sun-burning) → SetActorData cullé.
                    for (unique, bytes) in tick_result.metadata_updates {
                        for (addr, conn) in connections.iter_mut() {
                            if conn.is_in_game() && conn.visible_entities.contains(&unique) {
                                let pkt =
                                    conn.encode_compressed_packet(packet_id::SET_ACTOR_DATA, &bytes);
                                let prep = conn.prepare_for_send(pkt);
                                raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, true);
                            }
                        }
                    }
                    // Dégâts environnementaux (feu, chute) : mêmes conséquences que PvE.
                    // Pas d'agresseur → aucune colère (`hurt_by_target`).
                    for (id, amount, cause) in tick_result.damage_requests {
                        apply_mob_damage_broadcast(
                            &mut mob_entities,
                            &mut connections,
                            &mut raknet,
                            &mut item_entities,
                            id,
                            amount,
                            None,
                            cause,
                        );
                    }
                    // Changements de blocs (mouton qui mange l'herbe) → UpdateBlock.
                    for (pos, runtime_id) in tick_result.block_changes {
                        let payload = mc_rs_proto::packets::world::UpdateBlock {
                            position: pos,
                            runtime_id,
                            flags: 3,
                            layer: 0,
                        }
                        .encode();
                        broadcast_packet_dim(
                            &mut connections,
                            &mut raknet,
                            tick_dim,
                            packet_id::UPDATE_BLOCK,
                            &payload,
                        );
                    }
                }

                } // fin boucle par dimension (IA mobs)
                drop(phase);
                // Mouvements des mobs et des items : une fois par tick de jeu (`entity_moves.rs`).
                if game_tick && !pending_moves.is_empty() {
                    let _phase = crate::timings::phase("entity_moves");
                    let alive: std::collections::HashSet<i64> = mob_entities
                        .all()
                        .map(|m| m.base.entity_unique_id)
                        .chain(item_entities.all().map(|i| i.entity_unique_id))
                        .collect();
                    for m in pending_moves.take(|id| alive.contains(&id)) {
                        broadcast_entity_movement_culled(
                            &mut connections,
                            &mut raknet,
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
                // Mèche et chute des wagonnets à TNT, après le mouvement des mobs (`tnt_minecart.rs`).
                if game_tick {
                    tnt_minecarts.tick(&mut crate::tnt_minecart::World {
                        connections: &mut connections,
                        raknet: &mut raknet,
                        mob_entities: &mut mob_entities,
                        worlds: &worlds,
                    });
                    for (dimension, center, radius) in tnt_minecarts.take_blasts() {
                        crate::object_entities::blast(
                            dimension,
                            center,
                            radius,
                            &mut passive_entities,
                            &mut item_entities,
                            &mut connections,
                            &mut raknet,
                        );
                    }
                    // Objets au sol aspirés par les wagonnets à entonnoir (`hopper_minecart.rs`).
                    crate::hopper_minecart::tick(&mut crate::hopper_minecart::World {
                        connections: &mut connections,
                        raknet: &mut raknet,
                        mob_entities: &mut mob_entities,
                        item_entities: &mut item_entities,
                        worlds: &worlds,
                    });
                }
                let phase = crate::timings::phase("mob_sounds_bosses");

                // Pas de son d'ambiance envoyé par le serveur : chez BDS 1.26.66.1 (33 captures), le client le
                // joue seul d'après les métadonnées 108 à 110 de l'AddActor.

                // Barres de boss : SHOW (porte la santé) aux joueurs de la dimension de chaque boss vivant,
                // HIDE à ceux qui la voyaient et ne sont plus avec lui (boss disparu ou joueur parti).
                // BDS 1.26.70.3 renvoie le SHOW du wither toutes les secondes (harnais `wither`), et pendant son
                // animation de mort avec une vie nulle.
                // shortcut: cadence et titre de la barre du dragon non relevés (ceux du wither appliqués) ; à mesurer avec un harnais du combat contre le dragon.
                {
                    let period = crate::mob_wither::BOSS_BAR_PERIOD
                        * crate::tick_clock::SERVER_TICKS_PER_GAME_TICK;
                    let resend = server_tick.is_multiple_of(period);
                    let mut bosses: Vec<(i64, i32, Vec<u8>)> = mob_entities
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
                    bosses.extend(mob_entities.dying_withers().map(|(unique, dimension)| {
                        let kind = crate::mob_entities::MobKind::Wither;
                        let show = crate::visuals::boss_show(
                            unique,
                            kind.boss_bar_title(),
                            0.0,
                            kind.boss_bar_color(),
                        );
                        (unique, dimension, show)
                    }));
                    let mut current: std::collections::HashSet<(SocketAddr, i64)> =
                        std::collections::HashSet::new();
                    for (addr, conn) in connections.iter_mut() {
                        if !conn.is_in_game() {
                            continue;
                        }
                        for (uid, dim, show) in &bosses {
                            if *dim != conn.current_dimension {
                                continue;
                            }
                            current.insert((*addr, *uid));
                            if !resend && shown_bosses.contains(&(*addr, *uid)) {
                                continue;
                            }
                            let pkt = conn.encode_compressed_packet(packet_id::BOSS_EVENT, show);
                            let prep = conn.prepare_for_send(pkt);
                            raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, false);
                        }
                    }
                    // Boss disparu (mort, retiré) : pas de HIDE, BDS 1.26.70.3 n'en envoie pas (harnais `wither`).
                    for (addr, uid) in shown_bosses
                        .difference(&current)
                        .filter(|(_, uid)| bosses.iter().any(|(boss, _, _)| boss == uid))
                    {
                        if let Some(conn) = connections.get_mut(addr) {
                            let bytes = crate::visuals::boss_hide(*uid);
                            let pkt = conn.encode_compressed_packet(packet_id::BOSS_EVENT, &bytes);
                            let prep = conn.prepare_for_send(pkt);
                            raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, false);
                        }
                    }
                    shown_bosses = current;
                }

                drop(phase);
                let phase = crate::timings::phase("visibility");
                entity_visibility_scan_counter += 1;
                if entity_visibility_scan_counter >= 20 {
                    entity_visibility_scan_counter = 0;
                    entity_visibility_scan(&mut connections, &mut raknet, &item_entities);
                }

                drop(phase);
                crate::watchdog::checkpoint(11); // autosave
                let phase = crate::timings::phase("autosave");
                // Sauvegarde automatique toutes les 1500 ticks serveur (15 s) des chunks modifiés. Seule la
                // sérialisation reste dans la boucle : l'écriture dans la LevelDB et son flush (jusqu'à
                // 800 ms quand des joueurs explorent, 40-PERFORMANCE.md) passent au thread d'écriture.
                auto_save_counter += 1;
                if server_state.auto_save_enabled && auto_save_counter >= 1500 {
                    auto_save_counter = 0;
                    worlds.save_all_dirty_in_background();
                    crate::entity_storage::save_all(
                        &worlds,
                        &crate::entity_storage::Entities {
                            mobs: &mut mob_entities,
                            items: &mut item_entities,
                            passive: &mut passive_entities,
                            projectiles: &mut projectiles,
                            blocks: &mut block_entities,
                        },
                        false,
                    );
                }

                drop(phase);
                let phase = crate::timings::phase("chunk_unload");
                // Déchargement des chunks que plus rien n'utilise, une fois par seconde (PMMP `World::doTick` →
                // `unloadChunks`, après 30 s sans chargeur).
                chunk_unload_counter += 1;
                if chunk_unload_counter >= 100 {
                    chunk_unload_counter = 0;
                    let in_use = chunks_in_use(
                        &connections,
                        &mob_entities,
                        &item_entities,
                        &passive_entities,
                        projectiles
                            .unsaved_positions()
                            .chain(block_entities.positions()),
                        server_state.world_spawn.or_else(|| worlds.default_spawn()),
                    );
                    let unloaded = worlds.unload_unused(&in_use);
                    for (dim, chunks) in unloaded.iter().enumerate() {
                        if chunks.is_empty() {
                            continue;
                        }
                        let Ok(mut cache) = worlds.get(dim as i32).lock() else {
                            continue;
                        };
                        let removed = crate::entity_storage::unload_chunks(
                            &mut cache,
                            chunks,
                            &mut crate::entity_storage::Entities {
                                mobs: &mut mob_entities,
                                items: &mut item_entities,
                                passive: &mut passive_entities,
                                projectiles: &mut projectiles,
                                blocks: &mut block_entities,
                            },
                        );
                        drop(cache);
                        for id in removed {
                            let remove = RemoveEntity {
                                entity_unique_id: id,
                            }
                            .encode();
                            broadcast_entity_remove_culled(&mut connections, &mut raknet, id, &remove);
                        }
                    }
                }

                drop(phase);
                crate::watchdog::checkpoint(12); // process_peer_events@tick
                let phase = crate::timings::phase("player_packets");
                // Also check for events after session ticks
                process_peer_events(
                    &mut peers,
                    &mut connections,
                    &mut raknet,
                    &mut registry,
                    &mut item_entities,
                    &mut passive_entities,
                    &mut mob_entities,
                    &mut world_state,
                    &mut server_state,
                    &plugin_manager,
                    &command_system,
                    &chunk_cache,
                    &mut should_stop,
                    &event_manager,
                    &mut dragon_fight,
                );

                drop(phase);
                if game_tick {
                    let _phase = crate::timings::phase("player_presence");
                    crate::player::presence::sync(&mut connections, &mut raknet);
                }
                // Projectiles, puis paquets et demandes des joueurs (santé, coups, objets) :
                // `projectile/`, `player/world.rs`.
                let phase = crate::timings::phase("projectiles");
                if game_tick {
                    let (broadcasts, releases) = ominous_item_spawners.tick();
                    for (dimension, packets) in broadcasts {
                        send_to_dimension(&mut connections, &mut raknet, dimension, &packets);
                    }
                    for r in releases {
                        use crate::ominous_item_spawner::Released;
                        match crate::ominous_item_spawner::release(r, &mut rand::thread_rng()) {
                            Released::Projectile(p) => projectiles.summon(*p),
                            Released::Item(spawn, sound) => {
                                let dimension = spawn.dimension;
                                spawn_and_broadcast_item_entity(
                                    "ominous_item_spawner",
                                    &mut connections,
                                    &mut raknet,
                                    &mut item_entities,
                                    spawn,
                                );
                                send_to_dimension(&mut connections, &mut raknet, dimension, &[sound]);
                            }
                        }
                    }
                }
                let mut world = crate::player::world::World {
                    connections: &mut connections,
                    raknet: &mut raknet,
                    item_entities: &mut item_entities,
                    passive_entities: &mut passive_entities,
                    mob_entities: &mut mob_entities,
                };
                projectiles.tick(&worlds, &mut world, &world_state, &mut lightning);
                world.flush();
                for (dimension, explosion, owner) in projectiles.take_charge_explosions() {
                    apply_explosion(
                        &mut connections,
                        &mut raknet,
                        &mut item_entities,
                        &mut passive_entities,
                        &mut mob_entities,
                        &worlds.arc(dimension),
                        explosion,
                        owner.unwrap_or(u64::MAX),
                    );
                }
                let mut world = crate::player::world::World {
                    connections: &mut connections,
                    raknet: &mut raknet,
                    item_entities: &mut item_entities,
                    passive_entities: &mut passive_entities,
                    mob_entities: &mut mob_entities,
                };
                if game_tick {
                    crate::effect_reactions::apply_pending(&mut world, &worlds);
                }
                // Entités non vivantes : demandes des commandes, puis la liste que leurs sélecteurs liront
                // (`object_entities.rs`).
                let mut objects = crate::object_entities::Stores {
                    block_entities: &mut block_entities,
                    dragon_fight: &mut dragon_fight,
                    passive_entities: &mut passive_entities,
                    projectiles: &mut projectiles,
                    lightning: &mut lightning,
                    ominous_item_spawners: &mut ominous_item_spawners,
                };
                objects.apply(
                    std::mem::take(&mut server_state.command_state.object_actions),
                    &mut connections,
                    &mut raknet,
                    &mut tnt_minecarts,
                );
                server_state.command_state.objects =
                    objects.snapshot(&server_state.command_state.summons);
                drop(phase);
                crate::timings::get().on_server_tick(
                    std::time::Instant::now(),
                    tick_start.elapsed(),
                    game_tick,
                );
            }

            console_line = console_rx.recv(), if console_input_open => {
                match console_line {
                    Some(line) => {
                        dispatch_command_line(
                            CommandSource::Console,
                            &line,
                            None,
                            false,
                            &command_system,
                            &mut connections,
                            &mut peers,
                            &mut raknet,
                            &mut registry,
                            &mut item_entities,
                            &mut mob_entities,
                            &mut world_state,
                            &mut server_state,
                            &plugin_manager,
                            &chunk_cache,
                            &mut should_stop,
                        );
                    }
                    None => {
                        console_input_open = false;
                    }
                }
            }

            // NetherNet : connexion WebRTC établie, acceptée en haut du tour suivant.
            Some(peer) = crate::nethernet::accept(&mut nethernet) => {
                crate::nethernet::attach(&mut raknet, peer);
            }

            rcon_cmd = async {
                match rcon_rx.as_mut() {
                    Some(rx) => rx.recv().await,
                    None => std::future::pending().await,
                }
            }, if rcon_rx.is_some() => {
                if let Some(cmd) = rcon_cmd {
                    info!("[rcon] {} -> {}", cmd.addr, cmd.command);
                    let output = dispatch_command_line(
                        CommandSource::Rcon,
                        &cmd.command,
                        None,
                        false,
                        &command_system,
                        &mut connections,
                        &mut peers,
                        &mut raknet,
                        &mut registry,
                        &mut item_entities,
                        &mut mob_entities,
                        &mut world_state,
                        &mut server_state,
                        &plugin_manager,
                        &chunk_cache,
                        &mut should_stop,
                    );
                    let response = output.join("\n");
                    let _ = cmd.response_tx.send(response);
                }
            }
        }
    }
    // Tout est sauvegardé : console rendue au terminal, journal vidé, puis sortie du processus, sans attendre
    // les threads encore bloqués sur une lecture (entrée de la console, tâches bloquantes).
    console.shutdown();
    drop(_log_guard);
    std::process::exit(0);
}

/// Fait apparaître une orbe d'XP et diffuse son `AddActor` aux joueurs à portée
/// de vue. Utilisé quand un mob est tué par un joueur.
fn spawn_and_broadcast_xp_orb(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    passive_entities: &mut crate::passive_entities::PassiveEntityManager,
    dimension: i32,
    position: [f32; 3],
    xp: u32,
) {
    let uid = crate::player_registry::next_entity_id();
    let mut orb = crate::passive_entities::ExperienceOrbEntity::new(uid, uid as u64, position, xp);
    orb.dimension = dimension;
    broadcast_xp_orb(connections, raknet, passive_entities, orb);
}

/// Orbe de `/summon xp_orb`, sous un identifiant déjà réservé, avec l'élan de départ que lui donne BDS.
fn summon_xp_orb(
    uid: i64,
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    passive_entities: &mut crate::passive_entities::PassiveEntityManager,
    dimension: i32,
    position: [f32; 3],
    xp: u32,
) {
    let mut orb = crate::passive_entities::ExperienceOrbEntity::new(uid, uid as u64, position, xp);
    orb.dimension = dimension;
    orb.motion =
        crate::passive_entities::ExperienceOrbEntity::summon_motion(&mut rand::thread_rng());
    broadcast_xp_orb(connections, raknet, passive_entities, orb);
}

/// Ajoute une orbe d'XP et diffuse son `AddActor` aux joueurs de sa dimension à portée de vue.
fn broadcast_xp_orb(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    passive_entities: &mut crate::passive_entities::PassiveEntityManager,
    orb: crate::passive_entities::ExperienceOrbEntity,
) {
    let (uid, dimension, position) = (orb.entity_unique_id, orb.dimension, orb.position);
    let add_bytes = orb.add_actor_packet();
    passive_entities.spawn_xp_orb(orb);
    for (addr, conn) in connections.iter_mut() {
        if !conn.is_in_game()
            || conn.current_dimension != dimension
            || !entity_culling::is_within_view_for(conn, position)
        {
            continue;
        }
        conn.visible_entities.insert(uid);
        let pkt = conn.encode_compressed_packet(packet_id::ADD_ACTOR, &add_bytes);
        let prepared = conn.prepare_for_send(pkt);
        raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
    }
}

/// Ce que `send_block_effects` laisse à la boucle : explosions des entités de blocs (dimension, centre, rayon),
/// blocs musicaux joués (dimension, position), que les allays entendent, et orbes d'XP des blocs cassés
/// (dimension, position, valeur).
struct BlockEffects {
    explosions: Vec<(i32, [f32; 3], f32)>,
    notes: Vec<(i32, [i32; 3])>,
    /// Poissons d'argent sortis des blocs infestés cassés (dimension, bloc).
    silverfish: Vec<(i32, [i32; 3])>,
    /// Mobs des générateurs d'épreuve.
    trial_mobs: Vec<crate::block::trial_spawner::mobs::TrialMob>,
    /// Mobs removed without dying (trial spawner turning ominous).
    discarded_mobs: Vec<i64>,
    /// Ominous item spawners of trial spawners.
    item_spawners: Vec<crate::ominous_item_spawner::Release>,
    orbs: Vec<(i32, [f32; 3], u32)>,
}

/// Envoie aux joueurs de chaque dimension ce que les blocs ont produit (blocs changés, sons, particules) et
/// fait apparaître les drops.
fn send_block_effects(
    worlds: &crate::world::worlds::Worlds,
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut ItemEntityManager,
    projectiles: &mut crate::projectile::ProjectileManager,
    block_entities: &mut crate::block::entities::BlockEntities,
    game_tick: bool,
) -> BlockEffects {
    let mut explosions = Vec::new();
    let mut notes = Vec::new();
    let mut silverfish = Vec::new();
    let mut trial_mobs = Vec::new();
    let mut discarded_mobs = Vec::new();
    let mut item_spawners = Vec::new();
    let mut orbs = Vec::new();
    // Entités de blocs (TNT amorcée, bloc qui tombe) : un pas par tick de jeu, avant l'envoi des effets que leur
    // explosion ou leur arrivée a produits.
    if game_tick {
        let out = block_entities.tick(worlds);
        for b in &out.broadcasts {
            send_to_dimension(connections, raknet, b.dimension, &b.packets);
        }
        // Dégâts aux joueurs : `Connection::take_block_entity_hit` (`connection/health.rs`).
        for hit in &out.hits {
            for conn in connections.values_mut() {
                conn.take_block_entity_hit(hit);
            }
            if let crate::block::entities::Damage::Explosion { center, size, .. } = hit.damage {
                explosions.push((hit.dimension, center, size / 2.0));
            }
        }
    }
    for out in crate::block::server::drain(worlds, game_tick) {
        send_to_dimension_except(connections, raknet, out.dimension, &out.packets, &out.skip);
        for request in out.entities {
            use crate::block::world::EntityRequest;
            // Vitesses des blocs en blocs par tick de jeu, comme celles des objets au sol et des projectiles.
            match request {
                EntityRequest::TakeItem { entity, count } => {
                    if let Some((removed, rest)) = item_entities.take(entity, count) {
                        let remove = removed.remove_packet();
                        broadcast_entity_remove_culled(
                            connections,
                            raknet,
                            removed.entity_unique_id,
                            &remove,
                        );
                        if let Some(rest) = rest {
                            spawn_and_broadcast_item_entity(
                                "hopper",
                                connections,
                                raknet,
                                item_entities,
                                rest,
                            );
                        }
                    }
                }
                EntityRequest::ThrowItem {
                    position,
                    item,
                    motion,
                } => {
                    let spawn = PendingItemEntitySpawn {
                        item,
                        position,
                        velocity: motion,
                        dimension: out.dimension,
                        pickup_delay: crate::item_entities::DEFAULT_PICKUP_DELAY,
                        owner: crate::item_entities::NO_OWNER,
                    };
                    spawn_and_broadcast_item_entity(
                        "dispenser",
                        connections,
                        raknet,
                        item_entities,
                        spawn,
                    );
                }
                EntityRequest::Projectile {
                    kind,
                    position,
                    motion,
                } => {
                    projectiles.launch(crate::projectile::Projectile::from_dispenser(
                        kind,
                        position,
                        motion,
                        out.dimension,
                    ));
                }
                EntityRequest::NoteHeard { position } => notes.push((out.dimension, position)),
                EntityRequest::Silverfish { position } => {
                    silverfish.push((out.dimension, position))
                }
                EntityRequest::TrialMob {
                    spawner,
                    entity,
                    position,
                    baby,
                } => trial_mobs.push(crate::block::trial_spawner::mobs::TrialMob {
                    dimension: out.dimension,
                    spawner,
                    entity,
                    position,
                    baby,
                }),
                EntityRequest::TrialOmen { player, duration } => {
                    if let Some(conn) = connections
                        .values_mut()
                        .find(|c| c.entity_unique_id == player)
                    {
                        conn.receive_trial_omen(duration);
                    }
                }
                EntityRequest::DiscardMob { unique_id } => discarded_mobs.push(unique_id),
                EntityRequest::OminousItemSpawner { position, item } => {
                    item_spawners.push(crate::ominous_item_spawner::Release {
                        unique_id: 0,
                        dimension: out.dimension,
                        position,
                        item,
                    })
                }
                EntityRequest::BeaconEffects {
                    position,
                    radius,
                    effects,
                } => {
                    for conn in connections.values_mut() {
                        conn.receive_beacon_effects(out.dimension, position, radius, &effects);
                    }
                }
                EntityRequest::Explosion(hit) => {
                    for conn in connections.values_mut() {
                        conn.take_block_entity_hit(&hit);
                    }
                    if let crate::block::entities::Damage::Explosion { center, size, .. } =
                        hit.damage
                    {
                        explosions.push((hit.dimension, center, size / 2.0));
                    }
                }
                request => {
                    let spawned = block_entities.spawn(out.dimension, request);
                    send_to_dimension(connections, raknet, spawned.dimension, &spawned.packets);
                }
            }
        }
        for (center, drop) in out.drops {
            spawn_and_broadcast_item_entity(
                "blocks",
                connections,
                raknet,
                item_entities,
                PendingItemEntitySpawn::with_scatter(drop, center).with_dimension(out.dimension),
            );
        }
        for (pos, drop) in out.block_drops {
            spawn_and_broadcast_item_entity(
                "blocks",
                connections,
                raknet,
                item_entities,
                PendingItemEntitySpawn::from_block(drop, pos).with_dimension(out.dimension),
            );
        }
        // XP d'un bloc cassé par un joueur : PMMP `World::dropExperience`, une orbe par part de
        // `ExperienceOrb::splitIntoOrbSizes`, en (x − 0,125 ; y ; z) du bloc chez BDS 1.26.70.3 (`blocs-masse`).
        for (pos, xp) in out.block_xp {
            let position = [pos[0] as f32 - 0.125, pos[1] as f32, pos[2] as f32];
            for size in crate::passive_entities::split_into_orb_sizes(xp) {
                orbs.push((out.dimension, position, size));
            }
        }
    }
    BlockEffects {
        explosions,
        notes,
        silverfish,
        trial_mobs,
        discarded_mobs,
        item_spawners,
        orbs,
    }
}

/// Envoie des paquets à tous les joueurs en jeu d'une dimension.
fn send_to_dimension(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    dimension: i32,
    packets: &[(u32, Vec<u8>)],
) {
    for (id, payload) in packets {
        for (addr, conn) in connections.iter_mut() {
            if conn.is_in_game() && conn.current_dimension == dimension {
                let pkt = conn.encode_compressed_packet(*id, payload);
                let prepared = conn.prepare_for_send(pkt);
                raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
            }
        }
    }
}

/// `send_to_dimension`, sauf les paquets (par indice) qu'un joueur a prédits (`block::server::Outgoing::skip`).
fn send_to_dimension_except(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    dimension: i32,
    packets: &[(u32, Vec<u8>)],
    skip: &[(usize, SocketAddr)],
) {
    for (index, (id, payload)) in packets.iter().enumerate() {
        for (addr, conn) in connections.iter_mut() {
            if conn.is_in_game()
                && conn.current_dimension == dimension
                && !skip.contains(&(index, *addr))
            {
                let pkt = conn.encode_compressed_packet(*id, payload);
                let prepared = conn.prepare_for_send(pkt);
                raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
            }
        }
    }
}

fn spawn_and_broadcast_item_entity(
    log_context: &str,
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut ItemEntityManager,
    spawn: PendingItemEntitySpawn,
) {
    let entity = item_entities.spawn(spawn);
    let add_item_bytes = entity.add_actor_packet();
    info!(
        "[{}] AddItemActor entity prepared: {}",
        log_context,
        entity.debug_summary()
    );
    info!(
        "[{}] AddItemActor body: len={} hex={}",
        log_context,
        add_item_bytes.len(),
        hex_preview(&add_item_bytes, 96)
    );

    let entity_unique_id = entity.entity_unique_id;
    let entity_position = entity.position;
    let entity_dimension = entity.dimension;
    for (other_addr, other_conn) in connections.iter_mut() {
        if !other_conn.is_in_game() || other_conn.current_dimension != entity_dimension {
            continue;
        }
        // Culling : on n'envoie l'AddItemActor qu'aux joueurs qui ont l'entité
        // dans leur rayon de vue. Si hors vue, on ne marque rien — un scan
        // périodique fera entrer l'entité dans la vue plus tard si le joueur
        // s'en approche.
        if !entity_culling::is_within_view_for(other_conn, entity_position) {
            continue;
        }
        other_conn.visible_entities.insert(entity_unique_id);
        let pkt = other_conn.encode_compressed_packet(packet_id::ADD_ITEM_ACTOR, &add_item_bytes);
        info!(
            "[{}] Sending ADD_ITEM_ACTOR to {}: compressed_len={} body_len={}",
            log_context,
            other_addr,
            pkt.len(),
            add_item_bytes.len()
        );
        let prepared = other_conn.prepare_for_send(pkt);
        raknet.send_to_session(other_addr, prepared, Reliability::ReliableOrdered, true);
    }
}

/// Broadcast Move+Motion d'une entité aux joueurs in_game, avec culling :
///
/// - StillHidden : skip
/// - JustEntered : envoie Add (avec `add_packet_id`) puis Move+Motion
/// - StillVisible : envoie Move+Motion
/// - JustLeft : envoie RemoveActor (entity sortie du rayon de vue)
///
/// Diffuse un paquet (déjà encodé en payload) à tous les joueurs en jeu.
/// Utilisé pour les événements globaux (sons, particules d'explosion).
fn broadcast_packet_all(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    packet_id: u32,
    payload: &[u8],
) {
    for (addr, conn) in connections.iter_mut() {
        if conn.is_in_game() {
            let pkt = conn.encode_compressed_packet(packet_id, payload);
            let prep = conn.prepare_for_send(pkt);
            raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, false);
        }
    }
}

/// Diffuse un paquet aux joueurs en jeu d'une dimension (sons, particules, gestes des entités qui y vivent).
fn broadcast_packet_dim(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    dimension: i32,
    packet_id: u32,
    payload: &[u8],
) {
    for (addr, conn) in connections.iter_mut() {
        if conn.is_in_game() && conn.current_dimension == dimension {
            let pkt = conn.encode_compressed_packet(packet_id, payload);
            let prep = conn.prepare_for_send(pkt);
            raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, false);
        }
    }
}

/// Multiplicateur de dégâts des mobs selon la difficulté (approximation fidèle
/// Bedrock : zombie ~2/3/4). peaceful=0, easy≈0.67, normal=1, hard=1.5.
fn difficulty_damage_multiplier(difficulty_id: i32) -> f32 {
    match difficulty_id {
        0 => 0.0,  // peaceful
        1 => 0.67, // easy
        3 => 1.5,  // hard
        _ => 1.0,  // normal
    }
}

/// Envoie un paquet aux seuls joueurs qui voient l'entité `unique`.
fn broadcast_entity_packet_culled(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    unique: i64,
    id: u32,
    bytes: &[u8],
) {
    for (addr, conn) in connections.iter_mut() {
        if conn.is_in_game() && conn.visible_entities.contains(&unique) {
            let pkt = conn.encode_compressed_packet(id, bytes);
            let prep = conn.prepare_for_send(pkt);
            raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, true);
        }
    }
}

/// Niveau de Butin de l'objet tenu au moment de la mort. `None` sans tueur joueur.
fn player_looting_level(
    connections: &HashMap<SocketAddr, Connection>,
    attacker: Option<u64>,
) -> Option<u32> {
    let attacker = attacker?;
    let player = connections
        .values()
        .find(|conn| conn.entity_runtime_id == attacker && conn.is_in_game())?;
    let held = &player.inventory.held_item().item;
    Some(u32::from(crate::item_extra_data::enchantment_level(
        held,
        crate::enchantments::EnchantmentKind::Looting,
    )))
}

/// Applique des dégâts à un mob (joueur, feu, …) et diffuse les conséquences :
/// son hurt/death, UpdateAttributes (cullé), RemoveEntity + drops à la mort.
/// Factorise le chemin PvE et le sun-burning.
#[allow(clippy::too_many_arguments)]
fn apply_mob_damage_broadcast(
    mob_entities: &mut crate::mob_entities::MobEntityManager,
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut crate::item_entities::ItemEntityManager,
    runtime_id: u64,
    damage: f32,
    attacker_runtime_id: Option<u64>,
    cause: crate::event::entity::DamageCause,
) -> bool {
    apply_mob_hit_broadcast(
        mob_entities,
        connections,
        raknet,
        item_entities,
        MobHit {
            runtime_id,
            damage,
            attacker_runtime_id,
            cause,
            armor_breach: 0.0,
        },
    )
}

/// Coup porté à un mob, avec la part d'armure que Brèche retire.
struct MobHit {
    runtime_id: u64,
    damage: f32,
    attacker_runtime_id: Option<u64>,
    cause: crate::event::entity::DamageCause,
    armor_breach: f32,
}

fn apply_mob_hit_broadcast(
    mob_entities: &mut crate::mob_entities::MobEntityManager,
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut crate::item_entities::ItemEntityManager,
    hit: MobHit,
) -> bool {
    let MobHit {
        runtime_id,
        damage,
        attacker_runtime_id,
        cause,
        armor_breach,
    } = hit;
    // Type et dimension AVANT (le mob peut être retiré s'il meurt). Aucun son de coup ni de mort : sur
    // toutes les captures de BDS 1.26.66.1 (des milliers de coups), le client les joue d'après l'ActorEvent.
    let info = mob_entities
        .all()
        .find(|e| e.base.entity_runtime_id == runtime_id)
        .map(|e| (e.kind.actor_type(), e.base.dimension));
    let looting = player_looting_level(connections, attacker_runtime_id);
    let Some(result) = mob_entities.apply_attack_with_breach(
        runtime_id,
        damage,
        attacker_runtime_id,
        cause,
        looting,
        armor_breach,
    ) else {
        return false;
    };
    let unique = runtime_id as i64;
    let dimension = info.map_or(0, |i| i.1);

    if let Some(hurt) = &result.hurt_packet {
        broadcast_entity_packet_culled(connections, raknet, unique, packet_id::ACTOR_EVENT, hurt);
    }
    if let Some(update_bytes) = result.update_attributes_packet {
        // Culling : seuls les joueurs qui voient le mob reçoivent ses attributs.
        for (addr, conn) in connections.iter_mut() {
            if conn.is_in_game() && conn.visible_entities.contains(&unique) {
                let pkt =
                    conn.encode_compressed_packet(packet_id::UPDATE_ATTRIBUTES, &update_bytes);
                let prep = conn.prepare_for_send(pkt);
                raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, true);
            }
        }
    }

    for (id, bytes) in &result.death_packets {
        broadcast_entity_packet_culled(connections, raknet, unique, *id, bytes);
    }
    if result.died {
        send_mob_killed_event(connections, raknet, attacker_runtime_id, unique, cause);
    }

    if let Some(death_position) = result.death_position {
        for drop in result.drops {
            spawn_and_broadcast_item_entity(
                "mob-death",
                connections,
                raknet,
                item_entities,
                PendingItemEntitySpawn::with_scatter(drop, death_position)
                    .with_dimension(dimension),
            );
        }
        // XP : uniquement si tué par un joueur (pas feu/chute), comme vanilla, et pas avec doMobLoot à faux (BDS
        // 1.26.66.1 ne lâche alors aucun orbe : harnais `survie-combat/squelette`).
        let by_player = attacker_runtime_id
            .is_some_and(|id| connections.values().any(|c| c.entity_runtime_id == id));
        if by_player && mob_entities.mob_loot {
            if let Some((stype, _)) = info {
                use rand::Rng as _;
                let (min, max) = crate::mob_xp::mob_xp_drop(stype);
                let xp = if max > min {
                    rand::thread_rng().gen_range(min..=max)
                } else {
                    min
                };
                // L'orbe apparaît au retrait du corps, comme chez BDS.
                if xp > 0 {
                    mob_entities.set_corpse_xp(unique, death_position, xp);
                }
            }
        }
    }
    true
}

/// Statistique `MobKilled` au joueur qui a tué le mob, juste après l'ActorEvent de mort, comme BDS 1.26.70.3
/// (harnais `survie-combat/coups-sur-zombie` et `survie-combat/squelette`).
fn send_mob_killed_event(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    attacker_runtime_id: Option<u64>,
    victim_unique: i64,
    cause: crate::event::entity::DamageCause,
) {
    // shortcut: seul le coup direct est relevé sur BDS (enfant de l'instigateur 1) ; une mort par flèche,
    // trident ou explosion d'un joueur n'envoie rien tant que son type d'enfant n'est pas mesuré
    if cause != crate::event::entity::DamageCause::EntityAttack {
        return;
    }
    let Some(attacker) = attacker_runtime_id else {
        return;
    };
    let Some((addr, conn)) = connections
        .iter_mut()
        .find(|(_, c)| c.is_in_game() && c.entity_runtime_id == attacker)
    else {
        return;
    };
    let event = mc_rs_proto::packets::telemetry::MobKilledEvent {
        actor_unique_id: conn.entity_unique_id,
        instigator_unique_id: conn.entity_unique_id,
        target_unique_id: victim_unique,
        instigator_child_actor_type: 1,
        damage_cause: cause.actor_damage_cause(),
        trade_tier: -1,
        trader_name: String::new(),
    };
    let pkt = conn.encode_compressed_packet(packet_id::LEGACY_TELEMETRY_EVENT, &event.encode());
    let prep = conn.prepare_for_send(pkt);
    raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, true);
}

/// Coup d'un mob sur un joueur (mêlée, flèche ou explosion) : `crate::player::world`.
#[allow(clippy::too_many_arguments)]
fn apply_mob_attack_to_player(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut ItemEntityManager,
    passive_entities: &mut crate::passive_entities::PassiveEntityManager,
    mob_entities: &mut MobEntityManager,
    attacker_runtime_id: u64,
    attacker_position: [f32; 3],
    target_runtime_id: u64,
    cause: crate::event::entity::DamageCause,
    damage: f32,
    projectile_motion: Option<[f32; 3]>,
    kinetic: Option<crate::ai::kinetic::Hit>,
) -> bool {
    crate::player::world::World {
        connections,
        raknet,
        item_entities,
        passive_entities,
        mob_entities,
    }
    .mob_hits_player(
        attacker_runtime_id,
        attacker_position,
        target_runtime_id,
        cause,
        damage,
        projectile_motion,
        kinetic,
    )
}

/// Applique l'explosion d'un mob (creeper) ou d'un cristal de l'End : détruit les blocs cassables
/// (broadcast UpdateBlock), inflige les dégâts radiaux aux joueurs (réutilise le
/// chemin combat) et retire le mob. Réutilise `explosion::Explosion`.
#[allow(clippy::too_many_arguments)]
fn apply_mob_explosion(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut ItemEntityManager,
    passive_entities: &mut crate::passive_entities::PassiveEntityManager,
    mob_entities: &mut crate::mob_entities::MobEntityManager,
    chunk_cache: &std::sync::Arc<std::sync::Mutex<ChunkCache>>,
    source: crate::explosion::ExplosionSource,
    attacker_runtime_id: u64,
    center: [f32; 3],
) {
    apply_explosion(
        connections,
        raknet,
        item_entities,
        passive_entities,
        mob_entities,
        chunk_cache,
        crate::explosion::Explosion::new(source, center),
        attacker_runtime_id,
    );
}

/// Blocs mis à l'air (UpdateBlock à chaque joueur de la dimension), puis objets lâchés : fin d'une explosion ou des
/// blocs cassés par un wither.
fn broadcast_destroyed_blocks(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut ItemEntityManager,
    dimension: i32,
    destroyed: &[[i32; 3]],
    drops: Vec<([f32; 3], mc_rs_proto::packets::player::ItemStack)>,
) {
    let air = crate::world::block_registry::BLOCKS.air;
    for b in destroyed {
        let payload = mc_rs_proto::packets::world::UpdateBlock {
            position: *b,
            runtime_id: air,
            flags: 3, // FLAG_NEIGHBORS | FLAG_NETWORK
            layer: 0,
        }
        .encode();
        for (addr, conn) in connections.iter_mut() {
            if conn.is_in_game() && conn.current_dimension == dimension {
                let pkt = conn.encode_compressed_packet(packet_id::UPDATE_BLOCK, &payload);
                let prep = conn.prepare_for_send(pkt);
                raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, true);
            }
        }
    }
    for (position, item) in drops {
        spawn_and_broadcast_item_entity(
            "explosion",
            connections,
            raknet,
            item_entities,
            PendingItemEntitySpawn::with_scatter(item, position).with_dimension(dimension),
        );
    }
}

/// Blocs cassés par un wither 20 ticks après un coup (`mob_wither::BlockBreak`) : tout bloc cassable de la zone,
/// chacun lâchant ses objets comme sous une explosion, sans regroupement (BDS 1.26.70.3 : 93 pierres cassées,
/// 93 objets). Rien si `mobGriefing` est faux.
fn apply_wither_block_breaks(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut ItemEntityManager,
    chunk_cache: &std::sync::Arc<std::sync::Mutex<ChunkCache>>,
    mob_griefing: bool,
    breaks: Vec<crate::mob_wither::BlockBreak>,
) {
    if !mob_griefing {
        return;
    }
    for area in breaks {
        let mut drops = Vec::new();
        let destroyed = {
            let Ok(mut cache) = chunk_cache.lock() else {
                return;
            };
            let mut blocks = Vec::new();
            for x in area.min[0]..=area.max[0] {
                for y in area.min[1]..=area.max[1] {
                    for z in area.min[2]..=area.max[2] {
                        if crate::explosion::breaks(cache.get_block(x, y, z)) {
                            blocks.push([x, y, z]);
                        }
                    }
                }
            }
            crate::explosion::destroy_blocks(&mut cache, &blocks, 1.0, false, &mut drops);
            blocks
        };
        broadcast_destroyed_blocks(
            connections,
            raknet,
            item_entities,
            area.dimension,
            &destroyed,
            drops,
        );
    }
}

/// Explosion `explosion` from the entity `attacker_runtime_id` (removed from the world if it is a mob): particle,
/// sound, blocks broken if `break_blocks`, damage to players.
#[allow(clippy::too_many_arguments)]
fn apply_explosion(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut ItemEntityManager,
    passive_entities: &mut crate::passive_entities::PassiveEntityManager,
    mob_entities: &mut crate::mob_entities::MobEntityManager,
    chunk_cache: &std::sync::Arc<std::sync::Mutex<ChunkCache>>,
    explosion: crate::explosion::Explosion,
    attacker_runtime_id: u64,
) {
    use mc_rs_proto::packets::world::{LevelEvent, LevelSoundEvent};
    let source = explosion.source;
    let center = explosion.center;

    let dimension = chunk_cache.lock().map_or(0, |c| c.dimension());

    // 1) Compute the destroyed blocks and set them to air (under the lock, no network I/O).
    // mobGriefing rule: a creeper or wither explosion breaks no block.
    let griefing = explosion.break_blocks
        && (mob_entities.mob_griefing
            || !matches!(
                source,
                crate::explosion::ExplosionSource::Creeper
                    | crate::explosion::ExplosionSource::Wither
                    | crate::explosion::ExplosionSource::Ghast
            ));
    // Dropped items: one in `radius` per broken block (BDS 1.26.70.3, creeper: 9 items for 24 blocks;
    // harness `survie-regles/creeper-decroissance`).
    let mut drops = Vec::new();
    let destroyed: Vec<[i32; 3]> = if let (true, Ok(mut cache)) = (griefing, chunk_cache.lock()) {
        let mut result = explosion.compute_result(|x, y, z| {
            Some(crate::explosion::blast_resistance(cache.get_block(x, y, z)))
        });
        result
            .blocks_destroyed
            .retain(|b| crate::explosion::breaks(cache.get_block(b[0], b[1], b[2])));
        crate::explosion::destroy_blocks(
            &mut cache,
            &result.blocks_destroyed,
            1.0 / explosion.radius,
            true,
            &mut drops,
        );
        // Ghast fireball (`causes_fire`): fire on a third of the cells hit, where air rests on a
        // block (BDS 1.26.70.3, `volants-restes/ghast-tirs`: fire at ground level around the explosion).
        let mut w = crate::block::world::BlockWorld::new(&mut cache);
        for &pos in &result.fire_positions {
            crate::block::families::fire::set_fire(&mut w, pos);
        }
        result.blocks_destroyed
    } else {
        Vec::new()
    };

    // Audiovisual effects: particle and explosion sound (BedrockProtocol IDs). Particle data: the
    // power, measured on BDS 1.26.66.1 for the creeper (3, mobs_movement.json), the end crystal (6) and the
    // top of a spike rebuilt by the dragon respawn (5).
    let particle_data = explosion.radius as i32;
    let particle = LevelEvent {
        event_id: LevelEvent::PARTICLE_EXPLODE,
        position: center,
        event_data: particle_data,
    }
    .encode();
    broadcast_packet_dim(
        connections,
        raknet,
        dimension,
        packet_id::LEVEL_EVENT,
        &particle,
    );
    // Particles of the destroyed blocks (`LevelEventGeneric` 2026), which BDS 1.26.66.1 adds to every explosion
    // after the particle: centre, radius, then each destroyed block.
    // shortcut: blocks in mc-rs's computation order, not BDS's (different rolls), revisit with the exact port of
    // the explosion rays
    let blocks = mc_rs_proto::packets::world::LevelEventGeneric::block_explosion(
        center,
        explosion.radius,
        &destroyed,
    )
    .encode();
    broadcast_packet_dim(
        connections,
        raknet,
        dimension,
        packet_id::LEVEL_EVENT_GENERIC,
        &blocks,
    );
    let boom = LevelSoundEvent::world_sound(LevelSoundEvent::EXPLODE, center).encode();
    broadcast_packet_dim(
        connections,
        raknet,
        dimension,
        packet_id::LEVEL_SOUND_EVENT,
        &boom,
    );

    // 2) Broadcast UpdateBlock for each destroyed block, then the dropped items.
    broadcast_destroyed_blocks(
        connections,
        raknet,
        item_entities,
        dimension,
        &destroyed,
        drops,
    );

    // 3) Radial damage to the players of the dimension (knockback from the explosion centre). The end crystal hurts
    // like an exploding block: cause 10 without attacker, `death.attack.explosion.by.bed` (`dragon/cristal-frappe` on
    // BDS 1.26.70.3).
    if source == crate::explosion::ExplosionSource::EndCrystal {
        let hit = crate::block::entities::Hit {
            dimension,
            source_id: attacker_runtime_id,
            source_position: center,
            damage: crate::block::entities::Damage::Explosion {
                center,
                size: explosion.radius * 2.0,
                by_block: true,
            },
        };
        for conn in connections.values_mut() {
            if !conn.is_in_game() || conn.current_dimension != dimension {
                continue;
            }
            if let Some(damage) = explosion.bds_entity_damage(conn.feet_position()) {
                conn.apply_block_entity_hit(&hit, damage);
            }
        }
        return;
    }
    let targets: Vec<(u64, f32)> = connections
        .values()
        .filter(|c| c.is_in_game() && c.current_dimension == dimension)
        .filter_map(|c| {
            explosion
                .entity_damage(c.position)
                .map(|d| (c.entity_runtime_id, d))
        })
        .collect();
    for (rid, dmg) in targets {
        apply_mob_attack_to_player(
            connections,
            raknet,
            item_entities,
            passive_entities,
            mob_entities,
            attacker_runtime_id,
            center,
            rid,
            crate::event::entity::DamageCause::EntityExplosion,
            dmg,
            None,
            None,
        );
    }

    // 4) The creeper dies in its explosion: removal and RemoveEntity broadcast. An exploding wither stays, like the
    // ghast whose fireball explodes far from it.
    let stays = source == crate::explosion::ExplosionSource::Ghast
        || mob_entities
            .get(attacker_runtime_id)
            .is_some_and(|m| m.kind == crate::mob_entities::MobKind::Wither);
    let removed = if stays {
        None
    } else {
        mob_entities.remove(attacker_runtime_id)
    };
    if let Some(removed) = removed {
        let remove_bytes = removed.remove_packet();
        broadcast_entity_remove_culled(
            connections,
            raknet,
            removed.base.entity_unique_id,
            &remove_bytes,
        );
    }
}

/// Shared batch encoding : les 3 paquets potentiels (Add/Move/Motion) sont
/// encodés UNE SEULE FOIS via `encode_shared_batch` avec Zlib, puis clonés
/// par recipient avant `prepare_for_send` (qui applique l'encryption par-conn).
/// Économise N appels à zlib pour un broadcast à N joueurs.
/// Montre les cristaux de l'End aux joueurs de l'End qui ne les voient pas encore (arrivée, connexion).
fn show_end_crystals(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    crystals: &[crate::dragon_fight_manager::Crystal],
) {
    for crystal in crystals {
        let uid = crystal.runtime_id as i64;
        let mut add = None;
        for (addr, conn) in connections.iter_mut() {
            if !conn.is_in_game()
                || conn.current_dimension != crystal.dimension
                || conn.visible_entities.contains(&uid)
            {
                continue;
            }
            let payload = add.get_or_insert_with(|| {
                mc_rs_proto::packets::player::AddActor {
                    entity_unique_id: uid,
                    entity_runtime_id: crystal.runtime_id,
                    actor_type: "minecraft:ender_crystal".to_string(),
                    position: crystal.position,
                    velocity: [0.0, 0.0, 0.0],
                    pitch: 0.0,
                    yaw: 0.0,
                    head_yaw: 0.0,
                    body_yaw: 0.0,
                    attributes: Vec::new(),
                    metadata: crystal.metadata(),
                    properties: Default::default(),
                    links: Vec::new(),
                }
                .encode()
            });
            conn.visible_entities.insert(uid);
            let pkt = conn.encode_compressed_packet(packet_id::ADD_ACTOR, payload);
            let prep = conn.prepare_for_send(pkt);
            raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, true);
        }
    }
}

/// Dimensions à ticker ce tick : l'overworld (toujours, pour la persistance et le
/// comportement existant) + toute dimension où se trouve au moins un joueur en jeu.
fn active_dimensions(connections: &HashMap<SocketAddr, Connection>) -> Vec<i32> {
    let mut dims = vec![0];
    for c in connections.values() {
        if c.is_in_game() && !dims.contains(&c.current_dimension) {
            dims.push(c.current_dimension);
        }
    }
    dims
}

/// Mouvement d'une entité (MoveActorAbsolute ou MoveActorDelta, identifiant et charge), suivi ou non d'un
/// SetActorMotion.
struct EntityMovementPackets<'a> {
    movement: (u32, &'a [u8]),
    motion: Option<&'a [u8]>,
}

#[allow(clippy::too_many_arguments)]
fn broadcast_entity_movement_culled(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    add_packet: &[u8],
    add_packet_id: u32,
    packets: EntityMovementPackets,
    entity_unique_id: i64,
    entity_position: [f32; 3],
    entity_dimension: i32,
) {
    // Lots compressés à la demande : la plupart des entités ne sont vues par personne, et l'AddActor ne sert
    // qu'à l'entrée dans la vue.
    let zlib = mc_rs_proto::batch::CompressionAlgorithm::Zlib;
    let mut shared_add: Option<Vec<u8>> = None;
    let mut shared_move: Option<Vec<u8>> = None;
    let mut shared_motion: Option<Vec<u8>> = None;
    // Remove batch encodé en lazy : cas JustLeft est rare.
    let mut shared_remove: Option<Vec<u8>> = None;

    for (addr, conn) in connections.iter_mut() {
        if !conn.is_in_game() {
            continue;
        }
        // Pas de fuite inter-dimension : un joueur ne voit que les entités de SA
        // dimension. Si l'entité est ailleurs, on la retire de sa vue le cas échéant.
        if conn.current_dimension != entity_dimension {
            if conn.visible_entities.remove(&entity_unique_id) {
                let remove_batch = shared_remove.get_or_insert_with(|| {
                    let remove_bytes =
                        mc_rs_proto::packets::player::RemoveEntity { entity_unique_id }.encode();
                    crate::connection::encode_shared_batch(
                        packet_id::REMOVE_ACTOR,
                        &remove_bytes,
                        mc_rs_proto::batch::CompressionAlgorithm::Zlib,
                    )
                });
                let prepared = conn.prepare_for_send(remove_batch.clone());
                raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
            }
            continue;
        }
        let trans = entity_culling::classify_transition(
            &mut conn.visible_entities,
            entity_unique_id,
            entity_position,
            conn.position,
            conn.view_distance,
        );
        match trans {
            entity_culling::VisibilityTransition::StillHidden => continue,
            entity_culling::VisibilityTransition::JustLeft => {
                let remove_batch = shared_remove.get_or_insert_with(|| {
                    let remove_bytes =
                        mc_rs_proto::packets::player::RemoveEntity { entity_unique_id }.encode();
                    crate::connection::encode_shared_batch(
                        packet_id::REMOVE_ACTOR,
                        &remove_bytes,
                        mc_rs_proto::batch::CompressionAlgorithm::Zlib,
                    )
                });
                let prepared = conn.prepare_for_send(remove_batch.clone());
                raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
                continue;
            }
            entity_culling::VisibilityTransition::JustEntered => {
                let add = shared_add
                    .get_or_insert_with(|| {
                        crate::connection::encode_shared_batch(add_packet_id, add_packet, zlib)
                    })
                    .clone();
                let prepared = conn.prepare_for_send(add);
                raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
            }
            entity_culling::VisibilityTransition::StillVisible => {}
        }
        let mv = shared_move
            .get_or_insert_with(|| {
                crate::connection::encode_shared_batch(packets.movement.0, packets.movement.1, zlib)
            })
            .clone();
        let move_prepared = conn.prepare_for_send(mv);
        raknet.send_to_session(addr, move_prepared, Reliability::ReliableOrdered, false);
        if let Some(motion_packet) = packets.motion {
            let motion = shared_motion
                .get_or_insert_with(|| {
                    crate::connection::encode_shared_batch(
                        packet_id::SET_ACTOR_MOTION,
                        motion_packet,
                        zlib,
                    )
                })
                .clone();
            let motion_prepared = conn.prepare_for_send(motion);
            raknet.send_to_session(addr, motion_prepared, Reliability::ReliableOrdered, false);
        }
    }
}

/// Broadcast RemoveActor à tous les joueurs qui voyaient l'entité. Les autres
/// n'ont jamais reçu d'Add, donc le Remove serait un no-op côté client.
///
/// Shared batch encoding : encode une seule fois avec Zlib, clone par recipient.
fn broadcast_entity_remove_culled(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    entity_unique_id: i64,
    remove_bytes: &[u8],
) {
    let shared = crate::connection::encode_shared_batch(
        packet_id::REMOVE_ACTOR,
        remove_bytes,
        mc_rs_proto::batch::CompressionAlgorithm::Zlib,
    );
    for (addr, conn) in connections.iter_mut() {
        if !conn.is_in_game() {
            continue;
        }
        if !conn.visible_entities.remove(&entity_unique_id) {
            continue;
        }
        let prepared = conn.prepare_for_send(shared.clone());
        raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
    }
}

/// Chunks to keep in memory, per dimension: those a player has around them (view distance + 2, the margin
/// beyond which `Connection::order_chunks` forgets them), the 3 × 3 chunks of the Overworld spawn point
/// (PMMP `World::isSpawnChunk`), those holding an entity that does not leave with its chunk (`others`:
/// projectiles other than arrows, primed TNT, falling blocks), and the neighbours of those as of each
/// mob left in the kept chunks (its physics and AI read the blocks around it). Other entities
/// leave with their chunk, written to disk as in BDS (`entity_storage::unload_chunks`).
// A mob whose 3 × 3 neighbouring chunks are not all in memory does nothing (`MobEntityManager::tick`): one
// on the last kept ring no longer loads a chunk on the loop.
fn chunks_in_use(
    connections: &HashMap<SocketAddr, Connection>,
    mobs: &MobEntityManager,
    items: &ItemEntityManager,
    passive: &crate::passive_entities::PassiveEntityManager,
    others: impl Iterator<Item = (i32, [f32; 3])>,
    world_spawn: Option<[f32; 3]>,
) -> [std::collections::HashSet<(i32, i32)>; 3] {
    type InUse = [std::collections::HashSet<(i32, i32)>; 3];
    fn keep(in_use: &mut InUse, dimension: i32, center: (i32, i32), radius: i32) {
        let Some(set) = usize::try_from(dimension)
            .ok()
            .and_then(|d| in_use.get_mut(d))
        else {
            return;
        };
        for cx in center.0 - radius..=center.0 + radius {
            for cz in center.1 - radius..=center.1 + radius {
                set.insert((cx, cz));
            }
        }
    }
    let mut in_use: InUse = Default::default();
    let chunk_of = |p: [f32; 3]| ((p[0].floor() as i32) >> 4, (p[2].floor() as i32) >> 4);
    for c in connections.values() {
        keep(
            &mut in_use,
            c.current_dimension,
            (c.last_chunk_x, c.last_chunk_z),
            c.view_distance + 2,
        );
    }
    let spawn = world_spawn.unwrap_or([0.0; 3]);
    keep(&mut in_use, 0, chunk_of(spawn), 1);
    // Dragon arena, kept while a player is in the End (`dragon_fight_manager::ARENA_RADIUS`).
    if connections.values().any(|c| c.current_dimension == 2) {
        keep(
            &mut in_use,
            2,
            (0, 0),
            crate::dragon_fight_manager::ARENA_RADIUS,
        );
    }
    for mob in mobs.all().filter(|m| !m.saved_with_world()) {
        keep(
            &mut in_use,
            mob.base.dimension,
            chunk_of(mob.base.position),
            1,
        );
    }
    for item in items
        .all()
        .filter(|i| !crate::entity_storage::item_saved_with_world(i))
    {
        keep(&mut in_use, item.dimension, chunk_of(item.position), 1);
    }
    // Projectiles (stuck arrows included), primed TNT and falling blocks from `block::entities`.
    for (dimension, position) in others {
        keep(&mut in_use, dimension, chunk_of(position), 1);
    }
    // Primed TNT and falling blocks have no dimension: kept in all three.
    let unplaced = passive
        .tnt
        .values()
        .map(|t| t.position)
        .chain(passive.falling_blocks.values().map(|f| f.position));
    for position in unplaced {
        for dimension in 0..3 {
            keep(&mut in_use, dimension, chunk_of(position), 1);
        }
    }
    // Neighbours of the mobs in the chunks kept so far, without spreading from one mob to the next.
    let kept: Vec<(i32, (i32, i32))> = mobs
        .all()
        .filter(|m| m.saved_with_world())
        .map(|m| (m.base.dimension, chunk_of(m.base.position)))
        .filter(|(dim, chunk)| {
            usize::try_from(*dim)
                .ok()
                .and_then(|d| in_use.get(d))
                .is_some_and(|set| set.contains(chunk))
        })
        .collect();
    for (dim, chunk) in kept {
        keep(&mut in_use, dim, chunk, 1);
    }
    in_use
}

/// Scan périodique de visibilité des items. Capture les transitions
/// entrée/sortie de vue pour les items immobiles quand un joueur se
/// déplace (les mobs sont suivis à chaque tick de jeu par `mob_network`).
///
/// Pour chaque (joueur, entité), `classify_transition` met à jour
/// `visible_entities` et indique si on doit envoyer Add (JustEntered) ou
/// Remove (JustLeft). Les autres cas (StillHidden, StillVisible) ne génèrent
/// aucun trafic — c'est tout l'intérêt du culling.
fn entity_visibility_scan(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &crate::item_entities::ItemEntityManager,
) {
    // Snapshot des (id, position, shared_add_batch). Le shared_add_batch est
    // le résultat de `encode_shared_batch` — pré-compressé une seule fois pour
    // tous les joueurs qui le recevront via prepare_for_send (qui n'applique
    // que l'encryption par-conn).
    let item_snapshot: Vec<(i64, [f32; 3], i32, Vec<u8>)> = item_entities
        .all()
        .map(|e| {
            let add = e.add_actor_packet();
            let shared = crate::connection::encode_shared_batch(
                packet_id::ADD_ITEM_ACTOR,
                &add,
                mc_rs_proto::batch::CompressionAlgorithm::Zlib,
            );
            (e.entity_unique_id, e.position, e.dimension, shared)
        })
        .collect();
    for (addr, conn) in connections.iter_mut() {
        if !conn.is_in_game() {
            continue;
        }
        scan_for_player(raknet, addr, conn, &item_snapshot);
    }
}

fn scan_for_player(
    raknet: &mut RakNetServer,
    addr: &SocketAddr,
    conn: &mut Connection,
    entities: &[(i64, [f32; 3], i32, Vec<u8>)],
) {
    for (entity_id, entity_pos, entity_dim, shared_add) in entities {
        // Pas de fuite inter-dimension : on ignore les entités d'une autre
        // dimension (et on les retire de la vue si elles y étaient).
        if conn.current_dimension != *entity_dim {
            if conn.visible_entities.remove(entity_id) {
                let remove_bytes = mc_rs_proto::packets::player::RemoveEntity {
                    entity_unique_id: *entity_id,
                }
                .encode();
                let pkt = conn.encode_compressed_packet(packet_id::REMOVE_ACTOR, &remove_bytes);
                let prepared = conn.prepare_for_send(pkt);
                raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
            }
            continue;
        }
        let trans = entity_culling::classify_transition(
            &mut conn.visible_entities,
            *entity_id,
            *entity_pos,
            conn.position,
            conn.view_distance,
        );
        match trans {
            entity_culling::VisibilityTransition::StillHidden
            | entity_culling::VisibilityTransition::StillVisible => continue,
            entity_culling::VisibilityTransition::JustEntered => {
                let prepared = conn.prepare_for_send(shared_add.clone());
                raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
            }
            entity_culling::VisibilityTransition::JustLeft => {
                let remove_bytes = mc_rs_proto::packets::player::RemoveEntity {
                    entity_unique_id: *entity_id,
                }
                .encode();
                let pkt = conn.encode_compressed_packet(packet_id::REMOVE_ACTOR, &remove_bytes);
                let prepared = conn.prepare_for_send(pkt);
                raknet.send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn process_peer_events(
    peers: &mut HashMap<SocketAddr, mc_rs_raknet::RakNetPeer>,
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    registry: &mut PlayerRegistry,
    item_entities: &mut ItemEntityManager,
    passive_entities: &mut crate::passive_entities::PassiveEntityManager,
    mob_entities: &mut MobEntityManager,
    world_state: &mut WorldState,
    server_state: &mut ServerState,
    plugin_manager: &Arc<Mutex<PluginManager>>,
    command_system: &ServerCommandSystem,
    chunk_cache: &std::sync::Arc<std::sync::Mutex<ChunkCache>>,
    should_stop: &mut bool,
    event_manager: &Arc<std::sync::Mutex<crate::event::EventManager>>,
    dragon_fight: &mut crate::dragon_fight_manager::DragonFightManager,
) {
    let addrs: Vec<SocketAddr> = peers.keys().copied().collect();
    for addr in addrs {
        let (pending_events, receiver_disconnected) = {
            let Some(peer) = peers.get_mut(&addr) else {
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
                            let Some(conn) = connections.get_mut(&addr) else {
                                break;
                            };
                            let was_in_game = conn.is_in_game();
                            let was_pre_spawn = conn.is_pre_spawn();
                            // Statut d'opérateur dès que le nom est connu : les capacités envoyées avant
                            // l'apparition (UpdateAbilities) en dépendent.
                            if !was_in_game {
                                if let Some(name) = conn.display_name.as_deref() {
                                    conn.is_op = server_state.joins_as_op(name);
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

                            registry.update_position(
                                &addr,
                                conn.position,
                                conn.pitch,
                                conn.yaw,
                                conn.head_yaw,
                            );
                            registry.set_dimension(&addr, conn.current_dimension);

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
                            raknet.send_to_session(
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
                            )
                            .sync_available_commands_for_addr(addr);
                            // Puis, comme BDS, la recherche du point d'apparition et le son d'apparition.
                            if let Some(connection) = connections.get_mut(&addr) {
                                for packet in connection.prepared_after_commands_packets() {
                                    raknet.send_to_session(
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
                            let entity_id = runtime_id as i64;

                            let player_gamemode =
                                connections.get(&addr).map(|c| c.gamemode).unwrap_or(0);
                            let is_op = server_state.joins_as_op(&name);
                            if let Some(connection) = connections.get_mut(&addr) {
                                connection.is_op = is_op;
                            }
                            registry.players.insert(
                                addr,
                                crate::player_registry::PlayerInfo {
                                    addr,
                                    name: name.clone(),
                                    uuid,
                                    xuid: xuid.clone(),
                                    entity_id,
                                    position,
                                    pitch: 0.0,
                                    yaw: 0.0,
                                    head_yaw: 0.0,
                                    gamemode: player_gamemode,
                                    dimension: connections
                                        .get(&addr)
                                        .map(|c| c.current_dimension)
                                        .unwrap_or(0),
                                },
                            );

                            // Liste des joueurs dans les deux sens ; les entités suivent au prochain tick de jeu
                            // (`player/presence.rs`).
                            crate::player::presence::on_join(connections, raknet, addr);

                            info!(
                                "[{}] {} joined the game (entity_id={})",
                                addr, name, entity_id
                            );

                            // PMMP `PlayerJoinEvent`. Fire pour les plugins.
                            if let Ok(mut ev_mgr) = event_manager.lock() {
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
                            broadcast_packet_all(connections, raknet, packet_id::TEXT, &joined);

                            // Au join : envoyer Add seulement pour les entités
                            // dans le rayon de vue du nouveau joueur. Le scan
                            // périodique gérera l'entrée des autres entités si le
                            // joueur se déplace.
                            if let Some(joined_conn) = connections.get_mut(&addr) {
                                for entity in item_entities.all() {
                                    if !entity_culling::is_within_view_for(
                                        joined_conn,
                                        entity.position,
                                    ) {
                                        continue;
                                    }
                                    joined_conn.visible_entities.insert(entity.entity_unique_id);
                                    let pkt = joined_conn.encode_compressed_packet(
                                        packet_id::ADD_ITEM_ACTOR,
                                        &entity.add_actor_packet(),
                                    );
                                    let prepared = joined_conn.prepare_for_send(pkt);
                                    raknet.send_to_session(
                                        &addr,
                                        prepared,
                                        Reliability::ReliableOrdered,
                                        true,
                                    );
                                }
                                for entity in mob_entities.all() {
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
                                    raknet.send_to_session(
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
                        let source_pos = connections.get(&addr).map(|c| c.position);
                        if !broadcasts.is_empty() {
                            let mut batch_zlib: Option<Vec<u8>> = None;
                            let mut batch_snappy: Option<Vec<u8>> = None;
                            let mut batch_none: Option<Vec<u8>> = None;
                            let build_batch = |algo: mc_rs_proto::batch::CompressionAlgorithm| {
                                let pkts: Vec<Vec<u8>> = broadcasts
                                    .iter()
                                    .map(|(id, payload)| {
                                        crate::connection::dump_outgoing_packet(*id, payload);
                                        mc_rs_proto::codec::encode_packet(*id, payload)
                                    })
                                    .collect();
                                let batch_payload =
                                    mc_rs_proto::batch::encode_batch(&pkts, algo, 1);
                                let mut result = Vec::with_capacity(1 + batch_payload.len());
                                result.push(0xFE);
                                result.extend_from_slice(&batch_payload);
                                result
                            };
                            for (other_addr, other_conn) in connections.iter_mut() {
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
                                    mc_rs_proto::batch::CompressionAlgorithm::Zlib => batch_zlib
                                        .get_or_insert_with(|| {
                                            build_batch(
                                                mc_rs_proto::batch::CompressionAlgorithm::Zlib,
                                            )
                                        })
                                        .clone(),
                                    mc_rs_proto::batch::CompressionAlgorithm::Snappy => {
                                        batch_snappy
                                            .get_or_insert_with(|| {
                                                build_batch(
                                            mc_rs_proto::batch::CompressionAlgorithm::Snappy,
                                        )
                                            })
                                            .clone()
                                    }
                                    mc_rs_proto::batch::CompressionAlgorithm::None => batch_none
                                        .get_or_insert_with(|| {
                                            build_batch(
                                                mc_rs_proto::batch::CompressionAlgorithm::None,
                                            )
                                        })
                                        .clone(),
                                };
                                let prepared = other_conn.prepare_for_send(shared);
                                raknet.send_to_session(
                                    other_addr,
                                    prepared,
                                    Reliability::ReliableOrdered,
                                    true,
                                );
                            }
                        }

                        for command in pending_commands {
                            // Monde de la dimension du joueur : un /fill lancé dans le Nether y change les blocs, comme BDS.
                            let Some(player_cache) =
                                connections.get(&addr).map(|c| Arc::clone(&c.chunk_cache))
                            else {
                                break;
                            };
                            dispatch_command_line(
                                CommandSource::Player(addr),
                                &command.line,
                                command.origin.as_ref(),
                                command.quiet,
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
                                &player_cache,
                                should_stop,
                            );
                        }

                        // Emote relayée aux autres joueurs de la dimension (`connection/requests.rs`).
                        // shortcut: tous les joueurs de la dimension, pas seulement ceux qui voient l'émetteur ; à
                        // restreindre quand un harnais mesure deux joueurs éloignés
                        let emote = connections
                            .get_mut(&addr)
                            .and_then(|c| c.take_emote().map(|e| (e, c.current_dimension)));
                        if let Some((emote, dimension)) = emote {
                            let payload = emote.encode();
                            for (other, conn) in connections.iter_mut() {
                                if *other != addr
                                    && conn.is_in_game()
                                    && conn.current_dimension == dimension
                                {
                                    let packet =
                                        conn.encode_compressed_packet(packet_id::EMOTE, &payload);
                                    let prepared = conn.prepare_for_send(packet);
                                    raknet.send_to_session(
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
                        let (actor_pick, permission_requests, sender_is_op) = connections
                            .get_mut(&addr)
                            .map_or((None, Vec::new(), false), |c| {
                                (c.take_actor_pick(), c.take_permission_requests(), c.is_op)
                            });
                        if let Some(unique) = actor_pick {
                            let kind = mob_entities
                                .find_by_unique(unique)
                                .map(|mob| mob.base.actor_type.clone());
                            if let (Some(kind), Some(connection)) =
                                (kind, connections.get_mut(&addr))
                            {
                                for packet in connection.pick_entity_item(&kind) {
                                    raknet.send_to_session(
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
                        for request in permission_requests.into_iter().filter(|_| sender_is_op) {
                            let target = connections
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
                            );
                        }

                        let log_context = addr.to_string();
                        for spawn in item_spawns {
                            spawn_and_broadcast_item_entity(
                                &log_context,
                                connections,
                                raknet,
                                item_entities,
                                spawn,
                            );
                        }

                        // XP des blocs cassés : PMMP `World::dropExperience`, une orbe par part de
                        // `ExperienceOrb::splitIntoOrbSizes`.
                        for (dimension, position, xp) in xp_drops {
                            for size in crate::passive_entities::split_into_orb_sizes(xp) {
                                spawn_and_broadcast_xp_orb(
                                    connections,
                                    raknet,
                                    passive_entities,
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
                                    connections,
                                    raknet,
                                    mobs: mob_entities,
                                    items: item_entities,
                                    passive: passive_entities,
                                    server_state,
                                },
                                addr,
                                attack.target_runtime_id,
                            ) {
                                continue;
                            }

                            // Coup sur un autre joueur : `Player::attackEntity` (`player/world.rs`).
                            let target_is_player = connections.iter().any(|(other_addr, c)| {
                                *other_addr != addr
                                    && c.entity_runtime_id == attack.target_runtime_id
                                    && c.is_in_game()
                            });
                            if target_is_player {
                                crate::player::world::World {
                                    connections,
                                    raknet,
                                    item_entities,
                                    passive_entities,
                                    mob_entities,
                                }
                                .player_attack_entity(addr, attack.target_runtime_id);
                                continue;
                            }

                            // Cristal de l'End : un coup le détruit (`destroy_end_crystal`), dans le monde du joueur qui
                            // le frappe, celui où il le voit.
                            let is_crystal = dragon_fight.is_crystal(attack.target_runtime_id);
                            if let Some(world) =
                                connections.get(&addr).map(|c| c.chunk_cache.clone())
                            {
                                let end = dragon_fight.end_world();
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
                                        dragon_fight,
                                        connections,
                                        raknet,
                                        item_entities,
                                        passive_entities,
                                        mob_entities,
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
                                connections,
                                raknet,
                                item_entities,
                                passive_entities,
                                mob_entities,
                            }
                            .player_attack_entity(addr, attack.target_runtime_id);
                        }
                        if resync_inventory {
                            if let Some(conn) = connections.get_mut(&addr) {
                                conn.inventory_manager.request_sync_all();
                            }
                        }

                        // Clics droits, survol, montures, poses d'objets, commerce.
                        crate::entity_interact::process_player(
                            &mut crate::entity_interact::Ctx {
                                connections,
                                raknet,
                                mobs: mob_entities,
                                items: item_entities,
                                passive: passive_entities,
                                server_state,
                            },
                            addr,
                        );
                        if !connections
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
                            connections,
                            raknet,
                            mobs: mob_entities,
                            items: item_entities,
                            passive: passive_entities,
                            server_state,
                        },
                        addr,
                    );
                    // Save player data before removing
                    if let Some(conn) = connections.get_mut(&addr) {
                        // `Player::onPostDisconnect` : le lit est libéré, la fenêtre fermée (cases d'un poste
                        // rendues avant la sauvegarde).
                        conn.stop_sleep();
                        conn.close_current_window(&mut Vec::new());
                        conn.release_sign();
                        if let Some(ref xuid) = conn.xuid {
                            let save_data = conn.save_data();
                            if let Err(e) = player_data::save_player(
                                &crate::config::world_dir(&server_state.world_name),
                                xuid,
                                &save_data,
                            ) {
                                warn!("Failed to save player data: {}", e);
                            }
                        }
                    }

                    // Entité et entrée de liste retirées tout de suite chez les autres (`player/presence.rs`).
                    crate::player::presence::on_leave(connections, raknet, addr);
                    let mut left_name = None;
                    if let Some(player_info) = registry.remove(&addr) {
                        info!("[{}] {} left the game", addr, player_info.name);
                        left_name = Some(player_info.name.clone());

                        // PMMP `PlayerQuitEvent` pour les plugins.
                        if let Ok(mut ev_mgr) = event_manager.lock() {
                            let mut ev = crate::event::player::PlayerQuitEvent {
                                player_addr: addr,
                                display_name: player_info.name.clone(),
                                xuid: player_info.xuid.clone(),
                                entity_runtime_id: player_info.entity_id as u64,
                                quit_message: format!("{} left the game", player_info.name),
                                quit_reason: "Client Disconnect".to_string(),
                            };
                            ev_mgr.call(&mut ev);
                        }

                        let mut command_runtime = ExecutionContext::new(
                            CommandSource::Console,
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
                        );
                        command_runtime.sync_available_commands_for_all();
                    } else {
                        info!("[{}] Disconnected", addr);
                    }

                    if let Some(conn) = connections.remove(&addr) {
                        conn.leave_roster();
                    }
                    peers.remove(&addr);
                    // PMMP `Player::onPostDisconnect` : message de départ aux joueurs restants.
                    if let Some(name) = left_name {
                        let left = mc_rs_proto::packets::combat::text_translation(
                            "§e%multiplayer.player.left",
                            &[name],
                        );
                        broadcast_packet_all(connections, raknet, packet_id::TEXT, &left);
                    }
                    break;
                }
            }
        }

        if receiver_disconnected && peers.contains_key(&addr) {
            crate::player::presence::on_leave(connections, raknet, addr);
            if let Some(player_info) = registry.remove(&addr) {
                info!("[{}] {} connection lost", addr, player_info.name);
            }
            if let Some(conn) = connections.get_mut(&addr) {
                conn.stop_sleep();
                conn.close_current_window(&mut Vec::new());
            }
            if let Some(conn) = connections.remove(&addr) {
                conn.leave_roster();
            }
            peers.remove(&addr);
        }
    }
}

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

mod block_effects;
mod broadcast;
mod entity_visibility;
mod explosion_effects;
mod mob_damage;
mod peer_events;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use mc_rs_crypto::ecdh::ServerKeyPair;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::*;
use mc_rs_raknet::motd::Motd;
use mc_rs_raknet::protocol::datagram::Reliability;
use mc_rs_raknet::session::SessionEvent;
use mc_rs_raknet::RakNetServer;
use tokio::time::Duration;
use tracing::{error, info, warn};

use crate::block_effects::*;
use crate::broadcast::*;
use crate::commands::{
    build_command_system, dispatch_command_line, CommandSource, ExecutionContext,
    ServerCommandRuntime, ServerCommandSystem,
};
use crate::config::ServerConfig;
use crate::connection::Connection;
use crate::entity_visibility::*;
use crate::explosion_effects::*;
use crate::item_entities::{hex_preview, ItemEntityManager, PendingItemEntitySpawn};
use crate::mob_damage::*;
use crate::mob_entities::MobEntityManager;
use crate::peer_events::*;
use crate::player_registry::PlayerRegistry;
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
    let command_system = build_command_system();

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
    console.set_commands(crate::commands::console_commands(&command_system));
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
                if let Some(ref key) = conn.save_key {
                    let save = conn.save_data();
                    let _ = player_data::save_player(&world_dir, key, &save);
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
                            entity_id: p.runtime_id,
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
                        WorldPacket::ClockSync(time, paused) => {
                            let time_bytes = crate::world_clock::sync_state(time, paused);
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
                        config.server.tick_distance(),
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
                        let added = conn.pick_up_item(entity.item.clone());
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
                                    // `attack` at mid-height of the mob's box on the next tick, blocked or not
                                    // (BDS 1.26.70.3: `bouclier/pare-zombie`, `zombie-de-dos`, `sons-melee`).
                                    if let Some(mob) =
                                        mob_entities.get_mut(attacker_runtime_id).filter(|m| {
                                            crate::mob_entities::plays_attack_sound(m.kind)
                                        })
                                    {
                                        mob.attack_sound_due = true;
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

//! Startup: configuration, world, network, web panel, Query and RCON, up to the first turn of the loop.

use super::*;
use mc_rs_console::ConsoleHandle;

/// Channels of the console and of the web panel, opened before the log.
pub(crate) struct StartupChannels {
    pub console: ConsoleHandle,
    pub console_tx: tokio::sync::mpsc::UnboundedSender<String>,
    pub webui_log_tx: tokio::sync::broadcast::Sender<mc_rs_webui::LogLine>,
}

impl Server {
    /// Loads the world, opens the network and prepares the state of the loop. None when the port is taken.
    pub(crate) async fn start(
        config: ServerConfig,
        channels: StartupChannels,
    ) -> Option<(Server, Inputs)> {
        let StartupChannels {
            console,
            console_tx,
            webui_log_tx,
        } = channels;
        crate::spawn_rules_vanilla::load_behavior_packs(&config.world.behavior_packs);
        let world_dir = config.world_dir();
        let level = crate::level_dat::LevelData::load(&world_dir);
        crate::player_data::warn_legacy_players_dir();
        let (world_seed, new_world) = config.resolve_world_seed(&world_dir);
        crate::connection::packet_limits::load_if_present();
        let mut server_state = ServerState::load(&config, world_seed, level.as_ref());
        let conn_config = config.connection_config(
            world_seed,
            server_state.slots.clone(),
            server_state.allowlist_gate.clone(),
        );
        restore_game_rules(&config, &mut server_state, level.as_ref());
        let command_system = build_command_system();

        // Generate server keypair (reused across all connections)
        let server_keypair = Arc::new(ServerKeyPair::generate());
        info!("Server EC keypair generated");
        let resource_packs = load_packs(&config, &mut server_state);

        let server_guid: i64 = rand::random();
        let motd = build_motd(&config, server_guid);

        // Bind RakNet server
        let addr: SocketAddr = format!("0.0.0.0:{}", config.server.port).parse().unwrap();
        let mut raknet = match RakNetServer::bind(addr, motd, server_guid).await {
            Ok(s) => s,
            Err(e) => {
                error!("Failed to bind: {}", e);
                return None;
            }
        };

        info!("Server listening on {} — waiting for connections", addr);
        let nethernet = crate::nethernet::start(&config, &raknet).await;
        server_state.command_state.saved_identity = nethernet.as_ref().map(|n| n.saved_identity());

        let mut mob_entities = MobEntityManager::new();
        register_recipes();
        // Event manager partagé (tous les Connection le clonent).
        let event_manager: Arc<std::sync::Mutex<crate::event::EventManager>> =
            Arc::new(std::sync::Mutex::new(crate::event::EventManager::new()));

        // Broadcast channel events webui — créé tôt pour que les event handlers
        // puissent le capturer dans leurs closures avant que la main loop ne parte.
        let (webui_event_tx, _) = tokio::sync::broadcast::channel::<mc_rs_webui::WebEvent>(256);
        if config.webui.enabled {
            bridge_webui_events(&event_manager, &webui_event_tx);
        }
        let world_state = restore_world_state(&server_state, level);

        // Les 3 mondes (overworld / nether / end) partageant une seule LevelDB.
        let worlds =
            crate::world::worlds::Worlds::new(&world_dir, world_seed, &config.world.generator);
        load_villages_and_maps(&worlds, &mut mob_entities);
        // Combat de l'ender dragon : état du `DragonFight` de BDS, sauvegardé avec le monde.
        let dragon_fight = crate::dragon_fight_manager::DragonFightManager::load(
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
        crate::shutdown_signals::spawn(console_tx.clone());

        // Cadence des ticks serveur (100 TPS = 10 ms), un tick de jeu tous les cinq : `tick_clock.rs` (PMMP
        // `Server::tickProcessor`). Un compteur unique décide du tick de jeu pour tout le serveur.
        let tick_clock =
            crate::tick_clock::TickClock::start(Duration::from_millis(config.server.tick_rate));
        let webui_system_probe = mc_rs_webui::metrics::BackgroundSystemProbe::spawn();
        let webui_snapshot = serve_webui(
            &config,
            &server_state,
            &console,
            &console_tx,
            webui_event_tx,
            webui_log_tx,
        );
        let query_snapshot = serve_query(&config, &mut raknet);
        let rcon_rx = start_rcon(&config);

        let server = Server {
            config,
            conn_config,
            server_keypair,
            resource_packs,
            event_manager,
            command_system,
            world_dir,
            world_seed,
            worlds,
            chunk_cache,
            raknet,
            connections: HashMap::new(),
            peers: HashMap::new(),
            registry: PlayerRegistry::new(),
            mob_entities,
            item_entities: ItemEntityManager::new(),
            block_entities: crate::block::entities::BlockEntities::new(),
            passive_entities: crate::passive_entities::PassiveEntityManager::new(),
            projectiles: crate::projectile::ProjectileManager::new(),
            ominous_item_spawners: crate::ominous_item_spawner::OminousItemSpawnerManager::new(),
            lightning: crate::lightning::Lightning::new(),
            tnt_minecarts: crate::tnt_minecart::TntMinecarts::new(),
            dragon_fight,
            world_state,
            sleep_clock: crate::sleep::SleepClock::default(),
            server_state,
            auto_save_counter: 0,
            chunk_unload_counter: 0,
            entity_visibility_scan_counter: 0,
            shown_bosses: std::collections::HashSet::new(),
            server_tick: 0,
            pending_moves: crate::entity_moves::PendingMoves::default(),
            should_stop: false,
            webui_tps_tracker: mc_rs_webui::metrics::TpsTracker::new(),
            webui_snapshot_counter: 0,
            webui_history_counter: 0,
            webui_system_probe,
            webui_snapshot,
            query_snapshot,
            chunk_worker_threads,
        };
        let inputs = Inputs {
            tick_clock,
            nethernet,
            rcon_rx,
        };
        Some((server, inputs))
    }
}

/// Game rules saved with the world, or those of server.toml for a new world.
fn restore_game_rules(
    config: &ServerConfig,
    server_state: &mut ServerState,
    level: Option<&crate::level_dat::LevelData>,
) {
    // Règles de jeu : BDS les garde dans le level.dat du monde et les relit à chaque démarrage, sans clé de
    // server.properties pour les changer (suite de parité `redemarrage`). Les clés `pvp`, `do_daylight_cycle`
    // et `do_weather_cycle` de server.toml ne donnent que les valeurs de départ d'un monde qui n'a pas encore
    // de règles sauvegardées, comme `level-seed` chez BDS ; ensuite, `/gamerule` les change.
    match level.and_then(|data| data.game_rules.as_ref()) {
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
}

/// Time and weather, those of level.dat when the world has one.
fn restore_world_state(
    server_state: &ServerState,
    level: Option<crate::level_dat::LevelData>,
) -> WorldState {
    let mut world_state = WorldState::new(
        server_state.game_rules.bool("doDayLightCycle"),
        server_state.game_rules.bool("doWeatherCycle"),
    );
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
    world_state
}

/// Villages and maps saved with the world.
fn load_villages_and_maps(
    worlds: &crate::world::worlds::Worlds,
    mob_entities: &mut MobEntityManager,
) {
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
}

/// Resource packs of the server and of Menu Forge.
fn load_packs(
    config: &ServerConfig,
    server_state: &mut ServerState,
) -> Arc<Vec<crate::resource_pack::ResourcePack>> {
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
    resource_packs
}

/// Entry of the server list.
fn build_motd(config: &ServerConfig, server_guid: i64) -> Motd {
    // Build MOTD
    Motd {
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
    }
}

/// Recipes of BDS, and the CraftingData packet encoded once.
fn register_recipes() {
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
}

/// Server events sent to the web panel.
fn bridge_webui_events(
    event_manager: &Arc<Mutex<crate::event::EventManager>>,
    webui_event_tx: &tokio::sync::broadcast::Sender<mc_rs_webui::WebEvent>,
) {
    // Webui event bridge : priority Monitor (read-only observer, dernier dans la
    // chaîne PMMP). Converti chaque event serveur en WebEvent et push dans le
    // broadcast. `try_send` via broadcast : si aucun client, le send est no-op.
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

/// Web panel, and the snapshot it reads.
fn serve_webui(
    config: &ServerConfig,
    server_state: &ServerState,
    console: &ConsoleHandle,
    console_tx: &tokio::sync::mpsc::UnboundedSender<String>,
    webui_event_tx: tokio::sync::broadcast::Sender<mc_rs_webui::WebEvent>,
    webui_log_tx: tokio::sync::broadcast::Sender<mc_rs_webui::LogLine>,
) -> Arc<tokio::sync::RwLock<mc_rs_webui::ServerSnapshot>> {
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
    webui_snapshot
}

/// Query protocol, and the status it answers with.
fn serve_query(
    config: &ServerConfig,
    raknet: &mut RakNetServer,
) -> Arc<std::sync::RwLock<crate::query_protocol::QueryStatus>> {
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
    query_snapshot
}

/// RCON, when it is enabled and has a password.
fn start_rcon(
    config: &ServerConfig,
) -> Option<tokio::sync::mpsc::UnboundedReceiver<crate::rcon::RconCommand>> {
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
    rcon_rx
}

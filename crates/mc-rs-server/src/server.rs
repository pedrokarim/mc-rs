//! The server: its state, and the loop that receives packets, ticks the world and runs the typed commands.

use super::*;
use std::sync::Mutex;

mod entity_step;
mod mob_step;
mod peer_events;
mod persistence;
mod startup;
mod status;
mod tick;
mod world_step;

pub(crate) use startup::StartupChannels;

/// State of the server, owned by the loop.
pub(crate) struct Server {
    // Configuration and state shared with every connection.
    config: ServerConfig,
    conn_config: Arc<crate::config::ConnectionConfig>,
    server_keypair: Arc<ServerKeyPair>,
    resource_packs: Arc<Vec<crate::resource_pack::ResourcePack>>,
    event_manager: Arc<Mutex<crate::event::EventManager>>,
    command_system: ServerCommandSystem,
    // World.
    world_dir: std::path::PathBuf,
    world_seed: u64,
    worlds: crate::world::worlds::Worlds,
    chunk_cache: Arc<Mutex<ChunkCache>>,
    // Network and players.
    raknet: RakNetServer,
    connections: HashMap<SocketAddr, Connection>,
    peers: HashMap<SocketAddr, mc_rs_raknet::RakNetPeer>,
    registry: PlayerRegistry,
    // Entities.
    mob_entities: MobEntityManager,
    item_entities: ItemEntityManager,
    block_entities: crate::block::entities::BlockEntities,
    // Passive entities (TNT / FallingBlock / XPOrb) — spawned via commands or events.
    passive_entities: crate::passive_entities::PassiveEntityManager,
    // Projectiles et nuages d'effet lancés par les joueurs.
    projectiles: crate::projectile::ProjectileManager,
    // Ominous item spawners of the trial spawners (`ominous_item_spawner.rs`).
    ominous_item_spawners: crate::ominous_item_spawner::OminousItemSpawnerManager,
    // Éclairs et wagonnets à TNT de `/summon` (`lightning.rs`, `tnt_minecart.rs`).
    lightning: crate::lightning::Lightning,
    tnt_minecarts: crate::tnt_minecart::TntMinecarts,
    dragon_fight: crate::dragon_fight_manager::DragonFightManager,
    // World and server state.
    world_state: WorldState,
    // Nuit passée en dormant (`sleep.rs`).
    sleep_clock: crate::sleep::SleepClock,
    server_state: ServerState,
    // Counters of the periodic steps, in server ticks, and what the steps keep from one tick to the next.
    auto_save_counter: u32,
    chunk_unload_counter: u32,
    // Compteur pour le scan périodique de visibilité d'entités. Tourne à 5 Hz
    // (toutes les 20 server ticks à 100 TPS) pour capter les transitions
    // entrée/sortie de vue des entités stationnaires quand un joueur se
    // déplace. Les entités mobiles sont déjà gérées par leur MovementUpdate.
    entity_visibility_scan_counter: u32,
    // Ids (unique) des boss dont la barre est actuellement affichée (pour HIDE).
    shown_bosses: std::collections::HashSet<(SocketAddr, i64)>,
    server_tick: u64,
    pending_moves: crate::entity_moves::PendingMoves,
    should_stop: bool,
    // Web panel and Query.
    webui_tps_tracker: mc_rs_webui::metrics::TpsTracker,
    webui_snapshot_counter: u32,
    // Ring-buffer push tous les 100 server ticks (~1 Hz à 100 TPS).
    webui_history_counter: u32,
    webui_system_probe: mc_rs_webui::metrics::BackgroundSystemProbe,
    webui_snapshot: Arc<tokio::sync::RwLock<mc_rs_webui::ServerSnapshot>>,
    query_snapshot: Arc<std::sync::RwLock<crate::query_protocol::QueryStatus>>,
    chunk_worker_threads: usize,
}

/// What the loop waits for besides the RakNet socket.
pub(crate) struct Inputs {
    tick_clock: crate::tick_clock::TickClock,
    nethernet: Option<mc_rs_nethernet::NetherNetServer>,
    rcon_rx: Option<tokio::sync::mpsc::UnboundedReceiver<crate::rcon::RconCommand>>,
}

impl Server {
    /// Runs until `/stop`, then saves everything.
    pub(crate) async fn run(
        &mut self,
        inputs: Inputs,
        mut console_rx: tokio::sync::mpsc::UnboundedReceiver<String>,
    ) {
        let Inputs {
            tick_clock,
            mut nethernet,
            mut rcon_rx,
        } = inputs;
        let mut console_input_open = true;
        loop {
            crate::watchdog::checkpoint(0); // loop-top
            if self.should_stop {
                self.save_and_stop();
                break;
            }
            self.accept_peers();
            tokio::select! {
                // Receive UDP packets (this awaits until data arrives)
                result = self.raknet.recv_and_process() => {
                    self.receive(result);
                }

                // Tick sessions periodically
                _ = tick_clock.tick() => self.tick(&tick_clock),

                console_line = console_rx.recv(), if console_input_open => {
                    match console_line {
                        Some(line) => {
                            self.run_command_line(CommandSource::Console, &line);
                        }
                        None => {
                            console_input_open = false;
                        }
                    }
                }

                // NetherNet : connexion WebRTC établie, acceptée en haut du tour suivant.
                Some(peer) = crate::nethernet::accept(&mut nethernet) => {
                    crate::nethernet::attach(&mut self.raknet, peer);
                }

                rcon_cmd = async {
                    match rcon_rx.as_mut() {
                        Some(rx) => rx.recv().await,
                        None => std::future::pending().await,
                    }
                }, if rcon_rx.is_some() => {
                    if let Some(cmd) = rcon_cmd {
                        info!("[rcon] {} -> {}", cmd.addr, cmd.command);
                        let output = self.run_command_line(CommandSource::Rcon, &cmd.command);
                        let response = output.join("\n");
                        let _ = cmd.response_tx.send(response);
                    }
                }
            }
        }
    }

    /// Peers created during the previous turn.
    fn accept_peers(&mut self) {
        // Pairs RakNet créés au tour précédent et connexions NetherNet inscrites.
        crate::watchdog::checkpoint(2); // accept_peers

        // Sans `/setworldspawn`, un pair attend dans `raknet` que le point par défaut soit trouvé, hors de la
        // boucle (`world::default_spawn`) ; ses paquets restent dans son canal.
        let spawn_known =
            self.server_state.world_spawn.is_some() || self.worlds.default_spawn().is_some();
        while let Some(peer) = spawn_known.then(|| self.raknet.accept()).flatten() {
            let addr = peer.addr;
            info!("New peer: {}", addr);
            let mut conn = Connection::new(
                addr,
                Arc::clone(&self.server_keypair),
                self.worlds.clone(),
                Arc::clone(&self.conn_config),
                self.server_state.world_spawn,
                self.server_state
                    .effective_default_gamemode(self.conn_config.default_gamemode),
                self.server_state.effective_difficulty(),
                self.server_state.game_rules.clone(),
                false,
                Arc::clone(&self.event_manager),
                Arc::clone(&self.resource_packs),
            );
            conn.set_transport(peer.transport.clone());
            self.connections.insert(addr, conn);
            self.peers.insert(addr, peer);
        }
    }

    /// Handles what the RakNet socket received.
    fn receive(&mut self, result: bool) {
        crate::watchdog::checkpoint(1); // recv_and_process
        let recv_start = std::time::Instant::now();
        let _phase = crate::timings::phase("network_receive");
        if !result {
            return;
        }

        // Process events from all peers
        crate::watchdog::checkpoint(3); // process_peer_events@recv
        self.process_peer_events();
        drop(_phase);
        crate::timings::get().on_receive(std::time::Instant::now(), recv_start.elapsed());
    }

    /// Runs a line typed in the console or sent by RCON.
    fn run_command_line(&mut self, source: CommandSource, line: &str) -> Vec<String> {
        crate::watchdog::checkpoint(14); // command_line
        dispatch_command_line(
            source,
            line,
            None,
            false,
            &self.command_system,
            &mut self.connections,
            &mut self.peers,
            &mut self.raknet,
            &mut self.registry,
            &mut self.item_entities,
            &mut self.mob_entities,
            &mut self.world_state,
            &mut self.server_state,
            &self.chunk_cache,
            &mut self.should_stop,
        )
    }
}

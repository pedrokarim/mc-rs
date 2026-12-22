//! One server tick: the steps, in order, each timed as its own phase.

use super::*;

impl Server {
    /// Runs one server tick; every fifth one is a game tick.
    pub(super) fn tick(&mut self, tick_clock: &crate::tick_clock::TickClock) {
        // Heartbeat watchdog : bumpé ICI (et pas en haut de boucle) car
        // c'est le VRAI progrès du jeu. Si l'arm `recv` spin et affame
        // ce tick (bug Windows UDP CONNRESET), ou si une phase du tick
        // se bloque, le heartbeat gèle → watchdog déclenche.
        crate::watchdog::beat();
        crate::watchdog::checkpoint(4); // webui_snapshot / tick start
        let tick_start = std::time::Instant::now();
        self.server_tick += 1;
        // Un seul tick de jeu par période de cinq ticks serveur, pour tout le serveur.
        let game_tick = self
            .server_tick
            .is_multiple_of(crate::tick_clock::SERVER_TICKS_PER_GAME_TICK);
        let current_tps = {
            let mut timings = crate::timings::get();
            if game_tick {
                timings.on_game_tick(tick_start);
            }
            timings.skipped_server_ticks += u64::from(tick_clock.take_dropped());
            timings.tps()
        };
        self.webui_tps_tracker.on_tick();
        self.publish_status(current_tps);
        crate::watchdog::checkpoint(5); // raknet.tick_sessions
        let phase = crate::timings::phase("raknet");
        self.raknet.tick_sessions();
        drop(phase);
        crate::watchdog::checkpoint(6); // world_tick
        let phase = crate::timings::phase("world_time");
        self.tick_world_time();
        drop(phase);
        // Commandes : fonctions de `tick.json` et programmations de `/schedule`, une fois par tick de jeu.
        if game_tick {
            let _phase = crate::timings::phase("commands");
            commands::run_game_tick(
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
            );
        }

        crate::watchdog::checkpoint(7); // game_tick

        // Game tick (20 TPS = 1 game tick / 5 server ticks), le même pour tous les joueurs et pour le monde.
        // Santé, effets, faim, dégâts de l'environnement (`connection/health.rs`).
        if game_tick {
            let _phase = crate::timings::phase("players");
            self.tick_players();
        }
        // Blocs (PMMP `World::tick` : mises à jour programmées, voisins, ticks aléatoires), puis envoi
        // de ce qu'ils ont produit, interactions des joueurs comprises.
        let phase = crate::timings::phase("blocks");
        if game_tick {
            self.tick_blocks();
        }
        drop(phase);
        let phase = crate::timings::phase("block_effects");
        self.apply_block_effects(game_tick);
        drop(phase);
        let phase = crate::timings::phase("spawning");
        if game_tick {
            self.tick_spawning();
            self.tick_dragon_fight();
        }
        drop(phase);
        // Tick-based chunk sending (rate limited, spiral order). Une fois par tick de jeu, comme
        // `Player::doChunkRequests` de PMMP, `CHUNKS_PER_TICK` chunks par joueur au plus. À chaque tick
        // serveur (100 par seconde), le compte à rebours de `order_chunks` s'écoulait cinq fois trop vite ;
        // avec trente joueurs en vol, le p99 des commandes est passé de 2,9 à 1,4 s (40-PERFORMANCE.md).
        let phase = crate::timings::phase("chunk_send");
        self.send_chunks(game_tick);
        drop(phase);
        crate::watchdog::checkpoint(10); // item_tick
        let phase = crate::timings::phase("items");
        self.tick_items();
        drop(phase);
        let phase = crate::timings::phase("xp_orbs");
        self.tick_xp_orbs();
        drop(phase);
        let phase = crate::timings::phase("entity_interact");
        self.tick_entity_interactions(game_tick);
        drop(phase);
        crate::watchdog::checkpoint(9); // mob_tick
        let phase = crate::timings::phase("mobs");
        self.tick_mobs(game_tick);
        drop(phase);
        // Mouvements des mobs et des items : une fois par tick de jeu (`entity_moves.rs`).
        if game_tick && !self.pending_moves.is_empty() {
            let _phase = crate::timings::phase("entity_moves");
            self.send_entity_moves();
        }
        if game_tick {
            self.tick_minecarts();
        }
        let phase = crate::timings::phase("mob_sounds_bosses");
        self.sync_boss_bars();
        drop(phase);
        let phase = crate::timings::phase("visibility");
        self.entity_visibility_scan_counter += 1;
        if self.entity_visibility_scan_counter >= 20 {
            self.entity_visibility_scan_counter = 0;
            entity_visibility_scan(&mut self.connections, &mut self.raknet, &self.item_entities);
        }
        drop(phase);
        crate::watchdog::checkpoint(11); // autosave
        let phase = crate::timings::phase("autosave");
        self.autosave();
        drop(phase);
        let phase = crate::timings::phase("chunk_unload");
        self.unload_chunks();
        drop(phase);
        crate::watchdog::checkpoint(12); // process_peer_events@tick
        let phase = crate::timings::phase("player_packets");
        // Also check for events after session ticks
        self.process_peer_events();
        drop(phase);
        if game_tick {
            let _phase = crate::timings::phase("player_presence");
            crate::player::presence::sync(&mut self.connections, &mut self.raknet);
        }
        // Projectiles, puis paquets et demandes des joueurs (santé, coups, objets) :
        // `projectile/`, `player/world.rs`.
        let phase = crate::timings::phase("projectiles");
        self.tick_projectiles(game_tick);
        drop(phase);
        crate::timings::get().on_server_tick(
            std::time::Instant::now(),
            tick_start.elapsed(),
            game_tick,
        );
    }
}

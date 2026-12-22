//! State shown by the web panel and the Query protocol.

use super::*;

impl Server {
    /// Snapshot and history of the panel, at their own pace.
    pub(super) fn publish_status(&mut self, current_tps: f32) {
        self.webui_snapshot_counter = self.webui_snapshot_counter.wrapping_add(1);
        let _phase = crate::timings::phase("webui");

        if self.webui_snapshot_counter.is_multiple_of(5) {
            self.publish_snapshot(current_tps);
        }
        // Push history rings ~1 Hz (tous les 100 server ticks à 100 TPS).
        self.webui_history_counter = self.webui_history_counter.wrapping_add(1);
        if self.webui_history_counter.is_multiple_of(100) {
            self.push_history();
        }
    }

    /// Players, world and network figures of the panel, and the player count of the ping.
    pub(super) fn publish_snapshot(&mut self, current_tps: f32) {
        // Snapshot update ~20 Hz (tous les 5 server ticks à 100 TPS).
        let players_snap: Vec<mc_rs_webui::PlayerSnapshot> = self
            .registry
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
        let chunks_loaded = self
            .chunk_cache
            .lock()
            .map(|c| c.cached_count())
            .unwrap_or(0);
        let world_time = self.world_state.time as i64;
        let weather = if self.world_state.is_thundering {
            "thunder"
        } else if self.world_state.is_raining {
            "rain"
        } else {
            "clear"
        }
        .to_string();
        let item_count = self.item_entities.all().count() as u32;
        let mob_count = self.mob_entities.all().count() as u32;
        let passive_count = (self.passive_entities.tnt.len()
            + self.passive_entities.falling_blocks.len()
            + self.passive_entities.xp_orbs.len()) as u32;
        let sessions = self.raknet.session_count() as u32;
        // Live values (peuvent changer via commandes /difficulty, /gamemode, etc.)
        let live_difficulty = self.server_state.effective_difficulty();
        let live_gamemode = self
            .server_state
            .persistent
            .default_gamemode
            .unwrap_or_else(|| self.config.gameplay.gamemode_id());
        // Snapshot Query : reflète num_players + player_names temps réel.
        // Ping RakNet et signalisation NetherNet : joueurs placés, comme BDS (suite `refus-plein`).
        let placed = self.server_state.slots.taken();
        let mut motd = self.raknet.motd();
        if motd.online_players != placed {
            motd.online_players = placed;
            self.raknet.set_motd(motd);
        }
        if let Ok(mut qs) = self.query_snapshot.write() {
            qs.num_players = players_snap.len() as u32;
            qs.player_names = players_snap.iter().map(|p| p.name.clone()).collect();
            qs.gametype = crate::query_protocol::gametype(live_gamemode).to_string();
            qs.max_players = self.server_state.max_players;
            qs.whitelist = self.server_state.persistent.whitelist_enabled;
        }
        if let Ok(mut snap) = self.webui_snapshot.try_write() {
            snap.tps = current_tps;
            snap.total_ticks = self.webui_tps_tracker.total_ticks();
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

    /// One sample of each history ring.
    pub(super) fn push_history(&mut self) {
        let mut sys = self.webui_system_probe.latest();
        // Threads du serveur affichés par le panneau : workers tokio, génération et écriture des chunks.
        sys.tokio_workers = tokio::runtime::Handle::current().metrics().num_workers() as u32;
        sys.chunk_workers = self.chunk_worker_threads as u32 + 1;
        let now_unix = chrono::Utc::now().timestamp();
        if let Ok(mut snap) = self.webui_snapshot.try_write() {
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
}

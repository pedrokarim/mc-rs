//! World and server settings: spawn, game rules, reload.

use super::*;

impl ExecutionContext<'_> {
    pub(super) fn set_world_spawn(&mut self, pos: [f32; 3]) {
        let block_pos = [
            pos[0].floor() as i32,
            pos[1].floor() as i32,
            pos[2].floor() as i32,
        ];
        // Le point d'apparition gardé est celui des yeux, au centre du bloc, comme la position d'un
        // joueur (`Connection::new` le reprend tel quel) ; SetSpawnPosition porte le bloc des pieds.
        let pos = [
            block_pos[0] as f32 + 0.5,
            block_pos[1] as f32 + crate::connection::PLAYER_EYE_HEIGHT,
            block_pos[2] as f32 + 0.5,
        ];
        self.server_state.world_spawn = Some(pos);
        for connection in self.connections.values_mut() {
            connection.world_spawn_block = Some(block_pos);
            if !connection.has_personal_spawn {
                connection.spawn_position = pos;
            }
        }
        let packet = SetSpawnPosition {
            spawn_type: 1,
            position: block_pos,
            dimension: 0,
            spawn_position: [i32::MIN; 3],
        }
        .encode();
        self.broadcast_compressed(packet_id::SET_SPAWN_POSITION, &packet);
        let world_dir = crate::config::world_dir(&self.server_state.world_name);
        if let Err(e) = crate::level_dat::LevelData::save_world_spawn(&world_dir, Some(pos)) {
            tracing::warn!(
                "Spawn du monde non enregistré dans {} : {e}",
                world_dir.display()
            );
        }
    }

    pub(super) fn reload_server_state(&mut self) -> Result<(), String> {
        // Recharge uniquement la partie persistante (ops/whitelist/bans) depuis
        // server-state.json. On garde les champs ephemeral en l'état (motd,
        // world_name, seed, max_players, scoreboards, game_rules).
        self.server_state.reload_persistent();
        // Resync permissions des connexions selon le nouvel état des ops.
        let addrs: Vec<SocketAddr> = self.connections.keys().copied().collect();
        for addr in addrs {
            if let Some(conn) = self.connections.get_mut(&addr) {
                let name = conn.display_name.clone().unwrap_or_default();
                conn.is_op = self.server_state.joins_as_op(&name);
            }
        }
        Ok(())
    }

    pub(super) fn gamerule_set(
        &mut self,
        name: &str,
        value: crate::game_rules::GameRuleValue,
    ) -> Result<(), String> {
        let key = name.to_ascii_lowercase();
        // On exige que le rule existe déjà (refuse les rules inconnues : pas
        // de typos silencieuses) ET que le type matche.
        let existing = self
            .server_state
            .game_rules
            .get(&key)
            .ok_or_else(|| format!("Unknown game rule: {name}"))?;
        let type_ok = matches!(
            (existing, &value),
            (
                crate::game_rules::GameRuleValue::Bool(_),
                crate::game_rules::GameRuleValue::Bool(_)
            ) | (
                crate::game_rules::GameRuleValue::Int(_),
                crate::game_rules::GameRuleValue::Int(_)
            ) | (
                crate::game_rules::GameRuleValue::Float(_),
                crate::game_rules::GameRuleValue::Float(_)
            )
        );
        if !type_ok {
            return Err(format!("Value type doesn't match rule '{name}'"));
        }
        self.server_state.set_game_rule(&key, value.clone());
        // Chaque joueur garde sa copie des règles (lue par `connection/health.rs`).
        for connection in self.connections.values_mut() {
            connection.game_rules.set(&key, value.clone());
        }
        // Règles appliquées par la boucle du monde.
        match (key.as_str(), &value) {
            ("dodaylightcycle", crate::game_rules::GameRuleValue::Bool(on)) => {
                self.world_state.do_daylight_cycle = *on;
            }
            ("doweathercycle", crate::game_rules::GameRuleValue::Bool(on)) => {
                self.world_state.do_weather_cycle = *on;
            }
            _ => {}
        }

        // Broadcast GameRulesChanged contenant uniquement le rule mis à jour
        // (PMMP fait pareil — Network.php envoie un diff, pas le set complet),
        // sous son nom réseau en camelCase comme BDS.
        let network_name = self
            .server_state
            .game_rules
            .canonical_name(&key)
            .unwrap_or(&key)
            .to_string();
        let wire_rule = crate::game_rules::wire_rule(&network_name, &value);
        let payload = mc_rs_proto::packets::world::GameRulesChanged {
            rules: vec![wire_rule],
        }
        .encode();
        let addrs: Vec<SocketAddr> = self
            .connections
            .iter()
            .filter_map(|(addr, conn)| conn.is_in_game().then_some(*addr))
            .collect();
        for addr in addrs {
            self.send_compressed(addr, packet_id::GAME_RULES_CHANGED, &payload);
        }
        Ok(())
    }

    pub(super) fn reload_config(&mut self) -> Result<(), String> {
        let path = "server.toml";
        if !std::path::Path::new(path).exists() {
            return Err(format!("{path} absent"));
        }
        let (config, notes) = crate::config::ServerConfig::load(path);
        notes.flush();
        // shortcut: seuls le MOTD et le nombre de joueurs maximum changent à chaud ; port, monde, distance de vue et générateur demandent un redémarrage, à reprendre si l'un d'eux doit changer à chaud.
        self.server_state.server_motd = config.server.motd.clone();
        self.set_max_players(config.server.max_players);
        tracing::info!(
            "server.toml relu : motd « {} », {} joueurs maximum",
            config.server.motd,
            config.server.max_players
        );
        Ok(())
    }
}

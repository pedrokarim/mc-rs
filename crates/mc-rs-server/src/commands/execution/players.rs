//! Players: menus, dimension, spawn, saved state.

use super::*;

impl ExecutionContext<'_> {
    pub(super) fn online_player_names(&self) -> Vec<String> {
        let mut values = self
            .connections
            .values()
            .filter(|connection| connection.is_in_game())
            .filter_map(|connection| connection.display_name.clone())
            .collect::<Vec<_>>();
        values.sort();
        values.dedup();
        values
    }

    pub(super) fn save_player_state(&self, addr: SocketAddr) {
        if let Some(connection) = self.connections.get(&addr) {
            if let Some(ref key) = connection.save_key {
                let save = connection.save_data();
                let _ = player_data::save_player(
                    &crate::config::world_dir(&self.server_state.world_name),
                    key,
                    &save,
                );
            }
        }
    }

    pub(super) fn remove_player_from_world(
        &mut self,
        addr: SocketAddr,
        send_disconnect: Option<(DisconnectReason, String)>,
    ) {
        if let Some((reason, message)) = send_disconnect {
            if self.connections.contains_key(&addr) {
                let disconnect = Disconnect {
                    reason,
                    message: Some(message),
                }
                .encode();
                self.send_compressed(addr, packet_id::DISCONNECT, &disconnect);
            }
        }

        self.save_player_state(addr);

        // Entité et entrée de liste retirées chez les autres (`player/presence.rs`).
        crate::player::presence::on_leave(self.connections, self.raknet, addr);
        self.registry.remove(&addr);

        if let Some(conn) = self.connections.remove(&addr) {
            conn.leave_roster();
        }
        self.peers.remove(&addr);
    }

    pub(super) fn open_sender_menu(&mut self) {
        let Some(addr) = self.source_addr() else {
            self.send_feedback("Console cannot open the in-game menu.");
            return;
        };
        let Some(connection) = self.connections.get_mut(&addr) else {
            return;
        };
        // Hub Menu Forge s’il est exporté ; sinon l’ancien formulaire, gardé en repli.
        let batch = if crate::menu_forge::shared().serves_menu_command("hub") {
            match connection.open_menu_forge("hub") {
                Ok(batch) => batch,
                Err(error) => {
                    tracing::warn!("[menu-forge] {error} : ancien hub");
                    connection.build_hub_form_batch()
                }
            }
        } else {
            connection.build_hub_form_batch()
        };
        let prepared = connection.prepare_for_send(batch);
        self.raknet
            .send_to_session(&addr, prepared, Reliability::ReliableOrdered, true);
    }

    pub(super) fn open_sender_panel(&mut self, panel: &str) -> Result<(), String> {
        let Some(addr) = self.source_addr() else {
            return Err("Console cannot open the in-game menu.".into());
        };
        let Some(connection) = self.connections.get_mut(&addr) else {
            return Err("Sender connection not found.".into());
        };
        // `/menu legacy` : ancien hub ; sinon le menu Menu Forge du même nom s’il est exporté.
        let batch = if panel == menu::LEGACY_PANEL {
            connection.build_hub_form_batch()
        } else if crate::menu_forge::shared().serves_menu_command(panel) {
            connection.open_menu_forge(panel)?
        } else {
            connection
                .build_demo_panel_batch(panel)
                .ok_or_else(|| format!("Unknown panel: {panel}"))?
        };
        let prepared = connection.prepare_for_send(batch);
        self.raknet
            .send_to_session(&addr, prepared, Reliability::ReliableOrdered, true);
        Ok(())
    }

    pub(super) fn exec_origin(&self) -> super::super::ExecOrigin {
        let spawn = super::super::context::spawn_feet(self.world_spawn());
        match self.source {
            CommandSource::Player(addr) => {
                let Some(connection) = self.connections.get(&addr) else {
                    return super::super::ExecOrigin::console(
                        super::super::OriginKind::Console,
                        spawn,
                    );
                };
                super::super::ExecOrigin {
                    kind: super::super::OriginKind::Player(addr),
                    executor: Some(connection.entity_runtime_id),
                    executor_addr: Some(addr),
                    executor_is_player: true,
                    name: connection.display_name.clone().unwrap_or_default(),
                    position: super::super::context::feet_of_eyes(connection.position),
                    rotation: [connection.yaw, connection.pitch],
                    dimension: connection.current_dimension,
                    anchor_eyes: false,
                    eyes_anchor: crate::commands::context::PLAYER_EYES_ANCHOR,
                    // `@initiator` ne vise personne hors d'un dialogue de PNJ (relevé sur BDS).
                    initiator: None,
                    is_op: connection.is_op,
                    permission_level: u8::from(connection.is_op),
                }
            }
            CommandSource::Console => {
                super::super::ExecOrigin::console(super::super::OriginKind::Console, spawn)
            }
            CommandSource::Rcon => {
                super::super::ExecOrigin::console(super::super::OriginKind::Rcon, spawn)
            }
        }
    }

    pub(super) fn change_player_dimension(&mut self, addr: SocketAddr, dimension: i32) {
        if let Some(connection) = self.connections.get_mut(&addr) {
            let from = connection.current_dimension;
            let position = super::super::dimension::dimension_target_position(
                from,
                dimension,
                connection.position,
            );
            let packets = connection.change_dimension(dimension, position, true);
            self.registry.update_position(
                &addr,
                position,
                connection.pitch,
                connection.yaw,
                connection.head_yaw,
            );
            for packet in packets {
                self.send_prepared(addr, packet);
            }
        }
    }

    pub(super) fn set_player_spawn(
        &mut self,
        addr: SocketAddr,
        pos: [f32; 3],
    ) -> Result<(), String> {
        if let Some(connection) = self.connections.get_mut(&addr) {
            connection.spawn_position = pos;
            connection.has_personal_spawn = true;
            connection.spawn_dimension = connection.current_dimension;
            connection.spawn_anchor = None;
            // The packet carries the block of the feet, not of the eyes (BDS 1.26.70.3, commandes-rapide/spawnpoint).
            let block_pos = super::super::context::feet_of_eyes(pos).map(|c| c.floor() as i32);
            // Comme BDS : position du joueur, dimension courante, position de monde « absente »
            // (`i32::MIN` sur les trois axes).
            let packet = SetSpawnPosition {
                spawn_type: 0,
                position: block_pos,
                dimension: connection.current_dimension,
                spawn_position: [i32::MIN; 3],
            }
            .encode();
            self.send_compressed(addr, packet_id::SET_SPAWN_POSITION, &packet);
            Ok(())
        } else {
            Err("Player is offline.".to_string())
        }
    }
}

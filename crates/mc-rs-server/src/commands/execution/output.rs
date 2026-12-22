//! Replies and packets sent for a command.

use super::*;

impl ExecutionContext<'_> {
    /// Diffuse les changements de blocs mis de côté par `set_blocks`, aux joueurs du monde changé.
    pub fn flush_block_updates(&mut self) {
        let pending = std::mem::take(&mut self.pending_block_updates);
        if pending.is_empty() {
            return;
        }
        // Avec le changement du monde, au tick de jeu qui suit (`block::server::drain`) : BDS 1.26.70.3 envoie
        // l'UpdateBlock d'un `/setblock` après le CommandOutput, à la fin de son tick (suite `blocs-masse`).
        if let Ok(mut cache) = self.chunk_cache.lock() {
            cache.block_updates.effects.leading.extend(pending);
        }
    }

    /// Statistique `SlashCommand` d'une commande lancée par un joueur, envoyée par BDS 1.26.66.1 juste avant le
    /// CommandOutput, même quand `sendCommandFeedback` le supprime : nom canonique, réussites, clés des
    /// messages d'erreur jointes par « ; ». Rien si la commande ne s'est pas exécutée.
    pub fn send_slash_command_event(&mut self, addr: SocketAddr, cx: &super::super::CommandCx) {
        let Some(name) = &cx.command_name else {
            return;
        };
        let Some(actor_unique_id) = self.connections.get(&addr).map(|c| c.entity_unique_id) else {
            return;
        };
        let errors: Vec<&str> = cx
            .out
            .lines
            .iter()
            .filter(|l| !l.success)
            .map(|l| l.message.as_str())
            .collect();
        let event = mc_rs_proto::packets::telemetry::SlashCommandEvent {
            actor_unique_id,
            success_count: cx.out.success_count as i32,
            error_count: errors.len() as i32,
            command_name: name.clone(),
            error_list: errors.join(";"),
        };
        self.send_compressed(addr, packet_id::LEGACY_TELEMETRY_EVENT, &event.encode());
    }

    /// `sendCommandFeedback`.
    pub fn sends_feedback(&self) -> bool {
        !matches!(
            self.gamerule_get("sendcommandfeedback"),
            Some(crate::game_rules::GameRuleValue::Bool(false))
        )
    }

    /// Remet la réponse d'une commande à son origine : `CommandOutput` pour un joueur (origine de la
    /// requête renvoyée telle quelle, type `alloutput`, comme BDS), journal pour la console, tampon
    /// pour RCON. `feedback_before`: [`Self::sends_feedback`] when the command started, which sets the output type:
    /// the `/gamerule sendCommandFeedback true` that turns it back on is answered with `silent` (BDS 1.26.70.3,
    /// suite `commandes-gamerule`).
    pub fn deliver_output(
        &mut self,
        source: CommandSource,
        request: Option<&CommandOrigin>,
        out: super::super::CommandOutputBuffer,
        feedback_before: bool,
    ) {
        match source {
            CommandSource::Player(addr) => {
                if out.lines.is_empty() {
                    return;
                }
                if !self.sends_feedback() && !out.has_error() {
                    return;
                }
                let origin = request.cloned().unwrap_or_else(|| CommandOrigin {
                    player_unique_id: self
                        .connections
                        .get(&addr)
                        .map(|c| c.entity_unique_id)
                        .unwrap_or(0),
                    ..CommandOrigin::player()
                });
                let packet = mc_rs_proto::packets::commands::CommandOutput {
                    origin,
                    output_type: if feedback_before {
                        "alloutput"
                    } else {
                        "silent"
                    }
                    .to_string(),
                    success_count: out.success_count,
                    messages: out
                        .lines
                        .into_iter()
                        .map(
                            |line| mc_rs_proto::packets::commands::CommandOutputMessage {
                                message: line.message,
                                success: line.success,
                                parameters: line.params,
                            },
                        )
                        .collect(),
                    data_set: None,
                };
                self.send_compressed(addr, packet_id::COMMAND_OUTPUT, &packet.encode());
            }
            CommandSource::Console => {
                // `sendCommandFeedback` à faux : BDS 1.26.66.1 n'écrit plus les réponses réussies dans sa
                // console, même celle du `gamerule` qui vient de la couper (banc de parité,
                // `survie-regles/commandes-muettes`).
                let feedback = self.sends_feedback();
                for line in out.lines.into_iter().filter(|l| feedback || !l.success) {
                    let text = super::super::lang::render(&line.message, &line.params);
                    if line.success {
                        info!("{text}");
                    } else {
                        tracing::warn!("{text}");
                    }
                }
            }
            CommandSource::Rcon => {
                for line in out.lines {
                    self.rcon_output
                        .push(super::super::lang::render(&line.message, &line.params));
                }
            }
        }
    }

    /// Diffuse les changements du tableau des scores et le sauvegarde.
    pub fn flush_world_changes(&mut self) {
        self.flush_block_updates();
        for packet in self.server_state.scoreboard.take_packets() {
            self.broadcast_compressed(packet.id, &packet.payload);
        }
        let world_dir = crate::config::world_dir(&self.server_state.world_name);
        if let Err(error) = self.server_state.scoreboard.save_if_dirty(&world_dir) {
            tracing::warn!("scoreboard.json non écrit : {error}");
        }
    }

    pub(super) fn send_prepared(&mut self, addr: SocketAddr, packet: Vec<u8>) {
        if let Some(connection) = self.connections.get_mut(&addr) {
            let prepared = connection.prepare_for_send(packet);
            self.raknet
                .send_to_session(&addr, prepared, Reliability::ReliableOrdered, true);
        }
    }

    pub(super) fn send_compressed(&mut self, addr: SocketAddr, packet_id: u32, payload: &[u8]) {
        if let Some(connection) = self.connections.get_mut(&addr) {
            let packet = connection.encode_compressed_packet(packet_id, payload);
            let prepared = connection.prepare_for_send(packet);
            self.raknet
                .send_to_session(&addr, prepared, Reliability::ReliableOrdered, true);
        }
    }

    pub(super) fn broadcast_compressed(&mut self, packet_id: u32, payload: &[u8]) {
        let addrs = self
            .connections
            .iter()
            .filter_map(|(addr, connection)| connection.is_in_game().then_some(*addr))
            .collect::<Vec<_>>();

        for addr in addrs {
            self.send_compressed(addr, packet_id, payload);
        }
    }

    /// Envoie un paquet aux joueurs qui voient l'entité.
    pub(super) fn send_to_viewers(&mut self, unique_id: i64, packet_id: u32, payload: &[u8]) {
        let targets: Vec<SocketAddr> = self
            .connections
            .iter()
            .filter(|(_, c)| c.is_in_game() && c.visible_entities.contains(&unique_id))
            .map(|(addr, _)| *addr)
            .collect();
        for addr in targets {
            self.send_compressed(addr, packet_id, payload);
        }
    }

    pub(super) fn send_title(&mut self, addr: SocketAddr, action: TitlePacketAction) {
        let packet = match action {
            TitlePacketAction::Clear => SetTitle::simple(SetTitle::TYPE_CLEAR, ""),
            TitlePacketAction::Reset => SetTitle::simple(SetTitle::TYPE_RESET, ""),
            TitlePacketAction::Title(text) => SetTitle::simple(SetTitle::TYPE_TITLE, text),
            TitlePacketAction::Subtitle(text) => SetTitle::simple(SetTitle::TYPE_SUBTITLE, text),
            TitlePacketAction::Actionbar(text) => SetTitle::simple(SetTitle::TYPE_ACTIONBAR, text),
            TitlePacketAction::Times {
                fade_in,
                stay,
                fade_out,
            } => SetTitle::times(fade_in, stay, fade_out),
        }
        .encode();
        self.send_compressed(addr, packet_id::SET_TITLE, &packet);
    }
}

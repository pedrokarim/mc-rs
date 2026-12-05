use tracing::{info, warn};

use super::Connection;
use mc_rs_proto::io::ProtoReader;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::*;

impl Connection {
    pub(super) fn handle_text(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        let Ok(pkt) = Text::decode(reader) else {
            return Vec::new();
        };

        let player_name = self
            .display_name
            .clone()
            .unwrap_or_else(|| "Player".to_string());
        let xuid = self.xuid.clone().unwrap_or_default();

        // Check for commands (in case client sends via Text instead of CommandRequest)
        if pkt.message.starts_with('/') {
            self.pending_commands.push(pkt.message.into());
            return Vec::new();
        }

        info!("[CHAT] {}: {}", player_name, pkt.message);

        // PMMP `PlayerChatEvent` — cancellable, éditable par plugins.
        let mut chat_message = pkt.message.clone();
        let mut cancelled = false;
        if let Ok(mut ev_mgr) = self.events.lock() {
            let mut ev = crate::event::player::PlayerChatEvent {
                player_addr: self.addr,
                sender_name: player_name.clone(),
                message: pkt.message.clone(),
                format: format!("<{}> {}", player_name, pkt.message),
                cancelled: false,
            };
            ev_mgr.call(&mut ev);
            cancelled = ev.cancelled;
            chat_message = ev.message;
        }
        if cancelled {
            return Vec::new();
        }

        // À tous les joueurs, l'auteur compris et sans limite de distance (PMMP `Server::broadcastMessage`) ; BDS
        // 1.26.66.1 termine le nom de l'auteur par `§r` (harnais `survie-deux-joueurs/chat` de dev-docs/38-PARITE-BDS.md).
        let chat = Text::chat(&format!("{player_name}§r"), &chat_message, &xuid);
        self.player
            .out
            .requests
            .push(crate::player::WorldRequest::BroadcastText(chat));

        Vec::new()
    }

    pub(super) fn handle_command_request(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        let request = match mc_rs_proto::packets::commands::CommandRequest::decode(reader) {
            Ok(request) => request,
            Err(error) => {
                warn!("[{}] CommandRequest illisible : {error:?}", self.addr);
                return Vec::new();
            }
        };
        info!(
            "[{}] CommandRequest received: {}",
            self.addr, request.command_line
        );
        self.pending_commands.push(super::PendingCommand {
            line: request.command_line,
            origin: Some(request.origin),
        });
        Vec::new()
    }

    pub fn encode_system_message(&self, message: impl Into<String>) -> Vec<u8> {
        let msg = Text::system(&message.into());
        self.encode_compressed_packet(packet_id::TEXT, &msg)
    }

    pub(super) fn push_system_message(
        &self,
        responses: &mut Vec<Vec<u8>>,
        message: impl Into<String>,
    ) {
        responses.push(self.encode_system_message(message));
    }

    /// Téléporte le joueur ; `position` est celle des yeux, comme `self.position`.
    pub fn teleport_to(&mut self, position: [f32; 3]) -> Vec<Vec<u8>> {
        self.teleport_with_cause(position, true, MovePlayer::TELEPORT_CAUSE_UNKNOWN, 0)
    }

    /// Téléportation par `/tp`, relevée sur BDS 1.26.66.1 : position des yeux, cause « commande » (3), type
    /// d'acteur source 1. `OnGround` est l'état du joueur avant le saut, comme PMMP
    /// (`NetworkSession::syncMovement`) et BDS (vrai pour un joueur debout sur la plateforme). `feet` est la
    /// position des pieds donnée à la commande.
    pub fn teleport_by_command(&mut self, feet: [f32; 3]) -> Vec<Vec<u8>> {
        let eye = [feet[0], feet[1] + super::spawn::PLAYER_EYE_HEIGHT, feet[2]];
        let on_ground = self.on_ground;
        self.teleport_with_cause(eye, on_ground, MovePlayer::TELEPORT_CAUSE_COMMAND, 1)
    }

    pub(super) fn teleport_with_cause(
        &mut self,
        position: [f32; 3],
        on_ground: bool,
        cause: i32,
        source_actor_type: i32,
    ) -> Vec<Vec<u8>> {
        self.position = position;
        self.on_teleported(position);
        let move_pkt = MovePlayer {
            runtime_entity_id: self.entity_runtime_id,
            position: self.position,
            pitch: self.pitch,
            yaw: self.yaw,
            head_yaw: self.head_yaw,
            mode: MovePlayer::MODE_TELEPORT,
            on_ground,
            riding_runtime_id: 0,
            teleport_cause: cause,
            teleport_source_actor_type: source_actor_type,
            tick: self.tick,
        };
        vec![self.encode_compressed_packet(packet_id::MOVE_PLAYER, &move_pkt.encode())]
    }

    pub fn apply_gamemode_packets(&mut self, mode: i32) -> Vec<Vec<u8>> {
        self.apply_gamemode(mode)
    }

    /// Change the player's gamemode (PMMP syncGameMode flow).
    pub(super) fn apply_gamemode(&mut self, mode: i32) -> Vec<Vec<u8>> {
        self.gamemode = mode;
        let mut responses = Vec::new();

        // 1. SetPlayerGameType -- single VarInt32 (valeur protocole, le
        // spectateur interne 3 part en CREATIVE comme chez PMMP).
        let mut gt_writer = mc_rs_proto::io::ProtoWriter::with_capacity(4);
        gt_writer.write_var_i32(super::protocol_game_type(mode));
        responses.push(
            self.encode_compressed_packet(packet_id::SET_PLAYER_GAME_TYPE, gt_writer.as_bytes()),
        );

        // 2. UpdateAbilities -- per-gamemode. is_op est indépendant du gamemode
        // (PMMP NetworkSession::syncAbilities lit hasPermission(ROOT_OPERATOR)).
        let is_op = self.is_op;
        let abilities = match mode {
            1 => UpdateAbilities::default_creative(self.entity_runtime_id as i64, is_op),
            3 => UpdateAbilities::default_spectator(self.entity_runtime_id as i64, is_op),
            _ => UpdateAbilities::default_survival(self.entity_runtime_id as i64, is_op),
        };
        responses
            .push(self.encode_compressed_packet(packet_id::UPDATE_ABILITIES, &abilities.encode()));

        // 3. UpdateAdventureSettings
        let adventure = UpdateAdventureSettings::default_survival();
        responses.push(
            self.encode_compressed_packet(
                packet_id::UPDATE_ADVENTURE_SETTINGS,
                &adventure.encode(),
            ),
        );

        // 4. SetActorData -- update collision/silent flags for spectator
        let player_name = self.display_name.clone().unwrap_or_default();
        let actor_data = if mode == 3 {
            SetActorData::player_spectator(self.entity_runtime_id, &player_name)
        } else {
            SetActorData::player_in_game(self.entity_runtime_id, &player_name)
        };
        responses
            .push(self.encode_compressed_packet(packet_id::SET_ACTOR_DATA, &actor_data.encode()));

        // 5. Les autres joueurs perdent ou retrouvent son entité au prochain tick de jeu
        //    (`player/presence.rs` : un spectateur n'est montré à personne).

        info!(
            "[{}] Gamemode changed to {} for {}",
            self.addr,
            mode,
            self.display_name.as_deref().unwrap_or("Player")
        );

        responses
    }
}

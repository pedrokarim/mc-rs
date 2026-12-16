//! Demandes du client hors des gestes de jeu, mesurées sur BDS 1.26.70.3 (suite `paquets-du-client`) :
//! capacité de vol (`RequestAbility`), commande des réglages du monde (`SettingsCommand`), permissions d'un
//! joueur (`RequestPermissions`) et entité choisie (`ActorPickRequest`). Les deux dernières ont besoin des autres
//! joueurs ou des entités : elles attendent la boucle principale.

use mc_rs_proto::io::ProtoReader;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::requests::{
    AbilityValue, ActorPickRequest, Emote, RequestAbility, RequestPermissions, SettingsCommand,
};
use tracing::warn;

use super::{Connection, PendingCommand};

impl Connection {
    /// Demande de vol : BDS la suit, même en survie, et renvoie les capacités avec le vol à jour (harnais
    /// `capacite-demandee`). PMMP la refusait sans `allowFlight`. Les autres capacités ne sont pas demandées par
    /// le client vanilla et restent ignorées, comme chez PMMP.
    pub(super) fn handle_request_ability(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        let Ok(request) = RequestAbility::decode(reader) else {
            return Vec::new();
        };
        let (RequestAbility::FLYING, AbilityValue::Bool(flying)) = (request.ability, request.value)
        else {
            return Vec::new();
        };
        self.player.flying = flying;
        let abilities = self.abilities(self.gamemode).encode();
        vec![self.encode_compressed_packet(packet_id::UPDATE_ABILITIES, &abilities)]
    }

    /// Réglage du monde changé dans l'écran du client : la commande part comme si le joueur l'avait tapée, sortie
    /// tue si le client le demande (harnais `commande-de-reglage` : BDS ne renvoie que GameRulesChanged).
    pub(super) fn handle_settings_command(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        match SettingsCommand::decode(reader) {
            Ok(command) => self.pending_commands.push(PendingCommand {
                line: command.command_line,
                origin: None,
                quiet: command.suppress_output,
            }),
            Err(error) => warn!("[{}] SettingsCommand illisible : {error:?}", self.addr),
        }
        Vec::new()
    }

    /// Permissions changées depuis l'écran des joueurs : appliquées par la boucle principale, qui connaît le
    /// joueur visé.
    pub(super) fn handle_request_permissions(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        if let Ok(request) = RequestPermissions::decode(reader) {
            self.pending_permission_requests.push(request);
        }
        Vec::new()
    }

    /// Entité choisie : son type est cherché par la boucle principale, qui connaît les entités.
    pub(super) fn handle_actor_pick_request(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        if let Ok(request) = ActorPickRequest::decode(reader) {
            self.pending_actor_pick = Some(request.actor_unique_id);
        }
        Vec::new()
    }

    /// Emote : BDS 1.26.70.3 la relaie aux autres joueurs, drapeau « côté serveur » seul, et ne renvoie rien à
    /// celui qui l'a lancée (harnais `paquets-du-client/emote`).
    pub(super) fn handle_emote(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        if let Ok(emote) = Emote::decode(reader) {
            self.pending_emote = Some(Emote {
                actor_runtime_id: self.entity_runtime_id,
                flags: Emote::FLAG_SERVER_SIDE,
                ..emote
            });
        }
        Vec::new()
    }

    pub fn take_emote(&mut self) -> Option<Emote> {
        self.pending_emote.take()
    }

    pub fn take_permission_requests(&mut self) -> Vec<RequestPermissions> {
        std::mem::take(&mut self.pending_permission_requests)
    }

    pub fn take_actor_pick(&mut self) -> Option<i64> {
        self.pending_actor_pick.take()
    }
}

/// Commande de console qui applique une demande de permissions d'un opérateur : opérateur (2) ou membre (1),
/// comme `op` et `deop` (harnais `permissions-demandees` : membre demandé, BDS retire les commandes d'opérateur et
/// la téléportation).
// shortcut: niveaux visiteur (0) et personnalisé (3) ignorés, et la persistance du niveau par BDS n'est pas
// relevée ; à mesurer avec un deuxième joueur visé et un redémarrage
pub fn permission_command(level: i32, target_name: &str) -> Option<String> {
    match level {
        2 => Some(format!("op \"{target_name}\"")),
        1 => Some(format!("deop \"{target_name}\"")),
        _ => None,
    }
}

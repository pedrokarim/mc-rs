//! CommandRequest (C→S, 0x4D) et CommandOutput (S→C, 0x4F), protocole 2225.
//!
//! Formats : schémas Mojang `CommandRequestPacketPayload.json`, `CommandOriginData.json`,
//! `CommandOutput.json`, `CommandOutputMessage.json` (tag v1.26.66) ; gophertunnel
//! `protocol/command.go` (`CommandOriginData`, `CommandOutputMessage.Marshal`) et
//! `packet/command_output.go`. Depuis le passage à « Cereal », les énumérations du type d'origine et du type
//! de sortie circulent sous forme de chaîne (`"player"`, `"alloutput"`). Relevé sur BDS 1.26.66.1 : chaque
//! commande d'un joueur reçoit un CommandOutput de type `alloutput`, avec l'origine de la requête renvoyée
//! telle quelle.

use crate::io::reader::ProtoReadError;
use crate::io::{ProtoReader, ProtoWriter};

/// Origine d'une commande, renvoyée à l'identique dans la réponse.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandOrigin {
    /// Nom du type d'origine (`"player"`, `"devconsole"`, `"automationplayer"`…).
    pub origin: String,
    /// UUID de l'exécution, octets tels qu'ils sont sur le réseau.
    pub uuid_wire: [u8; 16],
    pub request_id: String,
    pub player_unique_id: i64,
}

impl CommandOrigin {
    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let origin = r.read_string()?;
        let raw = r.read_raw(16)?;
        let mut uuid_wire = [0u8; 16];
        uuid_wire.copy_from_slice(&raw);
        Ok(Self {
            origin,
            uuid_wire,
            request_id: r.read_string()?,
            player_unique_id: r.read_i64_le()?,
        })
    }

    pub fn encode(&self, w: &mut ProtoWriter) {
        w.write_string(&self.origin);
        w.write_raw(&self.uuid_wire);
        w.write_string(&self.request_id);
        w.write_i64_le(self.player_unique_id);
    }
}

/// CommandRequest : ligne de commande, origine, commande interne, version du système de commandes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandRequest {
    pub command: String,
    pub origin: CommandOrigin,
    pub internal: bool,
    pub version: String,
}

impl CommandRequest {
    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        Ok(Self {
            command: r.read_string()?,
            origin: CommandOrigin::decode(r)?,
            internal: r.read_bool()?,
            version: r.read_string()?,
        })
    }
}

/// Un message de sortie : clé de traduction (ou texte brut) et ses paramètres.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutputMessage {
    pub message_id: String,
    pub success: bool,
    pub parameters: Vec<String>,
}

/// CommandOutput, type de sortie `alloutput` (celui de BDS pour une commande de joueur).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub origin: CommandOrigin,
    pub success_count: u32,
    pub messages: Vec<CommandOutputMessage>,
}

impl CommandOutput {
    pub const OUTPUT_TYPE_ALL: &'static str = "alloutput";

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(64);
        self.origin.encode(&mut w);
        w.write_string(Self::OUTPUT_TYPE_ALL);
        w.write_u32_le(self.success_count);
        w.write_var_u32(self.messages.len() as u32);
        for message in &self.messages {
            w.write_string(&message.message_id);
            w.write_bool(message.success);
            w.write_var_u32(message.parameters.len() as u32);
            for parameter in &message.parameters {
                w.write_string(parameter);
            }
        }
        w.write_bool(false); // pas de « Data Set »
        w.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin() -> CommandOrigin {
        CommandOrigin {
            origin: "player".into(),
            uuid_wire: [7; 16],
            request_id: String::new(),
            player_unique_id: 0,
        }
    }

    #[test]
    fn command_request_decodes_cereal_origin() {
        let mut w = ProtoWriter::new();
        w.write_string("/time set 1000");
        origin().encode(&mut w);
        w.write_bool(false);
        w.write_string("latest");
        let bytes = w.into_bytes();
        let mut r = ProtoReader::new(&bytes);
        let request = CommandRequest::decode(&mut r).unwrap();
        assert_eq!(request.command, "/time set 1000");
        assert_eq!(request.origin, origin());
        assert_eq!(request.version, "latest");
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn command_output_layout() {
        let bytes = CommandOutput {
            origin: origin(),
            success_count: 1,
            messages: vec![CommandOutputMessage {
                message_id: "commands.weather.rain".into(),
                success: true,
                parameters: vec!["a".into()],
            }],
        }
        .encode();
        let mut expected = vec![6];
        expected.extend_from_slice(b"player");
        expected.extend_from_slice(&[7; 16]);
        expected.push(0); // request id vide
        expected.extend_from_slice(&0i64.to_le_bytes());
        expected.push(9);
        expected.extend_from_slice(b"alloutput");
        expected.extend_from_slice(&1u32.to_le_bytes());
        expected.push(1);
        expected.push(21);
        expected.extend_from_slice(b"commands.weather.rain");
        expected.push(1);
        expected.extend_from_slice(&[1, 1, b'a']);
        expected.push(0);
        assert_eq!(bytes, expected);
    }
}

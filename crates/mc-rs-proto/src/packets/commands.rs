//! Paquets des commandes : `AvailableCommands` (0x4C), `CommandRequest` (0x4D), `CommandOutput`
//! (0x4F) et `UpdateSoftEnum` (0x72).
//!
//! Formats du protocole 2225, vérifiés sur gophertunnel (`minecraft/protocol/packet/available_commands.go`,
//! `command_request.go`, `command_output.go`, `update_soft_enum.go`, `minecraft/protocol/command.go`) et
//! sur une capture de BDS 1.26.66.1. Depuis le protocole « Cereal », les énumérations du protocole
//! (origine, niveau de permission, type de sortie) s'écrivent sous forme de chaînes.

use crate::io::{ProtoReadError, ProtoReader, ProtoWriter};

/// Origine d'une commande (`CommandOriginData`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandOrigin {
    /// `player`, `commandblock`, `devconsole`, `automationplayer`, `executecontext`…
    pub origin: String,
    /// Les 16 octets tels que reçus (renvoyés à l'identique dans la réponse).
    pub uuid: [u8; 16],
    pub request_id: String,
    pub player_unique_id: i64,
}

impl CommandOrigin {
    pub fn player() -> Self {
        Self {
            origin: "player".into(),
            ..Self::default()
        }
    }

    pub fn read(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let origin = r.read_string()?;
        let raw = r.read_raw(16)?;
        let mut uuid = [0u8; 16];
        uuid.copy_from_slice(&raw);
        let request_id = r.read_string()?;
        let player_unique_id = r.read_i64_le()?;
        Ok(Self {
            origin,
            uuid,
            request_id,
            player_unique_id,
        })
    }

    pub fn write(&self, w: &mut ProtoWriter) {
        w.write_string(&self.origin);
        w.write_raw(&self.uuid);
        w.write_string(&self.request_id);
        w.write_i64_le(self.player_unique_id);
    }
}

/// `CommandRequest` (client → serveur).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandRequest {
    pub command_line: String,
    pub origin: CommandOrigin,
    pub internal: bool,
    pub version: String,
}

impl CommandRequest {
    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let command_line = r.read_string()?;
        let origin = CommandOrigin::read(r)?;
        let internal = r.read_bool()?;
        let version = r.read_string()?;
        Ok(Self {
            command_line,
            origin,
            internal,
            version,
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::new();
        w.write_string(&self.command_line);
        self.origin.write(&mut w);
        w.write_bool(self.internal);
        w.write_string(&self.version);
        w.into_bytes()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutputMessage {
    pub message: String,
    pub success: bool,
    pub parameters: Vec<String>,
}

/// `CommandOutput` (serveur → client). BDS répond à une commande de joueur avec le type
/// `alloutput`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub origin: CommandOrigin,
    /// `none`, `lastoutput`, `silent`, `alloutput`, `dataset`.
    pub output_type: String,
    pub success_count: u32,
    pub messages: Vec<CommandOutputMessage>,
    pub data_set: Option<String>,
}

impl CommandOutput {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::new();
        self.origin.write(&mut w);
        w.write_string(&self.output_type);
        w.write_u32_le(self.success_count);
        w.write_var_u32(self.messages.len() as u32);
        for m in &self.messages {
            w.write_string(&m.message);
            w.write_bool(m.success);
            w.write_var_u32(m.parameters.len() as u32);
            for p in &m.parameters {
                w.write_string(p);
            }
            // « Raw Message » (2259) : rawtext JSON optionnel qui remplace la clé et ses
            // paramètres, absent (schéma `CommandOutputMessage.json`, CloudburstProtocol
            // `CommandOutputSerializer_v2259`).
            w.write_bool(false);
        }
        match &self.data_set {
            Some(data) => {
                w.write_bool(true);
                w.write_string(data);
            }
            None => w.write_bool(false),
        }
        w.into_bytes()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableCommandsEnum {
    pub name: String,
    pub value_indices: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableCommandsChained {
    pub name: String,
    /// (indice de valeur, type).
    pub values: Vec<(u32, u32)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableCommandsParameter {
    pub name: String,
    pub type_info: u32,
    pub optional: bool,
    pub options: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableCommandsOverload {
    pub chaining: bool,
    pub parameters: Vec<AvailableCommandsParameter>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableCommandsEntry {
    pub name: String,
    pub description: String,
    pub flags: u16,
    /// 0 `any`, 1 `gamedirectors`, 2 `admin`, 3 `host`, 4 `owner`, 5 `internal`.
    pub permission_level: u8,
    /// `None` : pas d'alias (0xFFFFFFFF).
    pub aliases_offset: Option<u32>,
    pub chained_subcommand_offsets: Vec<u32>,
    pub overloads: Vec<AvailableCommandsOverload>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableCommandsSoftEnum {
    pub name: String,
    pub values: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableCommandsConstraint {
    pub enum_value_index: u32,
    pub enum_index: u32,
    pub constraints: Vec<u8>,
}

/// `AvailableCommands` (serveur → client), tables et indices tels quels.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AvailableCommandsPacket {
    pub enum_values: Vec<String>,
    pub chained_subcommand_values: Vec<String>,
    pub suffixes: Vec<String>,
    pub enums: Vec<AvailableCommandsEnum>,
    pub chained_subcommands: Vec<AvailableCommandsChained>,
    pub commands: Vec<AvailableCommandsEntry>,
    pub soft_enums: Vec<AvailableCommandsSoftEnum>,
    pub constraints: Vec<AvailableCommandsConstraint>,
}

const PERMISSION_LEVELS: [&str; 6] = ["any", "gamedirectors", "admin", "host", "owner", "internal"];

fn write_strings(w: &mut ProtoWriter, values: &[String]) {
    w.write_var_u32(values.len() as u32);
    for v in values {
        w.write_string(v);
    }
}

impl AvailableCommandsPacket {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(64 * 1024);
        write_strings(&mut w, &self.enum_values);
        write_strings(&mut w, &self.chained_subcommand_values);
        write_strings(&mut w, &self.suffixes);
        w.write_var_u32(self.enums.len() as u32);
        for e in &self.enums {
            w.write_string(&e.name);
            w.write_var_u32(e.value_indices.len() as u32);
            for &i in &e.value_indices {
                w.write_u32_le(i);
            }
        }
        w.write_var_u32(self.chained_subcommands.len() as u32);
        for c in &self.chained_subcommands {
            w.write_string(&c.name);
            w.write_var_u32(c.values.len() as u32);
            for &(index, value) in &c.values {
                w.write_var_u32(index);
                w.write_var_u32(value);
            }
        }
        w.write_var_u32(self.commands.len() as u32);
        for c in &self.commands {
            w.write_string(&c.name);
            w.write_string(&c.description);
            w.write_u16_le(c.flags);
            let level = PERMISSION_LEVELS
                .get(c.permission_level as usize)
                .copied()
                .unwrap_or("any");
            w.write_string(level);
            w.write_u32_le(c.aliases_offset.unwrap_or(u32::MAX));
            w.write_var_u32(c.chained_subcommand_offsets.len() as u32);
            for &o in &c.chained_subcommand_offsets {
                w.write_u32_le(o);
            }
            w.write_var_u32(c.overloads.len() as u32);
            for o in &c.overloads {
                w.write_bool(o.chaining);
                w.write_var_u32(o.parameters.len() as u32);
                for p in &o.parameters {
                    w.write_string(&p.name);
                    w.write_u32_le(p.type_info);
                    w.write_bool(p.optional);
                    w.write_u8(p.options);
                }
            }
        }
        w.write_var_u32(self.soft_enums.len() as u32);
        for e in &self.soft_enums {
            w.write_string(&e.name);
            write_strings(&mut w, &e.values);
        }
        w.write_var_u32(self.constraints.len() as u32);
        for c in &self.constraints {
            w.write_u32_le(c.enum_value_index);
            w.write_u32_le(c.enum_index);
            w.write_byte_array(&c.constraints);
        }
        w.into_bytes()
    }
}

/// `UpdateSoftEnum` : action 0 ajout, 1 retrait, 2 remplacement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateSoftEnum {
    pub name: String,
    pub values: Vec<String>,
    pub action: u8,
}

impl UpdateSoftEnum {
    pub const ADD: u8 = 0;
    pub const REMOVE: u8 = 1;
    pub const SET: u8 = 2;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::new();
        w.write_string(&self.name);
        write_strings(&mut w, &self.values);
        w.write_u8(self.action);
        w.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_request_round_trip() {
        let req = CommandRequest {
            command_line: "/tp @s ~ ~ ~".into(),
            origin: CommandOrigin {
                origin: "player".into(),
                uuid: [7; 16],
                request_id: "r".into(),
                player_unique_id: -3,
            },
            internal: false,
            version: "latest".into(),
        };
        let bytes = req.encode();
        let back = CommandRequest::decode(&mut ProtoReader::new(&bytes)).unwrap();
        assert_eq!(back, req);
    }

    #[test]
    fn command_output_layout() {
        let out = CommandOutput {
            origin: CommandOrigin::player(),
            output_type: "alloutput".into(),
            success_count: 1,
            messages: vec![CommandOutputMessage {
                message: "commands.time.set".into(),
                success: true,
                parameters: vec!["1000".into()],
            }],
            data_set: None,
        };
        let bytes = out.encode();
        let mut r = ProtoReader::new(&bytes);
        assert_eq!(r.read_string().unwrap(), "player");
        r.read_raw(16).unwrap();
        assert_eq!(r.read_string().unwrap(), "");
        assert_eq!(r.read_i64_le().unwrap(), 0);
        assert_eq!(r.read_string().unwrap(), "alloutput");
        assert_eq!(r.read_u32_le().unwrap(), 1);
        assert_eq!(r.read_var_u32().unwrap(), 1);
        assert_eq!(r.read_string().unwrap(), "commands.time.set");
        assert!(r.read_bool().unwrap());
        assert_eq!(r.read_var_u32().unwrap(), 1);
        assert_eq!(r.read_string().unwrap(), "1000");
        assert!(!r.read_bool().unwrap(), "message brut absent (2259)");
        assert!(!r.read_bool().unwrap());
        assert_eq!(r.remaining(), 0);
    }
}

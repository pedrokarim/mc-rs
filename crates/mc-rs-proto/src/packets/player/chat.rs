//! Text, Transfer and SetTitle.

use super::*;

// ── Text (Bi-directional, 0x09) ──
// Protocol 924 format (from PMMP TextPacket.php):
//   needsTranslation(bool) + category(u8) + type(u8) + [conditional] + xuid + platformChatId + filteredMessage(optional)
// Categories: 0=MESSAGE_ONLY, 1=AUTHORED_MESSAGE, 2=MESSAGE_WITH_PARAMS

pub struct Text {
    pub text_type: u8,
    pub needs_translation: bool,
    pub source_name: String,
    pub message: String,
    pub xuid: String,
    pub platform_chat_id: String,
}

impl Text {
    /// Decode a Text packet from the client.
    pub fn decode(reader: &mut ProtoReader) -> Result<Self, crate::io::reader::ProtoReadError> {
        let needs_translation = reader.read_bool()?;
        let _category = reader.read_u8()?; // category byte (protocol 924)
        let text_type = reader.read_u8()?;

        let (source_name, message) = match text_type {
            1 | 7 | 8 => {
                // CHAT, WHISPER, ANNOUNCEMENT — category=1 (authored) → source + message
                let source = reader.read_string()?;
                let msg = reader.read_string()?;
                (source, msg)
            }
            0 | 5 | 6 | 10 => {
                // RAW, TIP, SYSTEM, JSON — category=0 (message_only) → message only
                let msg = reader.read_string()?;
                (String::new(), msg)
            }
            2..=4 => {
                // TRANSLATION, POPUP, JUKEBOX — category=2 (with_params) → message + params
                let msg = reader.read_string()?;
                let count = reader.read_var_u32()?;
                for _ in 0..count {
                    let _ = reader.read_string()?;
                }
                // « Queue? » (2259), après les paramètres (schéma `MessageAndParams.json`).
                let _queue = reader.read_bool()?;
                (String::new(), msg)
            }
            _ => {
                let msg = reader.read_string()?;
                (String::new(), msg)
            }
        };

        let xuid = reader.read_string().unwrap_or_default();
        let platform_chat_id = reader.read_string().unwrap_or_default();
        // filteredMessage (optional) — skip
        let _ = reader.read_bool(); // has_filtered
                                    // if has_filtered, read string — but we skip

        Ok(Self {
            text_type,
            needs_translation,
            source_name,
            message,
            xuid,
            platform_chat_id,
        })
    }

    /// Encode a chat message to broadcast (category=1 AUTHORED_MESSAGE).
    pub fn chat(source: &str, message: &str, xuid: &str) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(128);
        w.write_bool(false); // needsTranslation
        w.write_u8(1); // category = AUTHORED_MESSAGE
        w.write_u8(1); // type = CHAT
        w.write_string(source);
        w.write_string(message);
        w.write_string(xuid); // xboxUserId
        w.write_string(""); // platformChatId
        w.write_bool(false); // filteredMessage = None
        w.into_bytes()
    }

    /// Encode a system/raw message (category=0 MESSAGE_ONLY).
    pub fn system(message: &str) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(64);
        w.write_bool(false); // needsTranslation
        w.write_u8(0); // category = MESSAGE_ONLY
        w.write_u8(0); // type = RAW
        w.write_string(message);
        w.write_string(""); // xboxUserId
        w.write_string(""); // platformChatId
        w.write_bool(false); // filteredMessage = None
        w.into_bytes()
    }

    /// Encode a JSON_WHISPER message (type 10) carrying a Bedrock rawtext JSON
    /// string — utilisé par /tellraw. Le client parse le JSON et rend le rawtext
    /// array (text/translate/with/score/selector).
    pub fn json(json: &str) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(json.len() + 32);
        w.write_bool(false); // needsTranslation
        w.write_u8(0); // category = MESSAGE_ONLY
        w.write_u8(10); // type = JSON_WHISPER (PMMP TextPacket::TYPE_JSON_WHISPER)
        w.write_string(json);
        w.write_string(""); // xboxUserId
        w.write_string(""); // platformChatId
        w.write_bool(false); // filteredMessage = None
        w.into_bytes()
    }
}

// ── Transfer (S→C, 0x55) ──

pub struct Transfer {
    pub address: String,
    pub port: u16,
    pub reload_world: bool,
}

impl Transfer {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(64);
        w.write_string(&self.address);
        w.write_u16_le(self.port);
        w.write_bool(self.reload_world);
        // Protocole 2168 : GatheringsConfiguration optionnelle, absente
        // (gophertunnel `transfer.go`, CloudburstProtocol `TransferSerializer_v2168`).
        w.write_bool(false);
        // Protocole 2259 : réglages de l'écran de chargement du transfert
        // (`TransferPlayerUIOptions`), optionnels, absents (CloudburstProtocol
        // `TransferSerializer_v2259`).
        w.write_bool(false);
        w.into_bytes()
    }
}

// ── SetTitle (S→C, 0x58) ──

pub struct SetTitle {
    pub action_type: i32,
    pub text: String,
    pub fade_in_time: i32,
    pub stay_time: i32,
    pub fade_out_time: i32,
    pub xuid: String,
    pub platform_online_id: String,
    pub filtered_text: String,
}

impl SetTitle {
    pub const TYPE_CLEAR: i32 = 0;
    pub const TYPE_RESET: i32 = 1;
    pub const TYPE_TITLE: i32 = 2;
    pub const TYPE_SUBTITLE: i32 = 3;
    pub const TYPE_ACTIONBAR: i32 = 4;
    pub const TYPE_TIMES: i32 = 5;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(96);
        w.write_var_i32(self.action_type);
        w.write_string(&self.text);
        w.write_var_i32(self.fade_in_time);
        w.write_var_i32(self.stay_time);
        w.write_var_i32(self.fade_out_time);
        w.write_string(&self.xuid);
        w.write_string(&self.platform_online_id);
        w.write_string(&self.filtered_text);
        w.into_bytes()
    }

    pub fn simple(action_type: i32, text: impl Into<String>) -> Self {
        Self {
            action_type,
            text: text.into(),
            fade_in_time: 0,
            stay_time: 0,
            fade_out_time: 0,
            xuid: String::new(),
            platform_online_id: String::new(),
            filtered_text: String::new(),
        }
    }

    pub fn times(fade_in_time: i32, stay_time: i32, fade_out_time: i32) -> Self {
        Self {
            action_type: Self::TYPE_TIMES,
            text: String::new(),
            fade_in_time,
            stay_time,
            fade_out_time,
            xuid: String::new(),
            platform_online_id: String::new(),
            filtered_text: String::new(),
        }
    }
}

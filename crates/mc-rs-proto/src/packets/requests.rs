//! Demandes du client hors des gestes de jeu : choix d'un bloc ou d'une entité (« pick »), capacité,
//! permissions, commande des réglages, emote, et la case de barre que le serveur sélectionne (`PlayerHotbar`).
//!
//! Formats : schémas Mojang 1.26.70 (`BlockPickRequestPacketPayload.json`, `BlockPos.json` : trois VarInt
//! signés), gophertunnel (`block_pick_request.go`, `actor_pick_request.go`, `request_ability.go`,
//! `settings_command.go`, `request_permissions.go`, `player_hot_bar.go`) et PMMP (paquets du même nom ; PMMP lit
//! y en VarInt non signé dans `BlockPickRequest`, le schéma Mojang et gophertunnel en VarInt signé).

use crate::io::{ProtoReadError, ProtoReader, ProtoWriter};

/// `BlockPickRequest` (C→S, 34) : le joueur choisit le bloc visé (bouton du milieu).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockPickRequest {
    pub position: [i32; 3],
    /// Avec les données de la tuile (Ctrl + clic en créatif).
    pub with_data: bool,
    /// « Max Slots » chez Mojang, case de barre chez gophertunnel ; ni PMMP ni BDS ne s'en servent.
    pub hotbar_slot: u8,
}

impl BlockPickRequest {
    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let position = [r.read_var_i32()?, r.read_var_i32()?, r.read_var_i32()?];
        Ok(Self {
            position,
            with_data: r.read_bool()?,
            hotbar_slot: r.read_u8()?,
        })
    }
}

/// `ActorPickRequest` (C→S, 35) : le joueur choisit l'entité visée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorPickRequest {
    pub actor_unique_id: i64,
    pub hotbar_slot: u8,
    pub with_data: bool,
}

impl ActorPickRequest {
    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        Ok(Self {
            actor_unique_id: r.read_i64_le()?,
            hotbar_slot: r.read_u8()?,
            with_data: r.read_bool()?,
        })
    }
}

/// Valeur d'une capacité demandée : booléen ou réel selon l'octet de type (1, 2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AbilityValue {
    Bool(bool),
    Float(f32),
}

/// `RequestAbility` (C→S, 184) : le client demande à changer une capacité (voler, vitesse de vol).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RequestAbility {
    /// Indice de la capacité (`AbilitiesIndex` : 9 voler, 13 vitesse de vol…).
    pub ability: i32,
    pub value: AbilityValue,
}

impl RequestAbility {
    /// Indice de la capacité « en vol » (gophertunnel `AbilityFlying`, PMMP `ABILITY_FLYING`).
    pub const FLYING: i32 = 9;

    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let ability = r.read_var_i32()?;
        let kind = r.read_u8()?;
        let bool_value = r.read_bool()?;
        let float_value = r.read_f32_le()?;
        let value = match kind {
            1 => AbilityValue::Bool(bool_value),
            2 => AbilityValue::Float(float_value),
            other => {
                return Err(ProtoReadError::InvalidValue {
                    what: "type de valeur de capacité",
                    value: other.into(),
                })
            }
        };
        Ok(Self { ability, value })
    }
}

/// `SettingsCommand` (C→S, 140) : commande lancée par un réglage du monde dans l'écran du client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsCommand {
    pub command_line: String,
    pub suppress_output: bool,
}

impl SettingsCommand {
    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        Ok(Self {
            command_line: r.read_string()?,
            suppress_output: r.read_bool()?,
        })
    }
}

/// `Emote` (138, dans les deux sens) : le client demande une emote, le serveur la relaie aux autres joueurs
/// (schéma Mojang `EmotePacketPayload.json`, gophertunnel `emote.go`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Emote {
    pub actor_runtime_id: u64,
    pub emote_id: String,
    pub length_ticks: u32,
    pub xuid: String,
    pub platform_id: String,
    pub flags: u8,
}

impl Emote {
    /// Drapeau d'une emote relayée par le serveur (gophertunnel `EmoteFlagServerSide`).
    pub const FLAG_SERVER_SIDE: u8 = 1;

    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        Ok(Self {
            actor_runtime_id: r.read_var_u64()?,
            emote_id: r.read_string()?,
            length_ticks: r.read_var_u32()?,
            xuid: r.read_string()?,
            platform_id: r.read_string()?,
            flags: r.read_u8()?,
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::new();
        w.write_var_u64(self.actor_runtime_id);
        w.write_string(&self.emote_id);
        w.write_var_u32(self.length_ticks);
        w.write_string(&self.xuid);
        w.write_string(&self.platform_id);
        w.write_u8(self.flags);
        w.into_bytes()
    }
}

/// `RequestPermissions` (C→S, 185) : un opérateur change le niveau et les permissions d'un joueur (écran des
/// joueurs du menu pause).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestPermissions {
    pub target_unique_id: i64,
    /// `PlayerPermissionLevel` : 0 visiteur, 1 membre, 2 opérateur, 3 personnalisé.
    pub permission_level: i32,
    /// Drapeaux `RequestPermissions` : 1 construire, 2 miner, 4 portes, 8 conteneurs, 16 attaquer les joueurs,
    /// 32 attaquer les mobs, 64 commandes d'opérateur, 128 se téléporter.
    pub requested: u16,
}

impl RequestPermissions {
    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        Ok(Self {
            target_unique_id: r.read_i64_le()?,
            permission_level: r.read_var_i32()?,
            requested: r.read_u16_le()?,
        })
    }
}

/// `GuiDataPickItem` (S→C, 54) : nom de l'objet choisi, affiché au-dessus de la barre (schéma Mojang
/// `GuiDataPickItemPacketPayload.json`, gophertunnel `gui_data_pick_item.go`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuiDataPickItem {
    /// Clé de traduction du nom (`tile.stone.stone.name`).
    pub item_name: String,
    pub item_effects: String,
    pub slot: i32,
}

impl GuiDataPickItem {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::new();
        w.write_string(&self.item_name);
        w.write_string(&self.item_effects);
        w.write_i32_le(self.slot);
        w.into_bytes()
    }
}

/// `PlayerHotbar` (S→C, 48) : case de la barre que le serveur sélectionne chez le client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerHotbar {
    pub selected_slot: u32,
    pub window_id: u8,
    pub select: bool,
}

impl PlayerHotbar {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(4);
        w.write_var_u32(self.selected_slot);
        w.write_u8(self.window_id);
        w.write_bool(self.select);
        w.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_pick_request_reads_signed_position() {
        let mut w = ProtoWriter::with_capacity(8);
        w.write_var_i32(2);
        w.write_var_i32(-60);
        w.write_var_i32(-3);
        w.write_bool(true);
        w.write_u8(0);
        let bytes = w.into_bytes();
        let request = BlockPickRequest::decode(&mut ProtoReader::new(&bytes)).unwrap();
        assert_eq!(request.position, [2, -60, -3]);
        assert!(request.with_data);
    }

    #[test]
    fn request_ability_reads_bool_and_float() {
        let mut w = ProtoWriter::with_capacity(8);
        w.write_var_i32(RequestAbility::FLYING);
        w.write_u8(1);
        w.write_bool(true);
        w.write_f32_le(0.0);
        let bytes = w.into_bytes();
        let request = RequestAbility::decode(&mut ProtoReader::new(&bytes)).unwrap();
        assert_eq!(request.value, AbilityValue::Bool(true));
    }

    #[test]
    fn player_hotbar_matches_bds_bytes() {
        // Relevé de BDS 1.26.70.3 à la connexion : case 0, fenêtre 0, sélection.
        let bytes = PlayerHotbar {
            selected_slot: 0,
            window_id: 0,
            select: true,
        }
        .encode();
        assert_eq!(bytes, [0x00, 0x00, 0x01]);
    }
}

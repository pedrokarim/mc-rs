/// MOTD configuration for the server list.
///
/// Réponse au ping relevée sur BDS 1.26.66.1 (`transport=raknet`) ; BDS 1.26.70.3 n'a plus de réglage de
/// transport et ne répond plus au ping RakNet (essai du 2026-12-09, ports 19132, 19160 et 19162) :
/// `MCPE;Dedicated Server;2225;1.26.66;0;10;<guid>;<monde>;Survival;1;19132;19133;0;1;0;`.
/// Après le mode de jeu (CloudburstProtocol `BedrockPong`) : `1` quand le serveur n'est pas réservé
/// à la Nintendo Switch, puis les ports IPv4 et IPv6. Les trois champs suivants (`0;1;0`) sont
/// recopiés de BDS : aucune référence n'en donne le sens (Cloudburst les range dans `extras`).
#[derive(Debug, Clone)]
pub struct Motd {
    pub name: String,
    pub protocol_version: u32,
    pub version_string: String,
    pub online_players: u32,
    pub max_players: u32,
    pub server_guid: i64,
    pub world_name: String,
    pub gamemode: String,
    pub port_v4: u16,
    pub port_v6: u16,
}

impl Motd {
    pub fn to_string_payload(&self) -> String {
        format!(
            "MCPE;{};{};{};{};{};{};{};{};1;{};{};0;1;0;",
            self.name,
            self.protocol_version,
            self.version_string,
            self.online_players,
            self.max_players,
            // BDS et CloudburstProtocol écrivent le GUID non signé.
            self.server_guid as u64,
            self.world_name,
            self.gamemode,
            self.port_v4,
            self.port_v6,
        )
    }

    /// Mode de jeu en nombre (`gameType` de la signalisation NetherNet : 0 survie, 1 créatif,
    /// 2 aventure, 6 spectateur, valeurs de l'énumération `GameType` de Mojang).
    pub fn game_type(&self) -> i32 {
        match self.gamemode.as_str() {
            "Survival" => 0,
            "Creative" => 1,
            "Adventure" => 2,
            "Spectator" => 6,
            _ => 0,
        }
    }
}

impl Default for Motd {
    fn default() -> Self {
        Self {
            name: "MC-RS Server".to_string(),
            protocol_version: 2259,
            version_string: "1.26.70".to_string(),
            online_players: 0,
            max_players: 20,
            server_guid: 0,
            world_name: "world".to_string(),
            gamemode: "Survival".to_string(),
            port_v4: 19132,
            port_v6: 19133,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_motd_format() {
        let motd = Motd {
            name: "Dedicated Server".to_string(),
            protocol_version: 2259,
            version_string: "1.26.70".to_string(),
            online_players: 0,
            max_players: 10,
            server_guid: -2,
            world_name: "Bedrock level".to_string(),
            gamemode: "Survival".to_string(),
            port_v4: 19132,
            port_v6: 19133,
        };
        assert_eq!(
            motd.to_string_payload(),
            "MCPE;Dedicated Server;2259;1.26.70;0;10;18446744073709551614;Bedrock level;Survival;1;19132;19133;0;1;0;"
        );
    }
}

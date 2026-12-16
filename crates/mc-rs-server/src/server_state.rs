use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use tracing::{info, warn};

use crate::{config::ServerConfig, level_dat::LevelData};

pub const STATE_FILE: &str = "server-state.json";

/// Liste d'autorisation telle que les connexions la lisent au `Login` : `None` quand elle est coupée. Le
/// serveur la republie à chaque enregistrement de l'état (`ServerState::save`) et à chaque relecture.
#[derive(Debug, Default)]
pub struct AllowListGate(std::sync::RwLock<Option<BTreeSet<String>>>);

impl AllowListGate {
    /// Vrai si la liste est active et que `name` n'y est pas.
    pub fn refuses(&self, name: &str) -> bool {
        self.0.read().is_ok_and(|list| {
            list.as_ref()
                .is_some_and(|names| !names.contains(&normalize_name(name)))
        })
    }

    fn publish(&self, state: &PersistentServerState) {
        if let Ok(mut list) = self.0.write() {
            *list = state.whitelist_enabled.then(|| state.whitelist.clone());
        }
    }
}
const SERVER_STATE_FILE: &str = STATE_FILE;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PersistentServerState {
    #[serde(default)]
    pub ops: BTreeSet<String>,
    #[serde(default)]
    pub banned_names: BTreeSet<String>,
    #[serde(default)]
    pub banned_ips: BTreeSet<String>,
    #[serde(default)]
    pub whitelist_enabled: bool,
    #[serde(default)]
    pub whitelist: BTreeSet<String>,
    /// Ancien spawn du monde, commun à tous les mondes : lu seulement pour le signaler, le spawn est désormais
    /// dans le `level.dat.json` de chaque monde.
    #[serde(default, rename = "world_spawn", skip_serializing)]
    pub legacy_world_spawn: Option<[f32; 3]>,
    pub default_gamemode: Option<i32>,
    /// Ancienne difficulté globale : ignorée et retirée à la prochaine sauvegarde. Comme BDS avec
    /// `server.properties`, `server.toml` fixe la difficulté à chaque démarrage.
    #[serde(default, rename = "difficulty", skip_serializing)]
    pub legacy_difficulty: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct ServerState {
    pub persistent: PersistentServerState,
    pub auto_save_enabled: bool,
    pub server_motd: String,
    pub world_name: String,
    pub world_seed: u64,
    /// Spawn du monde chargé (`level.dat.json`), fixé par `/setworldspawn`.
    pub world_spawn: Option<[f32; 3]>,
    difficulty: i32,
    pub max_players: u32,
    /// Liste d'autorisation partagée avec les connexions.
    pub allowlist_gate: std::sync::Arc<AllowListGate>,
    /// Authentification Xbox exigée (`[server] online_mode`) ; sans elle, la liste d'autorisation ne s'active pas.
    pub online_mode: bool,
    /// Permission par défaut d'opérateur (`[server] default_permission_level = "operator"`).
    pub default_operator: bool,
    /// Commandes de triche permises (`[gameplay] allow_cheats`).
    pub allow_cheats: bool,

    /// Places du serveur (`max_players` et joueurs placés), partagées avec les connexions.
    pub slots: std::sync::Arc<crate::player_slots::PlayerSlots>,
    /// Tableau des scores du monde (`worlds/<monde>/scoreboard.json`).
    pub scoreboard: crate::scoreboard::Scoreboard,
    /// État des commandes : fonctions, programmations, zones chargées, permissions d'entrée.
    pub command_state: crate::commands::CommandState,
    /// Game rules — défauts vanilla (PMMP `GameRule.php`). Mutables via
    /// /gamerule + broadcast `GameRulesChanged` aux clients.
    pub game_rules: crate::game_rules::GameRules,
}

impl PersistentServerState {
    pub fn load() -> Self {
        match fs::read_to_string(SERVER_STATE_FILE) {
            Ok(contents) => match Self::parse(&contents) {
                Ok(state) => {
                    info!("Loaded persistent server state from {}", SERVER_STATE_FILE);
                    state
                }
                Err(error) => {
                    warn!(
                        "Failed to parse {}: {}. Using defaults.",
                        SERVER_STATE_FILE, error
                    );
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        }
    }

    /// Lit l'état écrit dans `server-state.json`. Les noms des opérateurs, des bannis et de la liste blanche
    /// sont comparés sans tenir compte de la casse, y compris ceux écrits à la main dans le fichier, comme PMMP
    /// (`Server::isOp` → `Config::exists($name, true)`, qui passe toutes les clés en minuscules) : ils sont
    /// normalisés ici, à la lecture.
    fn parse(contents: &str) -> serde_json::Result<Self> {
        let mut state: Self = serde_json::from_str(contents)?;
        for names in [
            &mut state.ops,
            &mut state.banned_names,
            &mut state.whitelist,
        ] {
            *names = names.iter().map(|name| normalize_name(name)).collect();
        }
        Ok(state)
    }
}

impl ServerState {
    pub fn load(config: &ServerConfig, world_seed: u64, level: Option<&LevelData>) -> Self {
        let persistent = PersistentServerState::load();
        if let Some(spawn) = persistent.legacy_world_spawn {
            warn!(
                "world_spawn {:?} de {} ignoré : le spawn est désormais propre à chaque monde \
                 (worlds/<monde>/level.dat.json, champ world_spawn) ; le refixer avec /setworldspawn.",
                spawn, SERVER_STATE_FILE
            );
        }

        let world_dir = config.world_dir();
        let max_players = config.server.max_players;
        // BDS 1.26.66.1 écrit la difficulté dans level.dat mais repart de server.properties à chaque
        // démarrage (relevé : `Difficulty=0` à l'arrêt, `2` au démarrage suivant avec `normal`).
        let difficulty = config.gameplay.difficulty_id();
        let allowlist_gate = std::sync::Arc::new(AllowListGate::default());
        allowlist_gate.publish(&persistent);
        Self {
            persistent,
            auto_save_enabled: true,
            server_motd: config.server.motd.clone(),
            world_name: config.world.name.clone(),
            world_seed,
            world_spawn: level.and_then(|data| data.world_spawn),
            difficulty,
            max_players,
            allowlist_gate,
            online_mode: config.server.online_mode,
            default_operator: config.server.default_operator(),
            allow_cheats: config.gameplay.allow_cheats,
            slots: std::sync::Arc::new(crate::player_slots::PlayerSlots::new(max_players)),
            scoreboard: crate::scoreboard::Scoreboard::load(&world_dir),
            command_state: crate::commands::CommandState::load(&world_dir),
            game_rules: crate::game_rules::GameRules::vanilla_defaults(),
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.allowlist_gate.publish(&self.persistent);
        let json = serde_json::to_string_pretty(&self.persistent)?;
        fs::write(SERVER_STATE_FILE, json)?;
        Ok(())
    }

    pub fn effective_default_gamemode(&self, fallback: i32) -> i32 {
        self.persistent.default_gamemode.unwrap_or(fallback)
    }

    pub fn effective_difficulty(&self) -> i32 {
        self.difficulty
    }

    pub fn set_difficulty(&mut self, difficulty: i32) {
        self.difficulty = difficulty;
        let world_dir = crate::config::world_dir(&self.world_name);
        if let Err(error) = LevelData::save_difficulty(&world_dir, difficulty) {
            warn!(
                "Difficulté du monde non enregistrée dans {} : {error}",
                world_dir.display()
            );
        }
    }

    /// Change une règle de jeu et l'écrit tout de suite dans `level.dat.json`, comme la difficulté.
    pub fn set_game_rule(&mut self, name: &str, value: crate::game_rules::GameRuleValue) {
        self.game_rules.set(name, value);
        let world_dir = crate::config::world_dir(&self.world_name);
        if let Err(error) = LevelData::save_game_rules(&world_dir, &self.game_rules) {
            warn!(
                "Règles de jeu non enregistrées dans {} : {error}",
                world_dir.display()
            );
        }
    }

    /// Relit la partie persistante dans `server-state.json` et republie la liste d'autorisation.
    pub fn reload_persistent(&mut self) {
        self.persistent = PersistentServerState::load();
        self.allowlist_gate.publish(&self.persistent);
    }

    pub fn is_op(&self, name: &str) -> bool {
        self.persistent.ops.contains(&normalize_name(name))
    }

    /// Statut d'opérateur d'un joueur qui entre : dans la liste des opérateurs, ou opérateur par la permission
    /// par défaut du serveur.
    // shortcut: un `deop` d'un joueur opérateur par défaut ne vaut que jusqu'à sa déconnexion (BDS le garde dans
    // permissions.json), à faire avec les niveaux de permission des joueurs
    pub fn joins_as_op(&self, name: &str) -> bool {
        self.default_operator || self.is_op(name)
    }

    pub fn set_op(&mut self, name: &str, value: bool) {
        let key = normalize_name(name);
        if value {
            self.persistent.ops.insert(key);
        } else {
            self.persistent.ops.remove(&key);
        }
    }

    pub fn is_name_banned(&self, name: &str) -> bool {
        self.persistent.banned_names.contains(&normalize_name(name))
    }

    pub fn set_name_ban(&mut self, name: &str, value: bool) {
        let key = normalize_name(name);
        if value {
            self.persistent.banned_names.insert(key);
        } else {
            self.persistent.banned_names.remove(&key);
        }
    }

    pub fn is_ip_banned(&self, ip: &str) -> bool {
        self.persistent.banned_ips.contains(ip)
    }

    pub fn set_ip_ban(&mut self, ip: &str, value: bool) {
        if value {
            self.persistent.banned_ips.insert(ip.to_string());
        } else {
            self.persistent.banned_ips.remove(ip);
        }
    }

    pub fn whitelist_contains(&self, name: &str) -> bool {
        self.persistent.whitelist.contains(&normalize_name(name))
    }

    pub fn set_whitelist_entry(&mut self, name: &str, value: bool) {
        let key = normalize_name(name);
        if value {
            self.persistent.whitelist.insert(key);
        } else {
            self.persistent.whitelist.remove(&key);
        }
    }
}

pub fn normalize_name(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La liste d'autorisation ne refuse personne quand elle est coupée, et refuse les absents quand elle est
    /// active, sans tenir compte de la casse.
    #[test]
    fn allowlist_gate_refuses_absent_players_when_enabled() {
        let gate = AllowListGate::default();
        let mut state = PersistentServerState::default();
        state.whitelist.insert(normalize_name("Steve"));
        gate.publish(&state);
        assert!(!gate.refuses("Intrus"));
        state.whitelist_enabled = true;
        gate.publish(&state);
        assert!(gate.refuses("Intrus"));
        assert!(!gate.refuses("STEVE"));
    }

    /// Un nom écrit avec des majuscules dans le fichier est reconnu, quelle que soit la casse du joueur.
    #[test]
    fn names_from_file_are_case_insensitive() {
        let state = PersistentServerState::parse(
            r#"{"ops": ["Bench01"], "banned_names": [" Griefer "], "whitelist": ["Steve"]}"#,
        )
        .unwrap();
        assert!(state.ops.contains(&normalize_name("BENCH01")));
        assert!(state.banned_names.contains(&normalize_name("griefer")));
        assert!(state.whitelist.contains(&normalize_name("steve")));
    }
}

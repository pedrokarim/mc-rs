use serde::Deserialize;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::info;

/// Default server.toml content with comments explaining each option.
const DEFAULT_CONFIG_TOML: &str = r#"# ══════════════════════════════════════════════════
#         MC-RS Server Configuration
# ══════════════════════════════════════════════════

[server]
# Message affiché dans la liste des serveurs
motd = "MC-RS Server"

# Sous-titre du serveur (deuxième ligne dans la liste)
sub_motd = "Powered by Rust"

# Port UDP d'écoute
port = 19132

# Nombre maximum de joueurs simultanés. Au-delà, le joueur est refusé comme sur BDS
# (« Le serveur est plein »), et le ping de la liste des serveurs affiche le compte.
max_players = 20

# Authentification Xbox Live : true vérifie le jeton de chaque joueur auprès des services
# de Minecraft (accès HTTPS sortant nécessaire) et refuse les joueurs non connectés à Xbox Live,
# comme BDS (online-mode, activé par défaut chez lui) ; false accepte tout le monde.
online_mode = false

# Permission d'un joueur absent de la liste des opérateurs (default-player-permission-level de BDS) :
# "member" (défaut, comme BDS) ou "operator".
default_permission_level = "member"

# Distance de vue maximale en chunks (2-32)
# Le client peut demander moins, mais jamais plus
view_distance = 16

# Intervalle de tick serveur en millisecondes (10 = 100 TPS)
tick_rate = 10

# Chunks ticked around each player (tick-distance of BDS, 4 to 12), within the view distance.
tick_distance = 4

# Chat of the players (chat-restriction of BDS): "none", "dropped" (messages sent to nobody) or "disabled"
# (the client also hides the chat of players who are not operators).
chat_restriction = "none"

# Clients told to ignore other players when interacting with the world (disable-player-interaction of BDS).
disable_player_interaction = false

# Custom skins replaced by an empty skin (disable-custom-skins of BDS).
disable_custom_skins = false

# Smallest payload, in bytes, the client compresses (compression-threshold of BDS, 0 to 65535).
compression_threshold = 1

[world]
# Nom du dossier monde (stocké dans worlds/<name>/)
name = "world"

# Générateur de terrain : "noise" (terrain de BDS, density functions de 1.18+),
# "normal" (ancien générateur Simplex) ou "flat". À choisir avant de créer le monde.
generator = "noise"

# Seed du monde (0 = aléatoire). Même seed = même terrain.
seed = 0

# Threads de chargement et de génération des chunks (0 = automatique : cœurs moins deux, au moins un)
generation_threads = 0

# Chunks sent as BDS does: each column without its sub-chunks, which the client then requests
# (SubChunkRequest). Off: every column is sent whole in its LevelChunk.
sub_chunk_requests = true

# Packs de comportement du monde (dossiers). Leurs règles d'apparition (spawn_rules/*.json) remplacent celles
# du jeu de même identifiant.
# behavior_packs = ["../behavior_packs/mon_pack"]

[gameplay]
# Mode de jeu par défaut : "survival", "creative", "adventure", "spectator"
# (survie, comme BDS et PocketMine-MP ; une valeur inconnue donne aussi la survie)
gamemode = "survival"

# Difficulté : "peaceful", "easy", "normal", "hard"
difficulty = "normal"

# Commandes de triche permises (allow-cheats de BDS, désactivé par défaut chez lui). Sans elles, le joueur
# n'a que les commandes que BDS ne compte pas comme triches (/list, /me, /tell, /op, /kick…).
allow_cheats = true

# Les trois clés suivantes donnent les règles de jeu d'un monde neuf. Ensuite, comme chez BDS, les
# règles sont gardées dans le monde (worlds/<monde>/level.dat.json) et se changent par /gamerule.

# Activer le PvP entre joueurs : règle pvp
pvp = true

# Activer le cycle jour/nuit (journées de 20 minutes) : règle doDaylightCycle
do_daylight_cycle = true

# Activer les changements de météo (pluie, orage) : règle doWeatherCycle
do_weather_cycle = false

[movement]
# Server-authoritative movement: the server corrects the position the client predicts
# (CorrectPlayerMovePrediction), as BDS does. Each case can be switched off here.

# After a teleport, correct the client input still sent from the old position.
correct_teleports = true

# After a change of dimension, correct the first client input that does not start
# from the arrival point. Off: the server places the player with a MovePlayer.
correct_dimension_changes = true

# Lying down in a bed and standing up: the server places the player by a correction.
# Off: the client lies down by itself, and the server stands it up with a MovePlayer.
correct_beds = true

# Knockback: the server follows the player's body from the knockback it sends, and corrects
# the client when it strays, as BDS does. Off: the client moves itself.
correct_knockback = true

# Distance in blocks between the client's position and the server's beyond which the server
# corrects (player-position-acceptance-threshold of BDS, 0.5 by default).
acceptance_threshold = 0.5

# Boats: the server moves the boat its rider drives (paddles, turns, water drag) and corrects
# the client when its boat strays, as BDS does. Off: the server follows the boat the client
# predicts. Off by default until the montures suite of the parity bench passes.
simulate_boats = false

# Players on foot: the server moves the player from its inputs (keys, jump, gravity, collisions)
# and corrects the client when it strays, as BDS does. Off: the server takes the position the
# client gives. Off by default until every case of walking is measured against BDS.
simulate_players = false

[logging]
# Dossier où sont écrits les fichiers de log
directory = "logs"

# Politique de rotation : "daily" (nouveau fichier par jour), "hourly",
# "minutely" (debug), ou "never" (un seul fichier, jamais recyclé).
rotation = "daily"

# Nombre maximum d'archives à conserver (0 = illimité).
# Les plus anciennes sont supprimées automatiquement au-delà.
max_files = 14

# Niveau par défaut (format env_logger : "info", "debug,mc_rs_raknet=trace", ...).
# La variable d'environnement RUST_LOG prend toujours le dessus si elle est définie.
level = "info,mc_rs_raknet=debug"

# Écrire les logs sur stdout (console)
stdout = true

# Écrire les logs dans le fichier `<directory>/server.<DATE>.log`
file = true

# Colorer les logs stdout avec ANSI (désactiver si le terminal ne gère pas)
ansi = true

[console]
# Console du terminal :
#   "auto" : interactive quand le serveur tourne dans un terminal, ligne par ligne sinon
#   "interactive" : logo, zone de saisie avec complétion, barre d'état
#   "plain" : lignes de journal et lecture de l'entrée, comme une console classique
# La ligne de commande l'emporte : --console=plain, --console=interactive.
mode = "auto"

# Logo et informations du serveur au démarrage de la console interactive (--no-banner pour l'enlever)
banner = true

# Historique des commandes tapées dans la console, relu au démarrage
history_file = "console_history.txt"

[webui]
# Panel web d'administration (http://<bind>/). Créer un admin au premier boot
# via la page /setup si la DB est vide.
#
# ATTENTION : exposer ce panel sur un réseau non-loopback sans TLS = gros risque
# de sécurité (token + mot de passe transitent en clair). Pour exposer hors
# localhost : mettre derrière un reverse proxy (nginx/caddy) avec HTTPS, OU
# activer la section [webui.tls] ci-dessous.
enabled = false

# Adresse IP + port d'écoute (par défaut loopback uniquement)
bind = "127.0.0.1:8080"

# URL de connexion base de données :
#   "sqlite://webui.db"     — SQLite local (défaut, zéro setup)
#   "postgres://user:pass@host/db"   — nécessite feature 'postgres'
#   "mongodb://host:27017/webui"     — nécessite feature 'mongodb'
database_url = "sqlite://webui.db"

# Durée de vie des sessions JWT (heures)
session_duration_hours = 24

[webui.tls]
# HTTPS pour le panel (recommandé dès que bind != 127.0.0.1)
enabled = false
cert_path = ""
key_path = ""

[rcon]
# RCON Source-format : console distante TCP (compatible mcrcon, BungeeCord, etc.).
# ATTENTION : ne pas exposer sans firewall — auth = mot de passe en clair.
enabled = false
address = "127.0.0.1"
port = 25575
password = ""

[query]
# Query GameSpy 4 (UDP) : état public du serveur (motd, joueurs, version), lu par
# les outils tiers (GameTracker, sites de listes de serveurs). Lecture seule.
enabled = false

# 0 : répondre sur le port du jeu ([server] port), comme PocketMine-MP. Un autre
# port ouvre un socket à part, sur `address`.
port = 0
address = "0.0.0.0"

[plugins]
# Dossier des plugins. Leurs données vont dans plugin_data/, à côté de ce fichier.
directory = "plugins"

[resource_pack]
# Dossier des resource packs (sous-dossiers et fichiers .mcpack).
directory = "resource_packs"

# Si `true`, le client doit accepter le pack pour pouvoir jouer
# (recommandé quand le pack fournit des overrides UI structurels
# comme `server_form.json` — Bedrock les applique alors en priorité).
# Si `false`, le client peut télécharger le pack mais Bedrock peut
# silencieusement ignorer les overrides UI qu'il juge incertains.
must_accept = true

[menu_forge]
# Menus dessinés avec le studio Menu Forge : le studio (« Exporter pour
# Bedrock ») écrit dans ce dossier un pack Bedrock (pack/, servi avec les
# autres packs) et la logique des menus (runtime.json). Voir
# dev-docs/32-MENU-FORGE.md.
enabled = true
directory = "menu_forge/export"

# /menu ouvre les menus Menu Forge quand ils existent ; sinon, et avec
# `false`, les anciens formulaires (`/menu legacy` les rouvre toujours).
menu_command = true

[nethernet]
# Transport du client Bedrock 1.26.6x, servi à côté de RakNet : signalisation
# HTTP sur le port TCP de [server] port, puis WebRTC. Sans lui, ce client ne
# peut pas se connecter (écran « Terracotta »).
enabled = true

# Port UDP des connexions WebRTC ; 0 = un port éphémère par connexion.
udp_port = 0

# Joueurs hors du réseau local, derrière un NAT : adresse publique annoncée et
# port public redirigé vers udp_port (udp_port doit alors être fixé).
# public_ip = "203.0.113.10"
public_port = 0

# Clé d'opérateur ES384, créée au premier démarrage. La changer fait reposer
# la question de confiance à tous les joueurs.
key_file = "nethernet_identity_key.pem"

# Réponse à la découverte du réseau local (port UDP 7551, onglet des parties
# en réseau local), au format de BDS 1.26.70 (enable-lan-visibility). Désactivée :
# un client qui choisit le serveur dans cette liste se connecte par la
# signalisation LAN, que mc-rs ne sert pas encore.
lan_visibility = false
lan_discovery_port = 7551
"#;

#[derive(Debug, Deserialize)]
pub struct ServerConfig {
    #[serde(default = "default_server")]
    pub server: ServerSection,
    #[serde(default)]
    pub world: WorldSection,
    #[serde(default)]
    pub gameplay: GameplaySection,
    #[serde(default)]
    pub movement: MovementSection,
    #[serde(default)]
    pub logging: LoggingSection,
    #[serde(default)]
    pub console: ConsoleSection,
    /// Section `[webui]` — panel d'administration web optionnel.
    #[serde(default)]
    pub webui: mc_rs_webui::WebUiConfig,
    #[serde(default)]
    pub rcon: RconSection,
    #[serde(default)]
    pub query: QuerySection,
    #[serde(default)]
    pub plugins: PluginsSection,
    #[serde(default)]
    pub resource_pack: ResourcePackSection,
    #[serde(default)]
    pub menu_forge: MenuForgeSection,
    #[serde(default)]
    pub nethernet: NetherNetSection,
}

/// Section `[nethernet]` : transport WebRTC servi à côté de RakNet (crate `mc-rs-nethernet`).
#[derive(Debug, Clone, Deserialize)]
pub struct NetherNetSection {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Port UDP partagé par les connexions WebRTC ; `0` : un port éphémère par connexion.
    #[serde(default)]
    pub udp_port: u16,
    /// Port public qu'un NAT redirige vers `udp_port` (BDS : `server-udp-ports=<public>:<local>`) ;
    /// `0` : le même que `udp_port` si `public_ip` est donnée, sinon pas d'adresse publique et les
    /// candidats annoncés sont ceux de l'hôte.
    #[serde(default)]
    pub public_port: u16,
    /// Adresse IP publique annoncée à la place de celles de l'hôte
    /// (BDS : `server-udp-ports=<IP>:<public>:<local>`).
    #[serde(default)]
    pub public_ip: Option<IpAddr>,
    #[serde(default = "default_nethernet_key_file")]
    pub key_file: String,
    #[serde(default = "default_nethernet_domain")]
    pub domain: String,
    /// Réponse à la découverte LAN NetherNet (BDS : `enable-lan-visibility`, vrai par défaut).
    // shortcut: faux par défaut tant que la signalisation LAN (messages sur le port 7551, type de
    // connexion 4 annoncé par BDS) n'est pas servie ; à passer à vrai quand elle le sera.
    #[serde(default)]
    pub lan_visibility: bool,
    /// Port UDP de la découverte ; le jeu n'en connaît pas d'autre que 7551 (un autre port ne sert
    /// qu'au banc de parité, où BDS tient déjà 7551).
    #[serde(default = "default_lan_discovery_port")]
    pub lan_discovery_port: u16,
}

fn default_lan_discovery_port() -> u16 {
    mc_rs_nethernet::discovery::DEFAULT_PORT
}

fn default_nethernet_key_file() -> String {
    "nethernet_identity_key.pem".to_string()
}

fn default_nethernet_domain() -> String {
    "self".to_string()
}

impl Default for NetherNetSection {
    fn default() -> Self {
        Self {
            enabled: true,
            udp_port: 0,
            public_port: 0,
            public_ip: None,
            key_file: default_nethernet_key_file(),
            domain: default_nethernet_domain(),
            lan_visibility: false,
            lan_discovery_port: default_lan_discovery_port(),
        }
    }
}

/// Section `[plugins]`. Les données des plugins restent dans `plugin_data/`, dans le dossier d'exécution.
#[derive(Debug, Clone, Deserialize)]
pub struct PluginsSection {
    #[serde(default = "default_plugins_directory")]
    pub directory: String,
}

fn default_plugins_directory() -> String {
    "plugins".to_string()
}

impl Default for PluginsSection {
    fn default() -> Self {
        Self {
            directory: default_plugins_directory(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ResourcePackSection {
    /// Dossier des resource packs (sous-dossiers et fichiers `.mcpack`).
    #[serde(default = "default_resource_pack_directory")]
    pub directory: String,
    /// Si `true`, le client doit accepter le pack pour pouvoir jouer
    /// (Bedrock applique alors les overrides UI structurels en priorité).
    /// Si `false`, le pack reste optionnel — le client peut DL le pack mais
    /// Bedrock ignorera silencieusement les overrides UI qu'il juge incertains.
    #[serde(default = "default_pack_must_accept")]
    pub must_accept: bool,
}

fn default_pack_must_accept() -> bool {
    true
}

fn default_resource_pack_directory() -> String {
    "resource_packs".to_string()
}

impl Default for ResourcePackSection {
    fn default() -> Self {
        Self {
            directory: default_resource_pack_directory(),
            must_accept: default_pack_must_accept(),
        }
    }
}

/// Section `[menu_forge]` : menus exportés par le studio Menu Forge
/// (`runtime.json` et `pack/` dans `directory`), voir `dev-docs/32-MENU-FORGE.md`.
#[derive(Debug, Clone, Deserialize)]
pub struct MenuForgeSection {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_menu_forge_directory")]
    pub directory: String,
    /// `/menu` ouvre les menus Menu Forge quand ils existent (sinon, anciens formulaires).
    #[serde(default = "default_true")]
    pub menu_command: bool,
}

fn default_menu_forge_directory() -> String {
    "menu_forge/export".to_string()
}

impl Default for MenuForgeSection {
    fn default() -> Self {
        Self {
            enabled: true,
            directory: default_menu_forge_directory(),
            menu_command: true,
        }
    }
}

impl MenuForgeSection {
    pub fn settings(&self) -> crate::menu_forge::MenuForgeSettings {
        crate::menu_forge::MenuForgeSettings {
            enabled: self.enabled,
            directory: std::path::PathBuf::from(&self.directory),
            menu_command: self.menu_command,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct RconSection {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_rcon_address")]
    pub address: String,
    #[serde(default = "default_rcon_port")]
    pub port: u16,
    #[serde(default)]
    pub password: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct QuerySection {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_query_address")]
    pub address: String,
    #[serde(default = "default_query_port")]
    pub port: u16,
}

fn default_rcon_address() -> String {
    "127.0.0.1".to_string()
}
fn default_rcon_port() -> u16 {
    25575
}
fn default_query_address() -> String {
    "0.0.0.0".to_string()
}
/// 0 : le port du jeu, comme PocketMine-MP (Query passe par le socket RakNet).
fn default_query_port() -> u16 {
    0
}

impl Default for RconSection {
    fn default() -> Self {
        Self {
            enabled: false,
            address: default_rcon_address(),
            port: default_rcon_port(),
            password: String::new(),
        }
    }
}

impl Default for QuerySection {
    fn default() -> Self {
        Self {
            enabled: false,
            address: default_query_address(),
            port: default_query_port(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoggingSection {
    #[serde(default = "default_log_dir")]
    pub directory: String,
    #[serde(default = "default_log_rotation")]
    pub rotation: String,
    #[serde(default = "default_log_max_files")]
    pub max_files: usize,
    #[serde(default = "default_log_level")]
    pub level: String,
    #[serde(default = "default_true")]
    pub stdout: bool,
    #[serde(default = "default_true")]
    pub file: bool,
    #[serde(default = "default_true")]
    pub ansi: bool,
}

/// Section `[console]` : console du terminal (crate `mc-rs-console`).
#[derive(Debug, Clone, Deserialize)]
pub struct ConsoleSection {
    /// `auto`, `interactive` ou `plain`.
    #[serde(default = "default_console_mode")]
    pub mode: String,
    #[serde(default = "default_true")]
    pub banner: bool,
    #[serde(default = "default_console_history")]
    pub history_file: String,
}

fn default_console_mode() -> String {
    "auto".to_string()
}

fn default_console_history() -> String {
    "console_history.txt".to_string()
}

impl Default for ConsoleSection {
    fn default() -> Self {
        Self {
            mode: default_console_mode(),
            banner: true,
            history_file: default_console_history(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ServerSection {
    #[serde(default = "default_motd")]
    pub motd: String,
    #[serde(default = "default_sub_motd")]
    pub sub_motd: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_max_players")]
    pub max_players: u32,
    #[serde(default)]
    pub online_mode: bool,
    /// Permission d'un joueur absent de la liste des opérateurs : `member` ou `operator`.
    #[serde(default = "default_permission_level")]
    pub default_permission_level: String,
    #[serde(default = "default_view_distance")]
    pub view_distance: i32,
    #[serde(default = "default_tick_rate")]
    pub tick_rate: u64,
    /// `tick-distance` of BDS: chunks ticked around each player, 4 to 12.
    #[serde(default = "default_tick_distance")]
    pub tick_distance: i32,
    /// `chat-restriction` of BDS: `none`, `dropped` or `disabled`.
    #[serde(default = "default_chat_restriction")]
    pub chat_restriction: String,
    /// `disable-player-interaction` of BDS, announced by StartGame.
    #[serde(default)]
    pub disable_player_interaction: bool,
    /// `disable-custom-skins` of BDS: custom skins replaced by an empty skin.
    #[serde(default)]
    pub disable_custom_skins: bool,
    /// `compression-threshold` of BDS, announced by NetworkSettings.
    #[serde(default = "default_compression_threshold")]
    pub compression_threshold: u16,
}

#[derive(Debug, Deserialize)]
pub struct WorldSection {
    #[serde(default = "default_world_name")]
    pub name: String,
    #[serde(default = "default_generator")]
    pub generator: String,
    #[serde(default)]
    pub seed: i64,
    /// Threads de chargement et de génération des chunks ; 0 : automatique.
    #[serde(default)]
    pub generation_threads: usize,
    /// Columns sent without their sub-chunks, which the client requests (`SubChunkRequest`), as BDS does.
    #[serde(default = "default_true")]
    pub sub_chunk_requests: bool,
    /// Packs de comportement du monde (dossiers, relatifs au dossier d'exécution). Leurs règles d'apparition
    /// (`spawn_rules/*.json`) remplacent celles du jeu de même identifiant, comme un pack appliqué au monde de BDS.
    #[serde(default)]
    pub behavior_packs: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct GameplaySection {
    #[serde(default = "default_gamemode")]
    pub gamemode: String,
    #[serde(default = "default_difficulty")]
    pub difficulty: String,
    /// Commandes de triche permises (`allow-cheats` de BDS).
    #[serde(default = "default_true")]
    pub allow_cheats: bool,
    #[serde(default = "default_true")]
    pub pvp: bool,
    #[serde(default = "default_true")]
    pub do_daylight_cycle: bool,
    #[serde(default)]
    pub do_weather_cycle: bool,
}

/// `[movement]`: server-authoritative movement corrections (`CorrectPlayerMovePrediction`). Each case can be
/// switched off, and is only on by default once measured against BDS (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md).
#[derive(Debug, Clone, Deserialize)]
pub struct MovementSection {
    /// Correct the input the client still sends from its old position after a server teleport.
    #[serde(default = "default_true")]
    pub correct_teleports: bool,
    /// After a change of dimension, correct the first input that does not start from the arrival point,
    /// instead of placing the player with a `MovePlayer` (command).
    #[serde(default = "default_true")]
    pub correct_dimension_changes: bool,
    /// Lying down in a bed and standing up by a correction, instead of a `MovePlayer` on waking.
    #[serde(default = "default_true")]
    pub correct_beds: bool,
    /// Follow the player's body from the knockback the server sends, and correct the client when it strays
    /// (`connection/knockback.rs`).
    #[serde(default = "default_true")]
    pub correct_knockback: bool,
    /// `player-position-acceptance-threshold` of BDS: distance beyond which the server corrects.
    #[serde(default = "default_acceptance_threshold")]
    pub acceptance_threshold: f32,
    /// Move the boat its rider drives on the server and correct the client (type 1) when its boat strays
    /// (`entity_interact/boat_motion.rs`). Off: the server follows the boat the client predicts.
    #[serde(default)]
    pub simulate_boats: bool,
    /// Move the player on foot on the server from its inputs and correct the client when it strays
    /// (`connection/player_motion.rs`). Off: the server takes the position the client gives.
    #[serde(default)]
    pub simulate_players: bool,
}

impl Default for MovementSection {
    fn default() -> Self {
        Self {
            correct_teleports: true,
            correct_dimension_changes: true,
            correct_beds: true,
            correct_knockback: true,
            acceptance_threshold: default_acceptance_threshold(),
            simulate_boats: false,
            simulate_players: false,
        }
    }
}

fn default_acceptance_threshold() -> f32 {
    0.5
}

/// Subset of config values needed by each Connection.
#[derive(Debug, Clone)]
pub struct ConnectionConfig {
    pub default_gamemode: i32,
    pub world_name: String,
    pub max_view_distance: i32,
    pub generator_id: i32, // 1=infinite, 2=flat for StartGame
    pub world_seed: u64,
    pub resource_pack_must_accept: bool,
    /// Places du serveur, partagées avec la boucle principale (`player_slots.rs`).
    pub slots: Arc<crate::player_slots::PlayerSlots>,
    /// `online_mode` : vérification des jetons Xbox (`xbox_auth.rs`) ; `None` hors ligne.
    pub xbox_auth: Option<Arc<crate::xbox_auth::XboxAuth>>,
    /// Permission par défaut d'opérateur (`default_permission_level`), annoncée par StartGame.
    pub default_operator: bool,
    /// Commandes de triche permises (`allow_cheats`), annoncées par StartGame.
    pub allow_cheats: bool,
    /// Liste d'autorisation, lue au `Login`.
    pub allowlist: Arc<crate::server_state::AllowListGate>,
    /// Movement corrections (`[movement]`).
    pub movement: MovementSection,
    /// Chunks sent in sub-chunk request mode (`[world] sub_chunk_requests`).
    pub sub_chunk_requests: bool,
    /// `[server] tick_distance`, announced by StartGame.
    pub tick_distance: i32,
    /// `[server] chat_restriction` as StartGame announces it (0 none, 1 dropped, 2 disabled).
    pub chat_restriction_level: u8,
    /// `[server] disable_player_interaction`, announced by StartGame.
    pub disable_player_interaction: bool,
    /// `[server] disable_custom_skins`: empty skin for every player, announced by StartGame.
    pub disable_custom_skins: bool,
    /// `[server] compression_threshold`, announced by NetworkSettings.
    pub compression_threshold: u16,
}

/// Dossier d'un monde : `worlds/<name>`. Tout ce qui appartient au monde y est rangé (chunks, `level.dat.json`,
/// joueurs), comme BDS range tout dans le dossier du monde.
pub fn world_dir(world_name: &str) -> PathBuf {
    Path::new("worlds").join(world_name)
}

fn default_server() -> ServerSection {
    ServerSection {
        motd: default_motd(),
        sub_motd: default_sub_motd(),
        port: default_port(),
        max_players: default_max_players(),
        online_mode: false,
        default_permission_level: default_permission_level(),
        view_distance: default_view_distance(),
        tick_rate: default_tick_rate(),
        tick_distance: default_tick_distance(),
        chat_restriction: default_chat_restriction(),
        disable_player_interaction: false,
        disable_custom_skins: false,
        compression_threshold: default_compression_threshold(),
    }
}

fn default_motd() -> String {
    "MC-RS Server".to_string()
}
fn default_sub_motd() -> String {
    "Powered by Rust".to_string()
}
fn default_port() -> u16 {
    19132
}
fn default_max_players() -> u32 {
    20
}
fn default_permission_level() -> String {
    "member".to_string()
}
fn default_view_distance() -> i32 {
    16
}
fn default_tick_rate() -> u64 {
    10
} // ms per tick (100 TPS)
fn default_tick_distance() -> i32 {
    4
}
fn default_chat_restriction() -> String {
    "none".to_string()
}
fn default_compression_threshold() -> u16 {
    1
}
fn default_world_name() -> String {
    "world".to_string()
}
fn default_generator() -> String {
    "noise".to_string()
}
fn default_gamemode() -> String {
    "survival".to_string()
}
fn default_difficulty() -> String {
    "normal".to_string()
}
fn default_true() -> bool {
    true
}
fn default_log_dir() -> String {
    "logs".to_string()
}
fn default_log_rotation() -> String {
    "daily".to_string()
}
fn default_log_max_files() -> usize {
    14
}
fn default_log_level() -> String {
    "info,mc_rs_raknet=debug".to_string()
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            server: default_server(),
            world: WorldSection::default(),
            gameplay: GameplaySection::default(),
            movement: MovementSection::default(),
            logging: LoggingSection::default(),
            console: ConsoleSection::default(),
            webui: mc_rs_webui::WebUiConfig::default(),
            rcon: RconSection::default(),
            query: QuerySection::default(),
            plugins: PluginsSection::default(),
            resource_pack: ResourcePackSection::default(),
            menu_forge: MenuForgeSection::default(),
            nethernet: NetherNetSection::default(),
        }
    }
}

impl Default for LoggingSection {
    fn default() -> Self {
        Self {
            directory: default_log_dir(),
            rotation: default_log_rotation(),
            max_files: default_log_max_files(),
            level: default_log_level(),
            stdout: true,
            file: true,
            ansi: true,
        }
    }
}

impl Default for WorldSection {
    fn default() -> Self {
        Self {
            name: default_world_name(),
            generator: default_generator(),
            seed: 0,
            generation_threads: 0,
            sub_chunk_requests: true,
            behavior_packs: Vec::new(),
        }
    }
}

impl Default for GameplaySection {
    fn default() -> Self {
        Self {
            gamemode: default_gamemode(),
            difficulty: default_difficulty(),
            allow_cheats: true,
            pvp: true,
            do_daylight_cycle: true,
            do_weather_cycle: false,
        }
    }
}

impl ServerSection {
    /// Un joueur absent de la liste des opérateurs entre en opérateur (`default_permission_level =
    /// "operator"`). Une autre valeur que `operator` vaut `member`, la valeur par défaut de BDS.
    pub fn default_operator(&self) -> bool {
        self.default_permission_level
            .eq_ignore_ascii_case("operator")
    }

    /// `tick_distance` within the range BDS accepts (4 to 12).
    pub fn tick_distance(&self) -> i32 {
        self.tick_distance.clamp(4, 12)
    }

    /// `ChatRestrictionLevel` of StartGame: 0 none, 1 dropped, 2 disabled. Another value counts as none, the
    /// default of BDS.
    pub fn chat_restriction_level(&self) -> u8 {
        match self.chat_restriction.to_ascii_lowercase().as_str() {
            "dropped" => 1,
            "disabled" => 2,
            _ => 0,
        }
    }
}

impl GameplaySection {
    pub fn gamemode_id(&self) -> i32 {
        match self.gamemode.to_lowercase().as_str() {
            "survival" | "0" => 0,
            "creative" | "1" => 1,
            "adventure" | "2" => 2,
            "spectator" | "3" => 3,
            // Valeur inconnue : survie, le mode par défaut de BDS (`gamemode=survival`) et de PocketMine-MP.
            _ => 0,
        }
    }

    pub fn gamemode_display(&self) -> &str {
        match self.gamemode.to_lowercase().as_str() {
            "survival" | "0" => "Survival",
            "creative" | "1" => "Creative",
            "adventure" | "2" => "Adventure",
            "spectator" | "3" => "Spectator",
            _ => "Survival",
        }
    }

    pub fn difficulty_id(&self) -> i32 {
        match self.difficulty.to_lowercase().as_str() {
            "peaceful" | "0" => 0,
            "easy" | "1" => 1,
            "normal" | "2" => 2,
            "hard" | "3" => 3,
            _ => 2, // default normal
        }
    }
}

/// Notes d'amorçage produites pendant `ServerConfig::load`, à émettre via
/// `tracing` **après** l'initialisation du subsystem de logs.
///
/// La config doit être chargée avant d'initialiser les logs (la section
/// `[logging]` pilote le niveau, la rotation, etc.), mais `tracing` n'est pas
/// encore prêt — on stocke donc ici les messages en attente.
#[derive(Debug, Default)]
pub struct ConfigBootstrapNotes {
    pub info: Vec<String>,
    pub warn: Vec<String>,
}

impl ConfigBootstrapNotes {
    pub fn flush(self) {
        for m in self.info {
            info!("{m}");
        }
        for m in self.warn {
            tracing::warn!("{m}");
        }
    }
}

impl ServerConfig {
    /// Charge `server.toml` sans émettre de logs (indispensable : cette fonction
    /// tourne avant l'init de `tracing`). Retourne la config et des notes à
    /// `flush()` après l'init.
    pub fn load(path: &str) -> (Self, ConfigBootstrapNotes) {
        let mut notes = ConfigBootstrapNotes::default();

        if !std::path::Path::new(path).exists() {
            match std::fs::write(path, DEFAULT_CONFIG_TOML) {
                Ok(()) => notes.info.push(format!("Generated default {path}")),
                Err(e) => notes
                    .warn
                    .push(format!("Could not write default {path}: {e}")),
            }
        }

        let config = match std::fs::read_to_string(path) {
            Ok(content) => {
                // Une erreur de syntaxe laisse le serveur démarrer sur les valeurs par défaut, mais le dit :
                // sinon il ouvrirait sans prévenir un autre monde (`world`) que celui de la configuration.
                let parsed: Self = match toml::from_str(&content) {
                    Ok(parsed) => parsed,
                    Err(e) => {
                        notes.warn.push(format!(
                            "{path} is invalid, every setting falls back to its default: {e}"
                        ));
                        Self::default()
                    }
                };
                // `spawn_protection` n'est plus lu : BDS ne protège pas le spawn, et PocketMine-MP a retiré
                // cette protection en 4.0 au profit d'un plugin (BasicSpawnProtection).
                if toml::from_str::<toml::Value>(&content)
                    .ok()
                    .and_then(|v| v.get("gameplay")?.get("spawn_protection")?.as_integer())
                    .is_some_and(|radius| radius > 0)
                {
                    notes.warn.push(format!(
                        "{path}: spawn_protection is ignored, BDS has no spawn protection (a plugin can add one)"
                    ));
                }
                notes.info.push(format!(
                    "Config loaded from {}\n  Server: {}:{} (max {} players)\n  World: \"{}\" ({}, seed={})\n  Gameplay: {}, {}, daylight={}, weather={}",
                    path,
                    parsed.server.motd,
                    parsed.server.port,
                    parsed.server.max_players,
                    parsed.world.name,
                    parsed.world.generator,
                    parsed.world.seed,
                    parsed.gameplay.gamemode,
                    parsed.gameplay.difficulty,
                    if parsed.gameplay.do_daylight_cycle { "on" } else { "off" },
                    if parsed.gameplay.do_weather_cycle { "on" } else { "off" },
                ));
                parsed
            }
            Err(e) => {
                notes
                    .warn
                    .push(format!("Could not read {path}: {e}, using defaults"));
                Self::default()
            }
        };

        (config, notes)
    }

    /// Resolve the effective world seed.
    ///
    /// If `world.seed` is non-zero, it is used as the source of truth for new
    /// worlds. If it is zero, a random seed is generated once and persisted in
    /// the world directory so the same world stays stable across restarts until
    /// the directory is deleted.
    ///
    /// Le booléen rendu dit si le monde est neuf : sa graine n'était pas encore enregistrée.
    pub fn resolve_world_seed(&self, world_dir: &Path) -> (u64, bool) {
        let seed_path = world_dir.join("level_seed.txt");

        if let Ok(contents) = std::fs::read_to_string(&seed_path) {
            if let Ok(parsed) = contents.trim().parse::<u64>() {
                info!("Using persisted world seed {} from {:?}", parsed, seed_path);
                return (parsed, false);
            }
        }

        let seed = if self.world.seed != 0 {
            self.world.seed as u64
        } else {
            rand::random::<u64>()
        };

        if let Err(e) = std::fs::create_dir_all(world_dir) {
            info!("Could not create world dir {:?}: {}", world_dir, e);
        } else if let Err(e) = std::fs::write(&seed_path, format!("{seed}\n")) {
            info!("Could not persist world seed to {:?}: {}", seed_path, e);
        } else {
            info!("Persisted world seed {} to {:?}", seed, seed_path);
        }

        (seed, true)
    }

    /// Dossier du monde configuré (`worlds/<name>`).
    pub fn world_dir(&self) -> PathBuf {
        world_dir(&self.world.name)
    }

    /// Build a ConnectionConfig from the full server config.
    pub fn connection_config(
        &self,
        world_seed: u64,
        slots: Arc<crate::player_slots::PlayerSlots>,
        allowlist: Arc<crate::server_state::AllowListGate>,
    ) -> Arc<ConnectionConfig> {
        Arc::new(ConnectionConfig {
            default_gamemode: self.gameplay.gamemode_id(),
            world_name: self.world.name.clone(),
            max_view_distance: self.server.view_distance,
            generator_id: match self.world.generator.to_lowercase().as_str() {
                "flat" => 2,             // flat
                "normal" | "noise" => 1, // infinite
                _ => 1,
            },
            world_seed,
            resource_pack_must_accept: self.resource_pack.must_accept,
            slots,
            xbox_auth: self
                .server
                .online_mode
                .then(crate::xbox_auth::XboxAuth::start),
            default_operator: self.server.default_operator(),
            allow_cheats: self.gameplay.allow_cheats,
            allowlist,
            movement: self.movement.clone(),
            sub_chunk_requests: self.world.sub_chunk_requests,
            tick_distance: self.server.tick_distance(),
            chat_restriction_level: self.server.chat_restriction_level(),
            disable_player_interaction: self.server.disable_player_interaction,
            disable_custom_skins: self.server.disable_custom_skins,
            compression_threshold: self.server.compression_threshold,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Le `server.toml` écrit au premier lancement se relit sans erreur, et ses valeurs sont celles des défauts
    /// du code pour NetherNet.
    #[test]
    fn generated_config_parses() {
        let config: ServerConfig =
            toml::from_str(DEFAULT_CONFIG_TOML).expect("server.toml généré invalide");
        assert!(config.nethernet.enabled);
        assert_eq!(config.nethernet.udp_port, 0);
        assert_eq!(config.nethernet.public_port, 0);
        assert_eq!(config.nethernet.public_ip, None);
        assert_eq!(config.nethernet.key_file, default_nethernet_key_file());
        assert_eq!(config.world.generator, "noise");
        // Survie par défaut, comme BDS et PocketMine-MP ; Query sur le port du jeu, comme PocketMine-MP.
        assert_eq!(config.gameplay.gamemode, "survival");
        assert_eq!(config.gameplay.gamemode_id(), 0);
        assert!(!config.query.enabled);
        assert_eq!(config.query.port, 0);
        assert!(!config.server.online_mode);
    }

    #[test]
    fn unknown_gamemode_falls_back_to_survival() {
        let config: ServerConfig =
            toml::from_str("[gameplay]\ngamemode = \"hardcore\"\n").expect("server.toml invalide");
        assert_eq!(config.gameplay.gamemode_id(), 0);
        assert_eq!(config.gameplay.gamemode_display(), "Survival");
        let config: ServerConfig =
            toml::from_str("[gameplay]\ngamemode = \"creative\"\n").expect("server.toml invalide");
        assert_eq!(config.gameplay.gamemode_id(), 1);
    }
}

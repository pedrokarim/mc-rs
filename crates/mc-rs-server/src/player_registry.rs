use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{LazyLock, RwLock};

/// Global runtime entity ID counter. Each player gets a unique ID.
static NEXT_ENTITY_ID: AtomicI64 = AtomicI64::new(1);

pub fn next_entity_id() -> i64 {
    NEXT_ENTITY_ID.fetch_add(1, Ordering::Relaxed)
}

/// Identifiant unique d'entité des joueurs, par identifiant d'exécution. Comme BDS, un joueur garde le sien
/// d'une session à l'autre (il est dans sa sauvegarde) : c'est lui qui lie un animal à son propriétaire et une
/// laisse à son porteur après un redémarrage. Les autres entités de mc-rs ont un identifiant unique égal à
/// leur identifiant d'exécution. Une entrée reste après le départ du joueur : les identifiants d'exécution ne
/// reviennent pas pendant une session.
static PLAYER_UNIQUE_IDS: LazyLock<RwLock<HashMap<u64, i64>>> = LazyLock::new(Default::default);

/// Enregistre l'identifiant unique du joueur d'identifiant d'exécution `runtime`.
pub fn set_player_unique_id(runtime: u64, unique: i64) {
    if let Ok(mut ids) = PLAYER_UNIQUE_IDS.write() {
        ids.insert(runtime, unique);
    }
}

/// `unique` est-il l'identifiant unique d'un joueur de la session ?
pub fn is_player_unique(unique: i64) -> bool {
    PLAYER_UNIQUE_IDS
        .read()
        .is_ok_and(|ids| ids.values().any(|u| *u == unique))
}

/// Identifiant unique de l'entité `runtime`, celui des paquets qui désignent une entité par son identifiant
/// unique (propriétaire, cible, laisse, liens de monture).
pub fn unique_id_of(runtime: u64) -> i64 {
    PLAYER_UNIQUE_IDS
        .read()
        .ok()
        .and_then(|ids| ids.get(&runtime).copied())
        .unwrap_or(runtime as i64)
}

/// Info about a connected player, shared across the server.
/// Ne contient que l'index (pour broadcast multi-joueurs) ; l'état gameplay
/// autoritaire vit dans `Connection` (hunger, combat, attributes, inventory).
#[derive(Clone)]
pub struct PlayerInfo {
    pub addr: SocketAddr,
    pub name: String,
    pub uuid: [u8; 16],
    pub xuid: String,
    pub entity_id: i64,
    pub position: [f32; 3],
    pub pitch: f32,
    pub yaw: f32,
    pub head_yaw: f32,
    pub gamemode: i32,
    /// Dimension courante du joueur (0/1/2), synchronisée chaque tick depuis la
    /// connexion. Permet au spawner de positionner les mobs par dimension.
    pub dimension: i32,
}

/// Tracks all connected players.
pub struct PlayerRegistry {
    pub players: HashMap<SocketAddr, PlayerInfo>,
}

impl Default for PlayerRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayerRegistry {
    pub fn new() -> Self {
        Self {
            players: HashMap::new(),
        }
    }

    /// Register a new player. Returns the assigned entity ID.
    pub fn add(
        &mut self,
        addr: SocketAddr,
        name: String,
        uuid: [u8; 16],
        xuid: String,
        position: [f32; 3],
    ) -> i64 {
        let entity_id = next_entity_id();
        self.players.insert(
            addr,
            PlayerInfo {
                addr,
                name,
                uuid,
                xuid,
                entity_id,
                position,
                pitch: 0.0,
                yaw: 0.0,
                head_yaw: 0.0,
                gamemode: 0,
                dimension: 0,
            },
        );
        entity_id
    }

    /// Remove a player. Returns the PlayerInfo if found.
    pub fn remove(&mut self, addr: &SocketAddr) -> Option<PlayerInfo> {
        self.players.remove(addr)
    }

    /// Update a player's position.
    pub fn update_position(
        &mut self,
        addr: &SocketAddr,
        pos: [f32; 3],
        pitch: f32,
        yaw: f32,
        head_yaw: f32,
    ) {
        if let Some(info) = self.players.get_mut(addr) {
            info.position = pos;
            info.pitch = pitch;
            info.yaw = yaw;
            info.head_yaw = head_yaw;
        }
    }

    /// Synchronise la dimension d'un joueur (depuis la connexion, chaque tick).
    pub fn set_dimension(&mut self, addr: &SocketAddr, dimension: i32) {
        if let Some(info) = self.players.get_mut(addr) {
            info.dimension = dimension;
        }
    }

    pub fn get_mut(&mut self, addr: &SocketAddr) -> Option<&mut PlayerInfo> {
        self.players.get_mut(addr)
    }

    /// Get all players except the given addr.
    pub fn others(&self, except: &SocketAddr) -> Vec<&PlayerInfo> {
        self.players
            .values()
            .filter(|p| &p.addr != except)
            .collect()
    }

    /// Get all players.
    pub fn all(&self) -> Vec<&PlayerInfo> {
        self.players.values().collect()
    }

    pub fn get(&self, addr: &SocketAddr) -> Option<&PlayerInfo> {
        self.players.get(addr)
    }

    pub fn count(&self) -> usize {
        self.players.len()
    }
}

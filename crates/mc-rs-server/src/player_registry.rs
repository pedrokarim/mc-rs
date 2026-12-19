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
    /// Runtime ID of the session: entity_runtime_id fields, SetActorData, movement.
    pub runtime_id: u64,
    /// Unique ID kept in the save and announced by StartGame: every ActorUniqueID field (UpdatePlayerGameType,
    /// links, camera target, RemoveActor). Distinct from `runtime_id` since ae68a403.
    pub unique_id: i64,
    pub position: [f32; 3],
    pub pitch: f32,
    pub yaw: f32,
    pub head_yaw: f32,
    pub gamemode: i32,
    /// Dimension courante du joueur (0/1/2), synchronisée chaque tick depuis la
    /// connexion. Permet au spawner de positionner les mobs par dimension.
    pub dimension: i32,
}

impl PlayerInfo {
    /// The player as command selectors see it. Its unique ID is the one StartGame announces, distinct from the
    /// runtime ID since players keep theirs across sessions: a packet that names the player by unique ID
    /// (UpdatePlayerGameType, camera target, particle actor) is ignored by the real client otherwise.
    pub fn selector_entity(&self) -> mc_rs_command::SelectorEntity {
        let mut entity =
            mc_rs_command::SelectorEntity::new(self.runtime_id, "minecraft:player", self.position);
        entity.unique_id = self.unique_id;
        entity.name = Some(self.name.clone());
        entity.families = vec!["player".to_string()];
        entity.rotation = [self.yaw, self.pitch];
        entity.dimension = self.dimension;
        entity.gamemode = Some(self.gamemode);
        entity
    }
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
                runtime_id: entity_id as u64,
                unique_id: unique_id_of(entity_id as u64),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A player's selector entity carries its unique ID, not its runtime ID (`/gamemode` sent the runtime ID and
    /// the real client 1.26.70 stayed in its former mode).
    #[test]
    fn selector_entity_carries_the_unique_id() {
        let runtime = 9_000_001;
        let unique = -4_294_967_295;
        let player = PlayerInfo {
            addr: "127.0.0.1:19132".parse().unwrap(),
            name: "Steve".to_string(),
            uuid: [0; 16],
            xuid: String::new(),
            runtime_id: runtime,
            unique_id: unique,
            position: [0.0, 64.0, 0.0],
            pitch: 0.0,
            yaw: 0.0,
            head_yaw: 0.0,
            gamemode: 0,
            dimension: 0,
        };
        let entity = player.selector_entity();
        assert_eq!(entity.id, runtime);
        assert_eq!(entity.unique_id, unique);
    }
}

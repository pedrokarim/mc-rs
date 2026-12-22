//! Game rules, time, difficulty and spawn position.

use crate::io::ProtoWriter;

// ── Game Rule ──

pub enum GameRule {
    Bool(String, bool, bool),
    Int(String, bool, i32),
    Float(String, bool, f32),
}

impl GameRule {
    /// Encodage unique depuis 2168 (StartGame et GameRulesChanged) : nom,
    /// modifiable, index de variante (1 bool, 2 entier, 3 flottant), valeur ;
    /// l'entier est un `u32` LE fixe. Réf : schéma `GameRule.json`,
    /// gophertunnel `writer.go` `GameRule` (l'ancien `GameRuleLegacy` à
    /// VarUInt32 de StartGame a disparu).
    pub fn encode(&self, w: &mut ProtoWriter) {
        match self {
            Self::Bool(name, editable, value) => {
                w.write_string(name);
                w.write_bool(*editable);
                w.write_var_u32(1);
                w.write_bool(*value);
            }
            Self::Int(name, editable, value) => {
                w.write_string(name);
                w.write_bool(*editable);
                w.write_var_u32(2);
                w.write_u32_le(*value as u32);
            }
            Self::Float(name, editable, value) => {
                w.write_string(name);
                w.write_bool(*editable);
                w.write_var_u32(3);
                w.write_f32_le(*value);
            }
        }
    }
}

// ── GameRulesChanged (S→C, 0x48) ──

pub struct GameRulesChanged {
    pub rules: Vec<GameRule>,
}

impl GameRulesChanged {
    pub fn encode(&self) -> Vec<u8> {
        use crate::io::ProtoWriter;
        let mut w = ProtoWriter::with_capacity(64);
        w.write_var_u32(self.rules.len() as u32);
        for rule in &self.rules {
            rule.encode(&mut w);
        }
        w.into_bytes()
    }
}

// ── SetTime (S→C, 0x0A) ──

pub struct SetTime {
    pub time: i32,
}

impl SetTime {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(4);
        w.write_var_i32(self.time);
        w.into_bytes()
    }
}

// ── SyncWorldClocks (S→C, 0x158) ──
// Horloges du monde (protocole 944+), qui remplacent SetTime chez BDS. Format : gophertunnel 9a1b0b460a14
// `packet/sync_world_clocks.go` et `protocol/clock.go`, CloudburstProtocol `SyncWorldClocksSerializer_v944`.

/// Marqueur d'une horloge (`minecraft:noon`…) ; `period` est envoyé en int32 LE après un booléen de présence.
#[derive(Debug, Clone, PartialEq)]
pub struct TimeMarker {
    pub id: u64,
    pub name: String,
    pub time: i32,
    pub period: Option<i32>,
}

/// Horloge complète, envoyée à la connexion.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldClock {
    pub id: u64,
    pub name: String,
    pub time: i32,
    pub paused: bool,
    pub markers: Vec<TimeMarker>,
}

/// Charge de SyncWorldClocks : état des horloges (0) ou registre complet (1).
#[derive(Debug, Clone, PartialEq)]
pub enum SyncWorldClocks {
    /// (identifiant, heure, en pause).
    SyncState(Vec<(u64, i32, bool)>),
    InitializeRegistry(Vec<WorldClock>),
}

impl SyncWorldClocks {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(32);
        match self {
            Self::SyncState(states) => {
                w.write_var_u32(0);
                w.write_var_u32(states.len() as u32);
                for &(id, time, paused) in states {
                    w.write_var_u64(id);
                    w.write_var_i32(time);
                    w.write_bool(paused);
                }
            }
            Self::InitializeRegistry(clocks) => {
                w.write_var_u32(1);
                w.write_var_u32(clocks.len() as u32);
                for clock in clocks {
                    w.write_var_u64(clock.id);
                    w.write_string(&clock.name);
                    w.write_var_i32(clock.time);
                    w.write_bool(clock.paused);
                    w.write_var_u32(clock.markers.len() as u32);
                    for marker in &clock.markers {
                        w.write_var_u64(marker.id);
                        w.write_string(&marker.name);
                        w.write_var_i32(marker.time);
                        match marker.period {
                            Some(period) => {
                                w.write_bool(true);
                                w.write_i32_le(period);
                            }
                            None => w.write_bool(false),
                        }
                    }
                }
            }
        }
        w.into_bytes()
    }
}

// ── SetDifficulty (S→C, 0x3C) ──

pub struct SetDifficulty {
    pub difficulty: u32,
}

impl SetDifficulty {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(4);
        w.write_var_u32(self.difficulty);
        w.into_bytes()
    }
}

// ── SetSpawnPosition (S→C, 0x2B) ──

pub struct SetSpawnPosition {
    pub spawn_type: i32,
    pub position: [i32; 3],
    pub dimension: i32,
    pub spawn_position: [i32; 3],
}

impl SetSpawnPosition {
    pub fn encode(&self) -> Vec<u8> {
        // gophertunnel 944 SetSpawnPosition : 2 x BlockPos signés (packet/set_spawn_position.go).
        let mut w = ProtoWriter::with_capacity(32);
        w.write_var_i32(self.spawn_type);
        w.write_var_i32(self.position[0]);
        w.write_var_i32(self.position[1]);
        w.write_var_i32(self.position[2]);
        w.write_var_i32(self.dimension);
        w.write_var_i32(self.spawn_position[0]);
        w.write_var_i32(self.spawn_position[1]);
        w.write_var_i32(self.spawn_position[2]);
        w.into_bytes()
    }
}

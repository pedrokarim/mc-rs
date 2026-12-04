//! Contexte d'exécution d'une commande : origine (qui, où, dans quelle direction, dans quelle
//! dimension) et réponse accumulée. `/execute` et `/function` dérivent de nouvelles origines à partir
//! de celle-ci.

use std::net::SocketAddr;

use mc_rs_command::selector::SelectorOrigin;

/// Hauteur des yeux d'un joueur (PMMP `Human::getEyeHeight`).
pub const PLAYER_EYE_HEIGHT: f64 = 1.62;

/// Une ligne de réponse : clé de traduction (ou texte brut) et ses paramètres.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputLine {
    pub message: String,
    pub params: Vec<String>,
    pub success: bool,
}

/// Réponse d'une commande, telle que BDS la renvoie dans `CommandOutput`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandOutputBuffer {
    pub lines: Vec<OutputLine>,
    pub success_count: u32,
}

impl CommandOutputBuffer {
    /// Message de réussite (blanc chez le client) ; ne compte pas de réussite.
    pub fn success(&mut self, message: impl Into<String>, params: Vec<String>) {
        self.lines.push(OutputLine {
            message: message.into(),
            params,
            success: true,
        });
    }

    /// Message d'échec (rouge chez le client).
    pub fn error(&mut self, message: impl Into<String>, params: Vec<String>) {
        self.lines.push(OutputLine {
            message: message.into(),
            params,
            success: false,
        });
    }

    /// Ajoute des réussites (BDS compte une réussite par cible traitée).
    pub fn count(&mut self, n: u32) {
        self.success_count += n;
    }

    pub fn has_error(&self) -> bool {
        self.lines.iter().any(|l| !l.success)
    }

    pub fn append(&mut self, other: CommandOutputBuffer) {
        self.lines.extend(other.lines);
        self.success_count += other.success_count;
    }
}

/// D'où vient la commande.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OriginKind {
    Player(SocketAddr),
    Console,
    Rcon,
}

/// Origine d'exécution : exécutant, lieu, rotation, dimension, ancrage (`/execute anchored`).
#[derive(Debug, Clone, PartialEq)]
pub struct ExecOrigin {
    pub kind: OriginKind,
    /// Entité exécutante (`@s`), identifiant d'exécution.
    pub executor: Option<u64>,
    /// Joueur exécutant, s'il y en a un (adresse réseau).
    pub executor_addr: Option<SocketAddr>,
    pub executor_is_player: bool,
    /// Nom affiché de l'exécutant (`Server` pour la console, comme BDS).
    pub name: String,
    /// Position des pieds.
    pub position: [f64; 3],
    /// `[lacet, tangage]`.
    pub rotation: [f32; 2],
    pub dimension: i32,
    /// Ancrage aux yeux (`anchored eyes`) : les coordonnées locales partent des yeux.
    pub anchor_eyes: bool,
    /// Le joueur à l'origine de la commande (`@initiator`, dialogues de PNJ).
    pub initiator: Option<u64>,
    /// L'origine peut tout faire (console, RCON) ; sinon permission de l'exécutant.
    pub is_op: bool,
    /// Niveau de permission des commandes (catalogue de BDS) : 0 membre, 1 opérateur (BDS donne
    /// aux opérateurs le niveau « game directors »), 4 console et RCON.
    pub permission_level: u8,
}

impl ExecOrigin {
    pub fn console(kind: OriginKind, spawn: [f64; 3]) -> Self {
        Self {
            kind,
            executor: None,
            executor_addr: None,
            executor_is_player: false,
            name: "Server".to_string(),
            position: spawn,
            rotation: [0.0, 0.0],
            dimension: 0,
            anchor_eyes: false,
            initiator: None,
            is_op: true,
            permission_level: 4,
        }
    }

    pub fn is_console(&self) -> bool {
        matches!(self.kind, OriginKind::Console | OriginKind::Rcon)
    }

    /// Point de départ des coordonnées relatives et locales (`~`, `^`).
    pub fn anchor_position(&self) -> [f64; 3] {
        let mut p = self.position;
        if self.anchor_eyes {
            p[1] += PLAYER_EYE_HEIGHT;
        }
        p
    }

    pub fn selector_origin(&self) -> SelectorOrigin {
        SelectorOrigin {
            position: self.position,
            rotation: self.rotation,
            dimension: self.dimension,
            executor: self.executor,
            initiator: self.initiator,
        }
    }
}

/// Profondeur maximale d'imbrication (`/function` qui s'appelle, `/execute … run execute …`).
pub const MAX_COMMAND_DEPTH: u32 = 64;

/// Contexte passé aux commandes.
pub struct CommandCx {
    pub origin: ExecOrigin,
    pub out: CommandOutputBuffer,
    pub depth: u32,
}

impl CommandCx {
    pub fn new(origin: ExecOrigin) -> Self {
        Self {
            origin,
            out: CommandOutputBuffer::default(),
            depth: 0,
        }
    }

    /// Contexte enfant (même réponse vide, origine donnée, profondeur + 1).
    pub fn child(&self, origin: ExecOrigin) -> Self {
        Self {
            origin,
            out: CommandOutputBuffer::default(),
            depth: self.depth + 1,
        }
    }
}

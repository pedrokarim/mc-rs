//! Tableau des scores du monde : objectifs, participants (joueurs, entités, faux joueurs), affichages
//! (`sidebar`, `list`, `belowname`), sauvegarde et paquets.
//!
//! Comportement relevé sur BDS 1.26.66.1 (`/scoreboard`) :
//! - chaque participant reçoit à sa première note un identifiant de tableau (`EntryID`) croissant,
//!   à partir de 1 ;
//! - `SetScore` porte le type d'identité : 1 joueur (identifiant unique de l'entité), 2 entité,
//!   3 faux joueur (son nom) ; une remise à zéro envoie l'entrée « remove » avec l'objectif ;
//! - `SetDisplayObjective` donne l'ordre de tri (0 croissant, 1 décroissant, 1 par défaut) ; vider un
//!   emplacement envoie un objectif vide ; réafficher dans un emplacement déjà occupé commence par le
//!   vider.
//!
//! Formats des paquets : gophertunnel `packet/set_score.go`, `set_display_objective.go`,
//! `remove_objective.go`, `protocol/scoreboard.go`.

use std::collections::BTreeMap;
use std::path::Path;

use mc_rs_proto::io::ProtoWriter;
use mc_rs_proto::packets::packet_id;
use serde::{Deserialize, Serialize};

/// Fichier du tableau dans le dossier du monde.
pub const SCOREBOARD_FILE: &str = "scoreboard.json";

pub const DISPLAY_SLOTS: [&str; 3] = ["list", "sidebar", "belowname"];

/// Un participant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Participant {
    /// Joueur, désigné par son nom (son identifiant d'entité change à chaque connexion).
    Player { name: String },
    /// Entité, par son identifiant unique.
    Entity { unique_id: i64 },
    /// Faux joueur : un simple nom.
    Fake { name: String },
}

impl Participant {
    /// Nom affiché dans les réponses : nom du joueur ou du faux joueur, identifiant de l'entité.
    pub fn label(&self) -> String {
        match self {
            Participant::Player { name } | Participant::Fake { name } => name.clone(),
            Participant::Entity { unique_id } => unique_id.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Objective {
    pub name: String,
    pub display_name: String,
    pub criteria: String,
    /// Identifiant de participant → score.
    pub scores: BTreeMap<i64, i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplaySlot {
    pub objective: String,
    pub ascending: bool,
}

/// Paquet à envoyer à tous les joueurs après une modification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoreboardPacket {
    pub id: u32,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Scoreboard {
    pub objectives: BTreeMap<String, Objective>,
    pub displays: BTreeMap<String, DisplaySlot>,
    /// Identifiant de tableau → participant.
    pub participants: BTreeMap<i64, Participant>,
    next_id: i64,
    /// Identifiants uniques des joueurs connectés (nom → identifiant), pour `SetScore`.
    #[serde(skip)]
    online: BTreeMap<String, i64>,
    #[serde(skip)]
    pending: Vec<ScoreboardPacket>,
    #[serde(skip)]
    dirty: bool,
}

/// Erreur d'une opération, avec sa clé de traduction BDS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoreboardError {
    pub key: &'static str,
    pub params: Vec<String>,
}

fn objective_not_found(name: &str) -> ScoreboardError {
    ScoreboardError {
        key: "commands.scoreboard.objectiveNotFound",
        params: vec![name.to_string()],
    }
}

impl Scoreboard {
    /// Charge le tableau d'un monde (vide si absent ou illisible).
    pub fn load(world_dir: &Path) -> Self {
        let path = world_dir.join(SCOREBOARD_FILE);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        match serde_json::from_str(&text) {
            Ok(board) => board,
            Err(error) => {
                tracing::warn!("{} illisible : {error}", path.display());
                Self::default()
            }
        }
    }

    /// Écrit le tableau s'il a changé depuis la dernière sauvegarde.
    pub fn save_if_dirty(&mut self, world_dir: &Path) -> std::io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        std::fs::create_dir_all(world_dir)?;
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(world_dir.join(SCOREBOARD_FILE), text)?;
        self.dirty = false;
        Ok(())
    }

    /// Paquets produits depuis le dernier appel.
    pub fn take_packets(&mut self) -> Vec<ScoreboardPacket> {
        std::mem::take(&mut self.pending)
    }

    fn push(&mut self, id: u32, payload: Vec<u8>) {
        self.pending.push(ScoreboardPacket { id, payload });
    }

    pub fn objective(&self, name: &str) -> Option<&Objective> {
        self.objectives.get(name)
    }

    pub fn has_objective(&self, name: &str) -> bool {
        self.objectives.contains_key(name)
    }

    /// Identifiant d'un participant, s'il en a déjà un.
    pub fn participant_id(&self, participant: &Participant) -> Option<i64> {
        self.participants
            .iter()
            .find(|(_, p)| *p == participant)
            .map(|(id, _)| *id)
    }

    fn ensure_participant(&mut self, participant: &Participant) -> i64 {
        if let Some(id) = self.participant_id(participant) {
            return id;
        }
        self.next_id += 1;
        let id = self.next_id;
        self.participants.insert(id, participant.clone());
        id
    }

    /// Un joueur se connecte ou se déconnecte (`None`).
    pub fn set_online(&mut self, name: &str, unique_id: Option<i64>) {
        match unique_id {
            Some(id) => {
                self.online.insert(name.to_string(), id);
            }
            None => {
                self.online.remove(name);
            }
        }
    }

    /// Remplace la liste des joueurs connectés (nom, identifiant unique). Sans elle, le score d'un joueur ne part
    /// pas : BDS 1.26.70.3 envoie un `SetScore` « changeplayer » pour `/scoreboard players set @s`
    /// (`paquets-a-evaluer/tableau-des-scores`).
    pub fn sync_online(&mut self, players: impl IntoIterator<Item = (String, i64)>) {
        self.online = players.into_iter().collect();
    }

    pub fn add_objective(
        &mut self,
        name: &str,
        criteria: &str,
        display_name: Option<&str>,
    ) -> Result<(), ScoreboardError> {
        if self.objectives.contains_key(name) {
            return Err(ScoreboardError {
                key: "commands.scoreboard.objectives.add.alreadyExists",
                params: vec![name.to_string()],
            });
        }
        self.objectives.insert(
            name.to_string(),
            Objective {
                name: name.to_string(),
                display_name: display_name.unwrap_or(name).to_string(),
                criteria: criteria.to_string(),
                scores: BTreeMap::new(),
            },
        );
        self.dirty = true;
        Ok(())
    }

    pub fn remove_objective(&mut self, name: &str) -> Result<(), ScoreboardError> {
        let Some(objective) = self.objectives.remove(name) else {
            return Err(objective_not_found(name));
        };
        // BDS 1.26.70.3 clears the scores of a displayed objective before the objective itself
        // (commandes-rapide/scoreboard).
        if self.displays.values().any(|d| d.objective == name) {
            for id in objective.scores.keys() {
                self.push_score_removal(*id, name);
            }
        }
        self.displays.retain(|_, d| d.objective != name);
        let mut w = ProtoWriter::new();
        w.write_string(name);
        self.push(packet_id::REMOVE_OBJECTIVE, w.into_bytes());
        self.dirty = true;
        Ok(())
    }

    /// Affiche un objectif (`Some`) ou vide l'emplacement (`None`).
    pub fn set_display(
        &mut self,
        slot: &str,
        objective: Option<&str>,
        ascending: bool,
    ) -> Result<(), ScoreboardError> {
        match objective {
            None => {
                self.displays.remove(slot);
                self.push(
                    packet_id::SET_DISPLAY_OBJECTIVE,
                    display_packet(slot, "", "", "", 0),
                );
            }
            Some(name) => {
                let objective = self
                    .objectives
                    .get(name)
                    .ok_or_else(|| objective_not_found(name))?
                    .clone();
                if self.displays.contains_key(slot) {
                    self.push(
                        packet_id::SET_DISPLAY_OBJECTIVE,
                        display_packet(slot, "", "", "", 0),
                    );
                }
                self.displays.insert(
                    slot.to_string(),
                    DisplaySlot {
                        objective: name.to_string(),
                        ascending,
                    },
                );
                self.push(
                    packet_id::SET_DISPLAY_OBJECTIVE,
                    display_packet(
                        slot,
                        &objective.name,
                        &objective.display_name,
                        &objective.criteria,
                        if ascending { 0 } else { 1 },
                    ),
                );
                let entries: Vec<(i64, i32)> =
                    objective.scores.iter().map(|(k, v)| (*k, *v)).collect();
                self.push_scores(&objective.name, &entries);
            }
        }
        self.dirty = true;
        Ok(())
    }

    pub fn score(&self, objective: &str, participant: &Participant) -> Option<i32> {
        let id = self.participant_id(participant)?;
        self.objectives.get(objective)?.scores.get(&id).copied()
    }

    /// Fixe un score ; renvoie la nouvelle valeur.
    pub fn set_score(
        &mut self,
        objective: &str,
        participant: &Participant,
        value: i32,
    ) -> Result<i32, ScoreboardError> {
        if !self.objectives.contains_key(objective) {
            return Err(objective_not_found(objective));
        }
        let id = self.ensure_participant(participant);
        if let Some(o) = self.objectives.get_mut(objective) {
            o.scores.insert(id, value);
        }
        self.push_scores(objective, &[(id, value)]);
        self.dirty = true;
        Ok(value)
    }

    /// Ajoute à un score (0 si absent), avec débordement comme le jeu ; renvoie la nouvelle valeur.
    pub fn add_score(
        &mut self,
        objective: &str,
        participant: &Participant,
        delta: i32,
    ) -> Result<i32, ScoreboardError> {
        let current = self.score(objective, participant).unwrap_or(0);
        self.set_score(objective, participant, current.wrapping_add(delta))
    }

    /// Efface le score d'un participant dans un objectif, ou dans tous (`None`). Renvoie le nombre de
    /// scores effacés.
    pub fn reset(&mut self, participant: &Participant, objective: Option<&str>) -> usize {
        let Some(id) = self.participant_id(participant) else {
            return 0;
        };
        let names: Vec<String> = match objective {
            Some(name) => vec![name.to_string()],
            None => self.objectives.keys().cloned().collect(),
        };
        let mut removed = 0;
        for name in names {
            let had = self
                .objectives
                .get_mut(&name)
                .and_then(|o| o.scores.remove(&id))
                .is_some();
            if had {
                removed += 1;
                self.push_score_removal(id, &name);
            }
        }
        if removed > 0 {
            self.dirty = true;
        }
        removed
    }

    /// `SetScore` that takes one score off an objective.
    fn push_score_removal(&mut self, id: i64, objective: &str) {
        let mut w = ProtoWriter::new();
        w.write_var_u32(1);
        w.write_var_u32(0);
        w.write_string("remove");
        w.write_var_i64(id);
        w.write_bool(true);
        w.write_string(objective);
        self.push(packet_id::SET_SCORE, w.into_bytes());
    }

    /// Participants ayant au moins un score, dans l'ordre des identifiants.
    pub fn tracked(&self) -> Vec<(i64, Participant)> {
        self.participants
            .iter()
            .filter(|(id, _)| self.objectives.values().any(|o| o.scores.contains_key(id)))
            .map(|(id, p)| (*id, p.clone()))
            .collect()
    }

    /// Scores d'un participant : (objectif, nom affiché, score).
    pub fn scores_of(&self, participant: &Participant) -> Vec<(String, String, i32)> {
        let Some(id) = self.participant_id(participant) else {
            return Vec::new();
        };
        self.objectives
            .values()
            .filter_map(|o| {
                o.scores
                    .get(&id)
                    .map(|s| (o.name.clone(), o.display_name.clone(), *s))
            })
            .collect()
    }

    /// Une entité disparaît : ses scores sont effacés.
    pub fn forget_entity(&mut self, unique_id: i64) {
        self.reset(&Participant::Entity { unique_id }, None);
    }

    /// `SetScore` pour des entrées d'un objectif affiché ; rien si l'objectif n'est pas affiché ou si
    /// le joueur n'est pas connecté.
    fn push_scores(&mut self, objective: &str, entries: &[(i64, i32)]) {
        if !self.displays.values().any(|d| d.objective == objective) {
            return;
        }
        let mut encoded = Vec::new();
        for &(id, score) in entries {
            let Some(participant) = self.participants.get(&id) else {
                continue;
            };
            let mut w = ProtoWriter::new();
            match participant {
                Participant::Player { name } => {
                    let Some(&unique) = self.online.get(name) else {
                        continue;
                    };
                    w.write_var_u32(1);
                    w.write_string("changeplayer");
                    w.write_var_i64(id);
                    w.write_string(objective);
                    w.write_i32_le(score);
                    w.write_var_i64(unique);
                }
                Participant::Entity { unique_id } => {
                    w.write_var_u32(2);
                    w.write_string("changeentity");
                    w.write_var_i64(id);
                    w.write_string(objective);
                    w.write_i32_le(score);
                    w.write_var_i64(*unique_id);
                }
                Participant::Fake { name } => {
                    w.write_var_u32(3);
                    w.write_string("changefakeplayer");
                    w.write_var_i64(id);
                    w.write_string(objective);
                    w.write_i32_le(score);
                    w.write_string(name);
                }
            }
            encoded.push(w.into_bytes());
        }
        if encoded.is_empty() {
            return;
        }
        let mut w = ProtoWriter::new();
        w.write_var_u32(encoded.len() as u32);
        for entry in encoded {
            w.write_raw(&entry);
        }
        self.push(packet_id::SET_SCORE, w.into_bytes());
    }

    /// Paquets d'un joueur qui arrive : affichages en cours et leurs scores.
    pub fn join_packets(&mut self) -> Vec<ScoreboardPacket> {
        let saved = std::mem::take(&mut self.pending);
        let displays: Vec<(String, DisplaySlot)> = self
            .displays
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (slot, display) in displays {
            let Some(objective) = self.objectives.get(&display.objective).cloned() else {
                continue;
            };
            self.push(
                packet_id::SET_DISPLAY_OBJECTIVE,
                display_packet(
                    &slot,
                    &objective.name,
                    &objective.display_name,
                    &objective.criteria,
                    if display.ascending { 0 } else { 1 },
                ),
            );
            let entries: Vec<(i64, i32)> = objective.scores.iter().map(|(k, v)| (*k, *v)).collect();
            self.push_scores(&objective.name, &entries);
        }
        std::mem::replace(&mut self.pending, saved)
    }
}

fn display_packet(slot: &str, name: &str, display: &str, criteria: &str, sort: i32) -> Vec<u8> {
    let mut w = ProtoWriter::new();
    w.write_string(slot);
    w.write_string(name);
    w.write_string(display);
    w.write_string(criteria);
    w.write_var_i32(sort);
    w.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(name: &str) -> Participant {
        Participant::Player { name: name.into() }
    }

    #[test]
    fn identities_and_scores_follow_bds() {
        let mut board = Scoreboard::default();
        board.add_objective("obj", "dummy", None).unwrap();
        assert_eq!(
            board.add_objective("obj", "dummy", None).unwrap_err().key,
            "commands.scoreboard.objectives.add.alreadyExists"
        );
        board.set_score("obj", &player("Steve"), 5).unwrap();
        assert_eq!(board.add_score("obj", &player("Steve"), 3).unwrap(), 8);
        board
            .set_score(
                "obj",
                &Participant::Fake {
                    name: "fake".into(),
                },
                42,
            )
            .unwrap();
        assert_eq!(board.participant_id(&player("Steve")), Some(1));
        assert_eq!(
            board.participant_id(&Participant::Fake {
                name: "fake".into()
            }),
            Some(2)
        );
        assert_eq!(board.reset(&player("Steve"), None), 1);
        assert_eq!(board.score("obj", &player("Steve")), None);
        assert_eq!(
            board
                .set_score("nope", &player("Steve"), 1)
                .unwrap_err()
                .key,
            "commands.scoreboard.objectiveNotFound"
        );
    }

    #[test]
    fn display_sends_objective_and_scores() {
        let mut board = Scoreboard::default();
        board.set_online("Steve", Some(-7));
        board.add_objective("obj", "dummy", Some("Kills")).unwrap();
        board.set_score("obj", &player("Steve"), 4).unwrap();
        assert!(board.take_packets().is_empty());
        board.set_display("sidebar", Some("obj"), false).unwrap();
        let packets = board.take_packets();
        assert_eq!(packets.len(), 2);
        assert_eq!(packets[0].id, packet_id::SET_DISPLAY_OBJECTIVE);
        assert_eq!(packets[1].id, packet_id::SET_SCORE);
        // Réafficher : vidage puis affichage, comme BDS.
        board.set_display("sidebar", Some("obj"), true).unwrap();
        assert_eq!(board.take_packets().len(), 3);
        // The scores leave before the objective, as on BDS.
        board.remove_objective("obj").unwrap();
        let packets = board.take_packets();
        assert_eq!(packets.len(), 2);
        assert_eq!(packets[0].id, packet_id::SET_SCORE);
        assert_eq!(packets[1].id, packet_id::REMOVE_OBJECTIVE);
        // An objective nobody sees leaves alone.
        board.add_objective("hidden", "dummy", None).unwrap();
        board.set_score("hidden", &player("Steve"), 1).unwrap();
        board.remove_objective("hidden").unwrap();
        assert_eq!(board.take_packets().len(), 1);
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = std::env::temp_dir().join(format!("mcrs-scoreboard-{}", std::process::id()));
        let mut board = Scoreboard::default();
        board.add_objective("obj", "dummy", None).unwrap();
        board.set_score("obj", &player("Alex"), 9).unwrap();
        board.save_if_dirty(&dir).unwrap();
        let loaded = Scoreboard::load(&dir);
        assert_eq!(loaded.score("obj", &player("Alex")), Some(9));
        std::fs::remove_file(dir.join(SCOREBOARD_FILE)).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }
}

//! Lien entre les cibles des commandes et les participants du tableau des scores.

use mc_rs_command::SelectorEntity;

use crate::scoreboard::Participant;

/// Participant d'une entité : un joueur par son nom, une autre entité par son identifiant unique.
pub fn participant_of(entity: &SelectorEntity) -> Participant {
    match (&entity.name, entity.is_player) {
        (Some(name), true) => Participant::Player { name: name.clone() },
        _ => Participant::Entity {
            unique_id: entity.unique_id,
        },
    }
}

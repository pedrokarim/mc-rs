//! Mouvements des entités (mobs, items, flèches) regroupés et envoyés une fois par tick de jeu.
//!
//! La physique des mobs, des items et des flèches tourne au tick serveur (100 par seconde). Avant, chaque tick
//! envoyait le mouvement de chaque entité qui avait bougé à chaque joueur qui la voyait : 100 MoveActorAbsolute
//! et 100 SetActorMotion par seconde et par entité, avec trois compressions zlib par entité et par tick. PMMP
//! (`Entity::updateMovement`, appelé par `Entity::onUpdate` à chaque tick de jeu) et BDS n'envoient le mouvement
//! qu'une fois par tick de jeu, 20 par seconde. Ici, la dernière position de chaque entité est gardée et
//! diffusée au tick de jeu suivant ; une entité disparue entre-temps n'est pas renvoyée.

use std::collections::HashMap;

/// Dernier mouvement d'une entité, en attente du tick de jeu.
pub struct PendingMove {
    pub add_packet_id: u32,
    pub add_packet: Vec<u8>,
    pub move_packet: Vec<u8>,
    pub motion_packet: Vec<u8>,
    pub entity_unique_id: i64,
    pub position: [f32; 3],
    pub dimension: i32,
}

/// Mouvements en attente, un par entité (le plus récent).
#[derive(Default)]
pub struct PendingMoves {
    moves: HashMap<i64, PendingMove>,
}

impl PendingMoves {
    /// Garde le mouvement, en remplaçant celui que l'entité avait déjà en attente.
    pub fn push(&mut self, m: PendingMove) {
        self.moves.insert(m.entity_unique_id, m);
    }

    /// Mouvements à envoyer, dans l'ordre des identifiants, pour les entités qui existent encore.
    pub fn take(&mut self, alive: impl Fn(i64) -> bool) -> Vec<PendingMove> {
        let mut out: Vec<PendingMove> = self
            .moves
            .drain()
            .map(|(_, m)| m)
            .filter(|m| alive(m.entity_unique_id))
            .collect();
        out.sort_by_key(|m| m.entity_unique_id);
        out
    }

    pub fn len(&self) -> usize {
        self.moves.len()
    }

    pub fn is_empty(&self) -> bool {
        self.moves.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mv(id: i64, x: f32) -> PendingMove {
        PendingMove {
            add_packet_id: 0,
            add_packet: Vec::new(),
            move_packet: Vec::new(),
            motion_packet: Vec::new(),
            entity_unique_id: id,
            position: [x, 0.0, 0.0],
            dimension: 0,
        }
    }

    #[test]
    fn keeps_only_the_latest_move_per_entity() {
        let mut p = PendingMoves::default();
        for tick in 0..5 {
            p.push(mv(1, tick as f32));
            p.push(mv(2, tick as f32 * 2.0));
        }
        assert_eq!(p.len(), 2);
        let out = p.take(|_| true);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].position[0], 4.0);
        assert_eq!(out[1].position[0], 8.0);
        assert!(p.is_empty());
    }

    #[test]
    fn removed_entities_are_not_sent() {
        let mut p = PendingMoves::default();
        p.push(mv(1, 0.0));
        p.push(mv(2, 0.0));
        let out = p.take(|id| id != 1);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].entity_unique_id, 2);
    }
}

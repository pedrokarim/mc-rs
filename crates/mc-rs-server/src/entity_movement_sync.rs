//! Diffusion des mouvements des mobs aux clients.
//!
//! La physique et l'IA des mobs tournent à chaque tick serveur (100 par seconde), mais le client n'a besoin
//! que d'une position par tick de jeu (20 par seconde), et seulement quand elle a changé. Ce module garde la
//! dernière position calculée de chaque mob et, à chaque tick de jeu, ne diffuse que ce qui a bougé :
//!
//! - seuils de PMMP `Entity::updateMovement` : position (distance² > 0,0001), rotation (somme des carrés des
//!   écarts d'angles > 1), arrêt du mob (vitesse redevenue nulle) ;
//! - paquet de BDS : `MoveActorDelta`, avec seulement les coordonnées et les angles qui ont changé (relevé sur
//!   BDS 1.26.66.1 : un cochon qui marche sur du plat reçoit X et Z, jamais Y, une fois par tick de jeu) ;
//! - pas de `SetActorMotion` pour la marche : BDS n'en envoie aucun pour un mob qui erre (0 sur 20 s et cinq
//!   cochons), le client interpole les positions. Les impulsions (recul, explosion) gardent leur propre
//!   envoi.
//!
//! Les téléportations partent aussitôt en `MoveActorAbsolute` avec le drapeau de téléportation.
//!
//! Mesure : `bds-capture parity`, suite `mobs`, harnais `cochons-errants` (dev-docs/38-PARITE-BDS.md).

use std::collections::HashMap;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{angle_byte, MoveActorAbsolute, MoveActorDelta};

/// PMMP `Entity::updateMovement` : `$diffPosition > 0.0001`.
const POSITION_THRESHOLD_SQ: f32 = 0.0001;
/// PMMP `Entity::updateMovement` : `$diffRotation > 1.0`.
const ROTATION_THRESHOLD_SQ: f32 = 1.0;
/// Écart en deçà duquel une coordonnée est considérée inchangée (bruit des flottants).
const AXIS_EPSILON: f32 = 1e-5;

/// État d'un mob à la fin d'un tick serveur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MovementSample {
    pub unique_id: i64,
    pub runtime_id: u64,
    pub position: [f32; 3],
    /// Tangage, lacet, lacet de la tête.
    pub rotation: [f32; 3],
    pub velocity: [f32; 3],
    pub on_ground: bool,
    pub teleport: bool,
}

/// Paquet de mouvement à diffuser aux joueurs qui voient l'entité, avec son AddActor (pour un joueur qui
/// la voit apparaître) et sa dimension.
pub struct OutgoingMovement {
    pub unique_id: i64,
    pub position: [f32; 3],
    pub dimension: i32,
    pub add_packet: Vec<u8>,
    pub packet_id: u32,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, Copy)]
struct Sent {
    position: [f32; 3],
    rotation: [f32; 3],
    velocity: [f32; 3],
    /// Dernier tick de jeu où un état a été reçu (purge des entités disparues).
    seen: u64,
}

struct Pending {
    sample: MovementSample,
    add_packet: Vec<u8>,
    dimension: i32,
}

/// Au-delà de ce nombre de ticks de jeu sans nouvel état, l'entité est oubliée (mob disparu, ou immobile :
/// son prochain mouvement repartira avec toutes les coordonnées).
const FORGET_AFTER_GAME_TICKS: u64 = 600;

#[derive(Default)]
pub struct EntityMovementSync {
    sent: HashMap<i64, Sent>,
    pending: HashMap<i64, Pending>,
    game_ticks: u64,
}

impl EntityMovementSync {
    pub fn new() -> Self {
        Self::default()
    }

    /// Retient le dernier état calculé d'un mob ; une téléportation demandée pendant le tick de jeu reste
    /// demandée.
    pub fn record(&mut self, sample: MovementSample, add_packet: Vec<u8>, dimension: i32) {
        let teleport = sample.teleport
            || self
                .pending
                .get(&sample.unique_id)
                .is_some_and(|p| p.sample.teleport);
        self.pending.insert(
            sample.unique_id,
            Pending {
                sample: MovementSample { teleport, ..sample },
                add_packet,
                dimension,
            },
        );
    }

    /// À appeler à chaque tick serveur : renvoie les paquets à diffuser quand `game_tick` est vrai (tick
    /// de jeu de `tick_clock`), rien sinon.
    pub fn flush(&mut self, game_tick: bool) -> Vec<OutgoingMovement> {
        if !game_tick {
            return Vec::new();
        }
        self.game_ticks += 1;
        let mut ids: Vec<i64> = self.pending.keys().copied().collect();
        ids.sort_unstable();
        let mut out = Vec::new();
        for id in ids {
            let Some(pending) = self.pending.remove(&id) else {
                continue;
            };
            if let Some((packet_id, payload)) = self.update(pending.sample) {
                out.push(OutgoingMovement {
                    unique_id: id,
                    position: pending.sample.position,
                    dimension: pending.dimension,
                    add_packet: pending.add_packet,
                    packet_id,
                    payload,
                });
            }
        }
        let now = self.game_ticks;
        self.sent
            .retain(|_, s| now - s.seen < FORGET_AFTER_GAME_TICKS);
        out
    }

    /// PMMP `Entity::updateMovement`, paquet de BDS : identifiant et charge du paquet à envoyer.
    fn update(&mut self, s: MovementSample) -> Option<(u32, Vec<u8>)> {
        let now = self.game_ticks;
        if let Some(l) = self.sent.get_mut(&s.unique_id) {
            l.seen = now;
        }
        let last = self.sent.get(&s.unique_id).copied();
        let still = length_sq(s.velocity) == 0.0;
        let (diff_position, diff_rotation, was_still) = match last {
            Some(l) => (
                distance_sq(s.position, l.position),
                (s.rotation[0] - l.rotation[0]).powi(2)
                    + (s.rotation[1] - l.rotation[1]).powi(2)
                    + (s.rotation[2] - l.rotation[2]).powi(2),
                length_sq(l.velocity) == 0.0,
            ),
            None => (f32::MAX, f32::MAX, true),
        };
        let moved = diff_position > POSITION_THRESHOLD_SQ
            || diff_rotation > ROTATION_THRESHOLD_SQ
            || (!was_still && still);
        if !s.teleport && !moved {
            // La vitesse suit même sans envoi, pour détecter l'arrêt au tick suivant.
            if let Some(l) = self.sent.get_mut(&s.unique_id) {
                l.velocity = s.velocity;
            }
            return None;
        }
        self.sent.insert(
            s.unique_id,
            Sent {
                position: s.position,
                rotation: s.rotation,
                velocity: s.velocity,
                seen: now,
            },
        );
        if s.teleport {
            let mut flags = MoveActorAbsolute::FLAG_TELEPORT;
            if s.on_ground {
                flags |= MoveActorAbsolute::FLAG_GROUND;
            }
            let payload = MoveActorAbsolute {
                runtime_entity_id: s.runtime_id,
                position: s.position,
                pitch: s.rotation[0],
                yaw: s.rotation[1],
                head_yaw: s.rotation[2],
                flags,
            }
            .encode();
            return Some((packet_id::MOVE_ACTOR_ABSOLUTE, payload));
        }
        let mut delta = MoveActorDelta {
            runtime_entity_id: s.runtime_id,
            on_ground: s.on_ground,
            ..Default::default()
        };
        for i in 0..3 {
            let changed_position =
                last.is_none_or(|l| (s.position[i] - l.position[i]).abs() > AXIS_EPSILON);
            if changed_position {
                delta.position[i] = Some(s.position[i]);
            }
            let changed_angle =
                last.is_none_or(|l| angle_byte(s.rotation[i]) != angle_byte(l.rotation[i]));
            if changed_angle {
                delta.rotation[i] = Some(s.rotation[i]);
            }
        }
        if delta.position.iter().all(Option::is_none) && delta.rotation.iter().all(Option::is_none)
        {
            // Seuil franchi par cumul de petits écarts sous la précision du réseau : rien de visible.
            return None;
        }
        Some((packet_id::MOVE_ACTOR_DELTA, delta.encode()))
    }
}

fn length_sq(v: [f32; 3]) -> f32 {
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2]
}

fn distance_sq(a: [f32; 3], b: [f32; 3]) -> f32 {
    length_sq([a[0] - b[0], a[1] - b[1], a[2] - b[2]])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(position: [f32; 3], velocity: [f32; 3]) -> MovementSample {
        MovementSample {
            unique_id: 7,
            runtime_id: 7,
            position,
            rotation: [0.0, 90.0, 90.0],
            velocity,
            on_ground: true,
            teleport: false,
        }
    }

    fn record(sync: &mut EntityMovementSync, s: MovementSample) {
        sync.record(s, Vec::new(), 0);
    }

    fn game_tick(sync: &mut EntityMovementSync) -> Vec<OutgoingMovement> {
        sync.flush(true)
    }

    #[test]
    fn one_packet_per_game_tick_with_changed_axes_only() {
        let mut sync = EntityMovementSync::new();
        record(&mut sync, sample([0.5, 200.0, 0.5], [0.0, 0.0, 0.0]));
        game_tick(&mut sync);
        // Cinq ticks serveur de marche vers +X : un seul paquet, au tick de jeu.
        for i in 1..=5 {
            record(
                &mut sync,
                sample([0.5 + 0.05 * i as f32, 200.0, 0.5], [0.05, 0.0, 0.0]),
            );
            let out = sync.flush(i == 5);
            assert_eq!(out.len(), usize::from(i == 5));
            if let Some(p) = out.first() {
                assert_eq!(p.packet_id, packet_id::MOVE_ACTOR_DELTA);
                let expected = MoveActorDelta {
                    runtime_entity_id: 7,
                    position: [Some(0.75), None, None],
                    rotation: [None, None, None],
                    on_ground: true,
                    ..Default::default()
                };
                assert_eq!(p.payload, expected.encode());
            }
        }
    }

    #[test]
    fn small_moves_are_not_sent() {
        let mut sync = EntityMovementSync::new();
        record(&mut sync, sample([0.5, 200.0, 0.5], [0.0, 0.0, 0.0]));
        game_tick(&mut sync);
        record(&mut sync, sample([0.505, 200.0, 0.5], [0.005, 0.0, 0.0]));
        assert!(game_tick(&mut sync).is_empty());
        // Sans nouvel état, rien ne part.
        assert!(game_tick(&mut sync).is_empty());
    }

    #[test]
    fn stopping_sends_the_final_position() {
        let mut sync = EntityMovementSync::new();
        record(&mut sync, sample([0.5, 200.0, 0.5], [0.0, 0.0, 0.0]));
        game_tick(&mut sync);
        record(&mut sync, sample([0.6, 200.0, 0.5], [0.05, 0.0, 0.0]));
        assert_eq!(game_tick(&mut sync).len(), 1);
        // Dernier pas sous le seuil de position, mais le mob s'arrête : PMMP envoie quand même.
        record(&mut sync, sample([0.605, 200.0, 0.5], [0.0, 0.0, 0.0]));
        assert_eq!(game_tick(&mut sync).len(), 1);
    }

    #[test]
    fn teleport_uses_absolute_packet() {
        let mut sync = EntityMovementSync::new();
        record(&mut sync, sample([0.5, 200.0, 0.5], [0.0, 0.0, 0.0]));
        game_tick(&mut sync);
        record(
            &mut sync,
            MovementSample {
                teleport: true,
                ..sample([10.5, 70.0, 3.5], [0.0, 0.0, 0.0])
            },
        );
        record(&mut sync, sample([10.5, 70.0, 3.5], [0.0, 0.0, 0.0]));
        let out = game_tick(&mut sync);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].packet_id, packet_id::MOVE_ACTOR_ABSOLUTE);
    }
}

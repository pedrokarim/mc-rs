//! Sommeil du joueur : PMMP `Player::sleepOn` et `Player::stopSleep`. Le lit (`block/families/ui.rs`, PMMP
//! `Bed::onInteract`) dit où se coucher ; le monde (`crate::sleep`) saute la nuit et réveille tout le monde.

use mc_rs_proto::packets::combat::{self, animate_action};
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::world::SetSpawnPosition;

use super::Connection;
use crate::block::state;
use crate::block::world::BlockWorld;

impl Connection {
    /// Écrit l'état « occupé » du lit en `pos`, si c'est encore un lit (PMMP `Bed::setOccupied` puis
    /// `World::setBlock`). Le pied du lit suit au tick suivant (`Bed::onNearbyBlockChange`).
    fn set_bed_occupied(&self, pos: [i32; 3], occupied: bool) {
        let Ok(mut cache) = self.chunk_cache.lock() else {
            return;
        };
        let mut world = BlockWorld::new(&mut cache);
        let id = world.get(pos);
        if state::short_name(id) != "bed" {
            return;
        }
        if let Some(next) = state::with_bool(id, "occupied_bit", occupied) {
            if next != id {
                world.set(pos, next);
            }
        }
    }

    /// PMMP `Player::sleepOn` : lit occupé, drapeau de sommeil et position du lit dans les métadonnées, point de
    /// réapparition, compte à rebours de 60 ticks du monde.
    pub(super) fn sleep_on(&mut self, head: [i32; 3], responses: &mut Vec<Vec<u8>>) {
        // shortcut: pas d'événement `PlayerBedEnterEvent` pour les plugins, à ajouter avec les événements de lit
        self.set_bed_occupied(head, true);
        self.player.sleeping = Some(head);
        self.player.metadata_dirty = true;

        // `Player::setSpawn` puis `NetworkSession::syncPlayerSpawnPoint`.
        // shortcut: réapparition au-dessus de la tête du lit, sans la recherche d'une place libre de PMMP
        // (`World::getSafeSpawn`), à reprendre quand la réapparition la portera
        let spawn = [
            head[0] as f32 + 0.5,
            head[1] as f32 + 1.0,
            head[2] as f32 + 0.5,
        ];
        let changed = self.spawn_position != spawn;
        self.spawn_position = spawn;
        let packet = SetSpawnPosition {
            spawn_type: 0,
            position: head,
            dimension: 0,
            spawn_position: head,
        }
        .encode();
        responses.push(self.encode_compressed_packet(packet_id::SET_SPAWN_POSITION, &packet));
        // Message du jeu quand le point change (dragonfly `Bed::Activate` ; PMMP n'en envoie pas).
        if changed {
            let text = bed_message("tile.bed.respawnSet");
            responses.push(self.encode_compressed_packet(packet_id::TEXT, &text));
        }

        self.player.sleep_ticks_request = Some(crate::sleep::SLEEP_DELAY);
    }

    /// PMMP `Player::stopSleep` : lit libéré, métadonnées remises, compte à rebours du monde annulé, et
    /// l'animation de réveil pour le joueur.
    pub(crate) fn stop_sleep(&mut self) {
        let Some(pos) = self.player.sleeping.take() else {
            return;
        };
        self.set_bed_occupied(pos, false);
        self.player.metadata_dirty = true;
        self.player.sleep_ticks_request = Some(0);
        self.player.out.to_self.push((
            packet_id::ANIMATE,
            combat::animate(animate_action::STOP_SLEEP, self.entity_runtime_id),
        ));
    }
}

/// Message du lit tel que BDS 1.26.66.1 l'envoie (harnais `survie-blocs/lit-et-nuit` de dev-docs/38-PARITE-BDS.md) :
/// message objet, `{"rawtext":[{"text":"§7"},{"translate":clé}]}` suivi d'un saut de ligne.
pub(super) fn bed_message(key: &str) -> Vec<u8> {
    let json = serde_json::json!({"rawtext": [{"text": "§7"}, {"translate": key}]});
    crate::commands::encode_text(
        crate::commands::text_type::OBJECT,
        "",
        &format!("{json}\n"),
        "",
    )
}

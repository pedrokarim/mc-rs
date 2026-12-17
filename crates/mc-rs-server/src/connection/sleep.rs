//! Sommeil du joueur : PMMP `Player::sleepOn` et `Player::stopSleep`. Le lit (`block/families/ui.rs`, PMMP
//! `Bed::onInteract`) dit où se coucher ; le monde (`crate::sleep`) saute la nuit et réveille tout le monde.

use mc_rs_proto::packets::combat::{self, animate_action};
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::world::{LevelSoundEvent, SetSpawnPosition};

use super::Connection;
use crate::block::state;
use crate::block::world::BlockWorld;

impl Connection {
    /// BDS 1.26.66.1, `0x148a00f30` : un tick par joueur, indépendant de l'heure du monde.
    pub(super) fn tick_time_since_rest(&mut self) {
        if self.gamemode == 3 {
            return;
        }
        self.player.time_since_rest =
            if self.player.sleeping.is_some() || !self.game_rules.bool("doInsomnia") {
                1
            } else {
                self.player.time_since_rest.saturating_add(1)
            };
    }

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
        self.player.time_since_rest = 0;
        self.worlds
            .roster()
            .set_sleeping(self.entity_runtime_id, true);
        self.player.metadata_dirty = true;

        // `Player::setSpawn` puis `NetworkSession::syncPlayerSpawnPoint`. BDS 1.26.66.1 ne prend pas la tête du
        // lit : le point de réapparition est le bloc où se tient le joueur quand il se couche (vingt sondes du banc
        // de parité, le 2026-12-05, depuis chaque côté du lit et depuis l'intérieur de ses deux moitiés, d'où le
        // client le repousse avant le clic), et le joueur y réapparaît au centre. Le paquet donne ce bloc et la
        // tête du lit.
        let (spot, spawn) = self.standing_spawn_point();
        let changed = self.spawn_position != spawn
            || !self.has_personal_spawn
            || self.spawn_dimension != 0
            || self.spawn_anchor.is_some();
        self.spawn_position = spawn;
        self.has_personal_spawn = true;
        self.spawn_dimension = 0;
        self.spawn_anchor = None;
        let packet = SetSpawnPosition {
            spawn_type: 0,
            position: spot,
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
        responses.extend(self.lie_down_correction(head));

        self.player.sleep_ticks_request = Some(crate::sleep::SLEEP_DELAY);
    }

    /// Bloc où se tient le joueur et position des yeux au centre de ce bloc : le point de réapparition que posent
    /// le lit et l'ancre chez BDS (le SetSpawnPosition de l'ancre, relevé sur BDS 1.26.70.3, porte aussi le bloc
    /// des pieds du joueur).
    // shortcut: aucune vérification que ce bloc est libre (BDS en fait peut-être une ; aucune sonde ne l'a
    // montrée), à reprendre si un joueur réapparaît dans un bloc plein
    fn standing_spawn_point(&self) -> ([i32; 3], [f32; 3]) {
        let feet = self.feet_position();
        let spot = [
            feet[0].floor() as i32,
            (feet[1] + 1e-3).floor() as i32,
            feet[2].floor() as i32,
        ];
        let spawn = [
            spot[0] as f32 + 0.5,
            spot[1] as f32 + super::PLAYER_EYE_HEIGHT,
            spot[2] as f32 + 0.5,
        ];
        (spot, spawn)
    }

    /// Ancre chargée utilisée dans le Nether, relevé sur BDS 1.26.70.3 (harnais `survie-regles/ancre-nether`) :
    /// SetSpawnPosition (bloc des pieds du joueur, dimension, ancre), message `tile.respawn_anchor.respawnSet` en
    /// gris, son `respawn_anchor.set_spawn` au centre de l'ancre. Un second clic sur la même ancre ne change rien :
    /// BDS renvoie seulement les blocs autour du clic, comme pour un clic sans effet.
    pub(super) fn set_anchor_spawn(
        &mut self,
        anchor: [i32; 3],
        face: i32,
        responses: &mut Vec<Vec<u8>>,
    ) {
        let dimension = self.current_dimension;
        if self.has_personal_spawn
            && self.spawn_dimension == dimension
            && self.spawn_anchor == Some(anchor)
        {
            self.sync_blocks_nearby(anchor, Some(face), responses);
            return;
        }
        let (spot, spawn) = self.standing_spawn_point();
        self.spawn_position = spawn;
        self.has_personal_spawn = true;
        self.spawn_dimension = dimension;
        self.spawn_anchor = Some(anchor);
        let packet = SetSpawnPosition {
            spawn_type: 0,
            position: spot,
            dimension,
            spawn_position: anchor,
        }
        .encode();
        responses.push(self.encode_compressed_packet(packet_id::SET_SPAWN_POSITION, &packet));
        let text = bed_message("tile.respawn_anchor.respawnSet");
        responses.push(self.encode_compressed_packet(packet_id::TEXT, &text));
        self.broadcast_sound_all(LevelSoundEvent::block_sound(
            "respawn_anchor.set_spawn",
            crate::block::world::center(anchor),
            -1,
        ));
    }

    /// L'ancre du point de réapparition est encore là et porte au moins une charge.
    pub(super) fn anchor_is_charged(&self, anchor: [i32; 3]) -> bool {
        let world = self.worlds.arc(self.spawn_dimension);
        let Ok(mut cache) = world.lock() else {
            return false;
        };
        let id = BlockWorld::new(&mut cache).get(anchor);
        state::short_name(id) == "respawn_anchor"
            && state::get_int(id, "respawn_anchor_charge").unwrap_or(0) > 0
    }

    /// Réapparition à l'ancre (relevé sur BDS 1.26.70.3, harnais `survie-regles/ancre-nether`) : après les
    /// Respawn, son `respawn_anchor.deplete` au centre de l'ancre, puis une charge en moins.
    pub(super) fn deplete_spawn_anchor(&mut self, anchor: [i32; 3]) {
        self.broadcast_sound_all(LevelSoundEvent::block_sound(
            "respawn_anchor.deplete",
            crate::block::world::center(anchor),
            -1,
        ));
        let dimension = self.worlds.arc(self.spawn_dimension);
        let Ok(mut cache) = dimension.lock() else {
            return;
        };
        let mut world = BlockWorld::new(&mut cache);
        let id = world.get(anchor);
        let charges = state::get_int(id, "respawn_anchor_charge").unwrap_or(0);
        if let Some(next) = state::with_int(id, "respawn_anchor_charge", (charges - 1).max(0)) {
            world.set(anchor, next);
            world.notify_redstone(anchor);
        }
    }

    /// PMMP `Player::stopSleep` : lit libéré, métadonnées remises, compte à rebours du monde annulé, et
    /// l'animation de réveil pour le joueur.
    pub(crate) fn stop_sleep(&mut self) {
        self.wake_up(true);
    }

    /// Réveil ; `stand_up` : le joueur est posé à côté du lit (sauf s'il est téléporté ailleurs).
    pub(super) fn wake_up(&mut self, stand_up: bool) {
        let Some(pos) = self.player.sleeping.take() else {
            return;
        };
        self.worlds
            .roster()
            .set_sleeping(self.entity_runtime_id, false);
        if stand_up {
            self.stand_up_beside(pos);
        }
        self.set_bed_occupied(pos, false);
        self.player.metadata_dirty = true;
        self.player.sleep_ticks_request = Some(0);
        self.player.out.to_self.push((
            packet_id::ANIMATE,
            combat::animate(animate_action::STOP_SLEEP, self.entity_runtime_id),
        ));
    }
}

impl Connection {
    /// Au réveil, BDS 1.26.66.1 pose le joueur à côté du lit (`CorrectPlayerMovePrediction`), à la première place
    /// libre de la liste de Java `BedBlock.findStandUpPosition` : côté du lit choisi selon le regard du joueur,
    /// puis le tour du lit. Trois réveils relevés (banc de parité, sondes du lit) tombent sur la première case de
    /// cette liste, pieds 0,1 bloc au-dessus du sol. PMMP laisse le joueur dans le lit.
    // shortcut: ni lits superposés ni place sur le lit lui-même (les deux autres listes de Java), à reprendre si
    // un réveil diffère de BDS
    fn stand_up_beside(&mut self, head: [i32; 3]) {
        let Some(feet) = self.stand_up_position(head) else {
            return;
        };
        let eyes = [feet[0], feet[1] + super::PLAYER_EYE_HEIGHT, feet[2]];
        self.position = eyes;
        self.player.fall_distance = 0.0;
        self.player.teleport_pending = Some(eyes);
        // BDS 1.26.70.3 places the player by a correction (`corrections.rs`); `[movement] correct_beds` off: by a
        // MovePlayer, as before.
        if let Some(correction) = self.stand_up_correction(eyes) {
            self.player.out.to_self.extend(correction);
            return;
        }
        let move_pkt = mc_rs_proto::packets::player::MovePlayer {
            runtime_entity_id: self.entity_runtime_id,
            position: eyes,
            pitch: self.pitch,
            yaw: self.yaw,
            head_yaw: self.head_yaw,
            mode: mc_rs_proto::packets::player::MovePlayer::MODE_TELEPORT,
            on_ground: true,
            riding_runtime_id: 0,
            teleport_cause: mc_rs_proto::packets::player::MovePlayer::TELEPORT_CAUSE_UNKNOWN,
            teleport_source_actor_type: 0,
            tick: self.tick,
        };
        self.player
            .out
            .to_self
            .push((packet_id::MOVE_PLAYER, move_pkt.encode()));
    }

    fn stand_up_position(&self, head: [i32; 3]) -> Option<[f32; 3]> {
        let Ok(mut cache) = self.chunk_cache.lock() else {
            return None;
        };
        let world = BlockWorld::new(&mut cache);
        let id = world.get(head);
        if state::short_name(id) != "bed" {
            return None;
        }
        let dir = crate::block::facing::from_swne_value(state::get_int(id, "direction")?)?.offset();
        // `Direction::getClockWise` sur le plan horizontal : nord → est → sud → ouest.
        let clockwise = [-dir[2], 0, dir[0]];
        let yaw = self.yaw.to_radians();
        let facing = (clockwise[0] as f32) * -yaw.sin() + (clockwise[2] as f32) * yaw.cos();
        let side = if facing > 0.0 {
            [-clockwise[0], 0, -clockwise[2]]
        } else {
            clockwise
        };
        let (s, d) = ((side[0], side[2]), (dir[0], dir[2]));
        // Java `bedSurroundStandUpOffsets`, depuis la tête du lit.
        let offsets = [
            (s.0, s.1),
            (s.0 - d.0, s.1 - d.1),
            (s.0 - 2 * d.0, s.1 - 2 * d.1),
            (-2 * d.0, -2 * d.1),
            (-s.0 - 2 * d.0, -s.1 - 2 * d.1),
            (-s.0 - d.0, -s.1 - d.1),
            (-s.0, -s.1),
            (-s.0 + d.0, -s.1 + d.1),
            (d.0, d.1),
            (s.0 + d.0, s.1 + d.1),
        ];
        let free = |p: [i32; 3]| {
            let id = world.get(p);
            !crate::block::physics::is_solid(id)
                && !crate::liquid_flow::Liquid::from_id(id)
                    .is_some_and(|l| l.kind == crate::liquid_flow::Kind::Lava)
        };
        offsets.iter().find_map(|&(ox, oz)| {
            let p = [head[0] + ox, head[1], head[2] + oz];
            let ground = crate::block::physics::is_solid(world.get([p[0], p[1] - 1, p[2]]));
            (ground && free(p) && free([p[0], p[1] + 1, p[2]]))
                .then(|| [p[0] as f32 + 0.5, p[1] as f32 + 0.1, p[2] as f32 + 0.5])
        })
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

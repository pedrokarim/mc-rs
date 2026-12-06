//! Changement de dimension côté connexion (overworld ↔ nether ↔ end).
//!
//! Séquence relevée sur BDS 1.26.66.1 (arrivée dans l'End, passage d'un portail du Nether) :
//!   ChangeDimension (position des pieds) → NetworkChunkPublisherUpdate → (chunks)
//!   → MovePlayer (mode « reset », position des yeux) → PlayerAction(DIMENSION_CHANGE_ACK).
//! C'est le serveur qui envoie l'ack de fin. Par un portail, BDS envoie avant ChangeDimension un `Event`
//! `PortalUsed` (départ, arrivée) ; après ChangeDimension vient toujours le compte des joueurs endormis
//! (`LevelEventGeneric` 9801), qu'il envoie aussi à la connexion et à la mort.
//!
//! Le cœur du design (DIM-C) : `self.chunk_cache` est réassigné vers le cache de la
//! dimension cible (`self.worlds.arc(target)`), si bien que tout le code chunk
//! per-connexion (order_chunks / send_chunk_batch / get_block …) opère ensuite
//! automatiquement sur le bon monde.

use mc_rs_proto::packets::chunks::NetworkChunkPublisherUpdate;
use mc_rs_proto::packets::dimension::{ChangeDimension, PlayerAction, ShowCredits};
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::MovePlayer;
use mc_rs_proto::packets::telemetry::PortalUsedEvent;
use tracing::info;

use super::Connection;
use crate::combat_packets::{self, respawn_state};

/// Position d'attente d'une réapparition dans une autre dimension (ChangeDimension et premier Respawn de BDS).
const RESPAWN_PENDING_POSITION: [f32; 3] = [0.0, 32767.0, 0.0];

/// Ticks de jeu entre le ChangeDimension d'un portail du Nether sans portail d'arrivée et le MovePlayer qui pose
/// le joueur dans le portail construit : 3,3 s chez BDS 1.26.66.1 (portail de l'Overworld en (1176, 120, 24)).
// shortcut: un seul relevé complet, à remesurer sur d'autres terrains si l'attente de BDS dépend du chargement
const NEW_PORTAL_ARRIVAL_TICKS: u32 = 66;

/// Passage par un portail du Nether sans portail connu à l'arrivée : BDS envoie le ChangeDimension au point
/// visé, construit le portail, puis pose le joueur dedans [`NEW_PORTAL_ARRIVAL_TICKS`] plus tard.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PendingPortalArrival {
    ticks_left: u32,
    /// Point visé (position des yeux traduite dans la dimension d'arrivée).
    target: [f32; 3],
}

impl Connection {
    /// Transfère le joueur vers `target_dim` à `position` (position des yeux).
    /// No-op si déjà dans la dimension cible. Renvoie les batches à envoyer.
    ///
    /// `safe_scan` : si vrai, on cherche un Y sûr à (x,z) dans la dimension cible
    /// (commande `/dimension`). Les portails passent `false` car ils fournissent
    /// déjà une position d'arrivée exacte (à l'intérieur du portail destination).
    pub fn change_dimension(
        &mut self,
        target_dim: i32,
        position: [f32; 3],
        safe_scan: bool,
    ) -> Vec<Vec<u8>> {
        self.change_dimension_as(target_dim, position, safe_scan, false, false)
    }

    /// Passage par un portail (Nether, entrée dans l'End) : [`Self::change_dimension`] précédé de l'`Event`
    /// `PortalUsed`, comme BDS.
    fn change_dimension_through_portal(
        &mut self,
        target_dim: i32,
        position: [f32; 3],
    ) -> Vec<Vec<u8>> {
        self.change_dimension_as(target_dim, position, false, false, true)
    }

    /// Portail du Nether vers un point sans portail : relevé sur BDS 1.26.66.1, ChangeDimension au bloc visé
    /// (x et z arrondis vers le bas, la hauteur des yeux du joueur prise comme celle des pieds : (147, 121,62, 3)
    /// depuis (1176,5, 121,62, 24,5)), chunks autour de ce point, puis ni MovePlayer ni ack avant que le portail
    /// soit construit (`tick_portal_arrival`).
    fn change_dimension_to_new_portal(
        &mut self,
        target_dim: i32,
        target: [f32; 3],
    ) -> Vec<Vec<u8>> {
        let point = [
            target[0].floor(),
            target[1] + super::PLAYER_EYE_HEIGHT,
            target[2].floor(),
        ];
        let responses = self.change_dimension_inner(target_dim, point, false, false, true, false);
        self.pending_portal_arrival = Some(PendingPortalArrival {
            ticks_left: NEW_PORTAL_ARRIVAL_TICKS,
            target,
        });
        responses
    }

    /// Fin de [`Self::change_dimension_to_new_portal`] : au bout de l'attente, le portail d'arrivée est construit
    /// et le joueur y est posé (MovePlayer « reset » suivi de l'ack, comme BDS).
    pub(super) fn tick_portal_arrival(&mut self) -> Vec<Vec<u8>> {
        let Some(pending) = self.pending_portal_arrival.as_mut() else {
            return Vec::new();
        };
        pending.ticks_left = pending.ticks_left.saturating_sub(1);
        if pending.ticks_left > 0 {
            return Vec::new();
        }
        let target = pending.target;
        self.pending_portal_arrival = None;
        let feet = self.build_arrival_portal(self.current_dimension, target);
        let eye = [feet[0], feet[1] + super::PLAYER_EYE_HEIGHT, feet[2]];
        self.position = eye;
        self.player.teleport_pending = Some(eye);
        // Les chunks du portail, déjà envoyés autour du point visé, repartent avec le portail ; le cadre tient
        // dans un carré de 4 blocs autour du point des pieds.
        // shortcut: les autres joueurs de la dimension qui voient ces chunks ne reçoivent pas les blocs du
        // portail, à brancher sur la diffusion des blocs changés quand deux joueurs passeront ensemble
        let [fx, fz] = [feet[0].floor() as i32, feet[2].floor() as i32];
        for cx in (fx - 4) >> 4..=(fx + 4) >> 4 {
            for cz in (fz - 4) >> 4..=(fz + 4) >> 4 {
                self.sent_chunks.remove(&(cx, cz));
            }
        }
        let mut responses = Vec::new();
        let [px, py, pz] = eye.map(|v| v.floor() as i32);
        self.last_chunk_x = px >> 4;
        self.last_chunk_z = pz >> 4;
        let publisher = NetworkChunkPublisherUpdate {
            position: [px, py, pz],
            radius: (self.view_distance * 16) as u32,
        };
        responses.push(self.encode_compressed_packet(
            packet_id::NETWORK_CHUNK_PUBLISHER_UPDATE,
            &publisher.encode(),
        ));
        self.order_chunks();
        self.chunk_order_countdown = u32::MAX;
        responses.extend(self.send_chunk_batch());
        responses.push(self.arrival_move_player(eye));
        let ack = PlayerAction::dimension_change_ack(self.entity_runtime_id);
        responses.push(self.encode_compressed_packet(packet_id::PLAYER_ACTION, &ack.encode()));
        info!(
            "[{}] portail d'arrivée construit, joueur en {:?}",
            self.addr, eye
        );
        responses
    }

    /// MovePlayer (mode « reset ») qui pose le joueur à `position` (yeux) à l'arrivée dans une dimension.
    fn arrival_move_player(&mut self, position: [f32; 3]) -> Vec<u8> {
        let arrival = MovePlayer {
            runtime_entity_id: self.entity_runtime_id,
            position,
            pitch: self.pitch,
            yaw: self.yaw,
            head_yaw: self.head_yaw,
            mode: 1,
            on_ground: true,
            riding_runtime_id: 0,
            teleport_cause: 0,
            teleport_source_actor_type: 0,
            tick: self.tick,
        };
        self.encode_compressed_packet(packet_id::MOVE_PLAYER, &arrival.encode())
    }

    /// Compte des joueurs endormis (`LevelEventGeneric` 9801), envoyé par BDS après chaque ChangeDimension, à la
    /// connexion et à la mort.
    pub(super) fn sleeping_players_packet(&self) -> Vec<u8> {
        self.worlds.roster().sleeping_players().encode()
    }

    /// Le joueur quitte le serveur : il sort du compte des joueurs.
    pub fn leave_roster(&self) {
        self.worlds.roster().leave(self.entity_runtime_id);
    }

    /// [`Self::change_dimension`], avec le drapeau `respawn` de ChangeDimension (BDS le met à la sortie de
    /// l'End, qui renvoie au point de réapparition) et `portal` pour un passage de portail.
    fn change_dimension_as(
        &mut self,
        target_dim: i32,
        position: [f32; 3],
        safe_scan: bool,
        respawn: bool,
        portal: bool,
    ) -> Vec<Vec<u8>> {
        self.change_dimension_inner(target_dim, position, safe_scan, respawn, portal, true)
    }

    /// Corps de [`Self::change_dimension_as`] ; `arrive` : le joueur est posé tout de suite (MovePlayer et ack),
    /// sinon il attend son portail d'arrivée.
    fn change_dimension_inner(
        &mut self,
        target_dim: i32,
        position: [f32; 3],
        safe_scan: bool,
        respawn: bool,
        portal: bool,
        arrive: bool,
    ) -> Vec<Vec<u8>> {
        if target_dim == self.current_dimension {
            return Vec::new();
        }
        let mut responses = Vec::new();
        // La fenêtre d'un bloc de l'ancienne dimension se ferme.
        self.close_current_window(&mut responses);
        // Retour par réapparition (sortie de l'End après le générique) : BDS 1.26.66.1 envoie d'abord un
        // Respawn « recherche du point » à la position quittée.
        if respawn {
            let searching =
                combat_packets::encode_respawn(self.position, respawn_state::SEARCHING_FOR_SPAWN);
            responses.push(self.encode_compressed_packet(packet_id::RESPAWN, &searching));
        }
        if portal {
            let event = PortalUsedEvent {
                actor_unique_id: self.entity_runtime_id as i64,
                from_dimension: self.current_dimension,
                to_dimension: target_dim,
            };
            responses.push(
                self.encode_compressed_packet(packet_id::LEGACY_TELEMETRY_EVENT, &event.encode()),
            );
        }

        // 1. Bascule le monde courant AVANT de calculer la position d'arrivée.
        self.current_dimension = target_dim;
        self.chunk_cache = self.worlds.arc(target_dim);
        let position = if safe_scan {
            self.safe_arrival_position(target_dim, position)
        } else {
            position
        };
        self.position = position;
        // Les entrées encore en route depuis l'ancienne dimension sont ignorées jusqu'à l'arrivée.
        self.player.teleport_pending = Some(position);
        self.sent_chunks.clear();
        self.chunk_load_queue.clear();
        self.visible_entities.clear();

        let px = position[0] as i32;
        let py = position[1] as i32;
        let pz = position[2] as i32;
        self.last_chunk_x = px >> 4;
        self.last_chunk_z = pz >> 4;

        // 2. ChangeDimension, à la position des pieds (BDS : (100, 50, 0) à l'arrivée dans l'End). Pour une
        // réapparition, BDS envoie la position d'attente (0, 32767, 0), redite par un second Respawn.
        let change_position = if respawn {
            RESPAWN_PENDING_POSITION
        } else {
            [
                position[0],
                position[1] - super::PLAYER_EYE_HEIGHT,
                position[2],
            ]
        };
        // Écran de chargement numéroté par joueur (0, 1, 2 chez BDS 1.26.66.1), aucun pour une réapparition.
        let loading_screen_id = (!respawn).then(|| {
            self.loading_screens += 1;
            self.loading_screens - 1
        });
        let change = ChangeDimension {
            dimension: target_dim,
            position: change_position,
            respawn,
            loading_screen_id,
        };
        responses
            .push(self.encode_compressed_packet(packet_id::CHANGE_DIMENSION, &change.encode()));
        let sleeping = self.sleeping_players_packet();
        responses.push(self.encode_compressed_packet(packet_id::LEVEL_EVENT_GENERIC, &sleeping));
        if respawn {
            let pending = combat_packets::encode_respawn(
                RESPAWN_PENDING_POSITION,
                respawn_state::SEARCHING_FOR_SPAWN,
            );
            responses.push(self.encode_compressed_packet(packet_id::RESPAWN, &pending));
        }

        // 3. NetworkChunkPublisherUpdate centré sur la nouvelle position.
        let publisher = NetworkChunkPublisherUpdate {
            position: [px, py, pz],
            radius: (self.view_distance * 16) as u32,
        };
        responses.push(self.encode_compressed_packet(
            packet_id::NETWORK_CHUNK_PUBLISHER_UPDATE,
            &publisher.encode(),
        ));

        // 4. Premier batch de chunks ; le reste streame via send_queued_chunks.
        self.order_chunks();
        self.chunk_order_countdown = u32::MAX;
        responses.extend(self.send_chunk_batch());

        // 5. Réapparition : Respawn « prêt » au point trouvé (BDS l'envoie juste avant l'ack).
        let ack = PlayerAction::dimension_change_ack(self.entity_runtime_id);
        if respawn {
            let ready = combat_packets::encode_respawn(position, respawn_state::READY_TO_SPAWN);
            responses.push(self.encode_compressed_packet(packet_id::RESPAWN, &ready));
            responses.push(self.encode_compressed_packet(packet_id::PLAYER_ACTION, &ack.encode()));
        }

        // 6. MovePlayer (mode « reset ») à la position d'arrivée, puis l'ack (déjà envoyé pour une
        // réapparition). BDS 1.26.66.1 n'envoie ni StopSound ni PlayStatus(PlayerSpawn) au changement de
        // dimension.
        if !arrive {
            info!(
                "[{}] dimension change → {} at {:?}, portail d'arrivée en attente",
                self.addr, target_dim, position
            );
            return responses;
        }
        let arrival = self.arrival_move_player(position);
        responses.push(arrival);

        if !respawn {
            responses.push(self.encode_compressed_packet(packet_id::PLAYER_ACTION, &ack.encode()));
        }

        info!(
            "[{}] dimension change → {} at {:?}",
            self.addr, target_dim, position
        );
        responses
    }

    /// Joueur mort hors de l'Overworld qui clique sur « Réapparaître » : avant les deux Respawn, BDS 1.26.66.1
    /// le fait passer dans l'Overworld (harnais `dimensions/mort-dans-le-nether`). Premier temps : le joueur
    /// passe dans l'Overworld, pour que le point de réapparition y soit cherché (`respawn_target`, `spawnRadius`).
    pub(super) fn enter_overworld_for_respawn(&mut self, responses: &mut Vec<Vec<u8>>) {
        self.close_current_window(responses);
        self.current_dimension = 0;
        self.chunk_cache = self.worlds.arc(0);
        self.sent_chunks.clear();
        self.chunk_load_queue.clear();
        self.visible_entities.clear();
        self.last_chunk_x = (self.position[0].floor() as i32) >> 4;
        self.last_chunk_z = (self.position[2].floor() as i32) >> 4;
    }

    /// Second temps de [`Self::enter_overworld_for_respawn`] : ChangeDimension au bloc annoncé par le Respawn
    /// « recherche du point », sans drapeau `respawn`, suivi du compte des joueurs endormis, des chunks autour de
    /// la position de la mort et de l'ack. Pas de MovePlayer : la réapparition déplace le joueur.
    pub(super) fn send_respawn_dimension_change(
        &mut self,
        spawn_block: [f32; 3],
        responses: &mut Vec<Vec<u8>>,
    ) {
        let [px, py, pz] = self.position.map(|v| v.floor() as i32);
        let change = ChangeDimension {
            dimension: 0,
            position: spawn_block,
            respawn: false,
            loading_screen_id: None,
        };
        responses
            .push(self.encode_compressed_packet(packet_id::CHANGE_DIMENSION, &change.encode()));
        let sleeping = self.sleeping_players_packet();
        responses.push(self.encode_compressed_packet(packet_id::LEVEL_EVENT_GENERIC, &sleeping));
        let publisher = NetworkChunkPublisherUpdate {
            position: [px, py, pz],
            radius: (self.view_distance * 16) as u32,
        };
        responses.push(self.encode_compressed_packet(
            packet_id::NETWORK_CHUNK_PUBLISHER_UPDATE,
            &publisher.encode(),
        ));
        self.order_chunks();
        self.chunk_order_countdown = u32::MAX;
        responses.extend(self.send_chunk_batch());
        let ack = PlayerAction::dimension_change_ack(self.entity_runtime_id);
        responses.push(self.encode_compressed_packet(packet_id::PLAYER_ACTION, &ack.encode()));
        info!(
            "[{}] réapparition dans l'Overworld depuis la dimension quittée",
            self.addr
        );
    }

    /// Trouve une position d'arrivée sûre à (x,z) dans `dim` : descend depuis le
    /// haut jusqu'à 2 blocs d'air superposés au-dessus d'un bloc solide (ni air, ni
    /// lave). Renvoie la position des yeux (pieds + 1.62). Retombe sur `hint` si rien.
    fn safe_arrival_position(&mut self, dim: i32, hint: [f32; 3]) -> [f32; 3] {
        use crate::world::block_registry::BLOCKS;

        let (min_y, max_y) = crate::dimensions::DimensionId::from_id(dim)
            .map(|d| (d.min_y(), d.max_y()))
            .unwrap_or((-64, 320));
        let fx = hint[0].floor() as i32;
        let fz = hint[2].floor() as i32;

        let feet = {
            let mut cache = self.chunk_cache.lock().unwrap();
            let mut found = None;
            let mut y = max_y - 2;
            while y > min_y {
                let here = cache.get_block(fx, y, fz);
                let above = cache.get_block(fx, y + 1, fz);
                let below = cache.get_block(fx, y - 1, fz);
                if here == BLOCKS.air
                    && above == BLOCKS.air
                    && below != BLOCKS.air
                    && below != BLOCKS.lava
                    && below != BLOCKS.water
                {
                    found = Some(y);
                    break;
                }
                y -= 1;
            }
            found
        };

        match feet {
            Some(y) => [hint[0], y as f32 + 1.62, hint[2]],
            None => hint,
        }
    }

    /// Vérifie chaque tick si le joueur se tient dans un bloc de portail Nether ;
    /// avance le timer et déclenche le transfert OW↔Nether le cas échéant.
    /// À appeler depuis le handler de mouvement.
    pub(super) fn check_nether_portal(&mut self) -> Vec<Vec<u8>> {
        use crate::world::nether_portal_build::is_portal_block;

        let fx = self.position[0].floor() as i32;
        let fz = self.position[2].floor() as i32;
        let feet_y = (self.position[1] - 1.62).floor() as i32;
        let eye_y = self.position[1].floor() as i32;

        // Chunk pas encore arrivé (juste après une téléportation) : pas de portail, sans le générer.
        let in_portal = {
            let mut cache = self.chunk_cache.lock().unwrap();
            cache.is_loaded(fx, fz)
                && (is_portal_block(&mut cache, fx, feet_y, fz)
                    || is_portal_block(&mut cache, fx, eye_y, fz))
        };

        if !in_portal {
            self.portal_state.leave_portal();
            return Vec::new();
        }

        // Synchronise la dimension de référence avant de ticker.
        if let Some(d) = crate::dimensions::DimensionId::from_id(self.current_dimension) {
            self.portal_state.last_dimension = d;
        }
        match self.portal_state.tick_in_portal() {
            Some(target) => self.nether_portal_teleport(target.as_id()),
            None => Vec::new(),
        }
    }

    /// Téléporte le joueur via un portail Nether : applique le ratio 1:8, crée un
    /// portail à la destination, et lance la séquence de changement de dimension
    /// avec une position d'arrivée exacte (à l'intérieur du portail destination).
    fn nether_portal_teleport(&mut self, target_dim: i32) -> Vec<Vec<u8>> {
        use crate::nether_portal::translate_position;
        use crate::world::portal_records::record_at;

        let from = crate::dimensions::DimensionId::from_id(self.current_dimension)
            .unwrap_or(crate::dimensions::DimensionId::Overworld);
        let to = crate::dimensions::DimensionId::from_id(target_dim)
            .unwrap_or(crate::dimensions::DimensionId::Overworld);
        let translated = translate_position(from, to, self.position);
        let fx = translated[0].floor() as i32;
        let fz = translated[2].floor() as i32;

        // Portail de départ, retenu comme le fait BDS pour le retour.
        let source = {
            let fx = self.position[0].floor() as i32;
            let fz = self.position[2].floor() as i32;
            let feet = (self.position[1] - 1.62).floor() as i32;
            let mut cache = self.chunk_cache.lock().unwrap();
            record_at(&mut cache, self.current_dimension, fx, feet, fz)
                .or_else(|| record_at(&mut cache, self.current_dimension, fx, feet + 1, fz))
        };
        let portals = self.worlds.portals().clone();
        let mut portals = portals.lock().unwrap();
        if let Some(source) = source {
            portals.add(source);
        }
        // Portail connu le plus proche du point visé : le joueur y passe tout de suite. Sinon le portail est
        // construit après le changement de dimension, comme chez BDS.
        let known = portals.find(target_dim, [fx, fz]).map(|record| {
            let [x, _, z] = record.arrival([fx, fz]);
            [x, record.tp_y as f32, z]
        });
        drop(portals);

        match known {
            Some(feet) => {
                let eye = [feet[0], feet[1] + 1.62, feet[2]];
                self.change_dimension_through_portal(target_dim, eye)
            }
            None => self.change_dimension_to_new_portal(target_dim, translated),
        }
    }

    /// Construit le portail d'arrivée près de `target` (position des yeux traduite) dans `dimension` et le
    /// retient ; renvoie la position des pieds dans le portail.
    fn build_arrival_portal(&mut self, dimension: i32, target: [f32; 3]) -> [f32; 3] {
        use crate::world::nether_portal_build::create_portal;
        use crate::world::portal_records::record_at;

        let fx = target[0].floor() as i32;
        let fz = target[2].floor() as i32;
        let target_arc = self.worlds.arc(dimension);
        let mut cache = target_arc.lock().unwrap();
        // Bloc des pieds au point visé ; la hauteur est ramenée dans la dimension par `create_portal`.
        let feet_y = (target[1] - super::PLAYER_EYE_HEIGHT).floor() as i32;
        let start = rand::random::<u32>() % 4;
        let base = create_portal(&mut cache, dimension, [fx, feet_y, fz], start);
        match record_at(&mut cache, dimension, base[0], base[1], base[2]) {
            Some(record) => {
                let [x, _, z] = record.arrival([fx, fz]);
                let feet = [x, record.tp_y as f32, z];
                self.worlds.portals().lock().unwrap().add(record);
                feet
            }
            None => [base[0] as f32 + 0.5, base[1] as f32, base[2] as f32 + 0.5],
        }
    }

    /// Sortie de l'End par le portail : retour au point de réapparition de l'overworld.
    fn leave_end(&mut self) -> Vec<Vec<u8>> {
        let spawn = self.spawn_position;
        self.change_dimension_as(0, spawn, true, true, true)
    }

    /// ShowCredits du client : fin du générique, le joueur quitte l'End.
    pub(super) fn handle_show_credits(
        &mut self,
        reader: &mut mc_rs_proto::io::ProtoReader,
    ) -> Vec<Vec<u8>> {
        let Ok(credits) = ShowCredits::decode(reader) else {
            return Vec::new();
        };
        if credits.status != ShowCredits::FINISHED || !self.credits_pending {
            return Vec::new();
        }
        self.credits_pending = false;
        self.seen_credits = true;
        if self.current_dimension != 2 {
            return Vec::new();
        }
        self.leave_end()
    }

    /// Portail de l'End : le joueur dont la boîte touche un bloc `end_gateway` part un bloc au-dessus de son
    /// `ExitPortal` (`EndGatewayBlockActor::tick` de BDS, 0x5325a30, et `world::end_gateway_exit`). Un
    /// portail sans sortie (portail naturel des îles extérieures) est d'abord appairé, comme BDS le fait au
    /// premier tick de son block entity. Relevé sur BDS 1.26.66.1 : `SetActorMotion` nul, deux `MovePlayer`
    /// de téléportation identiques, puis `BlockEvent` 1 sur le portail.
    pub(super) fn check_end_gateway(&mut self) -> Vec<Vec<u8>> {
        use crate::world::block_registry::BLOCKS;
        use crate::world::end_gateway_exit;
        use mc_rs_proto::packets::player::SetActorMotion;
        use mc_rs_proto::packets::station::BlockEvent;

        if self.current_dimension != 2 {
            return Vec::new();
        }
        // Boîte du joueur (0,6 × 1,8) ; BDS prend les entités dont la boîte coupe celle du bloc.
        let feet_y = self.position[1] - super::spawn::PLAYER_EYE_HEIGHT;
        let cells = |low: f32, high: f32| low.floor() as i32..=(high.ceil() as i32 - 1);
        let found = {
            let mut cache = self.chunk_cache.lock().unwrap();
            // Distance de simulation de BDS : 4 chunks.
            let chunk = (
                (self.position[0].floor() as i32) >> 4,
                (self.position[2].floor() as i32) >> 4,
            );
            end_gateway_exit::run_pending_checks(&mut cache, chunk, 4);
            let gateway = BLOCKS.get("minecraft:end_gateway");
            let mut hit = None;
            'search: for x in cells(self.position[0] - 0.3, self.position[0] + 0.3) {
                for y in cells(feet_y, feet_y + 1.8) {
                    for z in cells(self.position[2] - 0.3, self.position[2] + 0.3) {
                        if cache.peek_block(x, y, z) == Some(gateway) {
                            hit = Some([x, y, z]);
                            break 'search;
                        }
                    }
                }
            }
            hit.map(|pos| {
                let exit = cache.block_entity(pos).and_then(|be| be.exit_portal);
                let exit = exit.unwrap_or_else(|| {
                    let terrain = crate::world::end_generator::terrain(cache.seed());
                    let pair = end_gateway_exit::pair(&mut cache, &terrain, pos, &mut Vec::new());
                    end_gateway_exit::store_pair(&mut cache, pos, &pair);
                    pair.source_exit
                });
                (pos, exit)
            })
        };
        // shortcut: pas de temps de recharge du portail (20 ticks chez BDS après un passage) ; à ajouter si deux
        // joueurs doivent passer le même portail dans la même seconde.
        let Some((gateway, exit)) = found else {
            return Vec::new();
        };
        let feet = crate::world::end_gateway_exit::arrival_feet(exit);
        let eye = [feet[0], feet[1] + super::spawn::PLAYER_EYE_HEIGHT, feet[2]];
        let motion = SetActorMotion {
            runtime_entity_id: self.entity_runtime_id,
            motion: [0.0; 3],
            tick: self.tick,
        };
        let mut out =
            vec![self.encode_compressed_packet(packet_id::SET_ACTOR_MOTION, &motion.encode())];
        for _ in 0..2 {
            out.extend(self.teleport_with_cause(eye, false, MovePlayer::TELEPORT_CAUSE_UNKNOWN, 0));
        }
        let event = BlockEvent {
            position: gateway,
            event_type: 1,
            event_data: 0,
        };
        out.push(self.encode_compressed_packet(packet_id::BLOCK_EVENT, &event.encode()));
        info!("[{}] portail de l'End {gateway:?} vers {exit:?}", self.addr);
        out
    }

    /// Vérifie si le joueur se tient dans un bloc `end_portal` ; déclenche le voyage
    /// Overworld→End (plateforme) ou End→Overworld (spawn). Pas de timer (Bedrock
    /// téléporte ~immédiatement) ; pas de boucle car l'arrivée n'est pas un portail.
    pub(super) fn check_end_portal(&mut self) -> Vec<Vec<u8>> {
        use crate::world::end_portal_build::is_end_portal_block;

        // Le portail End n'existe qu'en overworld (entrée) et à l'End (sortie).
        if self.current_dimension == 1 {
            return Vec::new();
        }

        let fx = self.position[0].floor() as i32;
        let fz = self.position[2].floor() as i32;
        let feet_y = (self.position[1] - 1.62).floor() as i32;
        let eye_y = self.position[1].floor() as i32;

        // Chunk pas encore arrivé (juste après une téléportation) : pas de portail, sans le générer.
        let in_portal = {
            let mut cache = self.chunk_cache.lock().unwrap();
            cache.is_loaded(fx, fz)
                && (is_end_portal_block(&mut cache, fx, feet_y, fz)
                    || is_end_portal_block(&mut cache, fx, eye_y, fz))
        };
        if !in_portal {
            return Vec::new();
        }

        if self.current_dimension == 2 {
            // End → Overworld. Relevé sur BDS 1.26.66.1 : la première fois, ShowCredits (début) et rien
            // d'autre tant que le client n'a pas répondu ShowCredits (fin) ; ensuite, ChangeDimension
            // vers l'overworld avec `respawn`, au point de réapparition.
            if self.credits_pending {
                return Vec::new();
            }
            if !self.seen_credits {
                self.credits_pending = true;
                let credits = ShowCredits {
                    player_runtime_id: self.entity_runtime_id,
                    status: ShowCredits::START,
                };
                return vec![
                    self.encode_compressed_packet(packet_id::SHOW_CREDITS, &credits.encode())
                ];
            }
            self.leave_end()
        } else {
            // Overworld → End : construit la plateforme et arrive dessus.
            let arrival_feet = {
                let end_arc = self.worlds.arc(2);
                let mut cache = end_arc.lock().unwrap();
                crate::world::end_portal_build::create_end_platform(&mut cache)
            };
            let eye = [arrival_feet[0], arrival_feet[1] + 1.62, arrival_feet[2]];
            self.change_dimension_through_portal(2, eye)
        }
    }
}

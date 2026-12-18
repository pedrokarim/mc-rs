use tracing::{debug, info};

use mc_rs_proto::io::ProtoReader;
use mc_rs_proto::packets::chunks::*;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::*;
use mc_rs_proto::packets::world::*;

use crate::world::block_registry::BLOCKS;

use super::Connection;

impl Connection {
    pub(super) fn handle_player_auth_input(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        // PlayerAuthInput arrive à chaque tick : la première erreur de décodage
        // du processus est journalisée en warn (diagnostic de format face à un
        // client réel), les suivantes en debug.
        static PAI_ERROR_REPORTED: std::sync::atomic::AtomicBool =
            std::sync::atomic::AtomicBool::new(false);
        let report = |what: &str, err: &dyn std::fmt::Display| {
            if !PAI_ERROR_REPORTED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                tracing::warn!("[{}] PlayerAuthInput {}: {}", self.addr, what, err);
            } else {
                tracing::debug!("[{}] PlayerAuthInput {}: {}", self.addr, what, err);
            }
        };
        let pkt = match PlayerAuthInput::decode(reader) {
            Ok(pkt) => pkt,
            Err(e) => {
                report("decode failed", &e);
                return Vec::new();
            }
        };
        if let Some(err) = &pkt.trailing_error {
            report("optional blocks dropped", err);
        }

        // Validate position (anti-cheat basics)
        if !pkt.position[0].is_finite()
            || !pkt.position[1].is_finite()
            || !pkt.position[2].is_finite()
        {
            return Vec::new(); // ignore invalid position
        }
        // The tick and position the client reported, kept even for an input ignored below: server teleports
        // and arrivals in a dimension are corrected from them (`corrections.rs`).
        self.last_input_tick = pkt.tick;
        self.last_input_position = Some(pkt.position);
        // Le point annoncé par ChangeDimension est provisoire jusqu'à l'arrivée dans le portail.
        if self.pending_portal_arrival.is_some() {
            return Vec::new();
        }
        // DimensionChangeDone can also come among the block actions of the input.
        if pkt.block_actions.iter().any(|a| a.action_type == 14) {
            self.on_dimension_loaded();
        }
        if let Some(out) = self.dimension_transit_input(pkt.tick, pkt.position) {
            return out;
        }
        self.tick = pkt.tick;
        let motion_input = super::player_motion::MotionInput {
            tick: pkt.tick,
            position: pkt.position,
            yaw: pkt.yaw,
            pitch: pkt.pitch,
            move_vector: pkt.analogue_move_vector,
            input_flags: pkt.input_flags,
            delta: pkt.delta,
            riding: false,
            before_teleport: false,
        };
        if self.stale_teleport_input(pkt.position) {
            if self.config.movement.simulate_players && self.knockback.is_none() {
                self.player_motion_before_teleport(&motion_input);
            }
            return Vec::new();
        }

        // Anti-fly: if player is moving UP by more than 1.5 blocks per tick,
        // clamp their Y to prevent fly hacking
        let dy = pkt.position[1] - self.position[1];
        // A dead player is not moved: the input sent from the respawn point, before the server has handled the
        // respawn request, is not a jump.
        if dy > 1.5 && self.is_alive() {
            // Player is rising too fast -- clamp Y to max jump height
            let clamped_y = self.position[1] + 1.5;
            self.position = [pkt.position[0], clamped_y, pkt.position[2]];
            // Send correction
            let reset = MovePlayer {
                runtime_entity_id: self.entity_runtime_id,
                position: self.position,
                pitch: pkt.pitch,
                yaw: pkt.yaw,
                head_yaw: pkt.head_yaw,
                mode: 1, // reset
                on_ground: false,
                riding_runtime_id: 0,
                teleport_cause: 0,
                teleport_source_actor_type: 0,
                tick: self.tick,
            };
            return vec![self.encode_compressed_packet(packet_id::MOVE_PLAYER, &reset.encode())];
        }

        // Drapeaux d'entrée (sprint, accroupi, nage, vol plané, saut), traités avant le
        // mouvement comme chez PMMP (`connection/player_input.rs`).
        self.handle_input_flags(pkt.input_flags);

        // Monture : position et entrées transmises à `entity_interact::riding`.
        let riding = crate::entity_interact::riding::on_auth_input(
            &mut self.entity_link,
            crate::entity_interact::RiderInput {
                position: pkt.position,
                yaw: pkt.yaw,
                vehicle_rotation: pkt.vehicle_rotation,
                predicted_vehicle: pkt.client_predicted_vehicle,
                move_forward: pkt.move_vec_z,
            },
            (pkt.input_flags >> 27) & 1 == 1,
            self.config.movement.simulate_boats.then_some(
                crate::entity_interact::boat_motion::BoatInput {
                    tick: pkt.tick,
                    position: pkt.position,
                    move_vector: [pkt.move_vec_x, pkt.move_vec_z],
                    input_flags: pkt.input_flags,
                },
            ),
        );
        // In a vehicle that the client predicts, the input carries the vehicle's position: the player's eyes are on its
        // seat.
        let reported = match pkt.client_predicted_vehicle {
            Some(_) if riding != 0 => crate::entity_interact::riding::rider_eyes(
                &self.entity_link,
                pkt.position,
                pkt.vehicle_rotation.map_or(pkt.yaw, |r| r[1]),
            ),
            _ => pkt.position,
        };

        // Un mouvement vers un chunk pas encore chargé est accepté, comme sur BDS. Relevé avec `bds-capture load`
        // (scénario vol-30) : les bots de BDS envoient un quart de leurs entrées depuis un chunk qu'ils n'ont pas
        // encore reçu, et BDS ne les corrige presque jamais. PMMP annule ce mouvement (`Player::handleMovement`,
        // `isInLoadedTerrain`) ; mc-rs faisait de même et ramenait les joueurs en arrière à chaque entrée tant
        // que leurs chunks n'étaient pas prêts (40-PERFORMANCE.md). Les lectures de blocs qui suivent un
        // mouvement (blocs traversés, chute, suffocation, portails) ne chargent pas de chunk : une génération sur
        // place bloquerait la boucle principale. Le chunk où entre le joueur passe en tête des workers
        // (`send_chunk_batch`, priorité à la distance).
        let mut responses = Vec::new();
        // During a knockback the server follows the player's body and may correct the client
        // (`connection/knockback.rs`): the position kept is then the server's.
        let mut position = reported;
        let mut corrected_on_ground = None;
        let input = super::knockback::KnockbackInput {
            tick: pkt.tick,
            position: reported,
            move_vector: [pkt.move_vec_x, pkt.move_vec_z],
            input_flags: pkt.input_flags,
            riding: riding != 0,
        };
        // shortcut: un recul suit `knockback.rs` et la marche `player_motion.rs` ; avec le corps commun, la suite `reculs`
        // dépend de la phase d'envoi du bot (hauteur reprise du client), à reprendre avec un bot qui y envoie ses entrées
        // aussitôt et des relevés BDS refaits (doc 44, « Joueur à pied »).
        let moved = if self.config.movement.simulate_players && self.knockback.is_none() {
            self.player_motion_input(&super::player_motion::MotionInput {
                position: reported,
                riding: riding != 0,
                ..motion_input
            })
        } else {
            self.knockback_input(&input)
        };
        if let Some((eyes, on_ground, correction)) = moved {
            position = eyes;
            corrected_on_ground = Some(on_ground);
            responses.push(correction);
        }
        // Épuisement du déplacement (PMMP `Player::processMostRecentMovements` : 0.01 par bloc
        // en sprint, rien en marchant).
        let horizontal = {
            let dx = position[0] - self.position[0];
            let dz = position[2] - self.position[2];
            (dx * dx + dz * dz).sqrt()
        };
        if horizontal > 0.0 && self.is_sprinting {
            self.hunger.exhaust(&mut self.attributes, 0.01 * horizontal);
        }
        let moved_dy = position[1] - self.position[1];

        // Update player position
        // Au sol : collision verticale sans montée (drapeau `VerticalCollision`, gophertunnel
        // `InputFlagVerticalCollision` = 50 ; heurter un plafond en montant ne compte pas).
        let vertical_collision = (pkt.input_flags >> 50) & 1 == 1;
        self.on_ground =
            corrected_on_ground.unwrap_or(vertical_collision && position[1] <= self.position[1]);
        self.position = position;
        self.pitch = pkt.pitch;
        self.yaw = pkt.yaw;
        self.head_yaw = pkt.head_yaw;
        // Blocs traversés et chute (`connection/health.rs`).
        self.on_player_moved(moved_dy);
        // En selle, la monture porte le joueur : pas de chute.
        if riding != 0 {
            self.player.fall_distance = 0.0;
        }

        // Broadcast MovePlayer to all other players
        let move_pkt = MovePlayer {
            runtime_entity_id: self.entity_runtime_id,
            position: self.position,
            pitch: self.pitch,
            yaw: self.yaw,
            head_yaw: self.head_yaw,
            mode: 0, // normal
            on_ground: true,
            riding_runtime_id: riding,
            teleport_cause: 0,
            teleport_source_actor_type: 0,
            tick: self.tick,
        };
        self.broadcasts
            .push((packet_id::MOVE_PLAYER, move_pkt.encode()));

        // Check if player moved to a new chunk -- queue chunks for tick-based sending
        let chunk_x = (self.position[0] as i32) >> 4;
        let chunk_z = (self.position[2] as i32) >> 4;

        if chunk_x != self.last_chunk_x || chunk_z != self.last_chunk_z {
            self.last_chunk_x = chunk_x;
            self.last_chunk_z = chunk_z;

            // CRITICAL: Tell client the new center of the chunk render area.
            let ncpu = NetworkChunkPublisherUpdate {
                position: [
                    self.position[0] as i32,
                    self.position[1] as i32,
                    self.position[2] as i32,
                ],
                radius: (self.view_distance * 16) as u32,
            };
            responses.push(self.encode_compressed_packet(
                packet_id::NETWORK_CHUNK_PUBLISHER_UPDATE,
                &ncpu.encode(),
            ));

            info!(
                "[{}] NCPU sent: pos=({},{},{}), radius={} blocks, chunk=({},{})",
                self.addr,
                self.position[0] as i32,
                self.position[1] as i32,
                self.position[2] as i32,
                self.view_distance * 16,
                chunk_x,
                chunk_z,
            );

            // PMMP: nextChunkOrderRun = 0 on chunk change
            self.chunk_order_countdown = 0;
        } else {
            // PMMP: nextChunkOrderRun = min(current, 20) on normal movement
            if self.chunk_order_countdown > 20 {
                self.chunk_order_countdown = 20;
            }
        }

        // Cassage en cours : un pas de progression par PlayerAuthInput, avant les actions (BDS). Un PlayerAuthInput
        // qui commence le cassage d'un autre bloc n'avance pas l'ancien : BDS n'envoie plus ses fissures
        // (`blocs-masse/blocs-de-lumiere-*`).
        let starts_elsewhere = pkt.block_actions.iter().any(|action| {
            matches!(
                action.action_type,
                super::block_breaking::player_action::START_BREAK
                    | super::block_breaking::player_action::CONTINUE_DESTROY_BLOCK
            ) && self
                .block_break_handler
                .as_ref()
                .is_some_and(|h| h.pos != action.position)
        });
        if self.is_alive() && !starts_elsewhere {
            self.advance_block_break(&mut responses);
        }

        // Actions de bloc (PMMP `handlePlayerBlockActions` → `handlePlayerActionFromData`).
        for action in &pkt.block_actions {
            debug!(
                "[{}] block_action type={} pos={:?} face={}",
                self.addr, action.action_type, action.position, action.face
            );
            // RESPAWN (7) — client a cliqué Respawn après l'écran de mort.
            if action.action_type == 7 {
                responses.extend(self.respawn());
                continue;
            }
            if !self.handle_block_break_action(
                action.action_type,
                action.position,
                action.face,
                &mut responses,
            ) {
                debug!(
                    "[{}] action de bloc {} non gérée",
                    self.addr, action.action_type
                );
            }
        }

        // Handle block placement (item interaction with ACTION_CLICK_BLOCK)
        if let Some(ref interaction) = pkt.item_interaction {
            info!(
                "[{}] item_interaction: action_type={} face={} hotbar_slot={}",
                self.addr, interaction.action_type, interaction.face, interaction.hotbar_slot
            );
            if interaction.action_type == super::item_use::ACTION_CLICK_AIR {
                self.handle_click_air(interaction.hotbar_slot, &mut responses);
            } else if interaction.action_type == super::item_use::ACTION_CLICK_BLOCK {
                // `Player::interactBlock` arrête l'usage de l'objet tenu.
                self.select_hotbar_slot(interaction.hotbar_slot);
                self.set_using_item(false);
                // ACTION_CLICK_BLOCK : PMMP `World::useItemOn`.
                self.use_item_on(interaction, &mut responses);
            }
        }

        // Handle inventory stack requests (slot movements)
        if let Some(ref request) = pkt.item_stack_request {
            info!(
                "[{}] item_stack_request id={} actions={}",
                self.addr,
                request.request_id,
                request.actions.len()
            );
            self.handle_item_stack_request(request, &mut responses);
        }

        // Portail Nether : si le joueur se tient dans un bloc de portail, avance le
        // timer et déclenche le transfert le cas échéant (DIM-F).
        let mut portal_resp = self.check_nether_portal();
        responses.append(&mut portal_resp);

        // Portail End : entrer dans un bloc end_portal déclenche le voyage (DIM-H).
        let mut end_resp = self.check_end_portal();
        responses.append(&mut end_resp);
        responses.append(&mut self.check_end_gateway());

        responses
    }

    /// PlayerActionPacket standalone (0x24) handler. Port PMMP
    /// `InGamePacketHandler::handlePlayerAction` → `handlePlayerActionFromData`.
    /// Structure : actorRuntimeId(varU64) + action(varI32) + blockPos(3×VarInt)
    /// + resultPos(3×VarInt) + face(varI32). Action = PlayerAction constants.
    pub(super) fn handle_player_action(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        let _actor_runtime_id = reader.read_var_u64().unwrap_or(0);
        let action = reader.read_var_i32().unwrap_or(-1);
        // BlockPos = 3 var_i32 SIGNED (gophertunnel BlockPos / PMMP
        // CommonTypes::getBlockPosition). Lire Y en unsigned décale
        // toutes les coords (zig-zag misread, Y=68 → 136).
        let _bx = reader.read_var_i32().unwrap_or(0);
        let _by = reader.read_var_i32().unwrap_or(0);
        let _bz = reader.read_var_i32().unwrap_or(0);
        let _rx = reader.read_var_i32().unwrap_or(0);
        let _ry = reader.read_var_i32().unwrap_or(0);
        let _rz = reader.read_var_i32().unwrap_or(0);
        let _face = reader.read_var_i32().unwrap_or(0);

        info!("[{}] PlayerAction action={}", self.addr, action);

        match action {
            // RESPAWN (7) — client clique "respawn" après l'écran de mort.
            // Duplique le handler qu'on a déjà dans block_actions (même action
            // peut arriver par les deux voies selon version client).
            7 => self.respawn(),
            // STOP_SLEEPING : bouton « Quitter le lit » (PMMP `InGamePacketHandler::handlePlayerAction`).
            6 => {
                self.stop_sleep();
                Vec::new()
            }
            // DIMENSION_CHANGE_DONE: the client has loaded the new dimension (`corrections.rs`).
            14 => {
                self.on_dimension_loaded();
                Vec::new()
            }
            // 5 START_SLEEPING est ignoré par PMMP ; sprint et accroupissement arrivent par PlayerAuthInput.
            _ => Vec::new(),
        }
    }

    /// Allumage d'un portail Nether (flint&steel sur obsidienne) : détecte un cadre
    /// valide et le remplit de blocs portail ; sinon pose un bloc de feu. (DIM-F)
    pub(super) fn try_light_nether_portal(
        &mut self,
        interaction: &ItemInteractionData,
        responses: &mut Vec<Vec<u8>>,
    ) {
        let cx = interaction.block_position[0];
        let cy = interaction.block_position[1];
        let cz = interaction.block_position[2];
        let (dx, dy, dz) = match interaction.face {
            0 => (0, -1, 0),
            1 => (0, 1, 0),
            2 => (0, 0, -1),
            3 => (0, 0, 1),
            4 => (-1, 0, 0),
            5 => (1, 0, 0),
            _ => (0, 1, 0),
        };
        let (ax, ay, az) = (cx + dx, cy + dy, cz + dz);

        let obsidian = BLOCKS.get("minecraft:obsidian");
        // Bloc posé dans le cadre, orienté selon son plan (`portal_axis`).
        let (cells, portal_id) = {
            let mut cache = self.chunk_cache.lock().unwrap();
            let cells = if cache.get_block(cx, cy, cz) == obsidian {
                crate::world::nether_portal_build::try_ignite(&mut cache, ax, ay, az)
            } else {
                None
            };
            let placed = cells
                .as_ref()
                .and_then(|c| c.first())
                .map(|c| cache.get_block(c[0], c[1], c[2]));
            (
                cells,
                placed.unwrap_or_else(|| BLOCKS.get("minecraft:portal")),
            )
        };

        let lit =
            match cells {
                Some(cells) => {
                    for c in cells {
                        let update = UpdateBlock {
                            position: c,
                            runtime_id: portal_id,
                            flags: 3,
                            layer: 0,
                        };
                        let payload = update.encode();
                        responses
                            .push(self.encode_compressed_packet(packet_id::UPDATE_BLOCK, &payload));
                        self.broadcasts.push((packet_id::UPDATE_BLOCK, payload));
                    }
                    info!(
                        "[{}] Nether portal lit at ({},{},{})",
                        self.addr, ax, ay, az
                    );
                    let built = mc_rs_proto::packets::telemetry::PortalBuiltEvent {
                        actor_unique_id: self.entity_unique_id,
                        dimension: self.current_dimension,
                    };
                    responses.push(self.encode_compressed_packet(
                        packet_id::LEGACY_TELEMETRY_EVENT,
                        &built.encode(),
                    ));
                    true
                }
                // Pas de cadre valide : le briquet allume du feu (PMMP `FlintSteel::onInteractBlock`), envoyé par les
                // effets du système de blocs.
                None => self.chunk_cache.lock().is_ok_and(|mut cache| {
                    crate::block::families::fire::light(
                        &mut crate::block::world::BlockWorld::new(&mut cache),
                        [ax, ay, az],
                    )
                }),
            };
        // Le briquet s'use d'un point, portail compris (BDS 1.26.66.1 : `Damage` 1 après l'allumage du harnais
        // `survie-nether/allumage` de dev-docs/38-PARITE-BDS.md).
        if lit && self.gamemode != 1 {
            let unbreaking = self.held_tool().unbreaking;
            self.wear_held_tool(1, unbreaking);
        }
    }

    /// Boule de feu sur un bloc : feu sur la face cliquée, une boule consommée (PMMP `FireCharge::onInteractBlock`).
    /// BDS 1.26.70.3 n'envoie pas de son au joueur (suite `objets`, `sur-bloc-fire_charge`).
    // shortcut: pas de portail du Nether allumé par la boule de feu ni de son pour les autres joueurs ; à relever sur
    // BDS avec un cadre d'obsidienne et un second joueur.
    pub(super) fn light_fire_charge(&mut self, interaction: &ItemInteractionData) {
        let [cx, cy, cz] = interaction.block_position;
        let target = match interaction.face {
            0 => [cx, cy - 1, cz],
            1 => [cx, cy + 1, cz],
            2 => [cx, cy, cz - 1],
            3 => [cx, cy, cz + 1],
            4 => [cx - 1, cy, cz],
            5 => [cx + 1, cy, cz],
            _ => return,
        };
        let lit = self.chunk_cache.lock().is_ok_and(|mut cache| {
            let mut w = crate::block::world::BlockWorld::new(&mut cache);
            if w.get(target) != BLOCKS.air {
                return false;
            }
            let fire = crate::block::families::fire::with_connections(
                &w,
                target,
                BLOCKS.get("minecraft:fire"),
            );
            w.set(target, fire);
            true
        });
        if lit && self.has_finite_resources() {
            let item = self.held_item();
            self.set_held_item(super::item_use::popped(&item));
        }
    }

    /// Eye of ender sur un cadre `end_portal_frame` : forme le portail End si
    /// l'anneau de 12 cadres est complet, et diffuse les 9 blocs `end_portal`. (DIM-H)
    pub(super) fn try_form_end_portal_frame(
        &mut self,
        interaction: &ItemInteractionData,
        responses: &mut Vec<Vec<u8>>,
    ) {
        let cx = interaction.block_position[0];
        let cy = interaction.block_position[1];
        let cz = interaction.block_position[2];

        let clicked_is_frame = {
            let mut cache = self.chunk_cache.lock().unwrap();
            cache.get_block(cx, cy, cz) == BLOCKS.get("minecraft:end_portal_frame")
        };
        if !clicked_is_frame {
            return;
        }

        let cells = {
            let mut cache = self.chunk_cache.lock().unwrap();
            crate::world::end_portal_build::try_form_end_portal(&mut cache, cx, cy, cz)
        };
        if let Some(cells) = cells {
            let portal_id = BLOCKS.get("minecraft:end_portal");
            for c in cells {
                let update = UpdateBlock {
                    position: c,
                    runtime_id: portal_id,
                    flags: 3,
                    layer: 0,
                };
                let payload = update.encode();
                responses.push(self.encode_compressed_packet(packet_id::UPDATE_BLOCK, &payload));
                self.broadcasts.push((packet_id::UPDATE_BLOCK, payload));
            }
            info!(
                "[{}] End portal formed near ({},{},{})",
                self.addr, cx, cy, cz
            );
        }
    }
}

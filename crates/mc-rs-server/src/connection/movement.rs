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

        // Void kill check
        if pkt.position[1] < -128.0 {
            // Tomber dans le vide du Nether/End ramène à l'overworld (au spawn).
            if self.current_dimension != 0 {
                let spawn = self.spawn_position;
                return self.change_dimension(0, spawn, true);
            }
            self.position = self.spawn_position;
            let reset = MovePlayer {
                runtime_entity_id: self.entity_runtime_id,
                position: self.position,
                pitch: 0.0,
                yaw: 0.0,
                head_yaw: 0.0,
                mode: 1, // reset
                on_ground: true,
                riding_runtime_id: 0,
                tick: self.tick,
            };
            return vec![self.encode_compressed_packet(packet_id::MOVE_PLAYER, &reset.encode())];
        }

        // Anti-fly: if player is moving UP by more than 1.5 blocks per tick,
        // clamp their Y to prevent fly hacking
        let dy = pkt.position[1] - self.position[1];
        if dy > 1.5 {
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
                tick: self.tick,
            };
            return vec![self.encode_compressed_packet(packet_id::MOVE_PLAYER, &reset.encode())];
        }

        // Monture : position et entrées transmises à `entity_interact::riding`.
        let riding = crate::entity_interact::riding::on_auth_input(
            &mut self.entity_link,
            pkt.position,
            pkt.yaw,
            pkt.move_vec_z,
            pkt.vehicle_rotation,
            pkt.client_predicted_vehicle,
            (pkt.input_flags >> 27) & 1 == 1,
        );
        if riding != 0 {
            self.fall_peak_y = None;
        }

        // Fall damage detection : on suit le pic Y pendant la chute ; à
        // l'atterrissage (Y stable après descente) on applique les dégâts.
        //
        // Survival only — le mode créatif/spectateur est exempt. Cette logique
        // touche directement `attributes.HEALTH` donc sera propagée au client
        // via UpdateAttributes dans le prochain `tick_game_state`.
        let dy = pkt.position[1] - self.position[1];
        if self.gamemode == 0 && riding == 0 {
            if dy > 0.01 {
                // Monte (saut/eau) → reset fall tracking.
                self.fall_peak_y = None;
            } else if dy < -0.01 {
                // Descend → mémorise le pic (le max Y depuis le début de la chute).
                let peak = self.fall_peak_y.unwrap_or(self.position[1]);
                self.fall_peak_y = Some(peak.max(self.position[1]));
            } else if let Some(peak) = self.fall_peak_y.take() {
                // Y stable après chute → atterrissage.
                let fall_distance = peak - pkt.position[1];
                // PMMP `Living::onHitGround` puis `Block::onEntityLand` (terre labourée piétinée).
                if let Ok(mut cache) = self.chunk_cache.lock() {
                    let feet = pkt.position[1] - 1.621;
                    let below = [
                        pkt.position[0].floor() as i32,
                        (feet - 0.0625).floor() as i32,
                        pkt.position[2].floor() as i32,
                    ];
                    crate::block::families::ground::Farmland::on_entity_land(
                        &mut crate::block::world::BlockWorld::new(&mut cache),
                        below,
                        fall_distance,
                    );
                }
                if fall_distance > crate::entity_fall::FALL_THRESHOLD {
                    let damage = crate::entity_fall::compute_damage(fall_distance, 0);
                    if damage > 0.0 {
                        let current = self
                            .attributes
                            .must_get(crate::attribute::ids::HEALTH)
                            .current_value;
                        let new_hp = (current - damage).max(0.0);
                        self.attributes
                            .must_get_mut(crate::attribute::ids::HEALTH)
                            .set_value(new_hp, true);
                        info!(
                            "[{}] Fall damage: distance={:.2}, damage={:.1}, hp={:.1}",
                            self.addr, fall_distance, damage, new_hp
                        );
                    }
                }
            }
        }

        // Exhaustion par mouvement (survival only) — PMMP `Human::onMovement`
        // utilise 0.005/block walk, 0.1/block sprint, 0.015/block swim.
        // On discrimine via `is_sprinting` pour respecter les valeurs vanilla.
        if self.gamemode == 0 {
            let dx = pkt.position[0] - self.position[0];
            let dz = pkt.position[2] - self.position[2];
            let horizontal = (dx * dx + dz * dz).sqrt();
            if horizontal > 0.01 {
                let rate = if self.is_sprinting {
                    0.1
                } else if self.is_swimming {
                    0.015
                } else {
                    0.005
                };
                self.hunger.exhaust(&mut self.attributes, horizontal * rate);
            }
        }

        // Update player position
        // Au sol : collision verticale sans montée (drapeau `VerticalCollision`, gophertunnel
        // `InputFlagVerticalCollision` = 50 ; heurter un plafond en montant ne compte pas).
        let vertical_collision = (pkt.input_flags >> 50) & 1 == 1;
        self.on_ground = vertical_collision && pkt.position[1] <= self.position[1];
        self.position = pkt.position;
        self.pitch = pkt.pitch;
        self.yaw = pkt.yaw;
        self.head_yaw = pkt.head_yaw;
        self.tick += 1;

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
            tick: self.tick,
        };
        self.broadcasts
            .push((packet_id::MOVE_PLAYER, move_pkt.encode()));

        // Check if player moved to a new chunk -- queue chunks for tick-based sending
        let mut responses = Vec::new();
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

        // Actions de bloc (PMMP `handlePlayerBlockActions` → `handlePlayerActionFromData`).
        for action in &pkt.block_actions {
            debug!(
                "[{}] block_action type={} pos={:?} face={}",
                self.addr, action.action_type, action.position, action.face
            );
            // RESPAWN (7) — client a cliqué Respawn après l'écran de mort.
            if action.action_type == 7 {
                responses.extend(self.handle_respawn_request());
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
        // State edge-triggered : sprint/sneak/swim. Les bits 25/26/27/28/29/30
        // de input_flags sont edge-triggered par le client (START_* / STOP_*).
        // On détecte le changement → update Connection state → broadcast
        // SetActorData aux autres viewers.
        let start_sprint = (pkt.input_flags >> 25) & 1 == 1;
        let stop_sprint = (pkt.input_flags >> 26) & 1 == 1;
        let start_sneak = (pkt.input_flags >> 27) & 1 == 1;
        let stop_sneak = (pkt.input_flags >> 28) & 1 == 1;
        let start_swim = (pkt.input_flags >> 29) & 1 == 1;
        let stop_swim = (pkt.input_flags >> 30) & 1 == 1;

        let mut state_changed = false;
        if start_sprint && !self.is_sprinting {
            self.is_sprinting = true;
            state_changed = true;
        }
        if stop_sprint && self.is_sprinting {
            self.is_sprinting = false;
            state_changed = true;
        }
        if start_sneak && !self.is_sneaking {
            self.is_sneaking = true;
            state_changed = true;
        }
        if stop_sneak && self.is_sneaking {
            self.is_sneaking = false;
            state_changed = true;
        }
        if start_swim && !self.is_swimming {
            self.is_swimming = true;
            state_changed = true;
        }
        if stop_swim && self.is_swimming {
            self.is_swimming = false;
            state_changed = true;
        }

        if state_changed {
            // Build SetActorData avec flags actuels (sprint, sneak, swim + base).
            use mc_rs_proto::packets::player::entity_flags;
            let mut flags = entity_flags::PLAYER_BASE;
            if self.is_sprinting {
                flags |= entity_flags::SPRINTING;
            }
            if self.is_sneaking {
                flags |= entity_flags::SNEAKING;
            }
            if self.entity_link.vehicle.is_some() {
                flags |= entity_flags::RIDING;
            }
            let _player_name = self.display_name.clone().unwrap_or_default();
            let actor_data = SetActorData {
                runtime_entity_id: self.entity_runtime_id,
                metadata: vec![(
                    0,
                    7, // MetadataValue::Long type id
                    mc_rs_proto::packets::player::MetadataValue::Long(flags),
                )],
                tick: self.tick,
            };
            self.broadcasts
                .push((packet_id::SET_ACTOR_DATA, actor_data.encode()));
        }

        if let Some(ref interaction) = pkt.item_interaction {
            info!(
                "[{}] item_interaction: action_type={} face={} hotbar_slot={}",
                self.addr, interaction.action_type, interaction.face, interaction.hotbar_slot
            );
            if interaction.action_type == 0 {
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
            7 => self.handle_respawn_request(),
            // 5/6 SLEEPING, 8 JUMP, 9/10 START/STOP_SPRINT, 11/12 START/STOP_SNEAK :
            // PMMP met à jour les metadata entity flags. Pas encore implémenté
            // côté mc-rs (nécessite SetActorData push aux autres viewers).
            _ => Vec::new(),
        }
    }

    /// BlockActorData (0x38) S→C ET C→S. Reçu quand un client édite un bloc
    /// avec NBT (sign, item_frame, command_block). Format :
    ///   BlockPos (3 var_i32) + raw network NBT (terminé par TAG_End).
    /// On le stocke dans pending_block_actor_updates pour que main.rs broadcast
    /// + persist dans SignManager.
    pub(super) fn handle_block_actor_data(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        let bx = reader.read_var_i32().unwrap_or(0);
        let by = reader.read_var_i32().unwrap_or(0);
        let bz = reader.read_var_i32().unwrap_or(0);
        // Le reste = NBT brut jusqu'à TAG_End (auto-terminated).
        let nbt_bytes = reader.remaining_bytes().to_vec();
        info!(
            "[{}] BlockActorData at ({},{},{}) nbt_len={}",
            self.addr,
            bx,
            by,
            bz,
            nbt_bytes.len()
        );
        self.pending_block_actor_updates
            .push(super::PendingBlockActorUpdate {
                position: (bx, by, bz),
                nbt: nbt_bytes,
            });
        Vec::new()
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
        let portal_id = BLOCKS.get("minecraft:portal");
        let fire_id = BLOCKS.get("minecraft:fire");

        let clicked_is_obsidian = {
            let mut cache = self.chunk_cache.lock().unwrap();
            cache.get_block(cx, cy, cz) == obsidian
        };
        if !clicked_is_obsidian {
            return;
        }

        let cells = {
            let mut cache = self.chunk_cache.lock().unwrap();
            crate::world::nether_portal_build::try_ignite(&mut cache, ax, ay, az)
        };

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
            }
            None => {
                // Pas de cadre valide : flint&steel pose simplement du feu.
                let placed = {
                    let mut cache = self.chunk_cache.lock().unwrap();
                    if cache.get_block(ax, ay, az) == BLOCKS.air {
                        cache.set_block(ax, ay, az, fire_id);
                        true
                    } else {
                        false
                    }
                };
                if placed {
                    let update = UpdateBlock {
                        position: [ax, ay, az],
                        runtime_id: fire_id,
                        flags: 3,
                        layer: 0,
                    };
                    let payload = update.encode();
                    responses
                        .push(self.encode_compressed_packet(packet_id::UPDATE_BLOCK, &payload));
                    self.broadcasts.push((packet_id::UPDATE_BLOCK, payload));
                }
            }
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

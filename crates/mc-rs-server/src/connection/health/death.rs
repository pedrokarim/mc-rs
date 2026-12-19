//! Death and respawn.

use super::*;

impl Connection {
    // ── Mort et réapparition ───────────────────────────────────────────────

    /// `Human::getDrops` : inventaire, armure et main secondaire, sans Malédiction de disparition
    /// ni objets gardés à la mort.
    fn death_drops(&self) -> Vec<ItemStack> {
        self.inventory
            .slots
            .iter()
            .chain(self.inventory.armor.iter())
            .chain(std::iter::once(&self.inventory.offhand))
            .map(|s| &s.item)
            .filter(|item| !item.is_air())
            .filter(|item| {
                enchantment_level(item, EnchantmentKind::VanishingCurse) == 0
                    && !keeps_on_death(item)
            })
            .cloned()
            .collect()
    }

    fn xp_level(&self) -> i32 {
        self.attributes
            .must_get(ids::EXPERIENCE_LEVEL)
            .current_value as i32
    }

    /// `Player::onDeath`.
    pub(super) fn on_death(&mut self) {
        let mut out = Vec::new();
        self.inventory_manager.on_current_window_remove(&mut out);
        self.finish_closed_windows();
        self.player.out.to_self.extend(out);

        let feet = self.feet_position();
        self.player.out.requests.extend(
            crate::effect_reactions::on_death(
                &self.player.effects,
                feet,
                self.current_dimension,
                // BDS 1.26.66.1, cx-vent-mort-du-joueur : 0,1 bloc au-dessus des yeux.
                super::super::PLAYER_EYE_HEIGHT + 0.1,
            )
            .map(WorldRequest::EffectReaction),
        );
        self.player.death_position = Some((
            [
                feet[0].floor() as i32,
                feet[1].floor() as i32,
                feet[2].floor() as i32,
            ],
            self.current_dimension,
        ));
        self.player.metadata_dirty = true;

        let name = self.display_name.clone().unwrap_or_default();
        let (key, params) = damage::death_message(&name, self.player.last_damage.as_ref());
        let keep = self.game_rules.bool("keepInventory");
        let xp = if self.has_finite_resources() {
            (7 * self.xp_level()).clamp(0, 100) as u32
        } else {
            0
        };
        let mut ev = crate::event::player::PlayerDeathEvent {
            player_addr: self.addr,
            player_name: self.display_name.clone().unwrap_or_default(),
            death_message: key.clone(),
            drops: self.death_drops(),
            xp_drop: xp,
            keep_inventory: keep,
            keep_xp: keep,
        };
        if let Ok(mut events) = self.events.lock() {
            events.call(&mut ev);
        }

        if !ev.keep_inventory {
            for stack in ev.drops {
                self.player.out.requests.push(WorldRequest::DropItem {
                    stack,
                    position: feet,
                });
            }
            self.clear_inventory_on_death();
        }
        if !ev.keep_xp {
            if ev.xp_drop > 0 {
                self.player.out.requests.push(WorldRequest::DropXp {
                    position: feet,
                    amount: ev.xp_drop,
                });
            }
            for id in [ids::EXPERIENCE_LEVEL, ids::EXPERIENCE] {
                self.attributes.must_get_mut(id).set_value(0.0, true);
            }
        }

        // Message : une extension peut le vider ; un message modifié n'est pas encore pris en
        // charge (seule la clé de traduction calculée est envoyée).
        if !ev.death_message.is_empty() && self.game_rules.bool("showDeathMessages") {
            self.player
                .out
                .requests
                .push(WorldRequest::BroadcastText(combat::text_translation(
                    &key, &params,
                )));
        }

        self.broadcast_actor_event(actor_event::DEATH_ANIMATION, 0);
        self.player.dead_ticks = 0;

        // DeathPacketHandler::setUp. PMMP y met le point de réapparition ; BDS 1.26.66.1 la position
        // (des yeux) où le joueur est mort, et seulement au clic sur « Réapparaître » le point
        // lui-même (banc de parité : `survie-vie/mort-et-objets`, `survie-sauvegarde/point-de-reapparition`,
        // `survie-combat/squelette`).
        let respawn =
            combat_packets::encode_respawn(self.position, respawn_state::SEARCHING_FOR_SPAWN);
        self.player.out.to_self.push((packet_id::RESPAWN, respawn));
        let died = self.player_died_event();
        self.player
            .out
            .to_self
            .push((packet_id::LEGACY_TELEMETRY_EVENT, died));
        self.player
            .out
            .to_self
            .push((packet_id::DEATH_INFO, combat::death_info(&key, &params)));
        let sleeping = self.sleeping_players_packet();
        self.player
            .out
            .to_self
            .push((packet_id::LEVEL_EVENT_GENERIC, sleeping));
        info!("[{}] mort : {} {:?}", self.addr, key, params);
    }

    /// Statistique `PlayerDied`, que BDS 1.26.66.1 envoie au mort juste avant le DeathInfo : type d'acteur de
    /// l'instigateur (`ActorType::Undefined` sans instigateur), sa variante, cause des derniers dégâts. Relevé :
    /// `/kill` donne (1, -1, 13), une chute (1, -1, 5), un `/damage` porté par un zombie (199456, 0, 2).
    // shortcut: variante de l'instigateur 0 (relevé pour un zombie), à relever sur BDS pour un mob à variantes (chat,
    // cheval)
    fn player_died_event(&self) -> Vec<u8> {
        let damage = self.player.last_damage.as_ref();
        let instigator = damage
            .and_then(|d| d.attacker.as_ref())
            .and_then(attacker_actor_type)
            .unwrap_or(crate::actor_types::UNDEFINED);
        mc_rs_proto::packets::telemetry::PlayerDiedEvent {
            actor_unique_id: self.entity_unique_id,
            instigator_actor_type: instigator,
            instigator_variant: if instigator == crate::actor_types::UNDEFINED {
                -1
            } else {
                0
            },
            damage_cause: damage.map_or(-1, |d| d.cause.actor_damage_cause()),
            in_raid: self.player.in_raid,
        }
        .encode()
    }

    /// Vide l'inventaire en gardant les objets marqués « gardés à la mort », sélection en 0.
    fn clear_inventory_on_death(&mut self) {
        for slot in 0..self.inventory.slots.len() {
            if !keeps_on_death(&self.inventory.slots[slot].item)
                && !self.inventory.slots[slot].item.is_air()
            {
                self.inventory_manager.set_slot(
                    &mut self.inventory,
                    InvKey::Main,
                    slot,
                    ItemStack::AIR,
                );
            }
        }
        for slot in 0..4 {
            if !keeps_on_death(&self.inventory.armor[slot].item)
                && !self.inventory.armor[slot].item.is_air()
            {
                self.inventory_manager.set_slot(
                    &mut self.inventory,
                    InvKey::Armor,
                    slot,
                    ItemStack::AIR,
                );
            }
        }
        if !keeps_on_death(&self.inventory.offhand.item) && !self.inventory.offhand.item.is_air() {
            self.inventory_manager.set_slot(
                &mut self.inventory,
                InvKey::Offhand,
                0,
                ItemStack::AIR,
            );
        }
        self.inventory.held_slot = 0;
        self.player.held_item_dirty = true;
    }

    /// `Player::respawn` → `actuallyRespawn`, sur l'action RESPAWN du client (par PlayerAction ou
    /// par les actions de bloc de PlayerAuthInput).
    pub fn respawn(&mut self) -> Vec<Vec<u8>> {
        if self.is_alive() {
            return Vec::new();
        }
        let mut out = Vec::new();

        let respawn_position = match self.pending_respawn.take() {
            Some(position) => position,
            None => self.respawn_target().1,
        };
        let mut ev = crate::event::player::PlayerRespawnEvent {
            player_addr: self.addr,
            player_name: self.display_name.clone().unwrap_or_default(),
            respawn_position,
        };
        if let Ok(mut events) = self.events.lock() {
            events.call(&mut ev);
        }

        // Mort hors de la dimension du point de réapparition sans être passé par `handle_client_respawn` :
        // renaissance dans cette dimension.
        let target = self.respawn_dimension();
        if self.current_dimension != target {
            self.current_dimension = target;
            self.chunk_cache = self.worlds.arc(target);
            self.sent_chunks.clear();
            self.chunk_load_queue.clear();
            self.visible_entities.clear();
            self.last_chunk_x = (ev.respawn_position[0].floor() as i32) >> 4;
            self.last_chunk_z = (ev.respawn_position[2].floor() as i32) >> 4;
            self.chunk_order_countdown = 0;
            let change = mc_rs_proto::packets::dimension::ChangeDimension {
                dimension: target,
                position: ev.respawn_position,
                respawn: true,
                loading_screen_id: None,
            };
            out.push(self.encode_compressed_packet(packet_id::CHANGE_DIMENSION, &change.encode()));
        }
        // Le client se place lui-même au point du Respawn READY_TO_SPAWN : BDS 1.26.70.3 n'envoie pas de
        // MovePlayer (harnais `joueur/reapparition`).
        self.position = ev.respawn_position;
        self.on_teleported(ev.respawn_position);
        self.chunk_order_countdown = 0;

        self.is_sprinting = false;
        self.is_sneaking = false;
        self.player.flying = false;
        self.player.gliding = false;
        self.player.fire_ticks = 0;
        self.player.air_ticks = MAX_AIR_TICKS;
        self.player.breathing = true;
        self.player.freeze_ticks = 0;
        self.player.fall_distance = 0.0;
        self.player.dead_ticks = 0;
        // BDS conserve le compteur à l'écran de mort et le remet à zéro à la réapparition.
        self.player.time_since_rest = 0;
        self.player.no_damage_ticks = 60;
        self.player.attack_time = 0;
        self.player.last_damage = None;
        self.player.set_using_item(false);

        self.clear_effects();
        self.set_health(self.max_health());
        // Le maximum de la saturation suit la faim depuis le dernier repas (`add_saturation`) ; il revient à
        // celui de la faim, comme les attributs recréés de PMMP.
        // shortcut: maximum de saturation après la mort non mesuré sur BDS, à relever si un harnais le compare
        let max_food = self.attributes.must_get(ids::HUNGER).max_value;
        self.attributes.must_get_mut(ids::SATURATION).max_value = max_food;
        for (id, attribute) in self.attributes.attrs.iter_mut() {
            if id != ids::EXPERIENCE && id != ids::EXPERIENCE_LEVEL {
                attribute.reset_to_default();
                attribute.desynchronized = true;
            }
        }
        self.attributes
            .must_get_mut(ids::HEALTH)
            .set_value(self.player.health, true);

        // spawnToAll : les autres joueurs l'avaient retiré après l'animation de mort ; ils le retrouvent, avec
        // son équipement, au prochain tick de jeu (`player/presence.rs`).
        self.player.despawned_for_viewers = false;

        // Santé puis attributs et données de l'entité, comme BDS 1.26.70.3 (harnais `joueur/reapparition`), qui
        // n'envoie pas d'UpdateAbilities : les capacités du joueur n'ont pas changé.
        let mut health = mc_rs_proto::io::ProtoWriter::with_capacity(4);
        health.write_var_i32(self.player.health.ceil() as i32);
        out.push(self.encode_compressed_packet(packet_id::SET_HEALTH, health.as_bytes()));
        let desync = self.attributes.drain_desync();
        if !desync.is_empty() {
            let payload =
                super::super::inventory::encode_update_attributes(self.entity_runtime_id, &desync);
            out.push(self.encode_compressed_packet(packet_id::UPDATE_ATTRIBUTES, &payload));
        }
        let data = self.metadata_packet();
        out.push(self.encode_compressed_packet(packet_id::SET_ACTOR_DATA, &data));
        self.player
            .out
            .to_viewers
            .push((packet_id::SET_ACTOR_DATA, data));
        self.player.metadata_dirty = false;
        // shortcut: inventaire renvoyé en entier à la réapparition (PMMP), BDS n'envoie rien quand il est vide ;
        // à mesurer avec un inventaire gardé (keepInventory) avant de retirer cet envoi
        self.push_inventory_sync(&mut out);

        info!("[{}] réapparition", self.addr);
        out
    }

    /// RespawnPacket du client : à `CLIENT_READY_TO_SPAWN`, confirmer par `READY_TO_SPAWN` à la position
    /// des yeux (`DeathPacketHandler::handleRespawn`). BDS 1.26.66.1 envoie avant lui un
    /// `SEARCHING_FOR_SPAWN` au bloc des pieds du point de réapparition.
    pub(in crate::connection) fn handle_client_respawn(
        &mut self,
        reader: &mut mc_rs_proto::io::ProtoReader,
    ) -> Vec<Vec<u8>> {
        // Vec3 position, u8 état, VarU64 acteur.
        let _ = (
            reader.read_f32_le(),
            reader.read_f32_le(),
            reader.read_f32_le(),
        );
        let state = reader.read_u8().unwrap_or(0);
        // Un joueur vivant n'a rien à attendre : BDS 1.26.70.3 ne répond pas (harnais `joueur/reapparition` joué
        // sans la mort qui le précède).
        if state != respawn_state::CLIENT_READY_TO_SPAWN || self.is_alive() {
            return Vec::new();
        }
        // Ancre vidée ou cassée depuis : plus de point propre, retour au point du monde.
        // shortcut: BDS envoie peut-être un message (`tile.respawn_anchor.notValid` chez Java), jamais relevé ; à
        // mesurer avec une ancre vidée avant la mort
        if let Some(anchor) = self.spawn_anchor {
            if !self.anchor_is_charged(anchor) {
                self.has_personal_spawn = false;
                self.spawn_dimension = 0;
                self.spawn_anchor = None;
                self.spawn_position = self.worlds.wait_default_spawn();
            }
        }
        // Mort hors de la dimension du point de réapparition (l'Overworld sans point propre) : passage dans cette
        // dimension avant les Respawn, comme BDS, puis le point y est cherché.
        // shortcut: seul le retour dans l'Overworld est relevé sur BDS (`dimensions/mort-dans-le-nether`) ; le
        // passage vers le Nether d'un joueur mort ailleurs avec une ancre suit le même chemin sans relevé, à
        // mesurer avec une mort dans l'Overworld après `ancre-nether`
        let mut out = Vec::new();
        let target = self.respawn_dimension();
        let leaving = self.current_dimension != target && !self.is_alive();
        if leaving {
            self.enter_dimension_for_respawn(target, &mut out);
        }
        let (spawn_block, position) = self.respawn_target();
        if leaving {
            self.send_respawn_dimension_change(target, spawn_block, &mut out);
        }
        self.pending_respawn = Some(position);
        let searching =
            combat_packets::encode_respawn(spawn_block, respawn_state::SEARCHING_FOR_SPAWN);
        let ready = combat_packets::encode_respawn(position, respawn_state::READY_TO_SPAWN);
        out.push(self.encode_compressed_packet(packet_id::RESPAWN, &searching));
        out.push(self.encode_compressed_packet(packet_id::RESPAWN, &ready));
        if let Some(anchor) = self.spawn_anchor {
            self.deplete_spawn_anchor(anchor);
        }
        out
    }

    /// Dimension où le joueur réapparaît : celle de son point propre, sinon l'Overworld.
    fn respawn_dimension(&self) -> i32 {
        if self.has_personal_spawn {
            self.spawn_dimension
        } else {
            0
        }
    }

    /// Point de réapparition, comme BDS 1.26.66.1 (banc de parité, `survie-regles` : `rayon-zero`,
    /// `rayon-deux`, `reapparition-immediate`) : le bloc annoncé en `SEARCHING_FOR_SPAWN` et la position des
    /// yeux où le joueur revient. Avec un point propre (lit, `/spawnpoint`), ce point. Sinon le point du monde :
    /// annoncé à la hauteur 32 767 si le monde n'en garde pas la hauteur ; `spawnRadius` à 0, le joueur revient
    /// sur ce bloc, sans le centrer ; au-delà, sur le dessus d'une colonne tirée dans le carré de ce rayon autour
    /// du point (Java `ServerPlayer::adjustSpawnLocation`), au centre du bloc.
    fn respawn_target(&self) -> ([f32; 3], [f32; 3]) {
        let eye = super::super::PLAYER_EYE_HEIGHT;
        if self.has_personal_spawn || self.current_dimension != 0 {
            // Bloc des pieds. La marge absorbe l'erreur des f32 : 201.62 - 1.62 donne 199.999995, que
            // floor() ramènerait à 199.
            let [x, y, z] = self.spawn_position;
            let block = [x.floor(), (y - eye + 1e-3).floor(), z.floor()];
            return (block, self.spawn_position);
        }
        let [x, y, z] = self.world_spawn_block.unwrap_or([
            self.spawn_position[0].floor() as i32,
            UNKNOWN_SPAWN_HEIGHT,
            self.spawn_position[2].floor() as i32,
        ]);
        let block = [x as f32, y as f32, z as f32];
        let radius = self.game_rules.int("spawnRadius").max(0);
        if radius == 0 {
            let feet = if y == UNKNOWN_SPAWN_HEIGHT {
                self.surface_feet(x, z)
                    .unwrap_or(self.spawn_position[1] - eye)
            } else {
                y as f32
            };
            return (block, [x as f32, feet + eye, z as f32]);
        }
        let side = 2 * radius as i64 + 1;
        let count = side * side;
        let step = coprime_step(count);
        let start = rand::Rng::gen_range(&mut rand::thread_rng(), 0..count);
        for i in 0..count {
            let k = (start + step * i) % count;
            let cx = x + (k % side) as i32 - radius;
            let cz = z + (k / side) as i32 - radius;
            if let Some(feet) = self.surface_feet(cx, cz) {
                return (block, [cx as f32 + 0.5, feet + eye, cz as f32 + 0.5]);
            }
        }
        (block, self.spawn_position)
    }

    /// Hauteur des pieds sur le plus haut bloc plein d'une colonne chargée, deux blocs d'air au-dessus.
    fn surface_feet(&self, x: i32, z: i32) -> Option<f32> {
        let mut cache = self.chunk_cache.lock().ok()?;
        if !cache.is_loaded(x, z) {
            return None;
        }
        super::super::spawn::find_surface_in_loaded_world(&mut cache, x, z).map(|y| (y + 1) as f32)
    }

    /// AddPlayer de ce joueur pour un autre (même contenu qu'à la connexion).
    pub(crate) fn add_player_packet(&self) -> Vec<u8> {
        mc_rs_proto::packets::player::AddPlayer {
            uuid: self.uuid.map(|u| *u.as_bytes()).unwrap_or([0u8; 16]),
            username: self.display_name.clone().unwrap_or_default(),
            runtime_entity_id: self.entity_runtime_id,
            platform_chat_id: String::new(),
            position: self.position,
            velocity: [0.0, 0.0, 0.0],
            pitch: self.pitch,
            yaw: self.yaw,
            head_yaw: self.head_yaw,
            gamemode: super::super::announced_game_type(self.gamemode, self.world_gamemode),
            entity_unique_id: self.entity_unique_id,
            permission_level: if self.is_op { 2 } else { 1 },
            command_permission: if self.is_op { 1 } else { 0 },
            build_platform: self.build_platform,
            metadata: {
                let mut metadata = self.player_metadata();
                metadata.extend(mc_rs_proto::packets::player::add_player_extra_metadata());
                metadata
            },
        }
        .encode()
    }
}

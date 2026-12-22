//! Entities targeted by a command: selection, damage, effects, summoning.

use super::*;

impl ExecutionContext<'_> {
    /// Dégâts à un mob : santé, mort, butin (chemin des attaques du joueur, `mob_damage.rs`).
    pub(super) fn apply_mob_damage(
        &mut self,
        runtime_id: u64,
        damage: f32,
        attacker: Option<u64>,
        cause: crate::event::entity::DamageCause,
    ) {
        let Some(unique) = self
            .mob_entities
            .get(runtime_id)
            .map(|m| m.base.entity_unique_id)
        else {
            return;
        };
        let looting = crate::player_looting_level(self.connections, attacker);
        let Some(result) = self
            .mob_entities
            .apply_attack(runtime_id, damage, attacker, cause, looting)
        else {
            return;
        };
        if let Some(hurt) = &result.hurt_packet {
            self.send_to_viewers(unique, packet_id::ACTOR_EVENT, hurt);
        }
        if let Some(update) = result.update_attributes_packet {
            self.send_to_viewers(unique, packet_id::UPDATE_ATTRIBUTES, &update);
        }
        for (id, bytes) in &result.death_packets {
            self.send_to_viewers(unique, *id, bytes);
        }
        // Le RemoveActor part à la fin de l'animation de mort (`MobEntityManager::corpses`).
        if result.died {
            self.server_state.scoreboard.forget_entity(unique);
        }
        if let Some(position) = result.death_position {
            for drop in result.drops {
                self.spawn_world_item_entity(PendingItemEntitySpawn::with_scatter(drop, position));
            }
        }
    }

    /// Suite d'un effet de statut sur un mob (`mob_effects`) : paquets aux joueurs qui le voient, puis coups.
    pub(super) fn send_mob_effect_outcome(
        &mut self,
        runtime_id: u64,
        outcome: Option<crate::mob_entities::EffectOutcome>,
    ) -> bool {
        let Some(outcome) = outcome else {
            return false;
        };
        let unique = runtime_id as i64;
        for (id, bytes) in &outcome.packets {
            self.send_to_viewers(unique, *id, bytes);
        }
        for (amount, cause) in outcome.damage {
            self.apply_mob_damage(runtime_id, amount, None, cause);
        }
        true
    }

    /// Auteur d'un coup (`/damage … entity <source>`) : un joueur ou un mob, `None` sinon.
    pub(super) fn attacker_of(&self, entity_id: u64) -> Option<crate::player::damage::Attacker> {
        if let Some(addr) = self.player_addr_by_entity(entity_id) {
            return self.connections.get(&addr).map(|c| c.as_attacker());
        }
        let mob = self.mob_entities.get(entity_id)?;
        Some(crate::player::damage::Attacker {
            runtime_id: entity_id,
            position: mob.base.position,
            kind: crate::player::damage::AttackerKind::Mob {
                actor_type: mob.kind.actor_type().to_string(),
            },
        })
    }

    /// Entité non vivante de ce tick : demande `action` et met la copie des sélecteurs à jour. Une entité de
    /// `/summon` pas encore créée change sa demande.
    pub(super) fn object_command(
        &mut self,
        entity_id: u64,
        action: crate::object_entities::ObjectAction,
    ) -> bool {
        use crate::object_entities::ObjectAction;
        let state = &mut self.server_state.command_state;
        if let Some(i) = state
            .summons
            .iter()
            .position(|s| s.unique_id as u64 == entity_id)
        {
            match action {
                ObjectAction::Kill(_) => {
                    state.summons.remove(i);
                }
                ObjectAction::Teleport { feet, .. } => state.summons[i].feet = feet,
                ObjectAction::PrimeTntMinecart(_) => return false,
            }
        } else if !state.objects.iter().any(|o| o.id == entity_id) {
            return false;
        } else {
            state.object_actions.push(action.clone());
        }
        match action {
            ObjectAction::Kill(_) => state.objects.retain(|o| o.id != entity_id),
            ObjectAction::Teleport { feet, .. } => {
                if let Some(object) = state.objects.iter_mut().find(|o| o.id == entity_id) {
                    object.position = feet;
                }
            }
            ObjectAction::PrimeTntMinecart(_) => {}
        }
        true
    }

    pub(super) fn selector_entities(&self) -> Vec<SelectorEntity> {
        let mut entities = Vec::new();
        for player in self.registry.players.values() {
            let connection = self.connections.get(&player.addr);
            let mut entity = player.selector_entity();
            if let Some(connection) = connection {
                // Le registre garde la position des yeux ; les sélecteurs mesurent depuis les pieds.
                entity.position =
                    super::super::context::feet_of_eyes(connection.position).map(|v| v as f32);
                entity.level = Some(
                    connection
                        .attributes
                        .must_get(crate::attribute::ids::EXPERIENCE_LEVEL)
                        .current_value as i32,
                );
                let mut tags: Vec<String> = connection.tags.iter().cloned().collect();
                tags.sort();
                entity.tags = tags;
            }
            entities.push(entity);
        }
        for item in self.item_entities.all() {
            let mut entity =
                SelectorEntity::new(item.entity_runtime_id, "minecraft:item", item.position);
            entity.unique_id = item.entity_unique_id;
            entity.dimension = item.dimension;
            entity.size = [0.25, 0.25];
            entity.families = vec!["item".to_string()];
            // BDS nomme un item au sol par le nom de son objet (« Raw Porkchop »).
            entity.display = Some(
                crate::item_registry::item_name_by_id(item.item.id)
                    .map(super::super::names::item_name)
                    .unwrap_or_else(|| "Item".to_string()),
            );
            entities.push(entity);
        }
        for mob in self.mob_entities.all() {
            let base = &mob.base;
            let mut entity =
                SelectorEntity::new(base.entity_runtime_id, &base.actor_type, base.position);
            entity.unique_id = base.entity_unique_id;
            entity.name = base
                .metadata
                .iter()
                .find_map(|(key, _, value)| match value {
                    mc_rs_proto::packets::player::MetadataValue::String(name)
                        if *key == 4 && !name.is_empty() =>
                    {
                        Some(name.clone())
                    }
                    _ => None,
                });
            entity.families = crate::entities_vanilla::families(&entity.entity_type).to_vec();
            entity.display = Some(base.display_name.clone());
            entity.rotation = [base.yaw, base.pitch];
            entity.dimension = base.dimension;
            let (width, height) = mob.kind.size();
            entity.size = [width, height];
            entity.tags = base.tags.clone();
            entities.push(entity);
        }
        // Entités non vivantes (`object_entities.rs`), puis celles de `/summon` demandées depuis la dernière copie.
        let objects = &self.server_state.command_state.objects;
        entities.extend(objects.iter().cloned());
        entities.extend(
            self.server_state
                .command_state
                .summons
                .iter()
                .filter(|s| !objects.iter().any(|o| o.unique_id == s.unique_id))
                .map(|s| crate::object_entities::selector_entity(&s.object())),
        );
        entities
    }

    pub(super) fn remove_entity(&mut self, entity_id: u64) -> Result<(), String> {
        if let Some(entity) = self.item_entities.remove(entity_id) {
            let remove_packet = entity.remove_packet();
            let uid = entity.entity_unique_id;
            let targets: Vec<std::net::SocketAddr> = self
                .connections
                .iter_mut()
                .filter_map(|(addr, conn)| {
                    if !conn.is_in_game() {
                        return None;
                    }
                    if !conn.visible_entities.remove(&uid) {
                        return None;
                    }
                    Some(*addr)
                })
                .collect();
            for addr in targets {
                self.send_compressed(addr, packet_id::REMOVE_ACTOR, &remove_packet);
            }
            return Ok(());
        }
        if let Some(entity) = self.mob_entities.remove(entity_id) {
            let position = entity.base.position;
            let drops = entity.kind.default_loot();
            let remove_packet = entity.remove_packet();
            let uid = entity.base.entity_unique_id;
            let targets: Vec<std::net::SocketAddr> = self
                .connections
                .iter_mut()
                .filter_map(|(addr, conn)| {
                    if !conn.is_in_game() {
                        return None;
                    }
                    if !conn.visible_entities.remove(&uid) {
                        return None;
                    }
                    Some(*addr)
                })
                .collect();
            for addr in targets {
                self.send_compressed(addr, packet_id::REMOVE_ACTOR, &remove_packet);
            }
            for drop in drops {
                self.spawn_world_item_entity(PendingItemEntitySpawn::stationary(drop, position));
            }
            return Ok(());
        }
        Err("Entity could not be removed.".to_string())
    }

    pub(super) fn teleport_entity(
        &mut self,
        entity_id: u64,
        feet: [f64; 3],
        rotation: Option<[f32; 2]>,
        dimension: Option<i32>,
    ) -> bool {
        if let Some(addr) = self.player_addr_by_entity(entity_id) {
            let Some(connection) = self.connections.get_mut(&addr) else {
                return false;
            };
            // The head keeps its yaw: BDS 1.26.70.3 sends the previous one in the MovePlayer (suite `commandes-tp`).
            if let Some([yaw, pitch]) = rotation {
                connection.yaw = yaw;
                connection.pitch = pitch;
            }
            let feet = [feet[0] as f32, feet[1] as f32, feet[2] as f32];
            let eyes = [
                feet[0],
                feet[1] + crate::connection::PLAYER_EYE_HEIGHT,
                feet[2],
            ];
            let packets = match dimension {
                Some(dim) if dim != connection.current_dimension => {
                    connection.change_dimension(dim, eyes, true)
                }
                // MovePlayer de `/tp` relevé sur BDS : cause « commande », `OnGround` faux.
                _ => connection.teleport_by_command(feet),
            };
            self.registry.update_position(
                &addr,
                connection.position,
                connection.pitch,
                connection.yaw,
                connection.head_yaw,
            );
            for packet in packets {
                self.send_prepared(addr, packet);
            }
            return true;
        }
        let position = [feet[0] as f32, feet[1] as f32, feet[2] as f32];
        if let Some(mob) = self.mob_entities.get_mut(entity_id) {
            mob.base.position = position;
            if let Some([yaw, pitch]) = rotation {
                mob.base.yaw = yaw;
                mob.base.head_yaw = yaw;
                mob.base.body_yaw = yaw;
                mob.base.pitch = pitch;
            }
            if let Some(dim) = dimension {
                mob.base.dimension = dim;
            }
            let packet = mob.base.move_absolute_packet(false, true);
            let uid = mob.base.entity_unique_id;
            self.send_to_viewers(uid, packet_id::MOVE_ACTOR_ABSOLUTE, &packet);
            return true;
        }
        if let Some(item) = self.item_entities.get_mut(entity_id) {
            item.position = position;
            if let Some(dim) = dimension {
                item.dimension = dim;
            }
            let packet = item.move_absolute_packet(false);
            let uid = item.entity_unique_id;
            self.send_to_viewers(uid, packet_id::MOVE_ACTOR_ABSOLUTE, &packet);
            return true;
        }
        // shortcut: une entité non vivante ne change pas de dimension par `/tp` (BDS non relevé), à reprendre avec
        // un relevé de `/tp @e[type=tnt]` vers une autre dimension
        self.object_command(
            entity_id,
            crate::object_entities::ObjectAction::Teleport {
                runtime_id: entity_id,
                feet: position,
            },
        )
    }

    pub(super) fn entity_tag(&mut self, entity_id: u64, tag: &str, add: bool) -> bool {
        if let Some(addr) = self.player_addr_by_entity(entity_id) {
            let Some(connection) = self.connections.get_mut(&addr) else {
                return false;
            };
            return if add {
                connection.tags.insert(tag.to_string())
            } else {
                connection.tags.remove(tag)
            };
        }
        if let Some(mob) = self.mob_entities.get_mut(entity_id) {
            let tags = &mut mob.base.tags;
            let present = tags.iter().any(|t| t == tag);
            return match (add, present) {
                (true, false) => {
                    tags.push(tag.to_string());
                    true
                }
                (false, true) => {
                    tags.retain(|t| t != tag);
                    true
                }
                _ => false,
            };
        }
        // shortcut: les items au sol n'ont pas de liste de tags, à ajouter si un monde en a besoin.
        false
    }

    pub(super) fn kill_entity(&mut self, entity_id: u64) -> bool {
        if let Some(addr) = self.player_addr_by_entity(entity_id) {
            let Some(connection) = self.connections.get_mut(&addr) else {
                return false;
            };
            if !connection.is_alive() {
                return false;
            }
            // PMMP `KillCommand` : dégâts `SUICIDE` de 1000, qui passent outre le mode de jeu.
            let mut source = crate::player::damage::DamageSource::new(
                crate::event::entity::DamageCause::Suicide,
                1000.0,
            );
            connection.attack(&mut source);
            // BDS 1.26.66.1 diffuse le message de mort avant la réponse de la commande : il part tout
            // de suite au lieu d'attendre la boucle principale.
            let mut death_messages = Vec::new();
            connection
                .player
                .out
                .requests
                .retain(|request| match request {
                    crate::player::WorldRequest::BroadcastText(payload) => {
                        death_messages.push(payload.clone());
                        false
                    }
                    _ => true,
                });
            let killed = !source.cancelled;
            for payload in death_messages {
                self.broadcast_compressed(packet_id::TEXT, &payload);
            }
            return killed;
        }
        if self.mob_entities.get(entity_id).is_some() {
            let max = self
                .mob_entities
                .get(entity_id)
                .map(|m| m.kind.max_health())
                .unwrap_or(20.0);
            self.apply_mob_damage(
                entity_id,
                max.max(1.0) * 1000.0,
                None,
                crate::event::entity::DamageCause::Suicide,
            );
            return true;
        }
        // TNT, cristal, orbe, projectile, éclair : BDS 1.26.66.1 n'envoie que le RemoveActor.
        if self.object_command(
            entity_id,
            crate::object_entities::ObjectAction::Kill(entity_id),
        ) {
            return true;
        }
        self.remove_entity(entity_id).is_ok()
    }

    pub(super) fn damage_entity(
        &mut self,
        entity_id: u64,
        amount: f32,
        cause: &str,
        damager: Option<u64>,
    ) -> bool {
        if let Some(addr) = self.player_addr_by_entity(entity_id) {
            let attacker = damager.and_then(|id| self.attacker_of(id));
            let cause = super::super::vanilla::damage_cause(cause);
            let mut source = match attacker {
                Some(attacker) => {
                    crate::player::damage::DamageSource::by_entity(attacker, cause, amount, 0, 0)
                }
                None => crate::player::damage::DamageSource::new(cause, amount),
            };
            // `Connection::attack` (PMMP `Player::attack`) : créatif et spectateur, temps
            // d'invulnérabilité, armure, effets, événement des extensions.
            let Some(conn) = self.connections.get_mut(&addr) else {
                return false;
            };
            conn.attack(&mut source);
            return !source.cancelled;
        }
        let damager_kind = damager
            .and_then(|id| self.mob_entities.get(id))
            .map(|m| m.kind);
        if let Some(mob) = self.mob_entities.get_mut(entity_id) {
            use crate::event::entity::DamageCause;
            let cause = super::super::vanilla::damage_cause(cause);
            // Wither en charge, ou frappé par un mort-vivant : « commands.damage.failed » chez BDS 1.26.70.3
            // (`wither/charge-invulnerable`, `wither/insensible`).
            if crate::mob_wither::ignores_damage(mob, cause, damager_kind) {
                return false;
            }
            // Wagonnet à TNT touché par le feu : la mèche s'allume, il n'est pas détruit (BDS 1.26.66.1).
            if mob.kind == MobKind::TntMinecart
                && matches!(
                    cause,
                    DamageCause::Fire | DamageCause::FireTick | DamageCause::Lava
                )
            {
                self.server_state.command_state.object_actions.push(
                    crate::object_entities::ObjectAction::PrimeTntMinecart(entity_id),
                );
                return true;
            }
            self.apply_mob_damage(entity_id, amount, damager, cause);
            return true;
        }
        false
    }

    pub(super) fn summon_entity(
        &mut self,
        entity_type: &str,
        feet: [f64; 3],
        rotation: [f32; 2],
        dimension: i32,
        name: Option<&str>,
        event: Option<&str>,
    ) -> Result<u64, String> {
        if !crate::entities_vanilla::is_summonable(entity_type) {
            return Err(format!("{entity_type} n'est pas invocable"));
        }
        if let Some(kind) = crate::summon::SummonKind::parse(entity_type) {
            let unique_id = crate::player_registry::next_entity_id();
            self.server_state
                .command_state
                .summons
                .push(crate::summon::Summon {
                    kind,
                    unique_id,
                    feet: feet.map(|v| v as f32),
                    dimension,
                });
            return Ok(unique_id as u64);
        }
        let kind = MobKind::parse(entity_type)
            .ok_or_else(|| format!("{entity_type} : entité sans type de mob"))?;
        let position = [feet[0] as f32, feet[1] as f32, feet[2] as f32];
        let mut rng = rand::thread_rng();
        let mut entity =
            if crate::entity_interact::spawn_rolls::summoned_baby(kind, event, &mut rng) {
                self.mob_entities.spawn_baby(kind, position)
            } else {
                self.mob_entities.spawn(kind, position)
            };
        let runtime_id = entity.base.entity_runtime_id;
        if let Ok(cache) = self.chunk_cache.lock() {
            let [x, y, z] = feet.map(|v| v.floor() as i32);
            let tags = crate::entity_properties::biome_tags_at(&cache, x, y, z);
            crate::entity_interact::villager_life::apply_spawn_event(
                &mut entity,
                event,
                tags,
                &mut rng,
            );
            entity.spawned_in_world(tags, self.current_difficulty());
        }
        crate::raid::captain::apply_spawn_event(&mut entity, event, self.current_difficulty());
        entity.roll_health();
        let slime_size = kind
            .is_slime()
            .then(|| crate::mob_entities::MobEntityManager::slime_size_for_event(event))
            .flatten();
        if let Some(size) = slime_size {
            entity.apply_slime_size(size);
        }
        entity.base.yaw = rotation[0];
        entity.base.head_yaw = rotation[0];
        entity.base.body_yaw = rotation[0];
        entity.base.pitch = rotation[1];
        entity.base.dimension = dimension;
        if let Some(name) = name.filter(|n| !n.is_empty()) {
            super::super::vanilla::set_name_tag(&mut entity.base.metadata, name);
        }
        if let Some(stored) = self.mob_entities.get_mut(runtime_id) {
            stored.base = entity.base.clone();
            stored.equipment = entity.equipment.clone();
            stored.state = entity.state.clone();
            if let Some(size) = slime_size {
                stored.apply_slime_size(size);
            }
        }
        use crate::entity_interact::mob_riding;
        let mounted = if kind == MobKind::ZombieHorse && event == Some(mob_riding::SPAWN_WITH_RIDER)
        {
            mob_riding::spawn_zombie_rider(self.mob_entities, runtime_id, self.current_difficulty())
        } else {
            None
        };
        if mounted.is_some() {
            entity = self
                .mob_entities
                .get(runtime_id)
                .expect("monture créée")
                .clone();
        }
        let (targets, mut packets) = crate::mob_network::announce_spawn(self.connections, &entity);
        // BDS 1.26.70.3 (`sons-melee`): a mob summoned with a spawn event other than `minecraft:entity_spawned` makes
        // no `spawn` sound (six species with `as_adult`, `spawn_adult` or `spawn_skilled_adult`).
        if event.is_some_and(|e| e != "minecraft:entity_spawned") {
            packets.retain(|(id, _)| *id != packet_id::LEVEL_SOUND_EVENT);
        }
        if let Some(addr) = self.source_addr() {
            let player = self.connections.get(&addr).map(|c| c.entity_runtime_id);
            let event = player.and_then(|p| {
                entity.entity_spawn_event(p, crate::mob_entities::SpawnOrigin::Summon)
            });
            if let Some(event) = event {
                self.send_compressed(addr, packet_id::ACTOR_EVENT, &event);
            }
        }
        for addr in targets {
            for (id, bytes) in &packets {
                self.send_compressed(addr, *id, bytes);
            }
        }
        if let Some((rider_id, link)) = mounted {
            if let Some(rider) = self.mob_entities.get(rider_id) {
                let (targets, packets) =
                    crate::mob_network::announce_spawn(self.connections, rider);
                let link_packet = mc_rs_proto::packets::entity::SetActorLink { link }.encode();
                for addr in targets {
                    for (id, bytes) in &packets {
                        self.send_compressed(addr, *id, bytes);
                    }
                    self.send_compressed(addr, packet_id::SET_ACTOR_LINK, &link_packet);
                }
            }
        }
        Ok(runtime_id)
    }

    pub(super) fn replace_mob_slot(
        &mut self,
        entity_id: u64,
        slot_type: &str,
        item: ItemStack,
    ) -> bool {
        let Some(mob) = self.mob_entities.get_mut(entity_id) else {
            return false;
        };
        if slot_type == "slot.inventory" {
            if mob.kind != crate::mob_entities::MobKind::Allay {
                return false;
            }
            mob.state.chest_items = if item.is_air() {
                Vec::new()
            } else {
                vec![item]
            };
            return true;
        }
        let Some(slot) = mob.equipment.slot_mut(slot_type) else {
            return false;
        };
        *slot = (!item.is_air()).then_some(item);
        let unique = mob.base.entity_unique_id;
        let packets = mob.equipment.slot_packets(entity_id, slot_type);
        for (id, bytes) in &packets {
            self.send_to_viewers(unique, *id, bytes);
        }
        true
    }
}

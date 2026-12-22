//! Tick of the mobs, dimension by dimension, and what it asks of the server.

use super::*;

impl Server {
    /// AI and physics of the mobs of each active dimension.
    pub(super) fn tick_mobs(&mut self, game_tick: bool) {
        // Fix deadlock : on NE tient PAS le guard `chunk_cache` pendant
        // les envois réseau (raknet.send_to_session). On collecte le
        // résultat du tick sous lock, on relâche le guard, PUIS on
        // émet les paquets. Tenir un std::sync::Mutex pendant un appel
        // réseau potentiellement bloquant est une cause de gel.
        // Snapshot des joueurs en jeu pour l'IA des mobs (sensors).
        // Dégâts mêlée/flèche des mobs mis à l'échelle selon la difficulté.
        let difficulty = self.server_state.effective_difficulty();
        let dmg_mult = difficulty_damage_multiplier(difficulty);
        self.mob_entities.difficulty = difficulty;
        // Jour (sun-burning des zombies/skeletons) : hors plage de nuit Bedrock.
        let is_day = crate::world::tick::is_daytime(self.world_state.time);
        // IA des mobs + flèches, tickées PAR dimension active : chaque monde
        // contre son propre cache, avec seulement SES joueurs (ciblage correct).
        for tick_dim in active_dimensions(&self.connections) {
            self.tick_mobs_of(tick_dim, game_tick, is_day, difficulty, dmg_mult);
        }
    }

    /// Mobs of one dimension against its own world and its own players.
    pub(super) fn tick_mobs_of(
        &mut self,
        tick_dim: i32,
        game_tick: bool,
        is_day: bool,
        difficulty: i32,
        dmg_mult: f32,
    ) {
        let dim_cache_arc = self.worlds.arc(tick_dim);
        let player_snapshots: Vec<crate::ai::PlayerSnapshot> = self
            .connections
            .values()
            .filter(|c| c.is_in_game() && c.current_dimension == tick_dim)
            .map(|c| crate::ai::PlayerSnapshot {
                runtime_id: c.entity_runtime_id,
                // Pieds du joueur : l'IA ajoute elle-même la hauteur des yeux.
                position: c.feet_position(),
                gamemode: c.gamemode,
                alive: c
                    .attributes
                    .must_get(crate::attribute::ids::HEALTH)
                    .current_value
                    > 0.0,
                held_item: c
                    .inventory
                    .slots
                    .get(c.inventory.held_slot as usize)
                    .map(|s| s.item.id)
                    .unwrap_or(0),
                look_dir: {
                    // Vecteur de visée (convention Bedrock yaw/pitch).
                    let (sy, cy) = c.yaw.to_radians().sin_cos();
                    let (sp, cp) = c.pitch.to_radians().sin_cos();
                    [-sy * cp, -sp, cy * cp]
                },
                mob: false,
            })
            .collect();
        if game_tick {
            for conn in self
                .connections
                .values_mut()
                .filter(|c| c.current_dimension == tick_dim)
            {
                if std::mem::take(&mut conn.player.shoulder_drop) {
                    self.mob_entities.drop_shoulders(conn.entity_runtime_id);
                }
            }
        }
        // IA et physique des mobs au tick de jeu (20 par seconde), comme Bedrock.
        // Le soleil ne brûle les morts-vivants que dans l'Overworld.
        let mob_tick_result = match dim_cache_arc.lock() {
            Ok(mut cache) if game_tick => Some(self.mob_entities.tick(
                &mut cache,
                &player_snapshots,
                is_day && tick_dim == 0,
            )),
            _ => None,
        };
        if let Some(tick_result) = mob_tick_result {
            self.apply_mob_tick(tick_result, tick_dim, &dim_cache_arc, difficulty, dmg_mult);
        }
    }

    /// Attacks, deaths, packets and block changes of one tick of the mobs.
    pub(super) fn apply_mob_tick(
        &mut self,
        tick_result: crate::mob_entities::TickResult,
        tick_dim: i32,
        dim_cache_arc: &Arc<Mutex<ChunkCache>>,
        difficulty: i32,
        dmg_mult: f32,
    ) {
        crate::mob_network::broadcast(
            &mut self.connections,
            &mut self.raknet,
            &mut self.mob_entities,
            tick_dim,
        );
        // Attaques mob→joueur (drainées hors du tick, comme les
        // syncedActions d'Allay) : on réutilise le chemin combat PvP.
        for effect in tick_result.attack_requests {
            self.apply_mob_effect(effect, tick_dim, dim_cache_arc, difficulty, dmg_mult);
        }
        // Crocs d'évocateur : paquets de la dimension, puis coups aux joueurs (dégâts magiques,
        // recul depuis l'évocateur comme chez BDS).
        for (dimension, id, bytes) in tick_result.dimension_packets {
            broadcast_packet_dim(
                &mut self.connections,
                &mut self.raknet,
                dimension,
                id,
                &bytes,
            );
        }
        for hit in tick_result.fang_hits {
            apply_mob_attack_to_player(
                &mut self.connections,
                &mut self.raknet,
                &mut self.item_entities,
                &mut self.passive_entities,
                &mut self.mob_entities,
                hit.owner,
                hit.owner_position,
                hit.player,
                crate::event::entity::DamageCause::Magic,
                crate::mob_spells::FANG_DAMAGE,
                None,
                None,
            );
        }
        // Corps des mobs morts, au bout de l'animation de mort : RemoveActor, puis XP.
        for (dimension, bytes) in tick_result.sounds {
            broadcast_packet_dim(
                &mut self.connections,
                &mut self.raknet,
                dimension,
                packet_id::LEVEL_SOUND_EVENT,
                &bytes,
            );
        }
        for corpse in tick_result.corpses_removed {
            self.remove_corpse(corpse, dim_cache_arc);
        }
        // Retrait des mobs trop éloignés ou incompatibles avec la difficulté paisible.
        for mob in tick_result.despawned {
            let remove_bytes = mob.remove_packet();
            broadcast_entity_remove_culled(
                &mut self.connections,
                &mut self.raknet,
                mob.base.entity_unique_id,
                &remove_bytes,
            );
        }
        // Effets de statut des mobs (`mob_effects`) : MobEffect, métadonnées, attributs.
        for (unique, id, bytes) in tick_result.viewer_packets {
            broadcast_entity_packet_culled(
                &mut self.connections,
                &mut self.raknet,
                unique,
                id,
                &bytes,
            );
        }
        apply_wither_block_breaks(
            &mut self.connections,
            &mut self.raknet,
            &mut self.item_entities,
            dim_cache_arc,
            self.mob_entities.mob_griefing,
            tick_result.wither_block_breaks,
        );
        // Explosions des withers : fin de charge, moitié de vie (avec ses wither squelettes).
        for (runtime_id, center) in tick_result.wither_explosions {
            self.explode_wither(runtime_id, center, dim_cache_arc);
        }
        // Changements de flag (ONFIRE du sun-burning) → SetActorData cullé.
        for (unique, bytes) in tick_result.metadata_updates {
            for (addr, conn) in self.connections.iter_mut() {
                if conn.is_in_game() && conn.visible_entities.contains(&unique) {
                    let pkt = conn.encode_compressed_packet(packet_id::SET_ACTOR_DATA, &bytes);
                    let prep = conn.prepare_for_send(pkt);
                    self.raknet
                        .send_to_session(addr, prep, Reliability::ReliableOrdered, true);
                }
            }
        }
        // Dégâts environnementaux (feu, chute) : mêmes conséquences que PvE.
        // Pas d'agresseur → aucune colère (`hurt_by_target`).
        for (id, amount, cause) in tick_result.damage_requests {
            apply_mob_damage_broadcast(
                &mut self.mob_entities,
                &mut self.connections,
                &mut self.raknet,
                &mut self.item_entities,
                id,
                amount,
                None,
                cause,
            );
        }
        // Changements de blocs (mouton qui mange l'herbe) → UpdateBlock.
        for (pos, runtime_id) in tick_result.block_changes {
            let payload = mc_rs_proto::packets::world::UpdateBlock {
                position: pos,
                runtime_id,
                flags: 3,
                layer: 0,
            }
            .encode();
            broadcast_packet_dim(
                &mut self.connections,
                &mut self.raknet,
                tick_dim,
                packet_id::UPDATE_BLOCK,
                &payload,
            );
        }
    }

    /// One attack, shot or explosion decided by the AI of a mob.
    pub(super) fn apply_mob_effect(
        &mut self,
        effect: crate::ai::AiEffect,
        tick_dim: i32,
        dim_cache_arc: &Arc<Mutex<ChunkCache>>,
        difficulty: i32,
        dmg_mult: f32,
    ) {
        match effect {
            crate::ai::AiEffect::Attack {
                attacker_runtime_id,
                attacker_position,
                target_runtime_id,
                damage,
                kinetic,
            } => {
                // Coup de mêlée : ActorEvent 4 (`ARM_SWING`), comme BDS 1.26.66.1
                // (suite survie-combat), et pas un Animate.
                // Le coup au contact du slime (`area_attack`) n'a pas d'ARM_SWING chez BDS.
                let contact = self
                    .mob_entities
                    .get(attacker_runtime_id)
                    .is_some_and(|m| crate::ai::slime::moves_by_jumps(m.kind));
                if kinetic.is_none() {
                    if !contact {
                        let swing = crate::combat_packets::encode_actor_event(
                            attacker_runtime_id,
                            crate::combat_packets::actor_event::ARM_SWING,
                            0,
                        );
                        broadcast_packet_dim(
                            &mut self.connections,
                            &mut self.raknet,
                            tick_dim,
                            packet_id::ACTOR_EVENT,
                            &swing,
                        );
                    }
                    // `attack` at mid-height of the mob's box on the next tick, blocked or not
                    // (BDS 1.26.70.3: `bouclier/pare-zombie`, `zombie-de-dos`, `sons-melee`).
                    if let Some(mob) = self
                        .mob_entities
                        .get_mut(attacker_runtime_id)
                        .filter(|m| crate::mob_entities::plays_attack_sound(m.kind))
                    {
                        mob.attack_sound_due = true;
                    }
                }
                // Cible qui est un mob (villageois visé par un zombie) : coup porté au mob.
                if self.mob_entities.get(target_runtime_id).is_some() {
                    crate::mob_vs_mob::strike(
                        &mut self.mob_entities,
                        &mut self.connections,
                        &mut self.raknet,
                        &mut self.item_entities,
                        attacker_runtime_id,
                        target_runtime_id,
                        damage,
                        difficulty,
                    );
                    return;
                }
                let (fire, effect) = if kinetic.is_none() {
                    (
                        self.mob_entities
                            .fire_spread_seconds(attacker_runtime_id, difficulty),
                        self.mob_entities
                            .attack_effect(attacker_runtime_id, difficulty),
                    )
                } else {
                    (None, None)
                };
                let landed = apply_mob_attack_to_player(
                    &mut self.connections,
                    &mut self.raknet,
                    &mut self.item_entities,
                    &mut self.passive_entities,
                    &mut self.mob_entities,
                    attacker_runtime_id,
                    attacker_position,
                    target_runtime_id,
                    crate::event::entity::DamageCause::EntityAttack,
                    damage * dmg_mult,
                    None,
                    kinetic,
                );
                if let Some(conn) = self
                    .connections
                    .values_mut()
                    .find(|c| landed && c.entity_runtime_id == target_runtime_id)
                {
                    if let Some(seconds) = fire {
                        conn.set_on_fire(seconds);
                    }
                    if let Some(effect) = effect {
                        conn.add_effect(effect);
                    }
                }
            }
            crate::ai::AiEffect::Explode {
                attacker_runtime_id,
                center,
            } => {
                apply_mob_explosion(
                    &mut self.connections,
                    &mut self.raknet,
                    &mut self.item_entities,
                    &mut self.passive_entities,
                    &mut self.mob_entities,
                    dim_cache_arc,
                    crate::explosion::ExplosionSource::Creeper,
                    attacker_runtime_id,
                    center,
                );
            }
            crate::ai::AiEffect::DragonFlame { dragon, at } => {
                crate::mob_projectiles::dragon_flame(&mut self.projectiles, dragon, at, tick_dim);
            }
            shot @ (crate::ai::AiEffect::ShootArrow { .. }
            | crate::ai::AiEffect::ShootFireball { .. }) => {
                let sounds = crate::mob_projectiles::launch(
                    &mut self.projectiles,
                    &self.mob_entities,
                    &self.connections,
                    &shot,
                    tick_dim,
                    dmg_mult,
                );
                for sound in &sounds {
                    broadcast_packet_dim(
                        &mut self.connections,
                        &mut self.raknet,
                        tick_dim,
                        packet_id::LEVEL_SOUND_EVENT,
                        sound,
                    );
                }
            }
        }
    }

    /// End of the death animation of a mob: removal, loot, replacement, experience.
    pub(super) fn remove_corpse(
        &mut self,
        corpse: crate::mob_entities::Corpse,
        dim_cache_arc: &Arc<Mutex<ChunkCache>>,
    ) {
        // Monture d'un perroquet d'épaule : le joueur lui-même, qui ne figure pas dans ses entités
        // visibles. Destinataires relevés avant le retrait du corps, qui l'en ôte.
        let shoulder_viewers: Vec<SocketAddr> = corpse
            .dismount
            .as_ref()
            .filter(|link| {
                self.connections
                    .values()
                    .any(|c| c.entity_unique_id == link.ridden_unique_id)
            })
            .map(|link| {
                self.connections
                    .iter()
                    .filter(|(_, c)| {
                        c.is_in_game()
                            && (c.entity_unique_id == link.ridden_unique_id
                                || c.visible_entities.contains(&corpse.unique))
                    })
                    .map(|(addr, _)| *addr)
                    .collect()
            })
            .unwrap_or_default();
        // Fin de la mort du wither : second ActorEvent de mort, dernière explosion, puis retrait et
        // butin (BDS 1.26.70.3, harnais `wither/mort`).
        let wither = corpse.wither;
        if let Some(dying) = &wither {
            broadcast_entity_packet_culled(
                &mut self.connections,
                &mut self.raknet,
                corpse.unique,
                packet_id::ACTOR_EVENT,
                &crate::combat_packets::death_animation(dying.runtime_id),
            );
            apply_mob_explosion(
                &mut self.connections,
                &mut self.raknet,
                &mut self.item_entities,
                &mut self.passive_entities,
                &mut self.mob_entities,
                dim_cache_arc,
                crate::explosion::ExplosionSource::Wither,
                dying.runtime_id,
                dying.explosion_center(),
            );
        }
        broadcast_entity_remove_culled(
            &mut self.connections,
            &mut self.raknet,
            corpse.unique,
            &corpse.remove,
        );
        if let Some(dying) = wither {
            for drop in dying.drops {
                spawn_and_broadcast_item_entity(
                    "mob-death",
                    &mut self.connections,
                    &mut self.raknet,
                    &mut self.item_entities,
                    PendingItemEntitySpawn::with_scatter(drop, dying.position)
                        .with_dimension(corpse.dimension),
                );
            }
        }
        if let Some(link) = corpse.dismount {
            let ridden = link.ridden_unique_id;
            let payload = mc_rs_proto::packets::entity::SetActorLink { link }.encode();
            if shoulder_viewers.is_empty() {
                broadcast_entity_packet_culled(
                    &mut self.connections,
                    &mut self.raknet,
                    ridden,
                    packet_id::SET_ACTOR_LINK,
                    &payload,
                );
            }
            for addr in &shoulder_viewers {
                if let Some(conn) = self.connections.get_mut(addr) {
                    let pkt = conn.encode_compressed_packet(packet_id::SET_ACTOR_LINK, &payload);
                    let prep = conn.prepare_for_send(pkt);
                    self.raknet
                        .send_to_session(addr, prep, Reliability::ReliableOrdered, true);
                }
            }
        }
        // Villageois relevé en zombie-villageois, zombie-villageois guéri : le remplaçant apparaît
        // juste après le RemoveActor, comme chez BDS.
        if let Some(replacement) = corpse.replacement {
            crate::zombification::spawn_replacement(
                &mut self.connections,
                &mut self.raknet,
                &mut self.mob_entities,
                *replacement,
            );
        }
        // Orbes de tailles PMMP `splitIntoOrbSizes`, comme BDS 1.26.70.3 (wither : 37, 7, 3 et 3).
        if let Some((position, xp)) = corpse.xp {
            for size in crate::passive_entities::split_into_orb_sizes(xp) {
                spawn_and_broadcast_xp_orb(
                    &mut self.connections,
                    &mut self.raknet,
                    &mut self.passive_entities,
                    corpse.dimension,
                    position,
                    size,
                );
            }
        }
    }

    /// Explosion of a wither, with its wither skeletons at half health.
    pub(super) fn explode_wither(
        &mut self,
        runtime_id: u64,
        center: [f32; 3],
        dim_cache_arc: &Arc<Mutex<ChunkCache>>,
    ) {
        let half = self.mob_entities.get(runtime_id).and_then(|m| {
            crate::mob_wither::half_skeletons(m, center).map(|h| (h, m.base.dimension))
        });
        apply_mob_explosion(
            &mut self.connections,
            &mut self.raknet,
            &mut self.item_entities,
            &mut self.passive_entities,
            &mut self.mob_entities,
            dim_cache_arc,
            crate::explosion::ExplosionSource::Wither,
            runtime_id,
            center,
        );
        if let Some(((count, at), dimension)) = half {
            let difficulty = self.mob_entities.difficulty;
            for _ in 0..count {
                let mut skeleton = self
                    .mob_entities
                    .spawn(crate::mob_entities::MobKind::WitherSkeleton, at);
                skeleton.spawned_in_world(&[], difficulty);
                skeleton.base.dimension = dimension;
                if let Some(stored) = self.mob_entities.get_mut(skeleton.base.entity_runtime_id) {
                    stored.base = skeleton.base;
                    stored.equipment = skeleton.equipment;
                }
            }
        }
    }
}

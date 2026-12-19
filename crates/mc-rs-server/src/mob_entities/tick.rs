//! One game tick of the mobs of a dimension (`MobEntityManager::tick`).

use std::collections::HashMap;

use super::*;

impl MobEntityManager {
    pub fn tick(
        &mut self,
        chunk_cache: &mut ChunkCache,
        players: &[PlayerSnapshot],
        is_day: bool,
    ) -> TickResult {
        use crate::ai::kinetic::{self, Wielder};
        use crate::entity_interact::mob_riding;
        use mc_rs_proto::packets::player::entity_flags;

        let mut despawned = Vec::new();
        if self.difficulty == 0 {
            let ids: Vec<_> = self
                .entities
                .iter()
                .filter(|(_, entity)| {
                    entity.base.dimension == chunk_cache.dimension()
                        && entity.kind.despawns_in_peaceful()
                })
                .map(|(&id, _)| id)
                .collect();
            despawned.extend(ids.into_iter().filter_map(|id| self.remove(id)));
        }
        self.births.append(&mut self.pending_births);
        let (end_crystals, mob_griefing) = (self.end_crystals, self.mob_griefing);
        let mut attack_requests = Vec::new();
        let mut sounds = Vec::new();
        let mut to_despawn = Vec::new();
        let mut metadata_updates = Vec::new();
        let mut damage_requests = Vec::new();
        let mut block_changes = Vec::new();
        let mut viewer_packets = Vec::new();
        let mut bee_requests = Vec::new();
        let ids = self.entities.keys().copied().collect::<Vec<_>>();
        // Joueurs, plus les villageois et marchands vivants de la dimension : cibles des espèces qui les chassent
        // (`ai::species::villager_target`).
        let dimension = chunk_cache.dimension();
        let hunted: Vec<PlayerSnapshot> = players
            .iter()
            .copied()
            .chain(
                self.entities
                    .values()
                    .filter(|e| {
                        e.base.dimension == dimension
                            && matches!(e.kind, MobKind::Villager | MobKind::WanderingTrader)
                            && e.health() > 0.0
                    })
                    .map(|e| PlayerSnapshot {
                        runtime_id: e.base.entity_runtime_id,
                        position: e.base.position,
                        gamemode: 0,
                        alive: true,
                        held_item: 0,
                        look_dir: [0.0, 0.0, 1.0],
                        mob: true,
                    }),
            )
            .collect();
        // Le noyé ne prend un villageois pour cible que s'il est dans l'eau ou s'il fait nuit (`drowned.json` :
        // `in_water` du villageois ou `is_daytime` faux).
        let drowned_hunted: Vec<PlayerSnapshot> = hunted
            .iter()
            .copied()
            .filter(|t| !t.mob || !is_day || in_water(chunk_cache, t.position))
            .collect();
        // Joueurs, plus les mobs que le wither prend pour cible (`ai::species::mob_target`), s'il y a un wither.
        let wither_prey: Vec<PlayerSnapshot> = if self
            .entities
            .values()
            .any(|e| e.kind == MobKind::Wither && e.base.dimension == dimension)
        {
            players
                .iter()
                .copied()
                .chain(
                    self.entities
                        .values()
                        .filter(|e| e.base.dimension == dimension && e.is_wither_prey())
                        .map(|e| PlayerSnapshot {
                            runtime_id: e.base.entity_runtime_id,
                            position: e.base.position,
                            gamemode: 0,
                            alive: true,
                            held_item: 0,
                            look_dir: [0.0, 0.0, 1.0],
                            mob: true,
                        }),
                )
                .collect()
        } else {
            Vec::new()
        };
        // Living mobs the villagers flee (`ai::species::villager_avoids`), if there is a villager.
        let villager_threats: Vec<[f32; 3]> = if self
            .entities
            .values()
            .any(|e| e.kind == MobKind::Villager && e.base.dimension == dimension)
        {
            self.entities
                .values()
                .filter(|e| {
                    e.base.dimension == dimension
                        && e.health() > 0.0
                        && crate::ai::species::villager_avoids(e.kind)
                })
                .map(|e| e.base.position)
                .collect()
        } else {
            Vec::new()
        };
        // Effets de statut (`mob_effects`), un tick de jeu pour chaque mob.
        for id in &ids {
            let Some(entity) = self.entities.get_mut(id) else {
                continue;
            };
            let unique = entity.base.entity_unique_id;
            let steps = crate::mob_effects::tick(entity);
            if steps.is_empty() {
                continue;
            }
            let outcome = self.resolve_effect_steps(*id, steps);
            for (packet, bytes) in outcome.packets {
                viewer_packets.push((unique, packet, bytes));
            }
            for (amount, cause) in outcome.damage {
                damage_requests.push((*id, amount, cause));
            }
        }
        // Adultes en amour, pour que chacun rejoigne son partenaire (`behavior.breed`).
        let lovers: Vec<(u64, MobKind, [f32; 3])> = self
            .entities
            .values()
            .filter(|e| e.in_love > 0 && !e.baby && e.breed_cooldown == 0)
            .map(|e| (e.base.entity_runtime_id, e.kind, e.base.position))
            .collect();

        let drivers: HashMap<u64, Wielder> = self
            .all()
            .filter(|m| {
                m.kind == MobKind::ZombieHorse && m.base.dimension == chunk_cache.dimension()
            })
            .filter_map(|horse| {
                let rider = mob_riding::kinetic_driver(self, horse)?;
                let speed = horse
                    .base
                    .attributes
                    .iter()
                    .find(|attribute| attribute.name == "minecraft:movement")?
                    .current;
                Some((
                    horse.base.entity_runtime_id,
                    Wielder {
                        runtime_id: rider.base.entity_runtime_id,
                        position: rider.base.position,
                        speed,
                        mounted: true,
                    },
                ))
            })
            .collect();

        for entity_id in ids {
            let Some(entity) = self.entities.get_mut(&entity_id) else {
                continue;
            };
            if let Some(ai) = self.ai.get_mut(&entity_id) {
                ai.memory.mate_target = if entity.in_love > 0 {
                    mate_for(&lovers, entity_id, entity.kind, entity.base.position)
                } else {
                    None
                };
                entity.mate_ticks = match ai.memory.mate_target {
                    Some(_) => entity.mate_ticks + 1,
                    None => 0,
                };
            }

            // Ne ticke que les mobs de la dimension de ce cache (refactor entités
            // par dimension) : un mob du Nether ne doit pas être tické/déplacé
            // contre le terrain de l'overworld.
            if entity.base.dimension != chunk_cache.dimension() {
                continue;
            }
            if entity.kind == MobKind::Bat {
                entity.net.initialize(&entity.base);
            }
            if std::mem::take(&mut entity.defer_initial_tick) {
                continue;
            }
            // Hors de la zone simulée, comme une entité au-delà de la distance de simulation de BDS : sa
            // physique et son IA liraient un chunk absent, chargé alors sur la boucle principale.
            if !neighbour_chunks_loaded(chunk_cache, entity.base.position) {
                continue;
            }

            entity.attack_time = entity.attack_time.saturating_sub(1);

            // --- Disparition loin des joueurs ---
            entity.no_action_ticks = entity.no_action_ticks.saturating_add(1);
            // Le cavalier créé par addrider disparaît aussi. BDS n'écrit ni NaturalSpawn ni
            // Persistent dans sa sauvegarde (cx-rythme-nuit-base-bds-05).
            if (entity.natural.is_some() || entity.zombie_rider)
                && entity.kind.can_despawn()
                && !entity.state.persistent(entity.kind)
                && !entity.persistence_required
                && !players.is_empty()
            {
                let nearest_sq = players
                    .iter()
                    .map(|p| {
                        let dx = (p.position[0] - entity.base.position[0]) as f64;
                        let dy = (p.position[1] - entity.base.position[1]) as f64;
                        let dz = (p.position[2] - entity.base.position[2]) as f64;
                        dx * dx + dy * dy + dz * dz
                    })
                    .fold(f64::MAX, f64::min);
                if should_despawn(
                    &mut entity.no_action_ticks,
                    nearest_sq,
                    &mut rand::thread_rng(),
                ) {
                    to_despawn.push(entity_id);
                    continue;
                }
            }

            // --- Timers de reproduction + croissance des bébés ---
            if entity.in_love > 0 {
                entity.in_love -= 1;
                if entity.in_love == 0
                    && entity
                        .base
                        .set_entity_flag(mc_rs_proto::packets::player::entity_flags::IN_LOVE, false)
                {
                    metadata_updates.push((
                        entity.base.entity_unique_id,
                        entity.base.actor_data_packet(),
                    ));
                }
            }
            if entity.breed_cooldown > 0 {
                entity.breed_cooldown -= 1;
            }
            if entity.baby {
                entity.baby_age += 1;
                if entity.baby_age >= BABY_GROW_TICKS {
                    use mc_rs_proto::packets::player::entity_flags;
                    entity.baby = false;
                    entity.base.set_entity_flag(entity_flags::BABY, false);
                    entity.base.set_scale(1.0);
                    metadata_updates.push((
                        entity.base.entity_unique_id,
                        entity.base.actor_data_packet(),
                    ));
                }
            }

            // --- Téléportation de l'enderman (`mob_teleport`) : au hasard, au soleil, ou blessé ---
            if entity.kind.teleports() {
                let height = entity.box_size().1;
                let in_sunlight = is_day && sky_exposed(chunk_cache, entity.base.position, height);
                let random = crate::mob_teleport::due(&mut entity.teleport_delay, in_sunlight);
                // shortcut: blessé, l'enderman essaie jusqu'à 64 destinations (`EnderMan::hurt` de Java), la téléportation sur coup n'a pas pu être relevée sur BDS (`special2.json`, coup manqué) ; à mesurer avec un coup qui porte.
                let attempts = if entity.teleport_pending {
                    64
                } else {
                    u32::from(random)
                };
                entity.teleport_pending = false;
                let from = entity.base.position;
                if let Some(to) =
                    (0..attempts).find_map(|_| crate::mob_teleport::destination(chunk_cache, from))
                {
                    entity.base.position = to;
                    entity.base.velocity = [0.0, 0.0, 0.0];
                    // Saut net côté client (ForceMove du prochain MoveActorDelta).
                    entity.net.force_move = true;
                    for (packet, bytes) in crate::mob_teleport::sounds(from, to) {
                        viewer_packets.push((entity.base.entity_unique_id, packet, bytes));
                    }
                    continue; // physique reprend au tick suivant
                }
            }

            // --- IA : sensors → behaviors → controllers (marche demandée, saut, regard) ---
            // Tournée AVANT la physique, qui applique ensuite la marche demandée
            // (`mob_physics::travel`). `self.ai` et
            // `self.entities` sont des champs disjoints → emprunts mut OK.
            // Monture dirigée par un joueur : sa position vient du joueur
            // (`entity_interact::riding`), ni IA ni physique ici.
            // Villageois couché : immobile jusqu'au réveil (`entity_interact::villager_life`).
            if entity.state.player_controlled
                || entity.state.vehicle.is_some()
                || entity.state.sleeping()
            {
                continue;
            }
            // Perroquet sauvegardé sur une épaule, ou dont le joueur s'est reconnecté (nouvel identifiant
            // d'exécution) : il attend son propriétaire sans bouger, puis remonte à sa place. Relevé `volants_shoulder`
            // (BDS 1.26.70.3) : après un redémarrage, SetActorData de la clé 56 puis SetActorLink de type 1 dès que
            // le joueur est en jeu.
            if let Some(owner) = entity.state.shoulder_owner {
                let carrier = players
                    .iter()
                    .find(|p| crate::player_registry::unique_id_of(p.runtime_id) == owner);
                let riding = self.ai.get(&entity_id).and_then(|ai| ai.memory.shoulder);
                match carrier {
                    None => continue,
                    Some(p) if riding != Some(p.runtime_id) => {
                        if let Some(ai) = self.ai.get_mut(&entity_id) {
                            ai.memory.shoulder = None;
                        }
                        bee_requests.push((
                            entity_id,
                            crate::ai::bee::FlightRequest::Mount {
                                player: p.runtime_id,
                            },
                        ));
                        continue;
                    }
                    Some(_) => {}
                }
            }
            // Assis (loup, chat, perroquet apprivoisés) ou objet : pas d'IA. Pendant un sort, l'évocateur
            // reste sur place (`mob_spells`).
            // Wither en charge : immobile, sans attaque (`mob_wither`).
            let ai_enabled = !entity.state.frozen() && !entity.wither.charging();
            if let Some(ai) = self.ai.get_mut(&entity_id) {
                ai.memory.kinetic_wielder = drivers.get(&entity_id).copied().or_else(|| {
                    kinetic::has_spear(entity).then(|| Wielder {
                        runtime_id: entity_id,
                        position: entity.base.position,
                        speed: entity.kind.movement_speed(),
                        mounted: false,
                    })
                });
            }
            if let (true, true, Some(ai)) = (
                ai_enabled,
                entity.spell.casting(),
                self.ai.get_mut(&entity_id),
            ) {
                ai.memory.move_target = None;
                ai.memory.walk = None;
                ai.memory.route.clear();
                ai.memory.clear_move_direction();
            } else if let (true, Some(ai)) = (ai_enabled, self.ai.get_mut(&entity_id)) {
                use mc_rs_proto::packets::player::entity_flags;
                let bat_flags = [entity_flags::RESTING, entity_flags::MOVING];
                let before_bat = (entity.kind == MobKind::Bat)
                    .then(|| bat_flags.map(|bit| entity.base.has_entity_flag(bit)));
                let targets = if entity.kind == MobKind::Drowned {
                    &drowned_hunted
                } else if crate::ai::species::villager_target(entity.kind).is_some() {
                    &hunted
                } else if crate::ai::species::mob_target(entity.kind).is_some() {
                    ai.memory.shot_clock = ai.memory.shot_clock.saturating_add(1);
                    &wither_prey
                } else {
                    players
                };
                if entity.kind == MobKind::Villager {
                    ai.memory.threats.clone_from(&villager_threats);
                }
                if entity.kind == MobKind::EnderDragon {
                    ai.memory.end_crystals = (entity.base.dimension == 2).then_some(end_crystals);
                    ai.memory.mob_griefing = mob_griefing;
                }
                let origin = entity.base.position;
                ai.tick(
                    &mut entity.base,
                    entity.kind,
                    targets,
                    chunk_cache,
                    &mut attack_requests,
                );
                if before_bat.is_some_and(|before| {
                    before != bat_flags.map(|bit| entity.base.has_entity_flag(bit))
                }) {
                    metadata_updates.push((
                        entity.base.entity_unique_id,
                        entity.base.metadata_delta_packet(&[0]),
                    ));
                }
                for request in std::mem::take(&mut ai.memory.flight) {
                    use crate::ai::bee::FlightRequest;
                    match request {
                        FlightRequest::Sync { keys, properties } => {
                            let packet = if properties {
                                entity.base.metadata_properties_packet(&keys)
                            } else {
                                entity.base.metadata_delta_packet(&keys)
                            };
                            metadata_updates.push((entity.base.entity_unique_id, packet));
                        }
                        FlightRequest::Strike { target, damage } => {
                            attack_requests.push(AiEffect::Attack {
                                attacker_runtime_id: entity_id,
                                attacker_position: entity.base.position,
                                target_runtime_id: target,
                                damage,
                                kinetic: None,
                            })
                        }
                        FlightRequest::Perish => {
                            damage_requests.push((entity_id, 999.0, DamageCause::Suicide));
                        }
                        FlightRequest::Teleport => entity.net.force_move = true,
                        FlightRequest::DragonFlame { at } => {
                            attack_requests.push(AiEffect::DragonFlame {
                                dragon: entity_id,
                                at,
                            });
                        }
                        FlightRequest::DragonShot {
                            origin,
                            from,
                            velocity,
                        } => {
                            attack_requests.push(AiEffect::ShootFireball {
                                shooter_runtime_id: entity_id,
                                from,
                                velocity,
                                damage: 0.0,
                                actor_type: crate::projectile::DRAGON_FIREBALL,
                                homing_target: None,
                                target: None,
                            });
                            for sound in crate::mob_projectiles::dragon_shot_sounds(origin) {
                                sounds.push((entity.base.dimension, sound));
                            }
                        }
                        FlightRequest::Sound(sound) => {
                            let (_, height) = entity.kind.size();
                            let p = entity.base.position;
                            sounds.push((
                                entity.base.dimension,
                                mc_rs_proto::packets::world::LevelSoundEvent::actor_sound(
                                    sound,
                                    [p[0], p[1] + height / 2.0, p[2]],
                                    entity.kind.actor_type(),
                                    entity.base.entity_unique_id,
                                    entity.baby,
                                )
                                .encode(),
                            ));
                        }
                        FlightRequest::SoundAt { sound, at } => {
                            sounds.push((
                                entity.base.dimension,
                                mc_rs_proto::packets::world::LevelSoundEvent::actor_sound(
                                    sound,
                                    at,
                                    entity.kind.actor_type(),
                                    entity.base.entity_unique_id,
                                    entity.baby,
                                )
                                .encode(),
                            ));
                        }
                        other => bee_requests.push((entity_id, other)),
                    }
                }
                if entity.kind == MobKind::Bee {
                    entity.state.hive = ai.memory.home;
                }
                // La mèche du wagonnet à TNT est tenue par `tnt_minecart.rs`, pas par l'IA.
                let fuse = (entity.kind != MobKind::TntMinecart)
                    .then(|| sync_fuse(&mut entity.base, ai.memory.fuse))
                    .flatten();
                if let Some(update) = fuse {
                    metadata_updates.push((entity.base.entity_unique_id, update));
                }
                if entity.zombie_rider {
                    if entity
                        .base
                        .set_entity_flag(entity_flags::USING_ITEM, ai.memory.kinetic_using)
                    {
                        metadata_updates.push((
                            entity.base.entity_unique_id,
                            entity.base.metadata_delta_packet(&[0]),
                        ));
                    }
                } else if !crate::ai::llama::spits(entity.kind)
                    && !crate::ai::charged_shot::charges(entity.kind)
                {
                    let crossbow = crate::mob_crossbow::sync(
                        &mut entity.base,
                        &mut entity.equipment,
                        ai.memory.crossbow,
                    );
                    for (id, bytes) in crossbow.packets {
                        viewer_packets.push((entity.base.entity_unique_id, id, bytes));
                    }
                    if let Some(sound) = crossbow.sound {
                        sounds.push((entity.base.dimension, sound));
                    }
                }
                if entity.base.set_entity_flag(
                    mc_rs_proto::packets::player::entity_flags::TEMPTED,
                    ai.memory.tempted,
                ) {
                    metadata_updates.push((
                        entity.base.entity_unique_id,
                        entity.base.metadata_delta_packet(&[0]),
                    ));
                }
                // Son `mob.warning` un tick après la prise de cible (BDS 1.26.66.1 : 265 cas sur 274
                // relevés, aucun quand la cible est perdue).
                if let Some(ticks) = entity.angry_sound_in {
                    entity.angry_sound_in = Some(ticks.saturating_sub(1));
                    if ticks <= 1 {
                        if let Some((min, max)) = angry_sound_interval(entity.kind) {
                            entity.angry_sound_in =
                                Some(rand::Rng::gen_range(&mut rand::thread_rng(), min..=max));
                        }
                        sounds.push((
                            entity.base.dimension,
                            mc_rs_proto::packets::world::LevelSoundEvent::actor_sound(
                                mc_rs_proto::packets::world::LevelSoundEvent::ANGRY,
                                entity.kind.sound_position(entity.base.position),
                                entity.kind.actor_type(),
                                entity.base.entity_unique_id,
                                entity.baby,
                            )
                            .encode(),
                        ));
                    }
                }
                if std::mem::take(&mut entity.attack_sound_due) {
                    if let Some(sound) = melee_attack_sound(entity) {
                        sounds.push((entity.base.dimension, sound));
                    }
                }
                if std::mem::take(&mut entity.warning_due) {
                    sounds.push((
                        entity.base.dimension,
                        mc_rs_proto::packets::world::LevelSoundEvent::actor_sound(
                            mc_rs_proto::packets::world::LevelSoundEvent::MOB_WARNING,
                            if entity.kind == MobKind::EnderDragon {
                                crate::ai::dragon::head_sound_position(origin, entity.base.yaw)
                            } else {
                                entity.kind.sound_position(entity.base.position)
                            },
                            entity.kind.actor_type(),
                            entity.base.entity_unique_id,
                            entity.baby,
                        )
                        .encode(),
                    ));
                }
                let before = target_key(&entity.base);
                if entity.kind.hostile_below_brightness().is_some() {
                    if let Some(update) = sync_target(&mut entity.base, ai.memory.target()) {
                        metadata_updates.push((entity.base.entity_unique_id, update));
                    }
                } else if let Some(target) = shown_target(entity.kind, &ai.memory) {
                    // Clé 6 à la prise et à la perte de la cible, sans drapeau ANGRY (BDS 1.26.66.1).
                    if let Some(update) = sync_target_key(&mut entity.base, target) {
                        metadata_updates.push((entity.base.entity_unique_id, update));
                    }
                }
                let after = target_key(&entity.base);
                entity.warning_due = after != before && after != 0;
                if angry_sound_interval(entity.kind).is_some() {
                    if after == 0 {
                        entity.angry_sound_in = None;
                    } else if entity.warning_due {
                        // First `angry` one tick after `mob.warning` (BDS 1.26.70.3, `sons-melee`).
                        entity.angry_sound_in = Some(2);
                    }
                }
                // Blaze et ghast : CHARGED et son `warn` pendant la charge, sans `warn` quand la charge part avec la
                // prise de cible et son `mob.warning` (BDS 1.26.70.3, `ai::charged_shot`).
                if crate::ai::charged_shot::charges(entity.kind) {
                    let charging = ai.memory.charged;
                    let warn = charging
                        && !entity.warning_due
                        && !entity.base.has_entity_flag(entity_flags::CHARGED);
                    if entity.base.set_entity_flag(entity_flags::CHARGED, charging) {
                        metadata_updates.push((
                            entity.base.entity_unique_id,
                            entity.base.metadata_delta_packet(&[0]),
                        ));
                    }
                    if warn {
                        sounds.push((
                            entity.base.dimension,
                            mc_rs_proto::packets::world::LevelSoundEvent::actor_sound(
                                mc_rs_proto::packets::world::LevelSoundEvent::WARN,
                                entity.kind.sound_position(entity.base.position),
                                entity.kind.actor_type(),
                                entity.base.entity_unique_id,
                                entity.baby,
                            )
                            .encode(),
                        ));
                    }
                }
                // Lama : ANGRY avec la clé 6, CHARGED et son `warn` avant le crachat (`ai::llama`).
                if crate::ai::llama::spits(entity.kind) {
                    let angry = ai.memory.aggro_target.is_some();
                    let charging = ai.memory.charged;
                    let warn = charging && !entity.base.has_entity_flag(entity_flags::CHARGED);
                    let a = entity.base.set_entity_flag(entity_flags::ANGRY, angry);
                    let c = entity.base.set_entity_flag(entity_flags::CHARGED, charging);
                    if a || c {
                        metadata_updates.push((
                            entity.base.entity_unique_id,
                            entity.base.metadata_delta_packet(&[0]),
                        ));
                    }
                    if warn {
                        sounds.push((
                            entity.base.dimension,
                            mc_rs_proto::packets::world::LevelSoundEvent::actor_sound(
                                mc_rs_proto::packets::world::LevelSoundEvent::WARN,
                                entity.kind.sound_position(entity.base.position),
                                entity.kind.actor_type(),
                                entity.base.entity_unique_id,
                                entity.baby,
                            )
                            .encode(),
                        ));
                    }
                }
                // Son de la mèche, deux ticks après l'amorçage comme chez BDS.
                if ai.memory.fuse == Some(FUSE_SOUND_AT) {
                    sounds.push((
                        entity.base.dimension,
                        mc_rs_proto::packets::world::LevelSoundEvent::actor_sound(
                            mc_rs_proto::packets::world::LevelSoundEvent::FUSE,
                            entity.kind.sound_position(entity.base.position),
                            entity.kind.actor_type(),
                            entity.base.entity_unique_id,
                            entity.baby,
                        )
                        .encode(),
                    ));
                }
            }

            let old_position = entity.base.position;
            let (width, height) = entity.box_size();
            let (walk, jump) = match self.ai.get(&entity_id) {
                Some(ai) if ai_enabled => (
                    ai.memory.walk.map(|mut w| {
                        w.speed *= crate::mob_effects::speed_factor(entity);
                        w
                    }),
                    ai.memory.jump,
                ),
                _ => (None, false),
            };

            // --- Nage : aquatique DANS l'eau → mouvement 3D sans gravité, sans
            // sortir de l'eau (la montée est stoppée à la surface). Hors de
            // l'eau, on tombe à travers la physique de sol normale (échoué). ---
            // shortcut: nage et vol gardent l'intégration directe de l'ancienne physique (vitesse posée par
            // le controller, traînée 0,9), non relevée sur BDS ; à mesurer avec un poisson et une abeille.
            if entity.kind.is_aquatic() && in_water(chunk_cache, entity.base.position) {
                for i in 0..3 {
                    entity.base.position[i] += entity.base.velocity[i];
                    entity.base.velocity[i] *= 0.9;
                }
                // Reste immergé : si la tête sortait de l'eau, on annule la montée.
                let head = [
                    entity.base.position[0],
                    entity.base.position[1] + height,
                    entity.base.position[2],
                ];
                if entity.base.velocity[1] > 0.0 && !in_water(chunk_cache, head) {
                    entity.base.position[1] = old_position[1];
                    entity.base.velocity[1] = 0.0;
                }
                entity.base.on_ground = false;
                continue;
            }

            // --- Vol : intégration 3D directe (vélocité posée par FlyController),
            // pas de gravité ni de collision sol. ---
            if entity.kind.is_flying()
                && !entity.kind.flies_itself()
                && !crate::ai::wither::walks(entity.kind)
                && !crate::ai::blaze::walks(entity.kind)
            {
                for i in 0..3 {
                    entity.base.position[i] += entity.base.velocity[i];
                    entity.base.velocity[i] *= 0.9; // légère traînée
                }
                entity.base.on_ground = false;
                continue;
            }

            // --- Respiration : réserve d'air sous l'eau, noyade à 0 (`mob_water`) ---
            let (breath_update, drowning) = crate::mob_water::breathe(
                &mut entity.base,
                &mut entity.air,
                entity.kind,
                height,
                chunk_cache,
            );
            if let Some(update) = breath_update {
                metadata_updates.push((entity.base.entity_unique_id, update));
            }
            if drowning {
                damage_requests.push((
                    entity_id,
                    crate::mob_water::DROWNING_DAMAGE,
                    DamageCause::Drowning,
                ));
            }
            // Les contrôleurs de la chauve-souris et de l'abeille ont déjà déplacé leur boîte avec les collisions.
            if entity.kind.flies_itself() {
                continue;
            }

            let feet_in_water = in_water(chunk_cache, entity.base.position);
            let depth = crate::mob_water::water_depth(chunk_cache, entity.base.position);
            if crate::mob_water::carried_by_water(depth) {
                // Vertical relevé sur BDS (`mob_water`) : déplacement de 0,8 fois le précédent, plus 0,02 en
                // nageant vers le haut, moins 0,02 sinon. Horizontal : à vitesse établie, le zombie qui marche
                // au fond fait 0,0226 bloc par tick, la valeur de la formule de Java (0,098 × 0,23).
                // shortcut: tick d'entrée dans l'eau (BDS : moyenne des formules de l'air et de l'eau) et montée linéaire de la marche au fond non reproduits, à reprendre avec une vache qui tombe dans l'eau.
                let mut velocity = entity.base.velocity;
                if let Some(w) = walk {
                    let accel = 0.98 * w.speed * 0.02;
                    velocity[0] += w.dir_x * accel;
                    velocity[2] += w.dir_z * accel;
                }
                velocity[1] = crate::mob_water::vertical_step(
                    velocity[1],
                    crate::mob_water::swims_up(entity.kind, depth),
                );
                let outcome = crate::mob_physics::move_with_collisions(
                    chunk_cache,
                    entity.base.position.map(f64::from),
                    width as f64,
                    height as f64,
                    entity.base.on_ground,
                    velocity.map(f64::from),
                );
                entity.base.position = outcome.position.map(|v| v as f32);
                entity.base.on_ground = outcome.on_ground;
                entity.base.velocity = [
                    velocity[0] * 0.8,
                    if outcome.vertical_collision {
                        0.0
                    } else {
                        velocity[1]
                    },
                    velocity[2] * 0.8,
                ];
                entity.motion.walk_speed = 0.0;
                entity.fall_distance = 0.0;
            } else {
                let was_on_ground = entity.base.on_ground;
                let slow_falling = entity.effects.has(crate::effects::EffectKind::SlowFalling);
                // Le slime bondit à vitesse pleine dès le saut (BDS 1.26.70.3, `ai/slime.rs`).
                if crate::ai::slime::moves_by_jumps(entity.kind) {
                    entity.motion.walk_speed = walk.map_or(0.0, |w| w.speed);
                }
                crate::mob_physics::travel(
                    chunk_cache,
                    &mut entity.base.position,
                    &mut entity.base.velocity,
                    &mut entity.base.on_ground,
                    &mut entity.motion,
                    width,
                    height,
                    walk,
                    jump,
                    slow_falling,
                );
                // Araignée contre un mur : elle monte de 0,2 bloc par tick tant que le mur l'arrête, drapeau
                // WALLCLIMBING levé (BDS 1.26.66.1, `spider.json` : mur de 6 blocs gravi en 30 ticks).
                if entity.kind.can_climb() {
                    let climbing = entity.motion.horizontal_collision;
                    if climbing {
                        entity.base.velocity[1] = CLIMB_SPEED;
                    }
                    use mc_rs_proto::packets::player::entity_flags;
                    if entity
                        .base
                        .set_entity_flag(entity_flags::WALLCLIMBING, climbing)
                    {
                        metadata_updates.push((
                            entity.base.entity_unique_id,
                            entity.base.metadata_delta_packet(&[0]),
                        ));
                    }
                }
                // Poule : chute ralentie (BDS : -0,114 bloc par tick au plus).
                if entity.kind == MobKind::Chicken
                    && !entity.base.on_ground
                    && entity.base.velocity[1] < 0.0
                {
                    entity.base.velocity[1] *= 0.6;
                }
                // --- Dégâts de chute : accumule la descente, applique à l'atterrissage ---
                if slow_falling {
                    entity.fall_distance = 0.0;
                } else if entity.base.on_ground {
                    if !was_on_ground && entity.fall_distance > FALL_DAMAGE_THRESHOLD {
                        let dmg = (entity.fall_distance - FALL_DAMAGE_THRESHOLD).ceil();
                        // Wagonnet à TNT : il explose à l'arrivée (`tnt_minecart.rs`) au lieu de se casser.
                        if dmg > 0.0
                            && entity.kind != MobKind::Chicken
                            && entity.kind != MobKind::TntMinecart
                        {
                            damage_requests.push((entity_id, dmg, DamageCause::Fall));
                        }
                    }
                    entity.fall_distance = 0.0;
                } else {
                    entity.fall_distance += (old_position[1] - entity.base.position[1]).max(0.0);
                }
            }

            if entity.kind == MobKind::ZombieHorse || entity.zombie_rider {
                let [x, _, z] = entity.base.position;
                let moving = (x - old_position[0]).hypot(z - old_position[2]) > 0.02;
                if entity.base.set_entity_flag(entity_flags::MOVING, moving) {
                    metadata_updates.push((
                        entity.base.entity_unique_id,
                        entity.base.metadata_delta_packet(&[0]),
                    ));
                }
            }

            // --- Sun-burning : morts-vivants brûlant en plein jour à découvert ---
            if entity.kind.burns_in_daylight() {
                let burning = is_day
                    && !feet_in_water
                    && sky_exposed(chunk_cache, entity.base.position, height);
                // Toggle du flag ONFIRE (broadcast SetActorData uniquement si changement).
                use mc_rs_proto::packets::player::entity_flags;
                if entity.base.set_entity_flag(entity_flags::ONFIRE, burning) {
                    metadata_updates.push((
                        entity.base.entity_unique_id,
                        entity.base.actor_data_packet(),
                    ));
                }
                if burning {
                    // 1 PV dès le premier tick au soleil, puis toutes les 20 ticks : sur BDS
                    // 1.26.66.1, le zombie invoqué en plein jour prend son premier point de feu
                    // dans le même paquet que son AddActor (survie-combat), puis un par seconde.
                    if entity.fire_tick.is_multiple_of(20) {
                        damage_requests.push((entity_id, 1.0, DamageCause::FireTick));
                    }
                    entity.fire_tick += 1;
                } else {
                    entity.fire_tick = 0;
                }
            }

            // --- Mouton tondu qui mange l'herbe → repousse sa laine (C3) ---
            if entity.kind == MobKind::Sheep && entity.sheared && !entity.baby && self.mob_griefing
            {
                let fx = entity.base.position[0].floor() as i32;
                let fy = entity.base.position[1].floor() as i32 - 1; // bloc sous les pieds
                let fz = entity.base.position[2].floor() as i32;
                if chunk_cache.get_block(fx, fy, fz) == BLOCKS.grass_block {
                    entity.eat_grass_timer += 1;
                    // ~5 s de broutage (100 ticks de jeu).
                    if entity.eat_grass_timer >= 100 {
                        entity.eat_grass_timer = 0;
                        chunk_cache.set_block(fx, fy, fz, BLOCKS.dirt);
                        block_changes.push(([fx, fy, fz], BLOCKS.dirt));
                        // Repousse la laine.
                        use mc_rs_proto::packets::player::entity_flags;
                        entity.sheared = false;
                        entity.base.set_entity_flag(entity_flags::SHEARED, false);
                        metadata_updates.push((
                            entity.base.entity_unique_id,
                            entity.base.actor_data_packet(),
                        ));
                    }
                } else {
                    entity.eat_grass_timer = 0;
                }
            }
        }

        // Mobs passagers : à leur siège (`entity_interact::mob_riding`).
        mob_riding::follow(self);
        for (horse, driver) in drivers {
            let Some(ai) = self.ai.get(&horse) else {
                continue;
            };
            let Some(rider) = self.entities.get_mut(&driver.runtime_id) else {
                continue;
            };
            if let Some(aim) = ai.memory.kinetic_look {
                mob_riding::aim_zombie_rider(rider, aim);
            }
            let breathing = rider.base.set_entity_flag(entity_flags::BREATHING, true);
            let using = rider
                .base
                .set_entity_flag(entity_flags::USING_ITEM, ai.memory.kinetic_using);
            let target = sync_target_key(&mut rider.base, ai.memory.target());
            let moving = rider.base.set_entity_flag(entity_flags::MOVING, false);
            if breathing || using || moving || target.is_some() {
                metadata_updates.push((
                    rider.base.entity_unique_id,
                    rider.base.metadata_delta_packet(&[0, 6]),
                ));
            }
        }

        // Abeilles : entrée dans la ruche (retirée du monde comme un mob qui disparaît), colère portée au groupe,
        // sorties de ruche.
        let mut bee_packets = Vec::new();
        self.apply_bee_requests(
            chunk_cache,
            bee_requests,
            &mut to_despawn,
            &mut block_changes,
            &mut bee_packets,
        );
        crate::mob_beehive::watch(self, chunk_cache, players);
        crate::mob_beehive::release(self, chunk_cache, players, is_day, &mut block_changes);

        // Retire les mobs despawnés (entité + composant IA) et les renvoie pour
        // que `main.rs` broadcast leur RemoveEntity.
        for id in to_despawn {
            if let Some(e) = self.remove(id) {
                despawned.push(e);
            }
        }

        // Les mobs qui se chevauchent se poussent (`mob_push`).
        self.push_entities(chunk_cache.dimension(), players);

        // Reproduction : apparie deux adultes en amour, de même espèce, proches.
        self.try_breed();

        // Sorts de l'évocateur, crocs et minuterie des vex.
        let mut spells = crate::mob_spells::SpellOutput::default();
        spells.packets.append(&mut bee_packets);
        self.tick_spells(chunk_cache, players, &mut spells);
        metadata_updates.append(&mut spells.metadata);
        damage_requests.append(&mut spells.damage);

        self.tick_cures(chunk_cache, &mut sounds);
        // Withers de cette dimension : charge, moitié de vie (`mob_wither`).
        let dimension = chunk_cache.dimension();
        let mut withers = crate::mob_wither::WitherOutput {
            viewer_packets: std::mem::take(&mut self.wither_packets),
            ..Default::default()
        };
        for mob in self
            .entities
            .values_mut()
            .filter(|m| m.kind == MobKind::Wither && m.base.dimension == dimension)
        {
            crate::mob_wither::tick(mob, &mut withers);
        }
        viewer_packets.append(&mut withers.viewer_packets);
        sounds.append(&mut withers.sounds);
        // Corps des mobs morts de cette dimension, retirés à la fin de l'animation de mort.
        let mut corpses_removed = Vec::new();
        let mut i = 0;
        while i < self.corpses.len() {
            let corpse = &mut self.corpses[i];
            if corpse.dimension == dimension {
                corpse.ticks = corpse.ticks.saturating_sub(1);
                if let Some(dying) = corpse.wither.as_mut() {
                    let (packet, sound) = dying.tick(corpse.ticks);
                    viewer_packets.push((
                        corpse.unique,
                        mc_rs_proto::packets::packet_id::SET_ACTOR_DATA,
                        packet,
                    ));
                    sounds.extend(sound.map(|bytes| (dimension, bytes)));
                }
                if corpse.ticks == 0 {
                    let corpse = self.corpses.swap_remove(i);
                    if let Some((kind, position, size)) = corpse.split {
                        self.split_slime(kind, position, size, corpse.dimension);
                    }
                    corpses_removed.push(corpse);
                    continue;
                }
            }
            i += 1;
        }

        // Dégâts de la taille pour les slimes (le petit slime ne blesse pas).
        attack_requests.retain_mut(|effect| match effect {
            AiEffect::Attack {
                attacker_runtime_id,
                damage,
                kinetic,
                ..
            } => {
                if let Some(d) = self
                    .entities
                    .get(attacker_runtime_id)
                    .and_then(MobEntity::size_attack)
                {
                    *damage = d;
                }
                *damage > 0.0 && kinetic.is_none_or(|hit| hit.clear(chunk_cache))
            }
            _ => true,
        });

        TickResult {
            attack_requests,
            despawned,
            corpses_removed,
            sounds,
            metadata_updates,
            damage_requests,
            block_changes,
            viewer_packets,
            dimension_packets: spells.packets,
            fang_hits: spells.hits,
            wither_explosions: withers.explosions,
            wither_block_breaks: withers.block_breaks,
        }
    }
}

//! The AI's turn of one mob, then its decisions shown to the players: flags, metadata keys and sounds.

use super::*;

/// The AI's turn, then what it decided shown to the players: flags, keys and sounds.
pub(super) fn think(
    entity_id: u64,
    entity: &mut MobEntity,
    ai: &mut AiComponent,
    chunk_cache: &mut ChunkCache,
    context: &TickContext,
    out: &mut TickResult,
    bee_requests: &mut BeeRequests,
) {
    let bat_flags = [entity_flags::RESTING, entity_flags::MOVING];
    let before_bat = (entity.kind == MobKind::Bat)
        .then(|| bat_flags.map(|bit| entity.base.has_entity_flag(bit)));
    let targets = if entity.kind == MobKind::Drowned {
        &context.drowned_hunted
    } else if crate::ai::species::villager_target(entity.kind).is_some() {
        &context.hunted
    } else if crate::ai::species::mob_target(entity.kind).is_some() {
        ai.memory.shot_clock = ai.memory.shot_clock.saturating_add(1);
        &context.wither_prey
    } else {
        context.players
    };
    if entity.kind == MobKind::Villager {
        ai.memory.threats.clone_from(&context.villager_threats);
        ai.memory.flee_rest = ai.memory.flee_rest.saturating_sub(1);
    }
    if entity.kind == MobKind::EnderDragon {
        ai.memory.end_crystals = (entity.base.dimension == 2).then_some(context.end_crystals);
        ai.memory.mob_griefing = context.mob_griefing;
    }
    let origin = entity.base.position;
    ai.tick(
        &mut entity.base,
        entity.kind,
        targets,
        chunk_cache,
        &mut out.attack_requests,
    );
    if before_bat
        .is_some_and(|before| before != bat_flags.map(|bit| entity.base.has_entity_flag(bit)))
    {
        out.metadata_updates.push((
            entity.base.entity_unique_id,
            entity.base.metadata_delta_packet(&[0]),
        ));
    }
    apply_flight_requests(entity_id, entity, ai, out, bee_requests);
    sync_gear(entity, ai, out);
    play_target_sounds(entity, origin, out);
    sync_target_state(entity, ai, out);
    sync_charge(entity, ai, out);
}

/// What the flight controllers asked for during the AI's turn.
pub(super) fn apply_flight_requests(
    entity_id: u64,
    entity: &mut MobEntity,
    ai: &mut AiComponent,
    out: &mut TickResult,
    bee_requests: &mut BeeRequests,
) {
    for request in std::mem::take(&mut ai.memory.flight) {
        match request {
            FlightRequest::Sync { keys, properties } => {
                let packet = if properties {
                    entity.base.metadata_properties_packet(&keys)
                } else {
                    entity.base.metadata_delta_packet(&keys)
                };
                out.metadata_updates
                    .push((entity.base.entity_unique_id, packet));
            }
            FlightRequest::Strike { target, damage } => {
                out.attack_requests.push(AiEffect::Attack {
                    attacker_runtime_id: entity_id,
                    attacker_position: entity.base.position,
                    target_runtime_id: target,
                    damage,
                    kinetic: None,
                })
            }
            FlightRequest::Perish => {
                out.damage_requests
                    .push((entity_id, 999.0, DamageCause::Suicide));
            }
            FlightRequest::Teleport => entity.net.force_move = true,
            FlightRequest::DragonFlame { at } => {
                out.attack_requests.push(AiEffect::DragonFlame {
                    dragon: entity_id,
                    at,
                });
            }
            FlightRequest::DragonShot {
                origin,
                from,
                velocity,
            } => {
                out.attack_requests.push(AiEffect::ShootFireball {
                    shooter_runtime_id: entity_id,
                    from,
                    velocity,
                    damage: 0.0,
                    actor_type: crate::projectile::DRAGON_FIREBALL,
                    homing_target: None,
                    target: None,
                });
                for sound in crate::mob_projectiles::dragon_shot_sounds(origin) {
                    out.sounds.push((entity.base.dimension, sound));
                }
            }
            FlightRequest::Sound(sound) => {
                let (_, height) = entity.kind.size();
                let p = entity.base.position;
                out.sounds.push((
                    entity.base.dimension,
                    actor_sound(entity, sound, [p[0], p[1] + height / 2.0, p[2]]),
                ));
            }
            FlightRequest::SoundAt { sound, at } => {
                out.sounds
                    .push((entity.base.dimension, actor_sound(entity, sound, at)));
            }
            other => bee_requests.push((entity_id, other)),
        }
    }
}

/// LevelSoundEvent `sound` of the mob, heard at `at`.
pub(super) fn actor_sound(entity: &MobEntity, sound: &'static str, at: [f32; 3]) -> Vec<u8> {
    LevelSoundEvent::actor_sound(
        sound,
        at,
        entity.kind.actor_type(),
        entity.base.entity_unique_id,
        entity.baby,
    )
    .encode()
}

/// Hive, fuse, crossbow, kinetic weapon and tempted flag after the AI's turn.
pub(super) fn sync_gear(entity: &mut MobEntity, ai: &AiComponent, out: &mut TickResult) {
    if entity.kind == MobKind::Bee {
        entity.state.hive = ai.memory.home;
    }
    // La mèche du wagonnet à TNT est tenue par `tnt_minecart.rs`, pas par l'IA.
    let fuse = (entity.kind != MobKind::TntMinecart)
        .then(|| sync_fuse(&mut entity.base, ai.memory.fuse))
        .flatten();
    if let Some(update) = fuse {
        out.metadata_updates
            .push((entity.base.entity_unique_id, update));
    }
    if entity.zombie_rider {
        if entity
            .base
            .set_entity_flag(entity_flags::USING_ITEM, ai.memory.kinetic_using)
        {
            out.metadata_updates.push((
                entity.base.entity_unique_id,
                entity.base.metadata_delta_packet(&[0]),
            ));
        }
    } else if !crate::ai::llama::spits(entity.kind)
        && !crate::ai::charged_shot::charges(entity.kind)
    {
        let crossbow =
            crate::mob_crossbow::sync(&mut entity.base, &mut entity.equipment, ai.memory.crossbow);
        for (id, bytes) in crossbow.packets {
            out.viewer_packets
                .push((entity.base.entity_unique_id, id, bytes));
        }
        if let Some(sound) = crossbow.sound {
            out.sounds.push((entity.base.dimension, sound));
        }
    }
    if entity
        .base
        .set_entity_flag(entity_flags::TEMPTED, ai.memory.tempted)
    {
        out.metadata_updates.push((
            entity.base.entity_unique_id,
            entity.base.metadata_delta_packet(&[0]),
        ));
    }
}

/// `angry`, attack and `mob.warning` sounds that came due. `origin` is where the mob stood before its AI ran.
pub(super) fn play_target_sounds(entity: &mut MobEntity, origin: [f32; 3], out: &mut TickResult) {
    // Son `mob.warning` un tick après la prise de cible (BDS 1.26.66.1 : 265 cas sur 274
    // relevés, aucun quand la cible est perdue).
    if let Some(ticks) = entity.angry_sound_in {
        entity.angry_sound_in = Some(ticks.saturating_sub(1));
        if ticks <= 1 {
            if let Some((min, max)) = angry_sound_interval(entity.kind) {
                entity.angry_sound_in =
                    Some(rand::Rng::gen_range(&mut rand::thread_rng(), min..=max));
            }
            out.sounds.push((
                entity.base.dimension,
                actor_sound(
                    entity,
                    LevelSoundEvent::ANGRY,
                    entity.kind.sound_position(entity.base.position),
                ),
            ));
        }
    }
    if std::mem::take(&mut entity.attack_sound_due) {
        if let Some(sound) = melee_attack_sound(entity) {
            out.sounds.push((entity.base.dimension, sound));
        }
    }
    if std::mem::take(&mut entity.warning_due) {
        let at = if entity.kind == MobKind::EnderDragon {
            crate::ai::dragon::head_sound_position(origin, entity.base.yaw)
        } else {
            entity.kind.sound_position(entity.base.position)
        };
        out.sounds.push((
            entity.base.dimension,
            actor_sound(entity, LevelSoundEvent::MOB_WARNING, at),
        ));
    }
}

/// Target key shown to the players, and the warning and `angry` sounds it starts.
pub(super) fn sync_target_state(entity: &mut MobEntity, ai: &AiComponent, out: &mut TickResult) {
    let before = target_key(&entity.base);
    if entity.kind.hostile_below_brightness().is_some() {
        if let Some(update) = sync_target(&mut entity.base, ai.memory.target()) {
            out.metadata_updates
                .push((entity.base.entity_unique_id, update));
        }
    } else if let Some(target) = shown_target(entity.kind, &ai.memory) {
        // Clé 6 à la prise et à la perte de la cible, sans drapeau ANGRY (BDS 1.26.66.1).
        if let Some(update) = sync_target_key(&mut entity.base, target) {
            out.metadata_updates
                .push((entity.base.entity_unique_id, update));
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
}

/// Charged shots of the blaze, the ghast and the llama, and the creeper's fuse sound.
pub(super) fn sync_charge(entity: &mut MobEntity, ai: &AiComponent, out: &mut TickResult) {
    // Blaze et ghast : CHARGED et son `warn` pendant la charge, sans `warn` quand la charge part avec la
    // prise de cible et son `mob.warning` (BDS 1.26.70.3, `ai::charged_shot`).
    if crate::ai::charged_shot::charges(entity.kind) {
        let charging = ai.memory.charged;
        let warn =
            charging && !entity.warning_due && !entity.base.has_entity_flag(entity_flags::CHARGED);
        if entity.base.set_entity_flag(entity_flags::CHARGED, charging) {
            out.metadata_updates.push((
                entity.base.entity_unique_id,
                entity.base.metadata_delta_packet(&[0]),
            ));
        }
        if warn {
            out.sounds.push((entity.base.dimension, warn_sound(entity)));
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
            out.metadata_updates.push((
                entity.base.entity_unique_id,
                entity.base.metadata_delta_packet(&[0]),
            ));
        }
        if warn {
            out.sounds.push((entity.base.dimension, warn_sound(entity)));
        }
    }
    // Son de la mèche, deux ticks après l'amorçage comme chez BDS.
    if ai.memory.fuse == Some(FUSE_SOUND_AT) {
        out.sounds.push((
            entity.base.dimension,
            actor_sound(
                entity,
                LevelSoundEvent::FUSE,
                entity.kind.sound_position(entity.base.position),
            ),
        ));
    }
}

/// The `warn` sound of a charging mob.
pub(super) fn warn_sound(entity: &MobEntity) -> Vec<u8> {
    actor_sound(
        entity,
        LevelSoundEvent::WARN,
        entity.kind.sound_position(entity.base.position),
    )
}

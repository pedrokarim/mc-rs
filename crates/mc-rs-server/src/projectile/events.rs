//! Applies to the world what a projectile tick asked for: broadcasts, damage, drops, explosions and effects.

use super::*;

/// Applies to the world what a projectile tick asked for.
pub(super) fn apply(world: &mut World, lightning: &mut Lightning, event: Event) {
    match event {
        Event::Broadcast {
            dimension,
            position,
            id,
            payload,
        } => broadcast_near(world, dimension, position, id, &payload),
        Event::Damage {
            owner,
            target,
            damage,
            motion,
            is_trident,
            on_fire,
            punch,
            knockback,
            incendiary,
        } => apply_damage(
            world, owner, target, damage, motion, is_trident, on_fire, punch, knockback, incendiary,
        ),
        Event::StrikeLightning {
            dimension,
            position,
        } => {
            lightning.spawn(
                crate::player_registry::next_entity_id(),
                position,
                dimension,
            );
        }
        Event::Teleport { owner, target } => {
            // `EnderPearl::onHit`: particle and sound at the start, sound at the arrival, then 5 points of fall
            // damage.
            let Some(conn) = world
                .connections
                .values_mut()
                .find(|c| c.entity_runtime_id == owner && c.is_in_game())
            else {
                return;
            };
            let level_event = |event_id, position| {
                LevelEvent {
                    event_id,
                    position,
                    event_data: 0,
                }
                .encode()
            };
            let origin = conn.feet_position();
            let target = to_f32(target);
            conn.player.out.to_all(
                packet_id::LEVEL_EVENT,
                level_event(LevelEvent::PARTICLE_ENDERMAN_TELEPORT, origin),
            );
            conn.player.out.to_all(
                packet_id::LEVEL_EVENT,
                level_event(LevelEvent::SOUND_ENDERMAN_TELEPORT, origin),
            );
            let eye = [target[0], target[1] + crate::player::EYE_HEIGHT, target[2]];
            let addr = conn.addr;
            for pkt in conn.teleport_to(eye) {
                let prepared = conn.prepare_for_send(pkt);
                world
                    .raknet
                    .send_to_session(&addr, prepared, Reliability::ReliableOrdered, true);
            }
            conn.player.out.to_all(
                packet_id::LEVEL_EVENT,
                level_event(LevelEvent::SOUND_ENDERMAN_TELEPORT, target),
            );
            conn.attack(&mut DamageSource::new(DamageCause::Fall, 5.0));
        }
        Event::DropXp {
            dimension,
            position,
            amount,
        } => {
            crate::spawn_and_broadcast_xp_orb(
                world.connections,
                world.raknet,
                world.passive_entities,
                dimension,
                position,
                amount,
            );
        }
        Event::Splash {
            dimension,
            position,
            area,
            potion,
            direct_hit,
        } => {
            let effects = crate::player::items::potion_effects(u32::from(potion));
            let hit: Vec<(u64, bool, f64)> = targets_in(world, dimension)
                .into_iter()
                .filter(|t| t.bbox.intersects(&area))
                .filter_map(|t| {
                    let distance = ray::distance_squared(t.eye, position);
                    if distance > 16.0 {
                        return None;
                    }
                    let multiplier = if Some(t.runtime_id) == direct_hit {
                        1.0
                    } else {
                        1.0 - distance.sqrt() / 4.0
                    };
                    Some((t.runtime_id, t.is_player, multiplier))
                })
                .collect();
            for (runtime_id, is_player, multiplier) in hit {
                // Lasting effects scaled down with the distance; under a second: nothing. PMMP also scales them to
                // three quarters, BDS 1.26.66.1 does not: the poison potion of a witch gives the player it hits its
                // 900 ticks (`special.json`).
                let scaled = effects.iter().filter_map(|effect| {
                    if effect.kind.is_instant() {
                        return Some(effect.clone());
                    }
                    let duration = (f64::from(effect.duration_ticks) * multiplier).round() as i32;
                    (duration >= 20).then(|| {
                        let mut effect = effect.clone();
                        effect.duration_ticks = duration;
                        effect
                    })
                });
                if !is_player {
                    // BDS 1.26.66.1 (`special.json`): the witch also takes the poison of its own potion.
                    // shortcut: an instant effect hits a mob at full potency, without the distance factor; revisit with a harming potion thrown near a mob on BDS.
                    for effect in scaled {
                        crate::mob_effects::apply_from_world(world, runtime_id, effect, 1.0);
                    }
                    continue;
                }
                let Some(conn) = player_mut(world, runtime_id) else {
                    continue;
                };
                for effect in scaled {
                    if effect.kind.is_instant() {
                        conn.apply_instant_effect(
                            &effect,
                            multiplier as f32,
                            Some(position.map(|v| v as f32)),
                        );
                    } else {
                        conn.add_effect(effect);
                    }
                }
            }
        }
        Event::Cloud(_) | Event::WitherSkull { .. } | Event::ChargeExplosion { .. } => {}
        Event::AfterSync(event) => apply(world, lightning, *event),
        Event::TargetHit { owner, level } => {
            let Some(conn) = player_mut(world, owner) else {
                return;
            };
            let event = mc_rs_proto::packets::telemetry::TargetBlockHitEvent {
                actor_unique_id: conn.entity_unique_id,
                redstone_level: i32::from(level),
            };
            conn.player
                .out
                .to_self
                .push((packet_id::LEGACY_TELEMETRY_EVENT, event.encode()));
        }
        Event::GiveTrident {
            owner,
            item,
            favored_slot,
        } => {
            let Some(conn) = player_mut(world, owner) else {
                return;
            };
            if let Some(rest) = conn.return_trident(item, favored_slot) {
                let dimension = conn.current_dimension;
                let feet = conn.feet_position();
                drop_item(world, dimension, feet, rest);
            }
        }
        Event::DropItem {
            dimension,
            position,
            item,
        } => drop_item(world, dimension, position, item),
        Event::Chicks {
            dimension,
            position,
            count,
        } => {
            for _ in 0..count {
                let chick = world
                    .mob_entities
                    .spawn_baby(crate::mob_entities::MobKind::Chicken, position);
                world
                    .mob_entities
                    .set_dimension(chick.base.entity_runtime_id, dimension);
            }
        }
        Event::Blocks { dimension, changes } => {
            for (position, runtime_id) in changes {
                let payload = UpdateBlock {
                    position,
                    runtime_id,
                    flags: 3,
                    layer: 0,
                }
                .encode();
                let at = [position[0] as f32, position[1] as f32, position[2] as f32];
                broadcast_near(world, dimension, at, packet_id::UPDATE_BLOCK, &payload);
            }
        }
    }
}

/// `World::dropItem` : mouvement aléatoire de PMMP (`lcg_value() * 0,2 - 0,1`, 0,2 vers le haut).
pub(super) fn drop_item(world: &mut World, dimension: i32, position: [f32; 3], item: ItemStack) {
    if item.is_air() {
        return;
    }
    let mut rng = rand::thread_rng();
    let spawn = crate::item_entities::PendingItemEntitySpawn {
        item,
        position,
        velocity: [
            rng.gen::<f32>() * 0.2 - 0.1,
            0.2,
            rng.gen::<f32>() * 0.2 - 0.1,
        ],
        dimension,
        pickup_delay: crate::item_entities::DEFAULT_PICKUP_DELAY,
        owner: crate::item_entities::NO_OWNER,
    };
    crate::spawn_and_broadcast_item_entity(
        "projectile",
        world.connections,
        world.raknet,
        world.item_entities,
        spawn,
    );
}

/// Cible sous Résistance au feu, que l'impact d'une petite boule de feu ne touche pas.
// shortcut: seule la Résistance au feu protège, pas le `minecraft:fire_immune` des mobs (blaze, ghast, wither…) ; à reprendre avec un blaze touché par la boule d'un autre.
fn fire_protected(world: &World, target: &Target) -> bool {
    use crate::effects::EffectKind;
    if target.is_player {
        world
            .connections
            .values()
            .find(|c| c.entity_runtime_id == target.runtime_id)
            .is_some_and(|c| c.player.effects.has(EffectKind::FireResistance))
    } else {
        world
            .mob_entities
            .get(target.runtime_id)
            .is_some_and(|m| m.effects.has(EffectKind::FireResistance))
    }
}

/// `Projectile::onHitEntity` : `EntityDamageByChildEntityEvent`, le feu du projectile, puis le
/// recul de Frappe (`Arrow::onHitEntity`).
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_damage(
    world: &mut World,
    owner: Option<u64>,
    target: Target,
    damage: f32,
    motion: Vec3,
    is_trident: bool,
    on_fire: bool,
    punch: f64,
    knockback: bool,
    incendiary: bool,
) {
    if incendiary && fire_protected(world, &target) {
        return;
    }
    let owner_conn = owner.and_then(|o| {
        world
            .connections
            .values()
            .find(|c| c.entity_runtime_id == o && c.is_in_game())
    });
    let strength = owner_conn.map_or(0, |c| c.attacker_effect_levels().0);
    // Lanceur joueur, sinon mob (flèche de squelette, charge de blaze…).
    let attacker = owner_conn.map(|c| c.as_attacker()).or_else(|| {
        let mob = owner.and_then(|o| world.mob_entities.get(o))?;
        Some(world.mob_attacker(mob.base.entity_runtime_id, mob.base.position))
    });
    let child = ChildProjectile {
        is_trident,
        motion: to_f32(motion),
    };
    let mut source = DamageSource::by_child(attacker, child, damage);
    // `addAttackerModifiers` : la Force du lanceur compte aussi pour ses projectiles.
    if strength > 0 {
        source.set_modifier(DamageModifier::Strength, damage * 0.3 * strength as f32);
    }
    if !knockback {
        source.knockback = 0.0;
    }
    let horizontal = (motion[0] * motion[0] + motion[2] * motion[2]).sqrt();
    if target.is_player {
        let Some(conn) = player_mut(world, target.runtime_id) else {
            return;
        };
        conn.attack(&mut source);
        if source.blocked_by_shield {
            return;
        }
        if on_fire {
            conn.set_on_fire(5);
        }
        if punch > 0.0 && horizontal > 0.0 {
            let k = punch * 0.6 / horizontal;
            conn.add_motion([(motion[0] * k) as f32, 0.1, (motion[2] * k) as f32]);
        }
        return;
    }
    world.damage_entity(target.runtime_id, &mut source);
    if !source.cancelled {
        // Recul dans le sens du projectile (`Living::attack` avec un enfant), Frappe comprise.
        let feet = target.feet();
        let from = [
            (feet[0] - motion[0]) as f32,
            feet[1] as f32,
            (feet[2] - motion[2]) as f32,
        ];
        world.mob_entities.apply_knockback(
            target.runtime_id,
            from,
            source.knockback + (punch * 0.6) as f32,
        );
    }
    // shortcut: les mobs de mc-rs ne brûlent qu'au soleil, la flèche enflammée ne les embrase pas, à
    // brancher quand les mobs auront un état « en feu ».
}

/// Explosion d'une fusée : particules et sons pour les joueurs proches, puis dégâts d'explosion d'entité aux
/// cibles (Allay `DamageContainer.entityExplosion`, message `death.attack.fireworks`).
pub(super) fn explode_firework(world: &mut World, firework: &Firework, blast: firework::Blast) {
    let position = firework.position();
    for (id, payload) in firework.explosion_packets() {
        broadcast_near(world, firework.dimension, position, id, &payload);
    }
    let runtime_id = firework.runtime_id();
    for (target, _, damage) in blast.hits {
        let attacker = Attacker {
            runtime_id,
            position,
            kind: AttackerKind::Firework,
        };
        let mut source =
            DamageSource::by_entity(attacker, DamageCause::EntityExplosion, damage, 0, 0);
        world.damage_entity(target, &mut source);
    }
}

/// Wither II from a wither skull on the entity it hits (`mob_effect` of `wither_skull.json`).
pub(super) fn wither_effect(world: &mut World, target: Target) {
    let Some(effect) = crate::mob_wither::skull_effect(world.mob_entities.difficulty) else {
        return;
    };
    if target.is_player {
        if let Some(conn) = player_mut(world, target.runtime_id) {
            conn.add_effect(effect);
        }
    } else {
        crate::mob_effects::apply_from_world(world, target.runtime_id, effect, 1.0);
    }
}

/// Effects of a cloud on an entity (`AreaEffectCloud::entityBaseTick`): a quarter of the duration, instant effects at
/// half potency (BDS 1.26.70.3 for a player, `nuages`).
// shortcut: a mob gets the player's rule, as in Java's `AreaEffectCloud`, not measured on BDS; revisit with a harness
// where a mob stands in a lingering cloud.
pub(super) fn apply_cloud_effects(
    world: &mut World,
    runtime_id: u64,
    effects: &[crate::effects::EffectInstance],
) {
    for effect in effects {
        let mut effect = effect.clone();
        if !effect.kind.is_instant() {
            effect.duration_ticks = (f64::from(effect.duration_ticks) / 4.0).round() as i32;
        }
        match player_mut(world, runtime_id) {
            Some(conn) if effect.kind.is_instant() => conn.apply_instant_effect(&effect, 0.5, None),
            Some(conn) => {
                conn.add_effect(effect);
            }
            None => {
                // The hurt knocks the mob straight up, as the player (`nuages/persistant-degats-cochon`: the pig
                // rises 1.15 blocks at each hurt, not at the hits its invulnerability ignores).
                if crate::mob_effects::apply_from_world(world, runtime_id, effect, 0.5) {
                    world.mob_entities.knock_up(runtime_id);
                }
            }
        }
    }
}

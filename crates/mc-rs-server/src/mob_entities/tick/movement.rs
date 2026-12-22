//! Movement of one mob for the tick: swimming, flying, carried by water or walking.

use super::*;

/// The mob's movement for the tick, swimming, flying, carried by water or walking. None when the mob swam or
/// flew, which ends its tick; otherwise whether its feet were in water before it moved.
pub(super) fn move_mob(
    entity_id: u64,
    entity: &mut MobEntity,
    chunk_cache: &mut ChunkCache,
    walk: Option<crate::mob_physics::WalkIntent>,
    jump: bool,
    old_position: [f32; 3],
    out: &mut TickResult,
) -> Option<bool> {
    let height = entity.box_size().1;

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
        return None;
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
        return None;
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
        out.metadata_updates
            .push((entity.base.entity_unique_id, update));
    }
    if drowning {
        out.damage_requests.push((
            entity_id,
            crate::mob_water::DROWNING_DAMAGE,
            DamageCause::Drowning,
        ));
    }
    // Les contrôleurs de la chauve-souris et de l'abeille ont déjà déplacé leur boîte avec les collisions.
    if entity.kind.flies_itself() {
        return None;
    }

    let feet_in_water = in_water(chunk_cache, entity.base.position);
    let depth = crate::mob_water::water_depth(chunk_cache, entity.base.position);
    if crate::mob_water::carried_by_water(depth) {
        move_in_water(entity, chunk_cache, walk, depth);
    } else {
        walk_on_land(
            entity_id,
            entity,
            chunk_cache,
            walk,
            jump,
            old_position,
            out,
        );
    }
    Some(feet_in_water)
}

/// Movement of a mob that water carries.
pub(super) fn move_in_water(
    entity: &mut MobEntity,
    chunk_cache: &mut ChunkCache,
    walk: Option<crate::mob_physics::WalkIntent>,
    depth: Option<f32>,
) {
    let (width, height) = entity.box_size();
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
    // Each bubble column block of the box pushes once, as for a player (BDS 1.26.70.3, `colonnes-de-bulles`).
    velocity[1] = crate::liquid_push::bubble_push(
        chunk_cache,
        entity.base.position,
        [width, height],
        velocity[1],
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
}

/// Ground physics: walking, jumping, climbing and falling, with the fall damage on landing.
pub(super) fn walk_on_land(
    entity_id: u64,
    entity: &mut MobEntity,
    chunk_cache: &mut ChunkCache,
    walk: Option<crate::mob_physics::WalkIntent>,
    jump: bool,
    old_position: [f32; 3],
    out: &mut TickResult,
) {
    let (width, height) = entity.box_size();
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
        if entity
            .base
            .set_entity_flag(entity_flags::WALLCLIMBING, climbing)
        {
            out.metadata_updates.push((
                entity.base.entity_unique_id,
                entity.base.metadata_delta_packet(&[0]),
            ));
        }
    }
    // Poule : chute ralentie (BDS : -0,114 bloc par tick au plus).
    if entity.kind == MobKind::Chicken && !entity.base.on_ground && entity.base.velocity[1] < 0.0 {
        entity.base.velocity[1] *= 0.6;
    }
    // --- Dégâts de chute : accumule la descente, applique à l'atterrissage ---
    if slow_falling {
        entity.fall_distance = 0.0;
    } else if entity.base.on_ground {
        if !was_on_ground && entity.fall_distance > FALL_DAMAGE_THRESHOLD {
            let dmg = (entity.fall_distance - FALL_DAMAGE_THRESHOLD).ceil();
            // Wagonnet à TNT : il explose à l'arrivée (`tnt_minecart.rs`) au lieu de se casser.
            if dmg > 0.0 && entity.kind != MobKind::Chicken && entity.kind != MobKind::TntMinecart {
                out.damage_requests
                    .push((entity_id, dmg, DamageCause::Fall));
            }
        }
        entity.fall_distance = 0.0;
    } else {
        entity.fall_distance += (old_position[1] - entity.base.position[1]).max(0.0);
    }
}

//! Errance et accrochage de la chauve-souris, relevés sur BDS 1.26.66.1.

use mc_rs_proto::packets::player::entity_flags;
use rand::Rng;
use serde::Deserialize;

use super::controller::{face_flight, flight_offset};
use super::{BehaviorGroup, ControlCtx, Controller};
use crate::mob_entities::MobKind;
use crate::projectile::ray::collision_boxes;

/// BDS Windows (0x14667b3ac et 0x1415f0f20) compare la distance au carré.
const WAKE_DISTANCE_SQ: f32 = 16.0;

#[derive(Deserialize)]
struct FloatWander {
    float_duration: [f32; 2],
    xz_dist: f64,
    y_dist: f64,
    y_offset: f64,
}

struct BatFlight {
    wander: FloatWander,
    acceleration: f32,
    ticks_left: u32,
}

pub(super) fn behavior_group() -> BehaviorGroup {
    let kind = MobKind::Bat;
    let definition =
        crate::mob_definitions::get(kind.actor_type()).expect("Définition de la chauve-souris");
    let wander = serde_json::from_value(definition.behaviors["float_wander"].clone())
        .expect("Paramètres de vol de la chauve-souris");
    BehaviorGroup::new(
        vec![],
        vec![],
        vec![],
        vec![Box::new(BatFlight {
            wander,
            acceleration: kind.movement_speed(),
            ticks_left: 0,
        })],
        false,
    )
}

impl Controller for BatFlight {
    fn control(&mut self, ctx: &mut ControlCtx) {
        let base = &mut *ctx.base;
        let resting = base.has_entity_flag(entity_flags::RESTING);
        let hurt = ctx.memory.panic.take().is_some();
        let [x, y, z] = base.position.map(|value| value.floor() as i32);
        let mut rng = rand::thread_rng();
        let (width, height) = ctx.kind.size();

        // BDS consulte le bloc au-dessus des pieds. Le tirage en vol précède la lecture du bloc.
        if resting || rng.gen_ratio(1, 100) {
            let supported = ctx
                .chunk_cache
                .peek_block(x, y + 1, z)
                .is_some_and(|ceiling| {
                    collision_boxes(ceiling).iter().any(|bounds| {
                        bounds.min == [0.0, 0.0, 0.0]
                            && bounds.max[0] == 1.0
                            && bounds.max[2] == 1.0
                    })
                });
            let nearby = resting
                && ctx.players.iter().any(|player| {
                    player.alive
                        && player.gamemode != 3
                        && (0..3)
                            .map(|axis| (player.position[axis] - base.position[axis]).powi(2))
                            .sum::<f32>()
                            < WAKE_DISTANCE_SQ
                });
            if resting || supported {
                let hang = supported && !(resting && hurt || nearby);
                base.set_entity_flag(entity_flags::RESTING, hang);
                base.set_entity_flag(entity_flags::MOVING, false);
                if hang {
                    base.position[1] = (y + 1) as f32 - height;
                } else if base.on_ground {
                    base.position[1] = y as f32;
                }
                base.on_ground = hang || base.on_ground;
                base.velocity = [0.0; 3];
                ctx.memory.move_target = None;
                self.ticks_left = 0;
                return;
            }
        }

        let target = if let Some(target) = ctx.memory.move_target.filter(|_| self.ticks_left > 0) {
            target
        } else {
            let FloatWander {
                float_duration,
                xz_dist,
                y_dist,
                y_offset,
            } = self.wander;
            // shortcut: durée tirée en ticks entiers, à ajuster si le tirage natif et ses ticks sans accélération sont identifiés.
            let [min, max] = float_duration.map(|seconds| (seconds * 20.0).round() as u32);
            self.ticks_left = rng.gen_range(min..=max);
            let [x, y, z] = base.position.map(f64::from);
            let target = [
                x + rng.gen_range(-xz_dist..xz_dist),
                y + rng.gen_range(-y_dist..y_dist) + y_offset,
                z + rng.gen_range(-xz_dist..xz_dist),
            ];
            ctx.memory.move_target = Some(target);
            target
        };
        self.ticks_left -= 1;
        let offset = flight_offset(base, target);
        let length = offset[0].hypot(offset[1]).hypot(offset[2]);
        if length > f64::EPSILON {
            let force = f64::from(self.acceleration) / length;
            for (velocity, delta) in base.velocity.iter_mut().zip(offset) {
                *velocity += (delta * force) as f32;
            }
        }
        if base.velocity[0] != 0.0 || base.velocity[2] != 0.0 {
            face_flight(
                base,
                f64::from(base.velocity[0]),
                f64::from(base.velocity[2]),
            );
        }

        let wanted = base.velocity.map(f64::from);
        let result = crate::mob_physics::fly_with_collisions(
            ctx.chunk_cache,
            base.position.map(f64::from),
            f64::from(width),
            f64::from(height),
            wanted,
        );
        base.position = result.position.map(|value| value as f32);
        base.on_ground = result.on_ground;
        base.set_entity_flag(entity_flags::MOVING, result.moved != [0.0; 3]);
        // Traînée déduite des positions consécutives sans contact dans cx-bat-room-bds.
        for (axis, retention) in [0.91, 0.546, 0.91].into_iter().enumerate() {
            base.velocity[axis] = if result.moved[axis] == wanted[axis] {
                base.velocity[axis] * retention
            } else {
                0.0
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::memory::Memory;
    use crate::ai::PlayerSnapshot;
    use crate::mob_entities::MobEntity;
    use crate::world::block_registry::BLOCKS;
    use crate::world::chunk_cache::ChunkCache;

    #[test]
    fn bat_hangs_wakes_and_keeps_its_saved_pose() {
        let dir = std::env::temp_dir().join(format!("mc-rs-bat-ceiling-{}", std::process::id()));
        let mut cache = ChunkCache::new(&dir, 1, "flat");
        cache.set_block(8, -49, 8, BLOCKS.stone);
        let mut group = behavior_group();
        let mut memory = Memory::default();
        let mut mob = MobEntity::spawn(MobKind::Bat, [8.5, -50.0, 8.5]);
        let mut effects = Vec::new();
        let mut player = PlayerSnapshot {
            runtime_id: 1,
            position: [8.5, -50.0, 12.5],
            gamemode: 1,
            alive: true,
            held_item: 0,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
        };
        group.tick(
            &mut memory,
            &mut mob.base,
            MobKind::Bat,
            &[player],
            &mut cache,
            &mut effects,
        );
        assert!(mob.base.has_entity_flag(entity_flags::RESTING));
        assert_eq!(mob.base.position, [8.5, -49.9, 8.5]);
        assert_eq!(mob.base.velocity, [0.0; 3]);

        let mut mob = MobEntity::load_nbt(&mob.save_nbt(1), 0).expect("Chauve-souris relue");
        assert!(mob.base.has_entity_flag(entity_flags::RESTING));
        player.position[2] = 12.4;
        group.tick(
            &mut memory,
            &mut mob.base,
            MobKind::Bat,
            &[player],
            &mut cache,
            &mut effects,
        );
        assert!(!mob.base.has_entity_flag(entity_flags::RESTING));
        assert_eq!(mob.base.position, [8.5, -50.0, 8.5]);
        let mob =
            MobEntity::load_nbt(&mob.save_nbt(1), 0).expect("Chauve-souris relue après le réveil");
        assert!(!mob.base.has_entity_flag(entity_flags::RESTING));
        drop(cache);
        std::fs::remove_dir_all(dir).expect("Dossier de test supprimé");
    }
}

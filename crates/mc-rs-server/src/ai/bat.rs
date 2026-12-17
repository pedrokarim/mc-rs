//! Errance et accrochage de la chauve-souris, relevés sur BDS 1.26.66.1.

use mc_rs_proto::packets::player::entity_flags;
use rand::Rng;

use super::float_wander::FloatFlight;
use super::{BehaviorGroup, ControlCtx, Controller};
use crate::mob_entities::MobKind;
use crate::projectile::ray::collision_boxes;

/// BDS Windows (0x14667b3ac et 0x1415f0f20) compare la distance au carré.
const WAKE_DISTANCE_SQ: f32 = 16.0;

struct BatFlight {
    flight: FloatFlight,
}

pub(super) fn behavior_group() -> BehaviorGroup {
    BehaviorGroup::new(
        vec![],
        vec![],
        vec![],
        // Traînée déduite des positions consécutives sans contact dans cx-bat-room-bds.
        vec![Box::new(BatFlight {
            flight: FloatFlight::new(MobKind::Bat, [0.91, 0.546, 0.91]),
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
        let (_, height) = ctx.kind.size();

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
                self.flight.reset();
                return;
            }
        }

        self.flight.fly(ctx);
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

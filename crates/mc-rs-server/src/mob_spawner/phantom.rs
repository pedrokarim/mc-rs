//! Contrôle de création du phantom après le tirage ordinaire (BDS 1.26.66.1, `0x142b302e0`).

use rand::Rng;

use super::Pass;
use crate::connection::Connection;
use crate::mob_entities::MobKind;

/// Trois jours de 24 000 ticks, selon `minecraft:insomnia` dans la définition du joueur.
const INSOMNIA_THRESHOLD: u32 = 72_000;
/// Rayon autour du point initial pour chercher un joueur.
const PLAYER_RANGE_SQUARED: f32 = 100.0 * 100.0;
const DENSITY_RADIUS: f32 = 48.0;
const DENSITY_LIMIT: usize = 5;

pub struct PhantomPlayer {
    eyes: [f32; 3],
    time_since_rest: u32,
}

pub fn players<'a>(connections: impl Iterator<Item = &'a Connection>) -> Vec<PhantomPlayer> {
    connections
        .filter(|conn| {
            conn.current_dimension == 0
                && conn.gamemode != 3
                && conn.is_in_game()
                && conn.is_alive()
                && conn.player.sleeping.is_none()
                && conn.player.time_since_rest > INSOMNIA_THRESHOLD
        })
        .map(|conn| PhantomPlayer {
            eyes: conn.position,
            time_since_rest: conn.player.time_since_rest,
        })
        .collect()
}

pub(super) fn position<R: Rng>(
    pass: &Pass<'_>,
    rng: &mut R,
    initial: [f32; 3],
) -> Option<[f32; 3]> {
    pass.phantom_players.iter().find_map(|player| {
        let distance_squared = (0..3)
            .map(|axis| (player.eyes[axis] - initial[axis]).powi(2))
            .sum::<f32>();
        let [x, y, z] = player.eyes.map(|coordinate| coordinate.floor() as i32);
        if distance_squared >= PLAYER_RANGE_SQUARED
            || !pass.cache.can_see_sky([x, y, z])
            || rng.gen_range(0..player.time_since_rest) < INSOMNIA_THRESHOLD
        {
            return None;
        }

        let x = x + rng.gen_range(-10..=10);
        let y = y + rng.gen_range(20..=34);
        let z = z + rng.gen_range(-10..=10);
        if !pass.cache.is_loaded(x, z) {
            return None;
        }
        let position = [x as f32, y as f32, z as f32];
        let nearby = pass
            .mobs
            .all()
            .filter(|mob| {
                mob.kind == MobKind::Phantom
                    && mob.base.dimension == pass.dimension
                    && (0..3).all(|axis| {
                        (mob.base.position[axis] - position[axis]).abs() <= DENSITY_RADIUS
                    })
            })
            .take(DENSITY_LIMIT)
            .count();
        (nearby < DENSITY_LIMIT).then_some(position)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mob_entities::{MobEntity, MobEntityManager};
    use crate::world::block_registry::BLOCKS;
    use crate::world::chunk_cache::ChunkCache;
    use rand::rngs::mock::StepRng;

    #[test]
    fn phantom_relocation_requires_rest_ticks_open_sky_and_room() {
        let dir = std::env::temp_dir().join(format!("mc-rs-phantom-{}", std::process::id()));
        let mut cache = ChunkCache::new(&dir, 7, "flat");
        cache.get_block(8, -60, 8);
        let mut mobs = MobEntityManager::new();
        let rested = [PhantomPlayer {
            eyes: [8.5, -58.38, 8.5],
            time_since_rest: INSOMNIA_THRESHOLD,
        }];
        let sleepless = [PhantomPlayer {
            eyes: rested[0].eyes,
            time_since_rest: 360_000,
        }];
        let mut pass = Pass {
            cache: &mut cache,
            mobs: &mut mobs,
            players: Vec::new(),
            phantom_players: &rested,
            counted: Vec::new(),
            difficulty: 2,
            sky_reduction: 11,
            thunder: false,
            world_time: 18_000,
            dimension: 0,
            events: crate::raid::patrol::EventContext::for_tests(),
        };
        let initial = [8.5, -60.0, 40.5];
        let mut rng = StepRng::new(0x8000_0000_8000_0000, 0);
        assert_eq!(position(&pass, &mut rng, initial), None);

        pass.phantom_players = &sleepless;
        let spawn = [8.0, -32.0, 8.0];
        assert_eq!(position(&pass, &mut rng, initial), Some(spawn));

        pass.cache.set_block(8, -54, 8, BLOCKS.stone);
        pass.cache.execute_light_updates();
        assert_eq!(position(&pass, &mut rng, initial), None);
        pass.cache.set_block(8, -54, 8, BLOCKS.air);
        pass.cache.execute_light_updates();

        for _ in 0..DENSITY_LIMIT {
            assert_eq!(position(&pass, &mut rng, initial), Some(spawn));
            pass.mobs.insert(MobEntity::spawn(MobKind::Phantom, spawn));
        }
        assert_eq!(position(&pass, &mut rng, initial), None);
        drop(cache);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

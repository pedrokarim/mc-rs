//! Téléportation de l'enderman (`minecraft:teleport` de `enderman.json`), relevée sur BDS 1.26.66.1
//! (`special.json` de jour, `special2.json` de nuit, monde plat, enderman invoqué à 4 blocs du joueur) :
//!
//! - il se téléporte seul, sans cible : de jour à découvert, douze fois en 20 s (un essai par tick
//!   avec `light_teleport_chance` 0,05, dont la moitié environ tombe dans le sol et échoue) ; de nuit,
//!   une fois en 13 s, au rythme d'un délai tiré entre 0 et `max_random_teleport_time` (30 s) ;
//! - la destination est tirée dans un cube de 32 blocs centré sur lui (`random_teleport_cube`) : x et z à
//!   la décimale près, pas au centre d'un bloc, puis posée sur le sol ;
//! - chaque saut part dans un MoveActorDelta à ForceMove, accompagné de deux LevelEvent 1018 (son de
//!   téléportation), à l'ancienne position puis à la nouvelle.

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::world::LevelEvent;
use rand::Rng;

use crate::world::chunk_cache::ChunkCache;

/// Chance d'essai par tick au soleil (`light_teleport_chance`).
const LIGHT_TELEPORT_CHANCE: f64 = 0.05;
/// Délai maximal entre deux téléportations au hasard (`max_random_teleport_time`, 30 s).
const MAX_RANDOM_TELEPORT_TICKS: u32 = 30 * 20;
/// Demi-côté du cube de destination (`random_teleport_cube` : 32).
const CUBE_HALF: f32 = 16.0;
/// Hauteur libre exigée à l'arrivée (enderman : 2,9 blocs).
const BODY_BLOCKS: i32 = 3;

/// Délai avant la prochaine téléportation au hasard, tiré dans `[0, 30 s]`.
pub fn random_delay() -> u32 {
    rand::thread_rng().gen_range(0..=MAX_RANDOM_TELEPORT_TICKS)
}

/// Un tick : vrai si l'enderman doit essayer de se téléporter (délai écoulé, ou tirage au soleil).
pub fn due(delay: &mut u32, in_sunlight: bool) -> bool {
    if *delay == 0 {
        *delay = random_delay();
        return true;
    }
    *delay -= 1;
    in_sunlight && rand::thread_rng().gen_bool(LIGHT_TELEPORT_CHANCE)
}

/// Destination tirée dans le cube autour de `from`, posée sur le premier sol en descendant. `None` si le
/// point tiré est dans un bloc ou si l'arrivée n'a pas la place du corps (l'essai est perdu, comme chez
/// BDS).
pub fn destination(cache: &mut ChunkCache, from: [f32; 3]) -> Option<[f32; 3]> {
    let mut rng = rand::thread_rng();
    let x = from[0] + rng.gen_range(-CUBE_HALF..=CUBE_HALF);
    let z = from[2] + rng.gen_range(-CUBE_HALF..=CUBE_HALF);
    let (bx, bz) = (x.floor() as i32, z.floor() as i32);
    let mut y = from[1].floor() as i32 + rng.gen_range(-16..=16);
    let solid = |cache: &mut ChunkCache, y: i32| {
        crate::mob_entities::is_supporting_block(cache.get_block(bx, y, bz))
    };
    if solid(cache, y) {
        return None;
    }
    let floor = from[1].floor() as i32 - 48;
    while y > floor && !solid(cache, y - 1) {
        y -= 1;
    }
    if y <= floor || (1..BODY_BLOCKS).any(|dy| solid(cache, y + dy)) {
        return None;
    }
    let ground = cache.get_block(bx, y - 1, bz);
    let b = &*crate::world::block_registry::BLOCKS;
    if ground == b.water || ground == b.lava {
        return None;
    }
    Some([x, y as f32, z])
}

/// Les deux LevelEvent 1018 d'un saut, au départ puis à l'arrivée.
pub fn sounds(from: [f32; 3], to: [f32; 3]) -> [(u32, Vec<u8>); 2] {
    [from, to].map(|position| {
        (
            packet_id::LEVEL_EVENT,
            LevelEvent {
                event_id: LevelEvent::SOUND_ENDERMAN_TELEPORT,
                position,
                event_data: 0,
            }
            .encode(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn destination_lands_on_the_ground_within_the_cube() {
        let dir = std::env::temp_dir().join(format!("mc-rs-ender-tp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cache = ChunkCache::new(&dir, 1, "flat");
        for x in -20..=20 {
            for z in -20..=20 {
                for y in 40..64 {
                    cache.set_block(x, y, z, BLOCKS.stone);
                }
            }
        }
        let from = [0.5, 64.0, 0.5];
        let landed: Vec<[f32; 3]> = (0..200)
            .filter_map(|_| destination(&mut cache, from))
            .collect();
        // Le point tiré tombe dans la pierre une fois sur deux environ (BDS : douze sauts en 20 s pour
        // 0,05 essai par tick).
        assert!((60..=140).contains(&landed.len()), "{}", landed.len());
        for p in &landed {
            assert_eq!(p[1], 64.0);
            assert!((p[0] - from[0]).abs() <= 16.0 && (p[2] - from[2]).abs() <= 16.0);
        }
        assert!(landed.iter().any(|p| p[0].fract().abs() != 0.5));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn random_delay_fires_once_then_rearms() {
        let mut delay = 0;
        assert!(due(&mut delay, false));
        assert!(delay <= MAX_RANDOM_TELEPORT_TICKS);
        let rearmed = delay;
        for _ in 0..rearmed {
            assert!(!due(&mut delay, false));
        }
        assert!(due(&mut delay, false));
    }
}

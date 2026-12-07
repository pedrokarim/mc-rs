use rand::Rng;

use crate::world::worldgen::bedrock_random::BedrockRandom;

/// Condition propre au slime, lue dans BDS 1.26.66.1 (Windows, 0x1402cc440).
/// Le binaire compare la hauteur du sol. Ici, la position désigne les pieds du mob.
pub(super) fn allows<R: Rng>(
    rng: &mut R,
    [x, y, z]: [i32; 3],
    biome_tags: &[String],
    light: u8,
    world_time: i32,
) -> bool {
    if y < 40 {
        return is_slime_chunk(x >> 4, z >> 4);
    }

    // Indice zéro à la pleine lune, indice quatre à la nouvelle lune.
    const MOON_BRIGHTNESS: [f32; 8] = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];
    let phase = world_time.div_euclid(24_000).rem_euclid(8) as usize;
    (51..=69).contains(&y)
        && light <= 7
        && biome_tags
            .iter()
            .any(|tag| tag == "spawns_slimes_on_surface")
        && rng.gen_range(0..8) >= light
        && rng.r#gen::<f32>() < MOON_BRIGHTNESS[phase]
}

/// BDS 1.26.66.1, 0x1402cddba–0x1402cdded : en monde plat (`Generator = 2`),
/// la fabrique ne garde le slime que si le tirage borné à quatre donne 1.
pub(super) fn allows_creation<R: Rng>(rng: &mut R, flat_world: bool) -> bool {
    !flat_world || rng.gen_range(0..4) == 1
}

fn is_slime_chunk(cx: i32, cz: i32) -> bool {
    let seed = (cx as u32).wrapping_mul(0x1f1f_1f1f) ^ cz as u32;
    BedrockRandom::first_outputs::<1>(seed)[0].is_multiple_of(10)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::biome::{biome_id, vanilla_data_for};
    use rand::rngs::mock::StepRng;

    #[test]
    fn flat_world_factory_accepts_only_roll_one() {
        for roll in 0..4 {
            let mut rng = StepRng::new(roll << 30, 0);
            assert_eq!(allows_creation(&mut rng, true), roll == 1);
        }
        let mut rng = StepRng::new(0, 0);
        assert!(allows_creation(&mut rng, false));
    }

    #[test]
    fn slime_chunk_coordinates_wrap_and_are_independent_of_light() {
        let mut rng = StepRng::new(u64::MAX, 0);
        for (x, z) in [(0, -17), (31, -32), (-128, 79), (127, -143)] {
            assert!(allows(&mut rng, [x, 39, z], &[], 15, 6_000));
            assert!(!allows(&mut rng, [x, 40, z], &[], 0, 18_000));
        }
        assert!(!allows(&mut rng, [0, -60, 0], &[], 0, 18_000));
    }

    #[test]
    fn swamp_height_biome_light_and_moon_are_checked() {
        let mut rng = StepRng::new(0, 0);
        let tags = ["spawns_slimes_on_surface".to_owned()];
        for y in [51, 69] {
            assert!(allows(&mut rng, [0, y, 0], &tags, 0, 18_000));
        }
        for (y, light, time) in [
            (50, 0, 18_000),
            (70, 0, 18_000),
            (51, 1, 18_000),
            (51, 0, 114_000),
        ] {
            assert!(!allows(&mut rng, [0, y, 0], &tags, light, time));
        }
        let mut bright_roll = StepRng::new(7 << 29, 0);
        assert!(allows(&mut bright_roll, [0, 51, 0], &tags, 7, 18_000));
        assert!(!allows(&mut bright_roll, [0, 51, 0], &tags, 8, 18_000));
        assert!(!allows(&mut rng, [0, 51, 0], &[], 0, 18_000));
    }

    #[test]
    fn both_swamp_types_use_the_surface_rule() {
        let mut rng = StepRng::new(0, 0);
        for id in [
            biome_id::SWAMPLAND,
            biome_id::SWAMPLAND_MUTATED,
            biome_id::MANGROVE_SWAMP,
        ] {
            let biome = vanilla_data_for(id).expect("biome vanilla");
            assert!(allows(&mut rng, [0, 63, 0], &biome.tags, 0, 18_000));
        }
    }
}

//! Effets déclenchés par une blessure ou une mort. Les réactions sont jouées
//! après le traitement du dégât, dans la dimension où il a eu lieu. Le poisson
//! d'argent d'un bloc infesté cassé passe aussi par ici (`silverfish_from_block`).

pub(crate) mod wind;

use mc_rs_proto::packets::{packet_id, world::LevelSoundEvent};
use rand::Rng;

use crate::block::{facing::Facing, physics, world::BlockWorld};
use crate::effects::{EffectKind, EffectManager};
use crate::mob_entities::{MobEntity, MobKind};
use crate::player::world::World;
use crate::world::{block_registry::BLOCKS, worlds::Worlds};

#[derive(Debug, Clone, Copy)]
pub struct Reaction {
    pub dimension: i32,
    pub position: [f32; 3],
    kind: ReactionKind,
}

#[derive(Debug, Clone, Copy)]
enum ReactionKind {
    Weaving,
    Oozing,
    Infested { yaw: f32, pitch: f32, count: u8 },
    WindCharged,
}

pub fn on_death(
    effects: &EffectManager,
    position: [f32; 3],
    dimension: i32,
    wind_height: f32,
) -> impl Iterator<Item = Reaction> {
    [
        effects
            .has(EffectKind::Weaving)
            .then_some(ReactionKind::Weaving),
        effects
            .has(EffectKind::Oozing)
            .then_some(ReactionKind::Oozing),
        effects
            .has(EffectKind::WindCharged)
            .then_some(ReactionKind::WindCharged),
    ]
    .into_iter()
    .flatten()
    .map(move |kind| {
        let mut origin = position;
        if matches!(kind, ReactionKind::WindCharged) {
            origin[1] += wind_height;
        }
        Reaction {
            dimension,
            position: origin,
            kind,
        }
    })
}

pub fn on_hurt(
    effects: &EffectManager,
    center: [f32; 3],
    dimension: i32,
    yaw: f32,
    pitch: f32,
) -> Option<Reaction> {
    if !effects.has(EffectKind::Infested) {
        return None;
    }
    let mut random = rand::thread_rng();
    let count = infested_count(random.gen(), random.gen());
    (count != 0).then_some(Reaction {
        dimension,
        position: center,
        kind: ReactionKind::Infested { yaw, pitch, count },
    })
}

// Minecraft Bedrock 1.21 et BDS 1.26.66.1, sonde cx-reactions.
fn infested_count(chance: f32, split: f32) -> u8 {
    if chance >= 0.1 {
        0
    } else if split < 0.5 {
        1
    } else {
        2
    }
}

fn silverfish_velocity(yaw: f32, pitch: f32, angle: f32) -> [f32; 3] {
    let (sin_yaw, cos_yaw) = (yaw.to_radians() + angle).sin_cos();
    let (sin_pitch, cos_pitch) = pitch.to_radians().sin_cos();
    [
        -0.3 * cos_pitch * sin_yaw,
        -0.45 * sin_pitch,
        0.3 * cos_pitch * cos_yaw,
    ]
}

/// BDS pose les toiles sur une face supérieure pleine dans le cube de côté 3.
/// Les quinze essais avec remise suivent `EffectWeavingType` d’Allay.
fn place_webs(world: &mut BlockWorld<'_>, position: [f32; 3], random: &mut impl Rng) {
    let center = position.map(|axis| axis.floor() as i32);
    let web = BLOCKS.get("minecraft:web");
    let mut remaining = random.gen_range(2..=3);
    for _ in 0..15 {
        let [x, y, z] = center.map(|axis| axis + random.gen_range(-1..=1));
        let candidate = [x, y, z];
        if !world.is_loaded(candidate)
            || world.get(candidate) != BLOCKS.air
            || world.get_liquid(candidate) != BLOCKS.air
            || !physics::support(world.get([x, y - 1, z]), Facing::Up).has_edge_support()
        {
            continue;
        }
        world.set(candidate, web);
        remaining -= 1;
        if remaining == 0 {
            break;
        }
    }
}

/// BDS 1.26.66.1 fait apparaître deux slimes au centre du bloc de la mort,
/// y compris avec 24 slimes ou plus au point d'apparition (`cx-effets-limites`).
fn spawn_oozing_slimes(world: &mut World<'_>, dimension: i32, position: [f32; 3]) {
    for center in oozing_positions(position) {
        let mut slime = MobEntity::spawn(MobKind::Slime, center);
        slime.base.dimension = dimension;
        announce_spawn(world, &slime);
        world.mob_entities.insert(slime);
    }
}

fn oozing_positions(position: [f32; 3]) -> [[f32; 3]; 2] {
    [position.map(|axis| axis.floor() + 0.5); 2]
}

/// Poisson d'argent sorti du bloc infesté `block` cassé (`block::families::infested`) : posé au coin du bloc, sans
/// élan, annoncé avec son son `spawn` comme chez BDS 1.26.70.3 (`blocs-masse/infestes`).
pub fn silverfish_from_block(world: &mut World<'_>, dimension: i32, block: [i32; 3]) {
    let mut fish = MobEntity::spawn(MobKind::Silverfish, block.map(|v| v as f32));
    fish.base.dimension = dimension;
    announce_spawn(world, &fish);
    world.mob_entities.insert(fish);
}

fn announce_spawn(world: &mut World<'_>, mob: &MobEntity) {
    let (_, packets) = crate::mob_network::announce_spawn(world.connections, mob);
    for (id, bytes) in packets {
        crate::broadcast_entity_packet_culled(
            world.connections,
            world.raknet,
            mob.base.entity_unique_id,
            id,
            &bytes,
        );
    }
}

pub fn apply_pending(world: &mut World<'_>, worlds: &Worlds) {
    let mut random = rand::thread_rng();
    for reaction in std::mem::take(&mut world.mob_entities.effect_reactions) {
        let Reaction {
            dimension,
            position,
            kind,
        } = reaction;
        match kind {
            ReactionKind::Weaving => {
                if world.mob_entities.mob_griefing {
                    if let Ok(mut cache) = worlds.get(dimension).lock() {
                        place_webs(&mut BlockWorld::new(&mut cache), position, &mut random);
                    }
                }
            }
            ReactionKind::Oozing => spawn_oozing_slimes(world, dimension, position),
            ReactionKind::WindCharged => {
                wind::burst(world, worlds, dimension, position, &mut random)
            }
            ReactionKind::Infested { yaw, pitch, count } => {
                for _ in 0..count {
                    let spread = std::f32::consts::FRAC_PI_2;
                    let velocity =
                        silverfish_velocity(yaw, pitch, random.gen_range(-spread..spread));
                    let mut fish = MobEntity::spawn(MobKind::Silverfish, position);
                    fish.base.dimension = dimension;
                    fish.base.velocity = velocity;
                    announce_spawn(world, &fish);
                    let hurt = LevelSoundEvent::actor_sound(
                        LevelSoundEvent::HURT,
                        position,
                        MobKind::Silverfish.actor_type(),
                        fish.base.entity_unique_id,
                        false,
                    )
                    .encode();
                    crate::broadcast_entity_packet_culled(
                        world.connections,
                        world.raknet,
                        fish.base.entity_unique_id,
                        packet_id::LEVEL_SOUND_EVENT,
                        &hurt,
                    );
                    world.mob_entities.insert(fish);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    #[test]
    fn weaving_chooses_supported_air_in_the_three_block_cube() {
        let mut cache =
            crate::world::chunk_cache::ChunkCache::with_shared_storage(None, 1, "flat", 0);
        for x in -2..=2 {
            for z in -2..=2 {
                cache.set_block(x, 199, z, BLOCKS.stone);
            }
        }
        cache.set_block(-1, 200, -1, BLOCKS.stone);
        cache.set_block(1, 199, 1, BLOCKS.air);
        let mut random = rand::rngs::StdRng::seed_from_u64(2);
        let mut world = BlockWorld::new(&mut cache);
        place_webs(&mut world, [0.5, 200.0, 0.5], &mut random);
        let web = BLOCKS.get("minecraft:web");
        let mut count = 0;
        for x in -2..=2 {
            for y in 199..=202 {
                for z in -2..=2 {
                    if world.get([x, y, z]) == web {
                        assert!((-1..=1).contains(&x) && (-1..=1).contains(&z));
                        assert_eq!(world.get([x, y - 1, z]), BLOCKS.stone);
                        count += 1;
                    }
                }
            }
        }
        assert!((2..=3).contains(&count));
        assert_eq!(world.get([-1, 200, -1]), BLOCKS.stone);
        assert_eq!(world.get([1, 200, 1]), BLOCKS.air);
    }

    #[test]
    fn infested_spawns_one_or_two_fish_in_ten_percent_of_hits() {
        assert_eq!(infested_count(0.1, 0.2), 0);
        assert_eq!(infested_count(0.099, 0.49), 1);
        assert_eq!(infested_count(0.099, 0.5), 2);
    }

    #[test]
    fn silverfish_launch_follows_the_victims_facing() {
        assert_eq!(silverfish_velocity(0.0, 0.0, 0.0), [0.0, 0.0, 0.3]);
        let velocity = silverfish_velocity(0.0, -30.0, std::f32::consts::FRAC_PI_2);
        assert!((velocity[0] + 0.3 * (3.0_f32).sqrt() / 2.0).abs() < 1e-6);
        assert!((velocity[1] - 0.225).abs() < 1e-6);
        assert!(velocity[2].abs() < 1e-6);
    }

    #[test]
    fn oozing_spawns_two_slimes_at_the_center_of_the_block() {
        assert_eq!(
            oozing_positions([-3.9, 200.0, 3.8]),
            [[-3.5, 200.5, 3.5]; 2]
        );
    }
}

use std::collections::BTreeSet;

use mc_rs_nbt::{NbtRoot, NbtTag};
use mc_rs_proto::packets::{
    packet_id,
    player::ItemStack,
    world::{LevelEvent, LevelEventGeneric},
};
use rand::Rng;

use crate::attribute::ids;
use crate::block::{behavior, facing::Facing, redstone, state, world::BlockWorld};
use crate::explosion::{self, Explosion, ExplosionSource};
use crate::player::world::World;
use crate::projectile::ray::{self, Aabb};
use crate::world::worlds::Worlds;

pub(super) fn burst(
    world: &mut World<'_>,
    worlds: &Worlds,
    dimension: i32,
    center: [f32; 3],
    random: &mut impl Rng,
) {
    // BDS 1.26.66.1, trente rafales de cx-vent-bds : rayons de 3,048 à 4,928.
    let visual_radius = random.gen_range(3.0..5.0);
    // shortcut: le recul BDS ne se déduit pas du rayon visuel, à remplacer quand son tirage physique sera isolé.
    let radius = random.gen_range(3.0..5.0);
    if let Ok(mut cache) = worlds.get(dimension).lock() {
        let mut blocks = BlockWorld::new(&mut cache);
        push_entities(world, &blocks, dimension, center, radius, 1.0, None);
        blocks.world_sound("wind_charge.burst", center);
        activate_blocks(&mut blocks, center, radius);
    }

    world.flush();
    let particle = LevelEvent {
        event_id: LevelEvent::PARTICLE_WIND_EXPLOSION,
        position: center,
        event_data: visual_radius as i32,
    };
    for (id, payload) in [
        (packet_id::LEVEL_EVENT, particle.encode()),
        (
            packet_id::LEVEL_EVENT_GENERIC,
            LevelEventGeneric::block_explosion(center, visual_radius, &[]).encode(),
        ),
    ] {
        crate::broadcast_packet_dim(world.connections, world.raknet, dimension, id, &payload);
    }
}

/// Pousse joueurs et mobs de la dimension autour d'une rafale, `strength` fois la poussée d'une charge
/// de vent (la Charge venteuse de la masse est plus forte). `skip_player` : le joueur qui la déclenche.
pub(crate) fn push_entities(
    world: &mut World<'_>,
    blocks: &BlockWorld<'_>,
    dimension: i32,
    center: [f32; 3],
    radius: f32,
    strength: f32,
    skip_player: Option<u64>,
) {
    for conn in world.connections.values_mut().filter(|conn| {
        Some(conn.entity_runtime_id) != skip_player
            && conn.is_in_game()
            && conn.current_dimension == dimension
            && conn.gamemode != 3
            && conn.player.health > 0.0
    }) {
        let feet = conn.feet_position();
        let bounds = Aabb::of_entity(feet.map(f64::from), 0.6, 1.8);
        let resistance = conn
            .attributes
            .must_get(ids::KNOCKBACK_RESISTANCE)
            .current_value;
        if let Some(mut impulse) = impulse(
            blocks,
            center,
            radius,
            feet,
            conn.position,
            bounds,
            resistance,
        ) {
            for delta in &mut impulse {
                *delta *= strength;
            }
            if conn.on_ground
                && !conn.player.flying
                && conn
                    .player
                    .tick_motion
                    .is_none_or(|(tick, _)| tick != conn.player.game_tick)
            {
                // Vitesse verticale au repos dans les paquets SetActorMotion de cx-vent-bds.
                impulse[1] -= 0.078415;
            }
            conn.add_motion(impulse);
        }
    }
    for mob in world
        .mob_entities
        .all_mut()
        .filter(|mob| mob.base.dimension == dimension)
    {
        let feet = mob.base.position;
        let (width, height) = mob.box_size();
        let bounds = Aabb::of_entity(feet.map(f64::from), f64::from(width), f64::from(height));
        let resistance = crate::mob_definitions::get(mob.kind.actor_type())
            .and_then(|d| d.knockback_resistance)
            .unwrap_or(0.0);
        // Poussée dirigée vers les yeux, comme Java `ServerExplosion::hurtEntities` : sur la Charge venteuse
        // de la masse (`cx-mace-wind4`), viser le milieu du corps écarte le recul horizontal de BDS de 20 %.
        let mut eyes = feet;
        eyes[1] += crate::ai::controller::eye_height(mob.kind);
        if let Some(impulse) = impulse(blocks, center, radius, feet, eyes, bounds, resistance) {
            for (speed, delta) in mob.base.velocity.iter_mut().zip(impulse) {
                *speed += delta * strength;
            }
        }
    }
}

/// La rafale suit les rayons de l’explosion, puis utilise les interactions des blocs touchés.
fn activate_blocks(blocks: &mut BlockWorld<'_>, center: [f32; 3], radius: f32) {
    let explosion = Explosion {
        radius,
        ..Explosion::new(ExplosionSource::Custom, center)
    };
    let reached = explosion.compute_result(|x, y, z| {
        let pos = [x, y, z];
        blocks
            .is_loaded(pos)
            .then(|| explosion::blast_resistance(blocks.get(pos)))
    });
    let mut doors = BTreeSet::new();
    let mut switches = Vec::new();
    let mut interaction = behavior::InteractContext::new(
        ItemStack::AIR,
        String::from("minecraft:air"),
        Facing::Up,
        [0.5; 3],
    );
    for pos in reached.blocks_destroyed {
        let id = blocks.get(pos);
        match state::short_name(id) {
            "bell" => ring_bell(blocks, pos, id),
            name if name == "lever" || name.ends_with("_button") => {
                switches.push((pos, id));
            }
            name if name.ends_with("_door") => {
                let lower = if state::get_bool(id, "upper_block_bit") == Some(true) {
                    Facing::Down.side(pos)
                } else {
                    pos
                };
                doors.insert(lower);
            }
            name if name.ends_with("trapdoor") || name.ends_with("fence_gate") => {
                if !redstone::is_powered(blocks, pos) {
                    behavior::on_interact(blocks, pos, id, &mut interaction);
                }
            }
            name if (name.ends_with("candle") || name.ends_with("candle_cake"))
                && state::get_bool(id, "lit") == Some(true) =>
            {
                if let Some(off) = state::with_bool(id, "lit", false) {
                    blocks.set(pos, off);
                    blocks.world_sound("extinguish.candle", pos.map(|axis| axis as f32));
                }
            }
            _ => {}
        }
    }
    for lower in doors {
        let upper = Facing::Up.side(lower);
        let id = blocks.get(lower);
        if !redstone::is_powered(blocks, lower)
            && !redstone::is_powered(blocks, upper)
            && behavior::on_interact(blocks, lower, id, &mut interaction)
            && state::same_type(blocks.get(upper), id)
        {
            blocks.set_without_update(upper, blocks.get(upper));
        }
    }
    // Les circuits voient le levier ou le bouton après les bascules directes de la rafale.
    for (pos, id) in switches {
        behavior::on_interact(blocks, pos, id, &mut interaction);
    }
}

/// Animation de la cloche, relevé `cx-vent-blocs-bds` et PMMP `Bell::createFakeUpdatePacket`.
fn ring_bell(blocks: &mut BlockWorld<'_>, pos: [i32; 3], id: u32) {
    let toggled = state::get_bool(id, "toggle_bit").unwrap_or(false);
    if let Some(ringing) = state::with_bool(id, "toggle_bit", !toggled) {
        blocks.set(pos, ringing);
    }
    let [x, y, z] = pos;
    let nbt = NbtRoot::new(
        "",
        [
            ("id".into(), NbtTag::String("Bell".into())),
            ("x".into(), NbtTag::Int(x)),
            ("y".into(), NbtTag::Int(y)),
            ("z".into(), NbtTag::Int(z)),
            ("BlockEntityVersion".into(), NbtTag::Int(0)),
            (
                "Direction".into(),
                NbtTag::Int(state::get_int(id, "direction").unwrap_or(0)),
            ),
            ("Ringing".into(), NbtTag::Byte(1)),
            ("Ticks".into(), NbtTag::Int(0)),
        ]
        .into_iter()
        .collect(),
    );
    let mut payload = Vec::new();
    mc_rs_nbt::write_nbt_network(&mut payload, &nbt);
    blocks.send_block_entity_nbt(pos, &payload);
    blocks.world_sound("block.bell.hit", pos.map(|axis| axis as f32));
}

fn impulse(
    blocks: &BlockWorld<'_>,
    center: [f32; 3],
    radius: f32,
    feet: [f32; 3],
    target: [f32; 3],
    bounds: Aabb,
    resistance: f32,
) -> Option<[f32; 3]> {
    let norm = |position| ray::distance_squared(center.map(f64::from), position).sqrt() as f32;
    let direction_length = norm(target.map(f64::from));
    // Distance aux pieds et atténuation selon `Explosion::explodeB` de PMMP.
    let impact = (1.0 - norm(feet.map(f64::from)) / (2.0 * radius)) * (1.0 - resistance);
    if impact <= 0.0 || direction_length == 0.0 {
        return None;
    }
    let exposed = exposure(blocks, center.map(f64::from), bounds);
    (exposed > 0.0).then(|| {
        std::array::from_fn(|axis| {
            (target[axis] - center[axis]) * (impact * exposed / direction_length)
        })
    })
}

/// Échantillonne la boîte de collision, comme `Explosion::getExposure` de PMMP.
fn exposure(blocks: &BlockWorld<'_>, origin: ray::Vec3, bounds: Aabb) -> f32 {
    let sizes: [f64; 3] = std::array::from_fn(|axis| bounds.max[axis] - bounds.min[axis]);
    let steps = sizes.map(|size| size * 2.0 + 1.0);
    let offsets = [0, 1, 2].map(|axis| {
        if axis == 1 {
            0.0
        } else {
            (1.0 - steps[axis].floor() / steps[axis]) / 2.0
        }
    });
    let samples = steps.map(|step| step.floor() as u32);
    let mut visible = 0;
    for x in 0..=samples[0] {
        for y in 0..=samples[1] {
            for z in 0..=samples[2] {
                let indices = [x, y, z];
                let sample = std::array::from_fn(|axis| {
                    bounds.min[axis]
                        + sizes[axis] * f64::from(indices[axis]) / steps[axis]
                        + offsets[axis]
                });
                let end_distance = ray::distance_squared(origin, sample);
                let blocked = ray::voxels_between(origin, sample).into_iter().any(|pos| {
                    // Un contact au bout du rayon (par exemple le sol sous les pieds)
                    // laisse le point exposé.
                    ray::block_intercept(blocks.get(pos), pos, origin, sample).is_some_and(|hit| {
                        ray::distance_squared(origin, hit.point) + 1e-8 < end_distance
                    })
                });
                if !blocked {
                    visible += 1;
                }
            }
        }
    }
    visible as f32 / samples.into_iter().map(|count| count + 1).product::<u32>() as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{block_registry::BLOCKS, chunk_cache::ChunkCache};

    #[test]
    fn impulse_aims_at_the_target_and_stops_out_of_range_or_behind_a_wall() {
        let mut cache = ChunkCache::with_shared_storage(None, 1, "flat", 0);
        let center = [0.5, 200.45, 0.5];
        let get_impulse = |cache: &mut ChunkCache, distance: f32| {
            let feet = [center[0] + distance, 200.0, center[2]];
            let eyes = [feet[0], feet[1] + 1.62, feet[2]];
            impulse(
                &BlockWorld::new(cache),
                center,
                4.0,
                feet,
                eyes,
                Aabb::of_entity(feet.map(f64::from), 0.6, 1.8),
                0.0,
            )
        };
        let near = get_impulse(&mut cache, 2.0).unwrap();
        let far = get_impulse(&mut cache, 7.0).unwrap();
        assert!(near[0] > far[0] && far[0] > 0.0);
        assert!(near[1] > 0.0 && near[2] == 0.0);
        assert!(get_impulse(&mut cache, 8.0).is_none());
        for x in 0..=3 {
            cache.set_block(x, 199, 0, BLOCKS.stone);
        }
        assert_eq!(get_impulse(&mut cache, 2.0), Some(near));
        for y in 200..=201 {
            cache.set_block(1, y, 0, BLOCKS.stone);
        }
        assert!(get_impulse(&mut cache, 2.0).is_none());
    }

    #[test]
    fn wind_activates_a_lever_and_extinguishes_a_candle_without_breaking_blocks() {
        let mut cache = ChunkCache::with_shared_storage(None, 1, "flat", 0);
        let lever = [1, 200, 0];
        let candle = [0, 200, 1];
        let stone = [0, 199, 0];
        let mut blocks = BlockWorld::new(&mut cache);
        let lever_id = state::default_state("minecraft:lever").unwrap();
        let candle_id = state::default_state("minecraft:candle").unwrap();
        blocks
            .cache
            .set_block(lever[0], lever[1], lever[2], lever_id);
        blocks.cache.set_block(
            candle[0],
            candle[1],
            candle[2],
            state::with_bool(candle_id, "lit", true).unwrap(),
        );
        blocks
            .cache
            .set_block(stone[0], stone[1], stone[2], BLOCKS.stone);

        activate_blocks(&mut blocks, [0.5, 200.45, 0.5], 4.0);

        assert_eq!(state::get_bool(blocks.get(lever), "open_bit"), Some(true));
        assert_eq!(state::get_bool(blocks.get(candle), "lit"), Some(false));
        assert_eq!(blocks.get(stone), BLOCKS.stone);
    }
}

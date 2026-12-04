//! Golems construits avec des blocs, et golem de fer réparé avec un lingot.
//!
//! BDS 1.26.52.3 : la citrouille posée sur le corps fait disparaître les blocs (LevelEvent
//! 2021, particules de destruction sans son, sur chacun) puis apparaître le golem.
//! Formes : colonne de deux blocs de neige (golem de neige) ; T de quatre blocs de fer, coins
//! du bas vides (golem de fer), comme Java et Bedrock.

use std::net::SocketAddr;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::world::LevelEvent;

use super::Ctx;
use crate::mob_entities::{MobEntity, MobKind};
use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;

/// Paquet à diffuser : identifiant et contenu.
type Packet = (u32, Vec<u8>);

/// Particules de destruction de bloc sans son (gophertunnel `LevelEventParticlesDestroyBlockNoSound`).
pub const PARTICLES_DESTROY_NO_SOUND: i32 = 2021;
/// Soin d'un lingot de fer sur un golem de fer (bedrock-samples `iron_golem.json`, `healable`).
const IRON_INGOT_HEAL: f32 = 25.0;

fn is(cache: &mut ChunkCache, p: [i32; 3], name: &str) -> bool {
    BLOCKS.name_for(cache.get_block(p[0], p[1], p[2])) == Some(name)
}

fn is_air(cache: &mut ChunkCache, p: [i32; 3]) -> bool {
    cache.get_block(p[0], p[1], p[2]) == BLOCKS.air
}

/// Golem formé par la citrouille posée en `head`, avec les blocs qui le composent.
pub fn detect(cache: &mut ChunkCache, head: [i32; 3]) -> Option<(MobKind, Vec<[i32; 3]>)> {
    if !is(cache, head, "minecraft:carved_pumpkin") && !is(cache, head, "minecraft:lit_pumpkin") {
        return None;
    }
    let body = [head[0], head[1] - 1, head[2]];
    let legs = [head[0], head[1] - 2, head[2]];
    if is(cache, body, "minecraft:snow") && is(cache, legs, "minecraft:snow") {
        return Some((MobKind::SnowGolem, vec![head, body, legs]));
    }
    if !is(cache, body, "minecraft:iron_block") || !is(cache, legs, "minecraft:iron_block") {
        return None;
    }
    for (dx, dz) in [(1, 0), (0, 1)] {
        let arm_a = [body[0] + dx, body[1], body[2] + dz];
        let arm_b = [body[0] - dx, body[1], body[2] - dz];
        let foot_a = [legs[0] + dx, legs[1], legs[2] + dz];
        let foot_b = [legs[0] - dx, legs[1], legs[2] - dz];
        if is(cache, arm_a, "minecraft:iron_block")
            && is(cache, arm_b, "minecraft:iron_block")
            && is_air(cache, foot_a)
            && is_air(cache, foot_b)
        {
            return Some((MobKind::IronGolem, vec![head, body, arm_a, arm_b, legs]));
        }
    }
    None
}

/// Après la pose d'un bloc (`movement.rs`) : si la citrouille complète un golem, retire ses
/// blocs du monde et renvoie les paquets à diffuser et la demande d'apparition.
pub fn on_block_placed(
    cache: &mut ChunkCache,
    head: [i32; 3],
) -> Option<(Vec<Packet>, super::PlayerRequest)> {
    let (kind, blocks) = detect(cache, head)?;
    let mut packets = Vec::new();
    for p in &blocks {
        let old = cache.get_block(p[0], p[1], p[2]);
        cache.set_block(p[0], p[1], p[2], BLOCKS.air);
        packets.push((
            packet_id::LEVEL_EVENT,
            LevelEvent {
                event_id: PARTICLES_DESTROY_NO_SOUND,
                position: [p[0] as f32 + 0.5, p[1] as f32 + 0.5, p[2] as f32 + 0.5],
                event_data: old as i32,
            }
            .encode(),
        ));
        packets.push((
            packet_id::UPDATE_BLOCK,
            mc_rs_proto::packets::world::UpdateBlock {
                position: *p,
                runtime_id: BLOCKS.air,
                flags: 3,
                layer: 0,
            }
            .encode(),
        ));
    }
    let feet = blocks.iter().map(|p| p[1]).min().unwrap_or(head[1]);
    let position = [head[0] as f32 + 0.5, feet as f32, head[2] as f32 + 0.5];
    Some((packets, super::PlayerRequest::SpawnGolem { kind, position }))
}

/// Fait apparaître le golem dans la dimension du joueur qui l'a construit.
pub fn spawn(ctx: &mut Ctx, addr: SocketAddr, kind: MobKind, position: [f32; 3]) {
    let dimension = ctx
        .connections
        .get(&addr)
        .map(|c| c.current_dimension)
        .unwrap_or(0);
    let mut golem = MobEntity::spawn(kind, position);
    golem.base.dimension = dimension;
    ctx.mobs.insert(golem);
}

/// Golem de fer réparé avec un lingot.
pub fn repair(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let Some(bytes) = ctx.mobs.heal(target, IRON_INGOT_HEAL) else {
        return;
    };
    ctx.consume_held(addr, 1);
    let dimension = ctx.mobs.get(target).map(|m| m.base.dimension).unwrap_or(0);
    ctx.send_dimension(dimension, packet_id::UPDATE_ATTRIBUTES, &bytes);
    ctx.mob_sound(target, "irongolem.repair");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_cache(tag: &str) -> (ChunkCache, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("mc-rs-golem-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (ChunkCache::new(&dir, 1, "flat"), dir)
    }

    #[test]
    fn iron_golem_t_shape() {
        let (mut cache, dir) = temp_cache("iron");
        let iron = BLOCKS.get("minecraft:iron_block");
        for (x, y, z) in [(0, 100, 0), (0, 101, 0), (1, 101, 0), (-1, 101, 0)] {
            cache.set_block(x, y, z, iron);
        }
        cache.set_block(0, 102, 0, BLOCKS.get("minecraft:carved_pumpkin"));
        let (packets, request) = on_block_placed(&mut cache, [0, 102, 0]).expect("golem de fer");
        assert_eq!(packets.len(), 10, "particules + bloc vidé pour 5 blocs");
        assert!(
            matches!(request, super::super::PlayerRequest::SpawnGolem { kind: MobKind::IronGolem, position } if position[1] == 100.0)
        );
        assert_eq!(cache.get_block(1, 101, 0), BLOCKS.air);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snow_golem_and_incomplete_shape() {
        let (mut cache, dir) = temp_cache("snow");
        let snow = BLOCKS.get("minecraft:snow");
        cache.set_block(5, 100, 5, snow);
        cache.set_block(5, 101, 5, snow);
        cache.set_block(5, 102, 5, BLOCKS.get("minecraft:carved_pumpkin"));
        assert!(matches!(
            detect(&mut cache, [5, 102, 5]),
            Some((MobKind::SnowGolem, _))
        ));
        cache.set_block(9, 101, 9, BLOCKS.get("minecraft:iron_block"));
        cache.set_block(9, 102, 9, BLOCKS.get("minecraft:carved_pumpkin"));
        assert!(detect(&mut cache, [9, 102, 9]).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

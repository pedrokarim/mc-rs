//! Raccord du système de blocs à la boucle principale : règles recopiées depuis l'état du serveur, tick de
//! chaque dimension, effets à envoyer aux joueurs.

use mc_rs_proto::packets::player::ItemStack;
use mc_rs_proto::packets::world::UpdateBlock;

use super::redstone::sources::{EntityBox, EntityKind};
use super::world::{Effects, EntityRequest, Rules};
use crate::world::block_registry::BLOCKS;
use crate::world::worlds::Worlds;

/// PMMP `World::computeSunAnglePercentage`.
fn sun_angle_percentage(time: i32) -> f64 {
    let progress = time.rem_euclid(24_000) as f64 / 24_000.0;
    let sun = progress + if progress < 0.25 { 0.75 } else { -0.25 };
    let diff = ((1.0 - ((sun * std::f64::consts::PI).cos() + 1.0) / 2.0) - sun) / 3.0;
    sun + diff
}

/// Baisse de la lumière du ciel, 0 à 11 : PMMP `World::computeSkyLightReduction` selon l'heure, assombrie par la
/// pluie et l'orage comme vanilla (`Level::updateSkyBrightness`, facteurs 1 - 5/16 x intensité) : à midi sous
/// l'orage, BDS donne 10 au capteur de lumière (banc `capteurs/lumiere-pluie`).
pub fn sky_light_reduction(time: i32, rain_level: f32, thunder_level: f32) -> u8 {
    let radians = sun_angle_percentage(time) * 2.0 * std::f64::consts::PI;
    let percentage = (-(radians.cos() * 2.0 - 0.5)).clamp(0.0, 1.0);
    let rain = 1.0 - f64::from(rain_level) * 5.0 / 16.0;
    let thunder = 1.0 - f64::from(thunder_level) * 5.0 / 16.0;
    ((1.0 - (1.0 - percentage) * rain * thunder) * 11.0) as u8
}

/// Block rules from the game rules, the time and the weather of the server. Blocks tick `tick_distance` chunks
/// around a player (`tick-distance` of BDS, 4 by default), within the view distance as in PMMP.
pub fn rules(
    game_rules: &crate::game_rules::GameRules,
    time: i32,
    weather: &crate::world::tick::WorldState,
    difficulty: i32,
    view_distance: i32,
    tick_distance: i32,
) -> Rules {
    Rules {
        random_tick_speed: game_rules.int("randomTickSpeed"),
        do_fire_tick: game_rules.bool("doFireTick"),
        do_tile_drops: game_rules.bool("doTileDrops"),
        tnt_explodes: game_rules.bool("tntExplodes"),
        tnt_explosion_drop_decay: game_rules.bool("tntExplosionDropDecay"),
        respawn_blocks_explode: game_rules.bool("respawnBlocksExplode"),
        projectiles_can_break_blocks: game_rules.bool("projectilesCanBreakBlocks"),
        mob_griefing: game_rules.bool("mobGriefing"),
        do_mob_spawning: game_rules.bool("doMobSpawning"),
        sky_light_reduction: sky_light_reduction(time, weather.rain_level, weather.lightning_level),
        sun_angle: (sun_angle_percentage(time) * std::f64::consts::TAU) as f32,
        raining: weather.is_raining,
        time_of_day: time.rem_euclid(24000),
        difficulty,
        tick_radius: tick_distance.min(view_distance.max(1)),
    }
}

/// Branche le gestionnaire d'événements du serveur sur les blocs des trois dimensions (événements de croissance,
/// de propagation, de formation, de feu).
pub fn attach_events(
    worlds: &Worlds,
    events: &std::sync::Arc<std::sync::Mutex<crate::event::EventManager>>,
) {
    for dim in 0..3 {
        if let Ok(mut cache) = worlds.get(dim).lock() {
            cache.block_updates.events = Some(events.clone());
        }
    }
}

/// Boîtes des entités de chaque dimension (dimension, boîte), lues par les plaques de pression, le fil de
/// déclenchement et le rail détecteur : joueurs en jeu, mobs et objets (wagonnets compris), items, flèches.
pub fn entity_boxes<'a>(
    players: impl Iterator<Item = (i32, [f32; 3])>,
    mobs: impl Iterator<Item = &'a crate::mob_entities::MobEntity>,
    items: impl Iterator<Item = &'a crate::item_entities::ItemEntity>,
    projectiles: impl Iterator<Item = (i32, [f32; 3])>,
) -> Vec<(i32, EntityBox)> {
    let mut out = Vec::new();
    for (dim, feet) in players {
        out.push((dim, EntityBox::at_feet(EntityKind::Player, feet, 0.6, 1.8)));
    }
    for mob in mobs {
        let (width, height) = mob.kind.size();
        let kind = if mob.kind.selector_type().ends_with("minecart") {
            EntityKind::Minecart
        } else if mob.kind.category() == crate::mob_entities::MobCategory::Object {
            EntityKind::Other
        } else {
            EntityKind::Mob
        };
        let mut entity = EntityBox::at_feet(kind, mob.base.position, width, height);
        entity.unique_id = Some(mob.base.entity_unique_id);
        out.push((mob.base.dimension, entity));
    }
    for item in items {
        let mut entity = EntityBox::at_feet(EntityKind::Item, item.position, 0.25, 0.25);
        entity.item = Some((item.entity_runtime_id, item.item.clone()));
        out.push((item.dimension, entity));
    }
    for (dimension, feet) in projectiles {
        out.push((
            dimension,
            EntityBox::at_feet(EntityKind::Projectile, feet, 0.5, 0.5),
        ));
    }
    out
}

/// Un tick de jeu des blocs de chaque dimension. `players` : (dimension, chunk x, chunk z) de chaque joueur ;
/// `tick_players` : dimension et état de chaque joueur (coffre-fort, générateur d'épreuve) ; `entities` : boîtes des
/// entités ([`entity_boxes`]).
pub fn tick(
    worlds: &Worlds,
    rules: &Rules,
    players: &[(i32, i32, i32)],
    tick_players: &[(i32, super::world::TickPlayer)],
    entities: &[(i32, EntityBox)],
) {
    for dim in 0..3 {
        let chunks: Vec<(i32, i32)> = players
            .iter()
            .filter(|p| p.0 == dim)
            .map(|p| (p.1, p.2))
            .collect();
        let Ok(mut cache) = worlds.get(dim).lock() else {
            continue;
        };
        cache.block_updates.rules = rules.clone();
        // Il ne pleut que dans l'Overworld.
        cache.block_updates.rules.raining &= dim == 0;
        cache.block_updates.redstone.entities = entities
            .iter()
            .filter(|e| e.0 == dim)
            .map(|e| e.1.clone())
            .collect();
        cache.block_updates.players = tick_players
            .iter()
            .filter(|p| p.0 == dim)
            .map(|p| p.1.clone())
            .collect();
        super::updater::tick(&mut cache, &chunks);
    }
}

/// Ce qu'une dimension a produit, prêt à partir.
pub struct Outgoing {
    pub dimension: i32,
    /// Paquets à envoyer aux joueurs de la dimension (`UpdateBlock`, sons, particules).
    pub packets: Vec<(u32, Vec<u8>)>,
    pub drops: Vec<([f32; 3], ItemStack)>,
    pub block_drops: Vec<([i32; 3], ItemStack)>,
    pub block_xp: Vec<([i32; 3], u32)>,
    pub entities: Vec<EntityRequest>,
    /// Paquets de `packets` (par indice) à ne pas envoyer à un joueur, dont le client a prédit le changement.
    pub skip: Vec<(usize, std::net::SocketAddr)>,
}

/// Vide les effets de chaque dimension. Blocs de la première couche comme BDS 1.26.66.1 (banc de parité, suite
/// `survie-redstone`) : chaque écriture est envoyée, un UpdateBlock pour un sous-chunk où un seul bloc a été
/// écrit, sinon un UpdateSubChunkBlocks avec toutes les écritures du sous-chunk (le piston y met l'air puis le
/// bloc en mouvement à la même position). Seconde couche : une mise à jour par position, dans son état final.
///
/// Rien ne part entre deux ticks de jeu : les changements faits entre deux ticks (joueur, commande) partent avec
/// ceux du tick qui suit. BDS traite ces actions dans son tick et n'envoie le changement du monde (second
/// UpdateBlock, objets et orbes d'un bloc cassé, son de pose, UpdateBlock d'un `/setblock`) qu'à la fin de ce tick,
/// 15 à 63 ms après sa réponse au joueur (banc de parité, suite `blocs-masse`).
pub fn drain(worlds: &Worlds, game_tick: bool) -> Vec<Outgoing> {
    let mut out = Vec::new();
    if !game_tick {
        return out;
    }
    for dim in 0..3 {
        let Ok(mut cache) = worlds.get(dim).lock() else {
            continue;
        };
        if cache.block_updates.effects.is_empty() {
            continue;
        }
        let mut effects = cache.block_updates.take_effects();
        let later = std::mem::take(&mut effects.next_tick);
        let later_drops = std::mem::take(&mut effects.block_drops_next_tick);
        out.push(outgoing(&mut cache, dim, effects));
        let next = &mut cache.block_updates.effects;
        next.packets.extend(later);
        next.block_drops.extend(later_drops);
    }
    out
}

/// Paquets et demandes d'un lot d'effets d'une dimension.
fn outgoing(
    cache: &mut crate::world::chunk_cache::ChunkCache,
    dim: i32,
    effects: Effects,
) -> Outgoing {
    {
        let mut packets = effects.leading;
        let mut skip = Vec::new();
        let mut groups: Vec<([i32; 3], Vec<BlockWrite>)> = Vec::new();
        let mut predicted_sent = std::collections::HashSet::new();
        for (index, &(pos, runtime_id)) in effects.changed.iter().enumerate() {
            let synced = effects
                .synced
                .iter()
                .find(|(i, ..)| *i == index)
                .map(|&(_, entity, transition)| (entity, transition));
            let repeated = synced.is_some() || effects.repeated.contains(&index);
            // Bloc prédit par un client : envoyé seul, dans son état final, sauf à ce client.
            if effects.predicted.iter().any(|(p, _)| *p == pos) {
                if predicted_sent.insert(pos) {
                    let runtime_id = cache
                        .peek_block(pos[0], pos[1], pos[2])
                        .unwrap_or(BLOCKS.air);
                    for &(_, addr) in effects.predicted.iter().filter(|(p, _)| *p == pos) {
                        skip.push((packets.len(), addr));
                    }
                    packets.push(update_block(pos, runtime_id, 0, 3));
                }
                continue;
            }
            let origin = [pos[0] & !15, pos[1] & !15, pos[2] & !15];
            let flags = if effects.network_only.contains(&index) {
                2
            } else {
                3
            };
            let write = BlockWrite {
                pos,
                runtime_id,
                synced,
                flags,
            };
            match groups.iter_mut().find(|(o, _)| *o == origin) {
                Some((_, writes)) => {
                    let same = writes
                        .last()
                        .is_some_and(|w| w.pos == pos && w.runtime_id == runtime_id);
                    if repeated || !same {
                        writes.push(write);
                    }
                }
                None => groups.push((origin, vec![write])),
            }
        }
        for (origin, writes) in groups {
            let extra: Vec<BlockWrite> = effects
                .extra
                .iter()
                .filter(|(pos, ..)| pos.map(|v| v & !15) == origin)
                .map(|&(pos, runtime_id, flags)| BlockWrite {
                    pos,
                    runtime_id,
                    synced: None,
                    flags,
                })
                .collect();
            if !extra.is_empty() {
                packets.push(sub_chunk_blocks(origin, &writes, &extra));
            } else if let [write] = writes[..] {
                packets.push(match write.synced {
                    Some((entity, transition)) => {
                        update_block_synced(write.pos, write.runtime_id, entity, transition)
                    }
                    None => update_block(write.pos, write.runtime_id, 0, write.flags),
                });
            } else {
                packets.push(sub_chunk_blocks(origin, &writes, &[]));
            }
        }
        let mut seen = std::collections::HashSet::new();
        for &pos in &effects.liquid_changed {
            if seen.insert(pos) {
                let runtime_id = cache
                    .peek_liquid(pos[0], pos[1], pos[2])
                    .unwrap_or(BLOCKS.air);
                packets.push(update_block(pos, runtime_id, 1, 3));
            }
        }
        packets.extend(effects.packets);
        Outgoing {
            dimension: dim,
            packets,
            drops: effects.drops,
            block_drops: effects.block_drops,
            block_xp: effects.block_xp,
            entities: effects.entities,
            skip,
        }
    }
}

/// Bloc écrit : position, état, et l'entité qui tombe liée à l'écriture (identifiant, transition).
#[derive(Clone, Copy)]
struct BlockWrite {
    pos: [i32; 3],
    runtime_id: u32,
    synced: Option<(u64, u64)>,
    /// Drapeaux de l'écriture : 3, ou 2 pour un renvoi réseau seul (`BlockWorld::resend_network`).
    flags: u32,
}

/// UpdateSubChunkBlocks of the first layer writes and of the second layer ones (`extra`).
fn sub_chunk_blocks(
    origin: [i32; 3],
    writes: &[BlockWrite],
    extra: &[BlockWrite],
) -> (u32, Vec<u8>) {
    let change = |write: &BlockWrite| mc_rs_proto::packets::world::SubChunkBlockChange {
        position: write.pos,
        runtime_id: write.runtime_id,
        flags: write.flags,
        synced_entity_unique_id: write
            .synced
            .map_or(mc_rs_proto::packets::world::NO_SYNCED_ENTITY, |(e, _)| e),
        synced_type: write.synced.map_or(0, |(_, t)| t as u32),
    };
    let payload = mc_rs_proto::packets::world::UpdateSubChunkBlocks {
        sub_chunk_origin: origin,
        standard: writes.iter().map(change).collect(),
        extra: extra.iter().map(change).collect(),
    }
    .encode();
    (
        mc_rs_proto::packets::packet_id::UPDATE_SUB_CHUNK_BLOCKS,
        payload,
    )
}

fn update_block_synced(
    position: [i32; 3],
    runtime_id: u32,
    entity: u64,
    transition: u64,
) -> (u32, Vec<u8>) {
    let payload = mc_rs_proto::packets::world::UpdateBlockSynced {
        position,
        runtime_id,
        flags: 3,
        layer: 0,
        entity_unique_id: entity,
        transition,
    }
    .encode();
    (
        mc_rs_proto::packets::packet_id::UPDATE_BLOCK_SYNCED,
        payload,
    )
}

fn update_block(position: [i32; 3], runtime_id: u32, layer: u32, flags: u32) -> (u32, Vec<u8>) {
    let payload = UpdateBlock {
        position,
        runtime_id,
        flags,
        layer,
    }
    .encode();
    (mc_rs_proto::packets::packet_id::UPDATE_BLOCK, payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sky_light_follows_the_day() {
        // Midi : pas de baisse ; minuit : baisse maximale (PMMP).
        assert_eq!(sky_light_reduction(6000, 0.0, 0.0), 0);
        assert_eq!(sky_light_reduction(18000, 0.0, 0.0), 11);
        // Midi sous la pluie, puis sous l'orage (BDS : capteur de lumière à 10).
        assert_eq!(sky_light_reduction(6000, 1.0, 0.0), 3);
        assert_eq!(sky_light_reduction(6000, 1.0, 1.0), 5);
    }
}

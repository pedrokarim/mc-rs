//! Hits between players and mobs: damage, death, loot.

use super::*;

/// Multiplicateur de dégâts des mobs selon la difficulté (approximation fidèle
/// Bedrock : zombie ~2/3/4). peaceful=0, easy≈0.67, normal=1, hard=1.5.
pub(crate) fn difficulty_damage_multiplier(difficulty_id: i32) -> f32 {
    match difficulty_id {
        0 => 0.0,  // peaceful
        1 => 0.67, // easy
        3 => 1.5,  // hard
        _ => 1.0,  // normal
    }
}

/// Niveau de Butin de l'objet tenu au moment de la mort. `None` sans tueur joueur.
pub(crate) fn player_looting_level(
    connections: &HashMap<SocketAddr, Connection>,
    attacker: Option<u64>,
) -> Option<u32> {
    let attacker = attacker?;
    let player = connections
        .values()
        .find(|conn| conn.entity_runtime_id == attacker && conn.is_in_game())?;
    let held = &player.inventory.held_item().item;
    Some(u32::from(crate::item_extra_data::enchantment_level(
        held,
        crate::enchantments::EnchantmentKind::Looting,
    )))
}

/// Applique des dégâts à un mob (joueur, feu, …) et diffuse les conséquences :
/// son hurt/death, UpdateAttributes (cullé), RemoveEntity + drops à la mort.
/// Factorise le chemin PvE et le sun-burning.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_mob_damage_broadcast(
    mob_entities: &mut crate::mob_entities::MobEntityManager,
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut crate::item_entities::ItemEntityManager,
    runtime_id: u64,
    damage: f32,
    attacker_runtime_id: Option<u64>,
    cause: crate::event::entity::DamageCause,
) -> bool {
    apply_mob_hit_broadcast(
        mob_entities,
        connections,
        raknet,
        item_entities,
        MobHit {
            runtime_id,
            damage,
            attacker_runtime_id,
            cause,
            armor_breach: 0.0,
        },
    )
}

/// Coup porté à un mob, avec la part d'armure que Brèche retire.
pub(crate) struct MobHit {
    pub(crate) runtime_id: u64,
    pub(crate) damage: f32,
    pub(crate) attacker_runtime_id: Option<u64>,
    pub(crate) cause: crate::event::entity::DamageCause,
    pub(crate) armor_breach: f32,
}

pub(crate) fn apply_mob_hit_broadcast(
    mob_entities: &mut crate::mob_entities::MobEntityManager,
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut crate::item_entities::ItemEntityManager,
    hit: MobHit,
) -> bool {
    let MobHit {
        runtime_id,
        damage,
        attacker_runtime_id,
        cause,
        armor_breach,
    } = hit;
    // Type et dimension AVANT (le mob peut être retiré s'il meurt). Aucun son de coup ni de mort : sur
    // toutes les captures de BDS 1.26.66.1 (des milliers de coups), le client les joue d'après l'ActorEvent.
    let info = mob_entities
        .all()
        .find(|e| e.base.entity_runtime_id == runtime_id)
        .map(|e| (e.kind.actor_type(), e.base.dimension));
    let raider = mob_entities
        .get(runtime_id)
        .is_some_and(|mob| mob.state.raid.is_some());
    let looting = player_looting_level(connections, attacker_runtime_id);
    let Some(result) = mob_entities.apply_attack_with_breach(
        runtime_id,
        damage,
        attacker_runtime_id,
        cause,
        looting,
        armor_breach,
    ) else {
        return false;
    };
    let unique = runtime_id as i64;
    let dimension = info.map_or(0, |i| i.1);
    if raider {
        let striker = connections
            .values()
            .find(|conn| Some(conn.entity_runtime_id) == attacker_runtime_id);
        let villages = mob_entities.villages.get_mut(&dimension);
        if let (Some(player), Some(villages)) = (striker, villages) {
            let struck = &mut villages.raids_mut().struck;
            struck.insert(runtime_id, player.entity_unique_id);
        }
    }

    if let Some(hurt) = &result.hurt_packet {
        broadcast_entity_packet_culled(connections, raknet, unique, packet_id::ACTOR_EVENT, hurt);
    }
    if let Some(update_bytes) = result.update_attributes_packet {
        // Culling : seuls les joueurs qui voient le mob reçoivent ses attributs.
        for (addr, conn) in connections.iter_mut() {
            if conn.is_in_game() && conn.visible_entities.contains(&unique) {
                let pkt =
                    conn.encode_compressed_packet(packet_id::UPDATE_ATTRIBUTES, &update_bytes);
                let prep = conn.prepare_for_send(pkt);
                raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, true);
            }
        }
    }

    for (id, bytes) in &result.death_packets {
        broadcast_entity_packet_culled(connections, raknet, unique, *id, bytes);
    }
    if result.died {
        send_mob_killed_event(connections, raknet, attacker_runtime_id, unique, cause);
    }

    if let Some(death_position) = result.death_position {
        for drop in result.drops {
            spawn_and_broadcast_item_entity(
                "mob-death",
                connections,
                raknet,
                item_entities,
                PendingItemEntitySpawn::with_scatter(drop, death_position)
                    .with_dimension(dimension),
            );
        }
        // XP : uniquement si tué par un joueur (pas feu/chute), comme vanilla, et pas avec doMobLoot à faux (BDS
        // 1.26.66.1 ne lâche alors aucun orbe : harnais `survie-combat/squelette`).
        let by_player = attacker_runtime_id
            .is_some_and(|id| connections.values().any(|c| c.entity_runtime_id == id));
        if by_player && mob_entities.mob_loot {
            if let Some((stype, _)) = info {
                use rand::Rng as _;
                let (min, max) = crate::mob_xp::mob_xp_drop(stype);
                let xp = if max > min {
                    rand::thread_rng().gen_range(min..=max)
                } else {
                    min
                };
                // L'orbe apparaît au retrait du corps, comme chez BDS.
                if xp > 0 {
                    mob_entities.set_corpse_xp(unique, death_position, xp);
                }
            }
        }
    }
    true
}

/// Statistique `MobKilled` au joueur qui a tué le mob, juste après l'ActorEvent de mort, comme BDS 1.26.70.3
/// (harnais `survie-combat/coups-sur-zombie` et `survie-combat/squelette`).
pub(crate) fn send_mob_killed_event(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    attacker_runtime_id: Option<u64>,
    victim_unique: i64,
    cause: crate::event::entity::DamageCause,
) {
    // shortcut: seul le coup direct est relevé sur BDS (enfant de l'instigateur 1) ; une mort par flèche,
    // trident ou explosion d'un joueur n'envoie rien tant que son type d'enfant n'est pas mesuré
    if cause != crate::event::entity::DamageCause::EntityAttack {
        return;
    }
    let Some(attacker) = attacker_runtime_id else {
        return;
    };
    let Some((addr, conn)) = connections
        .iter_mut()
        .find(|(_, c)| c.is_in_game() && c.entity_runtime_id == attacker)
    else {
        return;
    };
    let event = mc_rs_proto::packets::telemetry::MobKilledEvent {
        actor_unique_id: conn.entity_unique_id,
        instigator_unique_id: conn.entity_unique_id,
        target_unique_id: victim_unique,
        instigator_child_actor_type: 1,
        damage_cause: cause.actor_damage_cause(),
        trade_tier: -1,
        trader_name: String::new(),
    };
    let pkt = conn.encode_compressed_packet(packet_id::LEGACY_TELEMETRY_EVENT, &event.encode());
    let prep = conn.prepare_for_send(pkt);
    raknet.send_to_session(addr, prep, Reliability::ReliableOrdered, true);
}

/// Coup d'un mob sur un joueur (mêlée, flèche ou explosion) : `crate::player::world`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_mob_attack_to_player(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut ItemEntityManager,
    passive_entities: &mut crate::passive_entities::PassiveEntityManager,
    mob_entities: &mut MobEntityManager,
    attacker_runtime_id: u64,
    attacker_position: [f32; 3],
    target_runtime_id: u64,
    cause: crate::event::entity::DamageCause,
    damage: f32,
    projectile_motion: Option<[f32; 3]>,
    kinetic: Option<crate::ai::kinetic::Hit>,
) -> bool {
    crate::player::world::World {
        connections,
        raknet,
        item_entities,
        passive_entities,
        mob_entities,
    }
    .mob_hits_player(
        attacker_runtime_id,
        attacker_position,
        target_runtime_id,
        cause,
        damage,
        projectile_motion,
        kinetic,
    )
}

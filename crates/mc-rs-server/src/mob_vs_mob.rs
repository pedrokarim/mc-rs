//! Coup de mêlée porté par un mob à un autre mob : zombie, momie, noyé ou zombie-villageois qui attaque un
//! villageois (`ai::species::villager_target`). Le coup suit le chemin des dégâts des mobs (ActorEvent,
//! vie, mort et corps), avec le recul d'un coup de mêlée ; un villageois tué par la famille `zombie` peut se
//! relever en zombie-villageois (`crate::zombification`).

use std::collections::HashMap;
use std::net::SocketAddr;

use mc_rs_raknet::RakNetServer;
use rand::Rng;

use crate::connection::Connection;
use crate::event::entity::DamageCause;
use crate::item_entities::ItemEntityManager;
use crate::mob_entities::{MobEntityManager, MobKind};
use crate::zombification;

/// Recul d'un coup de mêlée (`Living::DEFAULT_KNOCKBACK_FORCE` de PMMP, celui des coups portés aux mobs par
/// `player::world`).
const MELEE_KNOCKBACK: f32 = 0.4;

#[allow(clippy::too_many_arguments)]
pub fn strike(
    mob_entities: &mut MobEntityManager,
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    item_entities: &mut ItemEntityManager,
    attacker: u64,
    target: u64,
    damage: f32,
    difficulty: i32,
) {
    let Some(attacker_mob) = mob_entities.get(attacker) else {
        return;
    };
    let attacker_kind = attacker_mob.kind;
    let attacker_feet = attacker_mob.base.position;
    // Copie du villageois avant le coup : s'il meurt, le zombie-villageois reprend ses données.
    let villager = mob_entities
        .get(target)
        .filter(|t| t.kind == MobKind::Villager && zombification::zombie_family(attacker_kind))
        .cloned();
    let landed = crate::apply_mob_damage_broadcast(
        mob_entities,
        connections,
        raknet,
        item_entities,
        target,
        damage,
        Some(attacker),
        DamageCause::EntityAttack,
    );
    if !landed {
        return;
    }
    if mob_entities.get(target).is_some() {
        mob_entities.apply_knockback(target, attacker_feet, MELEE_KNOCKBACK);
        return;
    }
    let Some(villager) = villager else {
        return;
    };
    if !rand::thread_rng().gen_bool(zombification::conversion_chance(difficulty)) {
        return;
    }
    let replacement = zombification::Replacement {
        mob: zombification::zombie_from_villager(&villager),
        sound: None,
    };
    mob_entities.replace_corpse(target, replacement, zombification::CONVERSION_DELAY_TICKS);
}

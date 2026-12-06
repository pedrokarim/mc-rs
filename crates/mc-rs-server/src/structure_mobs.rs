//! Créatures posées par les structures à la génération du terrain : sorcière et chat noir de la cabane,
//! villageois et zombie-villageois de l'igloo, villageois, golems et animaux des villages, vindicateurs et
//! allays du manoir, pillards, golem et allays de l'avant-poste, gardiens anciens du monument.
//!
//! La génération (`world::worldgen::structures`, `StructureMob`) dit quelle créature et où, d'après les
//! `postProcessMobsAt` des pièces de BDS ; le cache des chunks les garde jusqu'à ce que la boucle principale
//! les crée ici, une seule fois, dans la dimension du cache. Elles sont persistantes, comme chez BDS
//! (`Persistent` dans la sauvegarde de BDS 1.26.66 pour toutes celles relevées). Le chunk généré est écrit à
//! la sauvegarde suivante avec ses créatures (`entity_storage`) : relu du disque, il les rend sans les reposer.

use rand::Rng;
use tracing::debug;

use crate::mob_entities::{MobEntity, MobEntityManager, MobKind};
use crate::world::chunk_cache::ChunkCache;
use crate::world::worldgen::structures::StructureMob;

/// Crée les créatures des chunks générés depuis le dernier appel dans le cache `cache`.
pub fn spawn_pending(cache: &mut ChunkCache, mobs: &mut MobEntityManager, difficulty: i32) {
    for mob in cache.take_structure_mobs() {
        spawn(cache, mobs, &mob, difficulty);
    }
}

fn spawn(cache: &ChunkCache, mobs: &mut MobEntityManager, mob: &StructureMob, difficulty: i32) {
    // shortcut: l'évocateur du manoir n'a pas de `MobKind` et n'apparaît pas, à reprendre quand le roster des
    // mobs l'aura.
    let Some(kind) = MobKind::parse(&mob.identifier) else {
        debug!(
            "créature de structure sans type de mob : {}",
            mob.identifier
        );
        return;
    };
    let baby = baby_chance(&mob.identifier, mob.event.as_deref())
        .is_some_and(|chance| rand::thread_rng().gen_bool(chance));
    let mut entity = if baby {
        MobEntity::spawn_baby(kind, mob.position)
    } else {
        MobEntity::spawn(kind, mob.position)
    };
    let [x, y, z] = mob.position.map(|v| v.floor() as i32);
    let tags = crate::entity_properties::biome_tags_at(cache, x, y, z);
    entity.spawned_in_world(tags, difficulty);
    entity.roll_health();
    entity.base.dimension = cache.dimension();
    mobs.insert(entity);
}

/// Part de petits que donne l'événement d'apparition `event` de l'entité `identifier` (définitions
/// vanilla de 1.26.60, `.reference/bedrock-samples`) : villageois des villages 5 sur 100, chats des villages
/// 1 sur 4. `None` : toujours adulte.
///
/// shortcut: le reste des événements (métier et apparence du villageois, robe du chat, capitaine des
/// pillards, golem né du village) n'est pas rendu, mc-rs n'ayant ni ces variantes ni leurs groupes de
/// composants ; à reprendre avec les variantes des mobs.
fn baby_chance(identifier: &str, event: Option<&str>) -> Option<f64> {
    match (identifier, event?) {
        ("minecraft:villager_v2", "minecraft:spawn_from_village") => Some(5.0 / 100.0),
        ("minecraft:cat", "minecraft:spawn_from_village") => Some(1.0 / 4.0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structure_mobs_have_a_kind() {
        for identifier in [
            "minecraft:witch",
            "minecraft:cat",
            "minecraft:villager_v2",
            "minecraft:villager",
            "minecraft:zombie_villager",
            "minecraft:iron_golem",
            "minecraft:cow",
            "minecraft:pig",
            "minecraft:sheep",
            "minecraft:horse",
            "minecraft:camel",
            "minecraft:vindicator",
            "minecraft:allay",
            "minecraft:pillager",
            "minecraft:elder_guardian",
        ] {
            assert!(MobKind::parse(identifier).is_some(), "{identifier}");
        }
    }

    #[test]
    fn village_events_give_babies() {
        assert_eq!(
            baby_chance(
                "minecraft:villager_v2",
                Some("minecraft:spawn_from_village")
            ),
            Some(0.05)
        );
        assert_eq!(
            baby_chance("minecraft:iron_golem", Some("minecraft:from_village")),
            None
        );
        assert_eq!(baby_chance("minecraft:cow", None), None);
    }
}

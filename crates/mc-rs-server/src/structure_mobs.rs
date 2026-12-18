//! Créatures posées par les structures à la génération du terrain : sorcière et chat noir de la cabane,
//! villageois et zombie-villageois de l'igloo, villageois, golems et animaux des villages, zombies-villageois
//! des villages abandonnés, vindicateurs,
//! évocateurs et allays du manoir, pillards, golem et allays de l'avant-poste, gardiens anciens du monument, piglins,
//! brutes et hoglins des bastions, wagonnets à coffre des mines.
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

/// Crée les créatures des chunks générés depuis le dernier appel dans le cache `cache`, si `mob_spawning`
/// (règle `doMobSpawning`).
///
/// Règle fausse, relevé sur BDS 1.26.66.1 (monde neuf, règle coupée avant d'approcher un village, un village
/// abandonné, un monument et une mine, puis rétablie) : les créatures des gabarits des villages ne sont jamais
/// créées, celles du passage `postProcessMobs` (gardiens et gardiens anciens du monument) apparaissent au retour,
/// la règle rétablie. mc-rs garde ces dernières en attente tant que leur chunk est en mémoire.
///
/// shortcut: les créatures en attente sont perdues si leur chunk quitte la mémoire ou si le serveur s'arrête
/// avant que la règle redevienne vraie, à reprendre en les écrivant dans la sauvegarde du chunk.
pub fn spawn_pending(
    cache: &mut ChunkCache,
    mobs: &mut MobEntityManager,
    difficulty: i32,
    mob_spawning: bool,
) {
    let pending = cache.take_structure_mobs();
    if !mob_spawning {
        let waiting = pending
            .into_iter()
            .filter(|m| {
                let [x, _, z] = m.position.map(|v| v.floor() as i32);
                !m.template && cache.is_loaded(x, z)
            })
            .collect();
        cache.defer_structure_mobs(waiting);
        return;
    }
    for mob in pending {
        if let Some(chunk) = mob.unique_in_chunk {
            let kind = MobKind::parse(&mob.identifier);
            if kind.is_some_and(|k| kind_in_chunk_box(mobs, cache.dimension(), k, chunk)) {
                continue;
            }
        }
        spawn(cache, mobs, &mob, difficulty);
    }
}

/// Vrai si une créature `kind` de la dimension `dimension` est dans la boîte du chunk `(cx, cz)` telle que
/// BDS la teste (0x4f6be60) : de `16 cx` à `16 cx + 16` et de `16 cz` à `16 cz + 16`, bornes comprises, sur
/// toute la hauteur.
fn kind_in_chunk_box(
    mobs: &MobEntityManager,
    dimension: i32,
    kind: MobKind,
    (cx, cz): (i32, i32),
) -> bool {
    let (x0, z0) = ((cx * 16) as f32, (cz * 16) as f32);
    mobs.all().any(|m| {
        let [x, _, z] = m.base.position;
        m.kind == kind
            && m.base.dimension == dimension
            && (x0..=x0 + 16.0).contains(&x)
            && (z0..=z0 + 16.0).contains(&z)
    })
}

fn spawn(cache: &ChunkCache, mobs: &mut MobEntityManager, mob: &StructureMob, difficulty: i32) {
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
    apply_spawn_event(&mut entity, mob, tags, &mut rand::thread_rng());
    // Capitaine de l'avant-poste (`minecraft:spawn_as_illager_captain`).
    crate::raid::captain::apply_spawn_event(&mut entity, mob.event.as_deref(), difficulty);
    entity.roll_health();
    // Wagonnet à coffre des mines : coffre vide, table de butin tirée à la première ouverture.
    if let Some(loot) = &mob.loot {
        entity.state.chest_items = vec![
            mc_rs_proto::packets::player::ItemStack::AIR;
            crate::entity_interact::entity_inventory::ENTITY_CHEST_SLOTS
        ];
        entity.state.loot = Some(loot.clone());
    }
    entity.base.dimension = cache.dimension();
    mobs.insert(entity);
}

/// Robes des chats des villages (`minecraft:spawn_from_village` de `cat.json`, poids égaux) : toutes sauf la
/// noire (9).
const VILLAGE_CAT_VARIANTS: [i32; 10] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10];
/// Robe du chat noir de la cabane de sorcière (`minecraft:spawn_midnight_cat`, groupe `cat_black`).
const BLACK_CAT_VARIANT: i32 = 9;

/// Coat of a cat spawned by `minecraft:spawn_midnight_cat` (`midnight`) or `minecraft:spawn_from_village`.
pub(crate) fn cat_variant(midnight: bool, rng: &mut impl Rng) -> i32 {
    if midnight {
        BLACK_CAT_VARIANT
    } else {
        VILLAGE_CAT_VARIANTS[rng.gen_range(0..VILLAGE_CAT_VARIANTS.len())]
    }
}

/// Applique ce que l'événement d'apparition de la créature `mob` règle dans sa définition vanilla de 1.26.60
/// (`.reference/bedrock-samples`), en plus du petit ([`baby_chance`]) : robe du chat, métier, apparence et type
/// de biome du villageois et du zombie-villageois.
fn apply_spawn_event(
    entity: &mut MobEntity,
    mob: &StructureMob,
    tags: &[String],
    rng: &mut impl Rng,
) {
    use crate::entity_interact::state::{keys, set_meta, types, Profession};
    use mc_rs_proto::packets::player::MetadataValue;
    match (mob.identifier.as_str(), mob.event.as_deref()) {
        ("minecraft:cat", Some("minecraft:spawn_from_village")) => {
            let variant = MetadataValue::Int(cat_variant(false, rng));
            set_meta(&mut entity.base, keys::VARIANT, types::INT, variant);
        }
        ("minecraft:cat", Some("minecraft:spawn_midnight_cat")) => {
            let variant = MetadataValue::Int(cat_variant(true, rng));
            set_meta(&mut entity.base, keys::VARIANT, types::INT, variant);
        }
        ("minecraft:villager_v2", Some("minecraft:spawn_from_village")) => {
            // Apparence tirée parmi six groupes de même poids (`villager_skin_0` à `villager_skin_5`).
            let skin = MetadataValue::Int(rng.gen_range(0..6));
            set_meta(&mut entity.base, keys::SKIN_ID, types::INT, skin);
            // Adulte : sans métier 90 fois sur 100, idiot du village 10 fois.
            if !entity.baby && rng.gen_range(0..100) < 10 {
                let variant = MetadataValue::Int(Profession::Nitwit as i32);
                set_meta(&mut entity.base, keys::VARIANT, types::INT, variant);
                if let Some(villager) = entity.state.villager.as_mut() {
                    villager.profession = Profession::Nitwit;
                }
            }
            if let Some(mark) = villager_biome_type(tags) {
                let mark = MetadataValue::Int(mark);
                set_meta(&mut entity.base, keys::MARK_VARIANT, types::INT, mark);
            }
        }
        ("minecraft:zombie_villager_v2", Some("from_village")) => {
            // `minecraft:entity_spawned` : métier tiré parmi quinze de même poids pour l'adulte, puis
            // `minecraft:add_biome_and_skin`.
            if !entity.baby {
                let profession = ZOMBIE_VILLAGER_PROFESSIONS[rng.gen_range(0..15)];
                let variant = MetadataValue::Int(profession);
                set_meta(&mut entity.base, keys::VARIANT, types::INT, variant);
            }
            let skin = MetadataValue::Int(rng.gen_range(0..6));
            set_meta(&mut entity.base, keys::SKIN_ID, types::INT, skin);
            if let Some(mark) = villager_biome_type(tags) {
                let mark = MetadataValue::Int(mark);
                set_meta(&mut entity.base, keys::MARK_VARIANT, types::INT, mark);
            }
        }
        _ => {}
    }
}

/// Métiers du zombie-villageois (`minecraft:variant`) dans l'ordre du tirage de `minecraft:entity_spawned` de
/// `zombie_villager_v2.json` : sans métier, idiot du village, puis fermier (1) à maçon (13).
const ZOMBIE_VILLAGER_PROFESSIONS: [i32; 15] = [0, 14, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13];

/// Type de biome du villageois (`minecraft:mark_variant`) d'après les tags du biome, filtres de
/// `minecraft:spawn_from_village` de `villager_v2.json` dans leur ordre : le dernier vérifié l'emporte.
/// `None` : plaines (aucun groupe ajouté).
pub(crate) fn villager_biome_type(tags: &[String]) -> Option<i32> {
    let has = |t: &str| tags.iter().any(|tag| tag == t);
    let mut mark = None;
    if has("desert") || has("mesa") {
        mark = Some(1);
    }
    if has("jungle") {
        mark = Some(2);
    }
    if has("savanna") {
        mark = Some(3);
    }
    if (has("cold") && !has("ocean")) || has("frozen") {
        mark = Some(4);
    }
    if has("swamp") || has("mangrove_swamp") {
        mark = Some(5);
    }
    if (has("taiga") || has("extreme_hills")) && !has("cold") {
        mark = Some(6);
    }
    mark
}

/// Part de petits que donne l'événement d'apparition `event` de l'entité `identifier` (définitions
/// vanilla de 1.26.60, `.reference/bedrock-samples`) : villageois et zombies-villageois des villages 5 sur
/// 100, chats des villages 1 sur 4. `None` : toujours adulte.
///
/// shortcut: le petit zombie-villageois cavalier (75 sur 10 000, `jockey`) ne cherche pas de monture, à
/// reprendre avec `minecraft:behavior.find_mount`.
/// shortcut: le golem né du village n'est pas rendu, mc-rs n'ayant pas ses groupes de composants, à reprendre avec
/// les comportements du golem.
fn baby_chance(identifier: &str, event: Option<&str>) -> Option<f64> {
    match (identifier, event?) {
        ("minecraft:villager_v2", "minecraft:spawn_from_village") => Some(5.0 / 100.0),
        // `minecraft:entity_spawned` : petit 425 + 75 sur 10 000 (avec ou sans monture).
        ("minecraft:zombie_villager_v2", "from_village") => Some(500.0 / 10_000.0),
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
            "minecraft:evocation_illager",
            "minecraft:piglin",
            "minecraft:piglin_brute",
            "minecraft:hoglin",
            "minecraft:guardian",
            "minecraft:chest_minecart",
        ] {
            assert!(MobKind::parse(identifier).is_some(), "{identifier}");
        }
    }

    /// Villageois d'un village : apparence de 0 à 5, gardée par la sauvegarde (`SkinID`, comme BDS).
    #[test]
    fn village_villager_gets_a_skin() {
        let mob = StructureMob {
            identifier: "minecraft:villager_v2".into(),
            event: Some("minecraft:spawn_from_village".into()),
            position: [0.5, 64.0, 0.5],
            loot: None,
            template: true,
            unique_in_chunk: None,
        };
        let mut seen = [false; 6];
        let mut rng = rand::thread_rng();
        for _ in 0..200 {
            let mut entity =
                MobEntity::spawn(MobKind::parse(&mob.identifier).unwrap(), mob.position);
            apply_spawn_event(&mut entity, &mob, &[], &mut rng);
            let skin = crate::entity_interact::state::meta_int(
                &entity.base,
                crate::entity_interact::state::keys::SKIN_ID,
            )
            .unwrap();
            seen[skin as usize] = true;
            if skin != 0 {
                let back = MobEntity::load_nbt(&entity.save_nbt(0), 0).unwrap();
                let key = crate::entity_interact::state::keys::SKIN_ID;
                assert_eq!(
                    crate::entity_interact::state::meta_int(&back.base, key),
                    Some(skin)
                );
            }
        }
        assert!(seen.iter().all(|s| *s));
    }

    /// Zombie-villageois d'un village abandonné : métier de la liste, apparence de 0 à 5.
    #[test]
    fn abandoned_village_zombie_gets_profession_and_skin() {
        use crate::entity_interact::state::{keys, meta_int};
        let mob = StructureMob {
            identifier: "minecraft:zombie_villager_v2".into(),
            event: Some("from_village".into()),
            position: [0.5, 64.0, 0.5],
            loot: None,
            template: true,
            unique_in_chunk: None,
        };
        let mut rng = rand::thread_rng();
        for _ in 0..50 {
            let mut entity = MobEntity::spawn(MobKind::ZombieVillager, mob.position);
            apply_spawn_event(&mut entity, &mob, &[], &mut rng);
            let variant = meta_int(&entity.base, keys::VARIANT).unwrap();
            assert!(ZOMBIE_VILLAGER_PROFESSIONS.contains(&variant));
            assert!((0..6).contains(&meta_int(&entity.base, keys::SKIN_ID).unwrap()));
        }
    }

    /// Boîte du chunk du test du gardien : bornes comprises, autres types et autres dimensions ignorés.
    #[test]
    fn guardian_box_includes_chunk_borders() {
        let mut mobs = MobEntityManager::new();
        mobs.insert(MobEntity::spawn(MobKind::Guardian, [32.0, 40.0, 20.5]));
        assert!(kind_in_chunk_box(&mobs, 0, MobKind::Guardian, (1, 1)));
        assert!(kind_in_chunk_box(&mobs, 0, MobKind::Guardian, (2, 1)));
        assert!(!kind_in_chunk_box(&mobs, 0, MobKind::Guardian, (3, 1)));
        assert!(!kind_in_chunk_box(&mobs, 0, MobKind::Guardian, (1, 2)));
        assert!(!kind_in_chunk_box(&mobs, 1, MobKind::Guardian, (1, 1)));
        assert!(!kind_in_chunk_box(&mobs, 0, MobKind::ElderGuardian, (1, 1)));
    }

    /// Wagonnet des mines : coffre vide et table gardée par la sauvegarde, contenu tiré à l'ouverture.
    #[test]
    fn minecart_loot_waits_for_opening() {
        use crate::entity_interact::entity_inventory::unpack_loot;
        let loot = crate::block_entities::PendingLoot {
            table: "loot_tables/chests/abandoned_mineshaft.json".into(),
            seed: 347_550_791,
        };
        let mut cart = MobEntity::spawn(MobKind::ChestMinecart, [0.5, 10.0, 0.5]);
        cart.state.chest_items = vec![
            mc_rs_proto::packets::player::ItemStack::AIR;
            crate::entity_interact::entity_inventory::ENTITY_CHEST_SLOTS
        ];
        cart.state.loot = Some(loot.clone());
        let mut back = MobEntity::load_nbt(&cart.save_nbt(0), 0).unwrap();
        assert_eq!(back.state.loot, Some(loot));
        assert!(back.state.chest_items.iter().all(|i| i.is_air()));
        unpack_loot(&mut back);
        assert_eq!(back.state.loot, None);
        assert!(back.state.chest_items.iter().any(|i| !i.is_air()));
        let again = MobEntity::load_nbt(&back.save_nbt(0), 0).unwrap();
        assert_eq!(again.state.loot, None);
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

    #[test]
    fn villager_biome_types_follow_the_definition() {
        let tags = |list: &[&str]| list.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        assert_eq!(villager_biome_type(&tags(&["plains", "overworld"])), None);
        assert_eq!(
            villager_biome_type(&tags(&["desert", "overworld"])),
            Some(1)
        );
        assert_eq!(villager_biome_type(&tags(&["savanna"])), Some(3));
        // Taïga enneigée : froide, donc des neiges et non de la taïga.
        assert_eq!(villager_biome_type(&tags(&["taiga", "cold"])), Some(4));
        assert_eq!(villager_biome_type(&tags(&["taiga"])), Some(6));
        assert_eq!(villager_biome_type(&tags(&["cold", "ocean"])), None);
    }
}

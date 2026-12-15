//! Ruche et nid d'abeilles : abeilles gardées à l'intérieur, sortie et miel, relevés sur BDS 1.26.70.3
//! (`bee-pol-bds`, 18-MOB-AI).
//!
//! Le block entity `Beehive` garde ses abeilles au format de BDS, tag `Occupants` : `ActorIdentifier`,
//! `SaveData` (NBT de l'acteur) et `TicksLeftToStay`. Une abeille qui rapporte du nectar porte `+has_nectar` dans
//! les `definitions` de sa `SaveData`, comme le groupe de composants du même nom chez BDS.

use mc_rs_nbt::{NbtCompound, NbtTag};

use crate::ai::PlayerSnapshot;
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::mob_entities::{MobEntity, MobEntityManager};
use crate::world::chunk_cache::ChunkCache;

/// Abeilles dans une ruche, au plus.
const MAX_OCCUPANTS: usize = 3;
/// Séjour dans la ruche, en ticks de jeu : relevé 121,3 s pour une abeille qui rapporte du nectar ; 600 sans
/// nectar, comme Java (`BeehiveBlockEntity`) : relevé `shelter-bds`, une abeille rentrée pour la nuit ressort
/// 31,96 s après son entrée quand le jour est déjà revenu.
const STAY_WITH_NECTAR: i32 = 2400;
const STAY_WITHOUT_NECTAR: i32 = 600;
/// Niveau de miel maximal (`honey_level`).
const MAX_HONEY: i32 = 5;
const NECTAR_DEFINITION: &str = "+has_nectar";

fn occupants(be: &BlockEntity) -> Vec<NbtTag> {
    match be.extra_nbt.get("Occupants") {
        Some(NbtTag::List(list)) => list.clone(),
        _ => Vec::new(),
    }
}

fn store(be: &mut BlockEntity, list: Vec<NbtTag>) {
    be.extra_nbt.insert("Occupants".into(), NbtTag::List(list));
    be.extra_nbt
        .insert("ShouldSpawnBees".into(), NbtTag::Byte(0));
}

/// Fait entrer l'abeille `bee` (NBT d'acteur) dans la ruche `hive`. `false` si le bloc n'est plus une ruche ou si
/// elle est pleine : l'abeille reste dehors.
pub fn enter(cache: &mut ChunkCache, hive: [i32; 3], mut bee: NbtCompound, nectar: bool) -> bool {
    if !crate::ai::bee::is_hive(cache, hive) {
        return false;
    }
    let mut be = cache
        .block_entity(hive)
        .filter(|be| be.kind == BlockEntityKind::Beehive)
        .cloned()
        .unwrap_or_else(|| BlockEntity::new(BlockEntityKind::Beehive, hive));
    let mut list = occupants(&be);
    if list.len() >= MAX_OCCUPANTS {
        return false;
    }
    if nectar {
        let mut definitions = match bee.remove("definitions") {
            Some(NbtTag::List(list)) => list,
            _ => Vec::new(),
        };
        definitions.push(NbtTag::String(NECTAR_DEFINITION.into()));
        bee.insert("definitions".into(), NbtTag::List(definitions));
    }
    let mut occupant = NbtCompound::new();
    occupant.insert(
        "ActorIdentifier".into(),
        NbtTag::String("minecraft:bee<>".into()),
    );
    occupant.insert("SaveData".into(), NbtTag::Compound(bee));
    occupant.insert(
        "TicksLeftToStay".into(),
        NbtTag::Int(if nectar {
            STAY_WITH_NECTAR
        } else {
            STAY_WITHOUT_NECTAR
        }),
    );
    list.push(NbtTag::Compound(occupant));
    store(&mut be, list);
    cache.set_block_entity(be);
    true
}

/// Chunks autour des joueurs, où les ruches vivent.
fn hive_chunks(cache: &ChunkCache, players: &[PlayerSnapshot]) -> Vec<(i32, i32)> {
    let centers: Vec<(i32, i32)> = players
        .iter()
        .map(|player| {
            (
                (player.position[0].floor() as i32) >> 4,
                (player.position[2].floor() as i32) >> 4,
            )
        })
        .collect();
    crate::block::redstone::ticking_chunks(cache, &centers)
}

/// `block_sensor` des abeilles : les ruches connues (block entity autour des joueurs, maison d'une abeille) sont
/// suivies avec leur orientation. Une ruche qui n'est plus là libère ses abeilles devant sa case, en alerte
/// (`exited_disturbed_hive`, sans nectar), et alerte les abeilles à moins de 16 blocs (`hive_destroyed`). Relevé
/// `break-bds` : l'abeille sort 0,03 s après la casse, prend le joueur pour cible 0,16 s plus tard, celle du dehors
/// 0,23 s après la casse.
// shortcut: une ruche cassée au Toucher de soie libère aussi ses abeilles (BDS les garde dans l'objet) : le cassage ne
// dit pas à `mob_beehive` avec quel outil ; à reprendre quand la casse des ruches passera par leur tuile.
pub fn watch(mobs: &mut MobEntityManager, cache: &mut ChunkCache, players: &[PlayerSnapshot]) {
    let dimension = cache.dimension();
    let chunks = hive_chunks(cache, players);
    let mut positions = cache.block_entity_positions(&chunks, &[BlockEntityKind::Beehive]);
    positions.extend(mobs.bee_homes(dimension));
    positions.extend(
        mobs.hives
            .keys()
            .filter(|(watched, _)| *watched == dimension)
            .map(|(_, hive)| *hive),
    );
    positions.sort_unstable();
    positions.dedup();
    for hive in positions {
        let Some(block) = cache.peek_block(hive[0], hive[1], hive[2]) else {
            continue;
        };
        if crate::ai::bee::is_hive(cache, hive) {
            let direction = crate::block::state::get_int(block, "direction").unwrap_or(0);
            mobs.hives.insert((dimension, hive), direction);
            continue;
        }
        let direction = mobs.hives.remove(&(dimension, hive));
        let tile = cache
            .block_entity(hive)
            .filter(|be| be.kind == BlockEntityKind::Beehive)
            .cloned();
        if let Some(be) = &tile {
            cache.remove_block_entity(hive);
            let exit = direction.map_or(hive.map(|axis| axis as f32 + 0.5), |direction| {
                crate::ai::bee::hive_exit(hive, direction)
            });
            for tag in occupants(be) {
                let NbtTag::Compound(mut occupant) = tag else {
                    continue;
                };
                let Some(NbtTag::Compound(mut save)) = occupant.remove("SaveData") else {
                    continue;
                };
                take_nectar(&mut save);
                let Some(mut bee) = MobEntity::load_nbt(&save, dimension) else {
                    continue;
                };
                bee.base.position = exit;
                bee.base.velocity = [0.0; 3];
                mobs.release_bee(bee, None);
            }
        }
        // Une maison qui n'a jamais été vue comme ruche (sauvegarde incohérente) est seulement oubliée.
        mobs.alarm_bees(dimension, hive, direction.is_some() || tile.is_some());
    }
}

/// Un tick de jeu des ruches des chunks autour des joueurs : le séjour des abeilles décompte, et celles dont le
/// séjour est fini sortent le jour sans pluie par la case devant la ruche, libre. Une abeille qui rapportait du
/// nectar monte le miel d'un niveau, dans le même tick que sa sortie (relevé : UpdateBlock et AddActor ensemble).
/// Relevé `shelter-bds` : une abeille rentrée sous la pluie ne ressort pas avant la fin de la pluie.
pub fn release(
    mobs: &mut MobEntityManager,
    cache: &mut ChunkCache,
    players: &[PlayerSnapshot],
    is_day: bool,
    block_changes: &mut Vec<([i32; 3], u32)>,
) {
    let chunks = hive_chunks(cache, players);
    let raining = cache.block_updates.rules.raining;
    for hive in cache.block_entity_positions(&chunks, &[BlockEntityKind::Beehive]) {
        let Some(mut be) = cache.block_entity(hive).cloned() else {
            continue;
        };
        let list = occupants(&be);
        if list.is_empty() {
            continue;
        }
        let Some(block) = cache.peek_block(hive[0], hive[1], hive[2]) else {
            continue;
        };
        let direction = crate::block::state::get_int(block, "direction").unwrap_or(0);
        let exit = crate::ai::bee::hive_exit(hive, direction);
        let exit_free = cache
            .peek_block(
                exit[0].floor() as i32,
                exit[1].floor() as i32,
                exit[2].floor() as i32,
            )
            .is_some_and(|id| crate::projectile::ray::collision_boxes(id).is_empty());
        let mut kept = Vec::new();
        let mut honey = 0;
        for tag in list {
            let NbtTag::Compound(mut occupant) = tag else {
                continue;
            };
            let left = match occupant.get("TicksLeftToStay") {
                Some(NbtTag::Int(left)) => *left - 1,
                _ => 0,
            };
            occupant.insert("TicksLeftToStay".into(), NbtTag::Int(left.max(0)));
            if left > 0 || !is_day || raining || !exit_free {
                kept.push(NbtTag::Compound(occupant));
                continue;
            }
            let Some(NbtTag::Compound(mut save)) = occupant.remove("SaveData") else {
                continue;
            };
            let nectar = take_nectar(&mut save);
            let Some(mut bee) = MobEntity::load_nbt(&save, cache.dimension()) else {
                continue;
            };
            bee.base.position = exit;
            bee.base.velocity = [0.0; 3];
            mobs.release_bee(bee, Some(hive));
            honey += i32::from(nectar);
        }
        if honey > 0 {
            let level = crate::block::state::get_int(block, "honey_level").unwrap_or(0);
            if let Some(next) =
                crate::block::state::with_int(block, "honey_level", (level + honey).min(MAX_HONEY))
            {
                block_changes.push((hive, next));
            }
        }
        store(&mut be, kept);
        cache.set_block_entity(be);
    }
}

/// Retire `+has_nectar` des définitions sauvegardées ; `true` si l'abeille en portait.
fn take_nectar(save: &mut NbtCompound) -> bool {
    let Some(NbtTag::List(definitions)) = save.get_mut("definitions") else {
        return false;
    };
    let before = definitions.len();
    definitions.retain(|tag| !matches!(tag, NbtTag::String(name) if name == NECTAR_DEFINITION));
    definitions.len() != before
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mob_entities::MobKind;
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn bee_with_nectar_stays_two_minutes_then_makes_honey() {
        let dir = std::env::temp_dir().join(format!("mc-rs-beehive-{}", std::process::id()));
        let mut cache = ChunkCache::new(&dir, 1, "flat");
        let hive = [10, -60, 0];
        let state = crate::block::state::default_state("minecraft:beehive")
            .and_then(|id| crate::block::state::with_int(id, "direction", 1))
            .expect("Ruche");
        cache.set_block(hive[0], hive[1], hive[2], state);
        cache.set_block(9, -60, 0, BLOCKS.air);
        let mut mobs = MobEntityManager::new();
        let bee = MobEntity::spawn(MobKind::Bee, [10.5, -59.5, 1.5]);
        assert!(enter(&mut cache, hive, bee.save_nbt(1), true));
        let players = [PlayerSnapshot {
            runtime_id: 1,
            position: [0.5, -60.0, 0.5],
            gamemode: 1,
            alive: true,
            held_item: 0,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
        }];
        let mut changes = Vec::new();
        for _ in 0..STAY_WITH_NECTAR - 1 {
            release(&mut mobs, &mut cache, &players, true, &mut changes);
        }
        assert_eq!(mobs.count(), 0);
        release(&mut mobs, &mut cache, &players, true, &mut changes);
        assert_eq!(mobs.count(), 1);
        let (_, honey) = changes[0];
        assert_eq!(crate::block::state::get_int(honey, "honey_level"), Some(1));
        assert!(occupants(cache.block_entity(hive).expect("Ruche")).is_empty());
        drop(cache);
        std::fs::remove_dir_all(dir).expect("Dossier de test supprimé");
    }
    #[test]
    fn broken_hive_releases_its_bees_without_home_or_nectar() {
        let dir = std::env::temp_dir().join(format!("mc-rs-beehive-broken-{}", std::process::id()));
        let mut cache = ChunkCache::new(&dir, 1, "flat");
        let hive = [10, -60, 0];
        let state = crate::block::state::default_state("minecraft:beehive")
            .and_then(|id| crate::block::state::with_int(id, "direction", 1))
            .expect("Ruche");
        cache.set_block(hive[0], hive[1], hive[2], state);
        let mut mobs = MobEntityManager::new();
        let mut bee = MobEntity::spawn(MobKind::Bee, [10.5, -59.5, 1.5]);
        bee.state.hive = Some(hive);
        // La ruche est sauvegardée avec l'abeille (`HomePos`).
        let save = bee.save_nbt(1);
        let reloaded = MobEntity::load_nbt(&save, 0).expect("Abeille relue");
        assert_eq!(reloaded.state.hive, Some(hive));
        assert!(enter(&mut cache, hive, save, true));
        let players = [PlayerSnapshot {
            runtime_id: 1,
            position: [0.5, -60.0, 0.5],
            gamemode: 0,
            alive: true,
            held_item: 0,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
        }];
        watch(&mut mobs, &mut cache, &players);
        assert_eq!(mobs.count(), 0);
        cache.set_block(hive[0], hive[1], hive[2], BLOCKS.air);
        watch(&mut mobs, &mut cache, &players);
        let released = mobs.all().next().expect("Abeille libérée");
        assert_eq!(released.base.position, [9.5, -59.5, 0.5]);
        assert_eq!(released.state.hive, None);
        assert!(cache.block_entity(hive).is_none());
        drop(cache);
        std::fs::remove_dir_all(dir).expect("Dossier de test supprimé");
    }
}

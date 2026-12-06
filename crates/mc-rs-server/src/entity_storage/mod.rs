//! Sauvegarde des entités avec le monde, au format de BDS 1.26.66.1 (clés dans `keys.rs`).
//!
//! Relevé sur des sauvegardes de BDS (`level-type=FLAT`, entités invoquées, mobs apparus la nuit puis
//! quittés à 2 000 blocs) : un chunk déchargé garde tous ses acteurs, mobs persistants ou non, objets au
//! sol, orbes d'XP, flèches plantées, bateaux, wagonnets, porte-armure et peintures. Un mob du spawner
//! naturel n'a pas `Persistent` mais `NaturalSpawn` : il pourra disparaître une fois relu, loin des joueurs.
//!
//! mc-rs garde ses chunks en mémoire : les entités sont écrites à chaque sauvegarde automatique et à l'arrêt,
//! chacune dans le chunk de ses pieds, et relues quand leur chunk est chargé. Une entité relue reçoit un
//! identifiant de la session, donc une nouvelle clé ; l'ancienne est effacée à la sauvegarde suivante.
//! L'`ActorIndex` de la base suit les clés que la session a écrites ou reprises ; celles qu'elle ne connaît
//! pas (type d'acteur absent de mc-rs, chunk pas encore relu) restent telles quelles dans la liste du chunk.
//!
//! shortcut: les orbes d'XP, flèches, TNT et blocs qui tombent ne sont pas écrits par mc-rs (une sauvegarde
//! de BDS les garde intacts sur le disque) ; à faire quand une orbe relue pourra être montrée aux joueurs qui
//! arrivent (pas de balayage de visibilité pour elles).
//! shortcut: passagers et montures ne sont pas liés après relecture (`LinksTag` de BDS), à faire avec les
//! jockeys.
//! shortcut: les entités d'un monde d'avant 1.18.30 (clé `2` du chunk, NBT bout à bout) ne sont pas lues ;
//! mc-rs ne lit pas non plus le terrain de ces mondes.

pub mod keys;
pub mod nbt;
mod objects;

use std::collections::{HashMap, HashSet};

use mc_rs_nbt::{NbtCompound, NbtRoot};
use tracing::{debug, info, warn};

use keys::{ActorKey, ChunkPos};

use crate::item_entities::ItemEntityManager;
use crate::mob_entities::{MobEntity, MobEntityManager};
use crate::passive_entities::PassiveEntityManager;
use crate::world::chunk_cache::ChunkCache;
use crate::world::storage::WorldStorage;
use crate::world::worlds::Worlds;

/// Acteur lu sur le disque, en attente d'être remis dans le monde.
#[derive(Clone, Debug)]
pub struct StoredActor {
    pub key: ActorKey,
    pub chunk: ChunkPos,
    pub nbt: NbtCompound,
}

/// Clés d'acteurs de la base que cette session gère.
#[derive(Debug, Default)]
pub struct ActorIndex {
    /// Démarrage du monde, partie haute des clés écrites par cette session.
    world_start: u32,
    /// Clés écrites par cette session, avec leur chunk et le NBT écrit (pour ne pas réécrire un acteur qui
    /// n'a pas changé ; l'ordre des champs d'un `NbtCompound` change d'un encodage à l'autre, pas son contenu).
    written: HashMap<ActorKey, (ChunkPos, NbtCompound)>,
    /// Clés relues et remises dans le monde sous une nouvelle clé : effacées à la prochaine sauvegarde.
    taken: HashMap<ActorKey, ChunkPos>,
    /// Dernière liste `digp` connue de chaque chunk lu ou écrit.
    digests: HashMap<ChunkPos, Vec<ActorKey>>,
}

impl ActorIndex {
    pub fn new(world_start: u32) -> Self {
        Self {
            world_start,
            ..Self::default()
        }
    }

    pub fn world_start(&self) -> u32 {
        self.world_start
    }
}

fn chunk_of(dimension: i32, feet: [f32; 3]) -> ChunkPos {
    (
        dimension,
        (feet[0].floor() as i32) >> 4,
        (feet[2].floor() as i32) >> 4,
    )
}

fn parse_actor(bytes: &[u8]) -> Option<NbtCompound> {
    let mut buf = bytes;
    mc_rs_nbt::read_nbt_le(&mut buf).ok().map(|r| r.compound)
}

/// Acteurs du chunk `(dim, cx, cz)` dans la base.
pub fn read_chunk(storage: &mut WorldStorage, dim: i32, cx: i32, cz: i32) -> Vec<StoredActor> {
    let chunk = (dim, cx, cz);
    let Some((list, actors)) = read_actors(storage.db_mut(), chunk) else {
        return Vec::new();
    };
    storage.actors.digests.insert(chunk, list);
    actors
}

/// Liste `digp` du chunk et ses acteurs lisibles ; `None` si le chunk n'a pas de liste.
pub fn read_actors(
    db: &mut rusty_leveldb::DB,
    chunk: ChunkPos,
) -> Option<(Vec<ActorKey>, Vec<StoredActor>)> {
    let list = keys::parse_digest(&db.get(&keys::digest_key(chunk))?);
    let mut actors = Vec::with_capacity(list.len());
    for key in &list {
        match db
            .get(&keys::actor_key(key))
            .as_deref()
            .and_then(parse_actor)
        {
            Some(nbt) => actors.push(StoredActor {
                key: *key,
                chunk,
                nbt,
            }),
            None => warn!("acteur {key:02x?} du chunk {chunk:?} illisible, laissé sur le disque"),
        }
    }
    Some((list, actors))
}

/// Remet dans le monde les acteurs des chunks que le cache `cache` vient de charger. Une clé que la session a
/// écrite appartient à une entité déjà en mémoire (ou morte depuis) : elle n'est pas relue.
pub fn spawn_loaded(
    cache: &mut ChunkCache,
    mobs: &mut MobEntityManager,
    items: &mut ItemEntityManager,
    passive: &mut PassiveEntityManager,
) {
    let actors = cache.take_stored_actors();
    if actors.is_empty() {
        return;
    }
    let Some(storage) = cache.storage() else {
        return;
    };
    let Ok(mut storage) = storage.lock() else {
        return;
    };
    let index = &mut storage.actors;
    let mut spawned = 0;
    for actor in actors {
        if index.written.contains_key(&actor.key) || index.taken.contains_key(&actor.key) {
            continue;
        }
        let dimension = actor.chunk.0;
        let identifier = nbt::string(&actor.nbt, "identifier").unwrap_or_default();
        let done = match identifier {
            "minecraft:item" => objects::load_item(&actor.nbt, dimension, items),
            "minecraft:painting" => match objects::load_painting(&actor.nbt, dimension) {
                Some(p) => {
                    passive.paintings.by_id.insert(p.runtime_id, p);
                    true
                }
                None => false,
            },
            _ => match MobEntity::load_nbt(&actor.nbt, dimension) {
                Some(mob) => {
                    mobs.insert(mob);
                    true
                }
                None => false,
            },
        };
        if done {
            index.taken.insert(actor.key, actor.chunk);
            spawned += 1;
        } else {
            debug!("acteur {identifier} gardé sur le disque sans être relu");
        }
    }
    if spawned > 0 {
        debug!(
            "{spawned} entités relues dans la dimension {}",
            cache.dimension()
        );
    }
}

/// Sauvegarde les entités de toutes les dimensions (sauvegarde automatique et arrêt du serveur). Le NBT est
/// fait ici ; l'écriture passe par le thread d'écriture des chunks, après les chunks déjà en file, et n'est
/// attendue que si `wait`.
pub fn save_all(
    worlds: &Worlds,
    mobs: &MobEntityManager,
    items: &ItemEntityManager,
    passive: &PassiveEntityManager,
    wait: bool,
) {
    let Some((storage, start)) = worlds
        .overworld()
        .lock()
        .ok()
        .and_then(|c| Some((c.storage()?, c.actor_world_start())))
    else {
        return;
    };
    let mut live: Vec<(ChunkPos, ActorKey, NbtCompound)> = Vec::new();
    for mob in mobs.all().filter(|m| m.saved_with_world()) {
        let chunk = chunk_of(mob.base.dimension, mob.base.position);
        let key = keys::storage_key(start, mob.base.entity_unique_id);
        live.push((chunk, key, mob.save_nbt(start)));
    }
    for item in items.all() {
        if let Some(c) = objects::item_nbt(item, start) {
            let key = keys::storage_key(start, item.entity_unique_id);
            live.push((chunk_of(item.dimension, item.position), key, c));
        }
    }
    for painting in passive.paintings.by_id.values() {
        let chunk = chunk_of(painting.dimension, painting.block.map(|v| v as f32));
        let key = keys::storage_key(start, painting.unique_id);
        live.push((chunk, key, objects::painting_nbt(painting, start)));
    }
    let job = Box::new(move || {
        let Ok(mut storage) = storage.lock() else {
            warn!("LevelDB empoisonnée : entités non sauvegardées");
            return;
        };
        let written = write(&mut storage, live);
        if written > 0 {
            info!("{written} entités sauvegardées");
        }
    });
    if let Ok(cache) = worlds.overworld().lock() {
        cache.run_on_saver(job, wait);
    }
}

/// Écrit les acteurs `live` et met à jour les listes des chunks touchés, en une écriture. Renvoie le nombre
/// d'acteurs réécrits.
fn write(storage: &mut WorldStorage, live: Vec<(ChunkPos, ActorKey, NbtCompound)>) -> usize {
    let mut batch = rusty_leveldb::WriteBatch::default();
    let index = std::mem::take(&mut storage.actors);
    let ActorIndex {
        world_start,
        written: old_written,
        taken,
        mut digests,
    } = index;
    let mut written = HashMap::with_capacity(live.len());
    let mut by_chunk: HashMap<ChunkPos, Vec<ActorKey>> = HashMap::new();
    let mut rewritten = 0;
    for (chunk, key, c) in live {
        let unchanged = old_written
            .get(&key)
            .is_some_and(|(old_chunk, old)| *old_chunk == chunk && *old == c);
        if !unchanged {
            let mut bytes = Vec::new();
            let root = NbtRoot::new("", c);
            mc_rs_nbt::write_nbt_le(&mut bytes, &root);
            batch.put(&keys::actor_key(&key), &bytes);
            rewritten += 1;
            written.insert(key, (chunk, root.compound));
        } else {
            written.insert(key, (chunk, c));
        }
        by_chunk.entry(chunk).or_default().push(key);
    }
    let mut touched: HashSet<ChunkPos> = by_chunk.keys().copied().collect();
    let mut managed: HashSet<ActorKey> = written.keys().copied().collect();
    for (key, (chunk, _)) in &old_written {
        touched.insert(*chunk);
        managed.insert(*key);
        if !written.contains_key(key) {
            batch.delete(&keys::actor_key(key));
        }
    }
    for (key, chunk) in &taken {
        touched.insert(*chunk);
        managed.insert(*key);
        if !written.contains_key(key) {
            batch.delete(&keys::actor_key(key));
        }
    }
    let db = storage.db_mut();
    for chunk in touched {
        let disk = match digests.get(&chunk) {
            Some(list) => list.clone(),
            None => db
                .get(&keys::digest_key(chunk))
                .map(|d| keys::parse_digest(&d))
                .unwrap_or_default(),
        };
        let mut list: Vec<ActorKey> = disk
            .iter()
            .filter(|k| !managed.contains(*k))
            .copied()
            .collect();
        list.extend(by_chunk.remove(&chunk).unwrap_or_default());
        if list != disk || !digests.contains_key(&chunk) {
            batch.put(&keys::digest_key(chunk), &list.concat());
        }
        digests.insert(chunk, list);
    }
    if let Err(e) = db.write(batch, false) {
        warn!("Sauvegarde des entités impossible : {e:?}");
    }
    storage.actors = ActorIndex {
        world_start,
        written,
        taken: HashMap::new(),
        digests,
    };
    storage.flush();
    rewritten
}

#[cfg(test)]
mod tests;

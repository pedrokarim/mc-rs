//! Sauvegarde des entités avec le monde, au format de BDS 1.26.66.1 (clés dans `keys.rs`).
//!
//! Relevé sur des sauvegardes de BDS (`level-type=FLAT`, entités invoquées, mobs apparus la nuit puis
//! quittés à 2 000 blocs) : un chunk déchargé garde tous ses acteurs, mobs persistants ou non, objets au
//! sol, orbes d'XP, flèches plantées, bateaux, wagonnets, porte-armure et peintures. Un mob du spawner
//! naturel n'a pas `Persistent` mais `NaturalSpawn` : il pourra disparaître une fois relu, loin des joueurs.
//!
//! Les entités sont écrites à chaque sauvegarde automatique et à l'arrêt, chacune dans le chunk de ses pieds, et
//! relues quand leur chunk est chargé. Celles d'un chunk que mc-rs décharge sont écrites et retirées du monde
//! avec lui (`unload_chunks`). Une entité relue reçoit un
//! identifiant de la session, donc une nouvelle clé ; l'ancienne est effacée à la sauvegarde suivante.
//! L'`ActorIndex` de la base suit les clés que la session a écrites ou reprises ; celles qu'elle ne connaît
//! pas (type d'acteur absent de mc-rs, chunk pas encore relu) restent telles quelles dans la liste du chunk.
//!
//! Orbes d'XP, flèches, TNT amorcée et blocs qui tombent sont écrits et relus aussi (`objects.rs`,
//! `projectile/storage.rs`, `block/entities_storage.rs`).
//! shortcut: une orbe, une TNT ou un bloc qui tombe relu n'est montré qu'aux joueurs déjà là (ces entités n'ont
//! pas de balayage de visibilité) ; à reprendre avec leur visibilité par joueur.
//! Un passager relu remonte sur sa monture (`LinksTag`, `entity_interact::mob_riding`) dès que les deux sont
//! chargés.
//! shortcut: les entités d'un monde d'avant 1.18.30 (clé `2` du chunk, NBT bout à bout) ne sont pas lues ;
//! mc-rs ne lit pas non plus le terrain de ces mondes.

pub mod keys;
pub mod nbt;
mod objects;
pub mod villages;

use std::collections::{HashMap, HashSet};

use mc_rs_nbt::{NbtCompound, NbtRoot};
use tracing::{debug, info, warn};

use keys::{ActorKey, ChunkPos};

use crate::block::entities::{BlockEntities, Broadcast};
use crate::item_entities::ItemEntityManager;
use crate::mob_entities::{MobEntity, MobEntityManager};
use crate::passive_entities::{ExperienceOrbEntity, PassiveEntityManager};
use crate::projectile::{Projectile, ProjectileManager};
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
    /// Mobs relus : identifiant unique de la sauvegarde → identifiant de la session, pour les liens.
    loaded: HashMap<i64, u64>,
    /// `LinksTag` relus dont la monture ou le passager n'est pas encore là : (monture, passager, siège), en
    /// identifiants de la sauvegarde.
    pending_links: Vec<(i64, i64, i32)>,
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

/// Les entités du monde que la sauvegarde écrit et remplit.
pub struct Entities<'a> {
    pub mobs: &'a mut MobEntityManager,
    pub items: &'a mut ItemEntityManager,
    pub passive: &'a mut PassiveEntityManager,
    pub projectiles: &'a mut ProjectileManager,
    pub blocks: &'a mut BlockEntities,
}

/// Entités relues que la boucle doit encore montrer aux joueurs : orbes d'XP (à ajouter et diffuser) et
/// AddActor des TNT et blocs qui tombent. Mobs, objets, peintures et flèches passent par leur propre
/// visibilité.
#[derive(Default)]
pub struct Spawned {
    pub orbs: Vec<ExperienceOrbEntity>,
    pub broadcasts: Vec<Broadcast>,
}

/// Remet dans le monde les acteurs des chunks que le cache `cache` vient de charger. Une clé que la session a
/// écrite appartient à une entité déjà en mémoire (ou morte depuis) : elle n'est pas relue.
pub fn spawn_loaded(cache: &mut ChunkCache, e: &mut Entities) -> Spawned {
    let mut out = Spawned::default();
    let actors = cache.take_stored_actors();
    if actors.is_empty() {
        return out;
    }
    let Some(storage) = cache.storage() else {
        return out;
    };
    let Ok(mut storage) = storage.lock() else {
        return out;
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
            "minecraft:item" => objects::load_item(&actor.nbt, dimension, e.items),
            "minecraft:painting" => match objects::load_painting(&actor.nbt, dimension) {
                Some(p) => {
                    e.passive.paintings.by_id.insert(p.runtime_id, p);
                    true
                }
                None => false,
            },
            "minecraft:xp_orb" => match objects::load_orb(&actor.nbt, dimension) {
                Some(orb) => {
                    out.orbs.push(orb);
                    true
                }
                None => false,
            },
            "minecraft:arrow" => match Projectile::load_arrow(&actor.nbt, dimension) {
                Some(arrow) => {
                    e.projectiles.launch(arrow);
                    true
                }
                None => false,
            },
            "minecraft:tnt" => e
                .blocks
                .load_tnt(&actor.nbt, dimension)
                .map(|b| out.broadcasts.push(b))
                .is_some(),
            "minecraft:falling_block" => e
                .blocks
                .load_falling_block(&actor.nbt, dimension)
                .map(|b| out.broadcasts.push(b))
                .is_some(),
            _ => match MobEntity::load_nbt(&actor.nbt, dimension) {
                Some(mut mob) => {
                    if let Some(saved) = nbt::long(&actor.nbt, "UniqueID") {
                        // Habitant d'un village : il reprend ses points (`villages.rs`).
                        if let Some(villages) = e.mobs.villages.get_mut(&dimension) {
                            villages.restore_dweller(saved, &mut mob);
                        }
                        index.loaded.insert(saved, mob.base.entity_runtime_id);
                        for link in nbt::list(&actor.nbt, "LinksTag") {
                            let mc_rs_nbt::NbtTag::Compound(l) = link else {
                                continue;
                            };
                            if let Some(rider) = nbt::long(l, "entityID") {
                                let seat = nbt::int(l, "linkID").unwrap_or(0);
                                index.pending_links.push((saved, rider, seat));
                            }
                        }
                    }
                    e.mobs.insert(mob);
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
    relink(index, e.mobs);
    if spawned > 0 {
        debug!(
            "{spawned} entités relues dans la dimension {}",
            cache.dimension()
        );
    }
    out
}

/// Remet les passagers relus sur leur monture dès que les deux sont dans le monde, dans l'ordre des sièges.
fn relink(index: &mut ActorIndex, mobs: &mut MobEntityManager) {
    index.pending_links.sort_by_key(|(_, _, seat)| *seat);
    let loaded = &index.loaded;
    index.pending_links.retain(|(vehicle, rider, _)| {
        let (Some(v), Some(r)) = (loaded.get(vehicle), loaded.get(rider)) else {
            return true;
        };
        if crate::entity_interact::mob_riding::mount(mobs, *r, *v).is_none() {
            debug!("passager {rider} refusé par sa monture {vehicle} à la relecture");
        }
        false
    });
}

/// Sauvegarde les entités de toutes les dimensions (sauvegarde automatique et arrêt du serveur). Le NBT est
/// fait ici ; l'écriture passe par le thread d'écriture des chunks, après les chunks déjà en file, et n'est
/// attendue que si `wait`.
pub fn save_all(worlds: &Worlds, e: &Entities, wait: bool) {
    let Some((storage, start)) = worlds
        .overworld()
        .lock()
        .ok()
        .and_then(|c| Some((c.storage()?, c.actor_world_start())))
    else {
        return;
    };
    let mut live: Vec<(ChunkPos, ActorKey, NbtCompound)> = Vec::new();
    for mob in e.mobs.all().filter(|m| m.saved_with_world()) {
        let chunk = chunk_of(mob.base.dimension, mob.base.position);
        let key = keys::storage_key(start, mob.base.entity_unique_id);
        live.push((chunk, key, mob.save_nbt(start)));
    }
    for item in e.items.all() {
        if let Some(c) = objects::item_nbt(item, start) {
            let key = keys::storage_key(start, item.entity_unique_id);
            live.push((chunk_of(item.dimension, item.position), key, c));
        }
    }
    for painting in e.passive.paintings.by_id.values() {
        let chunk = chunk_of(painting.dimension, painting.block.map(|v| v as f32));
        let key = keys::storage_key(start, painting.unique_id);
        live.push((chunk, key, objects::painting_nbt(painting, start)));
    }
    for orb in e.passive.xp_orbs.values() {
        let key = keys::storage_key(start, orb.entity_unique_id);
        let chunk = chunk_of(orb.dimension, orb.position);
        live.push((chunk, key, objects::orb_nbt(orb, start)));
    }
    let others = e
        .projectiles
        .saved_arrows(start)
        .into_iter()
        .chain(e.blocks.saved(start));
    for (dimension, feet, unique, c) in others {
        live.push((
            chunk_of(dimension, feet),
            keys::storage_key(start, unique),
            c,
        ));
    }
    let villages = villages::records(e.mobs, |unique| keys::qualified_id(start, unique));
    let maps = crate::map::records();
    let job = Box::new(move || {
        let Ok(mut storage) = storage.lock() else {
            warn!("LevelDB empoisonnée : entités non sauvegardées");
            return;
        };
        villages::write(&mut storage, villages);
        crate::map::write(&mut storage, maps);
        let written = write(&mut storage, live);
        if written > 0 {
            info!("{written} entités sauvegardées");
        }
    });
    if let Ok(cache) = worlds.overworld().lock() {
        cache.run_on_saver(job, wait);
    }
}

/// Objet au sol que la sauvegarde écrit (un objet sans NBT connu reste en mémoire avec son chunk).
pub fn item_saved_with_world(item: &crate::item_entities::ItemEntity) -> bool {
    objects::item_nbt(item, 0).is_some()
}

/// Retire du monde les entités des chunks `chunks`, que le cache vient de décharger, et les écrit sur le disque :
/// BDS garde tous les acteurs d'un chunk déchargé (voir l'en-tête). Leurs clés ne sont plus suivies par la
/// session : la sauvegarde suivante, qui ne les voit plus en mémoire, les laisse sur le disque, et elles sont
/// relues avec leur chunk. Ces chunks ne sont pas rechargés avant la fin de l'écriture
/// ([`ChunkCache::hold_until_written`]). Les entités que mc-rs n'écrit pas, et la TNT amorcée et les blocs qui
/// tombent (quelques secondes de vie), gardent leur chunk chargé (`chunks_in_use` de `entity_visibility.rs`). Renvoie les
/// identifiants uniques des entités retirées.
pub fn unload_chunks(
    cache: &mut ChunkCache,
    chunks: &HashSet<(i32, i32)>,
    e: &mut Entities,
) -> Vec<i64> {
    let dimension = cache.dimension();
    let start = cache.actor_world_start();
    let inside = |(dim, cx, cz): ChunkPos| dim == dimension && chunks.contains(&(cx, cz));
    let painting_chunk =
        |p: &crate::painting::Painting| chunk_of(p.dimension, p.block.map(|v| v as f32));
    let mut gone: Vec<(ChunkPos, ActorKey, NbtCompound)> = Vec::new();
    let mut removed = Vec::new();
    let mut push = |chunk: ChunkPos, unique: i64, c: NbtCompound| {
        gone.push((chunk, keys::storage_key(start, unique), c));
        removed.push(unique);
    };

    let leaving: Vec<u64> = e
        .mobs
        .all()
        .filter(|m| m.saved_with_world() && inside(chunk_of(m.base.dimension, m.base.position)))
        .map(|m| m.base.entity_runtime_id)
        .collect();
    for id in leaving {
        let Some(mob) = e.mobs.remove(id) else {
            continue;
        };
        let chunk = chunk_of(mob.base.dimension, mob.base.position);
        // Un habitant qui part avec son chunk garde ses points jusqu'à son retour.
        if let Some(villages) = e.mobs.villages.get_mut(&mob.base.dimension) {
            villages.stash_dweller(keys::qualified_id(start, mob.base.entity_unique_id), &mob);
        }
        push(chunk, mob.base.entity_unique_id, mob.save_nbt(start));
    }
    let leaving: Vec<(u64, NbtCompound)> = e
        .items
        .all()
        .filter(|i| inside(chunk_of(i.dimension, i.position)))
        .filter_map(|i| Some((i.entity_runtime_id, objects::item_nbt(i, start)?)))
        .collect();
    for (id, c) in leaving {
        if let Some(item) = e.items.remove(id) {
            push(
                chunk_of(item.dimension, item.position),
                item.entity_unique_id,
                c,
            );
        }
    }
    let leaving: Vec<u64> = e
        .passive
        .paintings
        .by_id
        .values()
        .filter(|p| inside(painting_chunk(p)))
        .map(|p| p.runtime_id)
        .collect();
    for painting in leaving
        .into_iter()
        .filter_map(|id| e.passive.paintings.by_id.remove(&id))
    {
        let c = objects::painting_nbt(&painting, start);
        push(painting_chunk(&painting), painting.unique_id, c);
    }
    let leaving: Vec<u64> = e
        .passive
        .xp_orbs
        .values()
        .filter(|o| inside(chunk_of(o.dimension, o.position)))
        .map(|o| o.entity_runtime_id)
        .collect();
    for orb in leaving
        .into_iter()
        .filter_map(|id| e.passive.xp_orbs.remove(&id))
    {
        let c = objects::orb_nbt(&orb, start);
        push(
            chunk_of(orb.dimension, orb.position),
            orb.entity_unique_id,
            c,
        );
    }
    let arrows = e
        .projectiles
        .take_saved_arrows(start, |dim, feet| inside(chunk_of(dim, feet)));
    for (dim, feet, unique, c) in arrows {
        push(chunk_of(dim, feet), unique, c);
    }

    if gone.is_empty() {
        return removed;
    }
    let Some(storage) = cache.storage() else {
        return removed;
    };
    let held: Vec<(i32, i32)> = gone.iter().map(|((_, cx, cz), _, _)| (*cx, *cz)).collect();
    let written = cache.hold_until_written(&held);
    let count = gone.len();
    cache.run_on_saver(
        Box::new(move || {
            match storage.lock() {
                Ok(mut storage) => write_unloaded(&mut storage, gone),
                Err(_) => {
                    warn!("LevelDB empoisonnée : {count} entités de chunks déchargés non écrites")
                }
            }
            written();
        }),
        false,
    );
    debug!("{count} entités écrites avec leurs chunks déchargés (dimension {dimension})");
    removed
}

/// Écrit les acteurs `gone` de chunks déchargés et les ajoute aux listes de leurs chunks, en une écriture, puis
/// cesse de suivre leurs clés (`ActorIndex::written`). Une clé écrite plus tôt dans un autre chunk quitte la
/// liste de ce chunk.
fn write_unloaded(storage: &mut WorldStorage, gone: Vec<(ChunkPos, ActorKey, NbtCompound)>) {
    let mut index = std::mem::take(&mut storage.actors);
    let db = storage.db_mut();
    let mut batch = rusty_leveldb::WriteBatch::default();
    let mut touched: HashSet<ChunkPos> = HashSet::new();
    for (chunk, key, c) in gone {
        let mut bytes = Vec::new();
        mc_rs_nbt::write_nbt_le(&mut bytes, &NbtRoot::new("", c));
        batch.put(&keys::actor_key(&key), &bytes);
        let left = index
            .written
            .remove(&key)
            .map(|(old, _)| old)
            .filter(|old| *old != chunk);
        for (pos, here) in [(left, false), (Some(chunk), true)] {
            let Some(pos) = pos else {
                continue;
            };
            let list = index.digests.entry(pos).or_insert_with(|| {
                db.get(&keys::digest_key(pos))
                    .map(|d| keys::parse_digest(&d))
                    .unwrap_or_default()
            });
            list.retain(|k| *k != key);
            if here {
                list.push(key);
            }
            touched.insert(pos);
        }
    }
    for pos in touched {
        if let Some(list) = index.digests.get(&pos) {
            batch.put(&keys::digest_key(pos), &list.concat());
        }
    }
    if let Err(e) = db.write(batch, false) {
        warn!("Écriture des entités de chunks déchargés impossible : {e:?}");
    }
    storage.actors = index;
    storage.flush();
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
        loaded,
        pending_links,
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
        loaded,
        pending_links,
    };
    storage.flush();
    rewritten
}

#[cfg(test)]
mod tests;

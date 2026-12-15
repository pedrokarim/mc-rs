//! Villages sauvegardés avec le monde, sous les clés de BDS 1.26.70.3.
//!
//! Relevé dans la base d'un monde de BDS arrêté par sa console (suite de parité `redemarrage`) : chaque village
//! a ses clés `VILLAGE_<dimension>_<uuid>_` suivies de `INFO` (bornes `X0` à `Z1`), `DWELLERS` (quatre listes
//! `actors`, la première pour les villageois : `ID`, l'`UniqueID` de l'acteur, et `last_saved_pos`), `POI` (pour
//! chaque villageois, `VillagerID` et trois `instances` : lit, cloche, poste, un composé vide pour un point qu'il
//! n'a pas ; `X`, `Y`, `Z`, `Type` 0, 1 ou 2, `Name` « villager » ou le métier) et `PLAYERS`. Seuls les points pris
//! y figurent : BDS oublie les points libres, que les villageois redécouvrent. Il tire un nouvel uuid à chaque
//! relecture.
//!
//! mc-rs écrit ces champs-là et ne lit qu'eux ; les autres champs de BDS (`Tick`, `BDTime`, `Capacity`, `Radius`,
//! `SoundEvent`…) ne sont pas écrits, ni la clé `PLAYERS`, que mc-rs ne tient pas.

use std::collections::{BTreeMap, HashMap};

use mc_rs_nbt::{NbtCompound, NbtRoot, NbtTag};
use rusty_leveldb::LdbIterator;
use tracing::{info, warn};

use super::nbt::{self as n, put};
use crate::entity_interact::villager_life::{
    PoiKind, PoiPoint, SavedDweller, SavedVillage, Villages,
};
use crate::mob_entities::MobEntityManager;
use crate::world::storage::WorldStorage;

const PREFIX: &[u8] = b"VILLAGE_";
const INFO: &str = "INFO";
const DWELLERS: &str = "DWELLERS";
const POI: &str = "POI";

/// Nom de la dimension dans les clés.
// shortcut: seul « Overworld » est relevé sur BDS ; « Nether » et « TheEnd » sont les noms de dimension de BDS,
// à vérifier sur une sauvegarde de BDS avec un village dans ces dimensions.
fn dimension_name(dimension: i32) -> Option<&'static str> {
    match dimension {
        0 => Some("Overworld"),
        1 => Some("Nether"),
        2 => Some("TheEnd"),
        _ => None,
    }
}

fn dimension_of(name: &str) -> Option<i32> {
    (0..3).find(|&d| dimension_name(d) == Some(name))
}

fn key(dimension: &str, uuid: &uuid::Uuid, part: &str) -> Vec<u8> {
    format!("VILLAGE_{dimension}_{uuid}_{part}").into_bytes()
}

/// `(dimension, uuid, partie)` d'une clé de village.
fn parse_key(key: &[u8]) -> Option<(i32, uuid::Uuid, &str)> {
    let rest = std::str::from_utf8(key.strip_prefix(PREFIX)?).ok()?;
    let (dimension, rest) = rest.split_once('_')?;
    let (uuid, part) = rest.split_once('_')?;
    Some((dimension_of(dimension)?, uuid.parse().ok()?, part))
}

fn block_list(pos: [i32; 3]) -> NbtTag {
    NbtTag::List(pos.into_iter().map(NbtTag::Int).collect())
}

fn instance(pos: Option<[i32; 3]>, kind: i32, name: &str) -> NbtTag {
    let mut c = NbtCompound::new();
    if let Some([x, y, z]) = pos {
        put(&mut c, "X", NbtTag::Int(x));
        put(&mut c, "Y", NbtTag::Int(y));
        put(&mut c, "Z", NbtTag::Int(z));
        put(&mut c, "Type", NbtTag::Int(kind));
        put(&mut c, "Name", NbtTag::String(name.to_string()));
    }
    NbtTag::Compound(c)
}

fn encode(c: NbtCompound) -> Vec<u8> {
    let mut bytes = Vec::new();
    mc_rs_nbt::write_nbt_le(&mut bytes, &NbtRoot::new("", c));
    bytes
}

/// Les trois clés d'un village.
fn village_records(dimension: &str, village: &SavedVillage) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut info = NbtCompound::new();
    for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        put(&mut info, &format!("{axis}0"), NbtTag::Int(village.min[i]));
        put(&mut info, &format!("{axis}1"), NbtTag::Int(village.max[i]));
    }
    put(&mut info, "Version", NbtTag::Byte(1));

    let actors = village
        .dwellers
        .iter()
        .map(|dweller| {
            let mut c = NbtCompound::new();
            put(&mut c, "ID", NbtTag::Long(dweller.id));
            put(&mut c, "last_saved_pos", block_list(dweller.feet));
            NbtTag::Compound(c)
        })
        .collect();
    let mut lists: Vec<NbtTag> = vec![NbtTag::List(actors)];
    lists.extend((0..3).map(|_| NbtTag::List(Vec::new())));
    let dwellers = NbtCompound::from([(
        "Dwellers".to_string(),
        NbtTag::List(
            lists
                .into_iter()
                .map(|list| NbtTag::Compound(NbtCompound::from([("actors".to_string(), list)])))
                .collect(),
        ),
    )]);

    let poi = village
        .dwellers
        .iter()
        .map(|dweller| {
            let work = dweller.work.and_then(|point| match point.kind {
                PoiKind::Work(job) => Some((point.pos, job)),
                _ => None,
            });
            let job_name = work
                .and_then(|(_, job)| crate::mob_entities::storage::profession_name(job))
                .unwrap_or_default();
            let mut c = NbtCompound::new();
            put(&mut c, "VillagerID", NbtTag::Long(dweller.id));
            put(
                &mut c,
                "instances",
                NbtTag::List(vec![
                    instance(dweller.bed, 0, "villager"),
                    instance(dweller.bell, 1, "villager"),
                    instance(work.map(|(pos, _)| pos), 2, job_name),
                ]),
            );
            NbtTag::Compound(c)
        })
        .collect();
    let poi = NbtCompound::from([("POI".to_string(), NbtTag::List(poi))]);

    vec![
        (key(dimension, &village.uuid, INFO), encode(info)),
        (key(dimension, &village.uuid, DWELLERS), encode(dwellers)),
        (key(dimension, &village.uuid, POI), encode(poi)),
    ]
}

/// Clés et valeurs des villages de toutes les dimensions ; `unique` donne l'`UniqueID` écrit dans le NBT d'un
/// villageois de la session.
pub fn records(mobs: &MobEntityManager, unique: impl Fn(i64) -> i64) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut out = Vec::new();
    let mut dimensions: Vec<_> = mobs.villages.iter().collect();
    dimensions.sort_unstable_by_key(|(dimension, _)| **dimension);
    for (dimension, villages) in dimensions {
        let Some(name) = dimension_name(*dimension) else {
            continue;
        };
        for village in villages.saved(mobs, *dimension, &unique) {
            out.extend(village_records(name, &village));
        }
    }
    out
}

/// Remplace les clés de village de la base par `records` : un village disparu perd ses clés.
pub fn write(storage: &mut WorldStorage, records: Vec<(Vec<u8>, Vec<u8>)>) {
    let db = storage.db_mut();
    let mut batch = rusty_leveldb::WriteBatch::default();
    let fresh: HashMap<&[u8], &[u8]> = records
        .iter()
        .map(|(k, v)| (k.as_slice(), v.as_slice()))
        .collect();
    for old in stored_keys(db) {
        if !fresh.contains_key(old.as_slice()) {
            batch.delete(&old);
        }
    }
    for (k, v) in &records {
        if db.get(k).as_deref() != Some(v.as_slice()) {
            batch.put(k, v);
        }
    }
    if let Err(e) = db.write(batch, false) {
        warn!("villages non sauvegardés : {e}");
    }
}

fn stored_keys(db: &mut rusty_leveldb::DB) -> Vec<Vec<u8>> {
    stored(db).into_iter().map(|(k, _)| k).collect()
}

fn stored(db: &mut rusty_leveldb::DB) -> Vec<(Vec<u8>, Vec<u8>)> {
    let Ok(mut it) = db.new_iter() else {
        return Vec::new();
    };
    it.seek(PREFIX);
    let mut out = Vec::new();
    let (mut key, mut value) = (Vec::new(), Vec::new());
    while it.valid() && it.current(&mut key, &mut value) && key.starts_with(PREFIX) {
        out.push((key.clone(), value.clone()));
        if !it.advance() {
            break;
        }
    }
    out
}

fn decode(bytes: &[u8]) -> Option<NbtCompound> {
    let mut buf = bytes;
    mc_rs_nbt::read_nbt_le(&mut buf).ok().map(|r| r.compound)
}

fn block(c: &NbtCompound) -> Option<[i32; 3]> {
    Some([n::int(c, "X")?, n::int(c, "Y")?, n::int(c, "Z")?])
}

/// Lit les villages de la base, par dimension.
pub fn load(storage: &mut WorldStorage) -> HashMap<i32, Villages> {
    let mut parts: BTreeMap<(i32, uuid::Uuid), HashMap<String, NbtCompound>> = BTreeMap::new();
    for (k, v) in stored(storage.db_mut()) {
        let (Some((dimension, uuid, part)), Some(c)) = (parse_key(&k), decode(&v)) else {
            continue;
        };
        parts
            .entry((dimension, uuid))
            .or_default()
            .insert(part.to_string(), c);
    }
    let mut by_dimension: HashMap<i32, Vec<SavedVillage>> = HashMap::new();
    for ((dimension, uuid), part) in parts {
        let Some(info) = part.get(INFO) else {
            continue;
        };
        let axis = |name: &str| n::int(info, name).unwrap_or(0);
        let mut village = SavedVillage {
            uuid,
            min: [axis("X0"), axis("Y0"), axis("Z0")],
            max: [axis("X1"), axis("Y1"), axis("Z1")],
            dwellers: Vec::new(),
        };
        let villagers = part
            .get(DWELLERS)
            .and_then(|c| n::list(c, "Dwellers").first())
            .and_then(|list| match list {
                NbtTag::Compound(c) => Some(n::list(c, "actors")),
                _ => None,
            })
            .unwrap_or_default();
        for actor in villagers {
            let NbtTag::Compound(actor) = actor else {
                continue;
            };
            let Some(id) = n::long(actor, "ID") else {
                continue;
            };
            let feet = match n::list(actor, "last_saved_pos") {
                [NbtTag::Int(x), NbtTag::Int(y), NbtTag::Int(z)] => [*x, *y, *z],
                _ => village.min,
            };
            village.dwellers.push(SavedDweller {
                id,
                feet,
                bed: None,
                bell: None,
                work: None,
            });
        }
        for entry in part.get(POI).map(|c| n::list(c, "POI")).unwrap_or_default() {
            let NbtTag::Compound(entry) = entry else {
                continue;
            };
            let Some(id) = n::long(entry, "VillagerID") else {
                continue;
            };
            let index = match village.dwellers.iter().position(|d| d.id == id) {
                Some(i) => i,
                None => {
                    village.dwellers.push(SavedDweller {
                        id,
                        feet: village.min,
                        bed: None,
                        bell: None,
                        work: None,
                    });
                    village.dwellers.len() - 1
                }
            };
            let dweller = &mut village.dwellers[index];
            for instance in n::list(entry, "instances") {
                let NbtTag::Compound(instance) = instance else {
                    continue;
                };
                let Some(pos) = block(instance) else {
                    continue;
                };
                match n::int(instance, "Type") {
                    Some(0) => dweller.bed = Some(pos),
                    Some(1) => dweller.bell = Some(pos),
                    Some(2) => {
                        dweller.work = n::string(instance, "Name")
                            .and_then(crate::mob_entities::storage::profession_from_name)
                            .map(|job| PoiPoint {
                                pos,
                                kind: PoiKind::Work(job),
                            });
                    }
                    _ => {}
                }
            }
        }
        by_dimension.entry(dimension).or_default().push(village);
    }
    let count: usize = by_dimension.values().map(Vec::len).sum();
    if count > 0 {
        info!("{count} village(s) relu(s)");
    }
    by_dimension
        .into_iter()
        .map(|(dimension, saved)| (dimension, Villages::restored(saved)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity_interact::state::Profession;

    /// Clés et valeurs relevées sur BDS 1.26.70.3 (village du fermier, suite `redemarrage`), écrites par mc-rs
    /// puis relues.
    #[test]
    fn village_round_trip() {
        let uuid: uuid::Uuid = "1cff6308-44e7-49f6-9c9b-a7b090bfa62c".parse().unwrap();
        let village = SavedVillage {
            uuid,
            min: [-29, -72, -32],
            max: [35, -48, 32],
            dwellers: vec![
                SavedDweller {
                    id: -4_294_967_294,
                    feet: [0, -60, 0],
                    bed: Some([3, -60, 0]),
                    bell: Some([3, -60, 3]),
                    work: Some(PoiPoint {
                        pos: [-3, -60, 0],
                        kind: PoiKind::Work(Profession::Farmer),
                    }),
                },
                SavedDweller {
                    id: -8_589_934_591,
                    feet: [-25, -60, 0],
                    bed: None,
                    bell: None,
                    work: None,
                },
            ],
        };
        let records = village_records("Overworld", &village);
        assert_eq!(
            records[0].0,
            b"VILLAGE_Overworld_1cff6308-44e7-49f6-9c9b-a7b090bfa62c_INFO".to_vec()
        );
        assert_eq!(parse_key(&records[2].0), Some((0, uuid, "POI")));
        let poi = decode(&records[2].1).unwrap();
        let NbtTag::Compound(farmer) = &n::list(&poi, "POI")[0] else {
            panic!("POI");
        };
        let NbtTag::Compound(work) = &n::list(farmer, "instances")[2] else {
            panic!("poste");
        };
        assert_eq!(n::string(work, "Name"), Some("farmer"));
        assert_eq!(n::int(work, "Type"), Some(2));

        let dir = std::env::temp_dir().join(format!(
            "mc-rs-villages-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut storage = WorldStorage::open(&dir).unwrap();
        write(&mut storage, records);
        let loaded = load(&mut storage);
        let villages = &loaded[&0];
        let mobs = MobEntityManager::new();
        // Habitants hors du monde, rangés par identifiant.
        let mut expected = village;
        expected.dwellers.sort_by_key(|dweller| dweller.id);
        assert_eq!(villages.saved(&mobs, 0, |id| id), vec![expected]);
        // Un village disparu perd ses clés.
        write(&mut storage, Vec::new());
        assert!(stored(storage.db_mut()).is_empty());
        drop(storage);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

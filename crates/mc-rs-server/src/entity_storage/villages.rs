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
//! La deuxième liste de `DWELLERS` est celle des golems de fer du village, la troisième celle des pillards d'un raid.
//! Un raid en cours a sa clé `RAID` (suite `raids-redemarrage`) : `GroupNum`, l'indice de la vague, `NumGroups`,
//! `NumRaiders`, `Raiders` (leurs `UniqueID`), `SpawnX` à `SpawnZ`, `State` (3 pendant le combat), `TotalMaxHealth`.
//! mc-rs y ajoute son étape (`mcrs:Phase`, `mcrs:PhaseTicks`), les autres valeurs de `State` et le sens de `Ticks`
//! n'étant pas relevés. Un raid gagné ou perdu, en fête, n'est pas gardé : non relevé chez BDS.
//!
//! mc-rs écrit ces champs-là et ne lit qu'eux ; les autres champs de BDS (`Tick`, `BDTime`, `Capacity`, `Radius`,
//! `SoundEvent`…) ne sont pas écrits, ni la clé `PLAYERS`, que mc-rs ne tient pas.

use std::collections::{BTreeMap, HashMap};

use mc_rs_nbt::{NbtCompound, NbtRoot, NbtTag};
use rusty_leveldb::LdbIterator;
use tracing::{info, warn};

use super::nbt::{self as n, put};
use crate::entity_interact::villager_life::{
    PoiKind, PoiPoint, RaidStep, SavedDweller, SavedRaid, SavedVillage, Villages,
};
use crate::mob_entities::MobEntityManager;
use crate::world::storage::WorldStorage;

const PREFIX: &[u8] = b"VILLAGE_";
const INFO: &str = "INFO";
const DWELLERS: &str = "DWELLERS";
const POI: &str = "POI";
const RAID: &str = "RAID";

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

/// Entry of a `DWELLERS` list.
fn actor(id: i64, feet: [i32; 3]) -> NbtTag {
    let mut c = NbtCompound::new();
    put(&mut c, "ID", NbtTag::Long(id));
    put(&mut c, "last_saved_pos", block_list(feet));
    NbtTag::Compound(c)
}

/// `State` of a raid whose wave is fighting.
const STATE_FIGHTING: i32 = 3;

fn raid_nbt(raid: &SavedRaid) -> NbtCompound {
    let mut c = NbtCompound::new();
    put(
        &mut c,
        "GroupNum",
        NbtTag::Byte(raid.spawned.saturating_sub(1) as i8),
    );
    put(&mut c, "NumGroups", NbtTag::Byte(raid.total_waves as i8));
    put(&mut c, "NumRaiders", NbtTag::Byte(raid.raiders.len() as i8));
    let raiders = raid
        .raiders
        .iter()
        .map(|(id, _)| NbtTag::Long(*id))
        .collect();
    put(&mut c, "Raiders", NbtTag::List(raiders));
    for (axis, value) in ["SpawnX", "SpawnY", "SpawnZ"].into_iter().zip(raid.spawn) {
        put(&mut c, axis, NbtTag::Float(value));
    }
    put(&mut c, "TotalMaxHealth", NbtTag::Float(raid.wave_health));
    if raid.step == RaidStep::Fighting {
        put(&mut c, "State", NbtTag::Int(STATE_FIGHTING));
    }
    let phase = match raid.step {
        RaidStep::Preparing => "preparing",
        RaidStep::Fighting => "fighting",
        RaidStep::Cleared => "cleared",
    };
    put(&mut c, "mcrs:Phase", NbtTag::String(phase.to_string()));
    put(&mut c, "mcrs:PhaseTicks", NbtTag::Int(raid.ticks as i32));
    put(&mut c, "mcrs:Spawned", NbtTag::Int(raid.spawned as i32));
    NbtCompound::from([("Raid".to_string(), NbtTag::Compound(c))])
}

/// `placed`: raiders of the village with their block (third list of `DWELLERS`).
fn raid_from(c: &NbtCompound, placed: &[(i64, [i32; 3])]) -> Option<SavedRaid> {
    let c = n::compound(c, "Raid")?;
    let count = |name: &str| n::byte(c, name).map(|v| u32::from(v.max(0) as u8));
    let step = match n::string(c, "mcrs:Phase") {
        Some("fighting") => RaidStep::Fighting,
        Some("cleared") => RaidStep::Cleared,
        Some(_) => RaidStep::Preparing,
        None if n::int(c, "State") == Some(STATE_FIGHTING) => RaidStep::Fighting,
        None => RaidStep::Preparing,
    };
    // A world of BDS has no `mcrs:Spawned`: its fighting wave has spawned.
    let spawned = n::int(c, "mcrs:Spawned").map_or_else(
        || count("GroupNum").unwrap_or(0) + u32::from(step == RaidStep::Fighting),
        |v| v.max(0) as u32,
    );
    let float = |name: &str| n::float(c, name).unwrap_or(0.0);
    let spawn = [float("SpawnX"), float("SpawnY"), float("SpawnZ")];
    Some(SavedRaid {
        spawned,
        total_waves: count("NumGroups")?,
        raiders: n::list(c, "Raiders")
            .iter()
            .filter_map(|tag| match tag {
                // A raider missing from the list is looked for where the wave spawned.
                NbtTag::Long(id) => Some(
                    placed
                        .iter()
                        .find(|(placed, _)| placed == id)
                        .copied()
                        .unwrap_or((*id, spawn.map(|v| v.floor() as i32))),
                ),
                _ => None,
            })
            .collect(),
        spawn,
        wave_health: float("TotalMaxHealth"),
        step,
        ticks: n::int(c, "mcrs:PhaseTicks").unwrap_or(0).max(0) as u32,
    })
}

/// `ID` and `last_saved_pos` of the actors in the `index`-th list of `DWELLERS`.
fn actors(dwellers: Option<&NbtCompound>, index: usize, default: [i32; 3]) -> Vec<(i64, [i32; 3])> {
    let Some(NbtTag::Compound(list)) = dwellers.and_then(|c| n::list(c, "Dwellers").get(index))
    else {
        return Vec::new();
    };
    n::list(list, "actors")
        .iter()
        .filter_map(|actor| {
            let NbtTag::Compound(actor) = actor else {
                return None;
            };
            let feet = match n::list(actor, "last_saved_pos") {
                [NbtTag::Int(x), NbtTag::Int(y), NbtTag::Int(z)] => [*x, *y, *z],
                _ => default,
            };
            Some((n::long(actor, "ID")?, feet))
        })
        .collect()
}

/// Les clés d'un village : trois, et celle de son raid s'il est en cours.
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
        .map(|dweller| actor(dweller.id, dweller.feet))
        .collect();
    let golems = village
        .golems
        .iter()
        .map(|(id, feet)| actor(*id, *feet))
        .collect();
    let raiders = village
        .raid
        .iter()
        .flat_map(|raid| &raid.raiders)
        .map(|(id, feet)| actor(*id, *feet))
        .collect();
    let lists = [actors, golems, raiders, Vec::new()].map(NbtTag::List);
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

    let mut records = vec![
        (key(dimension, &village.uuid, INFO), encode(info)),
        (key(dimension, &village.uuid, DWELLERS), encode(dwellers)),
        (key(dimension, &village.uuid, POI), encode(poi)),
    ];
    if let Some(raid) = &village.raid {
        records.push((key(dimension, &village.uuid, RAID), encode(raid_nbt(raid))));
    }
    records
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
            golems: Vec::new(),
            raid: None,
        };
        let dwellers = part.get(DWELLERS);
        let placed = actors(dwellers, 2, village.min);
        village.raid = part.get(RAID).and_then(|c| raid_from(c, &placed));
        village.golems = actors(dwellers, 1, village.min);
        for (id, feet) in actors(dwellers, 0, village.min) {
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
            golems: vec![(-4_294_967_293, [6, -60, 6])],
            raid: Some(SavedRaid {
                spawned: 1,
                total_waves: 5,
                raiders: vec![
                    (-4_294_967_291, [40, -60, -12]),
                    (-4_294_967_290, [-21, -60, 7]),
                ],
                spawn: [57.0, -60.0, -12.0],
                wave_health: 96.0,
                step: RaidStep::Fighting,
                ticks: 1205,
            }),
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

    /// A world saved before the golems and the raid were written opens as it did: no `RAID` key, an empty second list.
    #[test]
    fn village_without_golem_nor_raid_still_loads() {
        let mut village = SavedVillage {
            uuid: uuid::Uuid::nil(),
            min: [-29, -72, -32],
            max: [35, -48, 32],
            dwellers: Vec::new(),
            golems: Vec::new(),
            raid: None,
        };
        let records = village_records("Overworld", &village);
        assert_eq!(records.len(), 3);
        // `DWELLERS` cut short, as an incomplete save would leave it.
        assert!(actors(Some(&NbtCompound::new()), 1, [0; 3]).is_empty());
        assert!(actors(None, 0, [0; 3]).is_empty());
        let dir = std::env::temp_dir().join(format!("mc-rs-old-villages-{}", uuid::Uuid::new_v4()));
        let mut storage = WorldStorage::open(&dir).unwrap();
        write(&mut storage, records);
        let loaded = load(&mut storage);
        let saved = loaded[&0].saved(&MobEntityManager::new(), 0, |id| id);
        village.uuid = saved[0].uuid;
        assert_eq!(saved, vec![village]);
        drop(storage);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// `RAID` of a world of BDS 1.26.70.3 (suite `raids-redemarrage`), without the fields of mc-rs.
    #[test]
    fn raid_of_bds_is_read() {
        let mut c = NbtCompound::new();
        put(&mut c, "GroupNum", NbtTag::Byte(0));
        put(&mut c, "NumGroups", NbtTag::Byte(5));
        put(
            &mut c,
            "Raiders",
            NbtTag::List(vec![NbtTag::Long(-4_294_967_291)]),
        );
        put(&mut c, "State", NbtTag::Int(3));
        put(&mut c, "TotalMaxHealth", NbtTag::Float(96.0));
        let root = NbtCompound::from([("Raid".to_string(), NbtTag::Compound(c))]);
        let raid = raid_from(&root, &[(-4_294_967_291, [9, -60, 3])]).unwrap();
        assert_eq!((raid.spawned, raid.total_waves), (1, 5));
        assert_eq!(raid.step, RaidStep::Fighting);
        assert_eq!(raid.raiders, vec![(-4_294_967_291, [9, -60, 3])]);
        // Without its position, a raider is looked for where the wave spawned.
        let raid = raid_from(&root, &[]).unwrap();
        assert_eq!(raid.raiders, vec![(-4_294_967_291, [0, 0, 0])]);
    }
}

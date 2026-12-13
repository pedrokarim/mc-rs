//! Découverte locale et attribution des points d’intérêt d’un village.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use rand::seq::SliceRandom;
use rand::Rng;

use super::super::state::{keys, set_meta, types, VillagerData};
use super::{bed_head, set_profession, MobEntity, Outcome, Profession};
use crate::mob_entities::MobEntityManager;
use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;
use mc_rs_proto::packets::player::MetadataValue;

type BlockPos = [i32; 3];

/// Boîte de découverte locale (`vill8` à `vill11`), autour du bloc des pieds. Vers le bas, BDS 1.26.70.3 prend
/// un lit 4 blocs sous les pieds, jamais 5, 6, 8, 12 ni 16 (`cx-deep`).
const SEARCH_RADIUS: i32 = 15;
const SEARCH_UP: i32 = 3;
const SEARCH_DOWN: i32 = 4;
/// Intervalle du composant `minecraft:dweller`, en ticks de jeu.
const SEARCH_DELAY: std::ops::RangeInclusive<u32> = 60..=100;
/// Premier passage, en ticks de jeu après l'apparition : BDS voit dès ce passage un lit posé par la commande
/// suivant l'invocation (62 ms plus tard), et prend un lit 3,22 à 5,01 s après l'apparition (`cx-jobs-a`,
/// `cx-jobs-b`, `cx-lostbed`).
const FIRST_SEARCH: u32 = 2;
/// Les attributions de cloches et postes observées sur BDS sont espacées de 30 ticks.
const VILLAGE_INTERVAL: u64 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Bed,
    Bell,
    Work(Profession),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Point {
    pos: BlockPos,
    kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Membership {
    center: BlockPos,
    joined: u64,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Dweller {
    first_tick: Option<u64>,
    search_in: Option<u32>,
    village: Option<Membership>,
    bell_owner: bool,
    points: Vec<Point>,
}

#[derive(Default)]
struct Village {
    founded: u64,
    beds: Vec<BlockPos>,
    bell: Option<BlockPos>,
    points: BTreeMap<BlockPos, Kind>,
}

impl Village {
    fn add_bed(&mut self, bed: BlockPos, joined: u64) {
        self.founded = if self.beds.is_empty() {
            joined
        } else {
            self.founded.min(joined)
        };
        self.beds.push(bed);
    }

    fn add_points(&mut self, points: impl IntoIterator<Item = Point>) {
        self.points
            .extend(points.into_iter().map(|point| (point.pos, point.kind)));
    }

    fn bed_for(&self, occupied: &HashSet<BlockPos>) -> Option<BlockPos> {
        self.points.iter().find_map(|(&pos, &kind)| {
            (kind == Kind::Bed && !occupied.contains(&pos)).then_some(pos)
        })
    }

    fn bell_for(&self) -> Option<BlockPos> {
        self.bell.or_else(|| {
            self.points
                .iter()
                .find_map(|(&pos, &kind)| (kind == Kind::Bell).then_some(pos))
        })
    }

    /// Poste libre du métier du villageois, tiré au hasard. BDS 1.26.70.3 ne suit ni la distance, ni la
    /// position, ni l'ordre de pose : deux passes de `cx-jobs-a` donnent deux postes différents, et sur 20
    /// tours à deux postes (`cx-jobs-pairs`), le plus éloigné est pris 14 fois et le plus proche 6 fois.
    // shortcut: tirage uniforme, l'ordre vient d'un conteneur interne de BDS ; à revoir si la décompilation du
    // gestionnaire de villages le donne.
    fn work_for(
        &self,
        data: &VillagerData,
        occupied: &HashSet<BlockPos>,
        rng: &mut impl Rng,
    ) -> Option<Point> {
        let free: Vec<Point> = self
            .points
            .iter()
            .filter_map(|(&pos, &kind)| {
                let Kind::Work(job) = kind else { return None };
                (job == data.profession || data.profession == Profession::Unskilled)
                    .then_some(Point { pos, kind })
                    .filter(|_| !occupied.contains(&pos))
            })
            .collect();
        free.choose(rng).copied()
    }
}

fn point_kind(id: u32) -> Option<Kind> {
    let name = BLOCKS.name_for(id)?;
    match name {
        "minecraft:bed" => bed_head(id).map(|_| Kind::Bed),
        "minecraft:bell" => Some(Kind::Bell),
        _ => super::super::trading::profession_for_block(name).map(Kind::Work),
    }
}

/// Le bloc du point est toujours là.
fn still_there(cache: &ChunkCache, point: &Point) -> bool {
    let [x, y, z] = point.pos;
    cache.peek_block(x, y, z).and_then(point_kind) == Some(point.kind)
}

fn can_discover(feet: BlockPos, point: BlockPos) -> bool {
    let [dx, dy, dz] = std::array::from_fn(|axis| point[axis] - feet[axis]);
    dx.abs() <= SEARCH_RADIUS
        && (-SEARCH_DOWN..=SEARCH_UP).contains(&dy)
        && dz.abs() <= SEARCH_RADIUS
}

fn discover(cache: &ChunkCache, [x, y, z]: BlockPos) -> Vec<Point> {
    let mut points = Vec::new();
    for x in x - SEARCH_RADIUS..=x + SEARCH_RADIUS {
        for y in y - SEARCH_DOWN..=y + SEARCH_UP {
            for z in z - SEARCH_RADIUS..=z + SEARCH_RADIUS {
                if let Some(kind) = cache.peek_block(x, y, z).and_then(point_kind) {
                    points.push(Point {
                        pos: [x, y, z],
                        kind,
                    });
                }
            }
        }
    }
    points
}

fn forget_destroyed(mob: &mut MobEntity, cache: &ChunkCache, out: &mut Outcome) {
    let Some(data) = mob.state.villager.as_mut() else {
        return;
    };
    let changed = |[x, y, z]: BlockPos, expected| {
        cache
            .peek_block(x, y, z)
            .is_some_and(|id| point_kind(id) != Some(expected))
    };
    if data.bed.is_some_and(|pos| changed(pos, Kind::Bed)) {
        data.bed = None;
        out.angry = true;
    }
    if data.bell.is_some_and(|pos| changed(pos, Kind::Bell)) {
        data.bell = None;
        out.angry |= std::mem::take(&mut data.life.dweller.bell_owner);
    }
    if data
        .workstation
        .is_some_and(|pos| changed(pos, Kind::Work(data.profession)))
    {
        data.workstation = None;
        out.angry = true;
        if data.experience == 0 {
            data.profession = Profession::Unskilled;
            data.offers.clear();
            data.generated_tiers = 0;
            set_meta(
                &mut mob.base,
                keys::VARIANT,
                types::INT,
                MetadataValue::Int(0),
            );
            out.keys.push(keys::VARIANT);
        }
    }
}

/// Passage du `dweller` : peu après l'apparition, puis toutes les 3 à 5 s. Une perte ne relance pas le compte : BDS
/// 1.26.70.3 reprend un lit 4,05 à 8,84 s après la casse (24 relevés, moyenne 5,58 s) et prend un lit posé
/// après 8 s sans lit en 3,57 à 7,42 s (14 relevés, moyenne 5,77 s), `cx-lostbed`.
fn search_due(dweller: &mut Dweller, rng: &mut impl Rng) -> bool {
    let left = dweller.search_in.get_or_insert(FIRST_SEARCH + 1);
    *left -= 1;
    if *left != 0 {
        return false;
    }
    *left = rng.gen_range(SEARCH_DELAY);
    true
}

fn attach(
    dweller: &mut Dweller,
    feet: BlockPos,
    villages: &BTreeMap<BlockPos, Village>,
    due: bool,
    tick: u64,
) {
    if dweller
        .village
        .is_some_and(|member| villages.contains_key(&member.center))
    {
        return;
    }
    // shortcut: rattachement par un lit connu à portée locale, mesurer les frontières de deux villages et la migration.
    dweller.village = villages
        .iter()
        .find(|(_, village)| {
            (due || dweller
                .first_tick
                .is_some_and(|first| first > village.founded))
                && village.beds.iter().any(|&bed| can_discover(feet, bed))
        })
        .map(|(&center, _)| Membership {
            center,
            joined: tick,
        });
    if dweller.village.is_none() {
        // Une ancienne découverte éloignée ne permet pas de fonder un autre village.
        dweller.points.retain(|point| can_discover(feet, point.pos));
    }
}

fn claim_bed(data: &mut VillagerData, pos: BlockPos, out: &mut Outcome) {
    data.bed = Some(pos);
    out.claimed = Some(pos);
}

/// Les lits libres sont uniques, la cloche est partagée et chaque poste a un seul propriétaire.
/// L'ordre d'entrée dans le village départage les habitants au même tick.
fn distribute(
    mob: &mut MobEntity,
    village: &mut Village,
    occupied: &mut HashSet<BlockPos>,
    due: bool,
    pulse: bool,
    out: &mut Outcome,
    rng: &mut impl Rng,
) {
    let Some(data) = mob.state.villager.as_mut() else {
        return;
    };
    if out.claimed.is_some() {
        return;
    }
    if data.bed.is_none() && (due || pulse) {
        if let Some(pos) = village.bed_for(occupied) {
            claim_bed(data, pos, out);
            occupied.insert(pos);
            village.beds.push(pos);
            return;
        }
    }
    if !pulse {
        return;
    }
    if data.bell.is_none() {
        if let Some(pos) = village.bell_for() {
            data.life.dweller.bell_owner = village.bell.is_none();
            village.bell = Some(pos);
            data.bell = Some(pos);
            out.claimed = Some(pos);
            return;
        }
    }
    if mob.baby || data.profession == Profession::Nitwit || data.workstation.is_some() {
        return;
    }
    // Un habitant sans lit peut prendre un poste dans un village déjà formé (`cx-scarce`).
    if let Some(Point {
        pos,
        kind: Kind::Work(job),
    }) = village.work_for(data, occupied, rng)
    {
        occupied.insert(pos);
        data.workstation = Some(pos);
        out.claimed = Some(pos);
        if data.profession != job {
            out.keys.extend(set_profession(mob, job));
        }
    }
}

pub(super) fn update(
    mobs: &mut MobEntityManager,
    cache: &ChunkCache,
    residents: &mut [(u64, Outcome)],
    tick: u64,
) {
    let pulse = tick.is_multiple_of(VILLAGE_INTERVAL);
    let mut due = BTreeSet::new();
    let mut rng = rand::thread_rng();
    for (id, out) in residents.iter_mut() {
        let Some(mob) = mobs.get_mut(*id) else {
            continue;
        };
        forget_destroyed(mob, cache, out);
        if let Some(data) = mob.state.villager.as_mut() {
            data.life.dweller.first_tick.get_or_insert(tick);
            if search_due(&mut data.life.dweller, &mut rng) {
                due.insert(*id);
            }
        }
    }
    if !pulse && due.is_empty() {
        return;
    }

    let mut villages = BTreeMap::<BlockPos, Village>::new();
    let mut occupied = HashSet::new();
    for (id, _) in residents.iter() {
        let Some(data) = mobs.get(*id).and_then(|mob| mob.state.villager.as_ref()) else {
            continue;
        };
        occupied.extend([data.bed, data.workstation].into_iter().flatten());
        if let Some(bed) = data.bed {
            let member = data.life.dweller.village.unwrap_or(Membership {
                center: bed,
                joined: tick,
            });
            villages
                .entry(member.center)
                .or_default()
                .add_bed(bed, member.joined);
        }
    }

    let mut members = Vec::new();
    for (index, (id, out)) in residents.iter_mut().enumerate() {
        let Some(mob) = mobs.get_mut(*id) else {
            continue;
        };
        let feet = mob.base.position.map(|value| value.floor() as i32);
        let Some(data) = mob.state.villager.as_mut() else {
            continue;
        };
        let previous = data.life.dweller.village;
        attach(
            &mut data.life.dweller,
            feet,
            &villages,
            due.contains(id),
            tick,
        );
        let joined = data.life.dweller.village.is_some() && previous != data.life.dweller.village;
        if joined {
            due.insert(*id);
        }
        // Un passage prend parmi les points vus au passage précédent, puis cherche : un lit posé n'est jamais
        // pris avant le passage suivant sa découverte (3 à 10 s chez BDS, jamais moins de 3,5 s).
        if data.life.dweller.village.is_none() && due.contains(id) {
            let bed = data.life.dweller.points.iter().find_map(|point| {
                (point.kind == Kind::Bed
                    && !occupied.contains(&point.pos)
                    && still_there(cache, point))
                .then_some(point.pos)
            });
            if let Some(bed) = bed {
                claim_bed(data, bed, out);
                occupied.insert(bed);
                villages.entry(bed).or_default().add_bed(bed, tick);
                data.life.dweller.village = Some(Membership {
                    center: bed,
                    joined: tick,
                });
            }
        }
        if let Some(member) = data.life.dweller.village {
            let village = villages.entry(member.center).or_default();
            village.bell = village.bell.or(data.bell);
            village.add_points(
                data.life
                    .dweller
                    .points
                    .iter()
                    .copied()
                    .filter(|point| still_there(cache, point)),
            );
            members.push((member.joined, index, member.center));
        } else {
            data.bell = None;
            data.life.dweller.bell_owner = false;
        }
    }

    members.sort_unstable();
    for (_, index, center) in members {
        let (id, out) = &mut residents[index];
        if let (Some(mob), Some(village)) = (mobs.get_mut(*id), villages.get_mut(&center)) {
            distribute(
                mob,
                village,
                &mut occupied,
                due.contains(id),
                pulse,
                out,
                &mut rng,
            );
        }
    }

    for (id, _) in residents.iter() {
        if !due.contains(id) {
            continue;
        }
        let Some(mob) = mobs.get_mut(*id) else {
            continue;
        };
        let feet = mob.base.position.map(|value| value.floor() as i32);
        if let Some(data) = mob.state.villager.as_mut() {
            data.life.dweller.points = discover(cache, feet);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{block::state, mob_entities::MobKind};

    fn with_world(name: &str, run: impl FnOnce(&mut ChunkCache, &mut MobEntityManager)) {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("mc-rs-villager-{name}-{unique}"));
        let mut cache = ChunkCache::new(&dir, 1, "flat");
        run(&mut cache, &mut MobEntityManager::new());
        drop(cache);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn place(cache: &mut ChunkCache, [x, y, z]: BlockPos, name: &str) {
        let mut id = state::default_state(name).unwrap();
        if name == "minecraft:bed" {
            id = state::with_bool(id, "head_piece_bit", true).unwrap();
        }
        cache.set_block(x, y, z, id);
    }

    fn resident(mobs: &mut MobEntityManager, x: f32, z: f32) -> u64 {
        mobs.spawn(MobKind::Villager, [x, -60.0, z])
            .base
            .entity_runtime_id
    }

    fn data(mobs: &MobEntityManager, id: u64) -> &VillagerData {
        mobs.get(id).unwrap().state.villager.as_ref().unwrap()
    }

    fn run_tick<const N: usize>(
        mobs: &mut MobEntityManager,
        cache: &ChunkCache,
        ids: [u64; N],
        ready: &[u64],
        tick: u64,
    ) -> [Outcome; N] {
        for id in ready {
            let villager = mobs.get_mut(*id).unwrap().state.villager.as_mut().unwrap();
            villager.life.dweller.search_in = Some(1);
        }
        let mut residents = ids.map(|id| (id, Outcome::default()));
        update(mobs, cache, &mut residents, tick);
        residents.map(|(_, outcome)| outcome)
    }

    /// La découverte locale garde les limites relevées avec le villageois seul.
    #[test]
    fn discovers_bed_heads_in_the_measured_box() {
        with_world("box", |cache, _| {
            let feet = [0, -60, 0];
            for (pos, expected) in [
                ([15, -60, 0], true),
                ([16, -60, 0], false),
                ([15, -60, 15], true),
                ([4, -57, 0], true),
                ([5, -56, 0], false),
                ([4, -64, 0], true),
            ] {
                place(cache, pos, "minecraft:bed");
                assert_eq!(
                    discover(cache, feet).contains(&Point {
                        pos,
                        kind: Kind::Bed
                    }),
                    expected,
                );
            }
            cache.set_block(1, -60, 0, state::default_state("minecraft:bed").unwrap());
            assert!(!discover(cache, feet)
                .iter()
                .any(|point| point.pos == [1, -60, 0]));
        });
    }

    /// Premier passage deux ticks après l'apparition : un lit posé juste après l'invocation est vu.
    #[test]
    fn first_pass_comes_two_ticks_after_spawn() {
        let mut rng = rand::thread_rng();
        let mut dweller = Dweller::default();
        assert!(!search_due(&mut dweller, &mut rng));
        assert!(!search_due(&mut dweller, &mut rng));
        assert!(search_due(&mut dweller, &mut rng));
        assert!((60..=100).contains(&dweller.search_in.unwrap()));
    }

    /// Lit perdu (`cx-lostbed`) : la casse ne relance pas le compte du `dweller`, le nouveau lit est vu au
    /// passage suivant et pris au passage d'après.
    #[test]
    fn lost_bed_is_replaced_two_passes_later() {
        with_world("lost-bed", |cache, mobs| {
            let villager = resident(mobs, 0.5, 0.5);
            let old = [4, -60, 0];
            let new = [4, -60, 3];
            place(cache, old, "minecraft:bed");
            run_tick(mobs, cache, [villager], &[villager], 1);
            run_tick(mobs, cache, [villager], &[villager], 2);
            assert_eq!(data(mobs, villager).bed, Some(old));

            let [x, y, z] = old;
            cache.set_block(x, y, z, BLOCKS.air);
            place(cache, new, "minecraft:bed");
            let left = data(mobs, villager).life.dweller.search_in;
            let [loss] = run_tick(mobs, cache, [villager], &[], 3);
            assert!(loss.angry);
            assert_eq!(
                data(mobs, villager).life.dweller.search_in,
                left.map(|n| n - 1)
            );
            run_tick(mobs, cache, [villager], &[villager], 4);
            assert_eq!(data(mobs, villager).bed, None);
            run_tick(mobs, cache, [villager], &[villager], 5);
            assert_eq!(data(mobs, villager).bed, Some(new));
        });
    }

    /// Deux habitants restent hors de portée du lit à 19 blocs. Le troisième le rend disponible.
    #[test]
    fn resident_can_take_a_bed_discovered_by_another_resident() {
        with_world("shared-bed", |cache, mobs| {
            let first = resident(mobs, 0.5, 0.5);
            let second = resident(mobs, 0.5, 4.5);
            let home = [15, -60, 0];
            let remote = [19, -60, 1];
            place(cache, home, "minecraft:bed");
            place(cache, remote, "minecraft:bed");
            // Passage d'apparition : découverte seule, la prise attend le passage suivant (`cx-lostbed`).
            run_tick(mobs, cache, [first, second], &[first, second], 1);
            assert_eq!(data(mobs, first).bed, None);
            run_tick(mobs, cache, [first, second], &[first, second], 2);
            run_tick(mobs, cache, [first, second], &[], 30);
            assert_eq!(data(mobs, first).bed, Some(home));
            assert_eq!(data(mobs, second).bed, None);

            let scout = resident(mobs, 5.5, 8.5);
            run_tick(mobs, cache, [first, second, scout], &[scout], 60);
            assert_eq!(data(mobs, second).bed, None);
            run_tick(mobs, cache, [first, second, scout], &[], 90);
            assert_eq!(data(mobs, first).bed, Some(home));
            assert_eq!(data(mobs, second).bed, Some(remote));
            assert_eq!(data(mobs, scout).bed, None);

            // Un habitant déjà rattaché reste éligible loin du village (`cx-membership`).
            mobs.get_mut(scout).unwrap().base.position = [-47.5, -60.0, 8.5];
            let late_bed = [31, -60, 1];
            place(cache, late_bed, "minecraft:bed");
            let newcomer = resident(mobs, 17.5, 8.5);
            run_tick(
                mobs,
                cache,
                [first, second, scout, newcomer],
                &[newcomer],
                91,
            );
            run_tick(mobs, cache, [first, second, scout, newcomer], &[], 120);
            assert_eq!(data(mobs, scout).bed, Some(late_bed));
            assert_eq!(data(mobs, newcomer).bed, None);
        });
    }

    #[test]
    fn distributes_beds_then_shares_one_bell_and_reserves_posts_on_the_next_pulse() {
        with_world("distribution", |cache, mobs| {
            let first = resident(mobs, 0.5, 0.5);
            let second = resident(mobs, 9.5, 9.5);
            let third = resident(mobs, 0.5, 9.5);
            let ids = [first, second, third];
            let left_bed = [2, -60, 1];
            let right_bed = [8, -60, 7];
            let left_bell = [2, -60, 4];
            let right_bell = [8, -60, 4];
            let loom = [2, -60, 2];
            let composter = [8, -60, 6];
            let lectern = [9, -60, 4];
            for (pos, block) in [
                (right_bed, "minecraft:bed"),
                (left_bed, "minecraft:bed"),
                (right_bell, "minecraft:bell"),
                (left_bell, "minecraft:bell"),
                (composter, "minecraft:composter"),
                (loom, "minecraft:loom"),
                (lectern, "minecraft:lectern"),
            ] {
                place(cache, pos, block);
            }
            run_tick(mobs, cache, ids, &ids, 1);
            run_tick(mobs, cache, ids, &[second], 2);
            run_tick(mobs, cache, ids, &[first, third], 3);
            assert_eq!(data(mobs, second).bed, Some(left_bed));
            assert_eq!(data(mobs, first).bed, Some(right_bed));
            assert_eq!(data(mobs, third).bed, None);

            let bells = run_tick(mobs, cache, ids, &[], 30).map(|out| out.claimed);
            assert_eq!(bells, [Some(left_bell); 3]);
            assert_eq!(data(mobs, first).workstation, None);
            assert_eq!(data(mobs, second).workstation, None);
            assert!(run_tick(mobs, cache, ids, &[], 59)
                .iter()
                .all(|out| out.claimed.is_none()));
            // Postes tirés au hasard (`cx-jobs-pairs`) : trois postes différents, un par habitant.
            let jobs = run_tick(mobs, cache, ids, &[], 60).map(|out| out.claimed.unwrap());
            let mut taken = jobs.to_vec();
            taken.sort_unstable();
            assert_eq!(taken, [loom, composter, lectern]);

            let owner = jobs.iter().position(|&pos| pos == loom).unwrap();
            let [x, y, z] = loom;
            cache.set_block(x, y, z, BLOCKS.air);
            let angry = run_tick(mobs, cache, ids, &[], 61).map(|out| out.angry);
            for (index, id) in ids.into_iter().enumerate() {
                assert_eq!(angry[index], index == owner);
                if index == owner {
                    assert_eq!(data(mobs, id).workstation, None);
                    assert_eq!(data(mobs, id).profession, Profession::Unskilled);
                } else {
                    assert_eq!(data(mobs, id).workstation, Some(jobs[index]));
                }
            }

            let [x, y, z] = left_bell;
            cache.set_block(x, y, z, BLOCKS.air);
            let loss = run_tick(mobs, cache, ids, &[], 62).map(|out| out.angry);
            assert_eq!(loss, [false, true, false]);
            let bells = run_tick(mobs, cache, ids, &[], 90).map(|out| out.claimed);
            assert_eq!(bells, [Some(right_bell); 3]);
        });
    }
}

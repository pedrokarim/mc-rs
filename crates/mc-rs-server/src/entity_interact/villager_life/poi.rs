//! Villages : bornes, rattachement des habitants, découverte et attribution des points d’intérêt.
//!
//! Relevés sur BDS 1.26.70.3 dans les données de village qu’il sauvegarde (`VILLAGE_<dimension>_<id>_INFO`,
//! `_DWELLERS`, `_POI`), scénarios `v-*` du chantier des frontières (dev-docs/19, « Frontières des villages »).

use std::collections::{BTreeSet, HashMap, HashSet};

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
/// Un habitant sans lit prend un lit libre du village sur une grille de 10 ticks : dans un village de quatre,
/// BDS reprend le lit 0,31 à 3,31 s après la casse, toujours 0,31 s plus un multiple de 0,5 s (`relit`, deux
/// séries de 12 cycles, moyenne 1,62 s).
const BED_INTERVAL: u64 = 10;
/// Demi-côtés des bornes d'un village à sa fondation, autour de son lit : BDS sauvegarde x − 32 à x + 32,
/// y − 12 à y + 12 et z − 32 à z + 32 (`v-bounds`). Les bornes s'étendent ensuite jusqu'à chaque point pris,
/// sans marge (`v-two` : lit pris à x = 43, bornes jusqu'à 43).
const FOUNDING_EXTENT: BlockPos = [32, 12, 32];
/// Portée des bornes, sur chaque axe. Un villageois à 64 blocs ou moins des bornes rejoint le village, à 65 non
/// (`join96`, `join97`, `grow104` à l'horizontale, `vert` en hauteur). Un lit à 64 blocs ou moins des bornes
/// est enregistré dans le village et n'en fonde pas un autre (`found96`, `found96m`, `found99`).
const VILLAGE_REACH: i32 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Bed,
    Bell,
    Work(Profession),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Point {
    pub(crate) pos: BlockPos,
    pub(crate) kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Membership {
    village: u64,
    joined: u64,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Dweller {
    first_tick: Option<u64>,
    search_in: Option<u32>,
    village: Option<Membership>,
    bell_owner: bool,
}

impl Dweller {
    /// Village de l'habitant.
    pub(super) fn village(&self) -> Option<u64> {
        self.village.map(|membership| membership.village)
    }
}

#[derive(Clone, Debug)]
pub(super) struct Village {
    pub(super) id: u64,
    /// Identifiant de ses clés `VILLAGE_<dimension>_<uuid>_*` ; BDS en tire un nouveau à chaque relecture.
    uuid: uuid::Uuid,
    pub(super) min: BlockPos,
    pub(super) max: BlockPos,
    /// Points enregistrés, dans l'ordre d'enregistrement : BDS donne les lits libres dans cet ordre, quel que
    /// soit l'habitant qui les a découverts (`v-two`, `join96`, `closest` : le premier habitant à passer prend
    /// le premier lit enregistré).
    points: Vec<Point>,
    /// Points tenus par des habitants au redémarrage. BDS ne sauvegarde que les points pris, chacun avec son
    /// habitant (`VILLAGE_*_POI`) : relus, ils restent à lui, comptent pour la vie du village et ne sont
    /// donnés à personne d'autre, même redécouverts. Un nouvel habitant ne reçoit pas la cloche du fermier et
    /// un villageois qui la voit à 7 blocs ne la prend pas ; un lit libre, oublié, est redécouvert et donné
    /// (suite de parité `redemarrage`).
    held: Vec<Point>,
    /// Cloche du rassemblement, reprise des habitants à chaque passage.
    bell: Option<BlockPos>,
    /// Game tick of the next cat check (`super::births`); 0 checks on the first tick.
    pub(super) next_cat_check: u64,
    /// Last game tick each villager worked at its job site, by runtime ID (`super::births`).
    pub(super) worked: Vec<(u64, u64)>,
    /// Iron golems the village spawned, by runtime ID: its defenders.
    pub(super) golems: Vec<u64>,
}

impl Village {
    /// Beds of the village, free or held.
    pub(super) fn beds(&self) -> usize {
        self.points
            .iter()
            .chain(&self.held)
            .filter(|point| point.kind == Kind::Bed)
            .count()
    }

    fn founded(id: u64, bed: BlockPos) -> Self {
        Self {
            id,
            uuid: uuid::Uuid::new_v4(),
            min: std::array::from_fn(|axis| bed[axis] - FOUNDING_EXTENT[axis]),
            max: std::array::from_fn(|axis| bed[axis] + FOUNDING_EXTENT[axis]),
            points: vec![Point {
                pos: bed,
                kind: Kind::Bed,
            }],
            held: Vec::new(),
            bell: None,
            next_cat_check: 0,
            worked: Vec::new(),
            golems: Vec::new(),
        }
    }

    pub(super) fn area(&self) -> VillageArea {
        VillageArea {
            id: self.id,
            min: self.min,
            max: self.max,
        }
    }

    fn reaches(&self, pos: BlockPos) -> bool {
        (0..3).all(|axis| {
            (self.min[axis] - VILLAGE_REACH..=self.max[axis] + VILLAGE_REACH).contains(&pos[axis])
        })
    }

    /// Carré de la distance au centre des bornes, doublée pour rester entière.
    fn center_distance(&self, pos: BlockPos) -> i64 {
        (0..3)
            .map(|axis| {
                let delta = 2 * i64::from(pos[axis]) - i64::from(self.min[axis] + self.max[axis]);
                delta * delta
            })
            .sum()
    }

    fn include(&mut self, pos: BlockPos) {
        for (axis, &value) in pos.iter().enumerate() {
            self.min[axis] = self.min[axis].min(value);
            self.max[axis] = self.max[axis].max(value);
        }
    }

    fn bed_for(&self, occupied: &HashSet<BlockPos>) -> Option<BlockPos> {
        self.points
            .iter()
            .find(|point| point.kind == Kind::Bed && !occupied.contains(&point.pos))
            .map(|point| point.pos)
    }

    /// Cloche du village : celle du rassemblement si le village l'a parmi ses points, sinon la première de ses
    /// points. Une cloche tenue depuis le redémarrage n'est pas partagée.
    fn bell_for(&self) -> Option<BlockPos> {
        let shared = |pos: &BlockPos| self.points.iter().any(|point| point.pos == *pos);
        self.bell.filter(shared).or_else(|| {
            self.points
                .iter()
                .find(|point| point.kind == Kind::Bell)
                .map(|point| point.pos)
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
            .copied()
            .filter(|point| {
                let Kind::Work(job) = point.kind else {
                    return false;
                };
                (job == data.profession || data.profession == Profession::Unskilled)
                    && !occupied.contains(&point.pos)
            })
            .collect();
        free.choose(rng).copied()
    }
}

/// Points pris par un habitant qui n'est pas dans le monde : relu du disque et pas encore chargé, ou parti
/// avec son chunk. Repris quand il revient (`restore_dweller`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HeldPoints {
    village: u64,
    feet: BlockPos,
    pub(crate) bed: Option<BlockPos>,
    pub(crate) bell: Option<BlockPos>,
    pub(crate) work: Option<Point>,
}

/// Habitant d'un village sauvegardé, sous l'`UniqueID` de son NBT.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SavedDweller {
    pub(crate) id: i64,
    pub(crate) feet: BlockPos,
    pub(crate) bed: Option<BlockPos>,
    pub(crate) bell: Option<BlockPos>,
    pub(crate) work: Option<Point>,
}

/// Village tel que BDS le sauvegarde : bornes, habitants et points pris par chacun
/// (`entity_storage::villages`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SavedVillage {
    pub(crate) uuid: uuid::Uuid,
    pub(crate) min: BlockPos,
    pub(crate) max: BlockPos,
    pub(crate) dwellers: Vec<SavedDweller>,
}

/// Bornes d'un village, lues par les raids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct VillageArea {
    pub(crate) id: u64,
    pub(crate) min: BlockPos,
    pub(crate) max: BlockPos,
}

impl VillageArea {
    /// Centre des bornes.
    pub(crate) fn center(&self) -> [f32; 3] {
        std::array::from_fn(|axis| (self.min[axis] + self.max[axis]) as f32 / 2.0)
    }

    /// `pos` est-il dans les bornes élargies de `tolerance` blocs sur chaque axe ?
    pub(crate) fn contains(&self, pos: BlockPos, tolerance: i32) -> bool {
        (0..3).all(|axis| {
            (self.min[axis] - tolerance..=self.max[axis] + tolerance).contains(&pos[axis])
        })
    }
}

/// Villages d'une dimension.
#[derive(Debug, Default)]
pub(crate) struct Villages {
    list: Vec<Village>,
    next_id: u64,
    /// Habitants hors du monde, par `UniqueID` sauvegardé.
    away: HashMap<i64, HeldPoints>,
}

impl Villages {
    /// `pos` est-il dans les bornes d'un village élargies de `tolerance` blocs sur chaque axe ?
    pub(crate) fn within_border(&self, pos: BlockPos, tolerance: i32) -> bool {
        self.list.iter().any(|village| {
            (0..3).all(|axis| {
                (village.min[axis] - tolerance..=village.max[axis] + tolerance).contains(&pos[axis])
            })
        })
    }

    /// Village dont les bornes contiennent `pos` (filtre `is_in_village`), le plus proche par son centre.
    pub(crate) fn village_at(&self, pos: BlockPos) -> Option<VillageArea> {
        self.list
            .iter()
            .filter(|village| {
                (0..3).all(|axis| (village.min[axis]..=village.max[axis]).contains(&pos[axis]))
            })
            .min_by_key(|village| village.center_distance(pos))
            .map(Village::area)
    }

    /// Bornes du village `id`, s'il existe encore.
    pub(crate) fn area(&self, id: u64) -> Option<VillageArea> {
        self.list
            .iter()
            .find(|village| village.id == id)
            .map(Village::area)
    }

    /// Villages of the dimension, for the births of `super::births`.
    pub(super) fn list_mut(&mut self) -> &mut [Village] {
        &mut self.list
    }

    /// The villager `villager` worked at its job site at the game tick `tick` (BDS 1.26.52.3, 0xbd1d0f0): kept by
    /// its village only.
    pub(super) fn record_work(&mut self, village: u64, villager: u64, tick: u64) {
        let Some(village) = self.get_mut(village) else {
            return;
        };
        match village.worked.iter_mut().find(|(id, _)| *id == villager) {
            Some(entry) => entry.1 = tick,
            None => village.worked.push((villager, tick)),
        }
    }

    /// Iron golem `golem` spawned by the village `village`.
    pub(super) fn add_golem(&mut self, village: u64, golem: u64) {
        if let Some(village) = self.get_mut(village) {
            village.golems.push(golem);
        }
    }

    fn get_mut(&mut self, id: u64) -> Option<&mut Village> {
        self.list.iter_mut().find(|village| village.id == id)
    }

    fn contains(&self, id: u64) -> bool {
        self.list.iter().any(|village| village.id == id)
    }

    /// Village dont les bornes portent jusqu'à `pos` et dont le centre est le plus proche ; le plus ancien à
    /// égalité. BDS ne prend pas le village aux bornes les plus proches : `closest` rattache un villageois à
    /// 40 blocs de bornes et 72 du centre plutôt qu'à 20 de bornes et 100 du centre, `closest2` au plus ancien
    /// quand il est le plus proche, `v-two` au plus ancien à égale distance.
    fn closest(&self, pos: BlockPos) -> Option<u64> {
        self.list
            .iter()
            .filter(|village| village.reaches(pos))
            .min_by_key(|village| village.center_distance(pos))
            .map(|village| village.id)
    }

    fn registered(&self, pos: BlockPos) -> bool {
        self.list.iter().any(|village| {
            village
                .points
                .iter()
                .chain(&village.held)
                .any(|point| point.pos == pos)
        })
    }

    fn found(&mut self, bed: BlockPos) {
        self.next_id += 1;
        self.list.push(Village::founded(self.next_id, bed));
    }

    /// Point découvert hors de tout village : enregistré dans le village le plus proche qui porte jusqu'à
    /// lui, même par un villageois qui n'en est pas habitant (`found96m`). Un lit hors de portée de tout
    /// village en fonde un ; celui qui l'a découvert n'en devient habitant qu'à son passage suivant, d'où la
    /// prise au passage qui suit la découverte d'un villageois seul (`cx-lostbed`).
    fn register(&mut self, point: Point) {
        if self.registered(point.pos) {
            return;
        }
        match self.closest(point.pos).and_then(|id| self.get_mut(id)) {
            Some(village) => village.points.push(point),
            None if point.kind == Kind::Bed => self.found(point.pos),
            None => {}
        }
    }

    /// Retire les points dont le bloc a changé, puis les villages sans lit : BDS supprime le village dont le
    /// dernier lit est cassé, même avec sa cloche et un poste pris (`die`, `die2`).
    fn prune(&mut self, cache: &ChunkCache) {
        for village in &mut self.list {
            village.points.retain(|point| !gone(cache, point));
            village.held.retain(|point| !gone(cache, point));
        }
        self.list.retain(|village| {
            village
                .points
                .iter()
                .chain(&village.held)
                .any(|point| point.kind == Kind::Bed)
        });
        let alive: HashSet<u64> = self.list.iter().map(|village| village.id).collect();
        self.away.retain(|_, held| alive.contains(&held.village));
    }

    /// Villages et habitants à sauvegarder : les villageois de la dimension dans le monde, sous l'`UniqueID` que
    /// `unique` donne à leur NBT, et ceux qui n'y sont pas.
    pub(crate) fn saved(
        &self,
        mobs: &MobEntityManager,
        dimension: i32,
        unique: impl Fn(i64) -> i64,
    ) -> Vec<SavedVillage> {
        let mut out: Vec<SavedVillage> = self
            .list
            .iter()
            .map(|village| SavedVillage {
                uuid: village.uuid,
                min: village.min,
                max: village.max,
                dwellers: Vec::new(),
            })
            .collect();
        let index = |id: u64| self.list.iter().position(|village| village.id == id);
        for mob in mobs.all().filter(|mob| mob.base.dimension == dimension) {
            let Some(data) = mob.state.villager.as_ref() else {
                continue;
            };
            let Some(i) = data.life.dweller.village.and_then(|m| index(m.village)) else {
                continue;
            };
            out[i].dwellers.push(SavedDweller {
                id: unique(mob.base.entity_unique_id),
                feet: mob.base.position.map(|value| value.floor() as i32),
                bed: data.bed,
                bell: data.bell,
                work: data.workstation.map(|pos| Point {
                    pos,
                    kind: Kind::Work(data.profession),
                }),
            });
        }
        let mut away: Vec<_> = self.away.iter().collect();
        away.sort_unstable_by_key(|(id, _)| **id);
        for (id, held) in away {
            if let Some(i) = index(held.village) {
                out[i].dwellers.push(SavedDweller {
                    id: *id,
                    feet: held.feet,
                    bed: held.bed,
                    bell: held.bell,
                    work: held.work,
                });
            }
        }
        out
    }

    /// Villages relus du disque : bornes gardées, points pris tenus par leurs habitants, qui les reprennent en
    /// revenant dans le monde. Les points libres ne sont pas sauvegardés.
    pub(crate) fn restored(saved: Vec<SavedVillage>) -> Self {
        let mut villages = Self::default();
        for village in saved {
            villages.next_id += 1;
            let id = villages.next_id;
            let mut held = Vec::new();
            for dweller in &village.dwellers {
                let points = [
                    dweller.bed.map(|pos| Point {
                        pos,
                        kind: Kind::Bed,
                    }),
                    dweller.bell.map(|pos| Point {
                        pos,
                        kind: Kind::Bell,
                    }),
                    dweller.work,
                ];
                for point in points.into_iter().flatten() {
                    if !held.contains(&point) {
                        held.push(point);
                    }
                }
                villages.away.insert(
                    dweller.id,
                    HeldPoints {
                        village: id,
                        feet: dweller.feet,
                        bed: dweller.bed,
                        bell: dweller.bell,
                        work: dweller.work,
                    },
                );
            }
            villages.list.push(Village {
                id,
                uuid: village.uuid,
                min: village.min,
                max: village.max,
                points: Vec::new(),
                held,
                bell: None,
                next_cat_check: 0,
                worked: Vec::new(),
                // shortcut: the golems of a village are not saved, a reloaded village counts none; revisit with a
                // restart case that reads the golem dwellers BDS writes.
                golems: Vec::new(),
            });
        }
        villages
    }

    /// Villageois relu sous l'`UniqueID` `saved` : il reprend son village et ses points, si le village existe
    /// encore.
    pub(crate) fn restore_dweller(&mut self, saved: i64, mob: &mut MobEntity) {
        let Some(held) = self.away.remove(&saved) else {
            return;
        };
        let Some(data) = mob.state.villager.as_mut() else {
            return;
        };
        if !self.contains(held.village) {
            return;
        }
        data.bed = held.bed;
        data.bell = held.bell;
        data.workstation = held.work.map(|point| point.pos);
        data.life.dweller.village = Some(Membership {
            village: held.village,
            joined: 0,
        });
    }

    /// Villageois qui quitte le monde avec son chunk, écrit sous l'`UniqueID` `saved` : ses points restent à
    /// lui jusqu'à son retour.
    pub(crate) fn stash_dweller(&mut self, saved: i64, mob: &MobEntity) {
        let Some(data) = mob.state.villager.as_ref() else {
            return;
        };
        let Some(member) = data.life.dweller.village else {
            return;
        };
        self.away.insert(
            saved,
            HeldPoints {
                village: member.village,
                feet: mob.base.position.map(|value| value.floor() as i32),
                bed: data.bed,
                bell: data.bell,
                work: data.workstation.map(|pos| Point {
                    pos,
                    kind: Kind::Work(data.profession),
                }),
            },
        );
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

/// Le bloc du point a changé (chunk chargé seulement).
fn gone(cache: &ChunkCache, point: &Point) -> bool {
    let [x, y, z] = point.pos;
    cache
        .peek_block(x, y, z)
        .is_some_and(|id| point_kind(id) != Some(point.kind))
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
    let changed = |pos, kind| gone(cache, &Point { pos, kind });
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

/// Rattachement au passage : le village le plus proche qui porte jusqu'au villageois. Un habitant qui en
/// trouve un autre plus proche le quitte et rend ses points (`overlap` : habitant sans lit ; `tpmig2` : habitant
/// téléporté dans un autre village, qui rend son lit). Hors de portée de tout village, il garde le sien et ses
/// points (`leave3`, 150 blocs pendant 60 s ; `cx-membership`).
fn attach(
    data: &mut VillagerData,
    feet: BlockPos,
    villages: &Villages,
    occupied: &mut HashSet<BlockPos>,
    tick: u64,
) {
    let Some(best) = villages.closest(feet) else {
        return;
    };
    let dweller = &mut data.life.dweller;
    if dweller.village.is_some_and(|member| member.village == best) {
        return;
    }
    if dweller.village.is_some() {
        dweller.bell_owner = false;
        data.bell = None;
        for pos in [data.bed.take(), data.workstation.take()]
            .into_iter()
            .flatten()
        {
            occupied.remove(&pos);
        }
    }
    data.life.dweller.village = Some(Membership {
        village: best,
        joined: tick,
    });
}

fn claim(
    village: &mut Village,
    occupied: &mut HashSet<BlockPos>,
    pos: BlockPos,
    out: &mut Outcome,
) {
    occupied.insert(pos);
    village.include(pos);
    out.claimed = Some(pos);
}

/// Les lits libres sont uniques, la cloche est partagée et chaque poste a un seul propriétaire.
/// L'ordre d'entrée dans le village départage les habitants au même tick.
fn distribute(
    mob: &mut MobEntity,
    village: &mut Village,
    occupied: &mut HashSet<BlockPos>,
    beds: bool,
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
    if data.bed.is_none() && beds {
        if let Some(pos) = village.bed_for(occupied) {
            data.bed = Some(pos);
            claim(village, occupied, pos, out);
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
            claim(village, occupied, pos, out);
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
        data.workstation = Some(pos);
        claim(village, occupied, pos, out);
        if data.profession != job {
            out.keys.extend(set_profession(mob, job));
        }
    }
}

pub(super) fn update(
    mobs: &mut MobEntityManager,
    villages: &mut Villages,
    cache: &ChunkCache,
    residents: &mut [(u64, Outcome)],
    tick: u64,
) {
    let pulse = tick.is_multiple_of(VILLAGE_INTERVAL);
    let beds = tick.is_multiple_of(BED_INTERVAL);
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
    if !beds && due.is_empty() {
        return;
    }

    villages.prune(cache);
    for village in &mut villages.list {
        village.bell = None;
    }
    let mut occupied = HashSet::new();
    // Lits et postes des habitants hors du monde : toujours à eux.
    for held in villages.away.values() {
        occupied.extend(held.bed);
        occupied.extend(held.work.map(|point| point.pos));
    }
    for (id, _) in residents.iter() {
        if let Some(data) = mobs.get(*id).and_then(|mob| mob.state.villager.as_ref()) {
            occupied.extend([data.bed, data.workstation].into_iter().flatten());
        }
    }

    let mut members = Vec::new();
    for (index, (id, _)) in residents.iter().enumerate() {
        let Some(mob) = mobs.get_mut(*id) else {
            continue;
        };
        let feet = mob.base.position.map(|value| value.floor() as i32);
        let Some(data) = mob.state.villager.as_mut() else {
            continue;
        };
        if data
            .life
            .dweller
            .village
            .is_some_and(|member| !villages.contains(member.village))
        {
            // Village supprimé : BDS rend la cloche et le poste de ses habitants, sans toucher à leur métier ;
            // après une refondation, le fermier reprend lit, cloche puis composteur (`die3`).
            data.life.dweller.village = None;
            if let Some(pos) = data.workstation.take() {
                occupied.remove(&pos);
            }
        }
        if due.contains(id) {
            attach(data, feet, villages, &mut occupied, tick);
        }
        match data.life.dweller.village {
            Some(member) => {
                if let Some(village) = villages.get_mut(member.village) {
                    village.bell = village.bell.or(data.bell);
                }
                members.push((member.joined, index, member.village));
            }
            None => {
                data.bell = None;
                data.life.dweller.bell_owner = false;
            }
        }
    }

    members.sort_unstable();
    for (_, index, village) in members {
        let (id, out) = &mut residents[index];
        if let (Some(mob), Some(village)) = (mobs.get_mut(*id), villages.get_mut(village)) {
            distribute(mob, village, &mut occupied, beds, pulse, out, &mut rng);
        }
    }

    // La découverte vient après la prise : un lit vu à ce passage est donné au tick de lits suivant.
    for (id, _) in residents.iter() {
        if !due.contains(id) {
            continue;
        }
        let Some(mob) = mobs.get(*id) else {
            continue;
        };
        let feet = mob.base.position.map(|value| value.floor() as i32);
        // Les lits d'abord : un lit qui fonde un village y fait entrer la cloche et les postes vus au même
        // passage, que BDS donne ensuite au fondateur (`v-bounds` : poste à x = 0 pris avec un lit à x = 3).
        let mut points = discover(cache, feet);
        points.sort_by_key(|point| point.kind != Kind::Bed);
        for point in points {
            villages.register(point);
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
        villages: &mut Villages,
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
        update(mobs, villages, cache, &mut residents, tick);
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

    /// Village relu après un redémarrage (suite de parité `redemarrage`) : le fermier garde son lit et sa
    /// cloche sans nouvelle prise ; un villageois qui voit la cloche ne la reçoit pas ; un lit libre redécouvert
    /// va au premier habitant sans lit ; le lit du fermier cassé le fâche.
    #[test]
    fn restored_village_keeps_held_points_to_their_dwellers() {
        with_world("restored", |cache, mobs| {
            let (bed, bell, free) = ([3, -60, 0], [3, -60, 3], [28, -60, 0]);
            place(cache, bed, "minecraft:bed");
            place(cache, bell, "minecraft:bell");
            place(cache, free, "minecraft:bed");
            let mut villages = Villages::restored(vec![SavedVillage {
                uuid: uuid::Uuid::nil(),
                min: [-29, -72, -32],
                max: [35, -48, 32],
                dwellers: vec![SavedDweller {
                    id: -5,
                    feet: [0, -60, 0],
                    bed: Some(bed),
                    bell: Some(bell),
                    work: None,
                }],
            }]);
            let farmer = resident(mobs, 0.5, 0.5);
            villages.restore_dweller(-5, mobs.get_mut(farmer).unwrap());
            let neighbour = resident(mobs, 10.5, 0.5);
            let ids = [farmer, neighbour];
            for tick in [30, 60, 90] {
                let outcomes = run_tick(mobs, &mut villages, cache, ids, &ids, tick);
                assert!(outcomes.iter().all(|out| out.claimed.is_none()));
            }
            assert_eq!(data(mobs, farmer).bed, Some(bed));
            assert_eq!(data(mobs, farmer).bell, Some(bell));
            assert!(data(mobs, neighbour).life.dweller.village.is_some());
            assert_eq!(data(mobs, neighbour).bell, None);

            let finder = resident(mobs, 22.5, 0.5);
            let ids = [farmer, neighbour, finder];
            run_tick(mobs, &mut villages, cache, ids, &[finder], 100);
            run_tick(mobs, &mut villages, cache, ids, &[], 110);
            assert_eq!(data(mobs, neighbour).bed, Some(free));
            assert_eq!(data(mobs, finder).bed, None);

            let [x, y, z] = bed;
            cache.set_block(x, y, z, BLOCKS.air);
            let [loss, ..] = run_tick(mobs, &mut villages, cache, ids, &[], 111);
            assert!(loss.angry);
            assert_eq!(villages.list.len(), 1);
        });
    }

    /// Un habitant qui part avec son chunk garde ses points, que personne ne prend, et les reprend en revenant.
    #[test]
    fn dweller_away_keeps_its_points() {
        with_world("away", |cache, mobs| {
            let bed = [3, -60, 0];
            place(cache, bed, "minecraft:bed");
            let mut villages = Villages::default();
            let owner = resident(mobs, 0.5, 0.5);
            run_tick(mobs, &mut villages, cache, [owner], &[owner], 1);
            run_tick(mobs, &mut villages, cache, [owner], &[owner], 10);
            assert_eq!(data(mobs, owner).bed, Some(bed));

            let gone = mobs.remove(owner).unwrap();
            villages.stash_dweller(-9, &gone);
            let other = resident(mobs, 0.5, 2.5);
            run_tick(mobs, &mut villages, cache, [other], &[other], 20);
            run_tick(mobs, &mut villages, cache, [other], &[], 30);
            assert_eq!(data(mobs, other).bed, None);

            let back = resident(mobs, 0.5, 0.5);
            villages.restore_dweller(-9, mobs.get_mut(back).unwrap());
            assert_eq!(data(mobs, back).bed, Some(bed));
            let saved = villages.saved(mobs, 0, |id| id);
            assert_eq!(saved[0].dwellers.len(), 2);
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

    /// Lit perdu par un villageois seul (`cx-lostbed`) : la casse ne relance pas le compte du `dweller` ; le
    /// village disparaît avec son lit, le nouveau lit en fonde un au passage suivant et il est pris au passage
    /// d'après.
    #[test]
    fn lost_bed_is_replaced_two_passes_later() {
        with_world("lost-bed", |cache, mobs| {
            let mut villages = Villages::default();
            let villager = resident(mobs, 0.5, 0.5);
            let old = [4, -60, 0];
            let new = [4, -60, 3];
            place(cache, old, "minecraft:bed");
            run_tick(mobs, &mut villages, cache, [villager], &[villager], 1);
            run_tick(mobs, &mut villages, cache, [villager], &[villager], 10);
            assert_eq!(data(mobs, villager).bed, Some(old));

            let [x, y, z] = old;
            cache.set_block(x, y, z, BLOCKS.air);
            place(cache, new, "minecraft:bed");
            let left = data(mobs, villager).life.dweller.search_in;
            let [loss] = run_tick(mobs, &mut villages, cache, [villager], &[], 11);
            assert!(loss.angry);
            assert_eq!(
                data(mobs, villager).life.dweller.search_in,
                left.map(|n| n - 1)
            );
            // Le village meurt avec son lit : le nouveau lit en fonde un autre, rejoint au passage suivant.
            run_tick(mobs, &mut villages, cache, [villager], &[villager], 12);
            assert_eq!(data(mobs, villager).bed, None);
            run_tick(mobs, &mut villages, cache, [villager], &[villager], 20);
            assert_eq!(data(mobs, villager).bed, Some(new));
        });
    }

    /// Deux habitants restent hors de portée du lit à 19 blocs. Le troisième le rend disponible.
    #[test]
    fn resident_can_take_a_bed_discovered_by_another_resident() {
        with_world("shared-bed", |cache, mobs| {
            let mut villages = Villages::default();
            let first = resident(mobs, 0.5, 0.5);
            let second = resident(mobs, 0.5, 4.5);
            let home = [15, -60, 0];
            let remote = [19, -60, 1];
            place(cache, home, "minecraft:bed");
            place(cache, remote, "minecraft:bed");
            // Passage d'apparition : découverte seule, la prise attend le passage suivant (`cx-lostbed`).
            run_tick(
                mobs,
                &mut villages,
                cache,
                [first, second],
                &[first, second],
                1,
            );
            assert_eq!(data(mobs, first).bed, None);
            run_tick(
                mobs,
                &mut villages,
                cache,
                [first, second],
                &[first, second],
                2,
            );
            run_tick(mobs, &mut villages, cache, [first, second], &[], 30);
            assert_eq!(data(mobs, first).bed, Some(home));
            assert_eq!(data(mobs, second).bed, None);

            let scout = resident(mobs, 5.5, 8.5);
            run_tick(
                mobs,
                &mut villages,
                cache,
                [first, second, scout],
                &[scout],
                60,
            );
            assert_eq!(data(mobs, second).bed, None);
            run_tick(mobs, &mut villages, cache, [first, second, scout], &[], 90);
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
                &mut villages,
                cache,
                [first, second, scout, newcomer],
                &[newcomer],
                91,
            );
            run_tick(
                mobs,
                &mut villages,
                cache,
                [first, second, scout, newcomer],
                &[],
                120,
            );
            assert_eq!(data(mobs, scout).bed, Some(late_bed));
            assert_eq!(data(mobs, newcomer).bed, None);
        });
    }

    #[test]
    fn distributes_beds_then_shares_one_bell_and_reserves_posts_on_the_next_pulse() {
        with_world("distribution", |cache, mobs| {
            let mut villages = Villages::default();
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
            run_tick(mobs, &mut villages, cache, ids, &ids, 1);
            run_tick(mobs, &mut villages, cache, ids, &[second], 2);
            run_tick(mobs, &mut villages, cache, ids, &[first, third], 3);
            assert_eq!(data(mobs, second).bed, None);
            run_tick(mobs, &mut villages, cache, ids, &[], 10);
            assert_eq!(data(mobs, second).bed, Some(left_bed));
            assert_eq!(data(mobs, first).bed, Some(right_bed));
            assert_eq!(data(mobs, third).bed, None);

            let bells = run_tick(mobs, &mut villages, cache, ids, &[], 30).map(|out| out.claimed);
            assert_eq!(bells, [Some(left_bell); 3]);
            assert_eq!(data(mobs, first).workstation, None);
            assert_eq!(data(mobs, second).workstation, None);
            assert!(run_tick(mobs, &mut villages, cache, ids, &[], 59)
                .iter()
                .all(|out| out.claimed.is_none()));
            // Postes tirés au hasard (`cx-jobs-pairs`) : trois postes différents, un par habitant.
            let jobs =
                run_tick(mobs, &mut villages, cache, ids, &[], 60).map(|out| out.claimed.unwrap());
            let mut taken = jobs.to_vec();
            taken.sort_unstable();
            assert_eq!(taken, [loom, composter, lectern]);

            let owner = jobs.iter().position(|&pos| pos == loom).unwrap();
            let [x, y, z] = loom;
            cache.set_block(x, y, z, BLOCKS.air);
            let angry = run_tick(mobs, &mut villages, cache, ids, &[], 61).map(|out| out.angry);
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
            let loss = run_tick(mobs, &mut villages, cache, ids, &[], 62).map(|out| out.angry);
            assert_eq!(loss, [false, true, false]);
            let bells = run_tick(mobs, &mut villages, cache, ids, &[], 90).map(|out| out.claimed);
            assert_eq!(bells, [Some(right_bell); 3]);
        });
    }

    fn village_of(mobs: &MobEntityManager, id: u64) -> Option<u64> {
        data(mobs, id)
            .life
            .dweller
            .village
            .map(|member| member.village)
    }

    fn move_to(mobs: &mut MobEntityManager, id: u64, position: [f32; 3]) {
        mobs.get_mut(id).unwrap().base.position = position;
    }

    /// Village fondé par un villageois seul : fondation au premier passage, prise au suivant.
    fn founder(
        cache: &mut ChunkCache,
        mobs: &mut MobEntityManager,
        villages: &mut Villages,
        bed: BlockPos,
    ) -> u64 {
        let villager = resident(mobs, bed[0] as f32 - 2.5, bed[2] as f32 + 0.5);
        place(cache, bed, "minecraft:bed");
        run_tick(mobs, villages, cache, [villager], &[villager], 1);
        run_tick(mobs, villages, cache, [villager], &[villager], 10);
        assert_eq!(data(mobs, villager).bed, Some(bed));
        villager
    }

    /// Bornes de BDS : lit ± 32 à l'horizontale, ± 12 en hauteur, puis chaque point pris, sans marge (`v-bounds`,
    /// `v-two`).
    #[test]
    fn bounds_start_around_the_bed_and_grow_to_each_claimed_point() {
        let mut village = Village::founded(1, [3, -60, 0]);
        assert_eq!((village.min, village.max), ([-29, -72, -32], [35, -48, 32]));
        village.include([43, -60, -80]);
        assert_eq!((village.min, village.max), ([-29, -72, -80], [43, -48, 32]));
    }

    /// Portée de 64 blocs autour des bornes, sur chaque axe (`join96`, `join97`, `vert`).
    #[test]
    fn residents_join_within_64_blocks_of_the_bounds() {
        with_world("reach", |cache, mobs| {
            let mut villages = Villages::default();
            let first = founder(cache, mobs, &mut villages, [3, -60, 0]);
            let near = resident(mobs, 0.5, 96.5);
            let far = resident(mobs, 0.5, 97.5);
            let high = resident(mobs, 40.5, 0.5);
            let higher = resident(mobs, -40.5, 0.5);
            move_to(mobs, high, [40.5, 16.0, 0.5]);
            move_to(mobs, higher, [-40.5, 17.0, 0.5]);
            let ids = [first, near, far, high, higher];
            run_tick(
                mobs,
                &mut villages,
                cache,
                ids,
                &[near, far, high, higher],
                11,
            );
            let village = village_of(mobs, first);
            assert!(village.is_some());
            assert_eq!(village_of(mobs, near), village);
            assert_eq!(village_of(mobs, far), None);
            assert_eq!(village_of(mobs, high), village);
            assert_eq!(village_of(mobs, higher), None);
        });
    }

    /// Un lit à 64 blocs des bornes entre dans le village, même découvert par un villageois hors de portée ;
    /// à 67 blocs, il fonde un village (`found96`, `found96m`, `found99`).
    #[test]
    fn bed_within_reach_of_a_village_joins_it_instead_of_founding_another() {
        with_world("founding", |cache, mobs| {
            let mut villages = Villages::default();
            let first = founder(cache, mobs, &mut villages, [3, -60, 0]);
            let member = resident(mobs, 0.5, 10.5);
            let outsider = resident(mobs, 0.5, 110.5);
            place(cache, [3, -60, 96], "minecraft:bed");
            let ids = [first, member, outsider];
            run_tick(mobs, &mut villages, cache, ids, &[member, outsider], 11);
            assert_eq!(villages.list.len(), 1);
            assert_eq!(village_of(mobs, outsider), None);
            run_tick(mobs, &mut villages, cache, ids, &[], 30);
            assert_eq!(data(mobs, member).bed, Some([3, -60, 96]));
            assert_eq!(villages.list[0].max[2], 96);
            // Bornes étendues jusqu'à 96 : le villageois à 110 rejoint le village à son passage suivant.
            run_tick(mobs, &mut villages, cache, ids, &[outsider], 31);
            assert_eq!(village_of(mobs, outsider), village_of(mobs, first));

            let settler = resident(mobs, 0.5, 225.5);
            place(cache, [3, -60, 227], "minecraft:bed");
            run_tick(mobs, &mut villages, cache, [settler], &[settler], 33);
            assert_eq!(villages.list.len(), 2);
            assert_eq!(village_of(mobs, settler), None);
        });
    }

    /// Le plus proche par le centre des bornes, le plus ancien à égalité (`closest`, `closest2`, `v-two`).
    #[test]
    fn closest_village_is_measured_from_the_center_of_its_bounds() {
        let mut villages = Villages::default();
        villages.found([3, -60, 0]);
        villages.get_mut(1).unwrap().include([3, -60, 128]);
        villages.found([3, -60, 220]);
        assert_eq!(villages.closest([0, -60, 148]), Some(2));

        let mut villages = Villages::default();
        villages.found([3, -60, 0]);
        villages.found([3, -60, 130]);
        assert_eq!(villages.closest([0, -60, 50]), Some(1));
        assert_eq!(villages.closest([0, -60, 65]), Some(1));
        assert_eq!(villages.closest([0, -60, 66]), Some(2));
    }

    /// Un habitant téléporté dans un autre village le rejoint et rend son lit ; loin de tout village, il garde
    /// le sien (`tpmig2`, `leave3`).
    #[test]
    fn resident_moves_to_a_closer_village_and_gives_back_its_bed() {
        with_world("migration", |cache, mobs| {
            let mut villages = Villages::default();
            let home = [3, -60, 0];
            let first = founder(cache, mobs, &mut villages, home);
            let other = resident(mobs, 0.5, 130.5);
            place(cache, [3, -60, 130], "minecraft:bed");
            run_tick(mobs, &mut villages, cache, [first, other], &[other], 11);
            run_tick(mobs, &mut villages, cache, [first, other], &[other], 20);
            let origin = village_of(mobs, first);

            move_to(mobs, first, [150.5, -60.0, 0.5]);
            run_tick(mobs, &mut villages, cache, [first, other], &[first], 21);
            assert_eq!(village_of(mobs, first), origin);
            assert_eq!(data(mobs, first).bed, Some(home));

            move_to(mobs, first, [5.5, -60.0, 130.5]);
            run_tick(mobs, &mut villages, cache, [first, other], &[first], 22);
            assert_eq!(village_of(mobs, first), village_of(mobs, other));
            assert_eq!(data(mobs, first).bed, None);
            // L'ancien lit reste enregistré, libre, dans le premier village.
            assert!(villages.registered(home));
        });
    }

    /// Le village disparaît avec son dernier lit, même avec une cloche et un poste pris ; l'habitant rend cloche et
    /// poste et garde son métier (`die`, `die2`, `die3`).
    #[test]
    fn village_without_bed_is_removed() {
        with_world("no-bed", |cache, mobs| {
            let mut villages = Villages::default();
            let bed = [3, -60, 0];
            place(cache, [3, -60, 3], "minecraft:bell");
            place(cache, [0, -60, 3], "minecraft:composter");
            let first = founder(cache, mobs, &mut villages, bed);
            run_tick(mobs, &mut villages, cache, [first], &[], 30);
            assert_eq!(data(mobs, first).bell, Some([3, -60, 3]));
            run_tick(mobs, &mut villages, cache, [first], &[], 60);
            assert_eq!(data(mobs, first).workstation, Some([0, -60, 3]));
            let [x, y, z] = bed;
            cache.set_block(x, y, z, BLOCKS.air);
            run_tick(mobs, &mut villages, cache, [first], &[], 90);
            assert!(villages.list.is_empty());
            assert_eq!(village_of(mobs, first), None);
            assert_eq!(data(mobs, first).bell, None);
            assert_eq!(data(mobs, first).workstation, None);
            assert_eq!(data(mobs, first).profession, Profession::Farmer);
        });
    }
}

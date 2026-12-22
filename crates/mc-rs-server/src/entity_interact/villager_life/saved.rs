//! What a village keeps out of the world: the points of its dwellers, its golems and its raid, on the disk or while
//! their chunk is unloaded. The keys are written by `crate::entity_storage::villages`.

use std::collections::{HashMap, HashSet};

use super::poi::{Kind, Membership, Point, Village, Villages};
use super::MobEntity;
use crate::mob_entities::MobEntityManager;

type BlockPos = [i32; 3];

/// Points pris par un habitant qui n'est pas dans le monde : relu du disque et pas encore chargé, ou parti
/// avec son chunk. Repris quand il revient (`restore_dweller`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HeldPoints {
    pub(super) village: u64,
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
    /// Iron golems of the village (second list of `DWELLERS`): `UniqueID` and block.
    pub(crate) golems: Vec<(i64, BlockPos)>,
    pub(crate) raid: Option<SavedRaid>,
}

impl Villages {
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
                golems: village
                    .golems
                    .iter()
                    .filter_map(|id| mobs.get(*id))
                    .filter(|golem| golem.health() > 0.0)
                    .map(|golem| (unique(golem.base.entity_unique_id), feet_of(golem)))
                    .chain(village.golems_away.iter().copied())
                    .collect(),
                raid: self.raids.saved(village.id, &unique),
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
                feet: feet_of(mob),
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
                golems: Vec::new(),
                golems_away: village.golems,
            });
            if let Some(raid) = village.raid {
                villages.raids.load(id, raid);
            }
        }
        villages
    }

    /// Villageois relu sous l'`UniqueID` `saved` : il reprend son village et ses points, si le village existe
    /// encore.
    pub(crate) fn restore_dweller(&mut self, saved: i64, mob: &mut MobEntity) {
        self.restore_golem(saved, mob);
        self.raids.restore_raider(saved, mob);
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
        self.stash_golem(saved, mob);
        if mob.state.raid.is_some() {
            self.raids
                .gone
                .insert(mob.base.entity_runtime_id, (saved, feet_of(mob)));
        }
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
                feet: feet_of(mob),
                bed: data.bed,
                bell: data.bell,
                work: data.workstation.map(|pos| Point {
                    pos,
                    kind: Kind::Work(data.profession),
                }),
            },
        );
    }

    /// The golem comes back to the village it defends.
    fn restore_golem(&mut self, saved: i64, mob: &MobEntity) {
        for village in &mut self.list {
            if let Some(i) = village.golems_away.iter().position(|(id, _)| *id == saved) {
                village.golems_away.remove(i);
                village.golems.push(mob.base.entity_runtime_id);
                return;
            }
        }
    }

    /// The golem leaves with its chunk and still counts for its village.
    fn stash_golem(&mut self, saved: i64, mob: &MobEntity) {
        let id = mob.base.entity_runtime_id;
        for village in &mut self.list {
            if let Some(i) = village.golems.iter().position(|golem| *golem == id) {
                village.golems.remove(i);
                village.golems_away.push((saved, feet_of(mob)));
                return;
            }
        }
    }

    pub(crate) fn raids_mut(&mut self) -> &mut RaidRecords {
        &mut self.raids
    }

    /// Whether a villager of the village `id` is out of the world, on the disk or gone with its chunk. One whose chunk
    /// gave its entities back (`returned`) without it no longer exists.
    pub(crate) fn has_villager_away(&self, id: u64, returned: impl Fn(BlockPos) -> bool) -> bool {
        self.away
            .values()
            .any(|held| held.village == id && !returned(held.feet))
    }
}

pub(crate) fn feet_of(mob: &MobEntity) -> BlockPos {
    mob.base.position.map(|value| value.floor() as i32)
}

/// Step of a saved raid. BDS 1.26.70.3 writes `State` 3 while a wave is fighting; its other values are not recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RaidStep {
    Preparing,
    Fighting,
    Cleared,
}

/// Raid in progress, kept with its village (`VILLAGE_*_RAID`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SavedRaid {
    /// Waves already spawned.
    pub(crate) spawned: u32,
    pub(crate) total_waves: u32,
    /// Raiders of the wave: saved `UniqueID` and block (third list of `DWELLERS`).
    pub(crate) raiders: Vec<(i64, BlockPos)>,
    /// Where the wave spawned.
    pub(crate) spawn: [f32; 3],
    pub(crate) wave_health: f32,
    pub(crate) step: RaidStep,
    /// Ticks spent in the step.
    pub(crate) ticks: u32,
}

/// What a village remembers of its raid between `crate::raid` and the disk.
#[derive(Debug, Default)]
pub(crate) struct RaidRecords {
    /// By village: the raid with its raiders out of the world, then the raiders in the world, by unique ID.
    current: HashMap<u64, (SavedRaid, Vec<(i64, BlockPos)>)>,
    /// Villages whose raid was read from the disk and is not running yet.
    loaded: Vec<u64>,
    /// Raiders gone with their chunk since the last raid tick: runtime ID, then saved `UniqueID` and block.
    pub(crate) gone: HashMap<u64, (i64, BlockPos)>,
    /// Raiders struck by a player: runtime ID, unique ID of the last player. Kept here because a mob leaves the world
    /// on the hit that kills it.
    pub(crate) struck: HashMap<u64, i64>,
    /// Raiders back in the world: village, saved `UniqueID`, runtime ID.
    pub(crate) back: Vec<(u64, i64, u64)>,
}

impl RaidRecords {
    fn load(&mut self, village: u64, raid: SavedRaid) {
        self.current.insert(village, (raid, Vec::new()));
        self.loaded.push(village);
    }

    pub(super) fn keep(&mut self, villages: &HashSet<u64>) {
        self.current.retain(|village, _| villages.contains(village));
    }

    /// Raids read from the disk, handed over once.
    pub(crate) fn take_loaded(&mut self) -> Vec<(u64, SavedRaid)> {
        std::mem::take(&mut self.loaded)
            .into_iter()
            .filter_map(|village| Some((village, self.current.get(&village)?.0.clone())))
            .collect()
    }

    /// Replaces the raids in progress with those of this tick.
    pub(crate) fn replace(
        &mut self,
        raids: impl Iterator<Item = (u64, SavedRaid, Vec<(i64, BlockPos)>)>,
    ) {
        self.current.clear();
        self.current
            .extend(raids.map(|(village, raid, live)| (village, (raid, live))));
        if self.current.is_empty() {
            self.struck.clear();
        }
    }

    fn saved(&self, village: u64, unique: &impl Fn(i64) -> i64) -> Option<SavedRaid> {
        let (raid, live) = self.current.get(&village)?;
        let mut raid = raid.clone();
        raid.raiders
            .extend(live.iter().map(|(id, feet)| (unique(*id), *feet)));
        Some(raid)
    }

    fn restore_raider(&mut self, saved: i64, mob: &MobEntity) {
        let village = self
            .current
            .iter()
            .find(|(_, (raid, _))| raid.raiders.iter().any(|(id, _)| *id == saved))
            .map(|(village, _)| *village);
        if let Some(village) = village {
            self.back.push((village, saved, mob.base.entity_runtime_id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A villager on the disk holds the defeat back only as long as its chunk has not come back without it.
    #[test]
    fn lost_villager_does_not_hold_the_raid() {
        let village = SavedVillage {
            uuid: uuid::Uuid::nil(),
            min: [-32, -72, -32],
            max: [32, -48, 32],
            dwellers: vec![SavedDweller {
                id: -7,
                feet: [20, -60, 4],
                bed: None,
                bell: None,
                work: None,
            }],
            golems: Vec::new(),
            raid: None,
        };
        let villages = Villages::restored(vec![village]);
        let id = villages.list[0].id;
        assert!(villages.has_villager_away(id, |_| false));
        assert!(villages.has_villager_away(id, |block| block != [20, -60, 4]));
        assert!(!villages.has_villager_away(id, |block| block == [20, -60, 4]));
    }
}

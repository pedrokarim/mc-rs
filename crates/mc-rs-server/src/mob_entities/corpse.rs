//! Bodies of dead mobs, until their RemoveActor.

use super::{MobEntity, MobEntityManager, MobKind};
use crate::mob_spawner::SpawnPlace;

/// Game ticks between the death of a mob and its RemoveActor. BDS 1.26.66.1: 1.06 s for a zombie killed with a sword
/// (survie-combat), 1.07 s for a skeleton killed by `/kill` (mobs_summon.json). Items drop at the death, XP when the
/// body goes.
pub(super) const CORPSE_TICKS: u32 = 20;

/// Body of a dead mob, removed after [`CORPSE_TICKS`].
pub struct Corpse {
    pub unique: i64,
    pub dimension: i32,
    /// RemoveActor to send.
    pub remove: Vec<u8>,
    pub dismount: Option<mc_rs_proto::packets::entity::EntityLink>,
    pub(super) ticks: u32,
    /// XP orb that appears when the body goes: position and amount.
    pub xp: Option<([f32; 3], u32)>,
    /// Slime that splits when the body goes: species, place of the death, size of the children.
    pub(super) split: Option<(MobKind, [f32; 3], u8)>,
    /// Mob that takes the place of the body (villager risen as a zombie villager, cured zombie villager).
    pub replacement: Option<Box<crate::zombification::Replacement>>,
    /// Death animation of the wither, explosion and loot at its end.
    pub wither: Option<Box<crate::mob_wither::Dying>>,
    /// The mob it was, for the caps of the natural spawner.
    pub kind: MobKind,
    pub place: Option<SpawnPlace>,
    pub position: [f32; 3],
}

impl Corpse {
    /// Plain body of `mob`, without XP.
    pub(super) fn of(mob: &MobEntity) -> Self {
        Self {
            unique: mob.base.entity_runtime_id as i64,
            dimension: mob.base.dimension,
            remove: mob.remove_packet(),
            dismount: None,
            ticks: CORPSE_TICKS,
            xp: None,
            split: None,
            replacement: None,
            wither: None,
            kind: mob.kind,
            place: mob.natural,
            position: mob.base.position,
        }
    }
}

impl MobEntityManager {
    pub fn corpses(&self) -> impl Iterator<Item = &Corpse> {
        self.corpses.iter()
    }
}

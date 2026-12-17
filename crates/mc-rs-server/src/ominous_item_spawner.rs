//! Ominous item spawner (`minecraft:ominous_item_spawner`), created by an ominous trial spawner above a player or one
//! of its mobs (`block/trial_spawner`). Measured on BDS 1.26.70.3 (`chambres-epreuve` suite): AddActor with the item
//! in metadata 16 and `ominous_item_spawner.spawn_item_begin`; `ominous_item_spawner.about_to_spawn_item` 36 ticks
//! before the item; then RemoveActor, the item and `ominous_item_spawner.spawn_item`. The delay is drawn between 60
//! and 120 ticks (Java `OminousItemSpawner.create`), which the BDS samples fit (82 to 119 ticks).

use mc_rs_proto::packets::player::MetadataValue;
use mc_rs_proto::packets::{packet_id, world::LevelSoundEvent};
use rand::Rng;

use mc_rs_proto::packets::player::ItemStack;

use crate::entity::EntityBase;
use crate::item_entities::PendingItemEntitySpawn;
use crate::projectile::{Projectile, ProjectileKind};

const ACTOR_TYPE: &str = "minecraft:ominous_item_spawner";
/// `about_to_spawn_item` comes this many ticks before the item.
const ABOUT_TO_SPAWN: i32 = 36;

/// Item released by a spawner, created by the main loop (projectile shot downward or item on the ground).
#[derive(Debug, Clone)]
pub struct Release {
    /// The spawner's identifier, carried by its `spawn_item` sound (0 before the spawner exists).
    pub unique_id: i64,
    pub dimension: i32,
    pub position: [f32; 3],
    pub item: ItemStack,
}

/// Packets for the players of a dimension.
pub type Broadcast = (i32, Vec<(u32, Vec<u8>)>);

pub struct OminousItemSpawner {
    base: EntityBase,
    item: ItemStack,
    age: i32,
    spawn_after: i32,
}

// shortcut: the spawner is not sent to a player who joins or comes in range during its 3 to 6 seconds, nor moved by
// `/tp`; to take up if it is ever given to the shared entity view.
#[derive(Default)]
pub struct OminousItemSpawnerManager {
    spawners: Vec<OminousItemSpawner>,
}

impl OminousItemSpawnerManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// New spawner at `position` holding `item`: its AddActor and `spawn_item_begin`.
    pub fn spawn(
        &mut self,
        dimension: i32,
        position: [f32; 3],
        item: ItemStack,
        rng: &mut impl Rng,
    ) -> Broadcast {
        let mut base = EntityBase::new(
            ACTOR_TYPE,
            "ominous_item_spawner",
            "",
            position,
            Vec::new(),
            metadata(&item),
        );
        base.dimension = dimension;
        let spawner = OminousItemSpawner {
            base,
            item,
            age: 0,
            spawn_after: rng.gen_range(60..=120),
        };
        let packets = vec![
            (packet_id::ADD_ACTOR, spawner.base.add_actor_packet()),
            sound(
                "ominous_item_spawner.spawn_item_begin",
                position,
                spawner.base.entity_unique_id,
            ),
        ];
        self.spawners.push(spawner);
        (dimension, packets)
    }

    /// Spawners as the command selectors see them (`object_entities.rs`).
    pub fn objects(&self) -> Vec<crate::object_entities::ObjectEntity> {
        self.spawners
            .iter()
            .map(|s| crate::object_entities::ObjectEntity {
                runtime_id: s.base.entity_runtime_id,
                actor_type: ACTOR_TYPE,
                position: s.base.position,
                dimension: s.base.dimension,
                size: [0.6, 1.8],
            })
            .collect()
    }

    /// `/kill`: RemoveActor, and the item never comes out.
    pub fn remove(&mut self, runtime_id: u64) -> Option<(i32, (u32, Vec<u8>))> {
        let i = self
            .spawners
            .iter()
            .position(|s| s.base.entity_runtime_id == runtime_id)?;
        let s = self.spawners.remove(i);
        Some((
            s.base.dimension,
            (packet_id::REMOVE_ACTOR, s.base.remove_packet()),
        ))
    }

    /// One game tick: sounds and removals to send, items to release.
    pub fn tick(&mut self) -> (Vec<Broadcast>, Vec<Release>) {
        let mut broadcasts = Vec::new();
        let mut releases = Vec::new();
        self.spawners.retain_mut(|s| {
            s.age += 1;
            let position = s.base.position;
            if s.age == s.spawn_after - ABOUT_TO_SPAWN {
                broadcasts.push((
                    s.base.dimension,
                    vec![sound(
                        "ominous_item_spawner.about_to_spawn_item",
                        position,
                        s.base.entity_unique_id,
                    )],
                ));
            }
            if s.age < s.spawn_after {
                return true;
            }
            broadcasts.push((
                s.base.dimension,
                vec![(packet_id::REMOVE_ACTOR, s.base.remove_packet())],
            ));
            releases.push(Release {
                unique_id: s.base.entity_unique_id,
                dimension: s.base.dimension,
                position,
                item: s.item.clone(),
            });
            false
        });
        (broadcasts, releases)
    }
}

/// What a released item becomes.
pub enum Released {
    Projectile(Box<Projectile>),
    /// Item on the ground, then the `spawn_item` sound for the players of the dimension.
    Item(PendingItemEntitySpawn, (u32, Vec<u8>)),
}

/// Java `OminousItemSpawner.spawnItem`: a projectile item is shot straight down, another item falls as an item
/// entity. BDS 1.26.70.3: the lingering potion leaves at 0.5 block per tick without spread, the arrow at about 1.1
/// with a small spread (Java `ProjectileItem.DispenseConfig` of the arrow: power 1.1, uncertainty 6).
// shortcut: tipped arrows leave as plain arrows (mc-rs arrows carry no potion), fire and wind charges fall as items
// (not seen in the captures); to take up with tipped arrows and with a capture of each charge.
pub fn release(r: Release, rng: &mut impl Rng) -> Released {
    let name = crate::item_registry::item_name_by_id(r.item.id).unwrap_or_default();
    let spawn_sound = sound("ominous_item_spawner.spawn_item", r.position, r.unique_id);
    let shot = match name {
        "minecraft:arrow" => {
            let spread = 0.0075 * 6.0;
            let mut g = || crate::block::redstone::dispenser::gaussian(rng) * spread;
            Some((ProjectileKind::Arrow, [g(), -1.1 + g(), g()], (0, false)))
        }
        "minecraft:lingering_potion" => Some((
            ProjectileKind::SplashPotion,
            [0.0, -0.5, 0.0],
            (r.item.meta as u16, true),
        )),
        _ => None,
    };
    match shot {
        Some((kind, motion, potion)) => {
            Released::Projectile(Box::new(Projectile::from_item_spawner(
                kind,
                r.position,
                motion,
                r.dimension,
                potion,
                vec![spawn_sound],
            )))
        }
        None => Released::Item(
            PendingItemEntitySpawn {
                item: r.item,
                position: r.position,
                velocity: [0.0; 3],
                dimension: r.dimension,
                pickup_delay: crate::item_entities::DEFAULT_PICKUP_DELAY,
                owner: crate::item_entities::NO_OWNER,
            },
            spawn_sound,
        ),
    }
}

/// Sound of the spawner: BDS 1.26.70.3 gives its identifier with an empty entity type.
fn sound(name: &'static str, position: [f32; 3], unique_id: i64) -> (u32, Vec<u8>) {
    let mut event = LevelSoundEvent::world_sound(name, position);
    event.actor_unique_id = unique_id;
    (packet_id::LEVEL_SOUND_EVENT, event.encode())
}

/// Metadata of the BDS 1.26.70.3 AddActor: those of an item on the ground, without collision nor gravity, no owner,
/// the item in key 16, key 17 at 104 and a 0.6 by 1.8 box.
fn metadata(item: &ItemStack) -> Vec<(u32, u32, MetadataValue)> {
    let mut meta = crate::entity::item_metadata(-1);
    for entry in meta.iter_mut() {
        match entry.0 {
            0 => entry.2 = MetadataValue::Long(0),
            53 => entry.2 = MetadataValue::Float(0.6),
            54 => entry.2 = MetadataValue::Float(1.8),
            _ => {}
        }
    }
    let mut nbt = Vec::new();
    let compound = crate::entity_storage::nbt::item(item).unwrap_or_default();
    mc_rs_nbt::write_nbt_network(&mut nbt, &mc_rs_nbt::NbtRoot::new("", compound));
    meta.push((16, 5, MetadataValue::Compound(nbt)));
    meta.push((17, 2, MetadataValue::Int(104)));
    meta.sort_by_key(|e| e.0);
    meta
}

#[cfg(test)]
mod tests {
    use super::*;

    /// BDS 1.26.70.3 timeline: `about_to_spawn_item` 36 ticks before the release, the item 60 to 120 ticks after
    /// the spawner appeared, then the spawner is gone.
    #[test]
    fn spawner_releases_its_item_on_time() {
        let mut manager = OminousItemSpawnerManager::new();
        let mut rng = rand::thread_rng();
        let (dimension, packets) = manager.spawn(0, [0.5, 206.52, 0.5], ItemStack::AIR, &mut rng);
        assert_eq!(dimension, 0);
        assert_eq!(packets[0].0, packet_id::ADD_ACTOR);
        let mut about = None;
        for tick in 1..=120 {
            let (broadcasts, releases) = manager.tick();
            let sounds = broadcasts
                .iter()
                .filter(|(_, p)| p[0].0 == packet_id::LEVEL_SOUND_EVENT)
                .count();
            if sounds > 0 {
                about = Some(tick);
            }
            if let Some(r) = releases.first() {
                assert!((60..=120).contains(&tick));
                assert_eq!(about, Some(tick - ABOUT_TO_SPAWN));
                assert_eq!(r.position, [0.5, 206.52, 0.5]);
                assert_eq!(manager.objects().len(), 0);
                return;
            }
            assert_eq!(manager.objects().len(), 1);
        }
        panic!("no item after 120 ticks");
    }

    #[test]
    fn kill_removes_the_spawner_without_its_item() {
        let mut manager = OminousItemSpawnerManager::new();
        manager.spawn(0, [0.0; 3], ItemStack::AIR, &mut rand::thread_rng());
        let id = manager.objects()[0].runtime_id;
        assert!(manager.remove(id).is_some());
        for _ in 0..120 {
            assert!(manager.tick().1.is_empty());
        }
    }
}

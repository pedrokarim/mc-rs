//! Items on the ground burnt by fire, soul fire and lava, measured on BDS 1.26.70.3 (`objets-brules`, `sacs/bruler`): the
//! item is flagged on fire in the tick its box enters the fire, and is gone three ticks later, two in lava. A bundle then
//! drops its content where it was, and the content burns in turn. Magma, campfires and cactus leave items whole.
// shortcut: an item of a block edge touches four fire blocks and goes in one tick in BDS, three here; to revisit if the
// tick of its removal shows in a comparison.

use mc_rs_proto::packets::player::entity_flags;
use mc_rs_proto::packets::player::{ItemStack, MetadataValue, SetActorData};

use super::{ItemEntity, PendingItemEntitySpawn, ITEM_HALF_WIDTH, ITEM_HEIGHT, NETWORK_Y_OFFSET};
use crate::world::chunk_cache::ChunkCache;

/// Heat that destroys an item, and what it takes per tick in fire and in lava.
const BURNT_HEAT: u8 = 6;
const FIRE_HEAT: u8 = 2;
const LAVA_HEAT: u8 = 3;

/// Heat a block gives per tick to what touches it.
pub fn block_heat(id: u32) -> u8 {
    match crate::block::state::short_name(id) {
        "fire" | "soul_fire" => FIRE_HEAT,
        "lava" | "flowing_lava" => LAVA_HEAT,
        _ => 0,
    }
}

/// Items that fire leaves whole (vanilla `fire_resistant`): netherite and ancient debris.
fn resists_fire(item: &ItemStack) -> bool {
    crate::item_registry::item_name_by_id(item.id)
        .is_some_and(|name| name.contains("netherite") || name == "minecraft:ancient_debris")
}

/// Heat of the hottest block the box of the item touches; a chunk out of memory gives none.
fn heat_around(entity: &ItemEntity, cache: &ChunkCache) -> u8 {
    let [x, y, z] = entity.position;
    let cells = |from: f32, to: f32| (from.floor() as i32)..=(to.floor() as i32);
    let mut hottest = 0;
    for bx in cells(x - ITEM_HALF_WIDTH, x + ITEM_HALF_WIDTH) {
        for by in cells(y, y + ITEM_HEIGHT) {
            for bz in cells(z - ITEM_HALF_WIDTH, z + ITEM_HALF_WIDTH) {
                hottest = hottest.max(cache.peek_block(bx, by, bz).map_or(0, block_heat));
            }
        }
    }
    hottest
}

impl ItemEntity {
    pub(super) fn is_burnt(&self) -> bool {
        self.heat >= BURNT_HEAT
    }

    /// One tick in or out of the fire, after the move; the SetActorData to send when the item starts or stops burning.
    pub(super) fn tick_fire(&mut self, cache: &ChunkCache) -> Option<Vec<u8>> {
        let was_burning = self.heat > 0;
        self.heat = match heat_around(self, cache) {
            heat if heat > 0 && !resists_fire(&self.item) => self.heat + heat,
            _ => 0,
        };
        (was_burning != (self.heat > 0)).then(|| {
            SetActorData {
                runtime_entity_id: self.entity_runtime_id,
                metadata: self
                    .metadata()
                    .into_iter()
                    .filter(|(key, ..)| *key == 0)
                    .collect(),
                tick: 0,
            }
            .encode()
        })
    }

    /// Metadata of the item, on fire or not.
    pub(super) fn metadata(&self) -> Vec<(u32, u32, MetadataValue)> {
        let mut metadata = crate::entity::item_metadata(self.owner);
        if self.heat > 0 {
            for (key, _, value) in &mut metadata {
                if let (0, MetadataValue::Long(flags)) = (*key, value) {
                    *flags |= entity_flags::ONFIRE;
                }
            }
        }
        metadata
    }

    /// Stacks a burnt bundle leaves, from its network position, with the motion of any dropped item.
    pub(super) fn burnt_content(&self) -> Vec<PendingItemEntitySpawn> {
        let [x, y, z] = self.position;
        crate::bundle::stored_content(&self.item)
            .into_iter()
            .map(|item| {
                PendingItemEntitySpawn::with_scatter(item, [x, y + NETWORK_Y_OFFSET, z])
                    .with_dimension(self.dimension)
            })
            .collect()
    }
}

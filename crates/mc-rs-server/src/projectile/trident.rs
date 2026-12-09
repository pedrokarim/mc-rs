//! Empalement et Canalisation, relevés sur BDS 1.26.66.1.

use mc_rs_proto::packets::player::ItemStack;

use crate::enchantments::EnchantmentKind;
use crate::item_extra_data::enchantment_level;
use crate::liquids::water_height_percent;
use crate::world::chunk_cache::ChunkCache;

use super::ray::{Aabb, Vec3};

/// BDS 1.26.66.1, trident témoin en mêlée sur un golem sans armure.
pub(crate) const MELEE_DAMAGE: f32 = 9.0;

/// Allay `onHitEntity` et relevé BDS : deux PV et demi par niveau sur une cible mouillée.
pub(crate) fn impaling_bonus(level: u8, cache: &ChunkCache, feet: Vec3, bounds: Aabb) -> f32 {
    let position = feet.map(|coordinate| coordinate.floor() as i32);
    let exposed_to_rain =
        cache.dimension() == 0 && cache.block_updates.rules.raining && cache.can_see_sky(position);
    if exposed_to_rain || touches_water(cache, bounds) {
        f32::from(level) * 2.5
    } else {
        0.0
    }
}

fn touches_water(cache: &ChunkCache, bounds: Aabb) -> bool {
    let [min_x, min_y, min_z] = bounds.min.map(|coordinate| coordinate.floor() as i32);
    let [max_x, max_y, max_z] = bounds.max.map(|coordinate| coordinate.ceil() as i32);
    (min_x..max_x).any(|x| {
        (min_y..max_y).any(|y| {
            (min_z..max_z).any(|z| {
                [cache.peek_block(x, y, z), cache.peek_liquid(x, y, z)]
                    .into_iter()
                    .flatten()
                    .filter_map(water_height_percent)
                    .any(|height| {
                        bounds.min[1] < f64::from(y) + 1.0 - f64::from(height - 1.0 / 9.0)
                    })
            })
        })
    })
}

/// BDS place l'éclair dans le bloc aux pieds de la cible (`cx-enchant-trident-thunder-bds`).
pub(super) fn channeling_position(
    item: &ItemStack,
    cache: &ChunkCache,
    feet: Vec3,
    thundering: bool,
) -> Option<[f32; 3]> {
    let position = feet.map(|coordinate| coordinate.floor() as i32);
    (thundering
        && cache.dimension() == 0
        && enchantment_level(item, EnchantmentKind::Channeling) > 0
        && cache.can_see_sky(position))
    .then(|| position.map(|coordinate| coordinate as f32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn impaling_requires_water_or_exposed_rain() {
        let mut cache = crate::block::testing::flat_cache("cx-trident-impaling");
        let y = crate::block::testing::ground(&mut cache);
        let feet = [0.5, f64::from(y), 0.5];
        let body = Aabb::of_entity(feet, 1.4, 2.7);

        assert_eq!(impaling_bonus(3, &cache, feet, body), 0.0);
        cache.block_updates.rules.raining = true;
        assert_eq!(impaling_bonus(3, &cache, feet, body), 7.5);
        cache.set_block(0, y + 4, 0, BLOCKS.stone);
        assert_eq!(impaling_bonus(3, &cache, feet, body), 0.0);
        cache.block_updates.rules.raining = false;
        cache.set_block(0, y, 0, BLOCKS.water);
        assert_eq!(impaling_bonus(5, &cache, feet, body), 12.5);
    }
}

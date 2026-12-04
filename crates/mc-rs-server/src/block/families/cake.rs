//! Gâteaux (PMMP `BaseCake`, `Cake`, `CakeWithCandle`) : posés sur un bloc qui n'est pas de l'air, mangés part par
//! part (2 de faim, 0,4 de saturation), bougie plantée dans un gâteau entier, allumée au briquet.

use crate::block::behavior::{Behavior, InteractContext, ItemChange, PlaceContext};
use crate::block::facing::Facing;
use crate::block::state;
use crate::block::world::{center, item_stack, BlockWorld};
use crate::world::block_registry::BLOCKS;

const MAX_BITES: i32 = 6;

fn bites(id: u32) -> i32 {
    state::get_int(id, "bite_counter").unwrap_or(0)
}

/// PMMP `BaseCake::canBeSupportedAt` : le bloc du dessous n'est pas de l'air.
fn supported(w: &BlockWorld, pos: [i32; 3]) -> bool {
    w.side(pos, Facing::Down) != BLOCKS.air
}

/// PMMP `Human::consumeObject` pour un gâteau : refusé sans faim (sauf en créatif ou en paisible), sinon
/// nourriture, son `burp` et part en moins (`getResidue`). `false` si le joueur ne peut pas manger.
fn eat(w: &mut BlockWorld, pos: [i32; 3], residue: u32, ctx: &mut InteractContext) -> bool {
    let Some(player) = ctx.player else {
        return false;
    };
    let peaceful = w.rules().difficulty == 0;
    if !(player.creative || player.hungry || peaceful) {
        return false;
    }
    ctx.food = Some((2, 0.4));
    let feet = [player.eyes[0], player.eyes[1] - 1.621, player.eyes[2]];
    w.sound("burp", feet);
    w.set(pos, residue);
    true
}

/// Gâteau (`bite_counter` 0 à 6).
pub struct Cake;

impl Behavior for Cake {
    fn can_be_placed_at(&self, w: &BlockWorld, ctx: &PlaceContext, _is_clicked: bool) -> bool {
        supported(w, ctx.replace_pos) && crate::block::behavior::can_be_replaced(ctx.replace_id)
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if !supported(w, pos) {
            w.break_naturally(pos);
        }
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        // PMMP `Cake::onInteract` : une bougie plantée dans un gâteau entier.
        if bites(id) == 0 {
            let item = ctx.item_short();
            let candle_cake = if item == "candle" {
                Some("minecraft:candle_cake".to_string())
            } else {
                item.strip_suffix("_candle")
                    .map(|color| format!("minecraft:{color}_candle_cake"))
            };
            if let Some(cake) = candle_cake.and_then(|name| state::default_state(&name)) {
                w.set(pos, cake);
                ctx.item_change = ItemChange::Consume(1);
                return true;
            }
        }
        // PMMP `Cake::getResidue` : une part de plus, de l'air après la septième.
        let residue = if bites(id) >= MAX_BITES {
            BLOCKS.air
        } else {
            state::with_int(id, "bite_counter", bites(id) + 1).unwrap_or(BLOCKS.air)
        };
        eat(w, pos, residue, ctx)
    }
}

/// Gâteau avec une bougie (`candle_cake`, `<couleur>_candle_cake`, `lit`).
pub struct CakeWithCandle;

impl Behavior for CakeWithCandle {
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if !supported(w, pos) {
            w.break_naturally(pos);
        }
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        let lit = state::get_bool(id, "lit").unwrap_or(false);
        if lit && ctx.face != Facing::Up {
            return true;
        }
        // PMMP `CandleTrait::onInteract` : allumée au briquet ou à la boule de feu, éteinte à main nue.
        match ctx.item_short() {
            "flint_and_steel" | "fire_charge" => {
                if lit {
                    return true;
                }
                if ctx.item_short() == "fire_charge" {
                    ctx.item_change = ItemChange::Consume(1);
                    // PMMP `BlazeShootSound` : LevelEvent `SOUND_BLAZE_SHOOT`.
                    w.level_event(1009, center(pos), 0);
                } else {
                    ctx.item_change = ItemChange::Damage(1);
                }
                w.sound("ignite", center(pos));
                if let Some(on) = state::with_bool(id, "lit", true) {
                    w.set(pos, on);
                }
                return true;
            }
            _ if ctx.item.is_air() => {
                if lit {
                    w.sound("extinguish.fire", center(pos));
                    if let Some(off) = state::with_bool(id, "lit", false) {
                        w.set(pos, off);
                    }
                }
                return true;
            }
            _ => {}
        }
        // PMMP `CakeWithCandle::getResidue` puis `onConsume` : gâteau entamé d'une part, la bougie tombe.
        let residue = state::default_state("minecraft:cake")
            .and_then(|cake| state::with_int(cake, "bite_counter", 1))
            .unwrap_or(BLOCKS.air);
        if !eat(w, pos, residue, ctx) {
            return false;
        }
        let candle = state::short_name(id)
            .strip_suffix("_cake")
            .unwrap_or("candle")
            .to_string();
        if let Some(item) = item_stack(&format!("minecraft:{candle}"), 1) {
            w.drop_item(center(pos), item);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, player, run};
    use mc_rs_proto::packets::player::ItemStack;

    fn interact(
        cache: &mut crate::world::chunk_cache::ChunkCache,
        pos: [i32; 3],
        item: &str,
    ) -> InteractContext {
        let stack = item_stack(item, 1).unwrap_or(ItemStack::AIR);
        let mut ctx = InteractContext::new(stack, item.to_string(), Facing::Up, [0.5, 1.0, 0.5]);
        ctx.player = Some(player(0.0));
        let id = block(cache, pos);
        crate::block::behavior::on_interact(&mut BlockWorld::new(cache), pos, id, &mut ctx);
        ctx
    }

    #[test]
    fn cake_is_eaten_bite_by_bite() {
        let mut cache = flat_cache("cake");
        let y = ground(&mut cache);
        let pos = [0, y, 0];
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:cake"));
        for expected in 1..=MAX_BITES {
            let ctx = interact(&mut cache, pos, "minecraft:air");
            assert_eq!(ctx.food, Some((2, 0.4)));
            assert_eq!(bites(block(&cache, pos)), expected);
        }
        interact(&mut cache, pos, "minecraft:air");
        assert_eq!(block(&cache, pos), BLOCKS.air);
    }

    #[test]
    fn candle_goes_on_a_whole_cake_and_lights() {
        let mut cache = flat_cache("candle-cake");
        let y = ground(&mut cache);
        let pos = [0, y, 0];
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:cake"));
        let ctx = interact(&mut cache, pos, "minecraft:red_candle");
        assert!(matches!(ctx.item_change, ItemChange::Consume(1)));
        assert_eq!(state::name(block(&cache, pos)), "minecraft:red_candle_cake");
        interact(&mut cache, pos, "minecraft:flint_and_steel");
        assert_eq!(state::get_bool(block(&cache, pos), "lit"), Some(true));
        // Sans rien dessous, le gâteau tombe en morceaux.
        cache.set_block(0, y - 1, 0, BLOCKS.air);
        run(&mut cache, 1);
        assert_eq!(block(&cache, pos), BLOCKS.air);
    }
}

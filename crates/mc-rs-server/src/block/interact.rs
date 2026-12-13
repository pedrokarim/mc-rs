//! Clic droit sur un bloc avec un item, port de PMMP `World::useItemOn` : interaction du bloc cliqué
//! (`Block::onInteract`), puis pose (`Item::getPlacementTransaction`, `Block::canBePlacedAt` / `place`,
//! `BlockTransaction::apply`, `onPostPlace`, son de pose).
//!
//! Ce qui relève de l'item lui-même (`Item::onInteractBlock` : seaux, briquet, œil de l'Ender) reste dans
//! `connection/`, appelé entre les deux étapes comme chez PMMP.

use mc_rs_proto::packets::player::ItemStack;
use mc_rs_proto::packets::world::LevelSoundEvent;

use super::behavior::{self, InteractContext, PlaceContext, PlayerView, Transaction};
use super::facing::Facing;
use super::state;
use super::world::BlockWorld;
use crate::world::block_registry::BLOCKS;

/// Bloc posé par un item, PMMP `Item::getBlock` : le bloc du même nom, sauf les items dont le bloc porte un
/// autre nom (graines, fruits plantables : `VanillaItems` / `ItemBlock`) et ceux qui ne se posent pas bien que
/// leur nom soit aussi celui d'un bloc (blé et betterave récoltés).
pub fn block_for_item(item_name: &str) -> Option<u32> {
    let short = item_name.strip_prefix("minecraft:").unwrap_or(item_name);
    let block = match short {
        // Récoltes : l'item et le bloc portent le même nom, l'item ne se pose pas.
        "wheat" | "beetroot" | "air" => return None,
        "wheat_seeds" => "wheat",
        "beetroot_seeds" => "beetroot",
        "carrot" => "carrots",
        "potato" => "potatoes",
        "melon_seeds" => "melon_stem",
        "pumpkin_seeds" => "pumpkin_stem",
        "sweet_berries" => "sweet_berry_bush",
        "cocoa_beans" => "cocoa",
        "sugar_cane" => "reeds",
        "bamboo" => "bamboo_sapling",
        "glow_berries" => "cave_vines",
        "torchflower_seeds" => "torchflower_crop",
        "pitcher_pod" => "pitcher_crop",
        "string" => "trip_wire",
        "redstone" => "redstone_wire",
        "repeater" => "unpowered_repeater",
        "comparator" => "unpowered_comparator",
        // Bannière murale choisie à la pose (`tiles::Banner`).
        "banner" => "standing_banner",
        // Panneaux : variante murale ou suspendue choisie à la pose (`sign::Sign`).
        sign if sign.ends_with("_sign") => {
            return super::sign::block_for_item(sign)
                .and_then(|block| state::default_state(&format!("minecraft:{block}")));
        }
        other => other,
    };
    state::default_state(block)
}

/// Contexte d'un clic droit sur un bloc.
#[derive(Debug, Clone)]
pub struct UseContext {
    pub clicked: [i32; 3],
    pub face: Facing,
    pub click: [f32; 3],
    pub item: ItemStack,
    pub item_name: String,
    pub player: PlayerView,
}

/// Résultat de l'étape « interaction du bloc ».
pub struct InteractOutcome {
    pub handled: bool,
    pub ctx: InteractContext,
}

/// Première étape de PMMP `useItemOn` : `onInteract` du bloc cliqué. En se baissant, seule la main vide
/// interagit (« opening doors is still possible when sneaking if using an empty hand »).
pub fn interact(w: &mut BlockWorld, use_ctx: &UseContext) -> InteractOutcome {
    let mut ctx = InteractContext::new(
        use_ctx.item.clone(),
        use_ctx.item_name.clone(),
        use_ctx.face,
        clamp_click(use_ctx.click),
    );
    ctx.player = Some(use_ctx.player);
    let clicked_id = w.get(use_ctx.clicked);
    if clicked_id == BLOCKS.air || !w.is_loaded(use_ctx.clicked) {
        return InteractOutcome {
            handled: false,
            ctx,
        };
    }
    let use_block = !use_ctx.player.sneaking || use_ctx.item.is_air();
    let handled = use_block && behavior::on_interact(w, use_ctx.clicked, clicked_id, &mut ctx);
    InteractOutcome { handled, ctx }
}

/// Résultat d'une pose.
#[derive(Debug, Clone)]
pub struct Placed {
    /// Blocs écrits (le premier est le bloc principal).
    pub blocks: Vec<([i32; 3], u32)>,
    /// Bloc remplacé à la position principale.
    pub replaced: u32,
}

fn clamp_click(click: [f32; 3]) -> [f32; 3] {
    click.map(|c| {
        if c.is_finite() {
            c.clamp(0.0, 1.0)
        } else {
            0.0
        }
    })
}

/// Transaction de pose sans l'appliquer (PMMP `Item::getPlacementTransaction`, deux essais : remplacer le bloc
/// cliqué, puis le bloc devant la face cliquée).
pub fn placement_transaction(
    w: &BlockWorld,
    use_ctx: &UseContext,
    block: u32,
) -> Option<(PlaceContext, Transaction)> {
    let clicked_id = w.get(use_ctx.clicked);
    let click = clamp_click(use_ctx.click);
    let attempts = [
        (use_ctx.clicked, Facing::Up),
        (use_ctx.face.side(use_ctx.clicked), use_ctx.face),
    ];
    for (replace_pos, face) in attempts {
        if !w.is_loaded(replace_pos) {
            continue;
        }
        let ctx = PlaceContext {
            item_name: use_ctx.item_name.clone(),
            block,
            replace_pos,
            replace_id: w.get(replace_pos),
            clicked_pos: use_ctx.clicked,
            clicked_id,
            face,
            click,
            player: Some(use_ctx.player),
        };
        let placer = behavior::placer(block);
        if !placer.can_be_placed_at(w, &ctx, replace_pos == use_ctx.clicked) {
            continue;
        }
        let mut tx = Transaction::default();
        if placer.place(w, &ctx, &mut tx) && !tx.blocks.is_empty() {
            return Some((ctx, tx));
        }
    }
    None
}

/// Applique une transaction de pose (PMMP `BlockTransaction::apply` puis `onPostPlace` et son de pose). Un bloc
/// qui peut contenir de l'eau, posé dans une source d'eau ou à la place d'un bloc gorgé d'eau, la garde dans la
/// seconde couche (BDS) ; sinon l'eau disparaît. Le son de pose porte `item_block`, l'état par défaut du bloc de
/// l'item, comme BDS (PMMP envoie l'état posé).
pub fn apply_placement(w: &mut BlockWorld, tx: &Transaction, item_block: u32) -> Placed {
    let replaced = tx.blocks.first().map_or(BLOCKS.air, |&(pos, _)| w.get(pos));
    for &(pos, id) in &tx.blocks {
        let existing = w.get(pos);
        let source = if crate::block_liquid::is_water_source(existing) {
            existing
        } else {
            w.get_liquid(pos)
        };
        w.set(pos, id);
        if source != BLOCKS.air && crate::block_liquid::can_contain_liquid(id) {
            w.set_liquid(pos, source);
        }
    }
    for &(pos, id) in &tx.blocks {
        if let Some(b) = behavior::of(id) {
            b.on_post_place(w, pos, id);
        }
    }
    if let Some(&(pos, id)) = tx.blocks.first() {
        // BDS joue la pose d'un panneau au coin du bloc, avec l'état posé, celle des autres blocs au centre, avec
        // l'état de l'objet (suites `panneaux`, `etageres`).
        if super::sign::is_sign(id) {
            let corner = [pos[0] as f32, pos[1] as f32, pos[2] as f32];
            w.block_sound_at(LevelSoundEvent::PLACE, corner, id);
        } else {
            w.block_sound(LevelSoundEvent::PLACE, pos, item_block);
        }
    }
    Placed {
        blocks: tx.blocks.clone(),
        replaced,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_place_their_crop() {
        assert_eq!(
            block_for_item("minecraft:wheat_seeds"),
            Some(BLOCKS.get("minecraft:wheat"))
        );
        assert_eq!(
            block_for_item("minecraft:carrot"),
            Some(BLOCKS.get("minecraft:carrots"))
        );
        assert_eq!(block_for_item("minecraft:wheat"), None);
        assert_eq!(block_for_item("minecraft:stone"), Some(BLOCKS.stone));
        assert_eq!(block_for_item("minecraft:diamond_sword"), None);
    }
}

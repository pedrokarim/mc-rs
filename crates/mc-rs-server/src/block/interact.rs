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
/// Objets qui posent un bloc d'un autre nom (sans `minecraft:`), lus dans les deux sens : pose
/// ([`block_for_item`]) et bloc choisi ([`picked_item`]).
const ITEM_BLOCK_NAMES: &[(&str, &str)] = &[
    ("wheat_seeds", "wheat"),
    ("beetroot_seeds", "beetroot"),
    ("carrot", "carrots"),
    ("potato", "potatoes"),
    ("melon_seeds", "melon_stem"),
    ("pumpkin_seeds", "pumpkin_stem"),
    ("sweet_berries", "sweet_berry_bush"),
    ("cocoa_beans", "cocoa"),
    ("sugar_cane", "reeds"),
    ("bamboo", "bamboo_sapling"),
    ("glow_berries", "cave_vines"),
    ("torchflower_seeds", "torchflower_crop"),
    ("pitcher_pod", "pitcher_crop"),
    ("string", "trip_wire"),
    ("redstone", "redstone_wire"),
    ("repeater", "unpowered_repeater"),
    ("comparator", "unpowered_comparator"),
    // Bannière murale choisie à la pose (`tiles::Banner`).
    ("banner", "standing_banner"),
];

pub fn block_for_item(item_name: &str) -> Option<u32> {
    let short = item_name.strip_prefix("minecraft:").unwrap_or(item_name);
    if let Some((_, block)) = ITEM_BLOCK_NAMES.iter().find(|(item, _)| *item == short) {
        return state::default_state(block);
    }
    let block = match short {
        // Récoltes : l'item et le bloc portent le même nom, l'item ne se pose pas.
        "wheat" | "beetroot" | "air" => return None,
        // L'objet pose l'état par défaut de BDS, celui de `/setblock`, quand il diffère du premier de la palette :
        // tige sur les six faces (`huge_mushroom_bits` 15), sable et gravier suspects `hanging` (`blocs-masse`,
        // harnais `vegetaux-2`).
        // shortcut: relevé sur ces trois blocs seulement ; les autres blocs de `block_defaults` (coffres, lichen,
        // améthyste, petite feuille tombante) choisissent leur état à la pose, à relever avant de les y ajouter.
        "mushroom_stem" | "suspicious_sand" | "suspicious_gravel" => return bds_default(short),
        // Panneaux : variante murale ou suspendue choisie à la pose (`sign::Sign`).
        sign if sign.ends_with("_sign") => {
            return super::sign::block_for_item(sign)
                .and_then(|block| state::default_state(&format!("minecraft:{block}")));
        }
        other => other,
    };
    state::default_state(block)
}

/// Objet du bloc choisi par le joueur (bouton du milieu), PMMP `Block::getPickedItem` : l'objet qui pose ce
/// bloc, avec l'état que l'objet pose (pierre, graines de blé pour le blé).
// shortcut: seuls les blocs dont l'objet porte le même nom ou figure dans `ITEM_BLOCK_NAMES` ont un objet ; les
// variantes allumées, murales ou doubles (four allumé, torche murale, double dalle, panneau mural) n'en ont pas, à
// relever sur BDS avec un harnais par famille
pub fn picked_item(block_runtime_id: u32) -> Option<ItemStack> {
    let name = BLOCKS.name_for(block_runtime_id)?;
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    let item = ITEM_BLOCK_NAMES
        .iter()
        .find(|(_, block)| *block == short)
        .map_or(short, |(item, _)| *item);
    let item = format!("minecraft:{item}");
    let id = crate::item_registry::network_id(&item)?;
    let block = block_for_item(&item)?;
    Some(ItemStack::new(id, 1, block as i32))
}

/// État que BDS 1.26.70.3 met dans le son de pose quand ce n'est ni l'état posé ni l'état de l'objet : l'état
/// par défaut de `/setblock` pour la stalactite et le pic de soufre (suspendus, quel que soit le sens de la pose ;
/// suites `appui`, harnais `joueur-sol-stalagmite`, et `blocs-masse`, harnais `cinabre-et-soufre`), le chapeau
/// (`huge_mushroom_bits` 14) pour les blocs de champignon brun et rouge, posés pourtant à 0 (`vegetaux-*`).
fn place_sound_state(id: u32) -> Option<u32> {
    match state::short_name(id) {
        "pointed_dripstone" | "sulfur_spike" => bds_default(state::name(id)),
        "brown_mushroom_block" | "red_mushroom_block" => {
            state::with_int(id, "huge_mushroom_bits", 14)
        }
        _ => None,
    }
}

/// État par défaut d'un bloc chez BDS, celui que pose `/setblock` sans état écrit.
fn bds_default(name: &str) -> Option<u32> {
    let (name, states) = crate::commands::names::placed_block(name, &[]);
    crate::world::block_state_lookup::resolve_states(&name, &states).ok()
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
        } else if state::short_name(id).ends_with("double_slab") && replaced != BLOCKS.air {
            // Dalle posée sur une dalle : le son porte l'état par défaut de la double dalle (`blocs-masse`,
            // harnais `doubles-dalles-*`).
            let double = state::default_state(state::name(id)).unwrap_or(id);
            w.block_sound(LevelSoundEvent::PLACE, pos, double);
        } else if super::support::places_with_sound(state::short_name(id))
            || super::families::oriented::is_mob_head(state::short_name(id))
        {
            // Tête et éventail de corail : l'état posé (tête tournée, éventail mort hors de l'eau), comme BDS
            // (`blocs-masse`, harnais `tetes` et `coraux-*`).
            w.block_sound(LevelSoundEvent::PLACE, pos, id);
            // Plante de corail morte : BDS joue la pose deux fois, dans le même tick (`coraux-*`).
            let short = state::short_name(id);
            if short.starts_with("dead_") && short.ends_with("_coral") {
                w.block_sound(LevelSoundEvent::PLACE, pos, id);
            }
        } else if matches!(state::short_name(id), "candle")
            || state::short_name(id).ends_with("_candle")
        {
            // Bougie posée : son d'objet utilisé sur un bloc, pas de pose (`blocs-masse`, harnais `bougies-*`).
            w.block_sound("item.use.on", pos, item_block);
        } else if let Some(sound) = place_sound_state(id) {
            w.block_sound(LevelSoundEvent::PLACE, pos, sound);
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
    fn picked_block_gives_the_item_that_places_it() {
        let stone = state::default_state("minecraft:stone").unwrap();
        let item = picked_item(stone).unwrap();
        assert_eq!(
            item.id,
            crate::item_registry::network_id("minecraft:stone").unwrap()
        );
        assert_eq!(item.block_runtime_id, stone as i32);
        let wheat = state::default_state("minecraft:wheat").unwrap();
        assert_eq!(
            picked_item(wheat).unwrap().id,
            crate::item_registry::network_id("minecraft:wheat_seeds").unwrap()
        );
        assert!(picked_item(state::default_state("minecraft:air").unwrap()).is_none());
    }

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

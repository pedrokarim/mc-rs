//! Blocs qu'un projectile casse en les touchant (règle `projectilesCanBreakBlocks`).
//!
//! Relevé sur BDS 1.26.70.3 (harnais `survie-regles/projectiles-cassent` et `projectiles-sans-casse`) : flèche,
//! boule de neige, œuf et charge de vent tirés par un distributeur, flèche et boule de neige du joueur, cassent le
//! pot décoré et la fleur de chorus ; la pointe de dripstone ne casse que sous le trident, le bourgeon d'améthyste
//! et la vitre résistent. La règle à faux, rien ne casse.

use super::state;
use super::world::{center, item_stack, BlockWorld};

/// Le projectile qui touche `pos` casse le bloc : `true` si le bloc est parti. `trident` : le projectile est un
/// trident lancé.
pub fn break_on_impact(w: &mut BlockWorld, pos: [i32; 3], trident: bool) -> bool {
    if !w.rules().projectiles_can_break_blocks {
        return false;
    }
    let id = w.get(pos);
    match state::short_name(id) {
        "decorated_pot" => {
            w.shatter_pot(pos);
            true
        }
        // shortcut: fleur de chorus et pointe de dripstone cassées d'un coup, seul le pot est relevé en deux temps
        // (`echafaudage/projectile-pot`), à relever sur BDS avec une fleur de chorus touchée
        "chorus_flower" => {
            w.break_naturally_now(pos);
            true
        }
        "pointed_dripstone" if trident => {
            w.break_naturally_now(pos);
            true
        }
        _ => false,
    }
}

/// Pot brisé (BDS 1.26.70.3, `echafaudage/projectile-pot` : particule de destruction au tick de l'impact, puis au
/// tick suivant le bloc retiré, quatre briques, son `shatter_pot` au coin du bloc avec son état) :
/// il lâche ses quatre faces, un tesson pour une face décorée et une brique pour une face nue, puis l'objet qu'il
/// contenait. Les tessons sont ceux de l'entité de bloc (`sherds`, posés par les structures) ; une face vide
/// (`""`) ou `minecraft:brick` est une brique, comme le pot sans tesson relevé sur BDS.
// shortcut: le pot à tessons brisé par un projectile n'est pas relevé sur BDS (la fabrication et la pose gardent les
// tessons depuis `tiles::decorated_pot_craft`), à faire dans un harnais qui fabrique le pot puis tire dessus
pub fn finish_shatter(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    let (faces, content) = match w.block_entity(pos) {
        Some(be) => (
            pot_faces(&be.extra_nbt),
            be.items.first().cloned().filter(|item| !item.is_air()),
        ),
        None => (pot_faces(&mc_rs_nbt::NbtCompound::new()), None),
    };
    if w.rules().do_tile_drops {
        for face in faces {
            if let Some(stack) = item_stack(&face, 1) {
                w.drop_item(center(pos), stack);
            }
        }
    }
    if let Some(item) = content {
        w.drop_item(center(pos), item);
    }
    w.remove_block_entity(pos);
    w.remove(pos);
    w.world_block_sound("shatter_pot", pos, id);
}

/// Les quatre faces d'un pot décoré, en noms d'objets : le tesson de chaque face de `sherds`, une brique pour une
/// face nue ou absente.
fn pot_faces(nbt: &mc_rs_nbt::NbtCompound) -> Vec<String> {
    let sherds = match nbt.get("sherds") {
        Some(mc_rs_nbt::NbtTag::List(list)) => list.as_slice(),
        _ => &[],
    };
    (0..4)
        .map(|i| match sherds.get(i) {
            Some(mc_rs_nbt::NbtTag::String(name)) if !name.is_empty() => name.clone(),
            _ => "minecraft:brick".to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{flat_cache, ground, run};
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn pot_and_dripstone_break_only_when_allowed() {
        let mut cache = flat_cache("projectile_hit");
        let y = ground(&mut cache);
        let pot = BLOCKS.get("minecraft:decorated_pot");
        let dripstone = BLOCKS.get("minecraft:pointed_dripstone");
        cache.set_block(0, y, 0, pot);
        cache.set_block(2, y, 0, dripstone);
        cache.block_updates.rules.projectiles_can_break_blocks = false;
        assert!(!break_on_impact(
            &mut BlockWorld::new(&mut cache),
            [0, y, 0],
            false
        ));
        assert_eq!(cache.get_block(0, y, 0), pot);

        cache.block_updates.rules.projectiles_can_break_blocks = true;
        assert!(!break_on_impact(
            &mut BlockWorld::new(&mut cache),
            [2, y, 0],
            false
        ));
        assert!(break_on_impact(
            &mut BlockWorld::new(&mut cache),
            [0, y, 0],
            false
        ));
        // Particule tout de suite, pot retiré au tick suivant.
        assert_eq!(cache.get_block(0, y, 0), pot);
        run(&mut cache, 1);
        assert_eq!(cache.get_block(0, y, 0), BLOCKS.air);
        assert_eq!(cache.block_updates.effects.drops.len(), 4);
        // La pointe de dripstone ne casse que sous le trident.
        assert!(break_on_impact(
            &mut BlockWorld::new(&mut cache),
            [2, y, 0],
            true
        ));
        assert_eq!(cache.get_block(2, y, 0), BLOCKS.air);
    }

    #[test]
    fn shattered_pot_drops_its_sherds() {
        use crate::block_entities::{BlockEntity, BlockEntityKind};
        use mc_rs_nbt::NbtTag;
        let mut cache = flat_cache("pot_sherds");
        let y = ground(&mut cache);
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:decorated_pot"));
        let mut be = BlockEntity::new(BlockEntityKind::DecoratedPot, [0, y, 0]);
        be.extra_nbt.insert(
            "sherds".into(),
            NbtTag::List(vec![
                NbtTag::String("minecraft:arms_up_pottery_sherd".into()),
                NbtTag::String("minecraft:brick".into()),
                NbtTag::String(String::new()),
                NbtTag::String("minecraft:skull_pottery_sherd".into()),
            ]),
        );
        cache.set_block_entity(be);
        cache.block_updates.rules.projectiles_can_break_blocks = true;
        assert!(break_on_impact(
            &mut BlockWorld::new(&mut cache),
            [0, y, 0],
            false
        ));
        run(&mut cache, 1);
        let names: Vec<&str> = cache
            .block_updates
            .effects
            .drops
            .iter()
            .filter_map(|(_, item)| crate::player::items::item_name(item))
            .collect();
        assert_eq!(
            names,
            [
                "minecraft:arms_up_pottery_sherd",
                "minecraft:brick",
                "minecraft:brick",
                "minecraft:skull_pottery_sherd"
            ]
        );
    }
}

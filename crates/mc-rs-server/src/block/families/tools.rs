//! Outils utilisés sur des blocs qui n'ont pas d'autre interaction : hache qui écorce (PMMP `Wood::onInteract`),
//! cire et hache sur le cuivre (PMMP `CopperTrait::onInteract`), cisailles sur une citrouille
//! (`Pumpkin::onInteract`). La houe et la pelle sont dans `ground` (herbe, terre).

use crate::block::behavior::{InteractContext, ItemChange};
use crate::block::state;
use crate::block::world::{center, BlockWorld};
use crate::world::block_registry::BLOCKS;

const OXIDATION: [&str; 4] = ["", "exposed_", "weathered_", "oxidized_"];

/// Bloc de cuivre décomposé : ciré, niveau d'oxydation (0 à 3), nom de base (`copper_block`, `cut_copper_slab`…).
#[derive(Debug, PartialEq)]
struct Copper {
    waxed: bool,
    level: usize,
    base: &'static str,
}

fn parse_copper(short: &'static str) -> Option<Copper> {
    let (waxed, rest) = match short.strip_prefix("waxed_") {
        Some(rest) => (true, rest),
        None => (false, short),
    };
    let (level, rest) = OXIDATION
        .iter()
        .enumerate()
        .skip(1)
        .find_map(|(i, prefix)| rest.strip_prefix(prefix).map(|r| (i, r)))
        .unwrap_or((0, rest));
    let base = if rest == "copper" {
        "copper_block"
    } else {
        rest
    };
    let is_copper = base.contains("copper") || base == "lightning_rod";
    if !is_copper || base.ends_with("_ore") || base == "raw_copper_block" {
        return None;
    }
    Some(Copper { waxed, level, base })
}

/// État du même bloc avec une autre cire ou oxydation, s'il existe dans la palette.
fn copper_state(id: u32, copper: &Copper) -> Option<u32> {
    let base = if copper.base == "copper_block" && (copper.waxed || copper.level > 0) {
        "copper"
    } else {
        copper.base
    };
    let waxed = if copper.waxed { "waxed_" } else { "" };
    state::convert(
        id,
        &format!("minecraft:{waxed}{}{base}", OXIDATION[copper.level]),
    )
}

/// Statistic of a copper block waxed or unwaxed by the player: numeric ID of the block before the change, as BDS
/// 1.26.70.3 sends it (`succes/cire-*`, `succes/decire-hache`).
// shortcut: copper blocks added after 1.21.50 (chest, golem statue, lantern, bars, chain) have no numeric ID in the
// table and send nothing; to measure on BDS with honeycomb on a copper chest.
fn copper_statistic(id: u32) -> Option<super::super::behavior::Statistic> {
    state::legacy_id(id).map(super::super::behavior::Statistic::WaxedOrUnwaxedCopper)
}

/// Interaction d'outil sur `id`, tentée quand le comportement du bloc n'a rien fait.
pub fn on_interact(w: &mut BlockWorld, pos: [i32; 3], id: u32, ctx: &mut InteractContext) -> bool {
    let short = state::short_name(id);
    let item = ctx.item_short().to_string();
    let is_axe = item.ends_with("_axe");

    if is_axe && !short.starts_with("stripped_") {
        if let Some(stripped) = state::convert(id, &format!("minecraft:stripped_{short}")) {
            // BDS 1.26.70.3 n'envoie pas de son au joueur qui écorce (suite `objets`, `outil-*_axe`).
            // shortcut: son retiré pour tous, seul le joueur qui agit est mesuré ; à relever avec `player2`.
            ctx.item_change = ItemChange::Damage(1);
            w.set(pos, stripped);
            return true;
        }
    }

    if let Some(copper) = parse_copper(short) {
        if !copper.waxed && item == "honeycomb" {
            if let Some(waxed) = copper_state(
                id,
                &Copper {
                    waxed: true,
                    ..copper
                },
            ) {
                // Pas de son pour le joueur qui cire chez BDS 1.26.70.3 (suite `objets`, `sur-bloc-honeycomb`).
                // shortcut: son retiré pour tous, seul le joueur qui agit est mesuré ; à relever avec `player2`.
                w.set(pos, waxed);
                ctx.item_change = ItemChange::Consume(1);
                ctx.statistic = copper_statistic(id);
                return true;
            }
        }
        if is_axe {
            let (new, sound) = if copper.waxed {
                (
                    copper_state(
                        id,
                        &Copper {
                            waxed: false,
                            ..copper
                        },
                    ),
                    "copper.wax.off",
                )
            } else if copper.level > 0 {
                let level = copper.level - 1;
                (copper_state(id, &Copper { level, ..copper }), "scrape")
            } else {
                (None, "")
            };
            if let Some(new) = new {
                w.set(pos, new);
                w.sound(sound, center(pos));
                ctx.item_change = ItemChange::Damage(1);
                // shortcut: scraping oxidation sends no statistic, not measured on BDS; to measure with an axe on
                // exposed copper.
                if copper.waxed {
                    ctx.statistic = copper_statistic(id);
                }
                return true;
            }
        }
    }

    if short == "pumpkin" && item == "shears" && ctx.face.is_horizontal() {
        let carved = ctx.face.cardinal_name().and_then(|dir| {
            state::with_str(
                BLOCKS.get("minecraft:carved_pumpkin"),
                "minecraft:cardinal_direction",
                dir,
            )
        });
        if let Some(carved) = carved {
            ctx.item_change = ItemChange::Damage(1);
            w.set(pos, carved);
            // Son au centre du bloc, sans état ni entité (BDS 1.26.70.3, suite `objets`, `outil-shears`).
            w.world_sound(
                mc_rs_proto::packets::world::LevelSoundEvent::PUMPKIN_CARVE,
                center(pos),
            );
            // Pas de graines avec `doTileDrops` à faux chez BDS 1.26.70.3 (suite `objets`, `outil-shears`).
            let seeds = crate::item_registry::network_id("minecraft:pumpkin_seeds")
                .filter(|_| w.rules().do_tile_drops);
            if let Some(seeds) = seeds {
                w.drop_item(
                    center(pos),
                    mc_rs_proto::packets::player::ItemStack {
                        id: seeds,
                        count: 1,
                        ..mc_rs_proto::packets::player::ItemStack::AIR
                    },
                );
            }
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::facing::Facing;
    use crate::block::testing::{block, flat_cache, ground, use_item};

    #[test]
    fn copper_names() {
        let c = parse_copper("waxed_exposed_cut_copper_slab").unwrap();
        assert_eq!((c.waxed, c.level, c.base), (true, 1, "cut_copper_slab"));
        let c = parse_copper("copper_block").unwrap();
        assert_eq!((c.waxed, c.level), (false, 0));
        assert!(parse_copper("copper_ore").is_none());
        assert!(parse_copper("stone").is_none());
        let block = BLOCKS.get("minecraft:copper_block");
        let waxed = copper_state(
            block,
            &Copper {
                waxed: true,
                level: 0,
                base: "copper_block",
            },
        )
        .unwrap();
        assert_eq!(state::name(waxed), "minecraft:waxed_copper");
        let old = copper_state(
            block,
            &Copper {
                waxed: false,
                level: 3,
                base: "copper_block",
            },
        )
        .unwrap();
        assert_eq!(state::name(old), "minecraft:oxidized_copper");
    }

    #[test]
    fn axe_strips_logs_and_scrapes_copper() {
        let mut cache = flat_cache("tools");
        let y = ground(&mut cache);
        let log = state::with_str(BLOCKS.get("minecraft:oak_log"), "pillar_axis", "x").unwrap();
        cache.set_block(0, y, 0, log);
        let ctx = use_item(
            &mut cache,
            "minecraft:iron_axe",
            [0, y, 0],
            Facing::Up,
            [0.5; 3],
            0.0,
        )
        .unwrap();
        assert!(matches!(ctx.item_change, ItemChange::Damage(1)));
        let stripped = block(&cache, [0, y, 0]);
        assert_eq!(state::name(stripped), "minecraft:stripped_oak_log");
        assert_eq!(state::get_str(stripped, "pillar_axis"), Some("x"));

        cache.set_block(1, y, 0, BLOCKS.get("minecraft:weathered_cut_copper"));
        use_item(
            &mut cache,
            "minecraft:honeycomb",
            [1, y, 0],
            Facing::Up,
            [0.5; 3],
            0.0,
        );
        assert_eq!(
            state::name(block(&cache, [1, y, 0])),
            "minecraft:waxed_weathered_cut_copper"
        );
        use_item(
            &mut cache,
            "minecraft:iron_axe",
            [1, y, 0],
            Facing::Up,
            [0.5; 3],
            0.0,
        );
        assert_eq!(
            state::name(block(&cache, [1, y, 0])),
            "minecraft:weathered_cut_copper"
        );
        use_item(
            &mut cache,
            "minecraft:iron_axe",
            [1, y, 0],
            Facing::Up,
            [0.5; 3],
            0.0,
        );
        assert_eq!(
            state::name(block(&cache, [1, y, 0])),
            "minecraft:exposed_cut_copper"
        );
    }

    #[test]
    fn shears_carve_a_pumpkin() {
        let mut cache = flat_cache("pumpkin");
        let y = ground(&mut cache);
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:pumpkin"));
        use_item(
            &mut cache,
            "minecraft:shears",
            [0, y, 0],
            Facing::North,
            [0.5, 0.5, 0.0],
            0.0,
        );
        let carved = block(&cache, [0, y, 0]);
        assert_eq!(state::name(carved), "minecraft:carved_pumpkin");
        assert_eq!(
            state::get_str(carved, "minecraft:cardinal_direction"),
            Some("north")
        );
        assert_eq!(cache.block_updates.take_effects().drops.len(), 1);
    }
}

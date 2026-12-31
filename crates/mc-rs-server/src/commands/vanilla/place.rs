//! /place uses the structure generator, not the saved templates of /structure.
use super::{CommandCx, Env, ParsedCommand};
use crate::world::block_registry::BLOCKS;
use crate::world::worldgen::structures::{placement, PlacementRequest};
use std::collections::HashSet;

pub fn place(env: &mut Env, cx: &mut CommandCx, p: &ParsedCommand) {
    let action = p.enum_value("action").unwrap_or_default();
    let at = super::block_position(cx, p, "pos")
        .or_else(|| super::block_position(cx, p, "position"))
        .unwrap_or_else(|| cx.origin.position.map(|f| f.floor() as i32));
    let result = match action {
        "structure" => build(
            env,
            at,
            PlacementRequest::Structure(
                p.text("structure").unwrap_or_default(),
                p.bool_enum("ignoreStartHeight").unwrap_or(false),
            ),
        ),
        "jigsaw" => build(
            env,
            at,
            PlacementRequest::Pool(
                p.text("pool").unwrap_or_default(),
                p.text("jigsawTarget").unwrap_or_default(),
                p.int("maxDepth").unwrap_or_default(),
            ),
        ),
        _ => feature(
            env,
            at,
            p.enum_value(action).unwrap_or_default(),
            action == "featurerule",
        ),
    };
    match result {
        Ok(()) => {
            cx.out.success("commands.place.success", vec![]);
            cx.out.count(1);
        }
        Err(key) => cx.out.error(key, vec![]),
    }
}

fn build(env: &mut Env, at: [i32; 3], request: PlacementRequest) -> Result<(), &'static str> {
    let mut loaded = HashSet::new();
    let (changes, tiles) = placement(env.rt.world_seed(), at, request, |[x, y, z]| {
        if loaded.insert((x >> 4, z >> 4)) && !env.rt.is_chunk_loaded(x, z) {
            return None;
        }
        Some(env.rt.world_block_at(x, y, z))
    })?;
    env.rt.set_blocks(&changes, true, false);
    env.rt.place_tiles(tiles);
    Ok(())
}

// shortcut: only the measured shrub and fungus, add terrain-specific generators with their own BDS cases.
fn feature(
    env: &mut Env,
    at @ [x, y, z]: [i32; 3],
    name: &str,
    rule: bool,
) -> Result<(), &'static str> {
    if !super::blocks::in_world(at) || !env.rt.is_chunk_loaded(x, z) {
        return Err("commands.place.chunknotloaded.error");
    }
    let soil = env.rt.world_block_at(x, y - 1, z);
    let (plant, valid) = match (rule, name) {
        (false, "minecraft:red_shrub_single_block_feature") => (
            "minecraft:red_shrub",
            crate::block::families::crops::is_dirt(soil),
        ),
        (false, "minecraft:warped_fungus_feature") => (
            "minecraft:warped_fungus",
            crate::block::state::short_name(soil) == "warped_nylium",
        ),
        _ => return Err("commands.generic.notimplemented"),
    };
    if !valid || env.rt.world_block_at(x, y, z) != BLOCKS.air {
        return Err("commands.place.invalidposition.error");
    }
    env.rt.set_blocks(&[(at, BLOCKS.get(plant))], false, false);
    Ok(())
}

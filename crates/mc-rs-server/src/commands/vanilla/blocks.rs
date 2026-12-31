//! Blocs : `/setblock`, `/fill`, `/clone`, `/testforblock`, `/testforblocks`.

use mc_rs_command::{ParsedCommand, StateValue};

use std::collections::HashMap;

use super::Env;
use crate::block::bed;
use crate::commands::context::CommandCx;
use crate::commands::names;
use crate::world::block_registry::BLOCKS;
use crate::world::block_state_lookup::{matches_block, resolve_states, BlockStateError};

/// Hauteurs constructibles de l'Overworld.
pub const MIN_Y: i32 = -64;
pub const MAX_Y: i32 = 319;
/// Volume maximal de `/fill`, `/clone` et `/testforblocks` (BDS).
pub const MAX_VOLUME: i64 = 32_768;

pub fn in_world(pos: [i32; 3]) -> bool {
    (MIN_Y..=MAX_Y).contains(&pos[1])
}

fn full_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.contains(':') {
        lower
    } else {
        format!("minecraft:{lower}")
    }
}

/// États écrits d'un argument `block states`, en texte.
pub fn written_states(parsed: &ParsedCommand, name: &str) -> Vec<(String, String)> {
    parsed
        .block_states(name)
        .unwrap_or_default()
        .iter()
        .map(|(key, value)| {
            let text = match value {
                StateValue::Bool(b) => b.to_string(),
                StateValue::Int(i) => i.to_string(),
                StateValue::String(s) => s.clone(),
            };
            (key.clone(), text)
        })
        .collect()
}

/// Bloc d'un argument et de ses états ; l'erreur de BDS rejoint la réponse.
pub fn block_arg(
    cx: &mut CommandCx,
    parsed: &ParsedCommand,
    name_arg: &str,
    states_arg: &str,
) -> Option<u32> {
    let name = full_name(parsed.text(name_arg)?);
    let (placed, states) =
        crate::commands::names::placed_block(&name, &written_states(parsed, states_arg));
    match resolve_states(&placed, &states) {
        Ok(id) => Some(id),
        Err(BlockStateError::State(key)) => {
            cx.out
                .error("commands.blockstate.stateError", vec![key, name]);
            None
        }
        Err(BlockStateError::Value(key)) => {
            cx.out
                .error("commands.blockstate.valueError", vec![key, name]);
            None
        }
        Err(BlockStateError::UnknownBlock) => {
            cx.out.error("commands.setblock.notFound", vec![name]);
            None
        }
    }
}

/// Block filter of an argument and its states. An unknown state is an error of BDS, as for a placed block.
pub fn filter_arg(
    cx: &mut CommandCx,
    parsed: &ParsedCommand,
    name_arg: &str,
    states_arg: &str,
) -> Option<(String, Vec<(String, String)>)> {
    block_arg(cx, parsed, name_arg, states_arg)?;
    let name = parsed.text(name_arg)?;
    Some(names::filtered_block(
        name,
        &written_states(parsed, states_arg),
    ))
}

/// Every chunk under the box is loaded.
pub fn chunks_loaded(env: &Env<'_>, min: [i32; 3], max: [i32; 3]) -> bool {
    (min[0] >> 4..=max[0] >> 4)
        .all(|x| (min[2] >> 4..=max[2] >> 4).all(|z| env.rt.is_chunk_loaded(x << 4, z << 4)))
}

/// Every chunk under the box is loaded, and its heights are in the world.
fn reachable(env: &Env<'_>, min: [i32; 3], max: [i32; 3]) -> bool {
    in_world(min) && in_world(max) && chunks_loaded(env, min, max)
}

/// Boîte entre deux coins (bornes incluses), et son volume.
fn bounds(a: [i32; 3], b: [i32; 3]) -> ([i32; 3], [i32; 3], i64) {
    let min = [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])];
    let max = [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])];
    let volume = (0..3)
        .map(|i| i64::from(max[i]) - i64::from(min[i]) + 1)
        .product();
    (min, max, volume)
}

/// Positions d'une boîte, dans l'ordre de BDS (x, puis y, puis z le plus rapide).
fn positions(min: [i32; 3], max: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    (min[0]..=max[0]).flat_map(move |x| {
        (min[1]..=max[1]).flat_map(move |y| (min[2]..=max[2]).map(move |z| [x, y, z]))
    })
}

/// `/setblock <position> <bloc> [états] [replace|destroy|keep]`.
pub fn setblock(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(pos) = super::block_position(cx, parsed, "position") else {
        return;
    };
    let Some(block) = block_arg(cx, parsed, "tileName", "blockStates") else {
        return;
    };
    if !env.rt.is_chunk_loaded(pos[0], pos[2]) {
        cx.out.error("commands.setblock.outOfWorld", Vec::new());
        return;
    }
    // État réellement posé par BDS (échelle tournée vers le bas : vers le sud, etc.).
    let block = crate::block::support::command_state(block);
    let below = env.rt.world_block_at(pos[0], pos[1] - 1, pos[2]);
    let block = crate::block::support::command_trip_wire(block, below);
    let block = crate::block::families::scaffolding::command_state(block, below);
    let block = crate::block::families::attached::command_torch_state(block, below);
    let block = crate::block::families::small_plants::hanging_moss_tip(block, below);
    let mode = parsed.enum_value("oldBlockHandling").unwrap_or("replace");
    let current = env.rt.world_block_at(pos[0], pos[1], pos[2]);
    // `destroy` réussit toujours, même sur un bloc identique ou de l'air (relevé sur BDS).
    let no_change = |cx: &mut CommandCx| cx.out.error("commands.setblock.noChange", Vec::new());
    let unchanged = current == block && mode != "destroy";
    if !in_world(pos) || unchanged || (mode == "keep" && current != BLOCKS.air) {
        return no_change(cx);
    }
    // Lit : la tête au bloc visé, le pied derrière. BDS refuse de le poser sur un lit, tête ou pied, quelle que
    // soit sa direction, sauf en `destroy` qui casse d'abord (relevé, `bds_bedcmd3`).
    let halves = bed::command_halves(pos, block);
    if halves.is_some() && mode != "destroy" && bed::is_bed(current) {
        cx.out.error("commands.setblock.failed", Vec::new());
        return;
    }
    let mut changes = halves.map_or_else(|| vec![(pos, block)], |h| h.to_vec());
    if let Some(upper) = crate::block::support::command_upper_half(pos, block) {
        if in_world(upper.0) {
            changes.push(upper);
        }
    }
    let changed = env.rt.set_blocks(&changes, false, mode == "destroy");
    // A dry column over air sends an air update but reports no change (BDS blocs-masse/techniques).
    if changed == 0 && mode != "destroy" && crate::block::families::bubble::is_column(block) {
        return no_change(cx);
    }
    cx.out.success("commands.setblock.success", Vec::new());
    cx.out.count(1);
}

/// `/fill <de> <à> <bloc> [états] [outline|hollow|destroy|keep]`,
/// `/fill <de> <à> <bloc> [états] replace [bloc remplacé] [états]`.
pub fn fill(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let (Some(from), Some(to)) = (
        super::block_position(cx, parsed, "from"),
        super::block_position(cx, parsed, "to"),
    ) else {
        return;
    };
    let (min, max, volume) = bounds(from, to);
    if volume > MAX_VOLUME {
        cx.out.error(
            "commands.fill.tooManyBlocks",
            vec![volume.to_string(), MAX_VOLUME.to_string()],
        );
        return;
    }
    if !reachable(env, min, max) {
        cx.out.error("commands.fill.outOfWorld", Vec::new());
        return;
    }
    let Some(block) = block_arg(cx, parsed, "tileName", "blockStates") else {
        return;
    };
    let block = crate::block::support::command_state(block);
    // Un échafaudage posé par `/fill` est recalculé à l'écriture (`scaffolding::after_fill`).
    let mode = parsed.enum_value("oldBlockHandling").unwrap_or("replace");
    let filter = if parsed.has("replaceTileName") {
        let Some(filter) = filter_arg(cx, parsed, "replaceTileName", "replaceBlockStates") else {
            return;
        };
        Some(filter)
    } else {
        None
    };
    let on_shell = |p: [i32; 3]| (0..3).any(|i| p[i] == min[i] || p[i] == max[i]);
    let mut changes = Vec::new();
    // Blocs déjà prévus par cette commande : BDS pose dans l'ordre, et le pied d'un lit peut tomber sur une
    // cible suivante.
    let mut planned: HashMap<[i32; 3], u32> = HashMap::new();
    let mut beds_placed = 0u32;
    let mut unfillable = None;
    for pos in positions(min, max) {
        let target = match mode {
            "outline" if !on_shell(pos) => continue,
            "hollow" if !on_shell(pos) => BLOCKS.air,
            _ => block,
        };
        let current = match planned.get(&pos) {
            Some(&id) => id,
            None => env.rt.world_block_at(pos[0], pos[1], pos[2]),
        };
        if mode == "keep" && current != BLOCKS.air {
            continue;
        }
        if let Some((name, states)) = &filter {
            if !matches_block(current, name, states) {
                continue;
            }
        }
        match bed::command_halves(pos, target) {
            Some(halves) => {
                // Une cible qui porte déjà un lit arrête BDS, qui garde ce qu'il a déjà posé (relevé,
                // `bds_bedcmd5` : lits vers l'ouest, le premier pied tombe sur la deuxième cible).
                if mode != "destroy" && bed::is_bed(current) {
                    unfillable = Some(pos);
                    break;
                }
                for (p, id) in halves {
                    planned.insert(p, id);
                    changes.push((p, id));
                }
                beds_placed += 1;
            }
            None => {
                planned.insert(pos, target);
                changes.push((pos, target));
            }
        }
    }
    let mut changed = env.rt.set_blocks(&changes, true, mode == "destroy");
    if let Some(pos) = unfillable {
        // shortcut: paramètres lus dans la console de BDS (« Cannot fill block 'Bed' at 1, -60, 10 »), pas
        // dans un CommandOutput ; à vérifier au banc de parité (suite commandes) quand il rejouera un lit.
        cx.out.error(
            "commands.fill.unfillable",
            vec![
                names::block_key("minecraft:bed"),
                format!("{}, {}, {}", pos[0], pos[1], pos[2]),
            ],
        );
        return;
    }
    if beds_placed > 0 {
        // BDS compte les cibles, pas les pieds (relevé : 3 pour trois lits).
        changed = beds_placed;
    } else if mode == "destroy" {
        // BDS compte chaque bloc posé qui n'est pas de l'air, changé ou non : pierre sur pierre
        // compte, de l'air sur de la pierre ne compte pas (relevé, suite probe2).
        changed = changes.iter().filter(|(_, b)| *b != BLOCKS.air).count() as u32;
    }
    if changed == 0 {
        // BDS signale l'absence de changement par la clé de réussite, en erreur.
        cx.out.error("commands.fill.success", vec!["0".to_string()]);
        return;
    }
    cx.out
        .success("commands.fill.success", vec![changed.to_string()]);
    cx.out.count(1);
}

/// `/clone <début> <fin> <destination> [replace|masked] [normal|force|move]`,
/// `/clone … filtered <normal|force|move> <bloc> [états]`.
pub fn clone(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let (Some(begin), Some(end), Some(dest)) = (
        super::block_position(cx, parsed, "begin"),
        super::block_position(cx, parsed, "end"),
        super::block_position(cx, parsed, "destination"),
    ) else {
        return;
    };
    let (min, max, volume) = bounds(begin, end);
    let size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
    let dest_max = [dest[0] + size[0], dest[1] + size[1], dest[2] + size[2]];
    let mask = parsed.enum_value("maskMode").unwrap_or("replace");
    let clone_mode = parsed.enum_value("cloneMode").unwrap_or("normal");
    // BDS 1.26.70.3 checks the overlap, then the world, then the volume (`clone-2`).
    let overlaps = (0..3).all(|i| min[i] <= dest_max[i] && dest[i] <= max[i]);
    if overlaps && clone_mode != "force" {
        cx.out.error("commands.clone.noOverlap", Vec::new());
        return;
    }
    if !reachable(env, min, max) || !reachable(env, dest, dest_max) {
        cx.out.error("commands.generic.outOfWorld", Vec::new());
        return;
    }
    if volume > MAX_VOLUME {
        cx.out.error(
            "commands.clone.tooManyBlocks",
            vec![volume.to_string(), MAX_VOLUME.to_string()],
        );
        return;
    }
    let filter = if mask == "filtered" {
        if !parsed.has("tileName") {
            cx.out.error("commands.clone.filtered.error", Vec::new());
            return;
        }
        let Some(filter) = filter_arg(cx, parsed, "tileName", "blockStates") else {
            return;
        };
        Some(filter)
    } else {
        None
    };
    // Lecture complète de la source avant toute écriture (régions qui se chevauchent avec `force`).
    let mut copies = Vec::new();
    for pos in positions(min, max) {
        let block = env.rt.world_block_at(pos[0], pos[1], pos[2]);
        let keep = match (&filter, mask) {
            (Some((name, states)), _) => matches_block(block, name, states),
            (None, "masked") => block != BLOCKS.air,
            _ => true,
        };
        if keep {
            let offset = [pos[0] - min[0], pos[1] - min[1], pos[2] - min[2]];
            copies.push((
                pos,
                [
                    dest[0] + offset[0],
                    dest[1] + offset[1],
                    dest[2] + offset[2],
                ],
                block,
            ));
        }
    }
    if copies.is_empty() {
        cx.out.error("commands.clone.failed", Vec::new());
        return;
    }
    let mut changes: Vec<([i32; 3], u32)> = Vec::new();
    if clone_mode == "move" {
        let targets: std::collections::HashSet<[i32; 3]> =
            copies.iter().map(|(_, to, _)| *to).collect();
        changes.extend(
            copies
                .iter()
                .filter(|(from, _, _)| !targets.contains(from))
                .map(|(from, _, _)| (*from, BLOCKS.air)),
        );
    }
    changes.extend(copies.iter().map(|(_, to, block)| (*to, *block)));
    env.rt.set_blocks(&changes, true, false);
    // BDS compte les blocs copiés, même ceux qui ne changent pas.
    cx.out
        .success("commands.clone.success", vec![copies.len().to_string()]);
    cx.out.count(1);
}

/// Identifiant d'un runtime ID de la palette.
fn identifier(block: u32) -> String {
    BLOCKS
        .name_for(block)
        .unwrap_or("minecraft:air")
        .to_string()
}

/// `/testforblock <position> <bloc> [états]`.
pub fn testforblock(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(pos) = super::block_position(cx, parsed, "position") else {
        return;
    };
    if !in_world(pos) {
        cx.out.error("commands.testforblock.outOfWorld", Vec::new());
        return;
    }
    let name = full_name(parsed.text("tileName").unwrap_or_default());
    let states = written_states(parsed, "blockStates");
    let current = env.rt.world_block_at(pos[0], pos[1], pos[2]);
    let coords: Vec<String> = pos.iter().map(i32::to_string).collect();
    if matches_block(current, &name, &states) {
        cx.out.success("commands.testforblock.success", coords);
        cx.out.count(1);
    } else if matches_block(current, &name, &[]) {
        cx.out.error("commands.testforblock.failed.data", coords);
    } else {
        let mut params = coords;
        params.push(names::block_key(&identifier(current)));
        params.push(names::block_key(&name));
        cx.out.error("commands.testforblock.failed.tile", params);
    }
}

/// `/testforblocks <début> <fin> <destination> [masked|all]`.
pub fn testforblocks(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let (Some(begin), Some(end), Some(dest)) = (
        super::block_position(cx, parsed, "begin"),
        super::block_position(cx, parsed, "end"),
        super::block_position(cx, parsed, "destination"),
    ) else {
        return;
    };
    let (min, max, volume) = bounds(begin, end);
    if volume > MAX_VOLUME {
        cx.out.error(
            "commands.compare.tooManyBlocks",
            vec![volume.to_string(), MAX_VOLUME.to_string()],
        );
        return;
    }
    let masked = parsed.enum_value("mode") == Some("masked");
    let mut compared = 0u32;
    for pos in positions(min, max) {
        let source = env.rt.world_block_at(pos[0], pos[1], pos[2]);
        if masked && source == BLOCKS.air {
            continue;
        }
        let other = [
            dest[0] + pos[0] - min[0],
            dest[1] + pos[1] - min[1],
            dest[2] + pos[2] - min[2],
        ];
        if env.rt.world_block_at(other[0], other[1], other[2]) != source {
            cx.out.error("commands.compare.failed", Vec::new());
            return;
        }
        compared += 1;
    }
    cx.out
        .success("commands.compare.success", vec![compared.to_string()]);
    cx.out.count(1);
}

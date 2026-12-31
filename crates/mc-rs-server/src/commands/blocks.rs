//! Command blocks, measured on BDS 1.26.70.3 (suite command-blocks).
use super::*;
use crate::block::{facing::Facing, redstone, state, world::BlockWorld};
use crate::block_entities::{BlockEntity, BlockEntityKind};
use mc_rs_nbt::{NbtCompound, NbtTag};
use std::collections::HashSet;

type Pos = [i32; 3];
pub(crate) const MODES: [&str; 3] = [
    "minecraft:command_block",
    "minecraft:repeating_command_block",
    "minecraft:chain_command_block",
];

pub(crate) fn on_change(world: &mut BlockWorld, pos: Pos, old: u32) {
    if MODES.contains(&state::name(old))
        && !MODES.contains(&state::name(world.get(pos)))
        && world
            .block_entity(pos)
            .is_some_and(|b| b.kind == BlockEntityKind::CommandBlock)
    {
        world.remove_block_entity(pos);
    }
}

fn flag(nbt: &NbtCompound, key: &str) -> bool {
    nbt.get(key).and_then(NbtTag::as_byte) == Some(1)
}

fn count(tile: &BlockEntity) -> i32 {
    tile.extra_nbt
        .get("SuccessCount")
        .and_then(NbtTag::as_int)
        .unwrap_or_default()
}

struct Step {
    command: String,
    name: String,
    next: Pos,
    allowed: bool,
    track: bool,
}

fn step(cache: &mut ChunkCache, pos: Pos, chain: bool, tick: u64) -> Option<Step> {
    let id = cache.peek_block(pos[0], pos[1], pos[2])?;
    let mode = MODES.iter().position(|&n| n == state::name(id))?;
    if (mode == 2) != chain {
        return None;
    }
    let tile = cache.block_entity(pos)?;
    if tile.kind != BlockEntityKind::CommandBlock {
        return None;
    }
    let n = &tile.extra_nbt;
    let automatic = flag(n, "auto");
    let was_active = flag(n, "powered");
    let delay = n
        .get("TickDelay")
        .and_then(NbtTag::as_int)
        .unwrap_or(0)
        .max(0) as u64;
    let first = flag(n, "ExecuteOnFirstTick");
    let due = tile.command_due;
    let active = automatic || redstone::is_powered(&BlockWorld::new(cache), pos);
    if active != was_active {
        cache
            .block_entity_mut(pos)?
            .extra_nbt
            .insert("powered".into(), NbtTag::Byte(active.into()));
    }
    if !chain {
        if !active {
            if was_active {
                cache.block_entity_mut(pos)?.command_due = None;
            }
            return None;
        }
        if !was_active && delay > 0 && (mode == 0 || !first) {
            cache.block_entity_mut(pos)?.command_due = Some(tick.saturating_add(delay));
            return None;
        }
        if was_active && due.is_none_or(|t| tick < t) && (mode == 0 || due.is_some()) {
            return None;
        }
        cache.block_entity_mut(pos)?.command_due =
            (mode == 1).then(|| tick.saturating_add(delay.max(1)));
    }
    let tile = cache.block_entity(pos)?;
    let n = &tile.extra_nbt;
    let facing = Facing::from_index(state::get_int(id, "facing_direction")?)?;
    let allowed = active
        && (!flag(n, "conditionalMode")
            || cache
                .block_entity(facing.opposite().side(pos))
                .is_some_and(|b| b.kind == BlockEntityKind::CommandBlock && count(b) > 0));
    Some(Step {
        command: n.get("Command")?.as_string()?.to_owned(),
        name: tile
            .custom_name
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "@".into()),
        next: facing.side(pos),
        allowed,
        track: flag(n, "TrackOutput"),
    })
}

fn feedback(rt: &mut ExecutionContext, name: &str, out: &CommandOutputBuffer) {
    if !rt.server_state.game_rules.bool("commandBlockOutput") {
        return;
    }
    let recipients: Vec<_> = rt
        .connections
        .iter()
        .filter(|(_, c)| c.is_in_game() && c.is_op)
        .map(|(a, _)| *a)
        .collect();
    for line in &out.lines {
        let msg = serde_json::json!({"rawtext":[{"text":"§7§o["},{"translate":format!("{name}§r")},{"text":": "},
            vanilla::translation(&line.message,&line.params),{"text":"]"}]});
        let data = encode_text(text_type::OBJECT, "", &format!("{msg}\n"), "");
        for &addr in &recipients {
            rt.send_packet(addr, packet_id::TEXT, &data);
        }
    }
}

fn run(rt: &mut ExecutionContext, start: Pos, tick: u64) {
    let limit = rt
        .server_state
        .game_rules
        .int("maxCommandChainLength")
        .max(0);
    let mut pos = start;
    let mut seen = HashSet::new();
    for depth in 0..=limit {
        if !seen.insert(pos) || !rt.server_state.game_rules.bool("commandBlocksEnabled") {
            break;
        }
        let Some(s) = rt
            .chunk_cache
            .lock()
            .ok()
            .and_then(|mut cache| step(&mut cache, pos, depth != 0, tick))
        else {
            break;
        };
        let mut origin = ExecOrigin::console(OriginKind::Block, pos.map(|x| x as f64 + 0.5));
        origin.name = s.name.clone();
        origin.permission_level = 1;
        origin.is_op = false;
        let mut cx = CommandCx::new(origin);
        if s.allowed && !s.command.is_empty() {
            engine::run_line(rt.command_system, rt, &mut cx, &s.command);
            feedback(rt, &s.name, &cx.out);
        }
        if let Ok(mut cache) = rt.chunk_cache.lock() {
            if let Some(tile) = cache
                .block_entity_mut(pos)
                .filter(|b| b.kind == BlockEntityKind::CommandBlock)
            {
                let n = &mut tile.extra_nbt;
                n.insert(
                    "SuccessCount".into(),
                    NbtTag::Int(cx.out.success_count as i32),
                );
                n.insert("LastExecution".into(), NbtTag::Long(tick as i64));
                n.insert("conditionMet".into(), NbtTag::Byte(s.allowed.into()));
                if s.track {
                    if let Some(line) = cx.out.lines.last() {
                        n.insert("LastOutput".into(), NbtTag::String(line.message.clone()));
                        n.insert(
                            "LastOutputParams".into(),
                            NbtTag::List(line.params.iter().cloned().map(NbtTag::String).collect()),
                        );
                    }
                }
            }
        }
        pos = s.next;
    }
}

// shortcut: only loaded Overworld chunks near players, extend with dimension-specific command runtimes and ticking areas.
pub(super) fn tick(rt: &mut ExecutionContext) {
    if !rt.server_state.allow_cheats || !rt.server_state.game_rules.bool("commandBlocksEnabled") {
        return;
    }
    let mut chunks = HashSet::new();
    for c in rt
        .connections
        .values()
        .filter(|c| c.is_in_game() && Arc::ptr_eq(&c.chunk_cache_handle(), rt.chunk_cache))
    {
        let [x, _, z] = c.feet_position().map(|f| (f.floor() as i32).div_euclid(16));
        for cx in x - 4..=x + 4 {
            for cz in z - 4..=z + 4 {
                chunks.insert((cx, cz));
            }
        }
    }
    if chunks.is_empty() {
        return;
    }
    let Ok(cache) = rt.chunk_cache.lock() else {
        return;
    };
    let mut positions = cache.block_entity_positions(
        &chunks.into_iter().collect::<Vec<_>>(),
        &[BlockEntityKind::CommandBlock],
    );
    drop(cache);
    positions.sort_unstable();
    for pos in positions {
        run(rt, pos, rt.server_state.command_state.game_tick);
    }
}

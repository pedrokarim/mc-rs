//! Suspicious sand and gravel cleaned with a brush, as BDS 1.26.70.3 does it (suite `pinceau`). The measurements
//! follow Java `BrushableBlockEntity`:
//!
//! - a stroke counts at most once every 10 game ticks (`coolDownEndsAtTick`); a stroke in between only pushes back
//!   the reset;
//! - `brushed_progress` is 1 from the first counted stroke, 2 from the third, 3 from the sixth, and the tenth ends
//!   the brushing: `LevelEvent` 2021 with the brushed state, then the block turns into sand or gravel;
//! - 40 ticks after the last stroke the count loses 2, then 2 more every 4 ticks down to 0 (`checkReset`, checked
//!   every 2 ticks by a scheduled update);
//! - BDS sends the block and the tile (`BrushableBlock`: `brush_count`, `brush_direction`, `type`) only when the
//!   progress changes.
//!
//! The counters are saved in the tile like BDS does; the two deadlines live in memory only, as in Java.

use mc_rs_nbt::NbtTag;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::world::LevelSoundEvent;

use super::behavior::Behavior;
use super::state;
use super::world::{center, BlockWorld};
use crate::block_entities::{BlockEntity, BlockEntityKind, PendingLoot};

/// Ticks between two counted strokes (Java `BRUSH_COOLDOWN_TICKS`).
const COOLDOWN: u64 = 10;
/// Ticks without a stroke before the count goes down (Java `BRUSH_RESET_TICKS`).
const RESET_DELAY: u64 = 40;
/// Ticks between two decreases once the reset has started.
const RESET_STEP: u64 = 4;
/// Period of the scheduled check while the count is above 0.
const CHECK_PERIOD: u64 = 2;
/// Counted strokes that finish the brushing (Java `REQUIRED_BRUSHES_TO_BREAK`).
const REQUIRED_BRUSHES: i32 = 10;
/// `brush_direction` of a tile not brushed yet.
const NO_DIRECTION: i8 = 6;
/// Loot table of a block placed by command or by a player (`blocs-tuiles`).
const EMPTY_LOOT: &str = "loot_tables/entities/empty_brushable_block.json";
/// `ParticlesDestroyBlockNoSound`, sent with the brushed state when the brushing ends.
const EVENT_DESTROY_NO_SOUND: i32 = 2021;

/// Deadlines BDS keeps in memory only (Java `coolDownEndsAtTick`, `brushCountResetsAtTick`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Timers {
    cooldown_ends_at: u64,
    resets_at: u64,
}

pub fn is_brushable(id: u32) -> bool {
    matches!(
        state::short_name(id),
        "suspicious_sand" | "suspicious_gravel"
    )
}

/// Block left once the brushing ends.
fn turns_into(id: u32) -> Option<u32> {
    match state::short_name(id) {
        "suspicious_sand" => state::default_state("minecraft:sand"),
        "suspicious_gravel" => state::default_state("minecraft:gravel"),
        _ => None,
    }
}

/// `brushed_progress` for a count (Java `getCompletionState`).
fn completion(count: i32) -> i32 {
    match count {
        0 => 0,
        1..=2 => 1,
        3..=5 => 2,
        _ => 3,
    }
}

/// New tile, as BDS 1.26.70.3 sends it after a `/setblock` (`BlockEntityVersion` 0, empty loot table, no
/// direction).
pub fn new_tile(pos: [i32; 3], id: u32) -> BlockEntity {
    let mut be = BlockEntity::new(BlockEntityKind::BrushableBlock, pos);
    be.extra_nbt
        .insert("BlockEntityVersion".into(), NbtTag::Int(0));
    be.extra_nbt.insert("brush_count".into(), NbtTag::Int(0));
    be.extra_nbt
        .insert("brush_direction".into(), NbtTag::Byte(NO_DIRECTION));
    be.extra_nbt
        .insert("type".into(), NbtTag::String(state::name(id).into()));
    be.loot = Some(PendingLoot {
        table: EMPTY_LOOT.into(),
        seed: 0,
    });
    be
}

fn tile<'a>(w: &'a mut BlockWorld, pos: [i32; 3]) -> Option<&'a mut BlockEntity> {
    let id = w.get(pos);
    if !is_brushable(id) {
        return None;
    }
    if !w
        .block_entity(pos)
        .is_some_and(|be| be.kind == BlockEntityKind::BrushableBlock)
    {
        w.set_block_entity(new_tile(pos, id));
    }
    w.block_entity_mut(pos)
}

fn count(be: &BlockEntity) -> i32 {
    match be.extra_nbt.get("brush_count") {
        Some(NbtTag::Int(n)) => *n,
        _ => 0,
    }
}

fn set_count(be: &mut BlockEntity, n: i32) {
    be.extra_nbt.insert("brush_count".into(), NbtTag::Int(n));
}

fn set_direction(be: &mut BlockEntity, direction: i8) {
    be.extra_nbt
        .insert("brush_direction".into(), NbtTag::Byte(direction));
}

/// Block and tile sent for a new progress, as BDS does (UpdateBlock, then BlockActorData).
fn show_progress(w: &mut BlockWorld, pos: [i32; 3], progress: i32) {
    let id = w.get(pos);
    if let Some(next) = state::with_int(id, "brushed_progress", progress) {
        w.set(pos, next);
    }
    w.send_block_entity(pos);
}

/// One stroke of a brush on `pos` from face `face` (Java `BrushableBlockEntity::brush`). Returns true when the
/// stroke ended the brushing.
pub fn brush(w: &mut BlockWorld, pos: [i32; 3], face: i32) -> bool {
    let now = w.now_tick();
    let id = w.get(pos);
    let Some(be) = tile(w, pos) else {
        return false;
    };
    if matches!(be.extra_nbt.get("brush_direction"), Some(NbtTag::Byte(d)) if *d == NO_DIRECTION) {
        set_direction(be, face as i8);
    }
    be.brushing.resets_at = now + RESET_DELAY;
    if now < be.brushing.cooldown_ends_at {
        return false;
    }
    be.brushing.cooldown_ends_at = now + COOLDOWN;
    // shortcut: the loot table is dropped at the first counted stroke, as BDS does, without being drawn: a block
    // placed by command or by a player has the empty table, and the structures don't give these blocks a tile yet
    // (desert_pyramid.rs). To do with the tiles of generated blocks, after recording on BDS where the item drops.
    be.loot = None;
    let before = completion(count(be));
    let after_count = count(be) + 1;
    set_count(be, after_count);
    if after_count >= REQUIRED_BRUSHES {
        w.level_event(
            EVENT_DESTROY_NO_SOUND,
            [pos[0] as f32, pos[1] as f32, pos[2] as f32],
            id as i32,
        );
        if let Some(plain) = turns_into(id) {
            w.set(pos, plain);
            let mut sound = LevelSoundEvent::world_sound("brush_completed", center(pos));
            sound.extra_data = plain as i32;
            w.packet_next_tick(packet_id::LEVEL_SOUND_EVENT, sound.encode());
        }
        return true;
    }
    w.schedule(pos, CHECK_PERIOD);
    let after = completion(after_count);
    if after != before {
        show_progress(w, pos, after);
    }
    false
}

/// Java `BrushableBlockEntity::checkReset`, run by the scheduled update.
fn check_reset(w: &mut BlockWorld, pos: [i32; 3]) {
    let now = w.now_tick();
    let Some(be) = tile(w, pos) else {
        return;
    };
    let mut shown = None;
    let n = count(be);
    if n != 0 && now >= be.brushing.resets_at {
        let before = completion(n);
        let left = (n - 2).max(0);
        set_count(be, left);
        if completion(left) != before {
            shown = Some(completion(left));
        }
        be.brushing.resets_at = now + RESET_STEP;
    }
    let left = count(be);
    if let Some(progress) = shown {
        // BDS sends the tile of the last decrease with its direction still set (`pinceau/retour`).
        show_progress(w, pos, progress);
    }
    if left == 0 {
        if let Some(be) = w.block_entity_mut(pos) {
            set_direction(be, NO_DIRECTION);
            be.brushing = Timers::default();
        }
    } else {
        w.schedule(pos, CHECK_PERIOD);
    }
}

/// Brushable block placed or removed: new tile for a brushable block, removed when it goes (`updater::state_changes`).
pub fn on_state_change(w: &mut BlockWorld, pos: [i32; 3], old: u32) {
    if is_brushable(w.get(pos)) {
        tile(w, pos);
    } else if is_brushable(old)
        && w.block_entity(pos)
            .is_some_and(|be| be.kind == BlockEntityKind::BrushableBlock)
    {
        w.remove_block_entity(pos);
    }
}

pub struct BrushableBehavior;

impl Behavior for BrushableBehavior {
    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        check_reset(w, pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_keeps_its_counters_through_a_save() {
        let id = state::default_state("minecraft:suspicious_sand").unwrap();
        let mut be = new_tile([2, 200, 0], id);
        set_count(&mut be, 3);
        set_direction(&mut be, 4);
        let saved = be.to_compound();
        assert!(!saved.contains_key("isMovable"));
        assert_eq!(
            saved.get("LootTable"),
            Some(&NbtTag::String(EMPTY_LOOT.into()))
        );
        let back = BlockEntity::from_compound(&saved).unwrap();
        assert_eq!(back.kind, BlockEntityKind::BrushableBlock);
        assert_eq!(count(&back), 3);
        assert_eq!(
            back.extra_nbt.get("brush_direction"),
            Some(&NbtTag::Byte(4))
        );
        assert_eq!(back.loot, be.loot);
    }

    #[test]
    fn progress_follows_the_count() {
        let progress: Vec<i32> = (0..=9).map(completion).collect();
        assert_eq!(progress, [0, 1, 1, 2, 2, 2, 3, 3, 3, 3]);
    }
}

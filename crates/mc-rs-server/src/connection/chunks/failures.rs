//! Sub-chunk requests answered with anything but a success: counted and logged, since the client keeps such an
//! answer and shows a hole in the terrain that never fills.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use mc_rs_proto::packets::chunks::{SubChunkEntry, SubChunkRequest, SubChunkResult};
use tracing::warn;

use crate::world::chunk_cache::ChunkCache;

use super::super::Connection;

/// Sub-chunks answered with a failure since the server started, all players.
static FAILED: AtomicU64 = AtomicU64::new(0);

/// Total of [`FAILED`].
pub fn failed_sub_chunks() -> u64 {
    FAILED.load(Ordering::Relaxed)
}

/// Logs each column of `request` that got a failure in `entries`: the results, the distance to the player's chunk
/// in chunks, whether the column was sent to this player, and its state in the cache.
pub(in crate::connection) fn report(
    conn: &Connection,
    cache: &ChunkCache,
    request: &SubChunkRequest,
    entries: &[SubChunkEntry],
) {
    let mut columns: BTreeMap<(i32, i32), Vec<(i32, SubChunkResult)>> = BTreeMap::new();
    for entry in entries {
        if matches!(
            entry.result,
            SubChunkResult::Success | SubChunkResult::SuccessAllAir
        ) {
            continue;
        }
        let cx = request.center[0] + i32::from(entry.offset[0]);
        let y = request.center[1] + i32::from(entry.offset[1]);
        let cz = request.center[2] + i32::from(entry.offset[2]);
        columns.entry((cx, cz)).or_default().push((y, entry.result));
    }
    if columns.is_empty() {
        return;
    }
    let now = Instant::now();
    for ((cx, cz), failed) in columns {
        FAILED.fetch_add(failed.len() as u64, Ordering::Relaxed);
        let (dx, dz) = (cx - conn.last_chunk_x, cz - conn.last_chunk_z);
        warn!(
            "[{}] sub-chunks of column ({cx}, {cz}) answered without terrain: {failed:?}, {:.1} chunks from the \
             player, {}, {} (dimension {}, request in dimension {})",
            conn.addr,
            f64::from(dx * dx + dz * dz).sqrt(),
            if conn.sent_chunks.contains(&(cx, cz)) { "sent" } else { "not sent" },
            cache.column_state(cx, cz, now),
            conn.current_dimension,
            request.dimension,
        );
    }
}

//! State of a column in the cache, for the log of the sub-chunk requests the server cannot answer.

use std::time::Instant;

use super::ChunkCache;

impl ChunkCache {
    /// Where column `(cx, cz)` stands: in memory (and for how long it has been waiting to be unloaded), asked of the
    /// workers (being built or waiting, since when), or nowhere.
    pub fn column_state(&self, cx: i32, cz: i32, now: Instant) -> String {
        let key = (cx, cz);
        if self.chunks.contains_key(&key) {
            return match self.unload_queue.get(&key) {
                Some(since) => format!(
                    "in memory, unused for {:.1} s",
                    now.saturating_duration_since(*since).as_secs_f32()
                ),
                None => "in memory".to_string(),
            };
        }
        match self.pending.get(&key) {
            Some(pending) => format!(
                "{} for {:.1} s",
                if pending.running {
                    "being built"
                } else {
                    "waiting for a worker"
                },
                now.saturating_duration_since(pending.requested)
                    .as_secs_f32()
            ),
            None => "not in memory".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A column built on the spot is in memory; a column never asked for is nowhere.
    #[test]
    fn column_state_says_where_the_column_is() {
        let mut cache = ChunkCache::with_shared_storage(None, 1, "flat", 0);
        cache.get_block(0, 0, 0);
        let now = Instant::now();
        assert_eq!(cache.column_state(0, 0, now), "in memory");
        assert_eq!(cache.column_state(9, 9, now), "not in memory");
    }

    /// The entities of a chunk are back once the world took them, not as soon as the chunk is in memory.
    #[test]
    fn actors_are_returned_once_taken() {
        let mut cache = ChunkCache::with_shared_storage(None, 1, "flat", 0);
        assert!(!cache.actors_returned(20, 4));
        cache.get_block(20, 0, 4);
        assert!(cache.actors_returned(20, 4));
        cache
            .stored_actors
            .push(crate::entity_storage::StoredActor {
                key: Default::default(),
                chunk: (0, 1, 0),
                nbt: Default::default(),
            });
        assert!(!cache.actors_returned(20, 4));
        cache.take_stored_actors();
        assert!(cache.actors_returned(20, 4));
    }
}

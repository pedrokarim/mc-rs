//! Per-connection leaky buckets from BDS packetlimitconfig.json.
use serde::Deserialize;
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, RwLock},
    time::Instant,
};

#[derive(Deserialize)]
struct File {
    #[serde(rename = "limitGroups")]
    groups: Vec<Group>,
}

#[derive(Deserialize)]
struct Group {
    #[serde(rename = "minecraftPacketIds")]
    ids: Vec<u32>,
    algorithm: Algorithm,
}

#[derive(Deserialize)]
struct Algorithm {
    name: String,
    params: Params,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    drain_rate_per_sec: f64,
    max_bucket_size: u32,
}

#[derive(Default)]
struct Limits {
    by_id: HashMap<u32, usize>,
    params: Vec<Params>,
}

impl Limits {
    fn parse(data: &[u8]) -> Result<Self, String> {
        let config: File = serde_json::from_slice(data).map_err(|e| e.to_string())?;
        let mut limits = Self::default();
        for group in config.groups {
            let p = group.algorithm.params;
            if group.algorithm.name != "BucketPacketLimitAlgorithm"
                || group.ids.is_empty()
                || p.max_bucket_size == 0
                || !p.drain_rate_per_sec.is_finite()
                || p.drain_rate_per_sec <= 0.0
            {
                return Err("Invalid packet limit group".into());
            }
            for id in group.ids {
                if id > 1023 || limits.by_id.insert(id, limits.params.len()).is_some() {
                    return Err(format!("Invalid or duplicate packet ID {id}"));
                }
            }
            limits.params.push(p);
        }
        Ok(limits)
    }
}

static ACTIVE: LazyLock<RwLock<Arc<Limits>>> =
    LazyLock::new(|| RwLock::new(Arc::new(Limits::default())));

pub(crate) fn load_if_present() {
    if std::path::Path::new("packetlimitconfig.json").is_file() {
        if let Err(e) = reload() {
            tracing::warn!("packetlimitconfig.json: {e}");
        }
    }
}

pub(crate) fn reload() -> Result<(), String> {
    let data = std::fs::read("packetlimitconfig.json").map_err(|e| e.to_string())?;
    let limits = Limits::parse(&data)?;
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(limits);
    Ok(())
}

#[derive(Default)]
pub(super) struct Buckets {
    limits: Arc<Limits>,
    counters: Vec<(Instant, f64)>,
}

impl Buckets {
    pub fn accept(&mut self, id: u32) -> bool {
        let current = ACTIVE.read().unwrap_or_else(|e| e.into_inner());
        if !Arc::ptr_eq(&self.limits, &current) {
            self.limits = Arc::clone(&current);
            self.counters = vec![(Instant::now(), 0.0); current.params.len()];
        }
        drop(current);
        self.at(id, Instant::now())
    }

    fn at(&mut self, id: u32, now: Instant) -> bool {
        let Some(&group) = self.limits.by_id.get(&id) else {
            return true;
        };
        let p = &self.limits.params[group];
        let (last, level) = &mut self.counters[group];
        *level = (*level
            - now.saturating_duration_since(*last).as_secs_f64() * p.drain_rate_per_sec)
            .max(0.0);
        *last = now;
        if *level + 1.0 > f64::from(p.max_bucket_size) {
            return false;
        }
        *level += 1.0;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grouped_packets_share_a_budget_and_recover() {
        let input = r#"{"limitGroups":[{"minecraftPacketIds":[9,97],"algorithm":{"name":"BucketPacketLimitAlgorithm","params":{"drainRatePerSec":10,"maxBucketSize":2}}}]}"#;
        let now = Instant::now();
        let mut buckets = Buckets {
            limits: Arc::new(Limits::parse(input.as_bytes()).unwrap()),
            counters: vec![(now, 0.0)],
        };
        assert!(buckets.at(9, now));
        assert!(buckets.at(97, now));
        assert!(!buckets.at(9, now));
        assert!(buckets.at(10, now));
        assert!(buckets.at(97, now + std::time::Duration::from_millis(100)));
        assert!(Limits::parse(input.replace("9,97", "9,9").as_bytes()).is_err());
        assert!(Limits::parse(input.replace(":10,", ":-1,").as_bytes()).is_err());
    }
}

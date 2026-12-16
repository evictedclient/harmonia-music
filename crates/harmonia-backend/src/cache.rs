//! Small in-memory TTL cache for Spotify catalogue reads.
//!
//! Keys are namespaced per account; mutations invalidate all catalogue keys
//! for that account. Values are JSON so responses can be cloned cheaply.

use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_ENTRIES: usize = 512;

#[derive(Debug)]
struct Entry {
    expires_at: Instant,
    value: Value,
}

#[derive(Debug, Default)]
pub struct CatalogCache {
    entries: Mutex<HashMap<String, Entry>>,
}

impl CatalogCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, key: &str) -> Option<Value> {
        let mut guard = self.entries.lock().ok()?;
        match guard.get(key) {
            Some(entry) if entry.expires_at > Instant::now() => Some(entry.value.clone()),
            Some(_) => {
                guard.remove(key);
                None
            }
            None => None,
        }
    }

    pub fn put(&self, key: impl Into<String>, value: Value, ttl: Duration) {
        let Ok(mut guard) = self.entries.lock() else {
            return;
        };
        if guard.len() >= MAX_ENTRIES {
            let now = Instant::now();
            guard.retain(|_, entry| entry.expires_at > now);
            if guard.len() >= MAX_ENTRIES {
                guard.clear();
            }
        }
        guard.insert(
            key.into(),
            Entry {
                expires_at: Instant::now() + ttl,
                value,
            },
        );
    }

    pub fn invalidate_prefix(&self, prefix: &str) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.retain(|key, _| !key.starts_with(prefix));
        }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.lock().map(|g| g.len()).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn caches_and_invalidates_by_prefix() {
        let cache = CatalogCache::new();
        cache.put("a:catalog:home", json!({"x": 1}), Duration::from_secs(30));
        cache.put("b:catalog:home", json!({"x": 2}), Duration::from_secs(30));
        assert_eq!(cache.get("a:catalog:home").unwrap()["x"], 1);
        cache.invalidate_prefix("a:catalog:");
        assert!(cache.get("a:catalog:home").is_none());
        assert!(cache.get("b:catalog:home").is_some());
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn expires_entries() {
        let cache = CatalogCache::new();
        cache.put("k", json!(1), Duration::from_millis(0));
        std::thread::sleep(Duration::from_millis(2));
        assert!(cache.get("k").is_none());
    }
}

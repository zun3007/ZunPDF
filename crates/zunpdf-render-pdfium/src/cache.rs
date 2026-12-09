//! Bounded-memory LRU cache for rendered RGBA tiles and page proxies.

use std::num::NonZeroUsize;
use std::sync::Arc;

use lru::LruCache;
use zunpdf_core::{RgbaFrame, TileKey};

/// Default hard memory ceiling (`96 MB`) for rendered bitmap tiles.
pub const DEFAULT_TILE_CACHE_BYTES: usize = 96 * 1024 * 1024;

/// Telemetry snapshot for cache efficiency audits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileCacheStats {
    pub entries: usize,
    pub current_bytes: usize,
    pub max_bytes: usize,
    pub hits: u64,
    pub misses: u64,
}

/// Least-Recently-Used tile store capped strictly by total pixel byte size.
pub struct BoundedTileCache {
    cache: LruCache<TileKey, Arc<RgbaFrame>>,
    current_bytes: usize,
    max_bytes: usize,
    hits: u64,
    misses: u64,
}

impl BoundedTileCache {
    /// Create a bounded cache with the given byte budget (clamped to `>= 1 MB`).
    #[must_use]
    pub fn new(max_bytes: usize) -> Self {
        let cap_bytes = max_bytes.max(1024 * 1024);
        // Unbounded entry count; byte budget below drives eviction.
        let cap_entries = NonZeroUsize::new(4096).unwrap_or(NonZeroUsize::MIN);
        Self {
            cache: LruCache::new(cap_entries),
            current_bytes: 0,
            max_bytes: cap_bytes,
            hits: 0,
            misses: 0,
        }
    }

    /// Look up a cached tile and promote it to most-recently-used.
    pub fn get(&mut self, key: &TileKey) -> Option<Arc<RgbaFrame>> {
        if let Some(frame) = self.cache.get(key) {
            self.hits += 1;
            Some(Arc::clone(frame))
        } else {
            self.misses += 1;
            None
        }
    }

    /// Insert a frame, evicting least-recently-used entries until within `max_bytes`.
    pub fn put(&mut self, key: TileKey, frame: Arc<RgbaFrame>) {
        let incoming = frame.byte_len();
        if incoming > self.max_bytes {
            return;
        }
        if let Some(prev) = self.cache.pop(&key) {
            self.current_bytes = self.current_bytes.saturating_sub(prev.byte_len());
        }
        while self.current_bytes + incoming > self.max_bytes {
            let Some((_, evicted)) = self.cache.pop_lru() else {
                break;
            };
            self.current_bytes = self.current_bytes.saturating_sub(evicted.byte_len());
        }
        self.current_bytes += incoming;
        self.cache.put(key, frame);
    }

    /// Remove all cached entries for a closed document.
    pub fn invalidate_doc(&mut self, doc_hash: u64) {
        let keys: Vec<TileKey> = self
            .cache
            .iter()
            .filter_map(|(k, _)| (k.doc_hash == doc_hash).then_some(*k))
            .collect();
        for key in keys {
            if let Some(removed) = self.cache.pop(&key) {
                self.current_bytes = self.current_bytes.saturating_sub(removed.byte_len());
            }
        }
    }

    /// Return current memory usage and hit/miss counters.
    #[must_use]
    pub fn stats(&self) -> TileCacheStats {
        TileCacheStats {
            entries: self.cache.len(),
            current_bytes: self.current_bytes,
            max_bytes: self.max_bytes,
            hits: self.hits,
            misses: self.misses,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zunpdf_core::PageRotation;

    fn dummy_key(page: u32) -> TileKey {
        TileKey {
            doc_hash: 42,
            page_index: page,
            dpi_x10: 1500,
            x: 0,
            y: 0,
            width: 512,
            height: 512,
            rotation: PageRotation::Deg0,
        }
    }

    fn dummy_frame(bytes: usize) -> Arc<RgbaFrame> {
        Arc::new(RgbaFrame {
            width: 512,
            height: (bytes / (512 * 4)) as u32,
            stride: 512 * 4,
            pixels: vec![0_u8; bytes],
        })
    }

    #[test]
    fn cache_evicts_lru_to_respect_byte_cap() {
        let mut cache = BoundedTileCache::new(1024 * 1024);
        let half_mb = 512 * 1024;
        cache.put(dummy_key(0), dummy_frame(half_mb));
        cache.put(dummy_key(1), dummy_frame(half_mb));
        assert!(cache.get(&dummy_key(0)).is_some()); // touch 0 so 1 becomes LRU
        cache.put(dummy_key(2), dummy_frame(half_mb));

        assert!(cache.stats().current_bytes <= 1024 * 1024);
        assert!(cache.get(&dummy_key(0)).is_some());
        assert!(cache.get(&dummy_key(1)).is_none());
        assert!(cache.get(&dummy_key(2)).is_some());
    }
}

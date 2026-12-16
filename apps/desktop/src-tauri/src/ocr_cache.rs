//! Resident ONNX `OcrEnginePool` (5-minute idle TTL) and `128 MB` SHA-256 LRU disk cache.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use zunpdf_core::{
    OcrPageReport, OcrTextBlock, PageOrientationHint, ZunResult, atomic_replace_file, next_temp_seq,
};
use zunpdf_ocr::OcrRuntimeSession;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrAddonProgressEvent {
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f32,
    pub phase: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrPageReadyEvent {
    pub doc_id: u64,
    pub page_index: u32,
    pub orientation_hint: Option<PageOrientationHint>,
    pub block_count: usize,
    pub table_count: usize,
}

pub(crate) struct SingleFlightState {
    pub(crate) in_flight: bool,
    pub(crate) last_error: Option<String>,
}

pub(crate) struct SingleFlightGuard<'a> {
    pub(crate) flight: &'a Mutex<SingleFlightState>,
    pub(crate) cv: &'a Condvar,
    pub(crate) error: Option<String>,
    pub(crate) finished: bool,
}

impl Drop for SingleFlightGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.flight.lock() {
            guard.in_flight = false;
            guard.last_error = if self.finished {
                self.error.take()
            } else {
                Some("Cài đặt gói OCR bị gián đoạn".to_string())
            };
            self.cv.notify_all();
        }
    }
}

/// Hard disk cache budget (`128 MB`) for SHA-256 keyed page OCR results.
pub const OCR_CACHE_MAX_BYTES: u64 = 128 * 1024 * 1024;
/// Idle timeout (`5 minutes`) before releasing resident ONNX sessions back to OS RAM.
pub const OCR_POOL_IDLE_TTL: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrCacheStats {
    pub entry_count: usize,
    pub total_bytes: u64,
    pub total_mb: f64,
    pub max_mb: f64,
    pub cache_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedOcrPage {
    pub report: OcrPageReport,
    pub blocks: Vec<OcrTextBlock>,
}

struct PoolSlot {
    session: OcrRuntimeSession,
    last_used: Instant,
}

/// Resident ONNX session holder that releases memory after 5 minutes idle.
pub struct OcrEnginePool {
    slot: Mutex<Option<PoolSlot>>,
    reaper_started: AtomicBool,
}

impl Default for OcrEnginePool {
    fn default() -> Self {
        Self::new()
    }
}

impl OcrEnginePool {
    #[must_use]
    pub fn new() -> Self {
        Self {
            slot: Mutex::new(None),
            reaper_started: AtomicBool::new(false),
        }
    }

    pub fn take_or_load(&self) -> ZunResult<OcrRuntimeSession> {
        let existing = self
            .slot
            .lock()
            .ok()
            .and_then(|mut g| g.take().map(|s| s.session));
        match existing {
            Some(sess) => Ok(sess),
            None => OcrRuntimeSession::load(),
        }
    }

    pub fn return_session(&self, session: OcrRuntimeSession) {
        if let Ok(mut guard) = self.slot.lock() {
            *guard = Some(PoolSlot {
                session,
                last_used: Instant::now(),
            });
        }
    }

    pub fn reap_if_idle(&self, ttl: Duration) -> bool {
        let Ok(mut guard) = self.slot.lock() else {
            return false;
        };
        if let Some(slot) = guard.as_ref()
            && slot.last_used.elapsed() >= ttl
        {
            *guard = None;
            return true;
        }
        false
    }

    #[must_use]
    #[allow(dead_code)]
    pub fn is_loaded(&self) -> bool {
        self.slot.lock().is_ok_and(|g| g.is_some())
    }

    pub fn ensure_reaper(self: &Arc<Self>) {
        if self
            .reaper_started
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let weak = Arc::downgrade(self);
            std::thread::spawn(move || {
                while let Some(pool) = weak.upgrade() {
                    std::thread::sleep(Duration::from_secs(30));
                    pool.reap_if_idle(OCR_POOL_IDLE_TTL);
                }
            });
        }
    }
}

#[derive(Debug, Clone)]
struct CacheMeta {
    size_bytes: u64,
    last_access_seq: u64,
}

struct DiskCacheIndex {
    entries: HashMap<String, CacheMeta>,
    total_bytes: u64,
    seq: u64,
}

/// `128 MB` SHA-256 LRU disk cache for per-page OCR blocks and table lines.
pub struct DiskOcrCache {
    dir: PathBuf,
    max_bytes: u64,
    index: Mutex<DiskCacheIndex>,
}

impl DiskOcrCache {
    #[must_use]
    pub fn new(dir: PathBuf, max_bytes: u64) -> Self {
        let cache = Self {
            dir,
            max_bytes,
            index: Mutex::new(DiskCacheIndex {
                entries: HashMap::new(),
                total_bytes: 0,
                seq: 0,
            }),
        };
        cache.scan_existing();
        cache
    }

    fn scan_existing(&self) {
        let Ok(read_dir) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let mut items: Vec<(String, u64, std::time::SystemTime)> = Vec::new();
        for entry in read_dir.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "json")
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
                && let Ok(meta) = entry.metadata()
            {
                let modified = meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                items.push((name.to_string(), meta.len(), modified));
            }
        }
        items.sort_by_key(|(_, _, t)| *t);
        if let Ok(mut idx) = self.index.lock() {
            for (name, len, _) in items {
                idx.seq += 1;
                let seq = idx.seq;
                idx.total_bytes = idx.total_bytes.saturating_add(len);
                idx.entries.insert(
                    name,
                    CacheMeta {
                        size_bytes: len,
                        last_access_seq: seq,
                    },
                );
            }
            self.evict_lru_locked(&mut idx);
        }
    }

    fn entry_filename(doc_or_page_sha256: &str, page_index: u32) -> String {
        let hex: String = doc_or_page_sha256
            .chars()
            .filter(char::is_ascii_hexdigit)
            .take(64)
            .collect();
        let prefix = if hex.is_empty() { "doc" } else { hex.as_str() };
        format!("{prefix}_p{page_index:05}.json")
    }

    fn evict_lru_locked(&self, idx: &mut DiskCacheIndex) {
        while idx.total_bytes > self.max_bytes && !idx.entries.is_empty() {
            let Some(oldest_key) = idx
                .entries
                .iter()
                .min_by_key(|(_, m)| m.last_access_seq)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(removed) = idx.entries.remove(&oldest_key) {
                idx.total_bytes = idx.total_bytes.saturating_sub(removed.size_bytes);
                let _ = std::fs::remove_file(self.dir.join(oldest_key));
            }
        }
    }

    #[must_use]
    pub fn get(&self, doc_sha256: &str, page_index: u32) -> Option<CachedOcrPage> {
        let key = Self::entry_filename(doc_sha256, page_index);
        let path = self.dir.join(&key);
        let Ok(raw) = std::fs::read(&path) else {
            self.prune_missing_entry(&key);
            return None;
        };
        let Ok(parsed) = serde_json::from_slice::<CachedOcrPage>(&raw) else {
            let _ = std::fs::remove_file(&path);
            self.prune_missing_entry(&key);
            return None;
        };
        if let Ok(mut idx) = self.index.lock() {
            idx.seq += 1;
            let seq = idx.seq;
            if let Some(meta) = idx.entries.get_mut(&key) {
                meta.last_access_seq = seq;
            }
            if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&path) {
                let _ = file.set_modified(std::time::SystemTime::now());
            }
        }
        Some(parsed)
    }

    fn prune_missing_entry(&self, key: &str) {
        if let Ok(mut idx) = self.index.lock()
            && !self.dir.join(key).is_file()
            && let Some(removed) = idx.entries.remove(key)
        {
            idx.total_bytes = idx.total_bytes.saturating_sub(removed.size_bytes);
        }
    }

    pub fn put(
        &self,
        doc_sha256: &str,
        page_index: u32,
        payload: &CachedOcrPage,
    ) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let key = Self::entry_filename(doc_sha256, page_index);
        let path = self.dir.join(&key);
        let encoded = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
        let new_len = encoded.len() as u64;
        if new_len > self.max_bytes {
            return Ok(());
        }
        let mut idx = self
            .index
            .lock()
            .map_err(|_| "OCR cache index poisoned".to_string())?;
        let tmp = self.dir.join(format!(
            ".{key}.{}.{}.tmp",
            std::process::id(),
            next_temp_seq()
        ));
        std::fs::write(&tmp, &encoded).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        })?;
        atomic_replace_file(&tmp, &path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        })?;
        if let Some(prev) = idx.entries.remove(&key) {
            idx.total_bytes = idx.total_bytes.saturating_sub(prev.size_bytes);
        }
        idx.seq += 1;
        let seq = idx.seq;
        idx.total_bytes = idx.total_bytes.saturating_add(new_len);
        idx.entries.insert(
            key,
            CacheMeta {
                size_bytes: new_len,
                last_access_seq: seq,
            },
        );
        self.evict_lru_locked(&mut idx);
        Ok(())
    }

    #[must_use]
    pub fn stats(&self) -> OcrCacheStats {
        let (entry_count, total_bytes) = self
            .index
            .lock()
            .map_or((0, 0), |idx| (idx.entries.len(), idx.total_bytes));
        OcrCacheStats {
            entry_count,
            total_bytes,
            total_mb: total_bytes as f64 / (1024.0 * 1024.0),
            max_mb: self.max_bytes as f64 / (1024.0 * 1024.0),
            cache_dir: self.dir.to_string_lossy().into_owned(),
        }
    }

    pub fn clear(&self) -> Result<(), String> {
        let Ok(mut idx) = self.index.lock() else {
            return Err("OCR cache index poisoned".to_string());
        };
        for key in idx.entries.keys() {
            let _ = std::fs::remove_file(self.dir.join(key));
        }
        idx.entries.clear();
        idx.total_bytes = 0;
        Ok(())
    }
}

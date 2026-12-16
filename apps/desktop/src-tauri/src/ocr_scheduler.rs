//! Background Auto-OCR coordinator: single-flight silent add-on installer,
//! viewport-first page priority queue, and Tauri event emitter.
#![allow(clippy::needless_pass_by_value)]

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use sha2::{Digest as _, Sha256};
use tauri::{AppHandle, Emitter};
use zunpdf_core::{
    AddonId, AddonStatus, DocumentId, OcrOptions, OcrPageReport, OcrTextBlock, ZunResult,
};
use zunpdf_ocr::addon::install_addon_with_progress;
use zunpdf_ocr::{OcrRuntimeSession, list_addon_statuses, page_needs_ocr, run_ocr_open_page};
use zunpdf_render_pdfium::PdfiumActor;

use crate::ocr_cache::{
    CachedOcrPage, DiskOcrCache, OCR_CACHE_MAX_BYTES, OcrCacheStats, OcrEnginePool,
    SingleFlightGuard, SingleFlightState,
};
pub use crate::ocr_cache::{OcrAddonProgressEvent, OcrPageReadyEvent};

struct JobQueueState {
    queue: VecDeque<u32>,
    pending_set: HashSet<u32>,
}

struct DocOcrJob {
    doc_sha: String,
    force: bool,
    canceled: AtomicBool,
    generation: AtomicU64,
    state: Mutex<JobQueueState>,
}

/// App-wide Auto-OCR coordinator managed by Tauri `.manage(...)`.
pub struct OcrScheduler {
    pool: Arc<OcrEnginePool>,
    cache: Arc<DiskOcrCache>,
    flight: Mutex<SingleFlightState>,
    flight_cv: Condvar,
    jobs: Mutex<HashMap<u64, Arc<DocOcrJob>>>,
}

impl OcrScheduler {
    #[must_use]
    pub fn new(app_local_data_dir: Option<&Path>) -> Self {
        Self {
            pool: Arc::new(OcrEnginePool::new()),
            cache: Arc::new(DiskOcrCache::new(
                Self::resolve_cache_dir(app_local_data_dir),
                OCR_CACHE_MAX_BYTES,
            )),
            flight: Mutex::new(SingleFlightState {
                in_flight: false,
                last_error: None,
            }),
            flight_cv: Condvar::new(),
            jobs: Mutex::new(HashMap::new()),
        }
    }

    #[must_use]
    pub fn resolve_cache_dir(app_local_data_dir: Option<&Path>) -> PathBuf {
        if cfg!(windows)
            && let Some(local_app) = std::env::var_os("LOCALAPPDATA")
            && !local_app.is_empty()
        {
            return PathBuf::from(local_app).join("ZunPDF").join("ocr-cache");
        }
        if let Some(dir) = app_local_data_dir {
            return dir.join("ocr-cache");
        }
        std::env::temp_dir().join("ZunPDF").join("ocr-cache")
    }

    #[must_use]
    pub fn sha256_hex(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(64);
        for b in Sha256::digest(bytes) {
            let _ = write!(out, "{b:02x}");
        }
        out
    }

    /// Build `[current_page, current_page + 1, current_page - 1, ...remaining]` priority queue.
    #[must_use]
    pub fn build_priority_order(current_page: u32, page_count: u32) -> Vec<u32> {
        if page_count == 0 {
            return Vec::new();
        }
        let anchor = current_page.min(page_count - 1);
        let mut seen = HashSet::with_capacity(page_count as usize);
        let mut order = Vec::with_capacity(page_count as usize);
        let push_if = |p: u32, seen: &mut HashSet<u32>, order: &mut Vec<u32>| {
            if p < page_count && seen.insert(p) {
                order.push(p);
            }
        };
        push_if(anchor, &mut seen, &mut order);
        if let Some(next) = anchor.checked_add(1) {
            push_if(next, &mut seen, &mut order);
        }
        if let Some(prev) = anchor.checked_sub(1) {
            push_if(prev, &mut seen, &mut order);
        }
        for offset in 2..page_count {
            if let Some(next) = anchor.checked_add(offset) {
                push_if(next, &mut seen, &mut order);
            }
            if let Some(prev) = anchor.checked_sub(offset) {
                push_if(prev, &mut seen, &mut order);
            }
        }
        order
    }

    #[must_use]
    pub fn is_pack_installed() -> bool {
        list_addon_statuses()
            .into_iter()
            .any(|s| s.id == AddonId::OcrVietnamesePack && s.installed)
    }

    fn installed_pack_status() -> Result<AddonStatus, String> {
        list_addon_statuses()
            .into_iter()
            .find(|s| s.id == AddonId::OcrVietnamesePack && s.installed)
            .ok_or_else(|| "OCR pack status missing".to_string())
    }

    pub fn ensure_ocr_pack_with_installer<E, I>(
        &self,
        emit: E,
        installer: I,
    ) -> Result<AddonStatus, String>
    where
        E: Fn(OcrAddonProgressEvent) + Sync,
        I: FnOnce(&(dyn Fn(u64, u64) + Sync)) -> ZunResult<AddonStatus>,
    {
        if let Ok(status) = Self::installed_pack_status() {
            emit(OcrAddonProgressEvent {
                downloaded_bytes: 0,
                total_bytes: 0,
                percent: 100.0,
                phase: "ready".to_string(),
                error: None,
            });
            return Ok(status);
        }

        let mut guard = self.flight.lock().map_err(|e| e.to_string())?;
        while guard.in_flight {
            guard = self.flight_cv.wait(guard).map_err(|e| e.to_string())?;
            if !guard.in_flight {
                if let Ok(status) = Self::installed_pack_status() {
                    return Ok(status);
                }
                return Err(guard
                    .last_error
                    .clone()
                    .unwrap_or_else(|| "Cài đặt gói OCR thất bại".to_string()));
            }
        }
        guard.in_flight = true;
        guard.last_error = None;
        drop(guard);

        let mut flight_guard = SingleFlightGuard {
            flight: &self.flight,
            cv: &self.flight_cv,
            error: None,
            finished: false,
        };
        emit(OcrAddonProgressEvent {
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 0.0,
            phase: "downloading".to_string(),
            error: None,
        });
        let progress_cb = |downloaded: u64, total: u64| {
            let pct = if total > 0 {
                ((downloaded as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
            } else {
                0.0
            };
            emit(OcrAddonProgressEvent {
                downloaded_bytes: downloaded,
                total_bytes: total,
                percent: pct,
                phase: "downloading".to_string(),
                error: None,
            });
        };

        let result = installer(&progress_cb).map_err(|e| e.to_string());
        flight_guard.error = result.as_ref().err().cloned();
        flight_guard.finished = true;
        drop(flight_guard);

        let (percent, phase, error) = match &result {
            Ok(_) => (100.0, "ready", None),
            Err(err) => (0.0, "error", Some(err.clone())),
        };
        emit(OcrAddonProgressEvent {
            downloaded_bytes: 0,
            total_bytes: 0,
            percent,
            phase: phase.to_string(),
            error,
        });
        result
    }

    pub fn ensure_ocr_pack(&self, app: Option<&AppHandle>) -> Result<AddonStatus, String> {
        self.ensure_ocr_pack_with_installer(
            |ev| {
                if let Some(handle) = app {
                    let _ = handle.emit("ocr-addon-progress", ev);
                }
            },
            |on_progress| install_addon_with_progress(AddonId::OcrVietnamesePack, "", on_progress),
        )
    }

    pub fn cancel_doc(&self, doc_id: u64) {
        if let Ok(mut jobs) = self.jobs.lock()
            && let Some(job) = jobs.remove(&doc_id)
        {
            job.canceled.store(true, Ordering::Release);
            if let Ok(mut st) = job.state.lock() {
                st.queue.clear();
                st.pending_set.clear();
            }
        }
    }

    pub fn reprioritize(&self, doc_id: u64, current_page: u32, page_count: u32) {
        let Ok(jobs) = self.jobs.lock() else {
            return;
        };
        let Some(job) = jobs.get(&doc_id).cloned() else {
            return;
        };
        drop(jobs);
        let order = Self::build_priority_order(current_page, page_count);
        if let Ok(mut st) = job.state.lock() {
            st.queue.clear();
            for p in order {
                if st.pending_set.contains(&p) {
                    st.queue.push_back(p);
                }
            }
            job.generation.fetch_add(1, Ordering::AcqRel);
        }
    }

    pub fn schedule_doc(
        self: &Arc<Self>,
        app: Option<AppHandle>,
        actor: Arc<PdfiumActor>,
        doc_id: u64,
        current_page: u32,
        force: bool,
    ) -> Result<(), String> {
        let did = DocumentId(doc_id);
        let page_count = actor
            .all_page_metrics(did)
            .map_err(|e| e.to_string())?
            .len() as u32;
        if page_count == 0 {
            return Ok(());
        }
        let doc_bytes = actor
            .current_plain_doc_bytes(did)
            .map_err(|e| e.to_string())?;
        let doc_sha = Self::sha256_hex(&doc_bytes);
        let order = Self::build_priority_order(current_page, page_count);
        let pending_set: HashSet<u32> = order.iter().copied().collect();

        self.cancel_doc(doc_id);
        let job = Arc::new(DocOcrJob {
            doc_sha,
            force,
            canceled: AtomicBool::new(false),
            generation: AtomicU64::new(1),
            state: Mutex::new(JobQueueState {
                queue: VecDeque::from(order),
                pending_set,
            }),
        });
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.insert(doc_id, Arc::clone(&job));
        }

        let scheduler = Arc::clone(self);
        std::thread::spawn(move || {
            scheduler.run_doc_worker(app, actor, doc_id, &job);
        });
        Ok(())
    }

    fn pop_next_page(job: &DocOcrJob) -> Option<u32> {
        let mut st = job.state.lock().ok()?;
        let next = st.queue.pop_front()?;
        st.pending_set.remove(&next);
        Some(next)
    }

    /// Execute `f` with a pooled `OcrRuntimeSession`, returning the session on completion.
    pub fn with_session<T, F: FnOnce(&mut OcrRuntimeSession) -> ZunResult<T>>(
        &self,
        f: F,
    ) -> ZunResult<T> {
        self.pool.ensure_reaper();
        let mut sess = self.pool.take_or_load()?;
        let res = f(&mut sess);
        self.pool.return_session(sess);
        res
    }

    fn infer_and_cache_page(
        &self,
        app: Option<&AppHandle>,
        actor: &PdfiumActor,
        doc_id: u64,
        page_idx: u32,
        job: &DocOcrJob,
    ) -> Result<(), String> {
        let did = DocumentId(doc_id);
        if !Self::is_pack_installed() {
            self.ensure_ocr_pack(app)?;
        }
        if job.canceled.load(Ordering::Acquire) {
            return Ok(());
        }
        self.pool.ensure_reaper();
        let mut session = Some(self.pool.take_or_load().map_err(|e| e.to_string())?);
        let opts = OcrOptions::default();
        let infer_res = run_ocr_open_page(actor, did, page_idx, &opts, &mut session, !job.force);
        if let Some(sess) = session.take() {
            self.pool.return_session(sess);
        }
        if let Some((report, blocks, _)) = infer_res.map_err(|e| e.to_string())? {
            let _ = self.cache.put(
                &job.doc_sha,
                page_idx,
                &CachedOcrPage {
                    report: report.clone(),
                    blocks: blocks.clone(),
                },
            );
            if !job.canceled.load(Ordering::Acquire) {
                Self::commit_page_result(app, actor, doc_id, page_idx, &report, blocks)?;
            }
        } else if !job.canceled.load(Ordering::Acquire) {
            Self::emit_digital_page_ready(app, doc_id, page_idx);
        }
        Ok(())
    }

    fn apply_cached_or_infer(
        &self,
        app: Option<&AppHandle>,
        actor: &PdfiumActor,
        doc_id: u64,
        page_idx: u32,
        job: &DocOcrJob,
    ) -> Result<(), String> {
        let did = DocumentId(doc_id);
        if !job.force {
            if let Some(cached) = self.cache.get(&job.doc_sha, page_idx) {
                if job.canceled.load(Ordering::Acquire) {
                    return Ok(());
                }
                return Self::commit_page_result(
                    app,
                    actor,
                    doc_id,
                    page_idx,
                    &cached.report,
                    cached.blocks,
                );
            }
            let meta = actor
                .page_metrics(did, page_idx)
                .map_err(|e| e.to_string())?;
            let text = actor
                .extract_text(did, page_idx)
                .map_err(|e| e.to_string())?;
            if !page_needs_ocr(&meta, &text) {
                if !job.canceled.load(Ordering::Acquire) {
                    Self::emit_digital_page_ready(app, doc_id, page_idx);
                }
                return Ok(());
            }
        }
        self.infer_and_cache_page(app, actor, doc_id, page_idx, job)
    }

    fn emit_digital_page_ready(app: Option<&AppHandle>, doc_id: u64, page_index: u32) {
        if let Some(handle) = app {
            let _ = handle.emit(
                "ocr-page-ready",
                OcrPageReadyEvent {
                    doc_id,
                    page_index,
                    orientation_hint: None,
                    block_count: 0,
                    table_count: 0,
                },
            );
        }
    }

    fn commit_page_result(
        app: Option<&AppHandle>,
        actor: &PdfiumActor,
        doc_id: u64,
        page_idx: u32,
        report: &OcrPageReport,
        blocks: Vec<OcrTextBlock>,
    ) -> Result<(), String> {
        let block_count = blocks.len();
        let table_count = report.table_lines.as_ref().map_or(0, |t| {
            usize::from(!t.horizontal.is_empty() && !t.vertical.is_empty())
        });
        actor
            .set_page_ocr_blocks(
                DocumentId(doc_id),
                page_idx,
                blocks,
                report.table_lines.clone(),
                report.orientation_hint.clone(),
            )
            .map_err(|e| e.to_string())?;
        if let Some(handle) = app {
            let _ = handle.emit(
                "ocr-page-ready",
                OcrPageReadyEvent {
                    doc_id,
                    page_index: page_idx,
                    orientation_hint: report.orientation_hint.clone(),
                    block_count,
                    table_count,
                },
            );
        }
        Ok(())
    }

    fn run_doc_worker(
        &self,
        app: Option<AppHandle>,
        actor: Arc<PdfiumActor>,
        doc_id: u64,
        job: &DocOcrJob,
    ) {
        while !job.canceled.load(Ordering::Acquire) {
            let Some(page_idx) = Self::pop_next_page(job) else {
                break;
            };
            if job.canceled.load(Ordering::Acquire) {
                break;
            }
            if let Err(err) =
                self.apply_cached_or_infer(app.as_ref(), &actor, doc_id, page_idx, job)
                && err.contains("Unknown DocumentId")
            {
                break;
            }
        }
        if let Ok(mut jobs) = self.jobs.lock()
            && jobs
                .get(&doc_id)
                .is_some_and(|cur| std::ptr::eq(Arc::as_ptr(cur), job))
        {
            jobs.remove(&doc_id);
        }
    }

    #[must_use]
    pub fn cache_stats(&self) -> OcrCacheStats {
        self.cache.stats()
    }

    pub fn clear_cache(&self) -> Result<(), String> {
        self.cache.clear()
    }
}

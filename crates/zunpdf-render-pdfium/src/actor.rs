//! Dedicated single-threaded `PDFium` actor with LIFO viewport scheduling & cancellation.
#![allow(unsafe_code)]

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};

use pdfium_render::prelude::*;
use zunpdf_core::{
    DocumentId, PageMetrics, PdfRect, PrintOptions, RenderPriority, RgbaFrame, SafetyPolicy,
    SearchMatch, TextSpan, TocEntry, ZunError, ZunResult,
};

use crate::actor_edit::EditTask;
use crate::actor_ops::OfficeTask;
use crate::actor_state::ActorState;
pub use crate::actor_state::{OpenedFullSummary, OpenedSummary};
use crate::cache::{BoundedTileCache, DEFAULT_TILE_CACHE_BYTES, TileCacheStats};
use crate::loader::bind_pdfium;

struct PrioritizedJob {
    priority: RenderPriority,
    seq: u64,
    cancel: Arc<AtomicBool>,
    render_tag: Option<(DocumentId, u32)>,
    task: ActorTask,
}

impl PartialEq for PrioritizedJob {
    fn eq(&self, other: &Self) -> bool {
        self.priority == other.priority && self.seq == other.seq
    }
}

impl Eq for PrioritizedJob {}

impl PartialOrd for PrioritizedJob {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for PrioritizedJob {
    fn cmp(&self, other: &Self) -> Ordering {
        self.priority.cmp(&other.priority).then_with(|| {
            if self.priority == RenderPriority::VisibleViewport {
                // LIFO on viewport frames: newest scroll target renders before stale ones.
                self.seq.cmp(&other.seq)
            } else {
                other.seq.cmp(&self.seq)
            }
        })
    }
}

pub(crate) enum ActorTask {
    OpenDoc {
        path: PathBuf,
        password: Option<String>,
        reply: mpsc::SyncSender<ZunResult<OpenedSummary>>,
    },
    OpenDocWithSummary {
        path: PathBuf,
        password: Option<String>,
        reply: mpsc::SyncSender<ZunResult<OpenedFullSummary>>,
    },
    CloseDoc {
        doc_id: DocumentId,
    },
    CancelRendersOutside {
        doc_id: DocumentId,
        min_page: u32,
        max_page: u32,
    },
    PageMetrics {
        doc_id: DocumentId,
        page_index: u32,
        reply: mpsc::SyncSender<ZunResult<PageMetrics>>,
    },
    RenderPage {
        doc_id: DocumentId,
        page_index: u32,
        dpi: f32,
        reply: mpsc::SyncSender<ZunResult<Arc<RgbaFrame>>>,
    },
    RenderPageIpc {
        doc_id: DocumentId,
        page_index: u32,
        dpi: f32,
        reply: mpsc::SyncSender<ZunResult<Arc<Vec<u8>>>>,
    },
    RenderPageOcr {
        doc_id: DocumentId,
        page_index: u32,
        dpi: f32,
        reply: mpsc::SyncSender<ZunResult<Arc<RgbaFrame>>>,
    },
    ExtractText {
        doc_id: DocumentId,
        page_index: u32,
        reply: mpsc::SyncSender<ZunResult<String>>,
    },
    ExtractToc {
        doc_id: DocumentId,
        reply: mpsc::SyncSender<ZunResult<Vec<TocEntry>>>,
    },
    AllPageMetrics {
        doc_id: DocumentId,
        reply: mpsc::SyncSender<ZunResult<Vec<PageMetrics>>>,
    },
    ExtractTextSpans {
        doc_id: DocumentId,
        page_index: u32,
        filter_rect: Option<PdfRect>,
        reply: mpsc::SyncSender<ZunResult<Vec<TextSpan>>>,
    },
    ExtractTableTsv {
        doc_id: DocumentId,
        page_index: u32,
        rect: Option<PdfRect>,
        reply: mpsc::SyncSender<ZunResult<String>>,
    },
    SearchDoc {
        doc_id: DocumentId,
        query: String,
        match_case: bool,
        max_matches: usize,
        reply: mpsc::SyncSender<ZunResult<Vec<SearchMatch>>>,
    },
    ApplyOcgPatch {
        doc_id: DocumentId,
        patched_bytes: Option<Vec<u8>>,
        reply: mpsc::SyncSender<ZunResult<()>>,
    },
    SplitFile {
        input: PathBuf,
        password: Option<String>,
        range_spec: String,
        output: PathBuf,
        reply: mpsc::SyncSender<ZunResult<u32>>,
    },
    ExportPagePng {
        doc_id: DocumentId,
        page_index: u32,
        dpi: f32,
        out_path: PathBuf,
        reply: mpsc::SyncSender<ZunResult<()>>,
    },
    PrintDoc {
        doc_id: DocumentId,
        options: PrintOptions,
        dpi: f32,
        dry_run: bool,
        reply: mpsc::SyncSender<ZunResult<u32>>,
    },
    MergeFiles {
        inputs: Vec<PathBuf>,
        output: PathBuf,
        reply: mpsc::SyncSender<ZunResult<()>>,
    },
    CacheStats {
        reply: mpsc::SyncSender<TileCacheStats>,
    },
    Office(OfficeTask),
    Edit(EditTask),
    Shutdown,
}

fn cancel_jobs_outside_range(
    heap: &mut BinaryHeap<PrioritizedJob>,
    doc_id: DocumentId,
    min_page: u32,
    max_page: u32,
) {
    let mut kept = BinaryHeap::with_capacity(heap.len());
    for job in heap.drain() {
        if let Some((tag_doc, page)) = job.render_tag
            && tag_doc == doc_id
            && (page < min_page || page > max_page)
        {
            job.cancel.store(true, AtomicOrdering::Relaxed);
            continue;
        }
        kept.push(job);
    }
    *heap = kept;
}

fn run_actor_loop(rx: &mpsc::Receiver<PrioritizedJob>, state: &mut ActorState) {
    let mut heap: BinaryHeap<PrioritizedJob> = BinaryHeap::new();
    while let Ok(first) = rx.recv() {
        heap.push(first);
        while let Ok(more) = rx.try_recv() {
            heap.push(more);
        }
        while let Some(job) = heap.pop() {
            if job.cancel.load(AtomicOrdering::Relaxed) {
                continue;
            }
            if let ActorTask::CancelRendersOutside {
                doc_id,
                min_page,
                max_page,
            } = job.task
            {
                cancel_jobs_outside_range(&mut heap, doc_id, min_page, max_page);
                continue;
            }
            if !state.execute_task(job.task) {
                return;
            }
            while let Ok(more) = rx.try_recv() {
                heap.push(more);
            }
        }
    }
}

/// Thread-safe handle communicating with the single-threaded `PDFium` actor.
pub struct PdfiumActor {
    tx: mpsc::Sender<PrioritizedJob>,
    handle: Option<JoinHandle<()>>,
    next_seq: std::sync::atomic::AtomicU64,
}

impl PdfiumActor {
    /// Spawn the `PDFium` actor thread using default `SafetyPolicy` and `96 MB` LRU cache.
    pub fn spawn(policy: SafetyPolicy, cache_bytes: Option<usize>) -> ZunResult<Self> {
        let (init_tx, init_rx) = mpsc::sync_channel::<ZunResult<()>>(1);
        let (tx, rx) = mpsc::channel::<PrioritizedJob>();
        let cap = cache_bytes.unwrap_or(DEFAULT_TILE_CACHE_BYTES);

        let handle = thread::Builder::new()
            .name("zunpdf-pdfium-actor".to_string())
            .spawn(move || {
                let pdfium = match bind_pdfium() {
                    Ok(p) => {
                        let _ = init_tx.send(Ok(()));
                        p
                    }
                    Err(err) => {
                        let _ = init_tx.send(Err(err));
                        return;
                    }
                };
                let pdfium_ptr = Box::into_raw(Box::new(pdfium));
                // SAFETY: `pdfium_ptr` outlives all `PdfDocument<'static>` in `state.docs`,
                // which are cleared cleanly before `Box::from_raw(pdfium_ptr)` at shutdown.
                let pdfium_ref: &'static Pdfium = unsafe { &*pdfium_ptr };
                let mut state = ActorState {
                    pdfium: pdfium_ref,
                    policy,
                    cache: BoundedTileCache::new(cap),
                    docs: HashMap::new(),
                    next_doc_id: 0,
                };
                run_actor_loop(&rx, &mut state);
                state.docs.clear();
                // SAFETY: All borrowed `PdfDocument<'static>` instances were dropped via `docs.clear()`.
                unsafe {
                    drop(Box::from_raw(pdfium_ptr));
                }
            })
            .map_err(ZunError::Io)?;

        init_rx
            .recv()
            .map_err(|_| ZunError::PdfiumLoad("PDFium actor exited during init".to_string()))??;

        Ok(Self {
            tx,
            handle: Some(handle),
            next_seq: std::sync::atomic::AtomicU64::new(0),
        })
    }

    fn enqueue(
        &self,
        priority: RenderPriority,
        cancel: Arc<AtomicBool>,
        render_tag: Option<(DocumentId, u32)>,
        task: ActorTask,
    ) -> ZunResult<()> {
        let seq = self.next_seq.fetch_add(1, AtomicOrdering::Relaxed);
        self.tx
            .send(PrioritizedJob {
                priority,
                seq,
                cancel,
                render_tag,
                task,
            })
            .map_err(|_| ZunError::PdfiumLoad("PDFium actor channel closed".to_string()))
    }

    /// Open a document on disk and return its handle + page count.
    pub fn open_path(&self, path: PathBuf, password: Option<String>) -> ZunResult<OpenedSummary> {
        self.request(RenderPriority::VisibleViewport, None, |reply| {
            ActorTask::OpenDoc {
                path,
                password,
                reply,
            }
        })
    }

    /// Open a document and inspect all page metrics + TOC bookmarks in one pass.
    pub fn open_with_summary(
        &self,
        path: PathBuf,
        password: Option<String>,
    ) -> ZunResult<OpenedFullSummary> {
        self.request(RenderPriority::VisibleViewport, None, |reply| {
            ActorTask::OpenDocWithSummary {
                path,
                password,
                reply,
            }
        })
    }

    /// Close an opened document at control priority and evict its cached tiles.
    pub fn close_doc(&self, doc_id: DocumentId) -> ZunResult<()> {
        self.enqueue(
            RenderPriority::Control,
            Arc::new(AtomicBool::new(false)),
            None,
            ActorTask::CloseDoc { doc_id },
        )
    }

    /// Cancel queued renders outside `[min_page, max_page]` on rapid scrolling.
    pub fn cancel_stale_renders(
        &self,
        doc_id: DocumentId,
        min_page: u32,
        max_page: u32,
    ) -> ZunResult<()> {
        self.enqueue(
            RenderPriority::Control,
            Arc::new(AtomicBool::new(false)),
            None,
            ActorTask::CancelRendersOutside {
                doc_id,
                min_page,
                max_page,
            },
        )
    }

    /// Inspect page geometry and strip-slicing metrics.
    pub fn page_metrics(&self, doc_id: DocumentId, page_index: u32) -> ZunResult<PageMetrics> {
        self.request(RenderPriority::VisibleViewport, None, |reply| {
            ActorTask::PageMetrics {
                doc_id,
                page_index,
                reply,
            }
        })
    }

    /// Render a page at `dpi` with priority and optional cancellation token.
    pub fn render_page(
        &self,
        doc_id: DocumentId,
        page_index: u32,
        dpi: f32,
        priority: RenderPriority,
        cancel: Option<Arc<AtomicBool>>,
    ) -> ZunResult<Arc<RgbaFrame>> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.enqueue(
            priority,
            cancel.unwrap_or_else(|| Arc::new(AtomicBool::new(false))),
            Some((doc_id, page_index)),
            ActorTask::RenderPage {
                doc_id,
                page_index,
                dpi,
                reply,
            },
        )?;
        rx.recv()
            .map_err(|_| ZunError::PdfiumLoad("Actor reply dropped or canceled".to_string()))?
    }

    /// Render a page and return a pre-encoded 12-byte-header IPC packet (zero extra pixel copy).
    pub fn render_page_ipc_packet(
        &self,
        doc_id: DocumentId,
        page_index: u32,
        dpi: f32,
        priority: RenderPriority,
        cancel: Option<Arc<AtomicBool>>,
    ) -> ZunResult<Arc<Vec<u8>>> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.enqueue(
            priority,
            cancel.unwrap_or_else(|| Arc::new(AtomicBool::new(false))),
            Some((doc_id, page_index)),
            ActorTask::RenderPageIpc {
                doc_id,
                page_index,
                dpi,
                reply,
            },
        )?;
        rx.recv()
            .map_err(|_| ZunError::PdfiumLoad("Actor reply dropped or canceled".to_string()))?
    }

    /// Render a crisp un-fringed RGBA bitmap (`<= 64 MiB`) specifically for local OCR.
    pub fn render_page_for_ocr(
        &self,
        doc_id: DocumentId,
        page_index: u32,
        dpi: f32,
    ) -> ZunResult<Arc<RgbaFrame>> {
        self.request(RenderPriority::Adjacent, None, |reply| {
            ActorTask::RenderPageOcr {
                doc_id,
                page_index,
                dpi,
                reply,
            }
        })
    }

    /// Extract Unicode text from a page.
    pub fn extract_text(&self, doc_id: DocumentId, page_index: u32) -> ZunResult<String> {
        self.request(RenderPriority::VisibleViewport, None, |reply| {
            ActorTask::ExtractText {
                doc_id,
                page_index,
                reply,
            }
        })
    }

    /// Extract cycle-guarded TOC bookmarks.
    pub fn extract_toc(&self, doc_id: DocumentId) -> ZunResult<Vec<TocEntry>> {
        self.request(RenderPriority::Adjacent, None, |reply| {
            ActorTask::ExtractToc { doc_id, reply }
        })
    }

    /// Losslessly merge multiple PDFs using `PDFium` `FPDF_ImportPages`.
    pub fn merge_files(&self, inputs: Vec<PathBuf>, output: PathBuf) -> ZunResult<()> {
        self.request(RenderPriority::Adjacent, None, |reply| {
            ActorTask::MergeFiles {
                inputs,
                output,
                reply,
            }
        })
    }

    /// Query geometry and strip-slicing telemetry across all pages.
    pub fn all_page_metrics(&self, doc_id: DocumentId) -> ZunResult<Vec<PageMetrics>> {
        self.request(RenderPriority::Adjacent, None, |reply| {
            ActorTask::AllPageMetrics { doc_id, reply }
        })
    }

    /// Extract positioned text segments from a page.
    pub fn extract_text_spans(
        &self,
        doc_id: DocumentId,
        page_index: u32,
        filter_rect: Option<PdfRect>,
    ) -> ZunResult<Vec<TextSpan>> {
        self.request(RenderPriority::VisibleViewport, None, |reply| {
            ActorTask::ExtractTextSpans {
                doc_id,
                page_index,
                filter_rect,
                reply,
            }
        })
    }

    /// Extract structured tab-separated table text for Excel paste.
    pub fn extract_table_tsv(
        &self,
        doc_id: DocumentId,
        page_index: u32,
        rect: Option<PdfRect>,
    ) -> ZunResult<String> {
        self.request(RenderPriority::VisibleViewport, None, |reply| {
            ActorTask::ExtractTableTsv {
                doc_id,
                page_index,
                rect,
                reply,
            }
        })
    }

    /// Search across all pages for matching Unicode substrings and segment rectangles.
    pub fn search_document(
        &self,
        doc_id: DocumentId,
        query: String,
        match_case: bool,
        max_matches: usize,
    ) -> ZunResult<Vec<SearchMatch>> {
        self.request(RenderPriority::Adjacent, None, |reply| {
            ActorTask::SearchDoc {
                doc_id,
                query,
                match_case,
                max_matches,
                reply,
            }
        })
    }

    /// Swap in-memory OCG-patched PDF bytes for an opened document and clear cached tiles.
    pub fn apply_ocg_patch(
        &self,
        doc_id: DocumentId,
        patched_bytes: Option<Vec<u8>>,
    ) -> ZunResult<()> {
        self.request(RenderPriority::Control, None, |reply| {
            ActorTask::ApplyOcgPatch {
                doc_id,
                patched_bytes,
                reply,
            }
        })
    }

    /// Losslessly extract 1-based page ranges into a new PDF file.
    pub fn split_file(
        &self,
        input: PathBuf,
        password: Option<String>,
        range_spec: String,
        output: PathBuf,
    ) -> ZunResult<u32> {
        self.request(RenderPriority::Adjacent, None, |reply| {
            ActorTask::SplitFile {
                input,
                password,
                range_spec,
                output,
                reply,
            }
        })
    }

    /// Render a single page to PNG at `dpi`.
    pub fn export_page_png(
        &self,
        doc_id: DocumentId,
        page_index: u32,
        dpi: f32,
        out_path: PathBuf,
    ) -> ZunResult<()> {
        self.request(RenderPriority::Adjacent, None, |reply| {
            ActorTask::ExportPagePng {
                doc_id,
                page_index,
                dpi,
                out_path,
                reply,
            }
        })
    }

    /// Prepare print sheets (N-up, grayscale, booklet, poster A3) and optionally spool via OS GDI.
    pub fn print_document(
        &self,
        doc_id: DocumentId,
        options: PrintOptions,
        dpi: f32,
        dry_run: bool,
    ) -> ZunResult<u32> {
        self.request(RenderPriority::Adjacent, None, |reply| {
            ActorTask::PrintDoc {
                doc_id,
                options,
                dpi,
                dry_run,
                reply,
            }
        })
    }

    pub(crate) fn request<T, F>(
        &self,
        priority: RenderPriority,
        cancel: Option<Arc<AtomicBool>>,
        build_task: F,
    ) -> ZunResult<T>
    where
        F: FnOnce(mpsc::SyncSender<ZunResult<T>>) -> ActorTask,
    {
        let (reply, rx) = mpsc::sync_channel(1);
        self.enqueue(
            priority,
            cancel.unwrap_or_else(|| Arc::new(AtomicBool::new(false))),
            None,
            build_task(reply),
        )?;
        rx.recv()
            .map_err(|_| ZunError::PdfiumLoad("Actor reply dropped".to_string()))?
    }

    /// Query current LRU cache telemetry.
    pub fn cache_stats(&self) -> ZunResult<TileCacheStats> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.enqueue(
            RenderPriority::Thumbnail,
            Arc::new(AtomicBool::new(false)),
            None,
            ActorTask::CacheStats { reply },
        )?;
        rx.recv()
            .map_err(|_| ZunError::PdfiumLoad("Actor reply dropped".to_string()))
    }
}

impl Drop for PdfiumActor {
    fn drop(&mut self) {
        let _ = self.enqueue(
            RenderPriority::Control,
            Arc::new(AtomicBool::new(false)),
            None,
            ActorTask::Shutdown,
        );
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

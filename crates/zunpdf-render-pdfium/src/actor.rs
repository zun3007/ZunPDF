//! Dedicated single-threaded `PDFium` actor eliminating global-mutex deadlocks.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};

use pdfium_render::prelude::*;
use zunpdf_core::{
    DocumentId, PageMetrics, PdfRect, PrintOptions, RenderPriority, RgbaFrame, SafetyPolicy,
    SearchMatch, TextSpan, TileKey, TocEntry, ZunError, ZunResult,
};

use crate::actor_ops::{OfficeTask, execute_office_task};
use crate::cache::{BoundedTileCache, DEFAULT_TILE_CACHE_BYTES, TileCacheStats};
use crate::loader::bind_pdfium;
use crate::print::{dispatch_print_job, prepare_print_frames};
use crate::render::{
    extract_page_text, extract_toc_safe, inspect_page_metrics, merge_pdfs_native,
    open_document_path, render_page_rgba,
};
use crate::text::{
    extract_page_text_spans, extract_table_tsv, save_frame_png, search_page_matches,
    split_pdf_native,
};

struct PrioritizedJob {
    priority: RenderPriority,
    seq: u64,
    cancel: Arc<AtomicBool>,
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
        self.priority
            .cmp(&other.priority)
            .then_with(|| other.seq.cmp(&self.seq))
    }
}

pub(crate) enum ActorTask {
    OpenDoc {
        path: PathBuf,
        password: Option<String>,
        reply: mpsc::SyncSender<ZunResult<OpenedSummary>>,
    },
    CloseDoc {
        doc_id: DocumentId,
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
    Shutdown,
}

/// Summary returned synchronously upon opening a document on the actor thread.
#[derive(Debug, Clone)]
pub struct OpenedSummary {
    pub doc_id: DocumentId,
    pub page_count: u32,
}

struct DocEntry {
    path: PathBuf,
    password: Option<String>,
    patched_bytes: Option<Vec<u8>>,
    doc_hash: u64,
    page_count: u32,
}

struct ActorState {
    pdfium: Pdfium,
    policy: SafetyPolicy,
    cache: BoundedTileCache,
    docs: HashMap<DocumentId, DocEntry>,
    next_doc_id: u64,
}

impl ActorState {
    fn open_entry(&self, doc_id: DocumentId) -> ZunResult<PdfDocument<'_>> {
        let entry = self.docs.get(&doc_id).ok_or_else(|| {
            ZunError::InvalidArgument(format!("Unknown DocumentId({})", doc_id.0))
        })?;
        if let Some(bytes) = &entry.patched_bytes {
            return self
                .pdfium
                .load_pdf_from_byte_slice(bytes, entry.password.as_deref())
                .map_err(|err| ZunError::PdfOpen(format!("Patched byte load failure: {err}")));
        }
        open_document_path(&self.pdfium, &entry.path, entry.password.as_deref())
    }

    fn handle_open(&mut self, path: PathBuf, password: Option<String>) -> ZunResult<OpenedSummary> {
        let doc = open_document_path(&self.pdfium, &path, password.as_deref())?;
        let page_count = doc.pages().len().max(0) as u32;
        self.next_doc_id += 1;
        let doc_id = DocumentId(self.next_doc_id);
        let doc_hash = stable_path_hash(&path);
        self.docs.insert(
            doc_id,
            DocEntry {
                path,
                password,
                patched_bytes: None,
                doc_hash,
                page_count,
            },
        );
        Ok(OpenedSummary { doc_id, page_count })
    }

    fn handle_render(
        &mut self,
        doc_id: DocumentId,
        page_index: u32,
        dpi: f32,
    ) -> ZunResult<Arc<RgbaFrame>> {
        let entry = self.docs.get(&doc_id).ok_or_else(|| {
            ZunError::InvalidArgument(format!("Unknown DocumentId({})", doc_id.0))
        })?;
        let doc_hash = entry.doc_hash;
        let page_count = entry.page_count;
        if page_index >= page_count {
            return Err(ZunError::InvalidArgument(format!(
                "Page {page_index} out of bounds ({page_count})"
            )));
        }

        let key = TileKey {
            doc_hash,
            page_index,
            dpi_x10: (dpi * 10.0).round() as u16,
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            rotation: zunpdf_core::PageRotation::Deg0,
        };
        if let Some(hit) = self.cache.get(&key) {
            return Ok(hit);
        }

        let frame = {
            let idx_i32 = i32::try_from(page_index).map_err(|_| {
                ZunError::InvalidArgument(format!("Page index overflow: {page_index}"))
            })?;
            let doc = self.open_entry(doc_id)?;
            let page = doc
                .pages()
                .get(idx_i32)
                .map_err(|err| ZunError::PdfOpen(format!("Page load failed: {err}")))?;
            Arc::new(render_page_rgba(&page, dpi, &self.policy)?)
        };
        self.cache.put(key, Arc::clone(&frame));
        Ok(frame)
    }

    fn handle_page_action<T, F>(&self, doc_id: DocumentId, page_index: u32, f: F) -> ZunResult<T>
    where
        F: FnOnce(&PdfPage<'_>) -> ZunResult<T>,
    {
        let doc = self.open_entry(doc_id)?;
        let idx_i32 = i32::try_from(page_index)
            .map_err(|_| ZunError::InvalidArgument(format!("Page index overflow: {page_index}")))?;
        let page = doc
            .pages()
            .get(idx_i32)
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        f(&page)
    }

    fn handle_search(
        &self,
        doc_id: DocumentId,
        query: &str,
        match_case: bool,
        max_matches: usize,
    ) -> ZunResult<Vec<SearchMatch>> {
        let doc = self.open_entry(doc_id)?;
        let total = doc.pages().len().max(0) as u32;
        let mut all = Vec::new();
        for page_index in 0..total {
            if all.len() >= max_matches {
                break;
            }
            let idx_i32 = i32::try_from(page_index).unwrap_or(i32::MAX);
            let page = doc
                .pages()
                .get(idx_i32)
                .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
            let remaining = max_matches.saturating_sub(all.len());
            all.extend(search_page_matches(
                &page, page_index, query, match_case, remaining,
            )?);
        }
        Ok(all)
    }

    fn handle_apply_ocg_patch(
        &mut self,
        doc_id: DocumentId,
        patched_bytes: Option<Vec<u8>>,
    ) -> ZunResult<()> {
        let entry = self.docs.get_mut(&doc_id).ok_or_else(|| {
            ZunError::InvalidArgument(format!("Unknown DocumentId({})", doc_id.0))
        })?;
        let doc_hash = entry.doc_hash;
        entry.patched_bytes = patched_bytes;
        self.cache.invalidate_doc(doc_hash);
        Ok(())
    }

    fn handle_all_page_metrics(&self, doc_id: DocumentId) -> ZunResult<Vec<PageMetrics>> {
        let doc = self.open_entry(doc_id)?;
        let count = doc.pages().len().max(0) as u32;
        let mut out = Vec::with_capacity(count as usize);
        for idx in 0..count {
            let page = doc
                .pages()
                .get(i32::try_from(idx).unwrap_or(i32::MAX))
                .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
            out.push(inspect_page_metrics(&page, idx));
        }
        Ok(out)
    }

    fn handle_print(
        &self,
        doc_id: DocumentId,
        options: &PrintOptions,
        dpi: f32,
        dry_run: bool,
    ) -> ZunResult<u32> {
        let title = self
            .docs
            .get(&doc_id)
            .and_then(|d| d.path.file_name())
            .map_or_else(
                || "ZunPDF Document".to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
        let doc = self.open_entry(doc_id)?;
        let sheets = prepare_print_frames(&doc, options, dpi, &self.policy)?;
        dispatch_print_job(
            options.printer_name.as_deref(),
            &title,
            &sheets,
            options.copies,
            dry_run,
        )
    }

    fn execute_doc_ops(&mut self, task: ActorTask) -> Option<ActorTask> {
        match task {
            ActorTask::OpenDoc {
                path,
                password,
                reply,
            } => {
                let _ = reply.send(self.handle_open(path, password));
            }
            ActorTask::CloseDoc { doc_id } => {
                if let Some(removed) = self.docs.remove(&doc_id) {
                    self.cache.invalidate_doc(removed.doc_hash);
                }
            }
            ActorTask::PageMetrics {
                doc_id,
                page_index,
                reply,
            } => {
                let _ = reply.send(self.handle_page_action(doc_id, page_index, |page| {
                    Ok(inspect_page_metrics(page, page_index))
                }));
            }
            ActorTask::AllPageMetrics { doc_id, reply } => {
                let _ = reply.send(self.handle_all_page_metrics(doc_id));
            }
            ActorTask::RenderPage {
                doc_id,
                page_index,
                dpi,
                reply,
            } => {
                let _ = reply.send(self.handle_render(doc_id, page_index, dpi));
            }
            ActorTask::ApplyOcgPatch {
                doc_id,
                patched_bytes,
                reply,
            } => {
                let _ = reply.send(self.handle_apply_ocg_patch(doc_id, patched_bytes));
            }
            ActorTask::ExportPagePng {
                doc_id,
                page_index,
                dpi,
                out_path,
                reply,
            } => {
                let res = self
                    .handle_render(doc_id, page_index, dpi)
                    .and_then(|frame| save_frame_png(&frame, &out_path));
                let _ = reply.send(res);
            }
            ActorTask::PrintDoc {
                doc_id,
                options,
                dpi,
                dry_run,
                reply,
            } => {
                let _ = reply.send(self.handle_print(doc_id, &options, dpi, dry_run));
            }
            other => return Some(other),
        }
        None
    }

    fn execute(&mut self, task: ActorTask) -> bool {
        let Some(task) = self.execute_doc_ops(task) else {
            return true;
        };
        match task {
            ActorTask::ExtractText {
                doc_id,
                page_index,
                reply,
            } => {
                let _ = reply.send(self.handle_page_action(doc_id, page_index, extract_page_text));
            }
            ActorTask::ExtractTextSpans {
                doc_id,
                page_index,
                filter_rect,
                reply,
            } => {
                let _ = reply.send(self.handle_page_action(doc_id, page_index, |page| {
                    extract_page_text_spans(page, filter_rect)
                }));
            }
            ActorTask::ExtractTableTsv {
                doc_id,
                page_index,
                rect,
                reply,
            } => {
                let _ =
                    reply.send(self.handle_page_action(doc_id, page_index, |page| {
                        extract_table_tsv(page, rect)
                    }));
            }
            ActorTask::SearchDoc {
                doc_id,
                query,
                match_case,
                max_matches,
                reply,
            } => {
                let _ = reply.send(self.handle_search(doc_id, &query, match_case, max_matches));
            }
            ActorTask::SplitFile {
                input,
                password,
                range_spec,
                output,
                reply,
            } => {
                let _ = reply.send(split_pdf_native(
                    &self.pdfium,
                    &input,
                    password.as_deref(),
                    &range_spec,
                    &output,
                ));
            }
            ActorTask::ExtractToc { doc_id, reply } => {
                let res = self
                    .open_entry(doc_id)
                    .map(|doc| extract_toc_safe(&doc, &self.policy));
                let _ = reply.send(res);
            }
            ActorTask::MergeFiles {
                inputs,
                output,
                reply,
            } => {
                let _ = reply.send(merge_pdfs_native(&self.pdfium, &inputs, &output));
            }
            ActorTask::CacheStats { reply } => {
                let _ = reply.send(self.cache.stats());
            }
            ActorTask::Office(office_task) => {
                execute_office_task(&self.pdfium, &self.policy, office_task);
            }
            ActorTask::Shutdown => return false,
            ActorTask::OpenDoc { .. }
            | ActorTask::CloseDoc { .. }
            | ActorTask::PageMetrics { .. }
            | ActorTask::AllPageMetrics { .. }
            | ActorTask::RenderPage { .. }
            | ActorTask::ApplyOcgPatch { .. }
            | ActorTask::ExportPagePng { .. }
            | ActorTask::PrintDoc { .. } => {}
        }
        true
    }
}

fn stable_path_hash(path: &PathBuf) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hasher);
    hasher.finish()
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
            if !state.execute(job.task) {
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
                let mut state = ActorState {
                    pdfium,
                    policy,
                    cache: BoundedTileCache::new(cap),
                    docs: HashMap::new(),
                    next_doc_id: 0,
                };
                run_actor_loop(&rx, &mut state);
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
        task: ActorTask,
    ) -> ZunResult<()> {
        let seq = self.next_seq.fetch_add(1, AtomicOrdering::Relaxed);
        self.tx
            .send(PrioritizedJob {
                priority,
                seq,
                cancel,
                task,
            })
            .map_err(|_| ZunError::PdfiumLoad("PDFium actor channel closed".to_string()))
    }

    /// Open a document on disk and return its handle + page count.
    pub fn open_path(&self, path: PathBuf, password: Option<String>) -> ZunResult<OpenedSummary> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.enqueue(
            RenderPriority::VisibleViewport,
            Arc::new(AtomicBool::new(false)),
            ActorTask::OpenDoc {
                path,
                password,
                reply,
            },
        )?;
        rx.recv()
            .map_err(|_| ZunError::PdfiumLoad("Actor reply dropped".to_string()))?
    }

    /// Close an opened document and evict its tiles from the LRU cache.
    pub fn close_doc(&self, doc_id: DocumentId) -> ZunResult<()> {
        self.enqueue(
            RenderPriority::Thumbnail,
            Arc::new(AtomicBool::new(false)),
            ActorTask::CloseDoc { doc_id },
        )
    }

    /// Inspect page geometry and strip-slicing metrics.
    pub fn page_metrics(&self, doc_id: DocumentId, page_index: u32) -> ZunResult<PageMetrics> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.enqueue(
            RenderPriority::VisibleViewport,
            Arc::new(AtomicBool::new(false)),
            ActorTask::PageMetrics {
                doc_id,
                page_index,
                reply,
            },
        )?;
        rx.recv()
            .map_err(|_| ZunError::PdfiumLoad("Actor reply dropped".to_string()))?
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

    /// Extract Unicode text from a page.
    pub fn extract_text(&self, doc_id: DocumentId, page_index: u32) -> ZunResult<String> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.enqueue(
            RenderPriority::VisibleViewport,
            Arc::new(AtomicBool::new(false)),
            ActorTask::ExtractText {
                doc_id,
                page_index,
                reply,
            },
        )?;
        rx.recv()
            .map_err(|_| ZunError::PdfiumLoad("Actor reply dropped".to_string()))?
    }

    /// Extract cycle-guarded TOC bookmarks.
    pub fn extract_toc(&self, doc_id: DocumentId) -> ZunResult<Vec<TocEntry>> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.enqueue(
            RenderPriority::Adjacent,
            Arc::new(AtomicBool::new(false)),
            ActorTask::ExtractToc { doc_id, reply },
        )?;
        rx.recv()
            .map_err(|_| ZunError::PdfiumLoad("Actor reply dropped".to_string()))?
    }

    /// Losslessly merge multiple PDFs using `PDFium` `FPDF_ImportPages`.
    pub fn merge_files(&self, inputs: Vec<PathBuf>, output: PathBuf) -> ZunResult<()> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.enqueue(
            RenderPriority::VisibleViewport,
            Arc::new(AtomicBool::new(false)),
            ActorTask::MergeFiles {
                inputs,
                output,
                reply,
            },
        )?;
        rx.recv()
            .map_err(|_| ZunError::PdfiumLoad("Actor reply dropped".to_string()))?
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
        self.request(RenderPriority::VisibleViewport, None, |reply| {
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
        self.request(RenderPriority::VisibleViewport, None, |reply| {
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
        self.request(RenderPriority::VisibleViewport, None, |reply| {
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
        self.request(RenderPriority::VisibleViewport, None, |reply| {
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
        self.request(RenderPriority::VisibleViewport, None, |reply| {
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
            ActorTask::CacheStats { reply },
        )?;
        rx.recv()
            .map_err(|_| ZunError::PdfiumLoad("Actor reply dropped".to_string()))
    }
}

impl Drop for PdfiumActor {
    fn drop(&mut self) {
        let _ = self.enqueue(
            RenderPriority::VisibleViewport,
            Arc::new(AtomicBool::new(false)),
            ActorTask::Shutdown,
        );
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

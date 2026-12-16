//! Persistent `PdfDocument` cache, OCG epoch isolation, and render tile lookup for `PdfiumActor`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::RgbaImage;
use pdfium_render::prelude::*;
use zunpdf_core::{
    DocumentId, OcrTextBlock, PageMetrics, PageOrientationHint, PageRotation, PrintOptions,
    ProtectOptions, RgbaFrame, SafetyPolicy, SearchMatch, SearchOptions, TableLineSegments,
    TileKey, TocEntry, ZunError, ZunResult,
};

use crate::actor::ActorTask;
use crate::actor_ops::execute_office_task;
use crate::cache::BoundedTileCache;
use crate::print::print_document_streaming;
use crate::render::{
    extract_page_text, extract_toc_safe, inspect_page_metrics, merge_pdfs_native,
    open_document_path, render_page_rgba_options,
};
use crate::search::search_document_unicode_with_ocr;
use crate::text::{
    extract_page_text_spans_raw_with_lines, extract_table_tsv_with_ocr, merge_live_ocr_spans,
    save_frame_png, split_pdf_native,
};

/// Summary returned synchronously upon opening a document on the actor thread.
#[derive(Debug, Clone)]
pub struct OpenedSummary {
    pub doc_id: DocumentId,
    pub page_count: u32,
}

/// Single-pass open bundle (`OpenedSummary` + all page metrics + cycle-safe TOC).
#[derive(Debug, Clone)]
pub struct OpenedFullSummary {
    pub summary: OpenedSummary,
    pub metrics: Vec<PageMetrics>,
    pub toc: Vec<TocEntry>,
}

#[derive(Clone)]
pub(crate) struct HistoryFrame {
    pub(crate) bytes: Vec<u8>,
    pub(crate) ocr_blocks: HashMap<u32, Vec<OcrTextBlock>>,
    pub(crate) table_lines: HashMap<u32, TableLineSegments>,
    pub(crate) orientation_hints: HashMap<u32, PageOrientationHint>,
    pub(crate) ocr_embedded_pages: HashSet<u32>,
    pub(crate) password: Option<String>,
    pub(crate) protect_options: Option<ProtectOptions>,
    pub(crate) initial_owner_locked: bool,
}

pub(crate) struct DocEntry {
    pub(crate) path: PathBuf,
    pub(crate) password: Option<String>,
    pub(crate) initial_owner_locked: bool,
    pub(crate) protect_options: Option<ProtectOptions>,
    pub(crate) patched_bytes: Option<Vec<u8>>,
    pub(crate) open_doc: Option<PdfDocument<'static>>,
    pub(crate) ocg_epoch: u64,
    pub(crate) page_count: u32,
    pub(crate) is_dirty: bool,
    pub(crate) clean_undo_depth: Option<usize>,
    pub(crate) undo_stack: VecDeque<HistoryFrame>,
    pub(crate) redo_stack: VecDeque<HistoryFrame>,
    pub(crate) ocr_blocks: HashMap<u32, Vec<OcrTextBlock>>,
    pub(crate) table_lines: HashMap<u32, TableLineSegments>,
    pub(crate) orientation_hints: HashMap<u32, PageOrientationHint>,
    pub(crate) ocr_embedded_pages: HashSet<u32>,
    pub(crate) base_scan_rasters: HashMap<u32, RgbaImage>,
    pub(crate) scan_working_rasters: HashMap<u32, RgbaImage>,
}

impl DocEntry {
    pub(crate) fn cache_key_hash(&self, doc_id: DocumentId) -> u64 {
        doc_id.0.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ self.ocg_epoch
    }
}

pub(crate) fn quantize_render_dpi(raw: f32) -> f32 {
    let finite = if raw.is_finite() { raw } else { 144.0 };
    let clamped = finite.clamp(36.0, 360.0);
    if clamped <= 96.0 {
        (clamped / 4.0).round() * 4.0
    } else {
        (clamped / 8.0).round() * 8.0
    }
}

fn lexical_normalize_path(path: &Path) -> PathBuf {
    use std::path::Component;
    let joined;
    let src = if path.is_relative() {
        if let Ok(cwd) = std::env::current_dir() {
            joined = cwd.join(path);
            joined.as_path()
        } else {
            path
        }
    } else {
        path
    };
    let mut out = PathBuf::new();
    for comp in src.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                let can_pop = out
                    .components()
                    .next_back()
                    .is_some_and(|c| matches!(c, Component::Normal(_)));
                if can_pop {
                    out.pop();
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub(crate) fn paths_refer_same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if let (Ok(ca), Ok(cb)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        return ca == cb;
    }
    let na = lexical_normalize_path(a);
    let nb = lexical_normalize_path(b);
    if na == nb {
        return true;
    }
    #[cfg(windows)]
    {
        let sa = na.to_string_lossy();
        let sb = nb.to_string_lossy();
        let sa = sa.strip_prefix(r"\\?\").unwrap_or(&sa);
        let sb = sb.strip_prefix(r"\\?\").unwrap_or(&sb);
        sa.to_lowercase() == sb.to_lowercase()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub(crate) struct ActorState {
    pub(crate) pdfium: &'static Pdfium,
    pub(crate) policy: SafetyPolicy,
    pub(crate) cache: BoundedTileCache,
    pub(crate) docs: HashMap<DocumentId, DocEntry>,
    pub(crate) next_doc_id: u64,
}

impl ActorState {
    fn load_doc_ref(pdfium: &'static Pdfium, entry: &DocEntry) -> ZunResult<PdfDocument<'static>> {
        if let Some(bytes) = &entry.patched_bytes {
            return pdfium
                .load_pdf_from_byte_vec(bytes.clone(), entry.password.as_deref())
                .map_err(|err| ZunError::PdfOpen(format!("Patched byte load failure: {err}")));
        }
        open_document_path(pdfium, &entry.path, entry.password.as_deref())
    }

    pub(crate) fn ensure_open_doc(
        &mut self,
        doc_id: DocumentId,
    ) -> ZunResult<&PdfDocument<'static>> {
        let pdfium = self.pdfium;
        let entry = self.docs.get_mut(&doc_id).ok_or_else(|| {
            ZunError::InvalidArgument(format!("Unknown DocumentId({})", doc_id.0))
        })?;
        if entry.open_doc.is_none() {
            entry.open_doc = Some(Self::load_doc_ref(pdfium, entry)?);
        }
        entry
            .open_doc
            .as_ref()
            .ok_or_else(|| ZunError::PdfOpen("Missing opened PDF handle".into()))
    }

    pub(crate) fn release_handles_for_path(&mut self, target: &Path) {
        for entry in self.docs.values_mut() {
            if paths_refer_same_file(&entry.path, target) {
                entry.open_doc = None;
            }
        }
    }

    pub(crate) fn invalidate_cache_for_path(&mut self, target: &Path) {
        let hashes: Vec<u64> = self
            .docs
            .iter_mut()
            .filter(|(_, e)| paths_refer_same_file(&e.path, target))
            .map(|(id, e)| {
                let prev = e.cache_key_hash(*id);
                e.ocg_epoch = e.ocg_epoch.saturating_add(1);
                e.open_doc = None;
                prev
            })
            .collect();
        for hash in hashes {
            self.cache.invalidate_doc(hash);
        }
    }

    pub(crate) fn handle_open(
        &mut self,
        path: PathBuf,
        password: Option<String>,
    ) -> ZunResult<OpenedSummary> {
        let doc = open_document_path(self.pdfium, &path, password.as_deref())?;
        let page_count = doc.pages().len().max(0) as u32;
        let initial_owner_locked = password.as_deref().is_none_or(str::is_empty)
            && zunpdf_struct::inspect_structure(&path, &[])
                .is_ok_and(|s| s.encryption.is_encrypted);
        self.next_doc_id += 1;
        let doc_id = DocumentId(self.next_doc_id);
        self.docs.insert(
            doc_id,
            DocEntry {
                path,
                password,
                initial_owner_locked,
                protect_options: None,
                patched_bytes: None,
                open_doc: Some(doc),
                ocg_epoch: 0,
                page_count,
                is_dirty: false,
                clean_undo_depth: Some(0),
                undo_stack: VecDeque::new(),
                redo_stack: VecDeque::new(),
                ocr_blocks: HashMap::new(),
                table_lines: HashMap::new(),
                orientation_hints: HashMap::new(),
                ocr_embedded_pages: HashSet::new(),
                base_scan_rasters: HashMap::new(),
                scan_working_rasters: HashMap::new(),
            },
        );
        Ok(OpenedSummary { doc_id, page_count })
    }

    pub(crate) fn handle_open_with_summary(
        &mut self,
        path: PathBuf,
        password: Option<String>,
    ) -> ZunResult<OpenedFullSummary> {
        let summary = self.handle_open(path, password)?;
        let metrics = match self.handle_all_page_metrics(summary.doc_id) {
            Ok(m) => m,
            Err(err) => {
                self.docs.remove(&summary.doc_id);
                return Err(err);
            }
        };
        let policy = self.policy;
        let toc = match self.ensure_open_doc(summary.doc_id) {
            Ok(doc) => extract_toc_safe(doc, &policy),
            Err(err) => {
                self.docs.remove(&summary.doc_id);
                return Err(err);
            }
        };
        Ok(OpenedFullSummary {
            summary,
            metrics,
            toc,
        })
    }

    fn prepare_render_key(
        &self,
        doc_id: DocumentId,
        page_index: u32,
        dpi: f32,
    ) -> ZunResult<(TileKey, f32)> {
        let entry = self.docs.get(&doc_id).ok_or_else(|| {
            ZunError::InvalidArgument(format!("Unknown DocumentId({})", doc_id.0))
        })?;
        if page_index >= entry.page_count {
            return Err(ZunError::InvalidArgument(format!(
                "Page {page_index} out of bounds ({})",
                entry.page_count
            )));
        }
        let q_dpi = quantize_render_dpi(dpi);
        let key = TileKey {
            doc_hash: entry.cache_key_hash(doc_id),
            page_index,
            dpi_x10: (q_dpi * 10.0).round() as u16,
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            rotation: PageRotation::Deg0,
        };
        Ok((key, q_dpi))
    }

    fn render_and_store(
        &mut self,
        doc_id: DocumentId,
        page_index: u32,
        key: TileKey,
        dpi: f32,
    ) -> ZunResult<(Arc<RgbaFrame>, Arc<Vec<u8>>)> {
        let policy = self.policy;
        let frame = {
            let idx_i32 = i32::try_from(page_index).map_err(|_| {
                ZunError::InvalidArgument(format!("Page index overflow: {page_index}"))
            })?;
            let doc = self.ensure_open_doc(doc_id)?;
            let page = doc
                .pages()
                .get(idx_i32)
                .map_err(|err| ZunError::PdfOpen(format!("Page load failed: {err}")))?;
            Arc::new(render_page_rgba_options(&page, dpi, &policy, true)?)
        };
        let packet = self.cache.put(key, Arc::clone(&frame));
        Ok((frame, packet))
    }

    pub(crate) fn handle_render(
        &mut self,
        doc_id: DocumentId,
        page_index: u32,
        dpi: f32,
    ) -> ZunResult<Arc<RgbaFrame>> {
        let (key, q_dpi) = self.prepare_render_key(doc_id, page_index, dpi)?;
        if let Some(hit) = self.cache.get(&key) {
            return Ok(hit);
        }
        let (frame, _) = self.render_and_store(doc_id, page_index, key, q_dpi)?;
        Ok(frame)
    }

    pub(crate) fn handle_render_ipc(
        &mut self,
        doc_id: DocumentId,
        page_index: u32,
        dpi: f32,
    ) -> ZunResult<Arc<Vec<u8>>> {
        let (key, q_dpi) = self.prepare_render_key(doc_id, page_index, dpi)?;
        if let Some(packet) = self.cache.get_ipc_packet(&key) {
            return Ok(packet);
        }
        let (_, packet) = self.render_and_store(doc_id, page_index, key, q_dpi)?;
        Ok(packet)
    }

    pub(crate) fn handle_render_ocr(
        &mut self,
        doc_id: DocumentId,
        page_index: u32,
        dpi: f32,
    ) -> ZunResult<Arc<RgbaFrame>> {
        let ocr_policy = SafetyPolicy {
            max_tile_bytes: 64 * 1024 * 1024,
            ..self.policy
        };
        let safe_dpi = if dpi.is_finite() {
            dpi.clamp(120.0, 400.0)
        } else {
            300.0
        };
        let idx_i32 = i32::try_from(page_index)
            .map_err(|_| ZunError::InvalidArgument(format!("Page index overflow: {page_index}")))?;
        let doc = self.ensure_open_doc(doc_id)?;
        let page = doc
            .pages()
            .get(idx_i32)
            .map_err(|err| ZunError::PdfOpen(format!("Page load failed: {err}")))?;
        Ok(Arc::new(render_page_rgba_options(
            &page,
            safe_dpi,
            &ocr_policy,
            false,
        )?))
    }

    pub(crate) fn handle_page_action<T, F>(
        &mut self,
        doc_id: DocumentId,
        page_index: u32,
        f: F,
    ) -> ZunResult<T>
    where
        F: FnOnce(&PdfPage<'_>) -> ZunResult<T>,
    {
        let doc = self.ensure_open_doc(doc_id)?;
        let idx_i32 = i32::try_from(page_index)
            .map_err(|_| ZunError::InvalidArgument(format!("Page index overflow: {page_index}")))?;
        let page = doc
            .pages()
            .get(idx_i32)
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        f(&page)
    }

    pub(crate) fn handle_search(
        &mut self,
        doc_id: DocumentId,
        query: &str,
        match_case: bool,
        max_matches: usize,
    ) -> ZunResult<Vec<SearchMatch>> {
        let (ocr_blocks, table_lines) = {
            let entry = self.docs.get(&doc_id).ok_or_else(|| {
                ZunError::InvalidArgument(format!("Unknown DocumentId({})", doc_id.0))
            })?;
            (entry.ocr_blocks.clone(), entry.table_lines.clone())
        };
        let doc = self.ensure_open_doc(doc_id)?;
        let opts = SearchOptions {
            match_case,
            match_diacritics: true,
            max_matches,
        };
        Ok(search_document_unicode_with_ocr(doc, query, &opts, &ocr_blocks, &table_lines)?.matches)
    }

    pub(crate) fn handle_apply_ocg_patch(
        &mut self,
        doc_id: DocumentId,
        patched_bytes: Option<Vec<u8>>,
    ) -> ZunResult<()> {
        let old_hash = {
            let entry = self.docs.get_mut(&doc_id).ok_or_else(|| {
                ZunError::InvalidArgument(format!("Unknown DocumentId({})", doc_id.0))
            })?;
            let prev = entry.cache_key_hash(doc_id);
            entry.patched_bytes = patched_bytes;
            entry.open_doc = None;
            entry.ocg_epoch = entry.ocg_epoch.saturating_add(1);
            prev
        };
        self.cache.invalidate_doc(old_hash);
        Ok(())
    }

    pub(crate) fn handle_all_page_metrics(
        &mut self,
        doc_id: DocumentId,
    ) -> ZunResult<Vec<PageMetrics>> {
        let doc = self.ensure_open_doc(doc_id)?;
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

    pub(crate) fn handle_print(
        &mut self,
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
        let policy = self.policy;
        let doc = self.ensure_open_doc(doc_id)?;
        print_document_streaming(doc, &title, options, dpi, &policy, dry_run)
    }

    pub(crate) fn execute_task(&mut self, task: ActorTask) -> bool {
        let Some(remaining) = self.execute_doc_ops(task) else {
            return true;
        };
        let Some(remaining) = self.execute_text_ops(remaining) else {
            return true;
        };
        self.execute_misc_ops(remaining)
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
            ActorTask::OpenDocWithSummary {
                path,
                password,
                reply,
            } => {
                let _ = reply.send(self.handle_open_with_summary(path, password));
            }
            ActorTask::CloseDoc { doc_id } => {
                if let Some(removed) = self.docs.remove(&doc_id) {
                    self.cache.invalidate_doc(removed.cache_key_hash(doc_id));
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
            ActorTask::RenderPageIpc {
                doc_id,
                page_index,
                dpi,
                reply,
            } => {
                let _ = reply.send(self.handle_render_ipc(doc_id, page_index, dpi));
            }
            ActorTask::RenderPageOcr {
                doc_id,
                page_index,
                dpi,
                reply,
            } => {
                let _ = reply.send(self.handle_render_ocr(doc_id, page_index, dpi));
            }
            ActorTask::ApplyOcgPatch {
                doc_id,
                patched_bytes,
                reply,
            } => {
                let _ = reply.send(self.handle_apply_ocg_patch(doc_id, patched_bytes));
            }
            other => return Some(other),
        }
        None
    }

    pub(crate) fn cached_page_ocr(
        &self,
        doc_id: DocumentId,
        page_index: u32,
    ) -> (Option<Vec<OcrTextBlock>>, Option<TableLineSegments>) {
        let entry = self.docs.get(&doc_id);
        (
            entry.and_then(|e| e.ocr_blocks.get(&page_index)).cloned(),
            entry.and_then(|e| e.table_lines.get(&page_index)).cloned(),
        )
    }

    fn execute_text_ops(&mut self, task: ActorTask) -> Option<ActorTask> {
        match task {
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
            ActorTask::ExtractText {
                doc_id,
                page_index,
                reply,
            } => {
                let (ocr, lines) = self.cached_page_ocr(doc_id, page_index);
                let res = self.handle_page_action(doc_id, page_index, |page| {
                    let native = extract_page_text(page)?;
                    if native.trim().is_empty()
                        && let Some(blocks) = ocr.as_deref()
                        && !blocks.is_empty()
                    {
                        let spans = merge_live_ocr_spans(Vec::new(), blocks, lines.as_ref(), None);
                        return Ok(spans
                            .into_iter()
                            .map(|s| s.text)
                            .collect::<Vec<_>>()
                            .join("\n"));
                    }
                    Ok(native)
                });
                let _ = reply.send(res);
            }
            ActorTask::ExtractTextSpans {
                doc_id,
                page_index,
                filter_rect,
                reply,
            } => {
                let (ocr, lines) = self.cached_page_ocr(doc_id, page_index);
                let res = self.handle_page_action(doc_id, page_index, |page| {
                    let (native, used_lines) =
                        extract_page_text_spans_raw_with_lines(page, filter_rect, lines.as_ref())?;
                    Ok(merge_live_ocr_spans(
                        native,
                        ocr.as_deref().unwrap_or(&[]),
                        Some(&used_lines),
                        filter_rect,
                    ))
                });
                let _ = reply.send(res);
            }
            ActorTask::ExtractTableTsv {
                doc_id,
                page_index,
                rect,
                reply,
            } => {
                let (ocr, lines) = self.cached_page_ocr(doc_id, page_index);
                let res = self.handle_page_action(doc_id, page_index, |page| {
                    extract_table_tsv_with_ocr(page, rect, ocr.as_deref(), lines.as_ref())
                });
                let _ = reply.send(res);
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
            other => return Some(other),
        }
        None
    }

    fn execute_misc_ops(&mut self, task: ActorTask) -> bool {
        match task {
            ActorTask::SplitFile {
                input,
                password,
                range_spec,
                output,
                reply,
            } => {
                self.release_handles_for_path(&output);
                let _ = reply.send(split_pdf_native(
                    self.pdfium,
                    &input,
                    password.as_deref(),
                    &range_spec,
                    &output,
                ));
                self.invalidate_cache_for_path(&output);
            }
            ActorTask::ExtractToc { doc_id, reply } => {
                let policy = self.policy;
                let res = self
                    .ensure_open_doc(doc_id)
                    .map(|doc| extract_toc_safe(doc, &policy));
                let _ = reply.send(res);
            }
            ActorTask::MergeFiles {
                inputs,
                output,
                reply,
            } => {
                self.release_handles_for_path(&output);
                let _ = reply.send(merge_pdfs_native(self.pdfium, &inputs, &output));
                self.invalidate_cache_for_path(&output);
            }
            ActorTask::CacheStats { reply } => {
                let _ = reply.send(self.cache.stats());
            }
            ActorTask::Office(office_task) => {
                let target = office_task.output_target().map(Path::to_path_buf);
                if let Some(ref p) = target {
                    self.release_handles_for_path(p);
                }
                execute_office_task(self.pdfium, &self.policy, office_task);
                if let Some(ref p) = target {
                    self.invalidate_cache_for_path(p);
                }
            }
            ActorTask::Edit(edit_task) => {
                self.execute_edit_task(edit_task);
            }
            ActorTask::Shutdown => return false,
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_refer_same_file_handles_lexical_dot_segments_and_case() {
        let a = Path::new("alpha/./beta/../report.pdf");
        let b = Path::new("alpha/report.pdf");
        assert!(paths_refer_same_file(a, b));

        #[cfg(windows)]
        {
            let upper = Path::new(r"C:\Temp\Sub\..\DOC.PDF");
            let lower = Path::new(r"c:\temp\doc.pdf");
            assert!(paths_refer_same_file(upper, lower));
        }
    }
}

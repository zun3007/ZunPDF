//! Wave 2 `PdfiumActor` tasks for Unicode search, links, inline editing, 64 MiB undo/redo, and safe atomic save.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::SyncSender;

use pdfium_render::prelude::*;
use zunpdf_core::{
    AnnotationMutationRequest, DocMutationStatus, DocumentId, EditableTextBlock, OcrTextBlock,
    PageAnnotationItem, PageMetrics, PageOrientationHint, PdfLinkRegion, ProtectOptions,
    RenderPriority, SearchDocumentResponse, SearchOptions, TableLineSegments, TextEditCommit,
    TextSpan, ZunError, ZunResult,
};

use crate::actor::{ActorTask, PdfiumActor};
use crate::actor_state::{ActorState, DocEntry, HistoryFrame, paths_refer_same_file};
use crate::actor_wal::{
    embed_pending_ocr_into_bytes, maybe_encrypt_doc_bytes, remove_staging_wal, write_staging_wal,
};
use crate::edit_engine::{
    apply_inline_text_edit_with_scan_cache, editable_blocks_from_ocr, inspect_page_editable_blocks,
};
use crate::office_ops::write_bytes_atomic;
use crate::search::{extract_page_links, search_document_unicode_with_ocr};

/// Hard per-document undo/redo byte cap (`64 MiB`).
pub const MAX_UNDO_REDO_BYTES: usize = 64 * 1024 * 1024;

type Reply<T> = SyncSender<ZunResult<T>>;
type DocBytesPayload = (Vec<u8>, PathBuf, Option<String>);
type MutationReply = Reply<(DocMutationStatus, Vec<PageMetrics>)>;

pub(crate) enum EditTask {
    SearchDocumentV2(
        DocumentId,
        String,
        SearchOptions,
        Reply<SearchDocumentResponse>,
    ),
    ExtractPageLinks(DocumentId, u32, Reply<Vec<PdfLinkRegion>>),
    InspectEditableBlocks(DocumentId, u32, Reply<Vec<EditableTextBlock>>),
    ApplyInlineTextEdit(DocumentId, TextEditCommit, MutationReply),
    CurrentDocBytes(DocumentId, Reply<DocBytesPayload>),
    StageBytesMutation(DocumentId, Vec<u8>, MutationReply),
    UndoDocument(DocumentId, MutationReply),
    RedoDocument(DocumentId, MutationReply),
    MutationStatus(DocumentId, Reply<DocMutationStatus>),
    SaveDocument(DocumentId, Option<PathBuf>, Reply<DocMutationStatus>),
    ReleasePathHandles(PathBuf, Reply<()>),
    SetPageOcrBlocks(
        DocumentId,
        u32,
        Vec<OcrTextBlock>,
        Option<TableLineSegments>,
        Option<PageOrientationHint>,
        Reply<()>,
    ),
    GetPageOcrBlocks(DocumentId, u32, Reply<Vec<OcrTextBlock>>),
    HasBaseScanRaster(DocumentId, u32, Reply<bool>),
    WriteStagingWal(DocumentId, Reply<PathBuf>),
    RemoveStagingWal(DocumentId, Reply<()>),
    ListPageAnnotations(DocumentId, u32, Reply<Vec<PageAnnotationItem>>),
    MutateAnnotation(DocumentId, AnnotationMutationRequest, MutationReply),
    DeskewScannedPage(DocumentId, u32, Option<f32>, MutationReply),
    StageProtectOptions(DocumentId, Option<ProtectOptions>, MutationReply),
    ExtractStructuredPage(DocumentId, u32, Reply<(Vec<TextSpan>, TableLineSegments)>),
    AnyDocDirty(Reply<bool>),
    PlainDocBytes(DocumentId, Reply<Vec<u8>>),
    CurrentDocPassword(DocumentId, Reply<Option<String>>),
    EditableBlocksFromCachedOcr(DocumentId, u32, Reply<Vec<EditableTextBlock>>),
}

fn stack_byte_len(stack: &VecDeque<HistoryFrame>) -> usize {
    stack.iter().map(|f| f.bytes.len()).sum()
}

fn push_history_bounded(entry: &mut DocEntry, to_undo: bool, frame: HistoryFrame) -> bool {
    let byte_len = frame.bytes.len();
    if byte_len > MAX_UNDO_REDO_BYTES {
        if to_undo {
            entry.clean_undo_depth = None;
        }
        return false;
    }
    let (primary, secondary) = if to_undo {
        (&mut entry.undo_stack, &mut entry.redo_stack)
    } else {
        (&mut entry.redo_stack, &mut entry.undo_stack)
    };
    while stack_byte_len(primary) + stack_byte_len(secondary) + byte_len > MAX_UNDO_REDO_BYTES {
        let popped_undo = if primary.pop_front().is_some() {
            to_undo
        } else if secondary.pop_front().is_some() {
            !to_undo
        } else {
            break;
        };
        if popped_undo {
            entry.clean_undo_depth = entry.clean_undo_depth.and_then(|d| d.checked_sub(1));
        }
    }
    primary.push_back(frame);
    true
}

fn build_status(entry: &DocEntry) -> DocMutationStatus {
    DocMutationStatus {
        is_dirty: entry.is_dirty,
        can_undo: !entry.undo_stack.is_empty(),
        can_redo: !entry.redo_stack.is_empty(),
        page_count: entry.page_count,
    }
}

fn clone_pages_to_plain_bytes(pdfium: &Pdfium, doc: &PdfDocument<'_>) -> ZunResult<Vec<u8>> {
    let mut dest = pdfium
        .create_new_pdf()
        .map_err(|e| ZunError::PdfOpen(format!("create_new_pdf failed: {e}")))?;
    let count = doc.pages().len().max(0);
    if count > 0 {
        dest.pages_mut()
            .copy_pages_from_document(doc, &format!("1-{count}"), 0)
            .map_err(|e| ZunError::PdfOpen(format!("Copy pages failed: {e}")))?;
    }
    dest.save_to_bytes()
        .map_err(|e| ZunError::PdfOpen(format!("save_to_bytes failed: {e}")))
}

fn try_plain_bytes_from_disk(
    pdfium: &Pdfium,
    source_path: &Path,
    password: Option<&str>,
) -> (Option<Vec<u8>>, bool) {
    let Ok(raw) = std::fs::read(source_path) else {
        return (None, password.is_some_and(|p| !p.is_empty()));
    };
    let pws: Vec<&str> = password.filter(|s| !s.is_empty()).into_iter().collect();
    let label = source_path.display().to_string();
    match zunpdf_struct::load_document_tolerant_bytes(&raw, &label, &pws) {
        Ok(mut loaded) => {
            if !loaded.encryption.is_encrypted {
                return (Some(raw), false);
            }
            if loaded.doc.is_encrypted() {
                return (None, true);
            }
            loaded.doc.trailer.remove(b"Encrypt");
            loaded.doc.encryption_state = None;
            let mut plain = Vec::new();
            let valid = loaded.doc.save_to(&mut plain).is_ok()
                && pdfium.load_pdf_from_byte_slice(&plain, None).is_ok();
            (valid.then_some(plain), true)
        }
        Err(ZunError::PasswordRequired) => (None, true),
        Err(_) => (
            None,
            password.is_some_and(|p| !p.is_empty())
                || zunpdf_struct::inspect_structure_bytes(&raw, &label, &[])
                    .is_ok_and(|s| s.encryption.is_encrypted),
        ),
    }
}

impl ActorState {
    pub(crate) fn entry_mut(&mut self, doc_id: DocumentId) -> ZunResult<&mut DocEntry> {
        self.docs
            .get_mut(&doc_id)
            .ok_or_else(|| ZunError::InvalidArgument(format!("Unknown DocumentId({})", doc_id.0)))
    }

    pub(crate) fn current_plain_bytes(&mut self, doc_id: DocumentId) -> ZunResult<Vec<u8>> {
        let (source_path, password) = {
            let entry = self.entry_mut(doc_id)?;
            if let Some(bytes) = entry.patched_bytes.clone() {
                return Ok(bytes);
            }
            (entry.path.clone(), entry.password.clone())
        };
        let pdfium = self.pdfium;
        let (disk_plain, is_encrypted) =
            try_plain_bytes_from_disk(pdfium, &source_path, password.as_deref());
        if let Some(plain) = disk_plain {
            return Ok(plain);
        }
        let doc = self.ensure_open_doc(doc_id)?;
        if is_encrypted {
            return clone_pages_to_plain_bytes(pdfium, doc);
        }
        doc.save_to_bytes()
            .or_else(|_| clone_pages_to_plain_bytes(pdfium, doc))
    }

    pub(crate) fn swap_doc_bytes_and_metrics(
        &mut self,
        doc_id: DocumentId,
        new_plain_bytes: Vec<u8>,
        page_count: u32,
    ) -> ZunResult<(DocMutationStatus, Vec<PageMetrics>)> {
        let old_hash = {
            let entry = self.entry_mut(doc_id)?;
            let prev = entry.cache_key_hash(doc_id);
            entry.patched_bytes = Some(new_plain_bytes);
            entry.open_doc = None;
            entry.ocg_epoch = entry.ocg_epoch.saturating_add(1);
            entry.page_count = page_count;
            entry.is_dirty = entry.clean_undo_depth != Some(entry.undo_stack.len());
            prev
        };
        self.cache.invalidate_doc(old_hash);
        let metrics = self.handle_all_page_metrics(doc_id)?;
        Ok((build_status(self.entry_mut(doc_id)?), metrics))
    }

    pub(crate) fn record_undo_snapshot(
        &mut self,
        doc_id: DocumentId,
        prev_bytes: Vec<u8>,
    ) -> ZunResult<()> {
        let entry = self.entry_mut(doc_id)?;
        entry.redo_stack.clear();
        if entry
            .clean_undo_depth
            .is_some_and(|d| d > entry.undo_stack.len())
        {
            entry.clean_undo_depth = None;
        }
        let frame = HistoryFrame {
            bytes: prev_bytes,
            ocr_blocks: entry.ocr_blocks.clone(),
            table_lines: entry.table_lines.clone(),
            orientation_hints: entry.orientation_hints.clone(),
            ocr_embedded_pages: entry.ocr_embedded_pages.clone(),
            password: entry.password.clone(),
            protect_options: entry.protect_options.clone(),
            initial_owner_locked: entry.initial_owner_locked,
        };
        let _ = push_history_bounded(entry, true, frame);
        Ok(())
    }

    fn handle_inspect_editable_blocks(
        &mut self,
        doc_id: DocumentId,
        page_index: u32,
    ) -> ZunResult<Vec<EditableTextBlock>> {
        let (ocr, lines) = self.cached_page_ocr(doc_id, page_index);
        let doc = self.ensure_open_doc(doc_id)?;
        let idx = i32::try_from(page_index)
            .map_err(|_| ZunError::InvalidArgument(format!("Page {page_index} overflow")))?;
        let page = doc
            .pages()
            .get(idx)
            .map_err(|e| ZunError::PdfOpen(e.to_string()))?;
        let mut blocks = inspect_page_editable_blocks(doc, &page, page_index)?;
        if let Some(ocr_blocks) = ocr.as_deref()
            && !ocr_blocks.is_empty()
        {
            let ocr_editable =
                editable_blocks_from_ocr(doc, &page, page_index, ocr_blocks, lines.as_ref());
            if blocks.is_empty() {
                return Ok(ocr_editable);
            }
            for ob in ocr_editable {
                let ob_area = ob.rect.area().max(1.0);
                let overlaps_existing = blocks.iter().any(|eb| {
                    eb.rect
                        .intersect(ob.rect)
                        .is_some_and(|ix| ix.area() > ob_area * 0.35)
                });
                if !overlaps_existing {
                    blocks.push(ob);
                }
            }
        }
        Ok(blocks)
    }

    fn handle_apply_inline_text_edit(
        &mut self,
        doc_id: DocumentId,
        commit: &TextEditCommit,
    ) -> ZunResult<(DocMutationStatus, Vec<PageMetrics>)> {
        let page_count = self.entry_mut(doc_id)?.page_count;
        if commit.page_index >= page_count {
            return Err(ZunError::InvalidArgument(format!(
                "Page {} out of bounds ({page_count})",
                commit.page_index
            )));
        }
        let (password, mut base_slot, mut working_slot) = {
            let entry = self.entry_mut(doc_id)?;
            (
                entry.password.clone(),
                entry.base_scan_rasters.get(&commit.page_index).cloned(),
                entry.scan_working_rasters.get(&commit.page_index).cloned(),
            )
        };
        let prev_bytes = self.current_plain_bytes(doc_id)?;
        let pdfium = self.pdfium;
        let mut mutable_doc = pdfium
            .load_pdf_from_byte_vec(prev_bytes.clone(), password.as_deref())
            .map_err(|e| ZunError::PdfOpen(format!("Editable doc load failure: {e}")))?;
        apply_inline_text_edit_with_scan_cache(
            pdfium,
            &mut mutable_doc,
            commit.page_index,
            commit,
            Some(&mut base_slot),
            Some(&mut working_slot),
        )?;
        let raw_bytes = mutable_doc
            .save_to_bytes()
            .map_err(|e| ZunError::PdfOpen(format!("save_to_bytes failed: {e}")))?;
        let new_page_count = mutable_doc.pages().len().max(0) as u32;
        drop(mutable_doc);
        {
            let entry = self.entry_mut(doc_id)?;
            if let Some(base) = base_slot {
                entry.base_scan_rasters.insert(commit.page_index, base);
            }
            if let Some(working) = working_slot {
                entry
                    .scan_working_rasters
                    .insert(commit.page_index, working);
            }
        }
        let new_bytes =
            zunpdf_struct::load_document_tolerant_bytes(&raw_bytes, "inline_edit.pdf", &[])
                .and_then(|mut l| {
                    zunpdf_struct::compress_structural_doc(&mut l.doc, false)?;
                    zunpdf_struct::save_compact_pdf(&mut l.doc)
                })
                .unwrap_or(raw_bytes);
        self.record_undo_snapshot(doc_id, prev_bytes)?;
        self.swap_doc_bytes_and_metrics(doc_id, new_bytes, new_page_count)
    }

    fn handle_stage_bytes_mutation(
        &mut self,
        doc_id: DocumentId,
        new_plain_bytes: Vec<u8>,
    ) -> ZunResult<(DocMutationStatus, Vec<PageMetrics>)> {
        let password = self.entry_mut(doc_id)?.password.clone();
        let new_page_count = self
            .pdfium
            .load_pdf_from_byte_slice(&new_plain_bytes, password.as_deref())
            .map_err(|e| ZunError::PdfOpen(format!("Staged PDF validation failed: {e}")))?
            .pages()
            .len()
            .max(0) as u32;
        let prev_bytes = self.current_plain_bytes(doc_id)?;
        self.record_undo_snapshot(doc_id, prev_bytes)?;
        {
            let entry = self.entry_mut(doc_id)?;
            entry.scan_working_rasters.clear();
            entry.base_scan_rasters.clear();
            entry.ocr_blocks.clear();
            entry.ocr_embedded_pages.clear();
            entry.table_lines.clear();
            entry.orientation_hints.clear();
        }
        self.swap_doc_bytes_and_metrics(doc_id, new_plain_bytes, new_page_count)
    }

    fn apply_history_step(
        &mut self,
        doc_id: DocumentId,
        is_undo: bool,
    ) -> ZunResult<(DocMutationStatus, Vec<PageMetrics>)> {
        let target_frame = {
            let entry = self.entry_mut(doc_id)?;
            if is_undo {
                entry.undo_stack.pop_back()
            } else {
                entry.redo_stack.pop_back()
            }
        };
        let Some(target_frame) = target_frame else {
            let metrics = self.handle_all_page_metrics(doc_id)?;
            return Ok((build_status(self.entry_mut(doc_id)?), metrics));
        };
        let cur_bytes = self.current_plain_bytes(doc_id)?;
        let password = self.entry_mut(doc_id)?.password.clone();
        let target_pages = self
            .pdfium
            .load_pdf_from_byte_slice(&target_frame.bytes, password.as_deref())
            .map_err(|e| ZunError::PdfOpen(format!("History snapshot corrupt: {e}")))?
            .pages()
            .len()
            .max(0) as u32;
        let entry = self.entry_mut(doc_id)?;
        let cur_frame = HistoryFrame {
            bytes: cur_bytes,
            ocr_blocks: std::mem::replace(&mut entry.ocr_blocks, target_frame.ocr_blocks),
            table_lines: std::mem::replace(&mut entry.table_lines, target_frame.table_lines),
            orientation_hints: std::mem::replace(
                &mut entry.orientation_hints,
                target_frame.orientation_hints,
            ),
            ocr_embedded_pages: std::mem::replace(
                &mut entry.ocr_embedded_pages,
                target_frame.ocr_embedded_pages,
            ),
            password: std::mem::replace(&mut entry.password, target_frame.password),
            protect_options: std::mem::replace(
                &mut entry.protect_options,
                target_frame.protect_options,
            ),
            initial_owner_locked: std::mem::replace(
                &mut entry.initial_owner_locked,
                target_frame.initial_owner_locked,
            ),
        };
        entry.scan_working_rasters.clear();
        let _ = push_history_bounded(entry, !is_undo, cur_frame);
        if !entry.undo_stack.is_empty() || entry.clean_undo_depth != Some(0) {
            entry.base_scan_rasters.clear();
        }
        self.swap_doc_bytes_and_metrics(doc_id, target_frame.bytes, target_pages)
    }

    fn current_authoritative_bytes(
        &mut self,
        doc_id: DocumentId,
    ) -> ZunResult<(Vec<u8>, Vec<u32>)> {
        let plain_bytes = self.current_plain_bytes(doc_id)?;
        let (password, ocr_blocks, embedded_pages) = {
            let entry = self.entry_mut(doc_id)?;
            (
                entry.password.clone(),
                entry.ocr_blocks.clone(),
                entry.ocr_embedded_pages.clone(),
            )
        };
        embed_pending_ocr_into_bytes(
            self.pdfium,
            plain_bytes,
            password.as_deref(),
            &ocr_blocks,
            &embedded_pages,
        )
    }

    fn handle_save_document(
        &mut self,
        doc_id: DocumentId,
        output_path: Option<PathBuf>,
    ) -> ZunResult<DocMutationStatus> {
        let (plain_bytes, newly_embedded) = self.current_authoritative_bytes(doc_id)?;
        let (source_path, target_path, same_file, final_bytes) = {
            let entry = self.entry_mut(doc_id)?;
            let target = output_path.unwrap_or_else(|| entry.path.clone());
            let same = paths_refer_same_file(&target, &entry.path);
            let final_bytes = maybe_encrypt_doc_bytes(entry, plain_bytes)?;
            (entry.path.clone(), target, same, final_bytes)
        };
        self.release_handles_for_path(&target_path);
        write_bytes_atomic(&final_bytes, &target_path)?;
        self.invalidate_cache_for_path(&target_path);
        let _ = remove_staging_wal(&target_path);
        if same_file {
            let _ = remove_staging_wal(&source_path);
        }
        let entry = self.entry_mut(doc_id)?;
        if !same_file {
            entry.path = target_path;
        }
        for page_idx in newly_embedded {
            entry.ocr_embedded_pages.insert(page_idx);
        }
        entry.base_scan_rasters.clear();
        (
            entry.patched_bytes,
            entry.open_doc,
            entry.clean_undo_depth,
            entry.is_dirty,
        ) = (None, None, Some(entry.undo_stack.len()), false);
        Ok(build_status(entry))
    }

    pub(crate) fn execute_edit_task(&mut self, task: EditTask) {
        match task {
            EditTask::SearchDocumentV2(id, q, o, r) => {
                let res = self
                    .entry_mut(id)
                    .map(|e| (e.ocr_blocks.clone(), e.table_lines.clone()))
                    .and_then(|(ocr, lines)| {
                        let d = self.ensure_open_doc(id)?;
                        search_document_unicode_with_ocr(d, &q, &o, &ocr, &lines)
                    });
                let _ = r.send(res);
            }
            EditTask::ExtractPageLinks(id, p, r) => {
                let _ = r.send(self.handle_page_action(id, p, extract_page_links));
            }
            EditTask::InspectEditableBlocks(id, p, r) => {
                let _ = r.send(self.handle_inspect_editable_blocks(id, p));
            }
            EditTask::ApplyInlineTextEdit(id, c, r) => {
                let _ = r.send(self.handle_apply_inline_text_edit(id, &c));
            }
            EditTask::CurrentDocBytes(id, r) => {
                let res = self.current_authoritative_bytes(id).and_then(|(b, _)| {
                    let e = self.entry_mut(id)?;
                    Ok((b, e.path.clone(), e.password.clone()))
                });
                let _ = r.send(res);
            }
            EditTask::StageBytesMutation(id, b, r) => {
                let _ = r.send(self.handle_stage_bytes_mutation(id, b));
            }
            other => self.execute_history_edit_task(other),
        }
    }

    fn execute_history_edit_task(&mut self, task: EditTask) {
        match task {
            EditTask::UndoDocument(id, r) => {
                let _ = r.send(self.apply_history_step(id, true));
            }
            EditTask::RedoDocument(id, r) => {
                let _ = r.send(self.apply_history_step(id, false));
            }
            EditTask::MutationStatus(id, r) => {
                let _ = r.send(self.entry_mut(id).map(|e| build_status(e)));
            }
            EditTask::SaveDocument(id, out, r) => {
                let _ = r.send(self.handle_save_document(id, out));
            }
            EditTask::ReleasePathHandles(path, r) => {
                self.invalidate_cache_for_path(&path);
                let _ = r.send(Ok(()));
            }
            EditTask::PlainDocBytes(id, r) => {
                let _ = r.send(self.current_plain_bytes(id));
            }
            EditTask::CurrentDocPassword(id, r) => {
                let _ = r.send(self.entry_mut(id).map(|e| e.password.clone()));
            }
            other => self.execute_ocr_wal_annot_task(other),
        }
    }

    fn execute_ocr_wal_annot_task(&mut self, task: EditTask) {
        match task {
            EditTask::SetPageOcrBlocks(id, p, blocks, lines, hint, r) => {
                let _ = r.send(self.handle_set_page_ocr_blocks(id, p, blocks, lines, hint));
            }
            EditTask::GetPageOcrBlocks(id, p, r) => {
                let _ = r.send(self.handle_get_page_ocr_blocks(id, p));
            }
            EditTask::HasBaseScanRaster(id, p, r) => {
                let _ = r.send(
                    self.entry_mut(id)
                        .map(|e| e.base_scan_rasters.contains_key(&p)),
                );
            }
            EditTask::WriteStagingWal(id, r) => {
                let res = self.current_authoritative_bytes(id).and_then(|(b, _)| {
                    let entry = self.entry_mut(id)?;
                    let out_bytes = maybe_encrypt_doc_bytes(entry, b)?;
                    write_staging_wal(&entry.path, &out_bytes)
                });
                let _ = r.send(res);
            }
            EditTask::RemoveStagingWal(id, r) => {
                let res = self
                    .entry_mut(id)
                    .map(|e| e.path.clone())
                    .and_then(|p| remove_staging_wal(&p));
                let _ = r.send(res);
            }
            other => self.execute_annot_protect_task(other),
        }
    }

    fn execute_annot_protect_task(&mut self, task: EditTask) {
        match task {
            EditTask::ListPageAnnotations(id, p, r) => {
                let _ = r.send(self.handle_list_page_annotations(id, p));
            }
            EditTask::MutateAnnotation(id, req, r) => {
                let _ = r.send(self.handle_mutate_annotation(id, &req));
            }
            EditTask::DeskewScannedPage(id, p, deg, r) => {
                let _ = r.send(self.handle_deskew_scanned_page(id, p, deg));
            }
            EditTask::StageProtectOptions(id, opts, r) => {
                let _ = r.send(self.handle_stage_protect_options(id, opts));
            }
            EditTask::ExtractStructuredPage(id, p, r) => {
                let _ = r.send(self.handle_extract_structured_page(id, p));
            }
            EditTask::AnyDocDirty(r) => {
                let _ = r.send(Ok(self.docs.values().any(|e| e.is_dirty)));
            }
            EditTask::EditableBlocksFromCachedOcr(id, p, r) => {
                let _ = r.send(self.handle_editable_blocks_from_cached_ocr(id, p));
            }
            _ => {}
        }
    }
}

impl PdfiumActor {
    /// Search across all pages with Unicode NFC/NFD normalization, case/diacritic folding, and diagnostics.
    pub fn search_document_v2(
        &self,
        doc_id: DocumentId,
        query: String,
        opts: SearchOptions,
    ) -> ZunResult<SearchDocumentResponse> {
        self.request(RenderPriority::Adjacent, None, |r| {
            ActorTask::Edit(EditTask::SearchDocumentV2(doc_id, query, opts, r))
        })
    }

    /// Extract clickable internal page destinations and external URI links from `page_index`.
    pub fn extract_page_links(
        &self,
        doc_id: DocumentId,
        page_index: u32,
    ) -> ZunResult<Vec<PdfLinkRegion>> {
        self.request(RenderPriority::VisibleViewport, None, |r| {
            ActorTask::Edit(EditTask::ExtractPageLinks(doc_id, page_index, r))
        })
    }

    /// Inspect editable text blocks (line/paragraph clusters + collision limits + scan backdrop).
    pub fn inspect_editable_blocks(
        &self,
        doc_id: DocumentId,
        page_index: u32,
    ) -> ZunResult<Vec<EditableTextBlock>> {
        self.request(RenderPriority::VisibleViewport, None, |r| {
            ActorTask::Edit(EditTask::InspectEditableBlocks(doc_id, page_index, r))
        })
    }

    /// Apply an inline vector or scanned-paper text edit and record a bounded undo snapshot.
    pub fn apply_inline_text_edit(
        &self,
        doc_id: DocumentId,
        commit: TextEditCommit,
    ) -> ZunResult<(DocMutationStatus, Vec<PageMetrics>)> {
        self.request(RenderPriority::Control, None, |r| {
            ActorTask::Edit(EditTask::ApplyInlineTextEdit(doc_id, commit, r))
        })
    }

    /// Retrieve current unencrypted PDF bytes, source path, and optional password for `doc_id`.
    pub fn current_doc_bytes(&self, doc_id: DocumentId) -> ZunResult<DocBytesPayload> {
        self.request(RenderPriority::Control, None, |r| {
            ActorTask::Edit(EditTask::CurrentDocBytes(doc_id, r))
        })
    }

    /// Stage externally produced plain PDF bytes onto `doc_id`, pushing an undo snapshot.
    pub fn stage_bytes_mutation(
        &self,
        doc_id: DocumentId,
        new_plain_bytes: Vec<u8>,
    ) -> ZunResult<(DocMutationStatus, Vec<PageMetrics>)> {
        self.request(RenderPriority::Control, None, |r| {
            ActorTask::Edit(EditTask::StageBytesMutation(doc_id, new_plain_bytes, r))
        })
    }

    /// Undo the latest staged/inline mutation on `doc_id`.
    pub fn undo_document(
        &self,
        doc_id: DocumentId,
    ) -> ZunResult<(DocMutationStatus, Vec<PageMetrics>)> {
        self.request(RenderPriority::Control, None, |r| {
            ActorTask::Edit(EditTask::UndoDocument(doc_id, r))
        })
    }

    /// Redo the latest undone mutation on `doc_id`.
    pub fn redo_document(
        &self,
        doc_id: DocumentId,
    ) -> ZunResult<(DocMutationStatus, Vec<PageMetrics>)> {
        self.request(RenderPriority::Control, None, |r| {
            ActorTask::Edit(EditTask::RedoDocument(doc_id, r))
        })
    }

    /// Query dirty/undo/redo/page-count mutation status for `doc_id`.
    pub fn mutation_status(&self, doc_id: DocumentId) -> ZunResult<DocMutationStatus> {
        self.request(RenderPriority::VisibleViewport, None, |r| {
            ActorTask::Edit(EditTask::MutationStatus(doc_id, r))
        })
    }

    /// Atomically save `doc_id` (in-place when `output_path` is `None`), preserving encryption and releasing file locks.
    pub fn save_document(
        &self,
        doc_id: DocumentId,
        output_path: Option<PathBuf>,
    ) -> ZunResult<DocMutationStatus> {
        self.request(RenderPriority::Control, None, |r| {
            ActorTask::Edit(EditTask::SaveDocument(doc_id, output_path, r))
        })
    }

    /// Release any open `PDFium` file handles referencing `path` before external overwrite.
    pub fn release_path_handles(&self, path: PathBuf) -> ZunResult<()> {
        self.request(RenderPriority::Control, None, |r| {
            ActorTask::Edit(EditTask::ReleasePathHandles(path, r))
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use super::*;

    #[test]
    fn bounded_history_eviction_and_oversize_update_clean_undo_depth() {
        let mut e = DocEntry {
            path: PathBuf::from("sample.pdf"),
            password: None,
            patched_bytes: None,
            open_doc: None,
            ocg_epoch: 0,
            page_count: 1,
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
            initial_owner_locked: false,
            protect_options: None,
        };
        let mk_frame = |fill: u8, mb: usize| HistoryFrame {
            bytes: vec![fill; mb * 1024 * 1024],
            ocr_blocks: HashMap::new(),
            table_lines: HashMap::new(),
            orientation_hints: HashMap::new(),
            ocr_embedded_pages: HashSet::new(),
            password: None,
            protect_options: None,
            initial_owner_locked: false,
        };
        assert!(push_history_bounded(&mut e, true, mk_frame(1, 35)));
        assert_eq!(e.clean_undo_depth, Some(0));
        e.clean_undo_depth = Some(1);
        assert!(push_history_bounded(&mut e, true, mk_frame(2, 35)));
        assert_eq!((e.undo_stack.len(), e.clean_undo_depth), (1, Some(0)));
        assert!(!push_history_bounded(
            &mut e,
            true,
            HistoryFrame {
                bytes: vec![3; MAX_UNDO_REDO_BYTES + 1],
                ..mk_frame(3, 0)
            }
        ));
        assert_eq!(e.clean_undo_depth, None);
    }
}

//! Live OCR cache, `.staging.pdf` atomic WAL helpers, annotation CRUD, and deskew actor handlers.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use pdfium_render::prelude::Pdfium;
use zunpdf_core::{
    AnnotationMutationRequest, DocMutationStatus, DocumentId, EditableTextBlock, OcrTextBlock,
    PageAnnotationItem, PageMetrics, PageOrientationHint, ProtectOptions, RenderPriority,
    TableLineSegments, TextSpan, ZunError, ZunResult,
};

use crate::actor::{ActorTask, PdfiumActor};
use crate::actor_edit::EditTask;
use crate::actor_state::{ActorState, DocEntry};
use crate::annotations_crud::{list_page_annotations_from_bytes, mutate_annotation_in_bytes};
use crate::edit_engine::editable_blocks_from_ocr;
use crate::ocr_embed::embed_ocr_blocks_on_doc;
use crate::office_ops::{deskew_scanned_page_in_doc, write_bytes_atomic};
use crate::render::{encrypt_owner_locked_bytes, maybe_reencrypt_bytes};
use crate::text::{extract_page_text_spans_raw_with_lines, merge_live_ocr_spans};

/// Encrypt document bytes with AES-256 when `protect_options`, open password, or owner-lock is active.
pub(crate) fn maybe_encrypt_doc_bytes(
    entry: &DocEntry,
    plain_bytes: Vec<u8>,
) -> ZunResult<Vec<u8>> {
    if let Some(opts) = &entry.protect_options {
        zunpdf_struct::encrypt_pdf_bytes_aes256(&plain_bytes, opts)
    } else if entry.password.as_deref().is_some_and(|s| !s.is_empty()) {
        maybe_reencrypt_bytes(plain_bytes, entry.password.as_deref())
    } else if entry.initial_owner_locked {
        encrypt_owner_locked_bytes(&plain_bytes)
    } else {
        Ok(plain_bytes)
    }
}

/// Compute the sibling `.staging.pdf` WAL file path for `target_path`.
#[must_use]
pub fn staging_wal_path(target_path: &Path) -> PathBuf {
    let name = target_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("document.pdf");
    target_path.with_file_name(format!(".{name}.staging.pdf"))
}

/// Atomically write uncommitted live PDF bytes to the sibling `.staging.pdf` WAL.
pub fn write_staging_wal(target_path: &Path, bytes: &[u8]) -> ZunResult<PathBuf> {
    let wal_path = staging_wal_path(target_path);
    write_bytes_atomic(bytes, &wal_path)?;
    Ok(wal_path)
}

/// Read an existing `.staging.pdf` WAL if present, returning `None` when absent.
pub fn read_staging_wal(target_path: &Path) -> ZunResult<Option<Vec<u8>>> {
    let wal_path = staging_wal_path(target_path);
    if !wal_path.is_file() {
        return Ok(None);
    }
    let bytes = std::fs::read(&wal_path)?;
    Ok(Some(bytes))
}

/// Remove the sibling `.staging.pdf` WAL if it exists (idempotent).
pub fn remove_staging_wal(target_path: &Path) -> ZunResult<()> {
    let wal_path = staging_wal_path(target_path);
    match std::fs::remove_file(&wal_path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(ZunError::Io(e)),
    }
}

/// Embed any `ocr_blocks` pages not yet present in `embedded_pages` into an in-memory PDF buffer.
pub(crate) fn embed_pending_ocr_into_bytes(
    pdfium: &Pdfium,
    plain_bytes: Vec<u8>,
    password: Option<&str>,
    ocr_blocks: &HashMap<u32, Vec<OcrTextBlock>>,
    embedded_pages: &HashSet<u32>,
) -> ZunResult<(Vec<u8>, Vec<u32>)> {
    let pending: HashMap<u32, Vec<OcrTextBlock>> = ocr_blocks
        .iter()
        .filter(|(page_idx, blocks)| !blocks.is_empty() && !embedded_pages.contains(page_idx))
        .map(|(&idx, blocks)| (idx, blocks.clone()))
        .collect();
    if pending.is_empty() {
        return Ok((plain_bytes, Vec::new()));
    }
    let pending_pages: Vec<u32> = pending.keys().copied().collect();
    let mut doc = pdfium
        .load_pdf_from_byte_vec(plain_bytes, password)
        .map_err(|e| ZunError::PdfOpen(format!("Pending OCR embed load failed: {e}")))?;
    let _ = embed_ocr_blocks_on_doc(&mut doc, &pending)?;
    let out_bytes = doc
        .save_to_bytes()
        .map_err(|e| ZunError::PdfOpen(format!("Pending OCR save_to_bytes failed: {e}")))?;
    Ok((out_bytes, pending_pages))
}

impl ActorState {
    pub(crate) fn handle_set_page_ocr_blocks(
        &mut self,
        doc_id: DocumentId,
        page_index: u32,
        blocks: Vec<OcrTextBlock>,
        table_lines: Option<TableLineSegments>,
        orientation_hint: Option<PageOrientationHint>,
    ) -> ZunResult<()> {
        let entry = self.entry_mut(doc_id)?;
        if page_index >= entry.page_count {
            return Err(ZunError::InvalidArgument(format!(
                "Page {page_index} out of bounds ({})",
                entry.page_count
            )));
        }
        if blocks.is_empty() {
            entry.ocr_blocks.remove(&page_index);
        } else {
            entry.ocr_blocks.insert(page_index, blocks);
        }
        if let Some(lines) = table_lines {
            entry.table_lines.insert(page_index, lines);
        }
        if let Some(hint) = orientation_hint {
            entry.orientation_hints.insert(page_index, hint);
        }
        entry.ocr_embedded_pages.remove(&page_index);
        // Background Auto-OCR cache updates must NEVER force `is_dirty = true`.
        Ok(())
    }

    pub(crate) fn handle_get_page_ocr_blocks(
        &mut self,
        doc_id: DocumentId,
        page_index: u32,
    ) -> ZunResult<Vec<OcrTextBlock>> {
        let entry = self.entry_mut(doc_id)?;
        Ok(entry
            .ocr_blocks
            .get(&page_index)
            .cloned()
            .unwrap_or_default())
    }

    pub(crate) fn handle_list_page_annotations(
        &mut self,
        doc_id: DocumentId,
        page_index: u32,
    ) -> ZunResult<Vec<PageAnnotationItem>> {
        let password = self.entry_mut(doc_id)?.password.clone();
        let bytes = self.current_plain_bytes(doc_id)?;
        list_page_annotations_from_bytes(&bytes, password.as_deref(), page_index)
    }

    pub(crate) fn handle_mutate_annotation(
        &mut self,
        doc_id: DocumentId,
        req: &AnnotationMutationRequest,
    ) -> ZunResult<(DocMutationStatus, Vec<PageMetrics>)> {
        let password = self.entry_mut(doc_id)?.password.clone();
        let prev_bytes = self.current_plain_bytes(doc_id)?;
        let new_bytes =
            mutate_annotation_in_bytes(self.pdfium, &prev_bytes, password.as_deref(), req)?;
        let new_page_count = self.entry_mut(doc_id)?.page_count;
        self.record_undo_snapshot(doc_id, prev_bytes)?;
        self.swap_doc_bytes_and_metrics(doc_id, new_bytes, new_page_count)
    }

    pub(crate) fn handle_deskew_scanned_page(
        &mut self,
        doc_id: DocumentId,
        page_index: u32,
        skew_deg: Option<f32>,
    ) -> ZunResult<(DocMutationStatus, Vec<PageMetrics>)> {
        let (page_count, password, resolved_skew) = {
            let entry = self.entry_mut(doc_id)?;
            let deg = skew_deg.unwrap_or_else(|| {
                entry
                    .orientation_hints
                    .get(&page_index)
                    .map_or(0.0, |h| h.skew_deg)
            });
            (entry.page_count, entry.password.clone(), deg)
        };
        if page_index >= page_count {
            return Err(ZunError::InvalidArgument(format!(
                "Page {page_index} out of bounds ({page_count})"
            )));
        }
        let prev_bytes = self.current_plain_bytes(doc_id)?;
        let mut doc = self
            .pdfium
            .load_pdf_from_byte_vec(prev_bytes.clone(), password.as_deref())
            .map_err(|e| ZunError::PdfOpen(format!("Deskew doc load failed: {e}")))?;
        deskew_scanned_page_in_doc(&mut doc, page_index, resolved_skew)?;
        let new_bytes = doc
            .save_to_bytes()
            .map_err(|e| ZunError::PdfOpen(format!("Deskew save_to_bytes failed: {e}")))?;
        drop(doc);
        self.record_undo_snapshot(doc_id, prev_bytes)?;
        {
            let entry = self.entry_mut(doc_id)?;
            entry.ocr_blocks.remove(&page_index);
            entry.ocr_embedded_pages.remove(&page_index);
            entry.table_lines.remove(&page_index);
            entry.orientation_hints.remove(&page_index);
            entry.base_scan_rasters.remove(&page_index);
            entry.scan_working_rasters.remove(&page_index);
        }
        self.swap_doc_bytes_and_metrics(doc_id, new_bytes, page_count)
    }

    pub(crate) fn handle_stage_protect_options(
        &mut self,
        doc_id: DocumentId,
        options: Option<ProtectOptions>,
    ) -> ZunResult<(DocMutationStatus, Vec<PageMetrics>)> {
        let prev_bytes = self.current_plain_bytes(doc_id)?;
        let page_count = self.entry_mut(doc_id)?.page_count;
        self.record_undo_snapshot(doc_id, prev_bytes.clone())?;
        {
            let entry = self.entry_mut(doc_id)?;
            entry.password = options
                .as_ref()
                .map(|o| o.user_password.clone())
                .filter(|pw| !pw.is_empty());
            if options.is_none() {
                entry.initial_owner_locked = false;
            }
            entry.protect_options = options;
        }
        self.swap_doc_bytes_and_metrics(doc_id, prev_bytes, page_count)
    }

    pub(crate) fn handle_extract_structured_page(
        &mut self,
        doc_id: DocumentId,
        page_index: u32,
    ) -> ZunResult<(Vec<TextSpan>, TableLineSegments)> {
        let (ocr, lines) = self.cached_page_ocr(doc_id, page_index);
        self.handle_page_action(doc_id, page_index, |page| {
            let (native, used_lines) =
                extract_page_text_spans_raw_with_lines(page, None, lines.as_ref())?;
            let spans = merge_live_ocr_spans(
                native,
                ocr.as_deref().unwrap_or(&[]),
                Some(&used_lines),
                None,
            );
            Ok((spans, used_lines))
        })
    }

    pub(crate) fn handle_editable_blocks_from_cached_ocr(
        &mut self,
        doc_id: DocumentId,
        page_index: u32,
    ) -> ZunResult<Vec<EditableTextBlock>> {
        let (ocr, lines) = self.cached_page_ocr(doc_id, page_index);
        let Some(ocr_blocks) = ocr.as_deref().filter(|b| !b.is_empty()) else {
            return Ok(Vec::new());
        };
        let doc = self.ensure_open_doc(doc_id)?;
        let idx = i32::try_from(page_index)
            .map_err(|_| ZunError::InvalidArgument(format!("Page {page_index} overflow")))?;
        let page = doc
            .pages()
            .get(idx)
            .map_err(|e| ZunError::PdfOpen(e.to_string()))?;
        Ok(editable_blocks_from_ocr(
            doc,
            &page,
            page_index,
            ocr_blocks,
            lines.as_ref(),
        ))
    }
}

impl PdfiumActor {
    /// Cache live background OCR blocks, table lines, and orientation hints in `DocEntry` without marking dirty.
    pub fn set_page_ocr_blocks(
        &self,
        doc_id: DocumentId,
        page_index: u32,
        blocks: Vec<OcrTextBlock>,
        table_lines: Option<TableLineSegments>,
        orientation_hint: Option<PageOrientationHint>,
    ) -> ZunResult<()> {
        self.request(RenderPriority::Adjacent, None, |r| {
            ActorTask::Edit(EditTask::SetPageOcrBlocks(
                doc_id,
                page_index,
                blocks,
                table_lines,
                orientation_hint,
                r,
            ))
        })
    }

    /// Retrieve cached live OCR blocks for `page_index`.
    pub fn get_page_ocr_blocks(
        &self,
        doc_id: DocumentId,
        page_index: u32,
    ) -> ZunResult<Vec<OcrTextBlock>> {
        self.request(RenderPriority::VisibleViewport, None, |r| {
            ActorTask::Edit(EditTask::GetPageOcrBlocks(doc_id, page_index, r))
        })
    }

    /// Convert cached live OCR blocks for `page_index` into `EditableTextBlock`s without re-running OCR.
    pub fn editable_blocks_from_cached_ocr(
        &self,
        doc_id: DocumentId,
        page_index: u32,
    ) -> ZunResult<Vec<EditableTextBlock>> {
        self.request(RenderPriority::VisibleViewport, None, |r| {
            ActorTask::Edit(EditTask::EditableBlocksFromCachedOcr(doc_id, page_index, r))
        })
    }

    /// Return whether a pristine pre-edit base scan raster is cached for `page_index`.
    pub fn has_base_scan_raster(&self, doc_id: DocumentId, page_index: u32) -> ZunResult<bool> {
        self.request(RenderPriority::VisibleViewport, None, |r| {
            ActorTask::Edit(EditTask::HasBaseScanRaster(doc_id, page_index, r))
        })
    }

    /// Atomically flush live RAM bytes (including uncommitted edits and pending `Tr 3` OCR) to `.staging.pdf`.
    pub fn write_doc_staging_wal(&self, doc_id: DocumentId) -> ZunResult<PathBuf> {
        self.request(RenderPriority::Control, None, |r| {
            ActorTask::Edit(EditTask::WriteStagingWal(doc_id, r))
        })
    }

    /// Remove any `.staging.pdf` WAL associated with `doc_id`.
    pub fn remove_doc_staging_wal(&self, doc_id: DocumentId) -> ZunResult<()> {
        self.request(RenderPriority::Control, None, |r| {
            ActorTask::Edit(EditTask::RemoveStagingWal(doc_id, r))
        })
    }

    /// List existing `/Annots` entries on `page_index`.
    pub fn list_page_annotations(
        &self,
        doc_id: DocumentId,
        page_index: u32,
    ) -> ZunResult<Vec<PageAnnotationItem>> {
        self.request(RenderPriority::VisibleViewport, None, |r| {
            ActorTask::Edit(EditTask::ListPageAnnotations(doc_id, page_index, r))
        })
    }

    /// Add, update, or delete a page annotation on `doc_id`, updating `is_dirty` and undo history.
    pub fn mutate_annotation(
        &self,
        doc_id: DocumentId,
        req: AnnotationMutationRequest,
    ) -> ZunResult<(DocMutationStatus, Vec<PageMetrics>)> {
        self.request(RenderPriority::Control, None, |r| {
            ActorTask::Edit(EditTask::MutateAnnotation(doc_id, req, r))
        })
    }

    /// Rotate a scanned page's raster by `-skew_deg`, clear stale page OCR blocks, and mark dirty.
    pub fn deskew_scanned_page(
        &self,
        doc_id: DocumentId,
        page_index: u32,
        skew_deg: Option<f32>,
    ) -> ZunResult<(DocMutationStatus, Vec<PageMetrics>)> {
        self.request(RenderPriority::Control, None, |r| {
            ActorTask::Edit(EditTask::DeskewScannedPage(doc_id, page_index, skew_deg, r))
        })
    }

    /// Stage AES-256 protection options (or `None` to unlock) in-place on `doc_id` for save-time encryption.
    pub fn stage_protect_options(
        &self,
        doc_id: DocumentId,
        options: Option<ProtectOptions>,
    ) -> ZunResult<(DocMutationStatus, Vec<PageMetrics>)> {
        self.request(RenderPriority::Control, None, |r| {
            ActorTask::Edit(EditTask::StageProtectOptions(doc_id, options, r))
        })
    }

    /// Extract merged native + live-OCR `TextSpan`s and `TableLineSegments` for structured Office export.
    pub fn extract_structured_page(
        &self,
        doc_id: DocumentId,
        page_index: u32,
    ) -> ZunResult<(Vec<TextSpan>, TableLineSegments)> {
        self.request(RenderPriority::Adjacent, None, |r| {
            ActorTask::Edit(EditTask::ExtractStructuredPage(doc_id, page_index, r))
        })
    }

    /// Return `true` when any currently open document in the actor has uncommitted modifications.
    pub fn has_any_dirty_doc(&self) -> ZunResult<bool> {
        self.request(RenderPriority::Control, None, |r| {
            ActorTask::Edit(EditTask::AnyDocDirty(r))
        })
    }

    /// Retrieve current unencrypted bytes without embedding pending background OCR layers.
    pub fn current_plain_doc_bytes(&self, doc_id: DocumentId) -> ZunResult<Vec<u8>> {
        self.request(RenderPriority::Adjacent, None, |r| {
            ActorTask::Edit(EditTask::PlainDocBytes(doc_id, r))
        })
    }

    /// Retrieve the active password tracked for `doc_id`.
    pub fn current_doc_password(&self, doc_id: DocumentId) -> ZunResult<Option<String>> {
        self.request(RenderPriority::VisibleViewport, None, |r| {
            ActorTask::Edit(EditTask::CurrentDocPassword(doc_id, r))
        })
    }
}

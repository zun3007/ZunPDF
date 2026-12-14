//! Wave 2 `PdfiumActor` tasks for Unicode search, links, inline editing, 64 MiB undo/redo, and safe atomic save.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::SyncSender;

use pdfium_render::prelude::*;
use zunpdf_core::{
    DocMutationStatus, DocumentId, EditableTextBlock, PageMetrics, PdfLinkRegion, RenderPriority,
    SearchDocumentResponse, SearchOptions, TextEditCommit, ZunError, ZunResult,
};

use crate::actor::{ActorTask, PdfiumActor};
use crate::actor_state::{ActorState, DocEntry, paths_refer_same_file};
use crate::edit_engine::{apply_inline_text_edit, inspect_page_editable_blocks};
use crate::office_ops::write_bytes_atomic;
use crate::render::maybe_reencrypt_source;
use crate::search::{extract_page_links, search_document_unicode};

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
}

fn stack_byte_len(stack: &VecDeque<Vec<u8>>) -> usize {
    stack.iter().map(Vec::len).sum()
}

fn push_history_bounded(entry: &mut DocEntry, to_undo: bool, bytes: Vec<u8>) -> bool {
    if bytes.len() > MAX_UNDO_REDO_BYTES {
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
    while stack_byte_len(primary) + stack_byte_len(secondary) + bytes.len() > MAX_UNDO_REDO_BYTES {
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
    primary.push_back(bytes);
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
    fn entry_mut(&mut self, doc_id: DocumentId) -> ZunResult<&mut DocEntry> {
        self.docs
            .get_mut(&doc_id)
            .ok_or_else(|| ZunError::InvalidArgument(format!("Unknown DocumentId({})", doc_id.0)))
    }

    fn current_plain_bytes(&mut self, doc_id: DocumentId) -> ZunResult<Vec<u8>> {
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

    fn swap_doc_bytes_and_metrics(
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

    fn record_undo_snapshot(&mut self, doc_id: DocumentId, prev_bytes: Vec<u8>) -> ZunResult<()> {
        let entry = self.entry_mut(doc_id)?;
        entry.redo_stack.clear();
        if entry
            .clean_undo_depth
            .is_some_and(|d| d > entry.undo_stack.len())
        {
            entry.clean_undo_depth = None;
        }
        let _ = push_history_bounded(entry, true, prev_bytes);
        Ok(())
    }

    fn handle_inspect_editable_blocks(
        &mut self,
        doc_id: DocumentId,
        page_index: u32,
    ) -> ZunResult<Vec<EditableTextBlock>> {
        let doc = self.ensure_open_doc(doc_id)?;
        let idx = i32::try_from(page_index)
            .map_err(|_| ZunError::InvalidArgument(format!("Page {page_index} overflow")))?;
        let page = doc
            .pages()
            .get(idx)
            .map_err(|e| ZunError::PdfOpen(e.to_string()))?;
        inspect_page_editable_blocks(doc, &page, page_index)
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
        let password = self.entry_mut(doc_id)?.password.clone();
        let prev_bytes = self.current_plain_bytes(doc_id)?;
        let pdfium = self.pdfium;
        let mut mutable_doc = pdfium
            .load_pdf_from_byte_vec(prev_bytes.clone(), password.as_deref())
            .map_err(|e| ZunError::PdfOpen(format!("Editable doc load failure: {e}")))?;
        apply_inline_text_edit(pdfium, &mut mutable_doc, commit.page_index, commit)?;
        let raw_bytes = mutable_doc
            .save_to_bytes()
            .map_err(|e| ZunError::PdfOpen(format!("save_to_bytes failed: {e}")))?;
        let new_page_count = mutable_doc.pages().len().max(0) as u32;
        drop(mutable_doc);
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
        self.swap_doc_bytes_and_metrics(doc_id, new_plain_bytes, new_page_count)
    }

    fn apply_history_step(
        &mut self,
        doc_id: DocumentId,
        is_undo: bool,
    ) -> ZunResult<(DocMutationStatus, Vec<PageMetrics>)> {
        let target_bytes = {
            let entry = self.entry_mut(doc_id)?;
            if is_undo {
                entry.undo_stack.pop_back()
            } else {
                entry.redo_stack.pop_back()
            }
        };
        let Some(target_bytes) = target_bytes else {
            let metrics = self.handle_all_page_metrics(doc_id)?;
            return Ok((build_status(self.entry_mut(doc_id)?), metrics));
        };
        let cur_bytes = self.current_plain_bytes(doc_id)?;
        let password = self.entry_mut(doc_id)?.password.clone();
        let target_pages = self
            .pdfium
            .load_pdf_from_byte_slice(&target_bytes, password.as_deref())
            .map_err(|e| ZunError::PdfOpen(format!("History snapshot corrupt: {e}")))?
            .pages()
            .len()
            .max(0) as u32;
        let entry = self.entry_mut(doc_id)?;
        let _ = push_history_bounded(entry, !is_undo, cur_bytes);
        self.swap_doc_bytes_and_metrics(doc_id, target_bytes, target_pages)
    }

    fn handle_save_document(
        &mut self,
        doc_id: DocumentId,
        output_path: Option<PathBuf>,
    ) -> ZunResult<DocMutationStatus> {
        let plain_bytes = self.current_plain_bytes(doc_id)?;
        let (source_path, password, target_path, same_file) = {
            let entry = self.entry_mut(doc_id)?;
            let target = output_path.unwrap_or_else(|| entry.path.clone());
            (
                entry.path.clone(),
                entry.password.clone(),
                target.clone(),
                paths_refer_same_file(&target, &entry.path),
            )
        };
        let final_bytes = maybe_reencrypt_source(plain_bytes, &source_path, password.as_deref())?;
        self.release_handles_for_path(&target_path);
        write_bytes_atomic(&final_bytes, &target_path)?;
        self.invalidate_cache_for_path(&target_path);
        let entry = self.entry_mut(doc_id)?;
        if !same_file {
            entry.path = target_path;
        }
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
                let _ = r.send(
                    self.ensure_open_doc(id)
                        .and_then(|d| search_document_unicode(d, &q, &o)),
                );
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
                let res = self.current_plain_bytes(id).and_then(|b| {
                    let e = self.entry_mut(id)?;
                    Ok((b, e.path.clone(), e.password.clone()))
                });
                let _ = r.send(res);
            }
            EditTask::StageBytesMutation(id, b, r) => {
                let _ = r.send(self.handle_stage_bytes_mutation(id, b));
            }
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
        };
        assert!(push_history_bounded(
            &mut e,
            true,
            vec![1; 35 * 1024 * 1024]
        ));
        assert_eq!(e.clean_undo_depth, Some(0));
        e.clean_undo_depth = Some(1);
        assert!(push_history_bounded(
            &mut e,
            true,
            vec![2; 35 * 1024 * 1024]
        ));
        assert_eq!((e.undo_stack.len(), e.clean_undo_depth), (1, Some(0)));
        assert!(!push_history_bounded(
            &mut e,
            true,
            vec![3; MAX_UNDO_REDO_BYTES + 1]
        ));
        assert_eq!(e.clean_undo_depth, None);
    }
}

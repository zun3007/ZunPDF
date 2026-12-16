//! Wave 3 Tauri async IPC commands for Unicode search, links, inline/OCR editing, and unified undo/redo/save.
#![allow(clippy::needless_pass_by_value)]

use std::fmt::Display;
use std::path::PathBuf;
use std::sync::Arc;

use image::{DynamicImage, RgbaImage};
use serde::{Deserialize, Serialize};
use tauri::State;
use zunpdf_core::{
    AnnotationSpec, DocMutationStatus, DocumentId, EditBackdropKind, EditableTextBlock,
    FormFieldInfo, FormFieldUpdate, FormFillReport, OcrTextBlock, PageMetrics, PageOpSpec,
    PageRotation, PageTransform, PdfLinkRegion, PdfRect, SearchDocumentResponse, SearchOptions,
    StampPlacement, TextEditCommit, ZunResult, next_temp_seq,
};
use zunpdf_ocr::{
    generate_sliding_tiles, merge_tile_boxes_nms, resolve_addons_root, resolve_ort_library_path,
};
use zunpdf_render_pdfium::PdfiumActor;
use zunpdf_render_pdfium::scan_inpaint::{RasterTextStyle, estimate_raster_text_style};

use crate::commands_phase3::validate_ipc_file_path;
use crate::ocr_scheduler::OcrScheduler;
use crate::state::AppState;

/// Combined mutation status and refreshed page geometry returned after any document edit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditMutationPayload {
    pub status: DocMutationStatus,
    pub metrics: Vec<PageMetrics>,
}

struct TempFileGuard(PathBuf);
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn err_str(err: impl Display) -> String {
    err.to_string()
}

fn temp_stage_path(tag: &str) -> PathBuf {
    let (pid, seq) = (std::process::id(), next_temp_seq());
    std::env::temp_dir().join(format!("zunpdf_stage_{tag}_{pid}_{seq}.pdf"))
}

fn map_mut(
    res: ZunResult<(DocMutationStatus, Vec<PageMetrics>)>,
) -> Result<EditMutationPayload, String> {
    res.map(|(status, metrics)| EditMutationPayload { status, metrics })
        .map_err(err_str)
}

fn compute_ocr_collision_bounds(blocks: &mut [EditableTextBlock], page_box: PdfRect) {
    let rects: Vec<PdfRect> = blocks.iter().map(|b| b.rect).collect();
    for (i, blk) in blocks.iter_mut().enumerate() {
        let b = blk.rect;
        let max_r = rects
            .iter()
            .enumerate()
            .filter(|&(j, o)| {
                j != i && o.top > b.bottom - 2.0 && o.bottom < b.top + 2.0 && o.left > b.right - 2.0
            })
            .fold((page_box.right - 12.0).max(b.right), |acc, (_, o)| {
                acc.min(o.left - 4.0)
            })
            .max(b.right);
        let max_b = rects
            .iter()
            .enumerate()
            .filter(|&(j, o)| {
                j != i && o.right > b.left - 2.0 && o.left < max_r && o.top < b.bottom + 2.0
            })
            .fold((page_box.bottom + 12.0).min(b.bottom), |acc, (_, o)| {
                acc.max(o.top + 4.0)
            })
            .min(b.bottom);
        blk.max_right_pt = max_r;
        blk.max_bottom_pt = max_b;
    }
}

fn sample_ocr_block_style(rgba: &RgbaImage, tx: PageTransform, rect: PdfRect) -> RasterTextStyle {
    let (w, h) = rgba.dimensions();
    let px = tx.pdf_rect_to_px(rect);
    let x0 = (px.left.floor().max(0.0) as u32).min(w.saturating_sub(1));
    let y0 = (px.top.floor().max(0.0) as u32).min(h.saturating_sub(1));
    let x1 = (px.right.ceil().max(0.0) as u32).clamp(x0.saturating_add(1).min(w), w);
    let y1 = (px.bottom.ceil().max(0.0) as u32).clamp(y0.saturating_add(1).min(h), h);
    if w >= 2 && h >= 2 && x1 > x0 && y1 > y0 {
        return estimate_raster_text_style(rgba, (x0, y0, x1, y1));
    }
    RasterTextStyle {
        paper_rgb: [255, 255, 255],
        ink_rgb: [24, 24, 28],
        is_bold: false,
        is_italic: false,
        is_serif: false,
        paper_sigma: 2.0,
    }
}

pub(crate) fn ocr_block_to_editable(
    idx: usize,
    page_index: u32,
    blk: OcrTextBlock,
    rgba: &RgbaImage,
    tx: PageTransform,
    page_box: PdfRect,
) -> EditableTextBlock {
    let [l, b, r, t] = blk.bbox_pt;
    let rect = PdfRect::new(l, b, r, t);
    let st = sample_ocr_block_style(rgba, tx, rect);
    let rot_90 = matches!(tx.rotation, PageRotation::Deg90 | PageRotation::Deg270);
    let span = if rot_90 { rect.width() } else { rect.height() };
    let font_size_pt = (span * 0.78).clamp(6.0, 72.0);
    EditableTextBlock {
        block_id: format!("p{page_index}_ocr_{idx}"),
        page_index,
        rect,
        max_right_pt: page_box.right,
        max_bottom_pt: page_box.bottom,
        text: blk.text,
        font_family: String::from(if st.is_serif {
            "Times New Roman"
        } else {
            "Arial"
        }),
        font_size_pt,
        line_height_pt: (span * 1.15).max(font_size_pt * 1.15),
        is_bold: st.is_bold,
        is_italic: st.is_italic,
        is_serif: st.is_serif,
        is_monospace: false,
        text_color_rgb: st.ink_rgb,
        sampled_bg_rgb: st.paper_rgb,
        angle_deg: blk.angle_deg,
        backdrop: EditBackdropKind::RawScan,
        source_object_indices: Vec::new(),
    }
}

pub(crate) fn stage_op<T, F>(
    state: &AppState,
    doc_id: u64,
    tag: &str,
    op: F,
) -> Result<EditMutationPayload, String>
where
    F: FnOnce(&PdfiumActor, PathBuf, PathBuf) -> ZunResult<T>,
{
    let (did, actor) = (DocumentId(doc_id), &state.actor);
    let (bytes, _, _) = actor.current_doc_bytes(did).map_err(err_str)?;
    let (in_p, out_p) = (
        temp_stage_path(&format!("{tag}_in")),
        temp_stage_path(&format!("{tag}_out")),
    );
    let (_g1, _g2) = (TempFileGuard(in_p.clone()), TempFileGuard(out_p.clone()));
    std::fs::write(&in_p, &bytes).map_err(err_str)?;
    op(actor, in_p, out_p.clone()).map_err(err_str)?;
    let out_bytes = std::fs::read(&out_p).map_err(err_str)?;
    map_mut(actor.stage_bytes_mutation(did, out_bytes))
}

#[tauri::command(async)]
pub fn search_document_v2(
    state: State<'_, AppState>,
    doc_id: u64,
    query: String,
    match_case: bool,
    match_diacritics: bool,
) -> Result<SearchDocumentResponse, String> {
    let opts = SearchOptions {
        match_case,
        match_diacritics,
        max_matches: 200,
    };
    let a = &state.actor;
    a.search_document_v2(DocumentId(doc_id), query, opts)
        .map_err(err_str)
}

#[tauri::command(async)]
pub fn extract_page_links_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    page_index: u32,
) -> Result<Vec<PdfLinkRegion>, String> {
    let a = &state.actor;
    a.extract_page_links(DocumentId(doc_id), page_index)
        .map_err(err_str)
}

#[tauri::command(async)]
pub fn inspect_editable_blocks_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    page_index: u32,
) -> Result<Vec<EditableTextBlock>, String> {
    let a = &state.actor;
    a.inspect_editable_blocks(DocumentId(doc_id), page_index)
        .map_err(err_str)
}

#[tauri::command(async)]
pub fn ocr_page_editable_blocks_cmd(
    state: State<'_, AppState>,
    scheduler: State<'_, Arc<OcrScheduler>>,
    doc_id: u64,
    page_index: u32,
) -> Result<Vec<EditableTextBlock>, String> {
    let (did, actor) = (DocumentId(doc_id), &state.actor);
    if actor
        .get_page_ocr_blocks(did, page_index)
        .is_ok_and(|blocks| !blocks.is_empty())
    {
        return actor
            .editable_blocks_from_cached_ocr(did, page_index)
            .map_err(err_str);
    }
    let ocr_dir = resolve_addons_root().join("ocr");
    let ready = resolve_ort_library_path().is_some()
        && ["det.onnx", "rec_vi.onnx", "dict_vi.txt"]
            .iter()
            .all(|f| ocr_dir.join(f).is_file());
    if !ready {
        return Err("OCR_ADDON_MISSING".to_string());
    }
    let meta = actor.page_metrics(did, page_index).map_err(err_str)?;
    let frame = actor
        .render_page_for_ocr(did, page_index, 220.0)
        .map_err(err_str)?;
    let rgba = RgbaImage::from_raw(frame.width, frame.height, frame.pixels.clone())
        .ok_or_else(|| "Rendered OCR buffer mismatch".to_string())?;
    let mut px_tx = PageTransform::new(
        meta.media_box,
        meta.crop_box,
        meta.rotation,
        meta.user_unit,
        220.0,
    );
    px_tx.dpi = 220.0 * (frame.width as f32 / px_tx.viewport_size_px().0.max(1) as f32);

    let dyn_img = DynamicImage::ImageRgba8(rgba);
    let target_box = meta
        .media_box
        .intersect(meta.crop_box)
        .unwrap_or(meta.media_box);
    let rot_deg = meta.rotation.as_degrees() as u16;
    let raw_blocks = scheduler
        .with_session(|sess| {
            let mut blocks = Vec::new();
            for tile in generate_sliding_tiles(dyn_img.width(), dyn_img.height(), 1280, 256) {
                blocks.extend(sess.infer_tile(&dyn_img, tile, rot_deg, 0.0, target_box)?);
            }
            Ok(blocks)
        })
        .map_err(err_str)?;
    let merged = merge_tile_boxes_nms(raw_blocks, 0.45);
    let rgba_ref = dyn_img
        .as_rgba8()
        .ok_or_else(|| "RGBA buffer unavailable".to_string())?;
    let mut blocks: Vec<EditableTextBlock> = merged
        .into_iter()
        .enumerate()
        .map(|(i, blk)| ocr_block_to_editable(i, page_index, blk, rgba_ref, px_tx, target_box))
        .collect();
    compute_ocr_collision_bounds(&mut blocks, target_box);
    Ok(blocks)
}

#[tauri::command(async)]
pub fn apply_inline_text_edit_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    commit: TextEditCommit,
) -> Result<EditMutationPayload, String> {
    let a = &state.actor;
    map_mut(a.apply_inline_text_edit(DocumentId(doc_id), commit))
}

#[tauri::command(async)]
pub fn stage_annotations_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    specs: Vec<AnnotationSpec>,
) -> Result<EditMutationPayload, String> {
    stage_op(&state, doc_id, "annot", |a, i, o| {
        a.apply_annotations(i, None, specs, o)
    })
}

pub(crate) fn validate_stamp_rect(rect_pt: [f32; 4]) -> Result<PdfRect, String> {
    if !rect_pt.iter().all(|v| v.is_finite()) {
        return Err("Tọa độ con dấu không hợp lệ".to_string());
    }
    Ok(PdfRect::new(rect_pt[0], rect_pt[1], rect_pt[2], rect_pt[3]))
}

#[tauri::command(async)]
pub fn stage_stamp_bytes_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    page_index: u32,
    stamp_png: Vec<u8>,
    rect_pt: [f32; 4],
    total_rotation_deg: Option<i16>,
) -> Result<EditMutationPayload, String> {
    let placement = StampPlacement {
        page_index,
        rect: validate_stamp_rect(rect_pt)?,
        remove_white_bg: true,
        white_threshold: 235,
        opacity: 1.0,
    };
    stage_op(&state, doc_id, "stamp", |a, i, o| {
        a.apply_stamp_file_with_rotation(i, None, stamp_png, placement, total_rotation_deg, o)
    })
}

#[tauri::command(async)]
pub fn stage_form_fields_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    updates: Vec<FormFieldUpdate>,
    flatten: bool,
) -> Result<EditMutationPayload, String> {
    stage_op(&state, doc_id, "form", |a, i, o| {
        a.fill_form_fields(i, None, updates, flatten, o)
    })
}

pub(crate) fn validate_organize_ops(mut ops: Vec<PageOpSpec>) -> Result<Vec<PageOpSpec>, String> {
    for op in &mut ops {
        if let Some(src) = op.source_path.as_deref() {
            let pb = validate_ipc_file_path(src, &["pdf"])?;
            op.source_path = Some(pb.to_string_lossy().into_owned());
        }
    }
    Ok(ops)
}

#[tauri::command(async)]
pub fn stage_organize_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    ops: Vec<PageOpSpec>,
) -> Result<EditMutationPayload, String> {
    let valid_ops = validate_organize_ops(ops)?;
    stage_op(&state, doc_id, "org", |a, i, o| {
        a.organize_file(i, None, valid_ops, o)
    })
}

#[tauri::command(async)]
pub fn list_doc_form_fields_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
) -> Result<Vec<FormFieldInfo>, String> {
    let a = &state.actor;
    let (bytes, _, _) = a.current_doc_bytes(DocumentId(doc_id)).map_err(err_str)?;
    let in_path = temp_stage_path("form_list");
    let _guard = TempFileGuard(in_path.clone());
    std::fs::write(&in_path, &bytes).map_err(err_str)?;
    a.list_form_fields(in_path, None).map_err(err_str)
}

fn sync_doc_password(state: &AppState, did: DocumentId) {
    if let Ok(pw) = state.actor.current_doc_password(did)
        && let Ok(mut docs) = state.docs.lock()
        && let Some(meta) = docs.get_mut(&did)
    {
        meta.password = pw;
    }
}

#[tauri::command(async)]
pub fn undo_document_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
) -> Result<EditMutationPayload, String> {
    let did = DocumentId(doc_id);
    let payload = map_mut(state.actor.undo_document(did))?;
    sync_doc_password(&state, did);
    Ok(payload)
}

#[tauri::command(async)]
pub fn redo_document_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
) -> Result<EditMutationPayload, String> {
    let did = DocumentId(doc_id);
    let payload = map_mut(state.actor.redo_document(did))?;
    sync_doc_password(&state, did);
    Ok(payload)
}

pub(crate) fn save_document_inner(
    state: &AppState,
    doc_id: u64,
    output_path: Option<String>,
) -> Result<DocMutationStatus, String> {
    let pb = output_path
        .as_deref()
        .map(|r| validate_ipc_file_path(r, &["pdf"]))
        .transpose()?;
    let did = DocumentId(doc_id);
    let status = state
        .actor
        .save_document(did, pb.clone())
        .map_err(err_str)?;
    if let Some(new_path) = pb
        && let Ok(mut docs) = state.docs.lock()
        && let Some(meta) = docs.get_mut(&did)
    {
        meta.path = new_path;
    }
    Ok(status)
}

#[tauri::command(async)]
pub fn export_staged_organize_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    ops: Vec<PageOpSpec>,
    output_path: String,
) -> Result<u32, String> {
    let valid_ops = validate_organize_ops(ops)?;
    let out_pb = validate_ipc_file_path(&output_path, &["pdf"])?;
    let a = &state.actor;
    let (bytes, _, _) = a.current_doc_bytes(DocumentId(doc_id)).map_err(err_str)?;
    let in_path = temp_stage_path("exp_org");
    let _guard = TempFileGuard(in_path.clone());
    std::fs::write(&in_path, &bytes).map_err(err_str)?;
    let _ = a.release_path_handles(out_pb.clone());
    a.organize_file(in_path, None, valid_ops, out_pb)
        .map_err(err_str)
}

#[tauri::command(async)]
pub fn export_staged_forms_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    updates: Vec<FormFieldUpdate>,
    flatten: bool,
    output_path: String,
) -> Result<FormFillReport, String> {
    let out_pb = validate_ipc_file_path(&output_path, &["pdf"])?;
    let a = &state.actor;
    let (bytes, _, _) = a.current_doc_bytes(DocumentId(doc_id)).map_err(err_str)?;
    let in_path = temp_stage_path("exp_form");
    let _guard = TempFileGuard(in_path.clone());
    std::fs::write(&in_path, &bytes).map_err(err_str)?;
    let _ = a.release_path_handles(out_pb.clone());
    a.fill_form_fields(in_path, None, updates, flatten, out_pb)
        .map_err(err_str)
}

#[tauri::command(async)]
pub fn save_document_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    output_path: Option<String>,
) -> Result<DocMutationStatus, String> {
    save_document_inner(&state, doc_id, output_path)
}

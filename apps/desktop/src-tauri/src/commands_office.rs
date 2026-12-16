//! Phase 2 async Tauri IPC commands for compression, true redaction, organize, stamps,
//! watermarks, numbering, AES-256 lock/unlock, and side-by-side compare.
#![allow(clippy::needless_pass_by_value)]

use std::path::PathBuf;

use tauri::State;
use tauri::ipc::Response;
use zunpdf_core::{
    AnnotationReceipt, AnnotationSpec, CompareReport, CompressOptions, CompressReport,
    FormFieldInfo, FormFieldUpdate, FormFillReport, PageNumberOptions, PageOpSpec, ProtectOptions,
    RedactionReceipt, RedactionRegion, StampPlacement, WatermarkOptions, next_temp_seq,
};
use zunpdf_struct::{decrypt_pdf_file, encrypt_pdf_aes256};

use crate::commands_phase3::{validate_ipc_file_path, validate_ipc_image_path};
use crate::commands_stage::resolve_live_or_path_input;
use crate::state::AppState;

#[tauri::command(async)]
pub fn compress_document(
    state: State<'_, AppState>,
    doc_id: Option<u64>,
    input: Option<String>,
    password: Option<String>,
    options: CompressOptions,
    output: String,
) -> Result<CompressReport, String> {
    let (in_pb, pw, _guard) =
        resolve_live_or_path_input(&state, doc_id, input.as_deref(), password, "cmp", false)?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    state
        .actor
        .compress_file(in_pb, pw, options, out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn redact_document(
    state: State<'_, AppState>,
    doc_id: Option<u64>,
    input: Option<String>,
    password: Option<String>,
    regions: Vec<RedactionRegion>,
    output: String,
) -> Result<RedactionReceipt, String> {
    let (in_pb, pw, _guard) =
        resolve_live_or_path_input(&state, doc_id, input.as_deref(), password, "red", false)?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    state
        .actor
        .redact_file(in_pb, pw, regions, out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn organize_document(
    state: State<'_, AppState>,
    doc_id: Option<u64>,
    input: Option<String>,
    password: Option<String>,
    ops: Vec<PageOpSpec>,
    output: String,
) -> Result<u32, String> {
    let (in_pb, pw, _guard) =
        resolve_live_or_path_input(&state, doc_id, input.as_deref(), password, "org", false)?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    let valid_ops = crate::commands_edit::validate_organize_ops(ops)?;
    state
        .actor
        .organize_file(in_pb, pw, valid_ops, out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn images_to_pdf_cmd(
    state: State<'_, AppState>,
    images: Vec<String>,
    output: String,
) -> Result<u32, String> {
    let paths: Vec<PathBuf> = images
        .iter()
        .map(|p| validate_ipc_image_path(p))
        .collect::<Result<Vec<_>, _>>()?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    state
        .actor
        .images_to_pdf(paths, out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn images_to_temp_pdf_cmd(
    state: State<'_, AppState>,
    images: Vec<String>,
) -> Result<String, String> {
    let paths: Vec<PathBuf> = images
        .iter()
        .map(|p| validate_ipc_image_path(p))
        .collect::<Result<Vec<_>, _>>()?;
    let pid = std::process::id();
    let seq = next_temp_seq();
    let temp_path = std::env::temp_dir().join(format!("zunpdf_img_{pid}_{seq}.pdf"));
    state
        .actor
        .images_to_pdf(paths, temp_path.clone())
        .map_err(|e| e.to_string())?;
    Ok(temp_path.to_string_lossy().into_owned())
}

#[tauri::command(async)]
pub fn cleanup_temp_pdf_cmd(path: String) {
    let target = PathBuf::from(path);
    let Some(name) = target.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let is_temp_pdf = target
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));
    if !name.starts_with("zunpdf_img_") || !is_temp_pdf {
        return;
    }
    let temp_dir = std::env::temp_dir();
    let same_dir = target.parent().is_some_and(|p| {
        p == temp_dir
            || (p.canonicalize().ok().is_some()
                && p.canonicalize().ok() == temp_dir.canonicalize().ok())
    });
    if same_dir {
        let _ = std::fs::remove_file(&target);
    }
}

#[tauri::command(async)]
pub fn apply_watermark_cmd(
    state: State<'_, AppState>,
    doc_id: Option<u64>,
    input: Option<String>,
    password: Option<String>,
    options: WatermarkOptions,
    output: String,
) -> Result<u32, String> {
    let (in_pb, pw, _guard) =
        resolve_live_or_path_input(&state, doc_id, input.as_deref(), password, "wm", false)?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    state
        .actor
        .apply_watermark_file(in_pb, pw, options, out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn apply_page_numbers_cmd(
    state: State<'_, AppState>,
    doc_id: Option<u64>,
    input: Option<String>,
    password: Option<String>,
    options: PageNumberOptions,
    output: String,
) -> Result<u32, String> {
    let (in_pb, pw, _guard) =
        resolve_live_or_path_input(&state, doc_id, input.as_deref(), password, "num", false)?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    state
        .actor
        .apply_page_numbers_file(in_pb, pw, options, out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn apply_stamp_bytes_cmd(
    state: State<'_, AppState>,
    doc_id: Option<u64>,
    input: Option<String>,
    password: Option<String>,
    stamp_png_bytes: Vec<u8>,
    placement: StampPlacement,
    output: String,
) -> Result<(), String> {
    let (in_pb, pw, _guard) =
        resolve_live_or_path_input(&state, doc_id, input.as_deref(), password, "stp", false)?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    state
        .actor
        .apply_stamp_file(in_pb, pw, stamp_png_bytes, placement, out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn apply_annotations_cmd(
    state: State<'_, AppState>,
    doc_id: Option<u64>,
    input: Option<String>,
    password: Option<String>,
    specs: Vec<AnnotationSpec>,
    output: String,
) -> Result<AnnotationReceipt, String> {
    let (in_pb, pw, _guard) =
        resolve_live_or_path_input(&state, doc_id, input.as_deref(), password, "ann", false)?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    state
        .actor
        .apply_annotations(in_pb, pw, specs, out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn list_form_fields_cmd(
    state: State<'_, AppState>,
    doc_id: Option<u64>,
    input: Option<String>,
    password: Option<String>,
) -> Result<Vec<FormFieldInfo>, String> {
    let (in_pb, pw, _guard) =
        resolve_live_or_path_input(&state, doc_id, input.as_deref(), password, "fls", false)?;
    state
        .actor
        .list_form_fields(in_pb, pw)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn fill_form_fields_cmd(
    state: State<'_, AppState>,
    doc_id: Option<u64>,
    input: Option<String>,
    password: Option<String>,
    updates: Vec<FormFieldUpdate>,
    flatten: bool,
    output: String,
) -> Result<FormFillReport, String> {
    let (in_pb, pw, _guard) =
        resolve_live_or_path_input(&state, doc_id, input.as_deref(), password, "ffl", false)?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    state
        .actor
        .fill_form_fields(in_pb, pw, updates, flatten, out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn protect_document(
    state: State<'_, AppState>,
    doc_id: Option<u64>,
    input: Option<String>,
    existing_password: Option<String>,
    options: ProtectOptions,
    output: String,
) -> Result<(), String> {
    let (in_pb, pw, _guard) = resolve_live_or_path_input(
        &state,
        doc_id,
        input.as_deref(),
        existing_password,
        "prt",
        false,
    )?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    let _ = state.actor.release_path_handles(out_pb.clone());
    encrypt_pdf_aes256(&in_pb, pw.as_deref(), &options, &out_pb).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn unlock_document(
    state: State<'_, AppState>,
    doc_id: Option<u64>,
    input: Option<String>,
    password: String,
    output: String,
) -> Result<(), String> {
    let path_pb = input
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| validate_ipc_file_path(s, &["pdf"]))
        .transpose()?;
    if let Some(did) = state.resolve_open_doc_id(doc_id, path_pb.as_deref()) {
        let meta_info = state
            .docs
            .lock()
            .ok()
            .and_then(|docs| docs.get(&did).map(|m| (m.path.clone(), m.password.clone())));
        if let Some((orig_path, Some(expected_pw))) = meta_info {
            if !expected_pw.is_empty() && expected_pw != password {
                return Err("Mật khẩu mở khóa không đúng".to_string());
            }
            let _ = orig_path;
        } else if let Some((orig_path, None)) = meta_info
            && !state.actor.mutation_status(did).is_ok_and(|s| s.is_dirty)
            && orig_path.is_file()
        {
            let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
            let _ = state.actor.release_path_handles(out_pb.clone());
            return decrypt_pdf_file(&orig_path, &password, &out_pb).map_err(|e| e.to_string());
        }
    }
    let (in_pb, pw, _guard) = resolve_live_or_path_input(
        &state,
        doc_id,
        input.as_deref(),
        Some(password),
        "ulk",
        false,
    )?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    let _ = state.actor.release_path_handles(out_pb.clone());
    decrypt_pdf_file(&in_pb, &pw.unwrap_or_default(), &out_pb).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn compare_documents_cmd(
    state: State<'_, AppState>,
    left_doc_id: Option<u64>,
    left_path: Option<String>,
    left_password: Option<String>,
    right_doc_id: Option<u64>,
    right_path: Option<String>,
    right_password: Option<String>,
) -> Result<CompareReport, String> {
    let (left_pb, lpw, _lg) = resolve_live_or_path_input(
        &state,
        left_doc_id,
        left_path.as_deref(),
        left_password,
        "cmpl",
        true,
    )?;
    let (right_pb, rpw, _rg) = resolve_live_or_path_input(
        &state,
        right_doc_id,
        right_path.as_deref(),
        right_password,
        "cmpr",
        true,
    )?;
    state
        .actor
        .compare_summary(left_pb, lpw, right_pb, rpw, 72.0)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
pub fn render_compare_diff_rgba(
    state: State<'_, AppState>,
    left_doc_id: Option<u64>,
    left_path: Option<String>,
    left_password: Option<String>,
    right_doc_id: Option<u64>,
    right_path: Option<String>,
    right_password: Option<String>,
    page_index: u32,
) -> Result<Response, String> {
    let (left_pb, lpw, _lg) = resolve_live_or_path_input(
        &state,
        left_doc_id,
        left_path.as_deref(),
        left_password,
        "difl",
        true,
    )?;
    let (right_pb, rpw, _rg) = resolve_live_or_path_input(
        &state,
        right_doc_id,
        right_path.as_deref(),
        right_password,
        "difr",
        true,
    )?;
    let frame = state
        .actor
        .compare_page_diff(left_pb, lpw, right_pb, rpw, page_index, 110.0)
        .map_err(|e| e.to_string())?;
    Ok(Response::new(frame.encode_ipc_packet()))
}

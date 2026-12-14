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
use crate::state::AppState;

#[tauri::command(async)]
pub fn compress_document(
    state: State<'_, AppState>,
    input: String,
    password: Option<String>,
    options: CompressOptions,
    output: String,
) -> Result<CompressReport, String> {
    let in_pb = validate_ipc_file_path(&input, &["pdf"])?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    state
        .actor
        .compress_file(in_pb, password, options, out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn redact_document(
    state: State<'_, AppState>,
    input: String,
    password: Option<String>,
    regions: Vec<RedactionRegion>,
    output: String,
) -> Result<RedactionReceipt, String> {
    let in_pb = validate_ipc_file_path(&input, &["pdf"])?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    state
        .actor
        .redact_file(in_pb, password, regions, out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn organize_document(
    state: State<'_, AppState>,
    input: String,
    password: Option<String>,
    ops: Vec<PageOpSpec>,
    output: String,
) -> Result<u32, String> {
    let in_pb = validate_ipc_file_path(&input, &["pdf"])?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    let valid_ops = crate::commands_edit::validate_organize_ops(ops)?;
    state
        .actor
        .organize_file(in_pb, password, valid_ops, out_pb)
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
    input: String,
    password: Option<String>,
    options: WatermarkOptions,
    output: String,
) -> Result<u32, String> {
    let in_pb = validate_ipc_file_path(&input, &["pdf"])?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    state
        .actor
        .apply_watermark_file(in_pb, password, options, out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn apply_page_numbers_cmd(
    state: State<'_, AppState>,
    input: String,
    password: Option<String>,
    options: PageNumberOptions,
    output: String,
) -> Result<u32, String> {
    let in_pb = validate_ipc_file_path(&input, &["pdf"])?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    state
        .actor
        .apply_page_numbers_file(in_pb, password, options, out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn apply_stamp_bytes_cmd(
    state: State<'_, AppState>,
    input: String,
    password: Option<String>,
    stamp_png_bytes: Vec<u8>,
    placement: StampPlacement,
    output: String,
) -> Result<(), String> {
    let in_pb = validate_ipc_file_path(&input, &["pdf"])?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    state
        .actor
        .apply_stamp_file(in_pb, password, stamp_png_bytes, placement, out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn apply_annotations_cmd(
    state: State<'_, AppState>,
    input: String,
    password: Option<String>,
    specs: Vec<AnnotationSpec>,
    output: String,
) -> Result<AnnotationReceipt, String> {
    let in_pb = validate_ipc_file_path(&input, &["pdf"])?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    state
        .actor
        .apply_annotations(in_pb, password, specs, out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn list_form_fields_cmd(
    state: State<'_, AppState>,
    input: String,
    password: Option<String>,
) -> Result<Vec<FormFieldInfo>, String> {
    let in_pb = validate_ipc_file_path(&input, &["pdf"])?;
    state
        .actor
        .list_form_fields(in_pb, password)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn fill_form_fields_cmd(
    state: State<'_, AppState>,
    input: String,
    password: Option<String>,
    updates: Vec<FormFieldUpdate>,
    flatten: bool,
    output: String,
) -> Result<FormFillReport, String> {
    let in_pb = validate_ipc_file_path(&input, &["pdf"])?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    state
        .actor
        .fill_form_fields(in_pb, password, updates, flatten, out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn protect_document(
    state: State<'_, AppState>,
    input: String,
    existing_password: Option<String>,
    options: ProtectOptions,
    output: String,
) -> Result<(), String> {
    let in_pb = validate_ipc_file_path(&input, &["pdf"])?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    let _ = state.actor.release_path_handles(out_pb.clone());
    encrypt_pdf_aes256(&in_pb, existing_password.as_deref(), &options, &out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn unlock_document(
    state: State<'_, AppState>,
    input: String,
    password: String,
    output: String,
) -> Result<(), String> {
    let in_pb = validate_ipc_file_path(&input, &["pdf"])?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    let _ = state.actor.release_path_handles(out_pb.clone());
    decrypt_pdf_file(&in_pb, &password, &out_pb).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn compare_documents_cmd(
    state: State<'_, AppState>,
    left_path: String,
    left_password: Option<String>,
    right_path: String,
    right_password: Option<String>,
) -> Result<CompareReport, String> {
    let left_pb = validate_ipc_file_path(&left_path, &["pdf"])?;
    let right_pb = validate_ipc_file_path(&right_path, &["pdf"])?;
    state
        .actor
        .compare_summary(left_pb, left_password, right_pb, right_password, 72.0)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn render_compare_diff_rgba(
    state: State<'_, AppState>,
    left_path: String,
    left_password: Option<String>,
    right_path: String,
    right_password: Option<String>,
    page_index: u32,
) -> Result<Response, String> {
    let left_pb = validate_ipc_file_path(&left_path, &["pdf"])?;
    let right_pb = validate_ipc_file_path(&right_path, &["pdf"])?;
    let frame = state
        .actor
        .compare_page_diff(
            left_pb,
            left_password,
            right_pb,
            right_password,
            page_index,
            110.0,
        )
        .map_err(|e| e.to_string())?;
    Ok(Response::new(frame.encode_ipc_packet()))
}

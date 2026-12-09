//! Phase 2 async Tauri IPC commands for compression, true redaction, organize, stamps,
//! watermarks, numbering, AES-256 lock/unlock, and side-by-side compare.
#![allow(clippy::needless_pass_by_value)]

use std::path::PathBuf;

use tauri::State;
use tauri::ipc::Response;
use zunpdf_core::{
    CompareReport, CompressOptions, CompressReport, PageNumberOptions, PageOpSpec, ProtectOptions,
    RedactionReceipt, RedactionRegion, RgbaFrame, StampPlacement, WatermarkOptions,
};
use zunpdf_render_pdfium::remove_white_background;
use zunpdf_struct::{decrypt_pdf_file, encrypt_pdf_aes256};

use crate::state::AppState;

#[tauri::command(async)]
pub fn compress_document(
    state: State<'_, AppState>,
    input: String,
    password: Option<String>,
    options: CompressOptions,
    output: String,
) -> Result<CompressReport, String> {
    state
        .actor
        .compress_file(
            PathBuf::from(input),
            password,
            options,
            PathBuf::from(output),
        )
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
    state
        .actor
        .redact_file(
            PathBuf::from(input),
            password,
            regions,
            PathBuf::from(output),
        )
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
    state
        .actor
        .organize_file(PathBuf::from(input), password, ops, PathBuf::from(output))
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn images_to_pdf_cmd(
    state: State<'_, AppState>,
    images: Vec<String>,
    output: String,
) -> Result<u32, String> {
    let paths = images.into_iter().map(PathBuf::from).collect();
    state
        .actor
        .images_to_pdf(paths, PathBuf::from(output))
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn images_to_temp_pdf_cmd(
    state: State<'_, AppState>,
    images: Vec<String>,
) -> Result<String, String> {
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let temp_path = std::env::temp_dir().join(format!("zunpdf_img_{pid}_{nanos}.pdf"));
    let paths = images.into_iter().map(PathBuf::from).collect();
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
    state
        .actor
        .apply_watermark_file(
            PathBuf::from(input),
            password,
            options,
            PathBuf::from(output),
        )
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
    state
        .actor
        .apply_page_numbers_file(
            PathBuf::from(input),
            password,
            options,
            PathBuf::from(output),
        )
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn apply_stamp_cmd(
    state: State<'_, AppState>,
    input: String,
    password: Option<String>,
    stamp_path: String,
    placement: StampPlacement,
    output: String,
) -> Result<(), String> {
    let bytes = std::fs::read(&stamp_path).map_err(|e| e.to_string())?;
    state
        .actor
        .apply_stamp_file(
            PathBuf::from(input),
            password,
            bytes,
            placement,
            PathBuf::from(output),
        )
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
    state
        .actor
        .apply_stamp_file(
            PathBuf::from(input),
            password,
            stamp_png_bytes,
            placement,
            PathBuf::from(output),
        )
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn preview_stamp_cleaned(
    stamp_path: String,
    remove_white_bg: bool,
    threshold: u8,
) -> Result<Response, String> {
    let loaded = image::open(&stamp_path).map_err(|e| format!("Không mở được ảnh dấu: {e}"))?;
    let mut rgba = loaded.to_rgba8();
    if remove_white_bg {
        rgba = remove_white_background(&rgba, threshold, 1.0);
    }
    let width = rgba.width();
    let height = rgba.height();
    let frame = RgbaFrame {
        width,
        height,
        stride: width * 4,
        pixels: rgba.into_raw(),
    };
    Ok(Response::new(frame.encode_ipc_packet()))
}

#[tauri::command(async)]
pub fn protect_document(
    input: String,
    existing_password: Option<String>,
    options: ProtectOptions,
    output: String,
) -> Result<(), String> {
    encrypt_pdf_aes256(
        &PathBuf::from(input),
        existing_password.as_deref(),
        &options,
        &PathBuf::from(output),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn unlock_document(input: String, password: String, output: String) -> Result<(), String> {
    decrypt_pdf_file(&PathBuf::from(input), &password, &PathBuf::from(output))
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn compare_documents_cmd(
    state: State<'_, AppState>,
    left_path: String,
    left_password: Option<String>,
    right_path: String,
    right_password: Option<String>,
) -> Result<CompareReport, String> {
    state
        .actor
        .compare_summary(
            PathBuf::from(left_path),
            left_password,
            PathBuf::from(right_path),
            right_password,
            72.0,
        )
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
    let frame = state
        .actor
        .compare_page_diff(
            PathBuf::from(left_path),
            left_password,
            PathBuf::from(right_path),
            right_password,
            page_index,
            110.0,
        )
        .map_err(|e| e.to_string())?;
    Ok(Response::new(frame.encode_ipc_packet()))
}

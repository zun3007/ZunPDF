//! Wave 5 Tauri IPC commands: unified RAM `docId` staging, annotation CRUD,
//! attachments, `.staging.pdf` WAL recovery, system fonts, previews, and Win11 Default App.
#![allow(clippy::needless_pass_by_value)]

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use image::ImageEncoder as _;
use image::codecs::png::PngEncoder;
use serde::{Deserialize, Serialize};
use tauri::ipc::Response;
use tauri::{AppHandle, Manager, State};
use zunpdf_core::{
    AddonStatus, AnnotationMutationRequest, CompressOptions, DocumentId, PageAnnotationItem,
    PageNumberOptions, ProtectOptions, RedactionRegion, RenderPriority, WatermarkOptions,
    atomic_replace_file, next_temp_seq, validate_local_or_unc_file_path,
};
use zunpdf_render_pdfium::{read_staging_wal, remove_staging_wal, staging_wal_path};
use zunpdf_struct::{
    extract_attachment_by_index, extract_attachment_by_name, load_document_tolerant_bytes,
};

use crate::commands::RecoveryDraft;
use crate::commands_edit::{EditMutationPayload, stage_op};
use crate::commands_phase3::validate_ipc_file_path;
use crate::ocr_cache::OcrCacheStats;
use crate::ocr_scheduler::OcrScheduler;
use crate::state::AppState;

pub(crate) struct TempFileGuard(pub(crate) PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(crate) fn temp_stage_path(tag: &str) -> PathBuf {
    let (pid, seq) = (std::process::id(), next_temp_seq());
    std::env::temp_dir().join(format!("zunpdf_stage_{tag}_{pid}_{seq}.pdf"))
}

/// Resolve input from live `PdfiumActor` RAM bytes when an open `docId` (or matching open path)
/// applies; otherwise validate and return the external path on disk.
pub(crate) fn resolve_live_or_path_input(
    state: &AppState,
    doc_id: Option<u64>,
    input: Option<&str>,
    password: Option<String>,
    tag: &str,
    explicit_only: bool,
) -> Result<(PathBuf, Option<String>, Option<TempFileGuard>), String> {
    let path_pb = input
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| validate_ipc_file_path(s, &["pdf"]))
        .transpose()?;

    let open_id = if explicit_only {
        doc_id.map(DocumentId)
    } else {
        state.resolve_open_doc_id(doc_id, path_pb.as_deref())
    };

    if let Some(did) = open_id {
        let (bytes, _, _) = state
            .actor
            .current_doc_bytes(did)
            .map_err(|e| e.to_string())?;
        let tmp = temp_stage_path(tag);
        std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
        return Ok((tmp.clone(), None, Some(TempFileGuard(tmp))));
    }

    let pb = path_pb.ok_or_else(|| "Thiếu đường dẫn hoặc docId tài liệu".to_string())?;
    Ok((pb, password, None))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractedAttachmentPayload {
    pub name: String,
    pub mime_type: String,
    pub size_bytes: usize,
    pub saved_path: Option<String>,
    pub bytes_base64: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WalRecoveryInfo {
    pub original_path: String,
    pub wal_path: String,
    pub wal_size_mb: f64,
    pub modified_epoch_ms: u64,
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[tauri::command(async)]
pub fn stage_watermark_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    options: WatermarkOptions,
) -> Result<EditMutationPayload, String> {
    stage_op(&state, doc_id, "wmark", |a, i, o| {
        a.apply_watermark_file(i, None, options, o)
    })
}

#[tauri::command(async)]
pub fn stage_page_numbers_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    options: PageNumberOptions,
) -> Result<EditMutationPayload, String> {
    stage_op(&state, doc_id, "pnum", |a, i, o| {
        a.apply_page_numbers_file(i, None, options, o)
    })
}

#[tauri::command(async)]
pub fn stage_redactions_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    regions: Vec<RedactionRegion>,
) -> Result<EditMutationPayload, String> {
    stage_op(&state, doc_id, "redact", |a, i, o| {
        a.redact_file(i, None, regions, o)
    })
}

#[tauri::command(async)]
pub fn stage_compress_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    options: CompressOptions,
) -> Result<EditMutationPayload, String> {
    stage_op(&state, doc_id, "compress", |a, i, o| {
        a.compress_file(i, None, options, o)
    })
}

#[tauri::command(async)]
pub fn stage_protect_pdf_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    options: ProtectOptions,
) -> Result<EditMutationPayload, String> {
    let did = DocumentId(doc_id);
    let new_pw = (!options.user_password.is_empty()).then(|| options.user_password.clone());
    let (status, metrics) = state
        .actor
        .stage_protect_options(did, Some(options))
        .map_err(|e| e.to_string())?;
    if let Ok(mut docs) = state.docs.lock()
        && let Some(meta) = docs.get_mut(&did)
    {
        meta.password = new_pw;
    }
    Ok(EditMutationPayload { status, metrics })
}

#[tauri::command(async)]
pub fn stage_unlock_pdf_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
) -> Result<EditMutationPayload, String> {
    let did = DocumentId(doc_id);
    let (status, metrics) = state
        .actor
        .stage_protect_options(did, None)
        .map_err(|e| e.to_string())?;
    if let Ok(mut docs) = state.docs.lock()
        && let Some(meta) = docs.get_mut(&did)
    {
        meta.password = None;
    }
    Ok(EditMutationPayload { status, metrics })
}

#[tauri::command(async)]
pub fn stage_deskew_page_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    page_index: u32,
    skew_deg: Option<f32>,
) -> Result<EditMutationPayload, String> {
    let (status, metrics) = state
        .actor
        .deskew_scanned_page(DocumentId(doc_id), page_index, skew_deg)
        .map_err(|e| e.to_string())?;
    Ok(EditMutationPayload { status, metrics })
}

#[tauri::command(async)]
pub fn list_page_annotations_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    page_index: u32,
) -> Result<Vec<PageAnnotationItem>, String> {
    state
        .actor
        .list_page_annotations(DocumentId(doc_id), page_index)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn mutate_annotation_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    request: AnnotationMutationRequest,
) -> Result<EditMutationPayload, String> {
    let (status, metrics) = state
        .actor
        .mutate_annotation(DocumentId(doc_id), request)
        .map_err(|e| e.to_string())?;
    Ok(EditMutationPayload { status, metrics })
}

const BLOCKED_ATTACHMENT_EXTS: &[&str] = &[
    "exe", "dll", "bat", "cmd", "ps1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "msi", "msp",
    "com", "scr", "pif", "lnk", "hta", "cpl", "reg",
];

fn validate_attachment_save_path(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("Đường dẫn lưu tệp đính kèm không hợp lệ".to_string());
    }
    if trimmed.starts_with(r"\\.\") || trimmed.starts_with(r"\\?\") {
        return Err("Không cho phép đường dẫn thiết bị hệ thống".to_string());
    }
    let pb = PathBuf::from(trimmed);
    let file_name = pb
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.trim().is_empty())
        .ok_or_else(|| "Thiếu tên tệp đính kèm hợp lệ".to_string())?;
    if file_name.contains(':') {
        return Err("Không cho phép luồng dữ liệu phụ (ADS) trong tên tệp".to_string());
    }
    if pb.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("Không cho phép tham chiếu '..' trong đường dẫn lưu".to_string());
    }
    if let Some(ext) = Path::new(file_name).extension().and_then(|e| e.to_str())
        && BLOCKED_ATTACHMENT_EXTS
            .iter()
            .any(|b| b.eq_ignore_ascii_case(ext))
    {
        return Err(format!(
            "Chặn giải nén tệp thực thi/script (.{ext}) vì lý do an toàn"
        ));
    }
    validate_local_or_unc_file_path(trimmed, &[]).map_err(|e| e.to_string())
}

fn resolve_attachment_source(
    state: &AppState,
    doc_id: Option<u64>,
    path: Option<&str>,
    password: Option<String>,
) -> Result<(Vec<u8>, String, Option<String>), String> {
    let path_pb = path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| validate_ipc_file_path(s, &["pdf"]))
        .transpose()?;
    if let Some(did) = state.resolve_open_doc_id(doc_id, path_pb.as_deref()) {
        let (b, p, pw) = state
            .actor
            .current_doc_bytes(did)
            .map_err(|e| e.to_string())?;
        return Ok((b, p.display().to_string(), pw));
    }
    let pb = path_pb.ok_or_else(|| "Thiếu đường dẫn hoặc docId tài liệu".to_string())?;
    let b = std::fs::read(&pb).map_err(|e| e.to_string())?;
    Ok((b, pb.display().to_string(), password))
}

fn write_extracted_attachment(out_raw: &str, bytes: &[u8]) -> Result<String, String> {
    let out_pb = validate_attachment_save_path(out_raw)?;
    if let Some(parent) = out_pb.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = out_pb.with_file_name(format!(
        ".att.{}.{}.tmp",
        std::process::id(),
        next_temp_seq()
    ));
    std::fs::write(&tmp, bytes).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })?;
    atomic_replace_file(&tmp, &out_pb).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })?;
    Ok(out_pb.to_string_lossy().into_owned())
}

#[tauri::command(async)]
pub fn extract_attachment_cmd(
    state: State<'_, AppState>,
    doc_id: Option<u64>,
    path: Option<String>,
    password: Option<String>,
    index: Option<usize>,
    name: Option<String>,
    output_path: Option<String>,
) -> Result<ExtractedAttachmentPayload, String> {
    let (raw_bytes, label, pw_owned) =
        resolve_attachment_source(&state, doc_id, path.as_deref(), password)?;
    let pws: Vec<&str> = pw_owned.as_deref().into_iter().collect();
    let extracted = if let Some(att_name) = name.as_deref().filter(|s| !s.trim().is_empty()) {
        extract_attachment_by_name(&raw_bytes, &label, &pws, att_name)
    } else {
        extract_attachment_by_index(&raw_bytes, &label, &pws, index.unwrap_or(0))
    }
    .map_err(|e| e.to_string())?;

    let size_bytes = extracted.bytes.len();
    if let Some(out_raw) = output_path.as_deref().filter(|s| !s.trim().is_empty()) {
        let saved = write_extracted_attachment(out_raw, &extracted.bytes)?;
        return Ok(ExtractedAttachmentPayload {
            name: extracted.name,
            mime_type: extracted.mime_type,
            size_bytes,
            saved_path: Some(saved),
            bytes_base64: None,
        });
    }

    Ok(ExtractedAttachmentPayload {
        name: extracted.name,
        mime_type: extracted.mime_type,
        size_bytes,
        saved_path: None,
        bytes_base64: Some(encode_base64(&extracted.bytes)),
    })
}

fn normalize_win_font_name(raw: &str) -> Vec<String> {
    let stripped = raw
        .trim()
        .trim_end_matches("(TrueType)")
        .trim_end_matches("(OpenType)")
        .trim_end_matches("(All res)")
        .trim();
    stripped
        .split('&')
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('@'))
        .map(str::to_string)
        .collect()
}

#[tauri::command(async)]
pub fn list_system_fonts_cmd() -> Vec<String> {
    let mut fonts: BTreeSet<String> = [
        "Arial",
        "Calibri",
        "Cambria",
        "Consolas",
        "Courier New",
        "Georgia",
        "Segoe UI",
        "Tahoma",
        "Times New Roman",
        "Verdana",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();

    #[cfg(windows)]
    {
        for name in enumerate_windows_registry_fonts() {
            for clean in normalize_win_font_name(&name) {
                fonts.insert(clean);
            }
        }
    }
    fonts.into_iter().collect()
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn enumerate_windows_registry_fonts() -> Vec<String> {
    use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, RegCloseKey, RegEnumValueW, RegOpenKeyExW,
    };
    use windows::core::{HSTRING, PWSTR};

    let mut hkey = HKEY::default();
    let subkey = HSTRING::from("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts");
    // SAFETY: `subkey` is valid NUL-terminated UTF-16 and `hkey` receives the read-only handle.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            &subkey,
            None,
            KEY_QUERY_VALUE,
            &raw mut hkey,
        )
    };
    if status != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut index = 0_u32;
    let mut buf = vec![0_u16; 260];
    loop {
        let mut len = buf.len() as u32;
        // SAFETY: `hkey` is open with `KEY_QUERY_VALUE` and `buf` holds `len` UTF-16 code units.
        let res = unsafe {
            RegEnumValueW(
                hkey,
                index,
                Some(PWSTR(buf.as_mut_ptr())),
                &raw mut len,
                None,
                None,
                None,
                None,
            )
        };
        if res == ERROR_NO_MORE_ITEMS || res != ERROR_SUCCESS {
            break;
        }
        out.push(String::from_utf16_lossy(&buf[..len as usize]));
        index = index.saturating_add(1);
        if index > 4096 {
            break;
        }
    }
    // SAFETY: `hkey` was opened by `RegOpenKeyExW`.
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    out
}

fn render_page_png_bytes(
    state: &AppState,
    doc_id: u64,
    page_index: u32,
    dpi: Option<f32>,
) -> Result<Vec<u8>, String> {
    let clamped_dpi = dpi.unwrap_or(96.0).clamp(36.0, 220.0);
    let frame = state
        .actor
        .render_page(
            DocumentId(doc_id),
            page_index,
            clamped_dpi,
            RenderPriority::VisibleViewport,
            None,
        )
        .map_err(|e| e.to_string())?;
    let mut png_bytes = Vec::with_capacity((frame.width * frame.height) as usize / 2);
    let encoder = PngEncoder::new(&mut png_bytes);
    encoder
        .write_image(
            &frame.pixels,
            frame.width,
            frame.height,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
    Ok(png_bytes)
}

#[tauri::command(async)]
pub fn render_preview_png_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    page_index: u32,
    dpi: Option<f32>,
) -> Result<Response, String> {
    let png = render_page_png_bytes(&state, doc_id, page_index, dpi)?;
    Ok(Response::new(png))
}

#[tauri::command(async)]
pub fn render_page_preview_data_url_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    page_index: u32,
    dpi: Option<f32>,
) -> Result<String, String> {
    let png = render_page_png_bytes(&state, doc_id, page_index, dpi)?;
    Ok(format!("data:image/png;base64,{}", encode_base64(&png)))
}

#[tauri::command(async)]
pub fn sync_doc_wal_cmd(state: State<'_, AppState>, doc_id: u64) -> Result<String, String> {
    let wal_path = state
        .actor
        .write_doc_staging_wal(DocumentId(doc_id))
        .map_err(|e| e.to_string())?;
    Ok(wal_path.to_string_lossy().into_owned())
}

#[tauri::command(async)]
pub fn restore_doc_wal_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
) -> Result<Option<EditMutationPayload>, String> {
    let did = DocumentId(doc_id);
    let (path, password) = {
        let docs = state
            .docs
            .lock()
            .map_err(|e| format!("Doc state poisoned: {e}"))?;
        let meta = docs
            .get(&did)
            .ok_or_else(|| format!("Unknown DocumentId({doc_id})"))?;
        (meta.path.clone(), meta.password.clone())
    };
    let Some(wal_bytes) = read_staging_wal(&path).map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let effective_pw = password.or_else(|| state.actor.current_doc_password(did).ok().flatten());
    let pws: Vec<&str> = effective_pw
        .as_deref()
        .filter(|s| !s.is_empty())
        .into_iter()
        .collect();
    let plain_bytes = match load_document_tolerant_bytes(&wal_bytes, "wal.pdf", &pws) {
        Ok(mut loaded) => {
            if loaded.encryption.is_encrypted {
                if loaded.doc.is_encrypted() {
                    return Err("Password required or incorrect for encrypted WAL".to_string());
                }
                loaded.doc.trailer.remove(b"Encrypt");
                loaded.doc.encryption_state = None;
                let mut plain = Vec::new();
                loaded.doc.save_to(&mut plain).map_err(|e| e.to_string())?;
                plain
            } else {
                wal_bytes
            }
        }
        Err(e) => return Err(e.to_string()),
    };
    let (status, metrics) = state
        .actor
        .stage_bytes_mutation(did, plain_bytes)
        .map_err(|e| e.to_string())?;
    Ok(Some(EditMutationPayload { status, metrics }))
}

#[tauri::command(async)]
pub fn discard_doc_wal_cmd(
    state: State<'_, AppState>,
    doc_id: Option<u64>,
    path: Option<String>,
) -> Result<(), String> {
    if let Some(id) = doc_id {
        state
            .actor
            .remove_doc_staging_wal(DocumentId(id))
            .map_err(|e| e.to_string())?;
    }
    if let Some(raw) = path.as_deref().filter(|s| !s.trim().is_empty()) {
        let pb = validate_ipc_file_path(raw, &["pdf"])?;
        remove_staging_wal(&pb).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command(async)]
pub fn list_wal_recoveries_cmd(
    app: AppHandle,
    candidate_paths: Option<Vec<String>>,
) -> Vec<WalRecoveryInfo> {
    let mut paths: Vec<PathBuf> = candidate_paths
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| validate_ipc_file_path(&p, &["pdf"]).ok())
        .collect();
    if let Ok(dir) = app.path().app_local_data_dir() {
        let target = dir.join("session-recovery.json");
        if let Ok(raw) = std::fs::read_to_string(&target)
            && let Ok(draft) = serde_json::from_str::<RecoveryDraft>(&raw)
        {
            for tab in draft.tabs {
                if let Ok(pb) = validate_ipc_file_path(&tab.path, &["pdf"]) {
                    paths.push(pb);
                }
            }
        }
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for orig in paths {
        if !seen.insert(orig.clone()) {
            continue;
        }
        let wal = staging_wal_path(&orig);
        if let Ok(meta) = std::fs::metadata(&wal)
            && meta.is_file()
        {
            let modified_epoch_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as u64);
            out.push(WalRecoveryInfo {
                original_path: orig.to_string_lossy().into_owned(),
                wal_path: wal.to_string_lossy().into_owned(),
                wal_size_mb: meta.len() as f64 / (1024.0 * 1024.0),
                modified_epoch_ms,
            });
        }
    }
    out
}

#[tauri::command(async)]
pub fn is_default_pdf_handler_cmd() -> bool {
    crate::win_default_app::is_default_pdf_handler()
}

#[tauri::command(async)]
pub fn open_default_pdf_picker_cmd(app: AppHandle) -> Result<(), String> {
    crate::win_default_app::open_default_pdf_picker(Some(&app))
}

#[tauri::command(async)]
pub fn schedule_live_auto_ocr_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    scheduler: State<'_, Arc<OcrScheduler>>,
    doc_id: u64,
    current_page: u32,
    force: Option<bool>,
) -> Result<(), String> {
    scheduler.schedule_doc(
        Some(app),
        Arc::clone(&state.actor),
        doc_id,
        current_page,
        force.unwrap_or(false),
    )
}

#[tauri::command(async)]
pub fn reprioritize_ocr_cmd(
    state: State<'_, AppState>,
    scheduler: State<'_, Arc<OcrScheduler>>,
    doc_id: u64,
    current_page: u32,
) -> Result<(), String> {
    let page_count = state
        .actor
        .all_page_metrics(DocumentId(doc_id))
        .map_err(|e| e.to_string())?
        .len() as u32;
    scheduler.reprioritize(doc_id, current_page, page_count);
    Ok(())
}

#[tauri::command(async)]
pub fn cancel_doc_ocr_cmd(scheduler: State<'_, Arc<OcrScheduler>>, doc_id: u64) {
    scheduler.cancel_doc(doc_id);
}

#[tauri::command(async)]
pub fn ensure_ocr_pack_cmd(
    app: AppHandle,
    scheduler: State<'_, Arc<OcrScheduler>>,
) -> Result<AddonStatus, String> {
    scheduler.ensure_ocr_pack(Some(&app))
}

#[tauri::command(async)]
pub fn get_ocr_cache_stats_cmd(scheduler: State<'_, Arc<OcrScheduler>>) -> OcrCacheStats {
    scheduler.cache_stats()
}

#[tauri::command(async)]
pub fn clear_ocr_cache_cmd(scheduler: State<'_, Arc<OcrScheduler>>) -> Result<(), String> {
    scheduler.clear_cache()
}

//! Tauri v2 IPC command handlers including zero-JSON binary RGBA tile streaming.
#![allow(clippy::needless_pass_by_value)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};
use tauri::ipc::Response;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;
use zunpdf_core::{
    AttachmentInfo, DocumentId, EncryptionInfo, OcgLayer, PageMetrics, PdfRect, PrintOptions,
    PrinterInfo, RenderPriority, SearchMatch, SignatureClass, TextSpan, TocEntry,
};
use zunpdf_render_pdfium::list_system_printers;
use zunpdf_struct::{inspect_structure, load_document_tolerant, patch_ocg_visibility};

use crate::state::{AppState, OpenDocMeta};

#[derive(Serialize)]
pub struct OpenDocumentPayload {
    pub doc_id: u64,
    pub title: String,
    pub path: String,
    pub page_count: u32,
    pub metrics: Vec<PageMetrics>,
    pub toc: Vec<TocEntry>,
    pub layers: Vec<OcgLayer>,
    pub encryption: EncryptionInfo,
    pub signatures: Vec<SignatureClass>,
    pub attachments: Vec<AttachmentInfo>,
    pub file_size_mb: f64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct RecoveryTabSnapshot {
    pub path: String,
    pub title: String,
    pub page_index: u32,
    pub zoom: f32,
    pub rotation: u16,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct RecoveryDraft {
    pub tabs: Vec<RecoveryTabSnapshot>,
    pub active_path: Option<String>,
    pub theme: String,
}

fn lock_err<T>(msg: &str, err: impl std::fmt::Display) -> Result<T, String> {
    Err(format!("{msg}: {err}"))
}

fn map_priority(priority: Option<u8>) -> RenderPriority {
    match priority.unwrap_or(2) {
        0 => RenderPriority::Thumbnail,
        1 => RenderPriority::Adjacent,
        _ => RenderPriority::VisibleViewport,
    }
}

#[tauri::command(async)]
pub fn open_document(
    state: State<'_, AppState>,
    path: String,
    password: Option<String>,
) -> Result<OpenDocumentPayload, String> {
    let path_buf = PathBuf::from(&path);
    let opened = state
        .actor
        .open_path(path_buf.clone(), password.clone())
        .map_err(|e| e.to_string())?;
    let metrics = state
        .actor
        .all_page_metrics(opened.doc_id)
        .map_err(|e| e.to_string())?;
    let toc = state
        .actor
        .extract_toc(opened.doc_id)
        .map_err(|e| e.to_string())?;

    let struct_info = match password.as_deref() {
        Some(p) => inspect_structure(&path_buf, &[p]),
        None => inspect_structure(&path_buf, &[]),
    }
    .map_err(|e| e.to_string())?;

    let file_size_mb =
        std::fs::metadata(&path_buf).map_or(0.0, |m| m.len() as f64 / (1024.0 * 1024.0));
    let title = path_buf.file_name().map_or_else(
        || "Tài liệu.pdf".to_string(),
        |n| n.to_string_lossy().into_owned(),
    );

    let meta = OpenDocMeta {
        path: path_buf,
        password,
        ocg_overrides: HashMap::new(),
        layers: struct_info.ocg_layers.clone(),
    };
    state
        .docs
        .lock()
        .map_err(|e| format!("Doc state poisoned: {e}"))?
        .insert(opened.doc_id, meta);

    Ok(OpenDocumentPayload {
        doc_id: opened.doc_id.0,
        title,
        path,
        page_count: opened.page_count,
        metrics,
        toc,
        layers: struct_info.ocg_layers,
        encryption: struct_info.encryption,
        signatures: struct_info.signatures,
        attachments: struct_info.attachments,
        file_size_mb,
    })
}

#[tauri::command(async)]
pub fn close_document(state: State<'_, AppState>, doc_id: u64) -> Result<(), String> {
    let id = DocumentId(doc_id);
    if let Ok(mut guard) = state.docs.lock() {
        guard.remove(&id);
    }
    state.actor.close_doc(id).map_err(|e| e.to_string())
}

/// Render a page at `dpi` and return raw `[width_le, height_le, stride_le, ...RGBA]` binary packet.
#[tauri::command(async)]
pub fn render_page_rgba(
    state: State<'_, AppState>,
    doc_id: u64,
    page_index: u32,
    dpi: f32,
    priority: Option<u8>,
) -> Result<Response, String> {
    let frame = state
        .actor
        .render_page(
            DocumentId(doc_id),
            page_index,
            dpi.clamp(36.0, 300.0),
            map_priority(priority),
            None,
        )
        .map_err(|e| e.to_string())?;
    Ok(Response::new(frame.encode_ipc_packet()))
}

#[tauri::command(async)]
pub fn extract_text_spans(
    state: State<'_, AppState>,
    doc_id: u64,
    page_index: u32,
) -> Result<Vec<TextSpan>, String> {
    state
        .actor
        .extract_text_spans(DocumentId(doc_id), page_index, None)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn extract_table_tsv(
    state: State<'_, AppState>,
    doc_id: u64,
    page_index: u32,
    rect: Option<PdfRect>,
) -> Result<String, String> {
    state
        .actor
        .extract_table_tsv(DocumentId(doc_id), page_index, rect)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn search_document(
    state: State<'_, AppState>,
    doc_id: u64,
    query: String,
    match_case: bool,
) -> Result<Vec<SearchMatch>, String> {
    state
        .actor
        .search_document(DocumentId(doc_id), query, match_case, 200)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn toggle_ocg_layer(
    state: State<'_, AppState>,
    doc_id: u64,
    obj_num: u32,
    obj_gen: u16,
    visible: bool,
) -> Result<Vec<OcgLayer>, String> {
    let id = DocumentId(doc_id);
    let (path, password, overrides, updated_layers) = {
        let mut guard = state
            .docs
            .lock()
            .map_err(|e| format!("Doc state poisoned: {e}"))?;
        let meta = guard
            .get_mut(&id)
            .ok_or_else(|| format!("Unknown DocumentId({doc_id})"))?;
        meta.ocg_overrides.insert((obj_num, obj_gen), visible);
        for layer in &mut meta.layers {
            if layer.object_id == (obj_num, obj_gen) {
                layer.visible = visible;
            }
        }
        (
            meta.path.clone(),
            meta.password.clone(),
            meta.ocg_overrides.clone(),
            meta.layers.clone(),
        )
    };

    let loaded = match password.as_deref() {
        Some(p) => load_document_tolerant(&path, &[p]),
        None => load_document_tolerant(&path, &[]),
    }
    .map_err(|e| e.to_string())?;
    let patched = patch_ocg_visibility(&loaded.doc, &overrides).map_err(|e| e.to_string())?;
    state
        .actor
        .apply_ocg_patch(id, Some(patched))
        .map_err(|e| e.to_string())?;

    Ok(updated_layers)
}

#[tauri::command(async)]
pub fn merge_documents(
    state: State<'_, AppState>,
    inputs: Vec<String>,
    output: String,
) -> Result<(), String> {
    let paths: Vec<PathBuf> = inputs.into_iter().map(PathBuf::from).collect();
    state
        .actor
        .merge_files(paths, PathBuf::from(output))
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn split_document(
    state: State<'_, AppState>,
    input: String,
    password: Option<String>,
    page_ranges: String,
    output: String,
) -> Result<u32, String> {
    state
        .actor
        .split_file(
            PathBuf::from(input),
            password,
            page_ranges,
            PathBuf::from(output),
        )
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn list_printers() -> Result<Vec<PrinterInfo>, String> {
    list_system_printers().map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn print_document(
    state: State<'_, AppState>,
    doc_id: u64,
    options: PrintOptions,
) -> Result<u32, String> {
    state
        .actor
        .print_document(DocumentId(doc_id), options, 150.0, false)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_default_apps_settings(app: AppHandle) -> Result<(), String> {
    let _ = crate::win_default_app::register_current_exe();
    app.opener()
        .open_url(
            "ms-settings:defaultapps?registeredAppUser=ZunPDF",
            None::<&str>,
        )
        .or_else(|_| {
            app.opener()
                .open_url("ms-settings:defaultapps", None::<&str>)
        })
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_initial_files(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let mut guard = state
        .initial_files
        .lock()
        .map_err(|e| format!("Initial files lock poisoned: {e}"))?;
    let paths = guard
        .drain(..)
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    Ok(paths)
}

#[tauri::command]
pub fn get_tray_preference(state: State<'_, AppState>) -> bool {
    state.keep_warm_in_tray.load(Ordering::Relaxed)
}

#[tauri::command]
pub fn set_tray_preference(state: State<'_, AppState>, enabled: bool) {
    state.keep_warm_in_tray.store(enabled, Ordering::Relaxed);
}

#[tauri::command(async)]
pub fn save_recovery_draft(app: AppHandle, draft: RecoveryDraft) -> Result<(), String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join("session-recovery.json");
    let json = serde_json::to_string(&draft).or_else(|e| lock_err("Serialize draft", e))?;
    std::fs::write(target, json).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn load_recovery_draft(app: AppHandle) -> Result<Option<RecoveryDraft>, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let target = dir.join("session-recovery.json");
    if !target.is_file() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(target).map_err(|e| e.to_string())?;
    let parsed: RecoveryDraft = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    Ok(Some(parsed))
}

//! Tauri v2 IPC command handlers including zero-JSON binary RGBA tile streaming.
#![allow(clippy::needless_pass_by_value)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::ipc::Response;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;
use zunpdf_core::{
    AttachmentInfo, DocumentId, EncryptionInfo, OcgLayer, PageMetrics, PdfRect, PrintOptions,
    PrinterInfo, RenderPriority, SearchMatch, SignatureClass, TextSpan, TocEntry,
    atomic_replace_file, next_temp_seq,
};
use zunpdf_render_pdfium::{PdfiumActor, list_system_printers};
use zunpdf_struct::{inspect_structure, load_document_tolerant, patch_ocg_visibility};

use crate::commands_phase3::validate_ipc_file_path;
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

struct CloseDocGuard<'a> {
    actor: &'a PdfiumActor,
    doc_id: Option<DocumentId>,
}

impl Drop for CloseDocGuard<'_> {
    fn drop(&mut self) {
        if let Some(id) = self.doc_id.take() {
            let _ = self.actor.close_doc(id);
        }
    }
}

#[tauri::command(async)]
pub fn open_document(
    state: State<'_, AppState>,
    path: String,
    password: Option<String>,
) -> Result<OpenDocumentPayload, String> {
    let path_buf = validate_ipc_file_path(&path, &["pdf"])?;
    let full = state
        .actor
        .open_with_summary(path_buf.clone(), password.clone())
        .map_err(|e| e.to_string())?;
    let mut guard = CloseDocGuard {
        actor: &state.actor,
        doc_id: Some(full.summary.doc_id),
    };

    let struct_info = match password.as_deref() {
        Some(p) => inspect_structure(&path_buf, &[p]),
        None => inspect_structure(&path_buf, &[]),
    }
    .ok();

    let (layers, encryption, signatures, attachments) = match struct_info {
        Some(info) => (
            info.ocg_layers,
            info.encryption,
            info.signatures,
            info.attachments,
        ),
        None => (
            Vec::new(),
            EncryptionInfo {
                is_encrypted: password.as_ref().is_some_and(|s| !s.is_empty()),
                version: None,
                revision: None,
                has_eff_filter: false,
                unlocked_with_empty_password: false,
            },
            Vec::new(),
            Vec::new(),
        ),
    };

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
        layers: layers.clone(),
        ocg_lock: Arc::new(Mutex::new(())),
        ocg_seq: 0,
    };
    state
        .docs
        .lock()
        .map_err(|e| format!("Doc state poisoned: {e}"))?
        .insert(full.summary.doc_id, meta);
    guard.doc_id = None;

    Ok(OpenDocumentPayload {
        doc_id: full.summary.doc_id.0,
        title,
        path,
        page_count: full.summary.page_count,
        metrics: full.metrics,
        toc: full.toc,
        layers,
        encryption,
        signatures,
        attachments,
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
    let packet = state
        .actor
        .render_page_ipc_packet(
            DocumentId(doc_id),
            page_index,
            dpi.clamp(36.0, 360.0),
            map_priority(priority),
            None,
        )
        .map_err(|e| e.to_string())?;
    Ok(Response::new(Arc::unwrap_or_clone(packet)))
}

#[tauri::command(async)]
pub fn cancel_stale_renders_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    min_page: u32,
    max_page: u32,
) -> Result<(), String> {
    state
        .actor
        .cancel_stale_renders(DocumentId(doc_id), min_page, max_page)
        .map_err(|e| e.to_string())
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
    let ocg_lock = {
        let guard = state
            .docs
            .lock()
            .map_err(|e| format!("Doc state poisoned: {e}"))?;
        let meta = guard
            .get(&id)
            .ok_or_else(|| format!("Unknown DocumentId({doc_id})"))?;
        Arc::clone(&meta.ocg_lock)
    };
    let _serial_guard = ocg_lock
        .lock()
        .map_err(|e| format!("OCG lock poisoned: {e}"))?;

    let (path, password, overrides, updated_layers) = {
        let mut guard = state
            .docs
            .lock()
            .map_err(|e| format!("Doc state poisoned: {e}"))?;
        let meta = guard
            .get_mut(&id)
            .ok_or_else(|| format!("Unknown DocumentId({doc_id})"))?;
        meta.ocg_seq = meta.ocg_seq.saturating_add(1);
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
    let paths: Vec<PathBuf> = inputs
        .iter()
        .map(|p| validate_ipc_file_path(p, &["pdf"]))
        .collect::<Result<Vec<_>, _>>()?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    state
        .actor
        .merge_files(paths, out_pb)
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
    let in_pb = validate_ipc_file_path(&input, &["pdf"])?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    state
        .actor
        .split_file(in_pb, password, page_ranges, out_pb)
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
        .print_document(DocumentId(doc_id), options, 300.0, false)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn open_default_apps_settings(app: AppHandle) -> Result<(), String> {
    if let Err(err) = crate::win_default_app::register_current_exe() {
        eprintln!("Warning: could not refresh Windows Default Apps registration: {err}");
    }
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
    if let Ok(guard) = state.tray_warm_item.lock()
        && let Some(item) = guard.as_ref()
    {
        let _ = item.set_checked(enabled);
    }
}

#[tauri::command(async)]
pub fn save_recovery_draft(app: AppHandle, draft: RecoveryDraft) -> Result<(), String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join("session-recovery.json");
    let seq = next_temp_seq();
    let tmp = dir.join(format!(
        ".session-recovery.{}.{seq}.tmp",
        std::process::id()
    ));
    let json = serde_json::to_string(&draft).or_else(|e| lock_err("Serialize draft", e))?;
    std::fs::write(&tmp, json).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })?;
    atomic_replace_file(&tmp, &target).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

#[tauri::command(async)]
pub fn load_recovery_draft(app: AppHandle) -> Result<Option<RecoveryDraft>, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let target = dir.join("session-recovery.json");
    if !target.is_file() {
        return Ok(None);
    }
    let Ok(raw) = std::fs::read_to_string(&target) else {
        return Ok(None);
    };
    if let Ok(parsed) = serde_json::from_str::<RecoveryDraft>(&raw) {
        Ok(Some(parsed))
    } else {
        let _ = std::fs::remove_file(&target);
        Ok(None)
    }
}

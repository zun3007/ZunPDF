//! Phase 3 async Tauri IPC commands: digital signatures, local OCR, add-ons, Office export, and opt-in AI.
#![allow(clippy::needless_pass_by_value)]

use std::path::PathBuf;

use tauri::State;
use zunpdf_ai::{execute_ai_chat, list_provider_models, mask_vietnamese_pii};
use zunpdf_core::{
    AddonId, AddonStatus, AiChatRequest, AiChatResponse, AiPrivacyPreview, AiProviderConfig,
    AvailableCertificate, CertificateSourceKind, DigitalSignRequest, DigitalSignResult, DocumentId,
    OcrDocumentReport, OcrOptions, OfficeExportFormat, OfficeExportReport,
    SignatureVerificationReport,
};
use zunpdf_ocr::{
    detect_scanned_pages, install_addon_from_manifest, list_addon_statuses, run_ocr_document,
};
use zunpdf_sign::{list_available_certificates, sign_pdf_digital, verify_pdf_signatures};
use zunpdf_struct::{export_pages_to_docx, export_tables_to_xlsx};

use crate::state::AppState;

fn validate_ipc_file_path(raw: &str, allowed_exts: &[&str]) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("\\\\")
        || trimmed.starts_with("//")
        || trimmed.contains('\0')
    {
        return Err("Đường dẫn tệp không hợp lệ".to_string());
    }
    let pb = PathBuf::from(trimmed);
    let ext_ok = pb
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| allowed_exts.iter().any(|a| ext.eq_ignore_ascii_case(a)));
    if !ext_ok {
        return Err(format!(
            "Định dạng tệp không hợp lệ (cần {})",
            allowed_exts.join(", ")
        ));
    }
    Ok(pb)
}

#[tauri::command(async)]
pub fn verify_signatures_cmd(path: String) -> Result<SignatureVerificationReport, String> {
    let pb = validate_ipc_file_path(&path, &["pdf"])?;
    verify_pdf_signatures(&pb).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn list_signing_certs_cmd(
    explicit_pkcs11_module: Option<String>,
) -> Result<Vec<AvailableCertificate>, String> {
    list_available_certificates(explicit_pkcs11_module.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn sign_pdf_digital_cmd(
    input: String,
    output: String,
    request: DigitalSignRequest,
) -> Result<DigitalSignResult, String> {
    let in_pb = validate_ipc_file_path(&input, &["pdf"])?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    if request.source == CertificateSourceKind::Pkcs12File {
        validate_ipc_file_path(&request.cert_path_or_id, &["pfx", "p12"])?;
    }
    sign_pdf_digital(&in_pb, &out_pb, &request).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn detect_scanned_pages_cmd(
    state: State<'_, AppState>,
    path: String,
    password: Option<String>,
) -> Result<Vec<u32>, String> {
    let pb = validate_ipc_file_path(&path, &["pdf"])?;
    detect_scanned_pages(&state.actor, &pb, password.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ocr_document_cmd(
    state: State<'_, AppState>,
    input: String,
    password: Option<String>,
    options: OcrOptions,
    output: String,
) -> Result<OcrDocumentReport, String> {
    let in_pb = validate_ipc_file_path(&input, &["pdf"])?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    run_ocr_document(&state.actor, &in_pb, password.as_deref(), &options, &out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_addons_cmd() -> Vec<AddonStatus> {
    list_addon_statuses()
}

#[tauri::command(async)]
pub fn install_addon_cmd(id: AddonId, manifest_url: String) -> Result<AddonStatus, String> {
    install_addon_from_manifest(id, &manifest_url).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn export_office_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    format: OfficeExportFormat,
    output: String,
) -> Result<OfficeExportReport, String> {
    let did = DocumentId(doc_id);
    let page_count = {
        let docs = state
            .docs
            .lock()
            .map_err(|_| "State poisoned".to_string())?;
        if !docs.contains_key(&did) {
            return Err("Tài liệu chưa được mở".to_string());
        }
        state
            .actor
            .all_page_metrics(did)
            .map_err(|e| e.to_string())?
            .len() as u32
    };
    let expected_ext = match format {
        OfficeExportFormat::Docx => "docx",
        OfficeExportFormat::Xlsx => "xlsx",
    };
    let out_pb = validate_ipc_file_path(&output, &[expected_ext])?;
    match format {
        OfficeExportFormat::Docx => {
            let mut pages = Vec::with_capacity(page_count as usize);
            for idx in 0..page_count {
                pages.push(
                    state
                        .actor
                        .extract_text(did, idx)
                        .map_err(|e| e.to_string())?,
                );
            }
            let title = out_pb.file_stem().map_or_else(
                || "ZunPDF Export".to_string(),
                |s| s.to_string_lossy().into_owned(),
            );
            export_pages_to_docx(&pages, &title, &out_pb).map_err(|e| e.to_string())
        }
        OfficeExportFormat::Xlsx => {
            let mut sheets = Vec::new();
            for idx in 0..page_count {
                let tsv = state
                    .actor
                    .extract_table_tsv(did, idx, None)
                    .map_err(|e| e.to_string())?;
                if !tsv.trim().is_empty() {
                    sheets.push((format!("Trang_{}", idx + 1), tsv));
                }
            }
            export_tables_to_xlsx(&sheets, &out_pb).map_err(|e| e.to_string())
        }
    }
}

#[tauri::command]
pub fn ai_preview_pii_cmd(text: String, custom_terms: Vec<String>) -> AiPrivacyPreview {
    mask_vietnamese_pii(&text, &custom_terms)
}

#[tauri::command]
pub async fn ai_list_models_cmd(config: AiProviderConfig) -> Result<Vec<String>, String> {
    list_provider_models(&config)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn ai_run_chat_cmd(
    config: AiProviderConfig,
    request: AiChatRequest,
) -> Result<AiChatResponse, String> {
    execute_ai_chat(&config, &request)
        .await
        .map_err(|e| e.to_string())
}

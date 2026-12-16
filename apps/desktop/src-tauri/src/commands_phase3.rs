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
    validate_official_addon_url,
};
use zunpdf_sign::{
    list_available_certificates, sign_pdf_digital, verify_pdf_signatures,
    verify_pdf_signatures_bytes,
};
use zunpdf_struct::{StructuredPageInput, export_structured_to_docx, export_structured_to_xlsx};

use crate::commands_stage::resolve_live_or_path_input;
use crate::state::AppState;

const ALLOWED_IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"];

pub(crate) fn validate_ipc_file_path(raw: &str, allowed_exts: &[&str]) -> Result<PathBuf, String> {
    zunpdf_core::validate_local_or_unc_file_path(raw, allowed_exts).map_err(|e| e.to_string())
}

pub(crate) fn validate_ipc_image_path(raw: &str) -> Result<PathBuf, String> {
    validate_ipc_file_path(raw, ALLOWED_IMAGE_EXTS)
}

#[tauri::command(async)]
pub fn verify_signatures_cmd(
    state: State<'_, AppState>,
    path: Option<String>,
    doc_id: Option<u64>,
) -> Result<SignatureVerificationReport, String> {
    let path_pb = path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| validate_ipc_file_path(s, &["pdf"]))
        .transpose()?;
    if let Some(did) = state.resolve_open_doc_id(doc_id, path_pb.as_deref()) {
        let is_dirty = state
            .actor
            .mutation_status(did)
            .map_or(true, |s| s.is_dirty);
        if !is_dirty
            && let Ok(docs) = state.docs.lock()
            && let Some(meta) = docs.get(&did)
            && meta.path.is_file()
        {
            return verify_pdf_signatures(&meta.path).map_err(|e| e.to_string());
        }
        let (bytes, doc_path, _) = state
            .actor
            .current_doc_bytes(did)
            .map_err(|e| e.to_string())?;
        return verify_pdf_signatures_bytes(&bytes, &doc_path.display().to_string(), &[])
            .map_err(|e| e.to_string());
    }
    let pb = path_pb.ok_or_else(|| "Thiếu đường dẫn hoặc docId tài liệu".to_string())?;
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
    state: State<'_, AppState>,
    doc_id: Option<u64>,
    input: Option<String>,
    output: String,
    request: DigitalSignRequest,
) -> Result<DigitalSignResult, String> {
    let (in_pb, _pw, _guard) =
        resolve_live_or_path_input(&state, doc_id, input.as_deref(), None, "sign", false)?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    if request.source == CertificateSourceKind::Pkcs12File {
        validate_ipc_file_path(&request.cert_path_or_id, &["pfx", "p12"])?;
    }
    let _ = state.actor.release_path_handles(out_pb.clone());
    let res = sign_pdf_digital(&in_pb, &out_pb, &request).map_err(|e| e.to_string());
    // `DigitalSignRequest::drop` zeroizes `pin_or_password` immediately upon drop.
    drop(request);
    res
}

#[tauri::command(async)]
pub fn detect_scanned_pages_cmd(
    state: State<'_, AppState>,
    path: Option<String>,
    password: Option<String>,
    doc_id: Option<u64>,
) -> Result<Vec<u32>, String> {
    let path_pb = path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| validate_ipc_file_path(s, &["pdf"]))
        .transpose()?;
    if let Some(did) = state.resolve_open_doc_id(doc_id, path_pb.as_deref()) {
        return zunpdf_ocr::detect_scanned_pages_open_doc(&state.actor, did)
            .map_err(|e| e.to_string());
    }
    let pb = path_pb.ok_or_else(|| "Thiếu đường dẫn hoặc docId tài liệu".to_string())?;
    detect_scanned_pages(&state.actor, &pb, password.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ocr_document_cmd(
    state: State<'_, AppState>,
    doc_id: Option<u64>,
    input: Option<String>,
    password: Option<String>,
    options: OcrOptions,
    output: String,
) -> Result<OcrDocumentReport, String> {
    let (in_pb, pw, _guard) =
        resolve_live_or_path_input(&state, doc_id, input.as_deref(), password, "ocr", false)?;
    let out_pb = validate_ipc_file_path(&output, &["pdf"])?;
    let _ = state.actor.release_path_handles(out_pb.clone());
    run_ocr_document(&state.actor, &in_pb, pw.as_deref(), &options, &out_pb)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn list_addons_cmd() -> Vec<AddonStatus> {
    list_addon_statuses()
}

#[tauri::command(async)]
pub fn install_addon_cmd(id: AddonId, manifest_url: Option<String>) -> Result<AddonStatus, String> {
    let trimmed = manifest_url.as_deref().unwrap_or("").trim();
    if !trimmed.is_empty() {
        let _ = validate_official_addon_url(trimmed).map_err(|e| e.to_string())?;
    }
    install_addon_from_manifest(id, trimmed).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn export_office_cmd(
    state: State<'_, AppState>,
    doc_id: u64,
    format: OfficeExportFormat,
    output: String,
) -> Result<OfficeExportReport, String> {
    let did = DocumentId(doc_id);
    let page_count = state
        .actor
        .all_page_metrics(did)
        .map_err(|e| e.to_string())?
        .len() as u32;
    let expected_ext = match format {
        OfficeExportFormat::Docx => "docx",
        OfficeExportFormat::Xlsx => "xlsx",
    };
    let out_pb = validate_ipc_file_path(&output, &[expected_ext])?;
    let mut pages = Vec::with_capacity(page_count as usize);
    for idx in 0..page_count {
        let (spans, table_lines) = state
            .actor
            .extract_structured_page(did, idx)
            .map_err(|e| e.to_string())?;
        pages.push(StructuredPageInput {
            name: format!("Trang_{}", idx + 1),
            spans,
            table_lines,
        });
    }
    match format {
        OfficeExportFormat::Docx => {
            export_structured_to_docx(&pages, &out_pb).map_err(|e| e.to_string())
        }
        OfficeExportFormat::Xlsx => {
            export_structured_to_xlsx(&pages, &out_pb).map_err(|e| e.to_string())
        }
    }
}

#[tauri::command(async)]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_ipc_path_allows_unc_and_blocks_device_nul() {
        for ext in ["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "PNG"] {
            assert!(
                validate_ipc_image_path(&format!("C:\\scans\\page.{ext}")).is_ok(),
                "expected {ext} to pass"
            );
        }
        assert!(validate_ipc_file_path(r"\\Server\Share\HopDong.pdf", &["pdf"]).is_ok());
        assert!(validate_ipc_image_path("\\\\server\\share\\img.png").is_ok());
        assert!(validate_ipc_image_path("//server/share/img.png").is_ok());
        assert!(validate_ipc_file_path(r"\\.\PhysicalDrive0", &["pdf"]).is_err());
        assert!(validate_ipc_file_path(r"\\.\PhysicalDrive0\a.pdf", &["pdf"]).is_err());
        assert!(validate_ipc_image_path("C:\\scans\\img\0.png").is_err());
        assert!(validate_ipc_image_path("C:\\scans\\doc.pdf").is_err());
        assert!(validate_ipc_image_path("   ").is_err());
    }

    #[test]
    fn install_addon_cmd_rejects_untrusted_non_empty_manifest_url() {
        for bad_url in [
            "https://evil.example.com/manifest.json",
            "https://github.com/zun3007/ZunPDF/releases/download/../../../../attacker/repo/releases/download/v1/x.json",
            "https://github.com/zun3007/ZunPDF/releases/download/addons-v2/addon.json?q=1",
        ] {
            let err = install_addon_cmd(AddonId::OcrVietnamesePack, Some(bad_url.to_string()))
                .expect_err("untrusted manifest url must fail");
            assert!(
                err.contains("https://github.com/zun3007/ZunPDF/releases/download/"),
                "unexpected error for {bad_url}: {err}"
            );
        }
    }
}

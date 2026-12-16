//! Phase 3 CLI handlers: digital signatures, local OCR, Office export, add-ons, and opt-in AI.

use std::path::{Path, PathBuf};

use serde::Serialize;
use zunpdf_ai::{execute_ai_chat_blocking, mask_vietnamese_pii};
use zunpdf_core::{
    AddonId, AiChatRequest, AiProviderConfig, AiProviderKind, DigitalSignRequest, OcrOptions,
    SafetyPolicy, ZunError, ZunResult,
};
use zunpdf_ocr::{
    detect_scanned_pages, install_addon_from_manifest, list_addon_statuses, run_ocr_document,
};
use zunpdf_render_pdfium::PdfiumActor;
use zunpdf_sign::{list_available_certificates, sign_pdf_digital, verify_pdf_signatures};
use zunpdf_struct::{StructuredPageInput, export_structured_to_docx, export_structured_to_xlsx};

fn spawn_actor() -> ZunResult<PdfiumActor> {
    PdfiumActor::spawn(SafetyPolicy::default(), None)
}

fn print_json<T: Serialize + ?Sized>(value: &T) -> ZunResult<()> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|err| ZunError::InvalidArgument(format!("JSON encode failed: {err}")))?;
    println!("{text}");
    Ok(())
}

/// Cryptographically verify digital signatures (separating PAdES/DocTS/SHA1/UR3).
pub fn run_verify_sig(file: &Path, json: bool) -> ZunResult<()> {
    let report = verify_pdf_signatures(file)?;
    if json {
        return print_json(&report);
    }
    println!(
        "{}: {} chữ ký (hợp lệ={}, SHA-1 cũ={}, bị sửa={})",
        file.display(),
        report.total_signatures,
        report.all_cryptographic_valid,
        report.has_legacy_sha1,
        report.has_tampered
    );
    for entry in &report.entries {
        println!(
            "  - [{}] {} | {} | valid={} | trust={:?} | tsa={} | ur3={}",
            entry.field_name,
            entry.signer_name,
            entry.algorithm,
            entry.integrity_valid,
            entry.trust_level,
            entry.has_tsa_timestamp,
            entry.is_usage_rights_only
        );
    }
    Ok(())
}

/// Digitally sign a PDF using `.pfx`/`.p12`, Windows Certificate Store, or PKCS#11 USB Token.
pub fn run_sign(file: &Path, output: &Path, req: &DigitalSignRequest, json: bool) -> ZunResult<()> {
    let res = sign_pdf_digital(file, output, req)?;
    if json {
        return print_json(&res);
    }
    println!(
        "Signed by '{}' -> {} ({:.2} MB)",
        res.signer_name, res.output_path, res.output_size_mb
    );
    Ok(())
}

/// Run local ONNX OCR pipeline and embed invisible `Tr 3` searchable Vietnamese text layer.
pub fn run_ocr(
    file: &Path,
    password: Option<&str>,
    opts: &OcrOptions,
    output: &Path,
    json: bool,
) -> ZunResult<()> {
    let actor = spawn_actor()?;
    let report = run_ocr_document(&actor, file, password, opts, output)?;
    if json {
        return print_json(&report);
    }
    println!(
        "OCR {} trang ({} chia ô A3/A1, {} khối, {} ký tự, {} ms) -> {}",
        report.pages_processed,
        report.pages_tiled,
        report.total_blocks,
        report.total_chars,
        report.elapsed_ms,
        report.output_path
    );
    Ok(())
}

/// Export structured PDF pages (tables + reflowed narrative) to `.docx`.
pub fn run_export_docx(
    file: &Path,
    password: Option<&str>,
    output: &Path,
    json: bool,
) -> ZunResult<()> {
    let actor = spawn_actor()?;
    let opened = actor.open_path(file.to_path_buf(), password.map(str::to_string))?;
    let mut pages = Vec::with_capacity(opened.page_count as usize);
    for idx in 0..opened.page_count {
        let (spans, table_lines) = actor.extract_structured_page(opened.doc_id, idx)?;
        pages.push(StructuredPageInput {
            name: format!("Trang_{}", idx + 1),
            spans,
            table_lines,
        });
    }
    let _ = actor.close_doc(opened.doc_id);
    let rep = export_structured_to_docx(&pages, output)?;
    if json {
        return print_json(&rep);
    }
    println!(
        "Exported {} page(s) DOCX ({:.2} MB) -> {}",
        rep.page_or_sheet_count, rep.output_size_mb, rep.output_path
    );
    Ok(())
}

/// Export detected spatial tables and structured grids across pages to `.xlsx`.
pub fn run_export_xlsx(
    file: PathBuf,
    password: Option<String>,
    output: &Path,
    json: bool,
) -> ZunResult<()> {
    let actor = spawn_actor()?;
    let opened = actor.open_path(file, password)?;
    let mut pages = Vec::with_capacity(opened.page_count as usize);
    for idx in 0..opened.page_count {
        let (spans, table_lines) = actor.extract_structured_page(opened.doc_id, idx)?;
        pages.push(StructuredPageInput {
            name: format!("Trang_{}", idx + 1),
            spans,
            table_lines,
        });
    }
    let _ = actor.close_doc(opened.doc_id);
    let rep = export_structured_to_xlsx(&pages, output)?;
    if json {
        return print_json(&rep);
    }
    println!(
        "Exported {} sheet(s) XLSX ({:.2} MB) -> {}",
        rep.page_or_sheet_count, rep.output_size_mb, rep.output_path
    );
    Ok(())
}

/// List Windows Personal store and PKCS#11 USB Token signing certificates.
pub fn run_list_certs(pkcs11_dll: Option<&str>, json: bool) -> ZunResult<()> {
    let certs = list_available_certificates(pkcs11_dll)?;
    if json {
        return print_json(&certs);
    }
    for c in &certs {
        println!(
            "[{:?}] {} | id={} | issuer={} | valid_to={}",
            c.source, c.common_name, c.id, c.issuer, c.valid_to
        );
    }
    println!("{} certificate(s)", certs.len());
    Ok(())
}

/// Detect scanned or image-stripped page indices (reported 1-based).
pub fn run_detect_scanned(file: &Path, password: Option<&str>, json: bool) -> ZunResult<()> {
    let actor = spawn_actor()?;
    let pages = detect_scanned_pages(&actor, file, password)?;
    let one_based: Vec<u32> = pages.iter().map(|p| p + 1).collect();
    if json {
        return print_json(&one_based);
    }
    if one_based.is_empty() {
        println!("{}: no scanned pages detected", file.display());
    } else {
        println!("{}: scanned page(s) {:?}", file.display(), one_based);
    }
    Ok(())
}

/// Inspect installed status of on-demand Vietnamese OCR add-on, or install it.
pub fn run_addons(
    install: Option<AddonId>,
    manifest_url: Option<&str>,
    json: bool,
) -> ZunResult<()> {
    if let Some(addon_id) = install {
        let manifest = manifest_url.unwrap_or("");
        let installed = install_addon_from_manifest(addon_id, manifest)?;
        if json {
            return print_json(&installed);
        }
        println!(
            "{:?}: installed={} | {:.2} MB | {}",
            installed.id, installed.installed, installed.size_mb, installed.install_dir
        );
        return Ok(());
    }
    let statuses = list_addon_statuses();
    if json {
        return print_json(&statuses);
    }
    for s in statuses {
        println!(
            "{:?}: installed={} | {:.2} MB | {}",
            s.id, s.installed, s.size_mb, s.install_dir
        );
    }
    Ok(())
}

/// Run opt-in AI prompt (or `--dry-run` privacy preview without any network call).
#[allow(clippy::too_many_arguments)]
pub fn run_ai_prompt(
    file: &Path,
    password: Option<&str>,
    prompt: String,
    provider: AiProviderKind,
    model: String,
    base_url: Option<String>,
    api_key_env: Option<&str>,
    openapi_spec: Option<&Path>,
    mask_pii: bool,
    dry_run: bool,
    json: bool,
) -> ZunResult<()> {
    let actor = spawn_actor()?;
    let opened = actor.open_path(file.to_path_buf(), password.map(str::to_string))?;
    let mut context = String::new();
    for idx in 0..opened.page_count.min(12) {
        if !context.is_empty() {
            context.push_str("\n\n--- Trang kế ---\n");
        }
        context.push_str(&actor.extract_text(opened.doc_id, idx)?);
    }
    let _ = actor.close_doc(opened.doc_id);

    if dry_run {
        let preview = if mask_pii {
            mask_vietnamese_pii(&context, &[])
        } else {
            let original_chars = context.chars().count();
            zunpdf_core::AiPrivacyPreview {
                masked_text: context,
                total_redactions: 0,
                original_chars,
                counts: Vec::new(),
            }
        };
        if json {
            return print_json(&preview);
        }
        println!(
            "[DRY-RUN] Redacted {} PII item(s). Preview:\n{}",
            preview.total_redactions,
            preview.masked_text.chars().take(600).collect::<String>()
        );
        return Ok(());
    }

    let api_key = match api_key_env {
        Some(var_name) => {
            let val = std::env::var(var_name).map_err(|_| {
                ZunError::InvalidArgument(format!(
                    "Biến môi trường API key '{var_name}' chưa được thiết lập"
                ))
            })?;
            if val.trim().is_empty() {
                return Err(ZunError::InvalidArgument(format!(
                    "Biến môi trường API key '{var_name}' đang rỗng"
                )));
            }
            val
        }
        None => String::new(),
    };
    let openapi_spec_json = openapi_spec.map(std::fs::read_to_string).transpose()?;

    let cfg = AiProviderConfig {
        provider,
        model,
        api_key,
        base_url,
        openapi_spec_json,
    };
    let req = AiChatRequest {
        system_prompt: "Bạn là trợ lý phân tích tài liệu văn phòng chính xác, trả lời ngắn gọn theo đúng văn bản được cung cấp.".to_string(),
        user_prompt: prompt,
        document_context: context,
        mask_pii,
        custom_redact_terms: Vec::new(),
        temperature: Some(0.2),
    };
    let resp = execute_ai_chat_blocking(&cfg, &req)?;
    if json {
        return print_json(&resp);
    }
    println!("{}", resp.reply_text);
    Ok(())
}

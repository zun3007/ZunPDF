//! Phase 3 shared DTOs for digital signing, local OCR, add-on packs, Office export, and opt-in AI.

use serde::{Deserialize, Serialize};

use crate::SignatureClass;

/// Friendly cryptographic signature status verified via `underskrift` and structural inspection.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct VerifiedSignatureEntry {
    pub field_name: String,
    pub class: SignatureClass,
    pub signer_name: String,
    pub issuer_name: String,
    pub signing_time: Option<String>,
    pub algorithm: String,
    pub covers_whole_document: bool,
    pub integrity_valid: bool,
    pub is_timestamp_only: bool,
    pub is_usage_rights_only: bool,
    pub legacy_sha1_warning: bool,
    pub summary_note: String,
}

/// Document-wide digital signature verification report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignatureVerificationReport {
    pub total_signatures: usize,
    pub all_cryptographic_valid: bool,
    pub has_legacy_sha1: bool,
    pub has_tampered: bool,
    pub entries: Vec<VerifiedSignatureEntry>,
}

/// Source backend for digital certificates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CertificateSourceKind {
    Pkcs12File,
    WindowsStore,
    Pkcs11Token,
}

/// Enumerated X.509 signing certificate discovered in Windows Store or USB Token.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AvailableCertificate {
    pub source: CertificateSourceKind,
    pub id: String,
    pub common_name: String,
    pub issuer: String,
    pub valid_to: String,
    pub serial_hex: String,
    pub provider_hint: String,
    pub module_path: Option<String>,
    pub slot_id: Option<u64>,
}

/// Request payload for digitally signing a PDF with `PAdES` / CMS.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DigitalSignRequest {
    pub source: CertificateSourceKind,
    pub cert_path_or_id: String,
    pub pin_or_password: String,
    pub module_path: Option<String>,
    pub slot_id: Option<u64>,
    pub reason: String,
    pub location: String,
    pub tsa_url: Option<String>,
    pub visible_page_index: Option<u32>,
    pub visible_rect: Option<[f32; 4]>,
}

/// Result returned after signing a PDF document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DigitalSignResult {
    pub output_path: String,
    pub signer_name: String,
    pub output_size_mb: f64,
    pub has_timestamp: bool,
}

/// Local OCR execution parameters for scanned documents & large CAD sheets.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrOptions {
    pub language: String,
    pub auto_rotate: bool,
    pub deskew: bool,
    pub page_ranges: String,
    pub render_dpi: f32,
}

impl Default for OcrOptions {
    fn default() -> Self {
        Self {
            language: "vi+en".to_string(),
            auto_rotate: true,
            deskew: true,
            page_ranges: String::new(),
            render_dpi: 240.0,
        }
    }
}

/// Single recognized text block anchored in PDF bottom-left coordinates (pt).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrTextBlock {
    pub text: String,
    pub bbox_pt: [f32; 4],
    pub confidence: f32,
}

/// Per-page OCR summary & detected orientation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrPageReport {
    pub page_index: u32,
    pub needs_ocr: bool,
    pub detected_orientation_deg: u16,
    pub detected_skew_deg: f32,
    pub tile_count: usize,
    pub block_count: usize,
    pub text_preview: String,
}

/// Document-wide OCR summary after embedding `Tr 3` searchable Unicode layer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrDocumentReport {
    pub output_path: String,
    pub pages_processed: usize,
    pub pages_tiled: usize,
    pub total_blocks: usize,
    pub total_chars: usize,
    pub elapsed_ms: u64,
    pub engine_mode: String,
    pub pages: Vec<OcrPageReport>,
}

/// Optional on-demand add-on identifiers keeping core installer `<= 20 MB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AddonId {
    OcrVietnamesePack,
    InteractiveFormsV8,
}

/// Local installation state & integrity status of an optional add-on pack.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddonStatus {
    pub id: AddonId,
    pub installed: bool,
    pub size_mb: f64,
    pub install_dir: String,
    pub missing_files: Vec<String>,
    pub active_note: String,
}

/// Built-in or custom `OpenAPI` 3.x AI provider selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AiProviderKind {
    OpenAi,
    Anthropic,
    Gemini,
    DeepSeek,
    Groq,
    Ollama,
    OpenRouter,
    CustomOpenApi,
}

/// Runtime AI connection profile supplied explicitly by the user (zero hardcoded models/keys).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiProviderConfig {
    pub provider: AiProviderKind,
    pub model: String,
    pub api_key: String,
    pub base_url: Option<String>,
    pub openapi_spec_json: Option<String>,
}

/// Count of redacted items per Vietnamese PII category.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PiiCategoryCount {
    pub category: String,
    pub count: usize,
}

/// Privacy preview presented before any off-device AI network request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiPrivacyPreview {
    pub masked_text: String,
    pub total_redactions: usize,
    pub original_chars: usize,
    pub counts: Vec<PiiCategoryCount>,
}

/// Opt-in AI prompt request scoped to reviewed document text.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiChatRequest {
    pub system_prompt: String,
    pub user_prompt: String,
    pub document_context: String,
    pub mask_pii: bool,
    pub custom_redact_terms: Vec<String>,
    pub temperature: Option<f32>,
}

/// Response returned from `genai` or Custom `OpenAPI` connector.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiChatResponse {
    pub reply_text: String,
    pub model_used: String,
    pub pii_redactions_applied: usize,
    pub latency_ms: u64,
}

/// Target Office export format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OfficeExportFormat {
    Docx,
    Xlsx,
}

/// Summary returned after pure-Rust Word or Excel export.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfficeExportReport {
    pub format: OfficeExportFormat,
    pub output_path: String,
    pub page_or_sheet_count: usize,
    pub output_size_mb: f64,
}

//! Isolated single-PDF subprocess worker measuring `PDFium`, `lopdf`, and OS RSS.

use std::path::Path;
use std::time::Instant;

use pdfium_render::prelude::{PdfDocument, Pdfium};
use serde::{Deserialize, Serialize};
use sysinfo::{Pid, ProcessesToUpdate, System};
use zunpdf_core::{OracleTier, SafetyPolicy, SignatureClass, ZunResult};
use zunpdf_render_pdfium::bind_pdfium;
use zunpdf_render_pdfium::render::{
    extract_page_text, extract_toc_safe, inspect_page_metrics, open_document_path, render_page_rgba,
};
use zunpdf_struct::inspect_structure;

/// Per-sample telemetry emitted by the isolated worker and aggregated by the supervisor.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct SampleOracleResult {
    pub relative_path: String,
    pub category: String,
    pub filename: String,
    pub size_mb: f64,
    pub tier: OracleTier,
    pub pdfium_open_ok: bool,
    pub pdfium_open_ms: f64,
    pub pdfium_page_count: u32,
    pub pdfium_render_150_ok: bool,
    pub pdfium_render_150_ms: f64,
    pub pdfium_proxy_72_ms: Option<f64>,
    pub pdfium_text_chars: usize,
    pub pdfium_text_snippet: String,
    pub pdfium_toc_count: usize,
    pub union_img_coverage: f32,
    pub is_strip_sliced: bool,
    pub pdfium_error: Option<String>,
    pub struct_ok: bool,
    pub struct_ms: f64,
    pub effective_version: Option<String>,
    pub is_encrypted: bool,
    pub ocg_count: usize,
    pub attachment_count: usize,
    pub signature_classes: Vec<String>,
    pub struct_error: Option<String>,
    pub peak_rss_mb: f64,
    pub timed_out: bool,
    pub crashed: bool,
}

fn current_rss_mb(sys: Option<&mut System>) -> f64 {
    let Some(sys) = sys else {
        return 0.0;
    };
    let pid = Pid::from_u32(std::process::id());
    sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
    sys.process(pid)
        .map_or(0.0, |p| p.memory() as f64 / (1024.0 * 1024.0))
}

fn open_with_passwords<'a>(
    pdfium: &'a Pdfium,
    path: &Path,
    passwords: &[String],
) -> ZunResult<PdfDocument<'a>> {
    match open_document_path(pdfium, path, None) {
        Ok(doc) => Ok(doc),
        Err(first_err) => {
            for pw in passwords {
                if let Ok(doc) = open_document_path(pdfium, path, Some(pw)) {
                    return Ok(doc);
                }
            }
            Err(first_err)
        }
    }
}

fn format_sig_class(sig: &SignatureClass) -> String {
    match sig {
        SignatureClass::PadesCms { subfilter } => format!("PadesCms({subfilter})"),
        SignatureClass::DocTimestamp => "DocTimestamp".to_string(),
        SignatureClass::LegacyPkcs1 { subfilter } => format!("LegacyPkcs1({subfilter})"),
        SignatureClass::UsageRightsUr3 => "UsageRightsUr3".to_string(),
    }
}

fn run_pdfium_probe(
    pdfium: &Pdfium,
    path: &Path,
    passwords: &[String],
    policy: &SafetyPolicy,
    res: &mut SampleOracleResult,
) {
    let t_open = Instant::now();
    let doc = match open_with_passwords(pdfium, path, passwords) {
        Ok(d) => {
            res.pdfium_open_ok = true;
            res.pdfium_open_ms = t_open.elapsed().as_secs_f64() * 1000.0;
            d
        }
        Err(err) => {
            res.pdfium_open_ms = t_open.elapsed().as_secs_f64() * 1000.0;
            res.pdfium_error = Some(err.to_string());
            return;
        }
    };

    res.pdfium_page_count = doc.pages().len().max(0) as u32;
    res.pdfium_toc_count = extract_toc_safe(&doc, policy).len();

    if res.pdfium_page_count == 0 {
        return;
    }

    if let Ok(page) = doc.pages().get(0) {
        let metrics = inspect_page_metrics(&page, 0);
        res.union_img_coverage = metrics.union_img_coverage;
        res.is_strip_sliced = metrics.is_strip_sliced;

        if res.is_strip_sliced {
            let t_proxy = Instant::now();
            if render_page_rgba(&page, 72.0, policy).is_ok() {
                res.pdfium_proxy_72_ms = Some(t_proxy.elapsed().as_secs_f64() * 1000.0);
            }
        }

        let t_ren = Instant::now();
        match render_page_rgba(&page, 150.0, policy) {
            Ok(_) => {
                res.pdfium_render_150_ok = true;
                res.pdfium_render_150_ms = t_ren.elapsed().as_secs_f64() * 1000.0;
            }
            Err(err) => {
                res.pdfium_render_150_ms = t_ren.elapsed().as_secs_f64() * 1000.0;
                res.pdfium_error = Some(err.to_string());
            }
        }

        let text_idx = if res.filename.contains("vietnamese-lshort-vi") && res.pdfium_page_count > 4
        {
            4
        } else {
            0
        };
        if let Ok(text_pg) = doc.pages().get(text_idx)
            && let Ok(txt) = extract_page_text(&text_pg)
        {
            let trimmed = txt.trim();
            res.pdfium_text_chars = trimmed.chars().count();
            res.pdfium_text_snippet = trimmed.chars().take(80).collect();
        }
    }
}

fn run_struct_probe(path: &Path, passwords: &[String], res: &mut SampleOracleResult) {
    let pw_refs: Vec<&str> = passwords.iter().map(String::as_str).collect();
    let t0 = Instant::now();
    match inspect_structure(path, &pw_refs) {
        Ok(report) => {
            res.struct_ms = t0.elapsed().as_secs_f64() * 1000.0;
            res.struct_ok = true;
            res.effective_version = Some(report.effective_version);
            res.is_encrypted = report.encryption.is_encrypted;
            res.ocg_count = report.ocg_layers.len();
            res.attachment_count = report.attachments.len();
            res.signature_classes = report.signatures.iter().map(format_sig_class).collect();
        }
        Err(err) => {
            res.struct_ms = t0.elapsed().as_secs_f64() * 1000.0;
            res.struct_error = Some(err.to_string());
        }
    }
}

/// Run the full `PDFium` + `lopdf` probe on a single PDF inside the worker subprocess.
#[must_use]
pub fn execute_worker_one(
    path: &Path,
    relative_path: String,
    category: String,
    filename: String,
    size_mb: f64,
    tier: OracleTier,
    passwords: &[String],
) -> SampleOracleResult {
    let policy = SafetyPolicy::default();
    let mut sys = System::new().ok();
    let mut res = SampleOracleResult {
        relative_path,
        category,
        filename,
        size_mb,
        tier,
        pdfium_open_ok: false,
        pdfium_open_ms: 0.0,
        pdfium_page_count: 0,
        pdfium_render_150_ok: false,
        pdfium_render_150_ms: 0.0,
        pdfium_proxy_72_ms: None,
        pdfium_text_chars: 0,
        pdfium_text_snippet: String::new(),
        pdfium_toc_count: 0,
        union_img_coverage: 0.0,
        is_strip_sliced: false,
        pdfium_error: None,
        struct_ok: false,
        struct_ms: 0.0,
        effective_version: None,
        is_encrypted: false,
        ocg_count: 0,
        attachment_count: 0,
        signature_classes: Vec::new(),
        struct_error: None,
        peak_rss_mb: 0.0,
        timed_out: false,
        crashed: false,
    };

    if let Ok(pdfium) = bind_pdfium() {
        run_pdfium_probe(&pdfium, path, passwords, &policy, &mut res);
    } else {
        res.pdfium_error = Some("Failed to bind PDFium".to_string());
    }
    res.peak_rss_mb = res.peak_rss_mb.max(current_rss_mb(sys.as_mut()));

    run_struct_probe(path, passwords, &mut res);
    res.peak_rss_mb = res.peak_rss_mb.max(current_rss_mb(sys.as_mut()));
    res
}

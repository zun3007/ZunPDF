//! Core synchronous `PDFium` operations executed inside the dedicated actor thread.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use pdfium_render::prelude::*;
use zunpdf_core::{
    CycleGuard, PageMetrics, PageRotation, PageTransform, PdfRect, RgbaFrame, SafetyPolicy,
    TocEntry, ZunError, ZunResult, compute_union_coverage, detect_strip_slicing,
};

type PdfRectPdfium = pdfium_render::prelude::PdfRect;

fn rect_from_pdfium(r: PdfRectPdfium) -> PdfRect {
    PdfRect::new(
        r.left().value,
        r.bottom().value,
        r.right().value,
        r.top().value,
    )
}

fn rotation_from_pdfium(rot: PdfPageRenderRotation) -> PageRotation {
    match rot {
        PdfPageRenderRotation::None => PageRotation::Deg0,
        PdfPageRenderRotation::Degrees90 => PageRotation::Deg90,
        PdfPageRenderRotation::Degrees180 => PageRotation::Deg180,
        PdfPageRenderRotation::Degrees270 => PageRotation::Deg270,
    }
}

fn clamp_render_dimensions(raw_w: u32, raw_h: u32, max_tile_bytes: usize) -> (i32, i32) {
    let w = f64::from(raw_w.max(1));
    let h = f64::from(raw_h.max(1));
    let max_pixels = (max_tile_bytes / 4).max(1) as f64;
    let cur_pixels = w * h;
    if cur_pixels <= max_pixels {
        let clamped = i32::try_from(raw_w).unwrap_or(i32::MAX);
        let clamped_h = i32::try_from(raw_h).unwrap_or(i32::MAX);
        return (clamped, clamped_h);
    }
    let factor = (max_pixels / cur_pixels).sqrt();
    let clamped_w = ((w * factor).floor() as i32).max(1);
    let clamped_h = ((h * factor).floor() as i32).max(1);
    (clamped_w, clamped_h)
}

/// Open a PDF file via streaming `PDFium` path I/O (zero full-file heap copy).
pub fn open_document_path<'a>(
    pdfium: &'a Pdfium,
    path: &Path,
    password: Option<&str>,
) -> ZunResult<PdfDocument<'a>> {
    pdfium.load_pdf_from_file(path, password).map_err(|err| {
        let msg = err.to_string();
        if msg.to_ascii_lowercase().contains("password") {
            ZunError::PasswordRequired
        } else {
            ZunError::PdfOpen(format!("{}: {msg}", path.display()))
        }
    })
}

/// Inspect page dimensions, boxes, rotation, and 2D strip-slicing metrics.
pub fn inspect_page_metrics(page: &PdfPage<'_>, page_index: u32) -> PageMetrics {
    let media_box = page.boundaries().media().map_or_else(
        |_| PdfRect::new(0.0, 0.0, page.width().value, page.height().value),
        |b| rect_from_pdfium(b.bounds),
    );
    let crop_box = page
        .boundaries()
        .crop()
        .map_or(media_box, |b| rect_from_pdfium(b.bounds));
    let rotation = page
        .rotation()
        .map_or(PageRotation::Deg0, rotation_from_pdfium);

    let mut image_rects = Vec::new();
    for obj in page.objects().iter() {
        if matches!(obj.object_type(), PdfPageObjectType::Image)
            && let Ok(bounds) = obj.bounds()
        {
            image_rects.push(rect_from_pdfium(bounds.to_rect()));
        }
    }

    let union_img_coverage = compute_union_coverage(media_box, &image_rects);
    let is_strip_sliced = detect_strip_slicing(media_box, &image_rects);

    PageMetrics {
        page_index,
        media_box,
        crop_box,
        rotation,
        user_unit: 1.0,
        union_img_coverage,
        is_strip_sliced,
    }
}

/// Render a full page to true RGBA pixel buffer, clamping oversized rasters safely.
pub fn render_page_rgba(
    page: &PdfPage<'_>,
    dpi: f32,
    policy: &SafetyPolicy,
) -> ZunResult<RgbaFrame> {
    let metrics = inspect_page_metrics(page, 0);
    let tx = PageTransform::new(
        metrics.media_box,
        metrics.crop_box,
        metrics.rotation,
        metrics.user_unit,
        dpi,
    );
    let (raw_w, raw_h) = tx.viewport_size_px();
    let (target_w, target_h) = clamp_render_dimensions(raw_w, raw_h, policy.max_tile_bytes);

    let config = PdfRenderConfig::new()
        .set_target_width(target_w)
        .set_maximum_height(target_h)
        .render_form_data(true)
        .render_annotations(true)
        .use_lcd_text_rendering(true);

    let bitmap = page
        .render_with_config(&config)
        .map_err(|err| ZunError::PdfOpen(format!("Render failure: {err}")))?;
    let width = bitmap.width() as u32;
    let height = bitmap.height() as u32;
    let pixels = bitmap.as_rgba_bytes();
    Ok(RgbaFrame {
        width,
        height,
        stride: width * 4,
        pixels,
    })
}

/// Extract Unicode text from a single page.
pub fn extract_page_text(page: &PdfPage<'_>) -> ZunResult<String> {
    let text_page = page
        .text()
        .map_err(|err| ZunError::PdfOpen(format!("Text load failure: {err}")))?;
    Ok(text_page.all())
}

fn bookmark_hash(bookmark: &PdfBookmark<'_>) -> u64 {
    let mut hasher = DefaultHasher::new();
    bookmark.hash(&mut hasher);
    hasher.finish()
}

fn walk_bookmark_branch(
    bookmark: &PdfBookmark<'_>,
    level: u16,
    max_entries: usize,
    guard: &mut CycleGuard<u64>,
    entries: &mut Vec<TocEntry>,
) {
    if entries.len() >= max_entries {
        return;
    }
    let key = bookmark_hash(bookmark);
    if guard.enter(key).is_err() {
        return;
    }
    let title = bookmark.title().unwrap_or_default();
    let page_index = bookmark
        .destination()
        .and_then(|d| d.page_index().ok())
        .map(|idx| idx.max(0) as u32);
    entries.push(TocEntry {
        title,
        level,
        page_index,
    });
    for child in bookmark.iter_direct_children() {
        walk_bookmark_branch(&child, level + 1, max_entries, guard, entries);
        if entries.len() >= max_entries {
            break;
        }
    }
    guard.leave(&key);
}

/// Safely extract bookmarks with cycle & node-count protection (`circular-toc.pdf`).
#[must_use]
pub fn extract_toc_safe(doc: &PdfDocument<'_>, policy: &SafetyPolicy) -> Vec<TocEntry> {
    let mut entries = Vec::new();
    let mut guard = CycleGuard::new(policy.max_recursion_depth, "pdfium_toc");
    let max_entries = usize::from(policy.max_recursion_depth).saturating_mul(160);

    if let Some(root) = doc.bookmarks().root() {
        walk_bookmark_branch(&root, 0, max_entries, &mut guard, &mut entries);
        for sibling in root.iter_siblings() {
            walk_bookmark_branch(&sibling, 0, max_entries, &mut guard, &mut entries);
            if entries.len() >= max_entries {
                break;
            }
        }
    }
    entries
}

/// Losslessly merge multiple PDF documents via `PDFium` `FPDF_ImportPages`.
pub fn merge_pdfs_native(pdfium: &Pdfium, inputs: &[PathBuf], output: &Path) -> ZunResult<()> {
    if inputs.is_empty() {
        return Err(ZunError::InvalidArgument(
            "At least one input PDF is required for merge".to_string(),
        ));
    }
    let mut dest = pdfium
        .create_new_pdf()
        .map_err(|err| ZunError::PdfOpen(format!("create_new_pdf failed: {err}")))?;

    for path in inputs {
        let src = open_document_path(pdfium, path, None)?;
        let count = src.pages().len();
        if count > 0 {
            let range = format!("1-{count}");
            let dest_index = dest.pages().len();
            dest.pages_mut()
                .copy_pages_from_document(&src, &range, dest_index)
                .map_err(|err| {
                    ZunError::PdfOpen(format!(
                        "FPDF_ImportPages failed for {}: {err}",
                        path.display()
                    ))
                })?;
        }
    }

    dest.save_to_file(output)
        .map_err(|err| ZunError::PdfOpen(format!("save_to_file failed: {err}")))
}

/// RAII cleanup guard removing temporary sibling output files unless disarmed after rename.
pub(crate) struct TempFileGuard(Option<PathBuf>);

impl TempFileGuard {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self(Some(path))
    }

    pub(crate) fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Re-encrypt PDF bytes with AES-256 when the source document required an open password
/// OR was owner-locked (`is_encrypted == true`).
pub(crate) fn maybe_reencrypt_bytes(bytes: Vec<u8>, password: Option<&str>) -> ZunResult<Vec<u8>> {
    let Some(pw) = password.filter(|s| !s.is_empty()) else {
        return Ok(bytes);
    };
    let opts = zunpdf_core::ProtectOptions {
        user_password: pw.to_string(),
        owner_password: pw.to_string(),
        allow_print: true,
        allow_copy: true,
        allow_modify: true,
    };
    zunpdf_struct::encrypt_pdf_bytes_aes256(&bytes, &opts)
}

/// Inspect `input_path` so even owner-password-only encrypted PDFs keep AES-256 protection on save.
pub(crate) fn maybe_reencrypt_source(
    bytes: Vec<u8>,
    input_path: &Path,
    password: Option<&str>,
) -> ZunResult<Vec<u8>> {
    if password.is_some_and(|s| !s.is_empty()) {
        return maybe_reencrypt_bytes(bytes, password);
    }
    let owner_locked =
        zunpdf_struct::inspect_structure(input_path, &[]).is_ok_and(|s| s.encryption.is_encrypted);
    if !owner_locked {
        return Ok(bytes);
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos());
    let opts = zunpdf_core::ProtectOptions {
        user_password: String::new(),
        owner_password: format!("ZunOwnerLock_{nanos}_{}", std::process::id()),
        allow_print: true,
        allow_copy: true,
        allow_modify: false,
    };
    zunpdf_struct::encrypt_pdf_bytes_aes256(&bytes, &opts)
}

/// Build a collision-resistant sibling `.zunpdf.tmp` path for atomic file writes.
pub(crate) fn temp_output_path(output: &Path) -> PathBuf {
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let name = output
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("output.pdf");
    output.with_file_name(format!(".{name}.{pid}.{nanos}.zunpdf.tmp"))
}

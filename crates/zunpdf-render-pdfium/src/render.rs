//! Core synchronous `PDFium` operations executed inside the dedicated actor thread.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use pdfium_render::prelude::*;
use zunpdf_core::{
    CycleGuard, PageMetrics, PageRotation, PageTransform, PdfRect, Point2D, PxRect, RgbaFrame,
    SafetyPolicy, TocEntry, ZunError, ZunResult, atomic_replace_file, compute_union_coverage,
    detect_strip_slicing, next_temp_seq,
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

/// Inspect lightweight page geometry (`MediaBox`, `CropBox`, `Rotate`, `UserUnit`) without scanning page objects.
#[must_use]
pub fn inspect_page_geometry(page: &PdfPage<'_>, page_index: u32) -> PageMetrics {
    let rotation = page
        .rotation()
        .map_or(PageRotation::Deg0, rotation_from_pdfium);
    let media_box = page.boundaries().media().map_or_else(
        |_| {
            let (pw, ph) = (page.width().value, page.height().value);
            match rotation {
                PageRotation::Deg90 | PageRotation::Deg270 => PdfRect::new(0.0, 0.0, ph, pw),
                PageRotation::Deg0 | PageRotation::Deg180 => PdfRect::new(0.0, 0.0, pw, ph),
            }
        },
        |b| rect_from_pdfium(b.bounds),
    );
    let crop_box = page
        .boundaries()
        .crop()
        .map_or(media_box, |b| rect_from_pdfium(b.bounds));
    let visible = media_box.intersect(crop_box).unwrap_or(media_box);
    let (vis_w, vis_h) = match rotation {
        PageRotation::Deg90 | PageRotation::Deg270 => (visible.height(), visible.width()),
        PageRotation::Deg0 | PageRotation::Deg180 => (visible.width(), visible.height()),
    };
    let page_w = page.width().value;
    let page_h = page.height().value;
    let user_unit = if vis_w > 0.5
        && vis_h > 0.5
        && page_w.is_finite()
        && page_h.is_finite()
        && page_w > 0.5
        && page_h > 0.5
    {
        let rw = page_w / vis_w;
        let rh = page_h / vis_h;
        if rw.is_finite()
            && rh.is_finite()
            && (rw - rh).abs() <= 0.05 * rw.max(1.0)
            && (rw - 1.0).abs() > 0.01
        {
            rw.clamp(0.01, 75_000.0)
        } else {
            1.0
        }
    } else {
        1.0
    };

    PageMetrics {
        page_index,
        media_box,
        crop_box,
        rotation,
        user_unit,
        union_img_coverage: 0.0,
        is_strip_sliced: false,
    }
}

/// Inspect page dimensions, boxes, rotation, and 2D strip-slicing metrics.
#[must_use]
pub fn inspect_page_metrics(page: &PdfPage<'_>, page_index: u32) -> PageMetrics {
    let mut metrics = inspect_page_geometry(page, page_index);
    let mut image_rects = Vec::new();
    for obj in page.objects().iter() {
        if matches!(obj.object_type(), PdfPageObjectType::Image)
            && let Ok(bounds) = obj.bounds()
        {
            image_rects.push(rect_from_pdfium(bounds.to_rect()));
        }
    }
    let visible = metrics
        .media_box
        .intersect(metrics.crop_box)
        .unwrap_or(metrics.media_box);
    metrics.union_img_coverage = compute_union_coverage(visible, &image_rects);
    metrics.is_strip_sliced = detect_strip_slicing(visible, &image_rects);
    metrics
}

/// Build the canonical `PageTransform` honoring `MediaBox ∩ CropBox` offset, rotation, and `UserUnit`.
#[must_use]
pub fn page_transform(page: &PdfPage<'_>, dpi: f32) -> PageTransform {
    let metrics = inspect_page_geometry(page, 0);
    PageTransform::new(
        metrics.media_box,
        metrics.crop_box,
        metrics.rotation,
        metrics.user_unit,
        dpi,
    )
}

/// Build a `PageTransform` calibrated to actual rendered pixel dimensions `(rendered_w, rendered_h)`.
#[must_use]
pub fn rendered_page_transform(
    page: &PdfPage<'_>,
    rendered_w: u32,
    rendered_h: u32,
    requested_dpi: f32,
) -> PageTransform {
    let mut tx = page_transform(page, requested_dpi);
    let (raw_w, raw_h) = tx.viewport_size_px();
    if raw_w > 0 && raw_h > 0 && (rendered_w != raw_w || rendered_h != raw_h) {
        let sx = rendered_w as f32 / raw_w as f32;
        let sy = rendered_h as f32 / raw_h as f32;
        tx.dpi = (tx.dpi * sx.min(sy)).max(1.0);
    }
    tx
}

/// Convert rendered pixel rectangle back into PDF user-space points (handling `CropBox != MediaBox` & rotation).
#[must_use]
pub fn px_rect_to_pdf_rect(tx: PageTransform, px: PxRect) -> PdfRect {
    let p0 = tx.px_to_pdf_point(Point2D {
        x: px.left,
        y: px.top,
    });
    let p1 = tx.px_to_pdf_point(Point2D {
        x: px.right,
        y: px.bottom,
    });
    PdfRect::new(p0.x, p0.y, p1.x, p1.y)
}

/// Convert a PDF user-space rectangle into rendered pixel coordinates (handling `CropBox != MediaBox` & rotation).
#[must_use]
pub fn pdf_rect_to_px_rect(tx: PageTransform, rect: PdfRect) -> PxRect {
    tx.pdf_rect_to_px(rect)
}

/// Render a full page to true RGBA pixel buffer with configurable `lcd_text`, clamping oversized rasters safely.
pub fn render_page_rgba_options(
    page: &PdfPage<'_>,
    dpi: f32,
    policy: &SafetyPolicy,
    lcd_text: bool,
) -> ZunResult<RgbaFrame> {
    let safe_dpi = if dpi.is_finite() { dpi } else { 144.0 };
    let metrics = inspect_page_geometry(page, 0);
    let tx = PageTransform::new(
        metrics.media_box,
        metrics.crop_box,
        metrics.rotation,
        metrics.user_unit,
        safe_dpi,
    );
    let (raw_w, raw_h) = tx.viewport_size_px();
    let (target_w, target_h) = clamp_render_dimensions(raw_w, raw_h, policy.max_tile_bytes);

    let config = PdfRenderConfig::new()
        .set_fixed_size(target_w, target_h)
        .render_form_data(true)
        .render_annotations(true)
        .use_lcd_text_rendering(lcd_text);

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

/// Render a full page to true RGBA pixel buffer, clamping oversized rasters safely.
pub fn render_page_rgba(
    page: &PdfPage<'_>,
    dpi: f32,
    policy: &SafetyPolicy,
) -> ZunResult<RgbaFrame> {
    render_page_rgba_options(page, dpi, policy, true)
}

/// Render a cropped sub-region of a page at full target DPI without downscaling oversized sheets.
pub fn render_page_region_rgba(
    page: &PdfPage<'_>,
    full_w: u32,
    full_h: u32,
    tile_x: u32,
    tile_y: u32,
    tile_w: u32,
    tile_h: u32,
) -> ZunResult<RgbaFrame> {
    let tw = i32::try_from(tile_w.max(1))
        .map_err(|_| ZunError::InvalidArgument("Tile width overflow".into()))?;
    let th = i32::try_from(tile_h.max(1))
        .map_err(|_| ZunError::InvalidArgument("Tile height overflow".into()))?;
    let fw = i32::try_from(full_w.max(1))
        .map_err(|_| ZunError::InvalidArgument("Full page width overflow".into()))?;
    let fh = i32::try_from(full_h.max(1))
        .map_err(|_| ZunError::InvalidArgument("Full page height overflow".into()))?;
    let ox = i32::try_from(tile_x).unwrap_or(i32::MAX);
    let oy = i32::try_from(tile_y).unwrap_or(i32::MAX);
    let max_tile_bytes = SafetyPolicy::default().max_tile_bytes;
    let tile_bytes = (tw as usize).saturating_mul(th as usize).saturating_mul(4);
    if tile_bytes > max_tile_bytes {
        return Err(ZunError::LimitExceeded(format!(
            "Tile bitmap size ({tile_bytes} bytes) exceeds max_tile_bytes ({max_tile_bytes})"
        )));
    }

    let mut bitmap = PdfBitmap::empty(tw, th, PdfBitmapFormat::BGRA)
        .map_err(|err| ZunError::PdfOpen(format!("Tile bitmap alloc failed: {err}")))?;
    let config = PdfRenderConfig::new()
        .set_fixed_size(fw, fh)
        .set_origin(-ox, -oy)
        .set_clear_color(PdfColor::WHITE)
        .render_annotations(true)
        .render_form_data(true)
        .use_lcd_text_rendering(false);
    page.render_into_bitmap_with_config(&mut bitmap, &config)
        .map_err(|err| ZunError::PdfOpen(format!("Tile render failed: {err}")))?;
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

    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = temp_output_path(output);
    let mut guard = TempFileGuard::new(tmp.clone());
    dest.save_to_file(&tmp)
        .map_err(|err| ZunError::PdfOpen(format!("save_to_file failed: {err}")))?;
    drop(dest);
    atomic_replace_file(&tmp, output)?;
    guard.disarm();
    Ok(())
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
///
/// When `password` is empty/absent on an encrypted source (owner-locked PDF with an empty user
/// password), re-encryption assigns a fresh random owner password and intentionally enforces
/// `allow_print = true`, `allow_copy = true`, and `allow_modify = false`, because the original
/// owner password and permission bits cannot be recovered from the PDF encryption dictionary.
pub(crate) fn encrypt_owner_locked_bytes(bytes: &[u8]) -> ZunResult<Vec<u8>> {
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
    zunpdf_struct::encrypt_pdf_bytes_aes256(bytes, &opts)
}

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
    encrypt_owner_locked_bytes(&bytes)
}

/// Build a collision-resistant sibling `.zunpdf.tmp` path for atomic file writes.
pub(crate) fn temp_output_path(output: &Path) -> PathBuf {
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let seq = next_temp_seq();
    let name = output
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("output.pdf");
    output.with_file_name(format!(".{name}.{pid}.{nanos}.{seq}.zunpdf.tmp"))
}

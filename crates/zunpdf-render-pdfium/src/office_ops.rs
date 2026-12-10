//! Office document mutators: page organizer, images-to-PDF, white-bg cutout stamps,
//! Vietnamese-safe watermarks/page numbering, and visual/text document comparison.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use image::{DynamicImage, GenericImageView, RgbaImage};
use pdfium_render::prelude::*;
use zunpdf_core::{
    CompareReport, PageDiffSummary, PageNumberOptions, PageNumberPosition, PageOpSpec,
    PageTransform, PdfRect, Point2D, PrintPageSubset, RgbaFrame, SafetyPolicy, StampPlacement,
    WatermarkOptions, ZunError, ZunResult, atomic_replace_file, parse_page_ranges,
};

use crate::render::{
    TempFileGuard, extract_page_text, inspect_page_metrics, maybe_reencrypt_source,
    open_document_path, render_page_rgba, temp_output_path,
};

type PdfiumColor = pdfium_render::prelude::PdfColor;

fn combine_rotation(cur: PdfPageRenderRotation, delta_deg: u16) -> PdfPageRenderRotation {
    let base = match cur {
        PdfPageRenderRotation::None => 0_u32,
        PdfPageRenderRotation::Degrees90 => 90,
        PdfPageRenderRotation::Degrees180 => 180,
        PdfPageRenderRotation::Degrees270 => 270,
    };
    match (base + u32::from(delta_deg)) % 360 {
        90 => PdfPageRenderRotation::Degrees90,
        180 => PdfPageRenderRotation::Degrees180,
        270 => PdfPageRenderRotation::Degrees270,
        _ => PdfPageRenderRotation::None,
    }
}

fn ensure_parent_dir(path: &Path) -> ZunResult<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    Ok(())
}

pub(crate) fn write_bytes_atomic(bytes: &[u8], output: &Path) -> ZunResult<()> {
    ensure_parent_dir(output)?;
    let tmp = temp_output_path(output);
    let mut guard = TempFileGuard::new(tmp.clone());
    std::fs::write(&tmp, bytes)?;
    atomic_replace_file(&tmp, output)?;
    guard.disarm();
    Ok(())
}

fn place_centered_and_rotated(
    obj: &mut PdfPageObject<'_>,
    rot_ccw_deg: f32,
    anchor: Point2D,
) -> ZunResult<()> {
    if let Ok(bounds) = obj.bounds() {
        let cx = f32::midpoint(bounds.left().value, bounds.right().value);
        let cy = f32::midpoint(bounds.bottom().value, bounds.top().value);
        obj.translate(PdfPoints::new(-cx), PdfPoints::new(-cy))
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
    }
    if rot_ccw_deg.abs() > 0.1 {
        obj.rotate_counter_clockwise_degrees(rot_ccw_deg)
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
    }
    obj.translate(PdfPoints::new(anchor.x), PdfPoints::new(anchor.y))
        .map_err(|err| ZunError::PdfOpen(err.to_string()))
}

pub(crate) fn open_mutable_doc<'a>(
    pdfium: &'a Pdfium,
    input: &Path,
    password: Option<&str>,
) -> ZunResult<PdfDocument<'a>> {
    if password.is_none_or(str::is_empty) {
        return open_document_path(pdfium, input, password);
    }
    let src = open_document_path(pdfium, input, password)?;
    let mut dest = pdfium
        .create_new_pdf()
        .map_err(|err| ZunError::PdfOpen(format!("create_new_pdf failed: {err}")))?;
    let count = src.pages().len().max(0);
    if count > 0 {
        let range = format!("1-{count}");
        dest.pages_mut()
            .copy_pages_from_document(&src, &range, 0)
            .map_err(|err| ZunError::PdfOpen(format!("Copy encrypted pages failed: {err}")))?;
    }
    Ok(dest)
}

/// Reorder, rotate, delete, or insert pages from `base_input` and optional external PDFs.
pub fn organize_pages(
    pdfium: &Pdfium,
    base_input: &Path,
    password: Option<&str>,
    ops: &[PageOpSpec],
    output: &Path,
) -> ZunResult<u32> {
    if ops.is_empty() {
        return Err(ZunError::InvalidArgument(
            "Cannot save document with zero remaining pages".to_string(),
        ));
    }

    let base_doc = open_document_path(pdfium, base_input, password)?;
    let mut ext_docs: HashMap<String, PdfDocument<'_>> = HashMap::new();
    for op in ops {
        if let Some(src_path) = &op.source_path
            && !ext_docs.contains_key(src_path)
        {
            let ext = open_document_path(pdfium, Path::new(src_path), None)?;
            ext_docs.insert(src_path.clone(), ext);
        }
    }

    let mut dest = pdfium
        .create_new_pdf()
        .map_err(|err| ZunError::PdfOpen(format!("create_new_pdf failed: {err}")))?;

    for op in ops {
        let src_doc = match &op.source_path {
            Some(path) => ext_docs
                .get(path)
                .ok_or_else(|| ZunError::InvalidArgument(format!("Missing source {path}")))?,
            None => &base_doc,
        };
        let src_idx = i32::try_from(op.source_page_index).map_err(|_| {
            ZunError::InvalidArgument(format!("Page index overflow: {}", op.source_page_index))
        })?;
        let target_idx = dest.pages().len();
        dest.pages_mut()
            .copy_page_from_document(src_doc, src_idx, target_idx)
            .map_err(|err| ZunError::PdfOpen(format!("Copy page failed: {err}")))?;

        if op.rotate_delta % 360 != 0 {
            let mut page = dest
                .pages()
                .get(target_idx)
                .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
            let current_rot = page.rotation().unwrap_or(PdfPageRenderRotation::None);
            page.set_rotation(combine_rotation(current_rot, op.rotate_delta));
        }
    }

    let count = dest.pages().len().max(0) as u32;
    let bytes = dest
        .save_to_bytes()
        .map_err(|err| ZunError::PdfOpen(format!("save_to_bytes failed: {err}")))?;
    drop(dest);
    drop(ext_docs);
    drop(base_doc);
    let final_bytes = maybe_reencrypt_source(bytes, base_input, password)?;
    write_bytes_atomic(&final_bytes, output)?;
    Ok(count)
}

/// Convert one or more raster images (`PNG`/`JPG`/`BMP`/`WEBP`) into a crisp multi-page PDF.
pub fn images_to_pdf(pdfium: &Pdfium, image_paths: &[PathBuf], output: &Path) -> ZunResult<u32> {
    if image_paths.is_empty() {
        return Err(ZunError::InvalidArgument(
            "At least one image file is required".to_string(),
        ));
    }
    let mut dest = pdfium
        .create_new_pdf()
        .map_err(|err| ZunError::PdfOpen(format!("create_new_pdf failed: {err}")))?;

    for img_path in image_paths {
        let dyn_img = image::open(img_path).map_err(|err| {
            ZunError::InvalidArgument(format!("Image decode failed {}: {err}", img_path.display()))
        })?;
        let (pixel_w, pixel_h) = dyn_img.dimensions();
        if pixel_w == 0 || pixel_h == 0 {
            continue;
        }
        let max_page_w = 595.0_f32;
        let raw_h = max_page_w * (pixel_h as f32 / pixel_w as f32);
        let (page_w, page_h) = if raw_h > 1191.0 {
            let scale = 1191.0 / raw_h;
            ((max_page_w * scale).max(144.0), 1191.0)
        } else if raw_h < 144.0 {
            (max_page_w, 144.0)
        } else {
            (max_page_w, raw_h)
        };
        let mut page = dest
            .pages_mut()
            .create_page_at_end(PdfPagePaperSize::Custom(
                PdfPoints::new(page_w),
                PdfPoints::new(page_h),
            ))
            .map_err(|err| ZunError::PdfOpen(format!("create_page_at_end failed: {err}")))?;

        let img_obj = PdfPageImageObject::new_with_size(
            &dest,
            &dyn_img,
            PdfPoints::new(page_w),
            PdfPoints::new(page_h),
        )
        .map_err(|err| ZunError::PdfOpen(format!("Image object creation failed: {err}")))?;
        page.objects_mut()
            .add_image_object(img_obj)
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        page.regenerate_content()
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
    }

    let count = dest.pages().len().max(0) as u32;
    let bytes = dest
        .save_to_bytes()
        .map_err(|err| ZunError::PdfOpen(format!("save_to_bytes failed: {err}")))?;
    drop(dest);
    write_bytes_atomic(&bytes, output)?;
    Ok(count)
}

/// Remove paper-white background while keeping saturated red seals and dark blue/black ink crisp.
#[must_use]
pub fn remove_white_background(img: &RgbaImage, threshold: u8, opacity: f32) -> RgbaImage {
    let mut out = img.clone();
    let alpha_scale = opacity.clamp(0.05, 1.0);
    let thr = i16::from(threshold.clamp(120, 254));
    let soft_band = (thr - 28).max(80);

    for px in out.pixels_mut() {
        let [r, g, b, a] = px.0;
        if a == 0 {
            continue;
        }
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let chroma = i16::from(max_c - min_c);
        let luma =
            ((299_i32 * i32::from(r) + 587 * i32::from(g) + 114 * i32::from(b)) / 1000) as i16;

        let next_a = if chroma < 28 && luma >= thr {
            0.0_f32
        } else if chroma < 28 && luma > soft_band {
            let ratio = f32::from(thr - luma) / f32::from((thr - soft_band).max(1));
            f32::from(a) * ratio.clamp(0.0, 1.0)
        } else {
            f32::from(a)
        };
        px.0[3] = (next_a * alpha_scale).round().clamp(0.0, 255.0) as u8;
    }
    out
}

/// Place a visual signature or red seal image onto a target page rect (with optional white-bg cutout).
pub fn apply_stamp_image(
    pdfium: &Pdfium,
    input: &Path,
    password: Option<&str>,
    stamp_bytes: &[u8],
    placement: &StampPlacement,
    output: &Path,
) -> ZunResult<()> {
    let loaded = image::load_from_memory(stamp_bytes)
        .map_err(|err| ZunError::InvalidArgument(format!("Stamp image decode failed: {err}")))?;
    let mut rgba = loaded.to_rgba8();
    if placement.remove_white_bg {
        rgba = remove_white_background(&rgba, placement.white_threshold, placement.opacity);
    } else if (placement.opacity - 1.0).abs() > 0.01 {
        let alpha_scale = placement.opacity.clamp(0.05, 1.0);
        for px in rgba.pixels_mut() {
            px.0[3] = (f32::from(px.0[3]) * alpha_scale).round().clamp(0.0, 255.0) as u8;
        }
    }
    let clean_dyn = DynamicImage::ImageRgba8(rgba);

    let doc = open_mutable_doc(pdfium, input, password)?;
    let idx_i32 = i32::try_from(placement.page_index).map_err(|_| {
        ZunError::InvalidArgument(format!("Page index overflow: {}", placement.page_index))
    })?;
    let norm = PdfRect::new(
        placement.rect.left,
        placement.rect.bottom,
        placement.rect.right,
        placement.rect.top,
    );
    let w = norm.width().max(8.0);
    let h = norm.height().max(8.0);

    let img_obj =
        PdfPageImageObject::new_with_size(&doc, &clean_dyn, PdfPoints::new(w), PdfPoints::new(h))
            .map_err(|err| ZunError::PdfOpen(format!("Create stamp object failed: {err}")))?;
    {
        let mut page = doc
            .pages()
            .get(idx_i32)
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        let metrics = inspect_page_metrics(&page, placement.page_index);
        let rot_deg = metrics.rotation.as_degrees() as f32;
        let anchor = Point2D {
            x: f32::midpoint(norm.left, norm.right),
            y: f32::midpoint(norm.bottom, norm.top),
        };
        let mut placed = page
            .objects_mut()
            .add_image_object(img_obj)
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        place_centered_and_rotated(&mut placed, rot_deg, anchor)?;
        page.regenerate_content()
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
    }

    let bytes = doc
        .save_to_bytes()
        .map_err(|err| ZunError::PdfOpen(format!("save_to_bytes failed: {err}")))?;
    drop(doc);
    let final_bytes = maybe_reencrypt_source(bytes, input, password)?;
    write_bytes_atomic(&final_bytes, output)
}

pub(crate) fn load_vietnamese_or_default_font(doc: &mut PdfDocument<'_>) -> PdfFontToken {
    for env_key in ["WINDIR", "SYSTEMROOT"] {
        if let Some(root) = std::env::var_os(env_key) {
            for rel in ["Fonts/segoeui.ttf", "Fonts/arial.ttf", "Fonts/tahoma.ttf"] {
                let candidate = PathBuf::from(&root).join(rel);
                if candidate.is_file()
                    && let Ok(token) = doc.fonts_mut().load_true_type_from_file(&candidate, true)
                {
                    return token;
                }
            }
        }
    }
    for unix_path in [
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/Library/Fonts/Arial Unicode.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
    ] {
        let candidate = Path::new(unix_path);
        if candidate.is_file()
            && let Ok(token) = doc.fonts_mut().load_true_type_from_file(candidate, true)
        {
            return token;
        }
    }
    doc.fonts_mut().helvetica_bold()
}

/// Stamp centered diagonal/straight translucent watermark text across selected pages.
pub fn apply_watermark(
    pdfium: &Pdfium,
    input: &Path,
    password: Option<&str>,
    options: &WatermarkOptions,
    output: &Path,
) -> ZunResult<u32> {
    if options.text.trim().is_empty() {
        return Err(ZunError::InvalidArgument(
            "Watermark text must not be empty".to_string(),
        ));
    }
    let mut doc = open_mutable_doc(pdfium, input, password)?;
    let total = doc.pages().len().max(0) as u32;
    let selected = parse_page_ranges(&options.page_ranges, total, PrintPageSubset::All)?;
    let font = load_vietnamese_or_default_font(&mut doc);
    let alpha = (options.opacity.clamp(0.05, 1.0) * 255.0).round() as u8;
    let color = PdfiumColor::new(
        options.color_rgb[0],
        options.color_rgb[1],
        options.color_rgb[2],
        alpha,
    );

    let mut applied = 0_u32;
    for page_idx in selected {
        let idx_i32 = i32::try_from(page_idx).unwrap_or(i32::MAX);
        let mut page = doc
            .pages()
            .get(idx_i32)
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        let metrics = inspect_page_metrics(&page, page_idx);
        let vis = metrics
            .media_box
            .intersect(metrics.crop_box)
            .unwrap_or(metrics.media_box);
        let anchor = Point2D {
            x: f32::midpoint(vis.left, vis.right),
            y: f32::midpoint(vis.bottom, vis.top),
        };
        let total_rot = options.angle_deg + (metrics.rotation.as_degrees() as f32);
        let mut obj = page
            .objects_mut()
            .create_text_object(
                PdfPoints::ZERO,
                PdfPoints::ZERO,
                &options.text,
                font,
                PdfPoints::new(options.font_size.clamp(12.0, 144.0)),
            )
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        let _ = obj.set_fill_color(color);
        place_centered_and_rotated(&mut obj, total_rot, anchor)?;
        page.regenerate_content()
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        applied += 1;
    }

    let bytes = doc
        .save_to_bytes()
        .map_err(|err| ZunError::PdfOpen(format!("save_to_bytes failed: {err}")))?;
    drop(doc);
    let final_bytes = maybe_reencrypt_source(bytes, input, password)?;
    write_bytes_atomic(&final_bytes, output)?;
    Ok(applied)
}

/// Stamp sequential Bates / page numbers onto selected pages.
pub fn apply_page_numbers(
    pdfium: &Pdfium,
    input: &Path,
    password: Option<&str>,
    options: &PageNumberOptions,
    output: &Path,
) -> ZunResult<u32> {
    let mut doc = open_mutable_doc(pdfium, input, password)?;
    let total = doc.pages().len().max(0) as u32;
    let selected = parse_page_ranges(&options.page_ranges, total, PrintPageSubset::All)?;
    let font = load_vietnamese_or_default_font(&mut doc);
    let pad = usize::from(options.pad_digits.clamp(1, 8));
    let font_size = options.font_size.clamp(7.0, 36.0);

    let mut applied = 0_u32;
    for (seq_idx, page_idx) in selected.iter().enumerate() {
        let num = options.start_number.saturating_add(seq_idx as u32);
        let label = format!("{}{num:0pad$}", options.prefix);
        let idx_i32 = i32::try_from(*page_idx).unwrap_or(i32::MAX);
        let mut page = doc
            .pages()
            .get(idx_i32)
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        let metrics = inspect_page_metrics(&page, *page_idx);
        let tx = PageTransform::new(
            metrics.media_box,
            metrics.crop_box,
            metrics.rotation,
            metrics.user_unit,
            72.0,
        );
        let (vis_w, vis_h) = tx.viewport_size_px();
        let vw = vis_w.max(1) as f32;
        let vh = vis_h.max(1) as f32;
        let rot_deg = metrics.rotation.as_degrees() as f32;
        let est_w = (label.chars().count() as f32) * font_size * 0.52;
        let mut obj = page
            .objects_mut()
            .create_text_object(
                PdfPoints::ZERO,
                PdfPoints::ZERO,
                label,
                font,
                PdfPoints::new(font_size),
            )
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        let _ = obj.set_fill_color(PdfiumColor::new(51, 65, 85, 255));
        let (bw, bh) = obj.bounds().map_or((est_w, font_size), |b| {
            (b.width().value.max(4.0), b.height().value.max(4.0))
        });
        let (vx, vy) = match options.position {
            PageNumberPosition::BottomCenter => (vw * 0.5, (vh - 18.0 - bh * 0.5).clamp(10.0, vh)),
            PageNumberPosition::BottomRight => (
                (vw - 24.0 - bw * 0.5).clamp(10.0, vw),
                (vh - 18.0 - bh * 0.5).clamp(10.0, vh),
            ),
            PageNumberPosition::TopRight => (
                (vw - 24.0 - bw * 0.5).clamp(10.0, vw),
                (18.0 + bh * 0.5).clamp(10.0, vh),
            ),
        };
        let anchor = tx.px_to_pdf_point(Point2D { x: vx, y: vy });
        place_centered_and_rotated(&mut obj, rot_deg, anchor)?;
        page.regenerate_content()
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        applied += 1;
    }

    let bytes = doc
        .save_to_bytes()
        .map_err(|err| ZunError::PdfOpen(format!("save_to_bytes failed: {err}")))?;
    drop(doc);
    let final_bytes = maybe_reencrypt_source(bytes, input, password)?;
    write_bytes_atomic(&final_bytes, output)?;
    Ok(applied)
}

fn diff_text_lines(left: &str, right: &str) -> (Vec<String>, Vec<String>) {
    let mut left_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut right_counts: BTreeMap<String, usize> = BTreeMap::new();
    for line in left.lines().map(str::trim).filter(|l| !l.is_empty()) {
        *left_counts.entry(line.to_string()).or_insert(0) += 1;
    }
    for line in right.lines().map(str::trim).filter(|l| !l.is_empty()) {
        *right_counts.entry(line.to_string()).or_insert(0) += 1;
    }
    let mut added = Vec::new();
    let mut removed = Vec::new();
    for (line, &rc) in &right_counts {
        let lc = left_counts.get(line).copied().unwrap_or(0);
        if rc > lc && added.len() < 12 {
            added.push(line.clone());
        }
    }
    for (line, &lc) in &left_counts {
        let rc = right_counts.get(line).copied().unwrap_or(0);
        if lc > rc && removed.len() < 12 {
            removed.push(line.clone());
        }
    }
    (added, removed)
}

fn build_visual_diff_frame(
    left: Option<&RgbaFrame>,
    right: Option<&RgbaFrame>,
) -> (RgbaFrame, f32) {
    let w = left
        .map_or(0, |f| f.width)
        .max(right.map_or(0, |f| f.width))
        .max(1);
    let h = left
        .map_or(0, |f| f.height)
        .max(right.map_or(0, |f| f.height))
        .max(1);
    let mut pixels = vec![255_u8; (w as usize) * (h as usize) * 4];
    let mut diff_count = 0_u64;
    let total = u64::from(w) * u64::from(h);

    for y in 0..h {
        for x in 0..w {
            let lpx = sample_or_white(left, x, y);
            let rpx = sample_or_white(right, x, y);
            let delta = (i16::from(lpx[0]) - i16::from(rpx[0])).abs()
                + (i16::from(lpx[1]) - i16::from(rpx[1])).abs()
                + (i16::from(lpx[2]) - i16::from(rpx[2])).abs();
            let off = ((y as usize) * (w as usize) + (x as usize)) * 4;
            if delta > 45 {
                diff_count += 1;
                pixels[off] = 204;
                pixels[off + 1] = 48;
                pixels[off + 2] = 36;
                pixels[off + 3] = 255;
            } else {
                // Dim matched base lines softly so red diffs pop unmistakably.
                let gray = ((u16::from(rpx[0]) + u16::from(rpx[1]) + u16::from(rpx[2])) / 3) as u8;
                let soft = 170 + (gray / 3);
                pixels[off] = soft;
                pixels[off + 1] = soft;
                pixels[off + 2] = soft;
                pixels[off + 3] = 255;
            }
        }
    }
    let pct = if total > 0 {
        (diff_count as f32 / total as f32) * 100.0
    } else {
        0.0
    };
    (
        RgbaFrame {
            width: w,
            height: h,
            stride: w * 4,
            pixels,
        },
        pct,
    )
}

fn sample_or_white(frame: Option<&RgbaFrame>, x: u32, y: u32) -> [u8; 3] {
    let Some(f) = frame else {
        return [255, 255, 255];
    };
    if x >= f.width || y >= f.height {
        return [255, 255, 255];
    }
    let off = ((y as usize) * (f.width as usize) + (x as usize)) * 4;
    [f.pixels[off], f.pixels[off + 1], f.pixels[off + 2]]
}

fn compare_page_pair(
    left_doc: &PdfDocument<'_>,
    right_doc: &PdfDocument<'_>,
    idx: u32,
    dpi: f32,
    policy: &SafetyPolicy,
) -> (PageDiffSummary, RgbaFrame) {
    let left_pages = left_doc.pages().len().max(0) as u32;
    let right_pages = right_doc.pages().len().max(0) as u32;
    let lp = (idx < left_pages)
        .then(|| {
            left_doc
                .pages()
                .get(i32::try_from(idx).unwrap_or(i32::MAX))
                .ok()
        })
        .flatten();
    let rp = (idx < right_pages)
        .then(|| {
            right_doc
                .pages()
                .get(i32::try_from(idx).unwrap_or(i32::MAX))
                .ok()
        })
        .flatten();

    let lt = lp
        .as_ref()
        .and_then(|p| extract_page_text(p).ok())
        .unwrap_or_default();
    let rt = rp
        .as_ref()
        .and_then(|p| extract_page_text(p).ok())
        .unwrap_or_default();
    let (added_lines, removed_lines) = diff_text_lines(&lt, &rt);
    let has_text_diff = !added_lines.is_empty() || !removed_lines.is_empty();

    let lf = lp
        .as_ref()
        .and_then(|p| render_page_rgba(p, dpi, policy).ok());
    let rf = rp
        .as_ref()
        .and_then(|p| render_page_rgba(p, dpi, policy).ok());
    let (diff_frame, visual_diff_pct) = build_visual_diff_frame(lf.as_ref(), rf.as_ref());

    (
        PageDiffSummary {
            page_index: idx,
            has_text_diff,
            visual_diff_pct,
            added_lines,
            removed_lines,
        },
        diff_frame,
    )
}

/// File path and optional open password for one side of a PDF comparison.
#[derive(Clone, Copy)]
pub struct CompareSide<'a> {
    pub path: &'a Path,
    pub password: Option<&'a str>,
}

/// Compare two PDFs page-by-page without retaining per-page RGBA buffers in memory.
pub fn compare_documents_summary(
    pdfium: &Pdfium,
    left: CompareSide<'_>,
    right: CompareSide<'_>,
    dpi: f32,
    policy: &SafetyPolicy,
) -> ZunResult<CompareReport> {
    let left_doc = open_document_path(pdfium, left.path, left.password)?;
    let right_doc = open_document_path(pdfium, right.path, right.password)?;
    let left_pages = left_doc.pages().len().max(0) as u32;
    let right_pages = right_doc.pages().len().max(0) as u32;
    let max_pages = left_pages.max(right_pages);

    let mut summaries = Vec::with_capacity(max_pages as usize);
    let mut changed_pages = 0_u32;
    for idx in 0..max_pages {
        let (summary, _) = compare_page_pair(&left_doc, &right_doc, idx, dpi, policy);
        if summary.has_text_diff || summary.visual_diff_pct > 0.05 {
            changed_pages += 1;
        }
        summaries.push(summary);
    }

    Ok(CompareReport {
        left_pages,
        right_pages,
        changed_pages,
        pages: summaries,
    })
}

/// Render only one page's visual diff overlay frame between two PDFs.
pub fn compare_page_diff(
    pdfium: &Pdfium,
    left: CompareSide<'_>,
    right: CompareSide<'_>,
    page_index: u32,
    dpi: f32,
    policy: &SafetyPolicy,
) -> ZunResult<RgbaFrame> {
    let left_doc = open_document_path(pdfium, left.path, left.password)?;
    let right_doc = open_document_path(pdfium, right.path, right.password)?;
    let max_pages =
        (left_doc.pages().len().max(0) as u32).max(right_doc.pages().len().max(0) as u32);
    if page_index >= max_pages {
        return Err(ZunError::InvalidArgument(format!(
            "Page {page_index} not found in comparison (total {max_pages})"
        )));
    }
    let (_, diff_frame) = compare_page_pair(&left_doc, &right_doc, page_index, dpi, policy);
    Ok(diff_frame)
}

/// Compare two PDFs page-by-page, returning structured diffs and per-page visual diff frames.
pub fn compare_documents(
    pdfium: &Pdfium,
    left_path: &Path,
    right_path: &Path,
    dpi: f32,
    policy: &SafetyPolicy,
) -> ZunResult<(CompareReport, Vec<(u32, RgbaFrame)>)> {
    let left_doc = open_document_path(pdfium, left_path, None)?;
    let right_doc = open_document_path(pdfium, right_path, None)?;
    let left_pages = left_doc.pages().len().max(0) as u32;
    let right_pages = right_doc.pages().len().max(0) as u32;
    let max_pages = left_pages.max(right_pages);

    let mut summaries = Vec::with_capacity(max_pages as usize);
    let mut diff_frames = Vec::with_capacity(max_pages as usize);
    let mut changed_pages = 0_u32;

    for idx in 0..max_pages {
        let (summary, diff_frame) = compare_page_pair(&left_doc, &right_doc, idx, dpi, policy);
        if summary.has_text_diff || summary.visual_diff_pct > 0.05 {
            changed_pages += 1;
        }
        diff_frames.push((idx, diff_frame));
        summaries.push(summary);
    }

    Ok((
        CompareReport {
            left_pages,
            right_pages,
            changed_pages,
            pages: summaries,
        },
        diff_frames,
    ))
}

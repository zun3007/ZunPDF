//! Office document mutators: page organizer, images-to-PDF, white-bg cutout stamps,
//! Vietnamese-safe watermarks/page numbering, and visual/text document comparison.

use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ExtendedColorType, GenericImageView, Rgba, RgbaImage};
use pdfium_render::prelude::*;
use zunpdf_core::{
    PageNumberOptions, PageNumberPosition, PageOpSpec, PageTransform, PdfRect, Point2D,
    PrintPageSubset, SafetyPolicy, StampPlacement, WatermarkOptions, ZunError, ZunResult,
    atomic_replace_file, parse_page_ranges,
};

pub use crate::office_compare::{
    CompareSide, compare_documents, compare_documents_summary, compare_page_diff,
};
use crate::render::{
    TempFileGuard, inspect_page_metrics, maybe_reencrypt_source, open_document_path,
    render_page_rgba_options, temp_output_path,
};
use crate::text::to_core_rect;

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
    place_stamp_or_signature(
        pdfium,
        input,
        password,
        stamp_bytes,
        placement,
        None,
        output,
    )
}

/// Place a signature or red seal image upright under cumulative page/viewport `total_rotation_deg` (`0/90/180/270`).
pub fn place_stamp_or_signature(
    pdfium: &Pdfium,
    input: &Path,
    password: Option<&str>,
    stamp_bytes: &[u8],
    placement: &StampPlacement,
    total_rotation_deg: Option<i32>,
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
    let eff_rot = {
        let page = doc
            .pages()
            .get(idx_i32)
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        let metrics = inspect_page_metrics(&page, placement.page_index);
        let raw = total_rotation_deg.unwrap_or_else(|| metrics.rotation.as_degrees());
        ((raw.rem_euclid(360) + 45) / 90 * 90) % 360
    };
    let (w, h) = if eff_rot == 90 || eff_rot == 270 {
        (norm.height().max(8.0), norm.width().max(8.0))
    } else {
        (norm.width().max(8.0), norm.height().max(8.0))
    };

    let img_obj =
        PdfPageImageObject::new_with_size(&doc, &clean_dyn, PdfPoints::new(w), PdfPoints::new(h))
            .map_err(|err| ZunError::PdfOpen(format!("Create stamp object failed: {err}")))?;
    {
        let mut page = doc
            .pages()
            .get(idx_i32)
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        let anchor = Point2D {
            x: f32::midpoint(norm.left, norm.right),
            y: f32::midpoint(norm.bottom, norm.top),
        };
        let mut placed = page
            .objects_mut()
            .add_image_object(img_obj)
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        place_centered_and_rotated(&mut placed, eff_rot as f32, anchor)?;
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

fn bilinear_sample_rgba(src: &RgbaImage, x: f64, y: f64) -> Rgba<u8> {
    let (w, h) = src.dimensions();
    if x < 0.0 || y < 0.0 || x >= f64::from(w) || y >= f64::from(h) {
        return Rgba([255, 255, 255, 255]);
    }
    let x0 = (x.floor() as u32).min(w - 1);
    let y0 = (y.floor() as u32).min(h - 1);
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = x - f64::from(x0);
    let fy = y - f64::from(y0);
    let p00 = src.get_pixel(x0, y0).0;
    let p10 = src.get_pixel(x1, y0).0;
    let p01 = src.get_pixel(x0, y1).0;
    let p11 = src.get_pixel(x1, y1).0;
    let mut out = [255_u8; 4];
    for c in 0..4 {
        let v0 = f64::from(p00[c]) * (1.0 - fx) + f64::from(p10[c]) * fx;
        let v1 = f64::from(p01[c]) * (1.0 - fx) + f64::from(p11[c]) * fx;
        out[c] = (v0 * (1.0 - fy) + v1 * fy).round().clamp(0.0, 255.0) as u8;
    }
    Rgba(out)
}

fn rotate_rgba_deskew(src: &RgbaImage, skew_deg: f32) -> RgbaImage {
    let (w, h) = src.dimensions();
    if w == 0 || h == 0 || !skew_deg.is_finite() || skew_deg.abs() < 0.05 {
        return src.clone();
    }
    let mut dst = RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 255]));
    let (cx, cy) = (f64::from(w) * 0.5, f64::from(h) * 0.5);
    let (sin_a, cos_a) = f64::from((-skew_deg).to_radians()).sin_cos();
    for dy in 0..h {
        let fy = f64::from(dy) - cy;
        for dx in 0..w {
            let fx = f64::from(dx) - cx;
            let sx = fx * cos_a - fy * sin_a + cx;
            let sy = fx * sin_a + fy * cos_a + cy;
            dst.put_pixel(dx, dy, bilinear_sample_rgba(src, sx, sy));
        }
    }
    dst
}

pub(crate) fn encode_rgba_as_jpeg(rgba: &RgbaImage, quality: u8) -> ZunResult<Vec<u8>> {
    let (w, h) = rgba.dimensions();
    let rgb = DynamicImage::ImageRgba8(rgba.clone()).to_rgb8();
    let mut buf = Vec::new();
    JpegEncoder::new_with_quality(&mut buf, quality)
        .encode(rgb.as_raw(), w, h, ExtendedColorType::Rgb8)
        .map_err(|e| ZunError::Structural(format!("Deskew JPEG encode failed: {e}")))?;
    Ok(buf)
}

fn deskew_rendered_fallback<'a>(
    doc: &PdfDocument<'a>,
    page: &mut PdfPage<'a>,
    visible: PdfRect,
    skew_deg: f32,
) -> ZunResult<()> {
    let orig_rot = page.rotation().unwrap_or(PdfPageRenderRotation::None);
    let frame = render_page_rgba_options(page, 200.0, &SafetyPolicy::default(), false)?;
    let rgba = RgbaImage::from_raw(frame.width, frame.height, frame.pixels)
        .ok_or_else(|| ZunError::Structural("Rendered deskew frame mismatch".into()))?;
    let rotated = rotate_rgba_deskew(&rgba, skew_deg);
    let jpeg = encode_rgba_as_jpeg(&rotated, 92)?;
    let mut new_img = PdfPageImageObject::new_from_jpeg_reader(doc, Cursor::new(&jpeg))
        .map_err(|e| ZunError::PdfOpen(format!("Deskew JPEG embed failed: {e}")))?;
    let swap_axes = matches!(
        orig_rot,
        PdfPageRenderRotation::Degrees90 | PdfPageRenderRotation::Degrees270
    );
    let (target_w, target_h) = if swap_axes {
        (visible.height(), visible.width())
    } else {
        (visible.width(), visible.height())
    };
    if orig_rot != PdfPageRenderRotation::None {
        page.set_rotation(PdfPageRenderRotation::None);
        if swap_axes {
            let upright_box =
                pdfium_render::prelude::PdfRect::new_from_values(0.0, 0.0, target_h, target_w);
            let _ = page.boundaries_mut().set_media(upright_box);
            let _ = page.boundaries_mut().set_crop(upright_box);
        }
    }
    let (ox, oy) = if swap_axes {
        (0.0, 0.0)
    } else {
        (visible.left, visible.bottom)
    };
    let mat = PdfMatrix::new(target_w, 0.0, 0.0, target_h, ox, oy);
    new_img
        .reset_matrix(mat)
        .map_err(|e| ZunError::PdfOpen(e.to_string()))?;
    let objs = page.objects_mut();
    for idx in (0..objs.len()).rev() {
        let _ = objs.remove_object_at_index(idx);
    }
    objs.add_image_object(new_img)
        .map_err(|e| ZunError::PdfOpen(e.to_string()))?;
    Ok(())
}

/// Rotate a scanned page's raster by `-skew_deg` in-place, removing stale invisible OCR text.
pub fn deskew_scanned_page_in_doc(
    doc: &mut PdfDocument<'_>,
    page_index: u32,
    skew_deg: f32,
) -> ZunResult<()> {
    if !skew_deg.is_finite() {
        return Err(ZunError::InvalidArgument(
            "Invalid non-finite skew_deg for deskew".into(),
        ));
    }
    let idx_i32 = i32::try_from(page_index)
        .map_err(|_| ZunError::InvalidArgument(format!("Page index overflow: {page_index}")))?;
    let mut page = doc
        .pages()
        .get(idx_i32)
        .map_err(|e| ZunError::PdfOpen(e.to_string()))?;
    let metrics = inspect_page_metrics(&page, page_index);
    let visible = metrics
        .media_box
        .intersect(metrics.crop_box)
        .unwrap_or(metrics.media_box);

    let mut best_img: Option<(usize, f32, PdfMatrix, RgbaImage)> = None;
    for idx in 0..page.objects().len() {
        let Ok(obj) = page.objects().get(idx) else {
            continue;
        };
        let Some(img) = obj.as_image_object() else {
            continue;
        };
        let Ok(bounds) = obj.bounds() else { continue };
        let area = to_core_rect(bounds.to_rect()).area();
        if best_img.as_ref().is_some_and(|(_, ba, _, _)| area <= *ba) {
            continue;
        }
        let Ok(mat) = img.matrix() else { continue };
        let Ok(dimg) = img
            .get_raw_image()
            .or_else(|_| img.get_processed_image(doc))
        else {
            continue;
        };
        best_img = Some((idx, area, mat, dimg.to_rgba8()));
    }

    let stale_tr3: Vec<usize> = (0..page.objects().len())
        .filter(|&idx| {
            page.objects().get(idx).is_ok_and(|o| {
                o.as_text_object().is_some_and(|t| {
                    matches!(
                        t.render_mode(),
                        PdfPageTextRenderMode::Invisible | PdfPageTextRenderMode::InvisibleClipping
                    )
                })
            })
        })
        .collect();

    if let Some((img_idx, area, mat, rgba)) = best_img
        && area >= visible.area().max(1.0) * 0.50
    {
        let rotated = rotate_rgba_deskew(&rgba, skew_deg);
        let jpeg = encode_rgba_as_jpeg(&rotated, 92)?;
        let mut new_img = PdfPageImageObject::new_from_jpeg_reader(doc, Cursor::new(&jpeg))
            .map_err(|e| ZunError::PdfOpen(format!("Deskew JPEG embed failed: {e}")))?;
        new_img
            .reset_matrix(mat)
            .map_err(|e| ZunError::PdfOpen(e.to_string()))?;
        let objs = page.objects_mut();
        let _ = objs.remove_object_at_index(img_idx);
        objs.insert_object_at_index(img_idx, PdfPageObject::Image(new_img))
            .map_err(|e| ZunError::PdfOpen(e.to_string()))?;
        for idx in stale_tr3.into_iter().rev() {
            if idx != img_idx {
                let _ = objs.remove_object_at_index(idx);
            }
        }
    } else {
        deskew_rendered_fallback(doc, &mut page, visible, skew_deg)?;
    }
    page.regenerate_content()
        .map_err(|e| ZunError::PdfOpen(e.to_string()))
}

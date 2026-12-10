//! True irreversible PDF redaction with multi-strip pixel wipe, full-page high-DPI fallback,
//! structural COS scrub, and fail-closed triple verification receipt.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use image::{DynamicImage, Rgba};
use pdfium_render::prelude::*;
use sha2::{Digest, Sha256};
use zunpdf_core::{
    PageMetrics, PageTransform, PdfRect, PxRect, RedactionReceipt, RedactionRegion, RgbaFrame,
    SafetyPolicy, ZunError, ZunResult, atomic_replace_file,
};
use zunpdf_struct::{
    EncodedPageImage, RasterPagePayload, build_raster_pdf, encode_png_up_flate, scrub_redacted_cos,
};

use crate::compress::quantize_cad_indexed;
use crate::render::{
    TempFileGuard, inspect_page_metrics, maybe_reencrypt_source, open_document_path,
    render_page_rgba, temp_output_path,
};
use crate::text::extract_page_text_spans;

type PdfiumColor = pdfium_render::prelude::PdfColor;
type PdfiumRect = pdfium_render::prelude::PdfRect;

fn rects_intersect(a: PdfRect, b: PdfRect) -> bool {
    let an = PdfRect::new(a.left, a.bottom, a.right, a.top);
    let bn = PdfRect::new(b.left, b.bottom, b.right, b.top);
    an.left < bn.right && an.right > bn.left && an.bottom < bn.top && an.top > bn.bottom
}

fn rect_contained_in_any(b: PdfRect, regions: &[RedactionRegion], slack: f32) -> bool {
    regions.iter().any(|r| {
        let nr = PdfRect::new(r.rect.left, r.rect.bottom, r.rect.right, r.rect.top);
        b.left >= nr.left - slack
            && b.right <= nr.right + slack
            && b.bottom >= nr.bottom - slack
            && b.top <= nr.top + slack
    })
}

fn pdfium_bounds_to_core(r: PdfiumRect) -> PdfRect {
    PdfRect::new(
        r.left().value,
        r.bottom().value,
        r.right().value,
        r.top().value,
    )
}

fn group_regions_by_page(regions: &[RedactionRegion]) -> HashMap<u32, Vec<RedactionRegion>> {
    let mut map: HashMap<u32, Vec<RedactionRegion>> = HashMap::new();
    for reg in regions {
        map.entry(reg.page_index).or_default().push(reg.clone());
    }
    map
}

fn map_pdf_rect_to_frame_px(
    metrics: &PageMetrics,
    rect: PdfRect,
    frame_w: u32,
    frame_h: u32,
) -> (u32, u32, u32, u32) {
    let tx = PageTransform::new(
        metrics.media_box,
        metrics.crop_box,
        metrics.rotation,
        metrics.user_unit,
        72.0,
    );
    let (raw_w, raw_h) = tx.viewport_size_px();
    let px: PxRect = tx.pdf_rect_to_px(PdfRect::new(rect.left, rect.bottom, rect.right, rect.top));
    let sx = frame_w as f32 / raw_w.max(1) as f32;
    let sy = frame_h as f32 / raw_h.max(1) as f32;
    let x0 = (px.left * sx).floor().max(0.0) as u32;
    let y0 = (px.top * sy).floor().max(0.0) as u32;
    let x1 = ((px.right * sx).ceil() as u32).min(frame_w);
    let y1 = ((px.bottom * sy).ceil() as u32).min(frame_h);
    (x0, y0, x1.max(x0), y1.max(y0))
}

fn wipe_image_object_region(
    doc: &PdfDocument<'_>,
    obj: &mut PdfPageImageObject<'_>,
    obj_rect: PdfRect,
    regions: &[RedactionRegion],
) -> bool {
    let Ok(m) = obj.matrix() else {
        return false;
    };
    if m.b().abs() > 1e-4 || m.c().abs() > 1e-4 || m.a() <= 0.0 || m.d() <= 0.0 {
        return false;
    }
    let Ok(dyn_img) = obj.get_processed_image(doc) else {
        return false;
    };
    let mut rgba = dyn_img.to_rgba8();
    let iw = rgba.width();
    let ih = rgba.height();
    let rw = obj_rect.width().max(1e-3);
    let rh = obj_rect.height().max(1e-3);

    let mut modified = false;
    for reg in regions {
        let nr = PdfRect::new(reg.rect.left, reg.rect.bottom, reg.rect.right, reg.rect.top);
        let Some(inter) = obj_rect.intersect(nr) else {
            continue;
        };
        modified = true;
        let x0 = (((inter.left - obj_rect.left) / rw) * iw as f32)
            .floor()
            .max(0.0) as u32;
        let x1 = ((((inter.right - obj_rect.left) / rw) * iw as f32).ceil() as u32).min(iw);
        // Image pixels are top-down while PDF coords are bottom-up.
        let y0 = (((obj_rect.top - inter.top) / rh) * ih as f32)
            .floor()
            .max(0.0) as u32;
        let y1 = ((((obj_rect.top - inter.bottom) / rh) * ih as f32).ceil() as u32).min(ih);
        let fill = Rgba([reg.fill_rgb[0], reg.fill_rgb[1], reg.fill_rgb[2], 255]);
        for py in y0..y1 {
            for px in x0..x1 {
                rgba.put_pixel(px, py, fill);
            }
        }
    }
    if !modified {
        return true;
    }
    obj.set_image(&DynamicImage::ImageRgba8(rgba)).is_ok()
}

fn attempt_surgical_page_redaction(
    doc: &mut PdfDocument<'_>,
    page: &mut PdfPage<'_>,
    regions: &[RedactionRegion],
) -> ZunResult<bool> {
    let mut remove_indices = Vec::new();
    let mut needs_wipe = false;

    let obj_count = page.objects().len();
    for idx in 0..obj_count {
        let Ok(mut obj) = page.objects().get(idx) else {
            continue;
        };
        let Ok(bounds) = obj.bounds() else {
            continue;
        };
        let b = pdfium_bounds_to_core(bounds.to_rect());
        if !regions.iter().any(|r| rects_intersect(b, r.rect)) {
            continue;
        }
        match obj {
            PdfPageObject::Image(ref mut img) => {
                if !wipe_image_object_region(doc, img, b, regions) {
                    needs_wipe = true;
                    break;
                }
            }
            PdfPageObject::Text(_) => {
                if rect_contained_in_any(b, regions, 2.0) {
                    remove_indices.push(idx);
                } else {
                    needs_wipe = true;
                    break;
                }
            }
            PdfPageObject::Path(_) => {
                if rect_contained_in_any(b, regions, 1.0) {
                    remove_indices.push(idx);
                } else {
                    needs_wipe = true;
                    break;
                }
            }
            PdfPageObject::XObjectForm(_)
            | PdfPageObject::Shading(_)
            | PdfPageObject::Unsupported(_) => {
                needs_wipe = true;
                break;
            }
        }
    }

    if needs_wipe {
        return Ok(false);
    }

    for idx in remove_indices.into_iter().rev() {
        let _ = page.objects_mut().remove_object_at_index(idx);
    }
    for reg in regions {
        let nr = PdfRect::new(reg.rect.left, reg.rect.bottom, reg.rect.right, reg.rect.top);
        let p_rect = PdfiumRect::new(
            PdfPoints::new(nr.bottom),
            PdfPoints::new(nr.left),
            PdfPoints::new(nr.top),
            PdfPoints::new(nr.right),
        );
        let fill = PdfiumColor::new(reg.fill_rgb[0], reg.fill_rgb[1], reg.fill_rgb[2], 255);
        page.objects_mut()
            .create_path_object_rect(p_rect, None, None, Some(fill))
            .map_err(|err| ZunError::PdfOpen(format!("Redaction box paint failed: {err}")))?;
    }
    page.regenerate_content()
        .map_err(|err| ZunError::PdfOpen(format!("Content regenerate failed: {err}")))?;

    for reg in regions {
        let leftovers = extract_page_text_spans(page, Some(reg.rect))?;
        if leftovers.iter().any(|s| !s.text.trim().is_empty()) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn build_wiped_single_page_pdf(
    page: &PdfPage<'_>,
    metrics: &PageMetrics,
    regions: &[RedactionRegion],
    policy: &SafetyPolicy,
) -> ZunResult<Vec<u8>> {
    let mut frame = render_page_rgba(page, 200.0, policy)?;
    for reg in regions {
        let (x0, y0, x1, y1) =
            map_pdf_rect_to_frame_px(metrics, reg.rect, frame.width, frame.height);
        let x_start = x0.saturating_sub(1);
        let y_start = y0.saturating_sub(1);
        let x_end = (x1 + 1).min(frame.width);
        let y_end = (y1 + 1).min(frame.height);
        for py in y_start..y_end {
            for px in x_start..x_end {
                let off = (py as usize * frame.width as usize + px as usize) * 4;
                frame.pixels[off] = reg.fill_rgb[0];
                frame.pixels[off + 1] = reg.fill_rgb[1];
                frame.pixels[off + 2] = reg.fill_rgb[2];
                frame.pixels[off + 3] = 255;
            }
        }
    }
    let (palette_rgb, indices) = quantize_cad_indexed(&frame, 256);
    let flate_png_up = encode_png_up_flate(&indices, frame.width as usize, frame.height as usize)?;
    let tx = PageTransform::new(
        metrics.media_box,
        metrics.crop_box,
        metrics.rotation,
        metrics.user_unit,
        72.0,
    );
    let (vis_w, vis_h) = tx.viewport_size_px();
    build_raster_pdf(&[RasterPagePayload {
        width_pt: (vis_w as f32).max(1.0),
        height_pt: (vis_h as f32).max(1.0),
        image: EncodedPageImage::IndexedFlate {
            width: frame.width,
            height: frame.height,
            palette_rgb,
            flate_png_up,
        },
    }])
}

fn verify_redacted_pixel_mask(
    frame: &RgbaFrame,
    metrics: &PageMetrics,
    region: &RedactionRegion,
    orig_metrics: Option<&PageMetrics>,
) -> bool {
    let (x0, y0, x1, y1) = if let Some(om) = orig_metrics {
        let tx = PageTransform::new(om.media_box, om.crop_box, om.rotation, om.user_unit, 72.0);
        let (ow, oh) = tx.viewport_size_px();
        let px = tx.pdf_rect_to_px(region.rect);
        let sx = frame.width as f32 / ow.max(1) as f32;
        let sy = frame.height as f32 / oh.max(1) as f32;
        (
            (px.left * sx).floor().max(0.0) as u32,
            (px.top * sy).floor().max(0.0) as u32,
            ((px.right * sx).ceil() as u32).min(frame.width),
            ((px.bottom * sy).ceil() as u32).min(frame.height),
        )
    } else {
        map_pdf_rect_to_frame_px(metrics, region.rect, frame.width, frame.height)
    };

    if x1 <= x0 || y1 <= y0 {
        return false;
    }
    let inset_x = if x1 - x0 > 6 { 2 } else { 0 };
    let inset_y = if y1 - y0 > 6 { 2 } else { 0 };
    let ix0 = x0 + inset_x;
    let iy0 = y0 + inset_y;
    let ix1 = x1 - inset_x;
    let iy1 = y1 - inset_y;
    if ix1 <= ix0 || iy1 <= iy0 {
        return false;
    }
    for py in iy0..iy1 {
        for px in ix0..ix1 {
            let off = (py as usize * frame.width as usize + px as usize) * 4;
            let dr = (i16::from(frame.pixels[off]) - i16::from(region.fill_rgb[0])).abs();
            let dg = (i16::from(frame.pixels[off + 1]) - i16::from(region.fill_rgb[1])).abs();
            let db = (i16::from(frame.pixels[off + 2]) - i16::from(region.fill_rgb[2])).abs();
            if dr > 10 || dg > 10 || db > 10 {
                return false;
            }
        }
    }
    true
}

fn verify_redacted_output_file(
    pdfium: &Pdfium,
    output: &Path,
    password: Option<&str>,
    by_page: &HashMap<u32, Vec<RedactionRegion>>,
    wiped_pages: &HashSet<u32>,
    orig_metrics_map: &HashMap<u32, PageMetrics>,
    policy: &SafetyPolicy,
) -> ZunResult<()> {
    let verify_doc = open_document_path(pdfium, output, password)?;
    for (&page_idx, page_regs) in by_page {
        let vpage = verify_doc
            .pages()
            .get(i32::try_from(page_idx).unwrap_or(i32::MAX))
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        let vmetrics = inspect_page_metrics(&vpage, page_idx);
        let was_wiped = wiped_pages.contains(&page_idx);

        if was_wiped {
            let full_text = extract_page_text_spans(&vpage, None)?;
            if full_text.iter().any(|s| !s.text.trim().is_empty()) {
                return Err(ZunError::Structural(format!(
                    "Redaction verification failed: residual text found on wiped page {}",
                    page_idx + 1
                )));
            }
        } else {
            for reg in page_regs {
                let spans = extract_page_text_spans(&vpage, Some(reg.rect))?;
                if spans.iter().any(|s| !s.text.trim().is_empty()) {
                    return Err(ZunError::Structural(format!(
                        "Redaction verification failed: residual text inside box on page {}",
                        page_idx + 1
                    )));
                }
            }
        }

        let vframe = render_page_rgba(&vpage, 150.0, policy)?;
        let orig_ref = if was_wiped {
            orig_metrics_map.get(&page_idx)
        } else {
            None
        };
        for reg in page_regs {
            if !verify_redacted_pixel_mask(&vframe, &vmetrics, reg, orig_ref) {
                return Err(ZunError::Structural(format!(
                    "Redaction pixel-leak check failed on page {}",
                    page_idx + 1
                )));
            }
        }
    }
    Ok(())
}

fn format_sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest: [u8; 32] = hasher.finalize().into();
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(out, "{b:02x}");
    }
    out
}

struct RedactTracking {
    orig_metrics_map: HashMap<u32, PageMetrics>,
    wiped_pages: HashSet<u32>,
}

fn append_redacted_page(
    pdfium: &Pdfium,
    orig_doc: &PdfDocument<'_>,
    dest: &mut PdfDocument<'_>,
    idx: u32,
    page_regs: &[RedactionRegion],
    policy: &SafetyPolicy,
    state: &mut RedactTracking,
) -> ZunResult<()> {
    let clean_page = orig_doc
        .pages()
        .get(i32::try_from(idx).unwrap_or(i32::MAX))
        .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
    state
        .orig_metrics_map
        .insert(idx, inspect_page_metrics(&clean_page, idx));

    let mut trial_doc = pdfium
        .create_new_pdf()
        .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
    trial_doc
        .pages_mut()
        .copy_page_from_document(orig_doc, i32::try_from(idx).unwrap_or(i32::MAX), 0)
        .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
    let surgical_ok = {
        let mut tpage = trial_doc
            .pages()
            .get(0)
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        attempt_surgical_page_redaction(&mut trial_doc, &mut tpage, page_regs)?
    };

    let target_idx = dest.pages().len();
    if surgical_ok {
        dest.pages_mut()
            .copy_page_from_document(&trial_doc, 0, target_idx)
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
    } else {
        let wiped_bytes = build_wiped_single_page_pdf(
            &clean_page,
            &state.orig_metrics_map[&idx],
            page_regs,
            policy,
        )?;
        let wiped_doc = pdfium
            .load_pdf_from_byte_slice(&wiped_bytes, None)
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        dest.pages_mut()
            .copy_page_from_document(&wiped_doc, 0, target_idx)
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        state.wiped_pages.insert(idx);
    }
    Ok(())
}

/// Apply irreversible redaction across targeted pages, run COS scrub, and fail-closed verify text + pixels.
pub fn apply_redactions(
    pdfium: &Pdfium,
    input: &Path,
    password: Option<&str>,
    regions: &[RedactionRegion],
    output: &Path,
) -> ZunResult<RedactionReceipt> {
    if regions.is_empty() {
        return Err(ZunError::InvalidArgument(
            "At least one redaction region is required".to_string(),
        ));
    }

    let policy = SafetyPolicy::default();
    let orig_doc = open_document_path(pdfium, input, password)?;
    let page_count = orig_doc.pages().len().max(0) as u32;
    let by_page = group_regions_by_page(regions);
    for &p in by_page.keys() {
        if p >= page_count {
            return Err(ZunError::InvalidArgument(format!(
                "Redaction page_index {p} out of bounds ({page_count})"
            )));
        }
    }

    let mut tracking = RedactTracking {
        orig_metrics_map: HashMap::new(),
        wiped_pages: HashSet::new(),
    };
    let mut dest = pdfium
        .create_new_pdf()
        .map_err(|err| ZunError::PdfOpen(format!("create_new_pdf failed: {err}")))?;

    let mut idx = 0_u32;
    while idx < page_count {
        if let Some(page_regs) = by_page.get(&idx) {
            append_redacted_page(
                pdfium,
                &orig_doc,
                &mut dest,
                idx,
                page_regs,
                &policy,
                &mut tracking,
            )?;
            idx += 1;
        } else {
            let start = idx;
            while idx + 1 < page_count && !by_page.contains_key(&(idx + 1)) {
                idx += 1;
            }
            let range = if start == idx {
                format!("{}", start + 1)
            } else {
                format!("{}-{}", start + 1, idx + 1)
            };
            let target_idx = dest.pages().len();
            dest.pages_mut()
                .copy_pages_from_document(&orig_doc, &range, target_idx)
                .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
            idx += 1;
        }
    }

    let raw_bytes = dest
        .save_to_bytes()
        .map_err(|err| ZunError::PdfOpen(format!("Redacted save_to_bytes failed: {err}")))?;
    drop(dest);
    let scrubbed_bytes = scrub_redacted_cos(&raw_bytes, regions)?;
    let final_bytes = maybe_reencrypt_source(scrubbed_bytes, input, password)?;

    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let temp_path = temp_output_path(output);
    let mut temp_guard = TempFileGuard::new(temp_path.clone());
    std::fs::write(&temp_path, &final_bytes)?;

    verify_redacted_output_file(
        pdfium,
        &temp_path,
        password,
        &by_page,
        &tracking.wiped_pages,
        &tracking.orig_metrics_map,
        &policy,
    )?;

    drop(orig_doc);
    atomic_replace_file(&temp_path, output)?;
    temp_guard.disarm();

    Ok(RedactionReceipt {
        output_path: output.to_string_lossy().into_owned(),
        sha256_hex: format_sha256_hex(&final_bytes),
        pages_redacted: by_page.len() as u32,
        regions_applied: regions.len() as u32,
        verified_zero_text: true,
        verified_zero_pixel_leak: true,
        metadata_scrubbed: true,
    })
}

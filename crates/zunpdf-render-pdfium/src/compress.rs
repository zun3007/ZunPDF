//! 4-stage CAD & Vietnamese-safe PDF compressor with Indexed PNG-Up quantization and SSIM guardrail.

use std::collections::HashSet;
use std::path::Path;

use color_quant::NeuQuant;
use image::ExtendedColorType;
use image::codecs::jpeg::JpegEncoder;
use lopdf::{Document, Object, ObjectId};
use pdfium_render::prelude::*;
use zunpdf_core::{
    CompressOptions, CompressPreset, CompressReport, RgbaFrame, SafetyPolicy, ZunError, ZunResult,
    atomic_replace_file,
};
use zunpdf_struct::{
    EncodedPageImage, RasterPagePayload, build_raster_pdf, compress_structural_doc,
    encode_png_up_flate, load_document_tolerant, save_compact_pdf,
};

use crate::render::{
    TempFileGuard, extract_page_text, inspect_page_metrics, maybe_reencrypt_source,
    open_document_path, render_page_rgba, temp_output_path,
};

struct PresetTuning {
    dpi: f32,
    jpeg_quality: u8,
    max_colors: usize,
}

fn preset_tuning(preset: CompressPreset) -> PresetTuning {
    match preset {
        CompressPreset::EmailSmallest => PresetTuning {
            dpi: 135.0,
            jpeg_quality: 65,
            max_colors: 128,
        },
        CompressPreset::Balanced => PresetTuning {
            dpi: 180.0,
            jpeg_quality: 78,
            max_colors: 224,
        },
        CompressPreset::PrintQuality => PresetTuning {
            dpi: 240.0,
            jpeg_quality: 90,
            max_colors: 256,
        },
    }
}

fn rgb_dist_sq(a: [u8; 3], b: [u8; 3]) -> u32 {
    let dr = i32::from(a[0]) - i32::from(b[0]);
    let dg = i32::from(a[1]) - i32::from(b[1]);
    let db = i32::from(a[2]) - i32::from(b[2]);
    (dr * dr + dg * dg + db * db) as u32
}

/// Fast exact-color fast path when unique RGB count `<= max_colors` (`<= 256`).
fn try_exact_palette(pixels: &[u8], max_colors: usize) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut lut: HashSet<[u8; 3]> = HashSet::with_capacity(max_colors.min(256));
    let mut palette_entries: Vec<[u8; 3]> = Vec::new();
    for px in pixels.chunks_exact(4) {
        let rgb = [px[0], px[1], px[2]];
        if lut.insert(rgb) {
            if lut.len() > max_colors {
                return None;
            }
            palette_entries.push(rgb);
        }
    }
    if palette_entries.is_empty() {
        palette_entries.push([255, 255, 255]);
    }
    let mut palette_rgb = Vec::with_capacity(palette_entries.len() * 3);
    for c in &palette_entries {
        palette_rgb.extend_from_slice(c);
    }
    let mut color_map = std::collections::HashMap::with_capacity(palette_entries.len());
    for (idx, c) in palette_entries.iter().enumerate() {
        color_map.insert(*c, idx as u8);
    }
    let indices: Vec<u8> = pixels
        .chunks_exact(4)
        .map(|px| *color_map.get(&[px[0], px[1], px[2]]).unwrap_or(&0))
        .collect();
    Some((palette_rgb, indices))
}

fn collect_salient_cad_colors(pixels: &[u8]) -> Vec<[u8; 3]> {
    let mut best_red: Option<(i16, [u8; 3])> = None;
    let mut best_blue: Option<(i16, [u8; 3])> = None;
    let mut best_green: Option<(i16, [u8; 3])> = None;
    for px in pixels.chunks_exact(4) {
        let (r, g, b) = (i16::from(px[0]), i16::from(px[1]), i16::from(px[2]));
        let red_score = r - g.max(b);
        if r > 150 && red_score > 45 && best_red.is_none_or(|(s, _)| red_score > s) {
            best_red = Some((red_score, [px[0], px[1], px[2]]));
        }
        let blue_score = b - r.max(g);
        if b > 130 && blue_score > 30 && best_blue.is_none_or(|(s, _)| blue_score > s) {
            best_blue = Some((blue_score, [px[0], px[1], px[2]]));
        }
        let green_score = g - r.max(b);
        if g > 130 && green_score > 35 && best_green.is_none_or(|(s, _)| green_score > s) {
            best_green = Some((green_score, [px[0], px[1], px[2]]));
        }
    }
    let mut accents = vec![[255, 255, 255], [0, 0, 0]];
    for item in [best_red, best_blue, best_green].into_iter().flatten() {
        accents.push(item.1);
    }
    accents
}

fn deduplicate_palette(entries: &[[u8; 3]], limit: usize) -> Vec<[u8; 3]> {
    let mut out = Vec::with_capacity(limit);
    for &c in entries {
        if out.len() >= limit {
            break;
        }
        if !out.contains(&c) {
            out.push(c);
        }
    }
    if out.is_empty() {
        out.push([255, 255, 255]);
    }
    out
}

fn nearest_palette_index(rgb: [u8; 3], palette: &[[u8; 3]]) -> u8 {
    let mut best_idx = 0_usize;
    let mut best_dist = u32::MAX;
    for (idx, &entry) in palette.iter().enumerate() {
        let dist = rgb_dist_sq(rgb, entry);
        if dist < best_dist {
            best_dist = dist;
            best_idx = idx;
            if dist == 0 {
                break;
            }
        }
    }
    best_idx as u8
}

fn build_neutral_gray_ramp(levels: usize) -> (Vec<[u8; 3]>, [u8; 256]) {
    let count = levels.clamp(2, 128);
    let mut ramp = Vec::with_capacity(count);
    ramp.push([255, 255, 255]); // Index 0 locked pure white for CAD paper background
    ramp.push([0, 0, 0]);
    for i in 1..(count - 1) {
        let v = ((i * 255 + (count - 1) / 2) / (count - 1)) as u8;
        ramp.push([v, v, v]);
    }
    let mut gray_lut = [0u8; 256];
    for (luma, slot) in gray_lut.iter_mut().enumerate() {
        let mut best_idx = 0_usize;
        let mut best_diff = 256_i32;
        for (idx, &[v, _, _]) in ramp.iter().enumerate() {
            let diff = (i32::try_from(luma).unwrap_or(255) - i32::from(v)).abs();
            if diff < best_diff {
                best_diff = diff;
                best_idx = idx;
            }
        }
        *slot = best_idx as u8;
    }
    (ramp, gray_lut)
}

fn collect_chromatic_sample(pixels: &[u8], cap_pixels: usize) -> Vec<u8> {
    let mut sample = Vec::with_capacity(cap_pixels.min(16_384) * 4);
    let total_px = pixels.len() / 4;
    let stride = (total_px / (cap_pixels.max(1) * 4)).max(1);
    for px in pixels.chunks_exact(4).step_by(stride) {
        let max_c = px[0].max(px[1]).max(px[2]);
        let min_c = px[0].min(px[1]).min(px[2]);
        if max_c - min_c >= 18 {
            sample.extend_from_slice(px);
            if sample.len() >= cap_pixels * 4 {
                break;
            }
        }
    }
    sample
}

fn build_five_bit_lut(palette: &[[u8; 3]]) -> Vec<u8> {
    let mut lut = vec![0u8; 32 * 32 * 32];
    for r5 in 0..32_usize {
        for g5 in 0..32_usize {
            for b5 in 0..32_usize {
                let sample = [
                    ((r5 * 255 + 15) / 31) as u8,
                    ((g5 * 255 + 15) / 31) as u8,
                    ((b5 * 255 + 15) / 31) as u8,
                ];
                let slot = (r5 << 10) | (g5 << 5) | b5;
                lut[slot] = nearest_palette_index(sample, palette);
            }
        }
    }
    lut
}

/// Hybrid neutral-gray ramp + chromatic-only `NeuQuant` quantization (`<= 256` colors).
/// Preserves pure white paper, sharp anti-aliased gray CAD text, and vivid red/blue stamps.
#[must_use]
pub fn quantize_cad_indexed(frame: &RgbaFrame, max_colors: usize) -> (Vec<u8>, Vec<u8>) {
    let capped = max_colors.clamp(8, 256);
    if let Some(exact) = try_exact_palette(&frame.pixels, capped) {
        return exact;
    }

    let gray_levels = if capped >= 192 { 64 } else { 32.min(capped) };
    let (ramp, gray_lut) = build_neutral_gray_ramp(gray_levels);
    let salient = collect_salient_cad_colors(&frame.pixels);
    let chromatic_sample = collect_chromatic_sample(&frame.pixels, 120_000);

    let mut combined = ramp;
    for c in salient {
        combined.push(c);
    }
    if chromatic_sample.len() >= 16 {
        let remaining = capped.saturating_sub(combined.len()).max(8);
        let nq = NeuQuant::new(5, remaining, &chromatic_sample);
        for chunk in nq.color_map_rgb().chunks_exact(3) {
            combined.push([chunk[0], chunk[1], chunk[2]]);
        }
    }
    let palette_entries = deduplicate_palette(&combined, capped);
    let chroma_lut = build_five_bit_lut(&palette_entries);

    let mut indices = Vec::with_capacity((frame.width as usize) * (frame.height as usize));
    for px in frame.pixels.chunks_exact(4) {
        let (r, g, b) = (px[0], px[1], px[2]);
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        if r >= 252 && g >= 252 && b >= 252 {
            indices.push(0);
        } else if max_c - min_c < 14 {
            let luma = ((299_u32 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b)) / 1000)
                as usize;
            indices.push(gray_lut[luma.min(255)]);
        } else {
            let slot =
                (usize::from(r >> 3) << 10) | (usize::from(g >> 3) << 5) | usize::from(b >> 3);
            indices.push(chroma_lut[slot]);
        }
    }

    let mut palette_rgb = Vec::with_capacity(palette_entries.len() * 3);
    for c in palette_entries {
        palette_rgb.extend_from_slice(&c);
    }
    (palette_rgb, indices)
}

/// Heuristic classifier separating crisp CAD/line-art/scanned docs from continuous-tone photos.
#[must_use]
pub fn classify_is_cad_or_lineart(frame: &RgbaFrame) -> bool {
    let mut sampled = 0_u32;
    let mut near_white = 0_u32;
    let mut near_black_or_ink = 0_u32;
    for px in frame.pixels.chunks_exact(4).step_by(13) {
        sampled += 1;
        let max_c = px[0].max(px[1]).max(px[2]);
        let min_c = px[0].min(px[1]).min(px[2]);
        if min_c >= 235 {
            near_white += 1;
        } else if max_c <= 80 || (max_c - min_c > 50 && min_c <= 140) {
            near_black_or_ink += 1;
        }
    }
    if sampled == 0 {
        return true;
    }
    let white_ratio = near_white as f32 / sampled as f32;
    let crisp_ratio = (near_white + near_black_or_ink) as f32 / sampled as f32;
    white_ratio >= 0.55 || crisp_ratio >= 0.80
}

fn luma_u8(rgba: &[u8]) -> f32 {
    0.299 * f32::from(rgba[0]) + 0.587 * f32::from(rgba[1]) + 0.114 * f32::from(rgba[2])
}

/// 3x3 local-mean luminance plane matching windowed perceptual SSIM (`Wang et al. 2004`).
fn box3_luma_plane(frame: &RgbaFrame) -> Vec<f32> {
    let w = frame.width as usize;
    let h = frame.height as usize;
    let raw: Vec<f32> = frame.pixels.chunks_exact(4).map(luma_u8).collect();
    if w < 3 || h < 3 || raw.len() < w.saturating_mul(h) {
        return raw;
    }
    let mut out = raw.clone();
    for y in 1..(h - 1) {
        let row_above = (y - 1) * w;
        let row_mid = y * w;
        let row_below = (y + 1) * w;
        for x in 1..(w - 1) {
            let sum: f32 = [row_above, row_mid, row_below]
                .into_iter()
                .flat_map(|r| &raw[(r + x - 1)..=(r + x + 1)])
                .sum();
            out[row_mid + x] = sum / 9.0;
        }
    }
    out
}

fn patch_ssim(
    orig_luma: &[f32],
    orig_w: u32,
    orig_h: u32,
    comp_luma: &[f32],
    comp_w: u32,
    comp_h: u32,
    bounds: (u32, u32, u32, u32),
) -> f64 {
    let (x0, y0, x1, y1) = bounds;
    let mut sum_x = 0.0_f64;
    let mut sum_y = 0.0_f64;
    let mut sum_xx = 0.0_f64;
    let mut sum_yy = 0.0_f64;
    let mut cross_sum = 0.0_f64;
    let mut count = 0_u32;

    for y in y0..y1 {
        let cy = (u64::from(y) * u64::from(comp_h) / u64::from(orig_h.max(1)))
            .min(u64::from(comp_h.saturating_sub(1))) as usize;
        for x in x0..x1 {
            let cx = (u64::from(x) * u64::from(comp_w) / u64::from(orig_w.max(1)))
                .min(u64::from(comp_w.saturating_sub(1))) as usize;
            let lx = f64::from(orig_luma[y as usize * orig_w as usize + x as usize]);
            let ly = f64::from(comp_luma[cy * comp_w as usize + cx]);
            sum_x += lx;
            sum_y += ly;
            sum_xx += lx * lx;
            sum_yy += ly * ly;
            cross_sum += lx * ly;
            count += 1;
        }
    }
    if count < 2 {
        return 1.0;
    }
    let n = f64::from(count);
    let mu_x = sum_x / n;
    let mu_y = sum_y / n;
    let var_x = (sum_xx / n - mu_x * mu_x).max(0.0);
    let var_y = (sum_yy / n - mu_y * mu_y).max(0.0);
    let cov_xy = cross_sum / n - mu_x * mu_y;

    let c1 = 6.5025_f64;
    let c2 = 58.5225_f64;
    let num = (2.0 * mu_x * mu_y + c1) * (2.0 * cov_xy + c2);
    let den = (mu_x * mu_x + mu_y * mu_y + c1) * (var_x + var_y + c2);
    if den <= f64::EPSILON {
        1.0
    } else {
        (num / den).clamp(0.0, 1.0)
    }
}

/// Compute worst-patch windowed luminance SSIM across a `grid x grid` subdivision.
#[must_use]
pub fn compute_worst_patch_ssim(orig: &RgbaFrame, comp: &RgbaFrame, grid: usize) -> f32 {
    let g = grid.max(1) as u32;
    if orig.width < g || orig.height < g || comp.width == 0 || comp.height == 0 {
        return 1.0;
    }
    let orig_luma = box3_luma_plane(orig);
    let comp_luma = box3_luma_plane(comp);
    let mut worst = 1.0_f64;
    for gy in 0..g {
        let y0 = ((u64::from(gy) * u64::from(orig.height)) / u64::from(g)) as u32;
        let y1 = (((u64::from(gy) + 1) * u64::from(orig.height)) / u64::from(g))
            .max(u64::from(y0) + 1) as u32;
        for gx in 0..g {
            let x0 = ((u64::from(gx) * u64::from(orig.width)) / u64::from(g)) as u32;
            let x1 = (((u64::from(gx) + 1) * u64::from(orig.width)) / u64::from(g))
                .max(u64::from(x0) + 1) as u32;
            let ssim = patch_ssim(
                &orig_luma,
                orig.width,
                orig.height,
                &comp_luma,
                comp.width,
                comp.height,
                (x0, y0, x1, y1),
            );
            if ssim < worst {
                worst = ssim;
            }
        }
    }
    worst as f32
}

fn encode_jpeg_frame(frame: &RgbaFrame, quality: u8) -> ZunResult<Vec<u8>> {
    let mut rgb = Vec::with_capacity((frame.width as usize) * (frame.height as usize) * 3);
    for px in frame.pixels.chunks_exact(4) {
        rgb.push(px[0]);
        rgb.push(px[1]);
        rgb.push(px[2]);
    }
    let mut jpeg_bytes = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut jpeg_bytes, quality);
    encoder
        .encode(&rgb, frame.width, frame.height, ExtendedColorType::Rgb8)
        .map_err(|err| ZunError::Structural(format!("JPEG encode failed: {err}")))?;
    Ok(jpeg_bytes)
}

fn encode_page_raster(
    page: &PdfPage<'_>,
    page_index: u32,
    tuning: &PresetTuning,
    policy: &SafetyPolicy,
) -> ZunResult<(RasterPagePayload, bool)> {
    let metrics = inspect_page_metrics(page, page_index);
    let visible_box = metrics
        .media_box
        .intersect(metrics.crop_box)
        .unwrap_or(metrics.media_box);
    let width_pt = (visible_box.width() * metrics.user_unit).abs().max(72.0);
    let height_pt = (visible_box.height() * metrics.user_unit).abs().max(72.0);
    let (w_pt, h_pt) = if matches!(
        metrics.rotation,
        zunpdf_core::PageRotation::Deg90 | zunpdf_core::PageRotation::Deg270
    ) {
        (height_pt, width_pt)
    } else {
        (width_pt, height_pt)
    };
    let frame = render_page_rgba(page, tuning.dpi, policy)?;

    if classify_is_cad_or_lineart(&frame) {
        let (palette_rgb, indices) = quantize_cad_indexed(&frame, tuning.max_colors);
        let flate_png_up =
            encode_png_up_flate(&indices, frame.width as usize, frame.height as usize)?;
        Ok((
            RasterPagePayload {
                width_pt: w_pt,
                height_pt: h_pt,
                image: EncodedPageImage::IndexedFlate {
                    width: frame.width,
                    height: frame.height,
                    palette_rgb,
                    flate_png_up,
                },
            },
            true,
        ))
    } else {
        let jpeg_bytes = encode_jpeg_frame(&frame, tuning.jpeg_quality)?;
        Ok((
            RasterPagePayload {
                width_pt: w_pt,
                height_pt: h_pt,
                image: EncodedPageImage::Jpeg {
                    width: frame.width,
                    height: frame.height,
                    jpeg_bytes,
                },
            },
            false,
        ))
    }
}

fn recompress_oversized_rgb_streams(doc: &mut Document, quality: u8) -> u32 {
    let ids: Vec<ObjectId> = doc.objects.keys().copied().collect();
    let mut converted = 0_u32;
    for id in ids {
        let Some(Object::Stream(stream)) = doc.objects.get_mut(&id) else {
            continue;
        };
        let is_image = stream
            .dict
            .get(b"Subtype")
            .and_then(Object::as_name)
            .is_ok_and(|n| n == b"Image");
        let is_device_rgb = stream
            .dict
            .get(b"ColorSpace")
            .and_then(Object::as_name)
            .is_ok_and(|n| n == b"DeviceRGB");
        let is_already_dct = stream
            .dict
            .get(b"Filter")
            .and_then(Object::as_name)
            .is_ok_and(|n| n == b"DCTDecode");
        if !is_image
            || !is_device_rgb
            || is_already_dct
            || stream.dict.has(b"SMask")
            || stream.dict.has(b"Mask")
            || stream.content.len() < 131_072
        {
            continue;
        }
        let Ok(w) = stream.dict.get(b"Width").and_then(Object::as_i64) else {
            continue;
        };
        let Ok(h) = stream.dict.get(b"Height").and_then(Object::as_i64) else {
            continue;
        };
        let bpc = stream
            .dict
            .get(b"BitsPerComponent")
            .and_then(Object::as_i64)
            .unwrap_or(8);
        let (Ok(w_u32), Ok(h_u32)) = (u32::try_from(w), u32::try_from(h)) else {
            continue;
        };
        if w_u32 == 0 || h_u32 == 0 || bpc != 8 {
            continue;
        }
        let Some(expected) = usize::try_from(w_u32)
            .ok()
            .zip(usize::try_from(h_u32).ok())
            .and_then(|(wv, hv)| wv.checked_mul(hv))
            .and_then(|px| px.checked_mul(3))
        else {
            continue;
        };
        let Ok(raw) = stream.decompressed_content() else {
            continue;
        };
        if raw.len() != expected {
            continue;
        }
        let mut jpeg = Vec::new();
        let mut enc = JpegEncoder::new_with_quality(&mut jpeg, quality);
        if enc
            .encode(&raw, w_u32, h_u32, ExtendedColorType::Rgb8)
            .is_ok()
            && jpeg.len() + 64 < stream.content.len()
        {
            stream.content = jpeg;
            stream.dict.set("Filter", "DCTDecode");
            stream.dict.remove(b"DecodeParms");
            stream.dict.set(
                "Length",
                i64::try_from(stream.content.len()).unwrap_or(i64::MAX),
            );
            converted += 1;
        }
    }
    converted
}

fn measure_sample_ssim(
    orig_doc: &PdfDocument<'_>,
    comp_doc: &PdfDocument<'_>,
    policy: &SafetyPolicy,
) -> f32 {
    let count = orig_doc.pages().len().min(comp_doc.pages().len()).max(0) as u32;
    if count == 0 {
        return 1.0;
    }
    let indices: Vec<u32> = if count <= 4 {
        (0..count).collect()
    } else {
        vec![0, count / 3, (2 * count) / 3, count - 1]
    };
    let mut min_ssim = 1.0_f32;
    for idx in indices {
        let Ok(i32_idx) = i32::try_from(idx) else {
            continue;
        };
        let (Ok(op), Ok(cp)) = (orig_doc.pages().get(i32_idx), comp_doc.pages().get(i32_idx))
        else {
            continue;
        };
        let (Ok(of), Ok(cf)) = (
            render_page_rgba(&op, 180.0, policy),
            render_page_rgba(&cp, 180.0, policy),
        ) else {
            continue;
        };
        let ssim = compute_worst_patch_ssim(&of, &cf, 8);
        if ssim < min_ssim {
            min_ssim = ssim;
        }
    }
    min_ssim
}

fn is_all_strip_or_scan(orig_doc: &PdfDocument<'_>, pages_total: u32) -> ZunResult<bool> {
    for idx in 0..pages_total {
        let page = orig_doc
            .pages()
            .get(i32::try_from(idx).unwrap_or(i32::MAX))
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        let metrics = inspect_page_metrics(&page, idx);
        let text = extract_page_text(&page).unwrap_or_default();
        let page_is_raster = metrics.is_strip_sliced
            || (metrics.union_img_coverage >= 0.65 && text.trim().is_empty());
        if !page_is_raster {
            return Ok(false);
        }
    }
    Ok(true)
}

fn run_raster_compress_pass(
    orig_doc: &PdfDocument<'_>,
    pages_total: u32,
    tuning: &PresetTuning,
    policy: &SafetyPolicy,
) -> ZunResult<(Vec<u8>, u32, u32)> {
    let mut payloads = Vec::with_capacity(pages_total as usize);
    let mut indexed = 0_u32;
    let mut jpeg = 0_u32;
    for idx in 0..pages_total {
        let page = orig_doc
            .pages()
            .get(i32::try_from(idx).unwrap_or(i32::MAX))
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        let (payload, used_indexed) = encode_page_raster(&page, idx, tuning, policy)?;
        if used_indexed {
            indexed += 1;
        } else {
            jpeg += 1;
        }
        payloads.push(payload);
    }
    let bytes = build_raster_pdf(&payloads)?;
    Ok((bytes, indexed, jpeg))
}

struct CandidateOutcome {
    bytes: Vec<u8>,
    indexed: u32,
    jpeg: u32,
    dup_removed: u32,
    preserved_vector_text: bool,
    min_patch_ssim: f32,
    used_orig_fallback: bool,
}

struct CompressCtx<'a> {
    pdfium: &'a Pdfium,
    options: &'a CompressOptions,
    policy: &'a SafetyPolicy,
}

impl CompressCtx<'_> {
    fn measure_ssim(&self, orig_doc: &PdfDocument<'_>, bytes: &[u8]) -> ZunResult<f32> {
        let comp_doc = self
            .pdfium
            .load_pdf_from_byte_slice(bytes, None)
            .map_err(|err| ZunError::PdfOpen(format!("SSIM byte load failure: {err}")))?;
        Ok(measure_sample_ssim(orig_doc, &comp_doc, self.policy))
    }
}

fn evaluate_ssim_or_fallback(
    ctx: &CompressCtx<'_>,
    orig_doc: &PdfDocument<'_>,
    orig_bytes: Vec<u8>,
    all_strip_or_scan: bool,
    mut cur: CandidateOutcome,
) -> ZunResult<CandidateOutcome> {
    let orig_len = orig_bytes.len();
    let pages_total = orig_doc.pages().len().max(0) as u32;
    if cur.bytes.len() < orig_len {
        cur.min_patch_ssim = ctx.measure_ssim(orig_doc, &cur.bytes)?;
    }
    if cur.bytes.len() < orig_len
        && cur.min_patch_ssim < ctx.options.min_ssim
        && all_strip_or_scan
        && ctx.options.preset != CompressPreset::PrintQuality
    {
        let hi_tuning = preset_tuning(CompressPreset::PrintQuality);
        let (retry_bytes, idx_cnt, jpg_cnt) =
            run_raster_compress_pass(orig_doc, pages_total, &hi_tuning, ctx.policy)?;
        if retry_bytes.len() < orig_len {
            let retry_ssim = ctx.measure_ssim(orig_doc, &retry_bytes)?;
            if retry_ssim >= cur.min_patch_ssim {
                cur.bytes = retry_bytes;
                cur.indexed = idx_cnt;
                cur.jpeg = jpg_cnt;
                cur.min_patch_ssim = retry_ssim;
            }
        }
    }
    if cur.bytes.len() >= orig_len || cur.min_patch_ssim < ctx.options.min_ssim {
        return Ok(CandidateOutcome {
            bytes: orig_bytes,
            indexed: 0,
            jpeg: 0,
            dup_removed: 0,
            preserved_vector_text: true,
            min_patch_ssim: 1.0,
            used_orig_fallback: true,
        });
    }
    Ok(cur)
}

/// 4-Stage safe PDF compression: strip-stitch CAD Indexed Flate + vector-preserving structural pass + SSIM guardrail.
pub fn compress_pdf_safe(
    pdfium: &Pdfium,
    input: &Path,
    password: Option<&str>,
    options: &CompressOptions,
    output: &Path,
) -> ZunResult<CompressReport> {
    let orig_bytes = std::fs::read(input)?;
    let orig_len = orig_bytes.len();
    let policy = SafetyPolicy {
        max_tile_bytes: 64 * 1024 * 1024,
        ..SafetyPolicy::default()
    };
    let tuning = preset_tuning(options.preset);
    let orig_doc = open_document_path(pdfium, input, password)?;
    let pages_total = orig_doc.pages().len().max(0) as u32;
    if pages_total == 0 {
        return Err(ZunError::InvalidArgument(
            "Cannot compress a zero-page PDF".to_string(),
        ));
    }
    let all_strip_or_scan = is_all_strip_or_scan(&orig_doc, pages_total)?;
    let initial = if all_strip_or_scan {
        let (bytes, indexed, jpeg) =
            run_raster_compress_pass(&orig_doc, pages_total, &tuning, &policy)?;
        CandidateOutcome {
            bytes,
            indexed,
            jpeg,
            dup_removed: 0,
            preserved_vector_text: false,
            min_patch_ssim: 1.0,
            used_orig_fallback: false,
        }
    } else {
        let loaded = match password {
            Some(pw) => load_document_tolerant(input, &[pw])?,
            None => load_document_tolerant(input, &[])?,
        };
        let mut sdoc = loaded.doc;
        let stats = compress_structural_doc(&mut sdoc, options.strip_metadata)?;
        let jpeg = recompress_oversized_rgb_streams(&mut sdoc, tuning.jpeg_quality);
        CandidateOutcome {
            bytes: save_compact_pdf(&mut sdoc)?,
            indexed: 0,
            jpeg,
            dup_removed: stats.duplicate_streams_removed,
            preserved_vector_text: true,
            min_patch_ssim: 1.0,
            used_orig_fallback: false,
        }
    };
    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let temp_path = temp_output_path(output);
    let mut temp_guard = TempFileGuard::new(temp_path.clone());
    let ctx = CompressCtx {
        pdfium,
        options,
        policy: &policy,
    };
    let final_out = evaluate_ssim_or_fallback(
        &ctx,
        &orig_doc,
        orig_bytes.clone(),
        all_strip_or_scan,
        initial,
    )?;
    let out_bytes = if final_out.used_orig_fallback {
        final_out.bytes
    } else {
        let reencrypted = maybe_reencrypt_source(final_out.bytes, input, password)?;
        if reencrypted.len() > orig_len {
            orig_bytes
        } else {
            reencrypted
        }
    };
    std::fs::write(&temp_path, &out_bytes)?;
    drop(orig_doc);
    atomic_replace_file(&temp_path, output)?;
    temp_guard.disarm();
    let compressed_len = out_bytes.len();
    let reduction_pct = if orig_len > 0 {
        ((orig_len.saturating_sub(compressed_len)) as f32 / orig_len as f32) * 100.0
    } else {
        0.0
    };
    Ok(CompressReport {
        original_mb: orig_len as f64 / (1024.0 * 1024.0),
        compressed_mb: compressed_len as f64 / (1024.0 * 1024.0),
        reduction_pct,
        pages_total,
        pages_stitched_indexed: final_out.indexed,
        pages_jpeg_recompressed: final_out.jpeg,
        duplicate_streams_removed: final_out.dup_removed,
        min_patch_ssim: final_out.min_patch_ssim,
        preserved_vector_text: final_out.preserved_vector_text,
    })
}

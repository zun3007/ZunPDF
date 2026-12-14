//! OCR preprocessing: scan detection, 4-way orientation, deskew, and A3/A1 sliding-window tiling.

use image::imageops::{rotate90, rotate180, rotate270};
use image::{DynamicImage, GrayImage, Rgba, RgbaImage};
use zunpdf_core::{OcrTextBlock, PageMetrics, PdfRect};

/// Rectangular crop window inside a rendered high-DPI page bitmap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileWindow {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Detect whether a page needs OCR using 2D union raster coverage and `CMap` sanity.
#[must_use]
pub fn page_needs_ocr(metrics: &PageMetrics, extracted_text: &str) -> bool {
    let mut valid_chars = 0_usize;
    let mut total_non_ws = 0_usize;
    for ch in extracted_text.chars() {
        if ch.is_whitespace() {
            continue;
        }
        total_non_ws += 1;
        if ch != '\u{FFFD}' && !('\u{E000}'..='\u{F8FF}').contains(&ch) && !ch.is_control() {
            valid_chars += 1;
        }
    }
    let garbled_ratio = if total_non_ws > 0 {
        (total_non_ws - valid_chars) as f32 / total_non_ws as f32
    } else {
        0.0
    };
    let partial_scan = valid_chars == 0 && metrics.union_img_coverage >= 0.20;
    let raster_scan =
        valid_chars < 15 && (metrics.union_img_coverage >= 0.70 || metrics.is_strip_sliced);
    let hybrid_scan = valid_chars < 120 && metrics.union_img_coverage >= 0.85;
    partial_scan || raster_scan || hybrid_scan || (total_non_ws >= 10 && garbled_ratio > 0.35)
}

fn projection_variances(gray: &GrayImage) -> (f64, f64, f64, f64, f64, f64) {
    let (w, h) = gray.dimensions();
    if w < 8 || h < 8 {
        return (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    }
    let step_x = (w / 160).max(1);
    let step_y = (h / 160).max(1);
    let mut row_sums = vec![0.0_f64; (h / step_y) as usize + 1];
    let mut col_sums = vec![0.0_f64; (w / step_x) as usize + 1];
    let mut top_ink = 0.0_f64;
    let mut bottom_ink = 0.0_f64;
    let mut left_ink = 0.0_f64;
    let mut right_ink = 0.0_f64;

    for y in (0..h).step_by(step_y as usize) {
        let ry = (y / step_y) as usize;
        for x in (0..w).step_by(step_x as usize) {
            let cx = (x / step_x) as usize;
            let ink = f64::from(255_u8.saturating_sub(gray.get_pixel(x, y).0[0])) / 255.0;
            if ink > 0.18 {
                if let Some(slot) = row_sums.get_mut(ry) {
                    *slot += ink;
                }
                if let Some(slot) = col_sums.get_mut(cx) {
                    *slot += ink;
                }
                if y < h / 2 {
                    top_ink += ink;
                } else {
                    bottom_ink += ink;
                }
                if x < w / 2 {
                    left_ink += ink;
                } else {
                    right_ink += ink;
                }
            }
        }
    }

    (
        slice_variance(&row_sums),
        slice_variance(&col_sums),
        top_ink,
        bottom_ink,
        left_ink,
        right_ink,
    )
}

fn slice_variance(vals: &[f64]) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    let mean = vals.iter().sum::<f64>() / vals.len() as f64;
    vals.iter()
        .map(|v| {
            let d = *v - mean;
            d * d
        })
        .sum::<f64>()
        / vals.len() as f64
}

/// Estimate clockwise rotation (`0 / 90 / 180 / 270`) needed to bring horizontal text upright.
#[must_use]
pub fn estimate_orientation_4way(gray: &GrayImage) -> u16 {
    let (row_var, col_var, top_ink, bottom_ink, left_ink, right_ink) = projection_variances(gray);
    if row_var + col_var < 1e-4 {
        return 0;
    }
    if col_var > row_var * 1.35 {
        if left_ink > right_ink * 1.35 {
            return 90;
        }
        return 270;
    }
    // Require extreme bottom-heavy asymmetry before rotating 180°, avoiding false flips on upright invoices.
    if bottom_ink > top_ink * 3.0 && top_ink > 1.0 && row_var > col_var * 1.35 {
        return 180;
    }
    0
}

/// Rotate dynamic RGBA image clockwise by `0 / 90 / 180 / 270` degrees.
#[must_use]
pub fn rotate_dynamic_cw(img: &DynamicImage, deg: u16) -> DynamicImage {
    match deg % 360 {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => img.clone(),
    }
}

fn bilinear_sample_rgba(src: &RgbaImage, sx: f64, sy: f64) -> Rgba<u8> {
    let (w, h) = src.dimensions();
    if w == 0
        || h == 0
        || !sx.is_finite()
        || !sy.is_finite()
        || sx < 0.0
        || sy < 0.0
        || sx >= f64::from(w)
        || sy >= f64::from(h)
    {
        return Rgba([255, 255, 255, 255]);
    }
    let x0 = (sx.floor() as u32).min(w - 1);
    let y0 = (sy.floor() as u32).min(h - 1);
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = sx - f64::from(x0);
    let fy = sy - f64::from(y0);
    let p00 = src.get_pixel(x0, y0).0;
    let p10 = src.get_pixel(x1, y0).0;
    let p01 = src.get_pixel(x0, y1).0;
    let p11 = src.get_pixel(x1, y1).0;
    let mut out = [255_u8; 4];
    for c in 0..4 {
        let top = f64::from(p00[c]) * (1.0 - fx) + f64::from(p10[c]) * fx;
        let bot = f64::from(p01[c]) * (1.0 - fx) + f64::from(p11[c]) * fx;
        let val = top * (1.0 - fy) + bot * fy;
        out[c] = val.round().clamp(0.0, 255.0) as u8;
    }
    Rgba(out)
}

/// Apply bilinear deskew rotation around image center with white fill for angles >= `0.5` degrees.
#[must_use]
pub fn deskew_dynamic_deg(img: &DynamicImage, skew_deg: f32) -> DynamicImage {
    if !skew_deg.is_finite() || skew_deg.abs() < 0.5 || img.width() == 0 || img.height() == 0 {
        return img.clone();
    }
    let src = img.to_rgba8();
    let (w, h) = src.dimensions();
    let mut dst = RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 255]));
    let cx = f64::from(w) * 0.5;
    let cy = f64::from(h) * 0.5;
    let rad = f64::from((-skew_deg).to_radians());
    let (sin_a, cos_a) = rad.sin_cos();

    for dy in 0..h {
        let fy = f64::from(dy) - cy;
        for dx in 0..w {
            let fx = f64::from(dx) - cx;
            let sx = fx * cos_a - fy * sin_a + cx;
            let sy = fx * sin_a + fy * cos_a + cy;
            dst.put_pixel(dx, dy, bilinear_sample_rgba(&src, sx, sy));
        }
    }
    DynamicImage::ImageRgba8(dst)
}

/// Map pixel box from oriented/deskewed image back into original PDF page `MediaBox` points.
#[must_use]
pub fn map_oriented_px_to_media_pt(
    px_box: [f32; 4],
    oriented_w: f32,
    oriented_h: f32,
    rot_deg: u16,
    skew_deg: f32,
    media_box: PdfRect,
) -> [f32; 4] {
    let w_safe = oriented_w.max(1.0);
    let h_safe = oriented_h.max(1.0);
    let corners_px = [
        (px_box[0], px_box[1]),
        (px_box[2], px_box[1]),
        (px_box[2], px_box[3]),
        (px_box[0], px_box[3]),
    ];
    let rad = if skew_deg.is_finite() && skew_deg.abs() >= 0.5 {
        (-skew_deg).to_radians()
    } else {
        0.0
    };
    let (sin_a, cos_a) = rad.sin_cos();
    let cx = w_safe * 0.5;
    let cy = h_safe * 0.5;

    let mut min_u = f32::MAX;
    let mut max_u = f32::MIN;
    let mut min_v = f32::MAX;
    let mut max_v = f32::MIN;

    for (dx, dy) in corners_px {
        let fx = dx - cx;
        let fy = dy - cy;
        let sx = (fx * cos_a - fy * sin_a + cx).clamp(0.0, w_safe);
        let sy = (fx * sin_a + fy * cos_a + cy).clamp(0.0, h_safe);
        let nu = sx / w_safe;
        let nv = sy / h_safe;
        let (orig_u, orig_v) = match rot_deg % 360 {
            90 => (nv, 1.0 - nu),
            180 => (1.0 - nu, 1.0 - nv),
            270 => (1.0 - nv, nu),
            _ => (nu, nv),
        };
        min_u = min_u.min(orig_u);
        max_u = max_u.max(orig_u);
        min_v = min_v.min(orig_v);
        max_v = max_v.max(orig_v);
    }

    let llx = media_box.left + min_u.clamp(0.0, 1.0) * media_box.width();
    let urx = media_box.left + max_u.clamp(0.0, 1.0) * media_box.width();
    let ury = media_box.top - min_v.clamp(0.0, 1.0) * media_box.height();
    let lly = media_box.top - max_v.clamp(0.0, 1.0) * media_box.height();
    [llx.min(urx), lly.min(ury), llx.max(urx), lly.max(ury)]
}

/// Rotate grayscale image clockwise by `0 / 90 / 180 / 270` degrees.
#[must_use]
pub fn rotate_gray_cw(gray: &GrayImage, deg: u16) -> GrayImage {
    match deg % 360 {
        90 => rotate90(gray),
        180 => rotate180(gray),
        270 => rotate270(gray),
        _ => gray.clone(),
    }
}

fn projection_score_at_angle(gray: &GrayImage, angle_deg: f32) -> f64 {
    let (w, h) = gray.dimensions();
    if w < 16 || h < 16 {
        return 0.0;
    }
    let rad = f64::from(angle_deg.to_radians());
    let (sin_a, cos_a) = rad.sin_cos();
    let cx = f64::from(w) * 0.5;
    let cy = f64::from(h) * 0.5;
    let step = (w.max(h) / 140).max(1) as usize;
    let bins = 140_usize;
    let mut row_hist = vec![0.0_f64; bins];
    let h_f = f64::from(h);

    for y in (0..h).step_by(step) {
        let dy = f64::from(y) - cy;
        for x in (0..w).step_by(step) {
            let ink = f64::from(255_u8.saturating_sub(gray.get_pixel(x, y).0[0]));
            if ink < 40.0 {
                continue;
            }
            let ry = (f64::from(x) - cx) * sin_a + dy * cos_a + cy;
            if ry >= 0.0 && ry < h_f {
                let bin = ((ry / h_f) * bins as f64) as usize;
                if let Some(slot) = row_hist.get_mut(bin.min(bins - 1)) {
                    *slot += ink;
                }
            }
        }
    }
    slice_variance(&row_hist)
}

/// Estimate fine skew angle in degrees over `[-12.0, +12.0]` for scanned pages.
#[must_use]
pub fn estimate_skew_angle_deg(gray: &GrayImage) -> f32 {
    let mut best_deg = 0.0_f32;
    let mut best_score = projection_score_at_angle(gray, 0.0);
    for step in -24..=24 {
        let deg = step as f32 * 0.5;
        let s = projection_score_at_angle(gray, deg);
        if s > best_score * 1.01 {
            best_score = s;
            best_deg = deg;
        }
    }
    best_deg
}

/// Generate overlapping square tiles (`1536px` with `128px` overlap) for large CAD/A3/A1 sheets.
#[must_use]
pub fn generate_sliding_tiles(
    width: u32,
    height: u32,
    tile_size: u32,
    overlap: u32,
) -> Vec<TileWindow> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    if width <= tile_size && height <= tile_size {
        return vec![TileWindow {
            x: 0,
            y: 0,
            width,
            height,
        }];
    }
    let eff_tile = tile_size.max(256);
    let stride = eff_tile.saturating_sub(overlap.min(eff_tile / 2)).max(64);
    let xs = axis_starts(width, eff_tile, stride);
    let ys = axis_starts(height, eff_tile, stride);
    let mut out = Vec::with_capacity(xs.len() * ys.len());
    for y in &ys {
        for x in &xs {
            out.push(TileWindow {
                x: *x,
                y: *y,
                width: (width - *x).min(eff_tile),
                height: (height - *y).min(eff_tile),
            });
        }
    }
    out
}

fn axis_starts(total: u32, tile: u32, stride: u32) -> Vec<u32> {
    if total <= tile {
        return vec![0];
    }
    let mut starts = Vec::new();
    let mut pos = 0_u32;
    loop {
        if pos.saturating_add(tile) >= total {
            starts.push(total.saturating_sub(tile));
            break;
        }
        starts.push(pos);
        pos = pos.saturating_add(stride);
    }
    starts
}

fn rect_iou_and_ios(a: &[f32; 4], b: &[f32; 4]) -> (f32, f32) {
    let x1 = a[0].max(b[0]);
    let y1 = a[1].max(b[1]);
    let x2 = a[2].min(b[2]);
    let y2 = a[3].min(b[3]);
    let inter = (x2 - x1).max(0.0) * (y2 - y1).max(0.0);
    if inter <= 0.0 {
        return (0.0, 0.0);
    }
    let area_a = ((a[2] - a[0]).max(0.0)) * ((a[3] - a[1]).max(0.0));
    let area_b = ((b[2] - b[0]).max(0.0)) * ((b[3] - b[1]).max(0.0));
    let union = area_a + area_b - inter;
    let min_area = area_a.min(area_b);
    let iou = if union <= 1e-6 { 0.0 } else { inter / union };
    let ios = if min_area <= 1e-6 {
        0.0
    } else {
        inter / min_area
    };
    (iou, ios)
}

/// Deduplicate overlapping OCR boxes across tile boundaries and sort into visual reading order.
#[must_use]
pub fn merge_tile_boxes_nms(mut boxes: Vec<OcrTextBlock>, iou_threshold: f32) -> Vec<OcrTextBlock> {
    // Prefer full uncut lines spanning tile seams over shorter high-confidence partial crops.
    boxes.sort_by(|a, b| {
        let aw = (a.bbox_pt[2] - a.bbox_pt[0]).abs().max(1.0);
        let bw = (b.bbox_pt[2] - b.bbox_pt[0]).abs().max(1.0);
        let a_score = a.confidence * aw.sqrt();
        let b_score = b.confidence * bw.sqrt();
        b_score.total_cmp(&a_score)
    });
    let mut kept: Vec<OcrTextBlock> = Vec::with_capacity(boxes.len());
    for cand in boxes {
        let cand_h = (cand.bbox_pt[3] - cand.bbox_pt[1]).abs().max(0.5);
        let dup = kept.iter().any(|k| {
            let (iou, ios) = rect_iou_and_ios(&k.bbox_pt, &cand.bbox_pt);
            let k_h = (k.bbox_pt[3] - k.bbox_pt[1]).abs().max(0.5);
            let height_ratio = cand_h.min(k_h) / cand_h.max(k_h);
            iou >= iou_threshold || (ios >= 0.75 && height_ratio >= 0.55)
        });
        if !dup {
            kept.push(cand);
        }
    }
    // Sort strictly by Y-mid descending, partition into horizontal bands, then sort each band by X.
    kept.sort_by(|a, b| {
        let ay_mid = f32::midpoint(a.bbox_pt[1], a.bbox_pt[3]);
        let by_mid = f32::midpoint(b.bbox_pt[1], b.bbox_pt[3]);
        by_mid.total_cmp(&ay_mid)
    });
    let mut ordered = Vec::with_capacity(kept.len());
    let mut band_start = 0;
    while band_start < kept.len() {
        let anchor_y = f32::midpoint(kept[band_start].bbox_pt[1], kept[band_start].bbox_pt[3]);
        let anchor_h = (kept[band_start].bbox_pt[3] - kept[band_start].bbox_pt[1]).abs();
        let mut band_end = band_start + 1;
        while band_end < kept.len() {
            let cur_y = f32::midpoint(kept[band_end].bbox_pt[1], kept[band_end].bbox_pt[3]);
            let cur_h = (kept[band_end].bbox_pt[3] - kept[band_end].bbox_pt[1]).abs();
            let band_tol = anchor_h.min(cur_h).max(6.0) * 0.55;
            if (anchor_y - cur_y).abs() <= band_tol {
                band_end += 1;
            } else {
                break;
            }
        }
        kept[band_start..band_end].sort_by(|a, b| a.bbox_pt[0].total_cmp(&b.bbox_pt[0]));
        ordered.extend(kept[band_start..band_end].iter().cloned());
        band_start = band_end;
    }
    ordered
}

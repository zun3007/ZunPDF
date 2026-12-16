//! Recognition crop padding, P90 background normalization, border-safe auto-inversion,
//! ruling-line filtering, tight ink bounds, and pixel word-box segmentation.

use image::{Rgb, RgbImage, imageops};

use crate::raster_lines::RasterLinesPx;

#[inline]
fn rgb_luma(p: [u8; 3]) -> u8 {
    ((u16::from(p[0]) * 77 + u16::from(p[1]) * 150 + u16::from(p[2]) * 29 + 128) >> 8) as u8
}

fn luma_percentile(img: &RgbImage, pct: u32) -> u8 {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return 255;
    }
    let mut hist = [0_u32; 256];
    let mut total = 0_u32;
    for y in 0..h {
        for x in 0..w {
            hist[usize::from(rgb_luma(img.get_pixel(x, y).0))] += 1;
            total += 1;
        }
    }
    percentile_from_hist(&hist, total, pct)
}

fn percentile_from_hist(hist: &[u32; 256], total: u32, pct: u32) -> u8 {
    if total == 0 {
        return 255;
    }
    let target = ((u64::from(total) * u64::from(pct.min(100))) / 100).max(1);
    let mut acc = 0_u64;
    for (luma, &cnt) in hist.iter().enumerate() {
        acc += u64::from(cnt);
        if acc >= target {
            return luma as u8;
        }
    }
    255
}

/// Estimate background paper brightness (85th percentile luma) of a cropped text line.
#[must_use]
pub fn compute_paper_p85_luma(img: &RgbImage) -> u8 {
    luma_percentile(img, 85)
}

/// Invert light-on-dark crops by sampling the interior `20%..80%` perimeter band rather than
/// outer 1px borders (which often touch black horizontal table rules on white paper).
pub fn auto_invert_if_dark_border(img: &mut RgbImage) {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return;
    }
    let (x0, x1) = if w >= 10 {
        (w / 5, (w * 4) / 5 - 1)
    } else {
        (0, w - 1)
    };
    let (y0, y1) = if h >= 10 {
        (h / 5, (h * 4) / 5 - 1)
    } else {
        (0, h - 1)
    };
    let mut hist = [0_u32; 256];
    let mut total = 0_u32;
    for x in x0..=x1 {
        hist[usize::from(rgb_luma(img.get_pixel(x, y0).0))] += 1;
        hist[usize::from(rgb_luma(img.get_pixel(x, y1).0))] += 1;
        total += 2;
    }
    for y in y0..=y1 {
        hist[usize::from(rgb_luma(img.get_pixel(x0, y).0))] += 1;
        hist[usize::from(rgb_luma(img.get_pixel(x1, y).0))] += 1;
        total += 2;
    }
    if percentile_from_hist(&hist, total, 65) < 110 {
        imageops::colorops::invert(img);
    }
}

/// Normalize aged/gray paper background toward white using the 90th-percentile luminance.
pub fn normalize_rec_crop_p90(img: &mut RgbImage) {
    let p90 = luma_percentile(img, 90);
    if !(110..252).contains(&p90) {
        return;
    }
    let gain = (255.0 / f32::from(p90)).clamp(1.0, 2.3);
    for px in img.pixels_mut() {
        px.0[0] = (f32::from(px.0[0]) * gain).round().clamp(0.0, 255.0) as u8;
        px.0[1] = (f32::from(px.0[1]) * gain).round().clamp(0.0, 255.0) as u8;
        px.0[2] = (f32::from(px.0[2]) * gain).round().clamp(0.0, 255.0) as u8;
    }
}

fn col_strip_mean_luma(img: &RgbImage, x: u32, y_lo: u32, y_hi: u32) -> u8 {
    let w = img.width();
    let bx0 = x.saturating_sub(1);
    let bx1 = (x + 1).min(w - 1);
    let (mut sum, mut cnt) = (0_u64, 0_u64);
    for y in y_lo..y_hi {
        for bx in bx0..=bx1 {
            sum += u64::from(rgb_luma(img.get_pixel(bx, y).0));
            cnt += 1;
        }
    }
    sum.checked_div(cnt).map_or(0, |v| v as u8)
}

/// Locate the cleanest inter-word vertical gap near `ideal_x` using dynamic `paper_p85 - 14`
/// over the interior `1/6..5/6` vertical band (ignoring top/bottom horizontal table borders).
#[must_use]
pub fn find_best_word_gap_x(img: &RgbImage, win_lo: u32, win_hi: u32, ideal_x: u32) -> Option<u32> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 || win_lo > win_hi {
        return None;
    }
    let paper_p85 = compute_paper_p85_luma(img);
    let gap_thresh = paper_p85.saturating_sub(14).max(80);
    let (y_lo, y_hi) = if h >= 6 { (h / 6, (h * 5) / 6) } else { (0, h) };
    let lo = win_lo.min(w - 1);
    let hi = win_hi.max(lo).min(w - 1);
    let mut best: Option<(u32, u32, u8)> = None;

    for x in lo..=hi {
        let mean_luma = col_strip_mean_luma(img, x, y_lo, y_hi);
        if mean_luma >= gap_thresh {
            let dist = x.abs_diff(ideal_x);
            let better = best.is_none_or(|(b_dist, _, b_luma)| {
                dist < b_dist || (dist == b_dist && mean_luma > b_luma)
            });
            if better {
                best = Some((dist, x, mean_luma));
            }
        }
    }
    best.map(|(_, x, _)| x)
}

/// Build recognition crop bounds from a detection box, keeping `+0.32 * h` asymmetric bottom
/// padding for Vietnamese underdots (`ự, ệ, ộ`) while stopping before lower horizontal table rules.
#[must_use]
pub fn compute_rec_crop_box(
    det_box: [u32; 4],
    img_w: u32,
    img_h: u32,
    lines: Option<&RasterLinesPx>,
) -> [u32; 4] {
    let px0 = det_box[0].min(img_w);
    let py0 = det_box[1].min(img_h);
    let px1 = det_box[2].min(img_w).max(px0);
    let det_py1 = det_box[3].min(img_h).max(py0);
    let h = det_py1.saturating_sub(py0).max(1);
    let extra_bot = (0.32 * h as f32).round().max(2.0) as u32;
    let mut py1 = det_py1.saturating_add(extra_bot).min(img_h);

    if let Some(table_lines) = lines {
        let box_w = px1.saturating_sub(px0).max(1) as f32;
        let mid_y = py0 as f32 + h as f32 * 0.6;
        for hline in &table_lines.horizontal {
            let ox = hline.x1.min(px1 as f32) - hline.x0.max(px0 as f32);
            if ox >= box_w * 0.25 && hline.y0 > mid_y && hline.y1 >= det_py1 as f32 {
                let stop_y = (hline.y0.floor().max(0.0) as u32).max(det_py1);
                py1 = py1.min(stop_y);
            }
        }
    }
    [px0, py0, px1, py1]
}

fn longest_run_in_row(mask: &[bool], w: usize, y: usize) -> usize {
    let row = &mask[y * w..(y + 1) * w];
    longest_1d_run(row)
}

fn longest_run_in_col(mask: &[bool], w: usize, h: usize, x: usize) -> usize {
    let mut best = 0_usize;
    let mut cur = 0_usize;
    let mut gap = 0_usize;
    for y in 0..h {
        if mask[y * w + x] {
            cur += 1 + gap;
            gap = 0;
            best = best.max(cur);
        } else if cur > 0 && gap == 0 {
            gap = 1;
        } else {
            cur = 0;
            gap = 0;
        }
    }
    best
}

fn longest_1d_run(line: &[bool]) -> usize {
    let mut best = 0_usize;
    let mut cur = 0_usize;
    let mut gap = 0_usize;
    for &on in line {
        if on {
            cur += 1 + gap;
            gap = 0;
            best = best.max(cur);
        } else if cur > 0 && gap == 0 {
            gap = 1;
        } else {
            cur = 0;
            gap = 0;
        }
    }
    best
}

fn strip_border_rules(mask: &mut [bool], uw: usize, uh: usize) {
    if uw >= 12 {
        let min_rule_w = (uw * 3) / 4;
        let wide_rule_w = (uw * 88) / 100;
        let band_h = (uh / 4).max(3).min(uh);
        for y in 0..uh {
            let in_border = y < band_h || y >= uh.saturating_sub(band_h);
            let thresh = if in_border {
                min_rule_w
            } else if uw >= 48 {
                wide_rule_w
            } else {
                continue;
            };
            if longest_run_in_row(mask, uw, y) > thresh {
                mask[y * uw..(y + 1) * uw].fill(false);
            }
        }
    }
    if uh >= 8 {
        let min_rule_h = (uh * 3) / 4;
        let border_w = (uw / 8).max(4).min(uw);
        for x in 0..uw {
            if (x < border_w || x >= uw.saturating_sub(border_w))
                && longest_run_in_col(mask, uw, uh, x) > min_rule_h
            {
                for y in 0..uh {
                    mask[y * uw + x] = false;
                }
            }
        }
    }
}

fn build_filtered_ink_mask(crop: &RgbImage) -> Vec<bool> {
    let mut work = crop.clone();
    auto_invert_if_dark_border(&mut work);
    let (w, h) = work.dimensions();
    let (uw, uh) = (w as usize, h as usize);
    let p85 = compute_paper_p85_luma(&work);
    let ink_thresh = p85.saturating_sub(28).clamp(60, 200);

    let mut mask = vec![false; uw * uh];
    for y in 0..uh {
        for x in 0..uw {
            mask[y * uw + x] = rgb_luma(work.get_pixel(x as u32, y as u32).0) < ink_thresh;
        }
    }
    strip_border_rules(&mut mask, uw, uh);
    mask
}

/// Filter border ruling lines (`> 75%` crop width/height) and extract tight ink bounds
/// plus exact per-word bounding boxes in `oriented_px` coordinates.
#[must_use]
pub fn extract_tight_ink_and_word_boxes(
    crop: &RgbImage,
    origin_px: (u32, u32),
) -> ([f32; 4], Vec<[f32; 4]>) {
    let (w, h) = crop.dimensions();
    let fallback = [
        origin_px.0 as f32,
        origin_px.1 as f32,
        (origin_px.0 + w) as f32,
        (origin_px.1 + h) as f32,
    ];
    if w == 0 || h == 0 {
        return (fallback, Vec::new());
    }
    let (uw, uh) = (w as usize, h as usize);
    let mask = build_filtered_ink_mask(crop);

    let (mut min_x, mut min_y) = (uw, uh);
    let (mut max_x, mut max_y) = (0_usize, 0_usize);
    let mut has_ink = false;
    let mut col_ink = vec![false; uw];

    for y in 0..uh {
        for x in 0..uw {
            if mask[y * uw + x] {
                has_ink = true;
                col_ink[x] = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if !has_ink {
        return (fallback, Vec::new());
    }

    let tight_px = [
        (origin_px.0 as usize + min_x) as f32,
        (origin_px.1 as usize + min_y) as f32,
        (origin_px.0 as usize + max_x + 1) as f32,
        (origin_px.1 as usize + max_y + 1) as f32,
    ];

    let tight_h = (max_y - min_y + 1) as f32;
    let word_gap = (tight_h * 0.22).round().clamp(3.0, 18.0) as usize;
    let word_boxes = segment_word_boxes(&mask, &col_ink, uw, (min_y, max_y), origin_px, word_gap);
    (tight_px, word_boxes)
}

fn segment_word_boxes(
    mask: &[bool],
    col_ink: &[bool],
    uw: usize,
    y_bounds: (usize, usize),
    origin_px: (u32, u32),
    word_gap: usize,
) -> Vec<[f32; 4]> {
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut x = 0_usize;
    while x < uw {
        if !col_ink[x] {
            x += 1;
            continue;
        }
        let start = x;
        let mut end = x;
        let mut gap = 0_usize;
        x += 1;
        while x < uw {
            if col_ink[x] {
                end = x;
                gap = 0;
            } else {
                gap += 1;
                if gap >= word_gap {
                    break;
                }
            }
            x += 1;
        }
        spans.push((start, end));
    }

    let mut boxes = Vec::with_capacity(spans.len());
    for (wx0, wx1) in spans {
        let (mut wy0, mut wy1) = (y_bounds.1, y_bounds.0);
        for y in y_bounds.0..=y_bounds.1 {
            if (wx0..=wx1).any(|cx| mask[y * uw + cx]) {
                wy0 = wy0.min(y);
                wy1 = wy1.max(y);
            }
        }
        if wy1 >= wy0 {
            boxes.push([
                (origin_px.0 as usize + wx0) as f32,
                (origin_px.1 as usize + wy0) as f32,
                (origin_px.0 as usize + wx1 + 1) as f32,
                (origin_px.1 as usize + wy1 + 1) as f32,
            ]);
        }
    }
    boxes
}

/// Crop `[x0..x1]` from `src` and pad right edge to `[32..=max_rec_width]` with white background.
#[must_use]
pub fn pad_chunk_rgb(src: &RgbImage, x0: u32, x1: u32, max_rec_width: u32) -> RgbImage {
    let (src_w, h) = src.dimensions();
    let max_w = max_rec_width.max(32);
    let end_x = x1.min(src_w);
    let raw_w = end_x.saturating_sub(x0).min(max_w);
    let pad_w = raw_w.clamp(32, max_w);
    let mut padded = RgbImage::from_pixel(pad_w, h, Rgb([255, 255, 255]));
    for y in 0..h {
        for x in 0..raw_w {
            padded.put_pixel(x, y, *src.get_pixel(x0 + x, y));
        }
    }
    padded
}

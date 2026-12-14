//! Scanned-PDF paper texture synthesis, style estimation, and optical PSF glyph compositing.

use image::{Rgba, RgbaImage};
use pdfium_render::prelude::PdfMatrix;
use zunpdf_core::PdfRect;

/// Visual typography and paper-grain statistics estimated around a scanned text patch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RasterTextStyle {
    pub paper_rgb: [u8; 3],
    pub ink_rgb: [u8; 3],
    pub is_bold: bool,
    pub is_italic: bool,
    pub is_serif: bool,
    pub paper_sigma: f32,
}

/// Map an image pixel coordinate `(px, py)` (top-down) to PDF page `(x, y)` via `img_matrix`.
#[must_use]
pub fn image_px_to_pdf_point(
    img_matrix: &PdfMatrix,
    img_w: u32,
    img_h: u32,
    px: f32,
    py: f32,
) -> (f32, f32) {
    let unit_u = px / img_w.max(1) as f32;
    let unit_v = 1.0 - (py / img_h.max(1) as f32);
    (
        img_matrix.a() * unit_u + img_matrix.c() * unit_v + img_matrix.e(),
        img_matrix.b() * unit_u + img_matrix.d() * unit_v + img_matrix.f(),
    )
}

/// Invert a 2x2 affine image CTM to map a PDF-point `rect` into clamped image pixel bounds `(x0, y0, x1, y1)`.
#[must_use]
pub fn pdf_rect_to_image_px_box(
    img_matrix: &PdfMatrix,
    img_w: u32,
    img_h: u32,
    rect: PdfRect,
) -> Option<(u32, u32, u32, u32)> {
    let (ma, mb, mc, md) = (
        img_matrix.a(),
        img_matrix.b(),
        img_matrix.c(),
        img_matrix.d(),
    );
    let det = ma * md - mb * mc;
    if img_w == 0 || img_h == 0 || !det.is_finite() || det.abs() < 1e-8 {
        return None;
    }
    let corners = [
        (rect.left, rect.bottom),
        (rect.right, rect.bottom),
        (rect.left, rect.top),
        (rect.right, rect.top),
    ];
    let (mut min_col, mut max_col) = (f32::INFINITY, f32::NEG_INFINITY);
    let (mut min_row, mut max_row) = (f32::INFINITY, f32::NEG_INFINITY);
    for (x, y) in corners {
        let (dx, dy) = (x - img_matrix.e(), y - img_matrix.f());
        let px = ((md * dx - mc * dy) / det) * img_w as f32;
        let py = (1.0 - ((-mb * dx + ma * dy) / det)) * img_h as f32;
        (min_col, max_col) = (min_col.min(px), max_col.max(px));
        (min_row, max_row) = (min_row.min(py), max_row.max(py));
    }
    let (x0, y0) = (
        (min_col.floor().max(0.0) as u32).min(img_w),
        (min_row.floor().max(0.0) as u32).min(img_h),
    );
    let (x1, y1) = (
        (max_col.ceil().max(0.0) as u32).min(img_w),
        (max_row.ceil().max(0.0) as u32).min(img_h),
    );
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1, y1))
}

fn luma_rgb(rgb: [u8; 3]) -> u8 {
    ((299_u32 * u32::from(rgb[0]) + 587 * u32::from(rgb[1]) + 114 * u32::from(rgb[2])) / 1000) as u8
}

fn median_rgb(hists: &[[u32; 256]; 3], count: u32, fallback: [u8; 3]) -> [u8; 3] {
    if count == 0 {
        return fallback;
    }
    let target = count / 2;
    let mut out = fallback;
    for ch in 0..3 {
        let mut acc = 0_u32;
        if let Some((val, _)) = hists[ch].iter().enumerate().find(|&(_, &cnt)| {
            acc += cnt;
            acc > target
        }) {
            out[ch] = val as u8;
        }
    }
    out
}

fn clamp_box(img: &RgbaImage, b: (u32, u32, u32, u32)) -> Option<(u32, u32, u32, u32)> {
    let (x0, y0) = (b.0.min(img.width()), b.1.min(img.height()));
    let (x1, y1) = (b.2.min(img.width()), b.3.min(img.height()));
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1, y1))
}

fn sample_outer_ring_paper(img: &RgbaImage, box_px: (u32, u32, u32, u32)) -> ([u8; 3], f32) {
    let (x0, y0, x1, y1) = box_px;
    let (rx0, ry0) = (x0.saturating_sub(4), y0.saturating_sub(4));
    let (rx1, ry1) = (
        x1.saturating_add(4).min(img.width()),
        y1.saturating_add(4).min(img.height()),
    );
    let (mut hists, mut luma_sum, mut luma_sq, mut count) =
        ([[0_u32; 256]; 3], 0_u64, 0_u64, 0_u32);
    for py in ry0..ry1 {
        for px in rx0..rx1 {
            if px >= x0 && px < x1 && py >= y0 && py < y1 {
                continue;
            }
            let p = img.get_pixel(px, py).0;
            for ch in 0..3 {
                hists[ch][usize::from(p[ch])] += 1;
            }
            let lum = u64::from(luma_rgb([p[0], p[1], p[2]]));
            luma_sum += lum;
            luma_sq += lum * lum;
            count += 1;
        }
    }
    if count == 0 {
        return ([244, 240, 231], 3.0);
    }
    let mean = luma_sum as f64 / f64::from(count);
    let var = (luma_sq as f64 / f64::from(count) - mean * mean).max(0.0);
    (
        median_rgb(&hists, count, [244, 240, 231]),
        (var.sqrt() as f32).clamp(0.5, 12.0),
    )
}

fn otsu_threshold(img: &RgbaImage, box_px: (u32, u32, u32, u32)) -> u8 {
    let (x0, y0, x1, y1) = box_px;
    let (mut hist, mut total) = ([0_u32; 256], 0_u32);
    for py in y0..y1 {
        for px in x0..x1 {
            let p = img.get_pixel(px, py).0;
            hist[usize::from(luma_rgb([p[0], p[1], p[2]]))] += 1;
            total += 1;
        }
    }
    if total == 0 {
        return 128;
    }
    let sum_all: f64 = hist
        .iter()
        .enumerate()
        .map(|(i, &c)| (i as f64) * f64::from(c))
        .sum();
    let (mut sum_bg, mut bg_weight, total_f) = (0.0_f64, 0.0_f64, f64::from(total));
    let (mut best_var, mut best_t) = (-1.0_f64, 128_u8);
    for (t, &c) in hist.iter().enumerate() {
        bg_weight += f64::from(c);
        let fg_weight = total_f - bg_weight;
        if bg_weight <= 0.0 || fg_weight <= 0.0 {
            continue;
        }
        sum_bg += (t as f64) * f64::from(c);
        let diff = (sum_bg / bg_weight) - ((sum_all - sum_bg) / fg_weight);
        let between = bg_weight * fg_weight * diff * diff;
        if between > best_var {
            (best_var, best_t) = (between, t as u8);
        }
    }
    best_t
}

/// Estimate surrounding paper color, grain noise, Otsu ink RGB, and stroke style for `box_px`.
#[must_use]
pub fn estimate_raster_text_style(
    img: &RgbaImage,
    box_px: (u32, u32, u32, u32),
) -> RasterTextStyle {
    let Some(clamped) = clamp_box(img, box_px) else {
        return RasterTextStyle {
            paper_rgb: [244, 240, 231],
            ink_rgb: [24, 24, 28],
            is_bold: false,
            is_italic: false,
            is_serif: false,
            paper_sigma: 3.0,
        };
    };
    let (paper_rgb, paper_sigma) = sample_outer_ring_paper(img, clamped);
    let threshold = otsu_threshold(img, clamped);
    let (x0, y0, x1, y1) = clamped;
    let dark = luma_rgb(paper_rgb) >= 120;
    let is_fg = |px: u32, py: u32| -> bool {
        let rgb = img.get_pixel(px, py).0;
        let lum = luma_rgb([rgb[0], rgb[1], rgb[2]]);
        if dark {
            lum <= threshold
        } else {
            lum >= threshold
        }
    };
    let (mut hists, mut fg, mut r_diag, mut l_diag) = ([[0_u32; 256]; 3], 0_u32, 0_u32, 0_u32);
    let (mut bands, bh, bw) = ([0_u32; 3], (y1 - y0).max(1), (x1 - x0).max(1));
    for py in y0..y1 {
        let rel_y = py - y0;
        let band = usize::from(rel_y * 5 >= bh) + usize::from(rel_y * 5 >= bh * 4);
        for px in x0..x1 {
            if !is_fg(px, py) {
                continue;
            }
            let pix = img.get_pixel(px, py).0;
            (0..3).for_each(|ch| hists[ch][usize::from(pix[ch])] += 1);
            fg += 1;
            bands[band] += 1;
            if py > y0 && px > x0 && px + 1 < x1 {
                r_diag += u32::from(is_fg(px + 1, py - 1));
                l_diag += u32::from(is_fg(px - 1, py - 1));
            }
        }
    }
    let (ink_rgb, is_bold, is_italic, is_serif) = if fg == 0 {
        ([24, 24, 28], false, false, false)
    } else {
        let (mid, edge) = (
            f64::from(bands[1]) / 3.0,
            f64::from(bands[0] + bands[2]) / 2.0,
        );
        (
            median_rgb(&hists, fg, [24, 24, 28]),
            (f64::from(fg) / f64::from(bw * bh)) > 0.30,
            fg > 20 && r_diag > (l_diag * 3) / 2 && r_diag > fg / 6,
            mid > 1.0 && edge > mid * 1.18,
        )
    };
    RasterTextStyle {
        paper_rgb,
        ink_rgb,
        is_bold,
        is_italic,
        is_serif,
        paper_sigma,
    }
}

fn sample_edge_pixel(img: &RgbaImage, x: i64, y: i64, paper: [u8; 3], max_diff: i16) -> [f32; 3] {
    if x < 0 || y < 0 || x >= i64::from(img.width()) || y >= i64::from(img.height()) {
        return paper.map(f32::from);
    }
    let p = img.get_pixel(x as u32, y as u32).0;
    let close = (0..3).all(|c| (i16::from(p[c]) - i16::from(paper[c])).abs() <= max_diff);
    (if close { [p[0], p[1], p[2]] } else { paper }).map(f32::from)
}

fn hash_unit(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(1_442_695_041));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xFFFF) as f32 / 65535.0
}

fn correlated_paper_noise(px: u32, py: u32, ch: u32, sigma: f32) -> f32 {
    let sum3 =
        |x, y, s| hash_unit(x, y, s) + hash_unit(x, y, s + 26) + hash_unit(x, y, s + 62) - 1.5;
    let (coarse, fine) = (sum3(px / 2, py / 2, ch + 11), sum3(px, py, ch + 101));
    (0.75 * coarse + 0.25 * fine) * 2.0 * sigma
}

/// Heal `box_px` using 4-edge bilinear paper gradient + 2x2-correlated paper-grain noise (`sigma <= 12`).
pub fn inpaint_paper_patch(img: &mut RgbaImage, box_px: (u32, u32, u32, u32), s: &RasterTextStyle) {
    let Some((x0, y0, x1, y1)) = clamp_box(img, box_px) else {
        return;
    };
    let (patch_w, patch_h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let max_d = (s.paper_sigma * 2.5).round().clamp(18.0, 48.0) as i16;
    let (top, bot): (Vec<_>, Vec<_>) = (x0..x1)
        .map(|x| {
            (
                sample_edge_pixel(img, i64::from(x), i64::from(y0) - 2, s.paper_rgb, max_d),
                sample_edge_pixel(img, i64::from(x), i64::from(y1) + 1, s.paper_rgb, max_d),
            )
        })
        .unzip();
    let (left, right): (Vec<_>, Vec<_>) = (y0..y1)
        .map(|y| {
            (
                sample_edge_pixel(img, i64::from(x0) - 2, i64::from(y), s.paper_rgb, max_d),
                sample_edge_pixel(img, i64::from(x1) + 1, i64::from(y), s.paper_rgb, max_d),
            )
        })
        .unzip();
    let sigma = s.paper_sigma.clamp(0.0, 12.0);
    for row in 0..patch_h {
        let fv = (row as f32 + 0.5) / patch_h as f32;
        let w_h = 1.0 / (fv.min(1.0 - fv) + 0.05);
        for col in 0..patch_w {
            let fu = (col as f32 + 0.5) / patch_w as f32;
            let w_v = 1.0 / (fu.min(1.0 - fu) + 0.05);
            let (px, py) = (x0 + col as u32, y0 + row as u32);
            let mut rgb = [0_u8; 3];
            for ch in 0..3 {
                let base = ((top[col][ch] * (1.0 - fv) + bot[col][ch] * fv) * w_h
                    + (left[row][ch] * (1.0 - fu) + right[row][ch] * fu) * w_v)
                    / (w_h + w_v);
                rgb[ch] = (base + correlated_paper_noise(px, py, ch as u32, sigma))
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
            img.put_pixel(px, py, Rgba([rgb[0], rgb[1], rgb[2], 255]));
        }
    }
}

fn blur_coverage_psf(coverage: &[u8], pw: usize, ph: usize) -> Vec<f32> {
    const KS: f32 = 0.0295;
    const KM: f32 = 0.9410;
    let mut horiz = vec![0.0_f32; pw * ph];
    for y in 0..ph {
        let row = &coverage[y * pw..(y + 1) * pw];
        for x in 0..pw {
            let (xm, xp) = (x.saturating_sub(1), (x + 1).min(pw - 1));
            let s = f32::from(row[xm]) * KS + f32::from(row[x]) * KM + f32::from(row[xp]) * KS;
            horiz[y * pw + x] = s / 255.0;
        }
    }
    let mut out = vec![0.0_f32; pw * ph];
    for y in 0..ph {
        let (ym, y0, yp) = (y.saturating_sub(1) * pw, y * pw, (y + 1).min(ph - 1) * pw);
        for x in 0..pw {
            out[y0 + x] =
                (horiz[ym + x] * KS + horiz[y0 + x] * KM + horiz[yp + x] * KS).clamp(0.0, 1.0);
        }
    }
    out
}

/// Composite glyph coverage onto `img` inside `box_px` using a `sigma=0.38px` Gaussian PSF blend.
pub fn composite_optical_glyphs(
    img: &mut RgbaImage,
    box_px: (u32, u32, u32, u32),
    coverage: &[u8],
    ink_rgb: [u8; 3],
) {
    let (x0, y0, x1, y1) = box_px;
    let (pw, ph) = (
        x1.saturating_sub(x0) as usize,
        y1.saturating_sub(y0) as usize,
    );
    if pw == 0 || ph == 0 || coverage.len() < pw.saturating_mul(ph) {
        return;
    }
    let alpha_buf = blur_coverage_psf(coverage, pw, ph);
    for row in 0..ph {
        let py = y0 + row as u32;
        if py >= img.height() {
            continue;
        }
        for col in 0..pw {
            let (alpha, px) = (alpha_buf[row * pw + col], x0 + col as u32);
            if alpha <= 0.004 || px >= img.width() {
                continue;
            }
            let bg = img.get_pixel(px, py).0;
            let mut out = [255_u8; 4];
            for ch in 0..3 {
                out[ch] = (f32::from(bg[ch]) * (1.0 - alpha) + f32::from(ink_rgb[ch]) * alpha)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
            img.put_pixel(px, py, Rgba(out));
        }
    }
}

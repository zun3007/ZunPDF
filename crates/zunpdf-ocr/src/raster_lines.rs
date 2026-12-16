//! Fast `O(W*H)` 1D run-length morphological open/close table-ruling line extractor
//! and `DBNet` unclip wall-clamping helpers.

use image::{DynamicImage, GrayImage};
use zunpdf_core::{PdfRect, TableLineSegments};

use crate::preprocess::map_oriented_px_to_media_pt;

/// Axis-aligned horizontal or vertical ruling segment in `oriented_px` coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RasterLinePx {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

/// Detected horizontal and vertical raster table rules in `oriented_px` coordinates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RasterLinesPx {
    pub horizontal: Vec<RasterLinePx>,
    pub vertical: Vec<RasterLinePx>,
}

fn estimate_ink_threshold(gray: &GrayImage) -> u8 {
    let (w, h) = gray.dimensions();
    if w == 0 || h == 0 {
        return 180;
    }
    let step = (w.max(h) / 128).max(1) as usize;
    let mut hist = [0_u32; 256];
    let mut total = 0_u32;
    for y in (0..h).step_by(step) {
        for x in (0..w).step_by(step) {
            hist[usize::from(gray.get_pixel(x, y).0[0])] += 1;
            total += 1;
        }
    }
    if total == 0 {
        return 180;
    }
    let target = (total * 85) / 100;
    let mut acc = 0_u32;
    let mut p85 = 255_u8;
    for (luma, &cnt) in hist.iter().enumerate() {
        acc += cnt;
        if acc >= target {
            p85 = luma as u8;
            break;
        }
    }
    p85.saturating_sub(50).clamp(70, 195)
}

fn scan_slice_runs(
    gray: &GrayImage,
    o: u32,
    inner: u32,
    is_horiz: bool,
    ink_thresh: u8,
    min_len: u32,
    runs: &mut Vec<(u32, u32, u32)>,
) {
    let max_gap = 2_u32;
    let (mut in_run, mut run_start, mut last_ink) = (false, 0_u32, 0_u32);
    for i in 0..inner {
        let luma = if is_horiz {
            gray.get_pixel(i, o).0[0]
        } else {
            gray.get_pixel(o, i).0[0]
        };
        if luma <= ink_thresh {
            if !in_run {
                run_start = i;
                in_run = true;
            }
            last_ink = i;
        } else if in_run && i.saturating_sub(last_ink) > max_gap {
            if last_ink - run_start + 1 >= min_len {
                runs.push((o, run_start, last_ink + 1));
            }
            in_run = false;
        }
    }
    if in_run && last_ink - run_start + 1 >= min_len {
        runs.push((o, run_start, last_ink + 1));
    }
}

fn scan_1d_runs(
    gray: &GrayImage,
    is_horiz: bool,
    ink_thresh: u8,
    min_len: u32,
) -> Vec<(u32, u32, u32)> {
    let (w, h) = gray.dimensions();
    let (outer, inner) = if is_horiz { (h, w) } else { (w, h) };
    let mut runs = Vec::new();
    for o in 0..outer {
        scan_slice_runs(gray, o, inner, is_horiz, ink_thresh, min_len, &mut runs);
    }
    runs
}

#[derive(Clone, Copy)]
struct BandAcc {
    min_o: u32,
    max_o: u32,
    s0: u32,
    s1: u32,
}

fn merge_adjacent_runs(
    mut runs: Vec<(u32, u32, u32)>,
    max_thickness: u32,
    is_horiz: bool,
) -> Vec<RasterLinePx> {
    if runs.is_empty() {
        return Vec::new();
    }
    runs.sort_by_key(|&(o, s0, s1)| (o, s0, s1));
    let mut bands: Vec<BandAcc> = Vec::new();
    let mut active: Vec<usize> = Vec::new();
    for (o, s0, s1) in runs {
        active.retain(|&idx| bands[idx].max_o + 2 >= o);
        let matched_idx = active.iter().copied().find(|&idx| {
            let b = &bands[idx];
            o + 2 >= b.min_o
                && s0 <= b.s1 + 3
                && s1 + 3 >= b.s0
                && (o.max(b.max_o) - o.min(b.min_o) + 1) <= max_thickness + 4
        });
        if let Some(idx) = matched_idx {
            let b = &mut bands[idx];
            b.min_o = b.min_o.min(o);
            b.max_o = b.max_o.max(o);
            b.s0 = b.s0.min(s0);
            b.s1 = b.s1.max(s1);
        } else {
            active.push(bands.len());
            bands.push(BandAcc {
                min_o: o,
                max_o: o,
                s0,
                s1,
            });
        }
    }
    bands
        .into_iter()
        .filter(|b| (b.max_o - b.min_o + 1) <= max_thickness)
        .map(|b| {
            if is_horiz {
                RasterLinePx {
                    x0: b.s0 as f32,
                    y0: b.min_o as f32,
                    x1: b.s1 as f32,
                    y1: (b.max_o + 1) as f32,
                }
            } else {
                RasterLinePx {
                    x0: b.min_o as f32,
                    y0: b.s0 as f32,
                    x1: (b.max_o + 1) as f32,
                    y1: b.s1 as f32,
                }
            }
        })
        .collect()
}

/// Extract horizontal & vertical table ruling segments via fast `O(W*H)` 1D morphological close+open.
#[must_use]
pub fn extract_raster_lines(gray: &GrayImage) -> RasterLinesPx {
    let (w, h) = gray.dimensions();
    if w < 32 || h < 32 {
        return RasterLinesPx::default();
    }
    let thresh = estimate_ink_threshold(gray);
    let min_horiz_len = (w / 20).clamp(24, 64).min(w);
    let min_vert_len = (h / 20).clamp(24, 64).min(h);
    let max_thick_h = (h / 24).clamp(8, 18);
    let max_thick_v = (w / 24).clamp(8, 18);

    let h_runs = scan_1d_runs(gray, true, thresh, min_horiz_len);
    let v_runs = scan_1d_runs(gray, false, thresh, min_vert_len);
    RasterLinesPx {
        horizontal: merge_adjacent_runs(h_runs, max_thick_h, true),
        vertical: merge_adjacent_runs(v_runs, max_thick_v, false),
    }
}

/// Convenience wrapper extracting raster ruling segments from any `DynamicImage`.
#[must_use]
pub fn extract_raster_lines_from_dynamic(img: &DynamicImage) -> RasterLinesPx {
    let gray = img.to_luma8();
    extract_raster_lines(&gray)
}

fn clamp_horiz_walls(
    out: &mut [f32; 4],
    core: [f32; 4],
    center_vert: f32,
    core_w: f32,
    walls: &[RasterLinePx],
) {
    for h in walls {
        if h.x1.min(out[2]) - h.x0.max(out[0]) < core_w * 0.25 {
            continue;
        }
        let h_mid = f32::midpoint(h.y0, h.y1);
        if h_mid < center_vert && h.y1 <= core[1] + 2.0 && out[1] < h.y1 {
            out[1] = out[1].max((h.y1 + 0.5).min(center_vert - 1.0));
        } else if h_mid > center_vert && h.y0 >= core[3] - 2.0 && out[3] > h.y0 {
            out[3] = out[3].min((h.y0 - 0.5).max(center_vert + 1.0));
        }
    }
}

fn clamp_vert_walls(
    out: &mut [f32; 4],
    core: [f32; 4],
    center_horiz: f32,
    core_h: f32,
    walls: &[RasterLinePx],
) {
    for v in walls {
        if v.y1.min(out[3]) - v.y0.max(out[1]) < core_h * 0.25 {
            continue;
        }
        let v_mid = f32::midpoint(v.x0, v.x1);
        if v_mid < center_horiz && v.x1 <= core[0] + 2.0 && out[0] < v.x1 {
            out[0] = out[0].max((v.x1 + 0.5).min(center_horiz - 1.0));
        } else if v_mid > center_horiz && v.x0 >= core[2] - 2.0 && out[2] > v.x0 {
            out[2] = out[2].min((v.x0 - 0.5).max(center_horiz + 1.0));
        }
    }
}

/// Clamp an unclipped detection box `[x0, y0, x1, y1]` so it never crosses nearby raster ruling walls
/// relative to its core box `[cx0, cy0, cx1, cy1]`.
#[must_use]
pub fn clamp_unclipped_box_to_lines(
    unclipped: [f32; 4],
    core: [f32; 4],
    lines: &RasterLinesPx,
) -> [f32; 4] {
    let mut out = unclipped;
    let center_horiz = f32::midpoint(core[0], core[2]);
    let center_vert = f32::midpoint(core[1], core[3]);
    let core_w = (core[2] - core[0]).abs().max(4.0);
    let core_h = (core[3] - core[1]).abs().max(4.0);

    clamp_horiz_walls(&mut out, core, center_vert, core_w, &lines.horizontal);
    clamp_vert_walls(&mut out, core, center_horiz, core_h, &lines.vertical);

    if out[2] <= out[0] + 1.0 {
        out[0] = unclipped[0].min(core[0]);
        out[2] = unclipped[2].max(core[2]).max(out[0] + 2.0);
    }
    if out[3] <= out[1] + 1.0 {
        out[1] = unclipped[1].min(core[1]);
        out[3] = unclipped[3].max(core[3]).max(out[1] + 2.0);
    }
    out
}

/// Project raster ruling segments from `oriented_px` into original PDF `media_box` points.
#[must_use]
pub fn project_raster_lines_to_media_pt(
    lines: &RasterLinesPx,
    oriented_w: f32,
    oriented_h: f32,
    rot_deg: u16,
    skew_deg: f32,
    media_box: PdfRect,
) -> TableLineSegments {
    let mut out = TableLineSegments::default();
    for seg in lines.horizontal.iter().chain(lines.vertical.iter()) {
        let mapped = map_oriented_px_to_media_pt(
            [seg.x0, seg.y0, seg.x1, seg.y1],
            oriented_w,
            oriented_h,
            rot_deg,
            skew_deg,
            media_box,
        );
        let rect = PdfRect::new(mapped[0], mapped[1], mapped[2], mapped[3]);
        if rect.width() >= rect.height() {
            out.horizontal.push(rect);
        } else {
            out.vertical.push(rect);
        }
    }
    out
}

/// Project raster ruling segments directly into upright reading-order PDF points (`+Y` upwards).
#[must_use]
pub fn project_raster_lines_to_upright_pt(
    lines: &RasterLinesPx,
    oriented_w: f32,
    oriented_h: f32,
    target_width_pt: f32,
    target_height_pt: f32,
) -> TableLineSegments {
    let sx = target_width_pt / oriented_w.max(1.0);
    let sy = target_height_pt / oriented_h.max(1.0);
    let to_rect = |s: &RasterLinePx| {
        PdfRect::new(
            s.x0 * sx,
            target_height_pt - s.y1 * sy,
            s.x1 * sx,
            target_height_pt - s.y0 * sy,
        )
    };
    TableLineSegments {
        horizontal: lines.horizontal.iter().map(to_rect).collect(),
        vertical: lines.vertical.iter().map(to_rect).collect(),
    }
}

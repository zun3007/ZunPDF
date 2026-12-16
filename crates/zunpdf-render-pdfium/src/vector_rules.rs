//! Vector ruling-line extraction (`PdfPageObject::Path` + recursive `XObjectForm` CTM).

use pdfium_render::prelude::*;
use zunpdf_core::{PdfRect, TableLineSegments};

const MAX_XOBJECT_DEPTH: usize = 16;
const MAX_RAW_SEGMENTS: usize = 4096;
const MIN_RULE_LEN_PT: f32 = 8.0;
const MAX_FILLED_THICKNESS_PT: f32 = 4.0;
const AXIS_TOL_PT: f32 = 1.5;

#[derive(Default)]
struct SubpathAcc {
    start: Option<(f32, f32)>,
    cur: Option<(f32, f32)>,
    pts: Vec<(f32, f32)>,
    edges: Vec<((f32, f32), (f32, f32))>,
    has_curve: bool,
}

impl SubpathAcc {
    fn clear(&mut self) {
        self.start = None;
        self.cur = None;
        self.pts.clear();
        self.edges.clear();
        self.has_curve = false;
    }
}

fn is_thin_axis_aligned_rect(pts: &[(f32, f32)]) -> Option<PdfRect> {
    if pts.len() < 4 || pts.len() > 6 {
        return None;
    }
    let (mut min_x, mut max_x) = (f32::INFINITY, f32::NEG_INFINITY);
    let (mut min_y, mut max_y) = (f32::INFINITY, f32::NEG_INFINITY);
    for &(x, y) in pts {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    let w = max_x - min_x;
    let h = max_y - min_y;
    let horiz_bar = h <= MAX_FILLED_THICKNESS_PT && w >= MIN_RULE_LEN_PT;
    let vert_bar = w <= MAX_FILLED_THICKNESS_PT && h >= MIN_RULE_LEN_PT;
    if !horiz_bar && !vert_bar {
        return None;
    }
    let on_corners = pts.iter().all(|&(x, y)| {
        ((x - min_x).abs() <= 0.75 || (x - max_x).abs() <= 0.75)
            && ((y - min_y).abs() <= 0.75 || (y - max_y).abs() <= 0.75)
    });
    on_corners.then(|| PdfRect::new(min_x, min_y, max_x, max_y))
}

fn push_stroked_edges(acc: &SubpathAcc, half_w: f32, out: &mut TableLineSegments) {
    for &((x0, y0), (x1, y1)) in &acc.edges {
        if out.horizontal.len() + out.vertical.len() >= MAX_RAW_SEGMENTS {
            break;
        }
        if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
            continue;
        }
        let dx = (x1 - x0).abs();
        let dy = (y1 - y0).abs();
        if dy <= AXIS_TOL_PT && dx >= MIN_RULE_LEN_PT {
            out.horizontal.push(PdfRect::new(
                x0.min(x1),
                y0.min(y1) - half_w,
                x0.max(x1),
                y0.max(y1) + half_w,
            ));
        } else if dx <= AXIS_TOL_PT && dy >= MIN_RULE_LEN_PT {
            out.vertical.push(PdfRect::new(
                x0.min(x1) - half_w,
                y0.min(y1),
                x0.max(x1) + half_w,
                y0.max(y1),
            ));
        }
    }
}

fn flush_subpath(
    acc: &mut SubpathAcc,
    is_stroked: bool,
    is_filled: bool,
    half_w: f32,
    out: &mut TableLineSegments,
) {
    if out.horizontal.len() + out.vertical.len() >= MAX_RAW_SEGMENTS {
        acc.clear();
        return;
    }
    if is_filled
        && !acc.has_curve
        && let Some(rect) = is_thin_axis_aligned_rect(&acc.pts)
    {
        if rect.width() >= rect.height() {
            out.horizontal.push(rect);
        } else {
            out.vertical.push(rect);
        }
        acc.clear();
        return;
    }
    if is_stroked {
        push_stroked_edges(acc, half_w, out);
    }
    acc.clear();
}

fn extract_from_path(
    path: &PdfPagePathObject<'_>,
    parent_ctm: PdfMatrix,
    out: &mut TableLineSegments,
) {
    let is_stroked =
        path.is_stroked().unwrap_or(false) && path.stroke_color().map_or(true, |c| c.alpha() > 0);
    let is_filled = path.fill_mode().is_ok_and(|m| m != PdfPathFillMode::None)
        && path.fill_color().map_or(true, |c| c.alpha() > 0);
    if !is_stroked && !is_filled {
        return;
    }
    let path_ctm = path
        .matrix()
        .unwrap_or(PdfMatrix::IDENTITY)
        .multiply(parent_ctm);
    let half_w = path
        .stroke_width()
        .map_or(0.5, |p| (p.value * 0.5).clamp(0.25, 2.0));
    let mut acc = SubpathAcc::default();

    for seg in path.segments().transform(path_ctm).iter() {
        let (px, py) = seg.point();
        let pt = (px.value, py.value);
        match seg.segment_type() {
            PdfPathSegmentType::MoveTo => {
                flush_subpath(&mut acc, is_stroked, is_filled, half_w, out);
                acc.start = Some(pt);
                acc.cur = Some(pt);
                acc.pts.push(pt);
            }
            PdfPathSegmentType::LineTo => {
                if let Some(prev) = acc.cur {
                    acc.edges.push((prev, pt));
                }
                acc.pts.push(pt);
                if seg.is_close() {
                    if let Some(start) = acc.start {
                        acc.edges.push((pt, start));
                        acc.cur = Some(start);
                    }
                    flush_subpath(&mut acc, is_stroked, is_filled, half_w, out);
                } else {
                    acc.cur = Some(pt);
                }
            }
            PdfPathSegmentType::BezierTo => {
                acc.has_curve = true;
                acc.pts.push(pt);
                if seg.is_close() {
                    if let Some(start) = acc.start {
                        acc.cur = Some(start);
                    }
                    flush_subpath(&mut acc, is_stroked, is_filled, half_w, out);
                } else {
                    acc.cur = Some(pt);
                }
            }
            PdfPathSegmentType::Unknown => {}
        }
    }
    flush_subpath(&mut acc, is_stroked, is_filled, half_w, out);
}

fn walk_object(
    obj: &PdfPageObject<'_>,
    parent_ctm: PdfMatrix,
    depth: usize,
    out: &mut TableLineSegments,
) {
    if depth >= MAX_XOBJECT_DEPTH || out.horizontal.len() + out.vertical.len() >= MAX_RAW_SEGMENTS {
        return;
    }
    match obj {
        PdfPageObject::Path(path) => extract_from_path(path, parent_ctm, out),
        PdfPageObject::XObjectForm(form) => {
            let form_ctm = form
                .matrix()
                .unwrap_or(PdfMatrix::IDENTITY)
                .multiply(parent_ctm);
            for child in form.iter() {
                walk_object(&child, form_ctm, depth + 1, out);
            }
        }
        _ => {}
    }
}

/// Extract horizontal and vertical vector ruling segments from a PDF page (recursing `XObjectForm` CTMs).
#[must_use]
pub fn extract_page_ruling_lines(page: &PdfPage<'_>) -> TableLineSegments {
    let mut out = TableLineSegments::default();
    for obj in page.objects().iter() {
        walk_object(&obj, PdfMatrix::IDENTITY, 0, &mut out);
        if out.horizontal.len() + out.vertical.len() >= MAX_RAW_SEGMENTS {
            break;
        }
    }
    out
}

/// Return `true` when two consecutive glyph boxes sit on opposite sides of a vertical ruling wall.
#[must_use]
pub fn segment_crosses_vertical_wall(
    prev_rect: PdfRect,
    next_rect: PdfRect,
    vertical_walls: &[PdfRect],
) -> bool {
    if vertical_walls.is_empty() {
        return false;
    }
    let prev_cx = f32::midpoint(prev_rect.left, prev_rect.right);
    let next_cx = f32::midpoint(next_rect.left, next_rect.right);
    let lo_x = prev_cx.min(next_cx);
    let hi_x = prev_cx.max(next_cx);
    let y_mid = f32::midpoint(
        prev_rect.bottom.min(next_rect.bottom),
        prev_rect.top.max(next_rect.top),
    );
    vertical_walls.iter().any(|w| {
        let wall_x = f32::midpoint(w.left, w.right);
        y_mid >= w.bottom - 2.0 && y_mid <= w.top + 2.0 && wall_x > lo_x && wall_x < hi_x
    })
}

/// Clamp a block's right/bottom edit bounds against nearby table ruling walls so text cannot spill across cells.
pub fn clamp_bounds_against_ruling_walls(
    rect: PdfRect,
    max_right: &mut f32,
    max_bottom: &mut f32,
    lines: &TableLineSegments,
) {
    const PAD: f32 = 2.5;
    for v in &lines.vertical {
        if v.top > rect.bottom - 2.0 && v.bottom < rect.top + 2.0 {
            let wall_x = v.left.min(f32::midpoint(v.left, v.right));
            if wall_x >= rect.right - 2.0 {
                *max_right = (*max_right).min((wall_x - PAD).max(rect.right));
            }
        }
    }
    for h in &lines.horizontal {
        if h.right > rect.left - 2.0 && h.left < *max_right {
            let wall_y = h.top.max(f32::midpoint(h.bottom, h.top));
            if wall_y <= rect.bottom + 2.0 {
                *max_bottom = (*max_bottom).max((wall_y + PAD).min(rect.bottom));
            }
        }
    }
}

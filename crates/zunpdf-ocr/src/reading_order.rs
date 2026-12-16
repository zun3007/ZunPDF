//! Canonical 2D reading-order assignment (`table_lattice` + `xy_cut`) calibrated for
//! 4-way page orientation (`0°/90°/180°/270°`) and fine skew (`skew_deg`).

use std::collections::{HashMap, VecDeque};

use zunpdf_core::{
    OcrTextBlock, PdfRect, TableLineSegments, TextSpan, detect_tables, order_spans_xy_cut,
};

fn rect_to_upright(rect: PdfRect, rot_deg: u16, skew_deg: f32, media_box: PdfRect) -> PdfRect {
    let mw = media_box.width().max(1.0);
    let mh = media_box.height().max(1.0);
    let u0 = ((rect.left - media_box.left) / mw).clamp(0.0, 1.0);
    let u1 = ((rect.right - media_box.left) / mw).clamp(0.0, 1.0);
    let v0 = ((media_box.top - rect.top) / mh).clamp(0.0, 1.0);
    let v1 = ((media_box.top - rect.bottom) / mh).clamp(0.0, 1.0);

    let (nu0, nu1, nv0, nv1, uw, uh) = match rot_deg % 360 {
        90 => (1.0 - v1, 1.0 - v0, u0, u1, mh, mw),
        180 => (1.0 - u1, 1.0 - u0, 1.0 - v1, 1.0 - v0, mw, mh),
        270 => (v0, v1, 1.0 - u1, 1.0 - u0, mh, mw),
        _ => (u0, u1, v0, v1, mw, mh),
    };

    let rw = (nu1 - nu0).abs() * uw;
    let rh = (nv1 - nv0).abs() * uh;
    let ox = (f32::midpoint(nu0, nu1) - 0.5) * uw;
    let oy = (f32::midpoint(nv0, nv1) - 0.5) * uh;
    let (dx, dy) = if skew_deg.is_finite() && skew_deg.abs() >= 0.5 {
        let (sin_s, cos_s) = skew_deg.to_radians().sin_cos();
        (ox * cos_s - oy * sin_s, ox * sin_s + oy * cos_s)
    } else {
        (ox, oy)
    };
    let cx = uw * 0.5 + dx;
    let cy = uh * 0.5 - dy;
    PdfRect::new(cx - rw * 0.5, cy - rh * 0.5, cx + rw * 0.5, cy + rh * 0.5)
}

fn rect_key(text: &str, r: PdfRect) -> (String, u32, u32, u32, u32) {
    (
        text.to_string(),
        r.left.to_bits(),
        r.bottom.to_bits(),
        r.right.to_bits(),
        r.top.to_bits(),
    )
}

/// Sort `OcrTextBlock`s in canonical reading order using `table_lattice` + `xy_cut`
/// (`Row -> Col -> Line` inside table cells; `Column -> Paragraph -> Line` outside tables).
#[must_use]
pub fn order_blocks_reading_order(
    blocks: Vec<OcrTextBlock>,
    table_lines: &TableLineSegments,
) -> Vec<OcrTextBlock> {
    order_blocks_reading_order_calibrated(
        blocks,
        table_lines,
        0,
        0.0,
        PdfRect::new(0.0, 0.0, 1000.0, 1000.0),
    )
}

/// Sort `OcrTextBlock`s in canonical upright reading order for any `0°/90°/180°/270°` orientation.
#[must_use]
pub fn order_blocks_reading_order_for_rotation(
    blocks: Vec<OcrTextBlock>,
    table_lines: &TableLineSegments,
    rot_deg: u16,
    media_box: PdfRect,
) -> Vec<OcrTextBlock> {
    order_blocks_reading_order_calibrated(blocks, table_lines, rot_deg, 0.0, media_box)
}

/// Sort `OcrTextBlock`s in canonical upright reading order, undoing both `rot_deg` and `skew_deg`
/// before running `table_lattice` + `xy_cut` so skewed table rows never misclassify.
#[must_use]
pub fn order_blocks_reading_order_calibrated(
    blocks: Vec<OcrTextBlock>,
    table_lines: &TableLineSegments,
    rot_deg: u16,
    skew_deg: f32,
    media_box: PdfRect,
) -> Vec<OcrTextBlock> {
    if blocks.len() <= 1 {
        return blocks;
    }

    let mut buckets: HashMap<(String, u32, u32, u32, u32), VecDeque<usize>> =
        HashMap::with_capacity(blocks.len());
    let mut spans: Vec<TextSpan> = Vec::with_capacity(blocks.len());

    for (idx, blk) in blocks.iter().enumerate() {
        let raw_rect = PdfRect::new(
            blk.bbox_pt[0],
            blk.bbox_pt[1],
            blk.bbox_pt[2],
            blk.bbox_pt[3],
        );
        let upright_rect = rect_to_upright(raw_rect, rot_deg, skew_deg, media_box);
        buckets
            .entry(rect_key(&blk.text, upright_rect))
            .or_default()
            .push_back(idx);
        spans.push(TextSpan {
            text: blk.text.clone(),
            rect: upright_rect,
            font_size_pt: upright_rect.height().clamp(5.0, 48.0),
            angle_deg: blk.angle_deg,
            char_boxes: Vec::new(),
            block_id: 0,
            column_id: 0,
            table_id: None,
            cell_row: None,
            cell_col: None,
            cell_rect: None,
        });
    }

    let mut reclass_lines = TableLineSegments::default();
    for seg in table_lines
        .horizontal
        .iter()
        .chain(&table_lines.vertical)
        .map(|r| rect_to_upright(*r, rot_deg, skew_deg, media_box))
    {
        if seg.width() >= seg.height() {
            reclass_lines.horizontal.push(seg);
        } else {
            reclass_lines.vertical.push(seg);
        }
    }

    let _tables = detect_tables(&reclass_lines, &mut spans);
    order_spans_xy_cut(&mut spans);

    let mut ordered = Vec::with_capacity(blocks.len());
    let mut used = vec![false; blocks.len()];
    for span in &spans {
        if let Some(queue) = buckets.get_mut(&rect_key(&span.text, span.rect))
            && let Some(idx) = queue.pop_front()
        {
            used[idx] = true;
            ordered.push(blocks[idx].clone());
        }
    }
    for (idx, blk) in blocks.into_iter().enumerate() {
        if !used[idx] {
            ordered.push(blk);
        }
    }
    ordered
}

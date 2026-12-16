//! XY-Cut++ hierarchical page layout decomposition and canonical reading-order assignment.

use std::collections::{BTreeMap, HashMap};

use crate::coords::PdfRect;
use crate::models::TextSpan;

#[derive(Debug, Clone)]
enum Atom {
    Single { idx: usize, rect: PdfRect },
    Table { rect: PdfRect, indices: Vec<usize> },
}

impl Atom {
    fn rect(&self) -> PdfRect {
        match self {
            Self::Single { rect, .. } | Self::Table { rect, .. } => *rect,
        }
    }

    fn cy(&self) -> f32 {
        let r = self.rect();
        f32::midpoint(r.bottom, r.top)
    }
}

struct EmitCtx<'a> {
    spans: &'a mut [TextSpan],
    order: Vec<usize>,
    next_block_id: u32,
}

fn median_font_pt(spans: &[TextSpan]) -> f32 {
    let mut vals: Vec<f32> = spans
        .iter()
        .map(|s| s.font_size_pt)
        .filter(|v| v.is_finite() && *v > 1.0)
        .collect();
    if vals.is_empty() {
        return 12.0;
    }
    vals.sort_by(f32::total_cmp);
    vals[vals.len() / 2].clamp(6.0, 48.0)
}

fn is_finite_rect(r: PdfRect) -> bool {
    r.left.is_finite() && r.bottom.is_finite() && r.right.is_finite() && r.top.is_finite()
}

fn build_atoms(spans: &[TextSpan]) -> Vec<Atom> {
    let mut tables: BTreeMap<u16, Vec<usize>> = BTreeMap::new();
    let mut atoms = Vec::new();
    for (idx, span) in spans.iter().enumerate() {
        if !is_finite_rect(span.rect) {
            continue;
        }
        if let Some(tid) = span.table_id {
            tables.entry(tid).or_default().push(idx);
        } else {
            atoms.push(Atom::Single {
                idx,
                rect: span.rect,
            });
        }
    }
    for indices in tables.into_values() {
        let first = spans[indices[0]]
            .cell_rect
            .unwrap_or(spans[indices[0]].rect);
        let rect = indices.iter().skip(1).fold(first, |acc, &i| {
            let r = spans[i].cell_rect.unwrap_or(spans[i].rect);
            PdfRect::new(
                acc.left.min(r.left),
                acc.bottom.min(r.bottom),
                acc.right.max(r.right),
                acc.top.max(r.top),
            )
        });
        atoms.push(Atom::Table { rect, indices });
    }
    atoms
}

fn group_atom_lines(mut atoms: Vec<Atom>, y_tol: f32) -> Vec<Vec<Atom>> {
    atoms.sort_by(|a, b| {
        b.cy()
            .total_cmp(&a.cy())
            .then_with(|| a.rect().left.total_cmp(&b.rect().left))
    });
    let mut lines: Vec<Vec<Atom>> = Vec::new();
    let mut anchors: Vec<f32> = Vec::new();
    for atom in atoms {
        let cy = atom.cy();
        if !matches!(atom, Atom::Table { .. })
            && let Some(ly) = anchors.last_mut()
            && (*ly - cy).abs() <= y_tol
            && let Some(line) = lines.last_mut()
            && !matches!(line[0], Atom::Table { .. })
        {
            let n = line.len() as f32;
            *ly = (*ly * n + cy) / (n + 1.0);
            line.push(atom);
            continue;
        }
        anchors.push(cy);
        lines.push(vec![atom]);
    }
    for line in &mut lines {
        line.sort_by(|a, b| a.rect().left.total_cmp(&b.rect().left));
    }
    lines
}

fn collect_line_gutters(lines: &[Vec<Atom>], min_gutter: f32) -> Vec<(f32, f32)> {
    let mut candidates = Vec::new();
    for line in lines {
        let mut merged: Vec<(f32, f32)> = Vec::new();
        for a in line {
            let r = a.rect();
            if let Some(prev) = merged.last_mut()
                && r.left - prev.1 < min_gutter
            {
                prev.1 = prev.1.max(r.right);
            } else {
                merged.push((r.left, r.right));
            }
        }
        for w in merged.windows(2) {
            if w[1].0 - w[0].1 >= min_gutter {
                candidates.push((w[0].1, w[1].0));
            }
        }
    }
    candidates
}

fn find_body_column_gutter(atoms: &[Atom], med_font: f32) -> Option<(f32, f32)> {
    let min_gutter = (med_font * 1.8).max(10.0);
    let singles: Vec<Atom> = atoms
        .iter()
        .filter(|a| matches!(a, Atom::Single { .. }))
        .cloned()
        .collect();
    let lines = group_atom_lines(singles, (med_font * 0.55).max(3.5));
    let mut best: Option<(usize, f32, f32, f32)> = None;
    for (gx0, gx1) in collect_line_gutters(&lines, min_gutter) {
        let mid = f32::midpoint(gx0, gx1);
        let support = lines
            .iter()
            .filter(|l| {
                l.iter().any(|a| a.rect().right <= mid)
                    && l.iter().any(|a| a.rect().left >= mid)
                    && !l
                        .iter()
                        .any(|a| a.rect().left < gx0 - 1.0 && a.rect().right > gx1 + 1.0)
            })
            .count();
        if support >= 2
            && best.is_none_or(|(bs, bw, _, _)| support > bs || (support == bs && gx1 - gx0 > bw))
        {
            best = Some((support, gx1 - gx0, gx0, gx1));
        }
    }
    best.map(|(_, _, gx0, gx1)| (gx0, gx1))
}

fn find_clean_x_cut(atoms: &[Atom], med_font: f32) -> Option<f32> {
    if atoms.len() < 2 {
        return None;
    }
    let min_gutter = (med_font * 1.8).max(10.0);
    let y_tol = (med_font * 0.55).max(3.5);
    let mut iv: Vec<(f32, f32)> = atoms
        .iter()
        .map(|a| (a.rect().left, a.rect().right))
        .collect();
    iv.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
    let mut merged = vec![iv[0]];
    for (s, e) in iv.into_iter().skip(1) {
        if let Some(last) = merged.last_mut()
            && s < last.1 + min_gutter
        {
            last.1 = last.1.max(e);
        } else {
            merged.push((s, e));
        }
    }
    for w in merged.windows(2) {
        let cut = f32::midpoint(w[0].1, w[1].0);
        if !cut.is_finite() {
            continue;
        }
        let (left, right): (Vec<Atom>, Vec<Atom>) =
            atoms.iter().cloned().partition(|a| a.rect().right <= cut);
        if !left.is_empty()
            && !right.is_empty()
            && (group_atom_lines(left, y_tol).len() >= 2
                || group_atom_lines(right, y_tol).len() >= 2)
        {
            return Some(cut);
        }
    }
    None
}

fn emit_table(ctx: &mut EmitCtx<'_>, mut indices: Vec<usize>) {
    indices.sort_by(|&a, &b| {
        let (sa, sb) = (&ctx.spans[a], &ctx.spans[b]);
        sa.cell_row
            .cmp(&sb.cell_row)
            .then_with(|| sa.cell_col.cmp(&sb.cell_col))
            .then_with(|| {
                f32::midpoint(sb.rect.bottom, sb.rect.top)
                    .total_cmp(&f32::midpoint(sa.rect.bottom, sa.rect.top))
            })
            .then_with(|| sa.rect.left.total_cmp(&sb.rect.left))
    });
    let mut start = 0;
    while start < indices.len() {
        let key = (
            ctx.spans[indices[start]].cell_row,
            ctx.spans[indices[start]].cell_col,
        );
        let mut end = start + 1;
        while end < indices.len()
            && (
                ctx.spans[indices[end]].cell_row,
                ctx.spans[indices[end]].cell_col,
            ) == key
        {
            end += 1;
        }
        let cell_atoms: Vec<Atom> = indices[start..end]
            .iter()
            .map(|&idx| Atom::Single {
                idx,
                rect: ctx.spans[idx].rect,
            })
            .collect();
        let med = indices[start..end]
            .iter()
            .map(|&i| ctx.spans[i].font_size_pt.max(4.0))
            .fold(12.0_f32, f32::min);
        let col_id = key.1.unwrap_or(0);
        let block_id = ctx.next_block_id;
        ctx.next_block_id += 1;
        for line in group_atom_lines(cell_atoms, (med * 0.55).max(3.0)) {
            for atom in line {
                if let Atom::Single { idx, .. } = atom {
                    ctx.spans[idx].block_id = block_id;
                    ctx.spans[idx].column_id = col_id;
                    ctx.order.push(idx);
                }
            }
        }
        start = end;
    }
}

fn emit_paragraph(ctx: &mut EmitCtx<'_>, atoms: Vec<Atom>, col_id: u16, med_font: f32) {
    if atoms.is_empty() {
        return;
    }
    let para_gap = (med_font * 0.7).max(4.0);
    let mut block_id: Option<u32> = None;
    let mut prev_bottom: Option<f32> = None;
    for line in group_atom_lines(atoms, (med_font * 0.55).max(3.5)) {
        if matches!(line[0], Atom::Table { .. }) {
            for atom in line {
                if let Atom::Table { indices, .. } = atom {
                    emit_table(ctx, indices);
                }
            }
            block_id = None;
            prev_bottom = None;
            continue;
        }
        let line_top = line
            .iter()
            .map(|a| a.rect().top)
            .fold(f32::NEG_INFINITY, f32::max);
        let line_bot = line
            .iter()
            .map(|a| a.rect().bottom)
            .fold(f32::INFINITY, f32::min);
        let cur_block_id = match (block_id, prev_bottom) {
            (Some(id), Some(pb)) if pb - line_top < para_gap => id,
            _ => {
                let id = ctx.next_block_id;
                ctx.next_block_id += 1;
                block_id = Some(id);
                id
            }
        };
        for atom in line {
            if let Atom::Single { idx, .. } = atom {
                ctx.spans[idx].block_id = cur_block_id;
                ctx.spans[idx].column_id = col_id;
                ctx.order.push(idx);
            }
        }
        prev_bottom = Some(line_bot);
    }
}

fn process_region(ctx: &mut EmitCtx<'_>, atoms: Vec<Atom>, col_offset: u16, med_font: f32) -> u16 {
    if atoms.is_empty() {
        return 0;
    }
    if let Some((gx0, gx1)) = find_body_column_gutter(&atoms, med_font) {
        let (mut banners, mut remaining): (Vec<Atom>, Vec<Atom>) = atoms
            .into_iter()
            .partition(|a| a.rect().left < gx0 - 1.0 && a.rect().right > gx1 + 1.0);
        if !banners.is_empty() {
            banners.sort_by(|a, b| b.cy().total_cmp(&a.cy()));
            let mut max_cols = 1_u16;
            for banner in banners {
                let b_cy = banner.cy();
                let (above, below): (Vec<Atom>, Vec<Atom>) =
                    remaining.into_iter().partition(|a| a.cy() > b_cy);
                max_cols = max_cols.max(process_region(ctx, above, col_offset, med_font));
                emit_paragraph(ctx, vec![banner], col_offset, med_font);
                remaining = below;
            }
            return max_cols.max(process_region(ctx, remaining, col_offset, med_font));
        }
        return split_or_emit(ctx, remaining, col_offset, med_font);
    }
    split_or_emit(ctx, atoms, col_offset, med_font)
}

fn split_or_emit(ctx: &mut EmitCtx<'_>, atoms: Vec<Atom>, col_offset: u16, med_font: f32) -> u16 {
    if atoms.is_empty() {
        return 0;
    }
    if let Some(cut_x) = find_clean_x_cut(&atoms, med_font) {
        let (left, right): (Vec<Atom>, Vec<Atom>) =
            atoms.into_iter().partition(|a| a.rect().right <= cut_x);
        let used_l = process_region(ctx, left, col_offset, med_font).max(1);
        let used_r = process_region(ctx, right, col_offset + used_l, med_font).max(1);
        return used_l + used_r;
    }
    emit_paragraph(ctx, atoms, col_offset, med_font);
    1
}

/// Reorder `spans` in-place via XY-Cut++ (`Row -> Col -> Line` inside tables;
/// `Header -> Column -> Paragraph -> Line -> Footer` outside tables) and populate `block_id`/`column_id`.
pub fn order_spans_xy_cut(spans: &mut [TextSpan]) {
    if spans.is_empty() {
        return;
    }
    let med_font = median_font_pt(spans);
    let atoms = build_atoms(spans);
    let mut ctx = EmitCtx {
        order: Vec::with_capacity(spans.len()),
        spans,
        next_block_id: 0,
    };
    let _ = process_region(&mut ctx, atoms, 0, med_font);
    let mut order = ctx.order;
    if order.len() < spans.len() {
        let seen: std::collections::HashSet<usize> = order.iter().copied().collect();
        for idx in 0..spans.len() {
            if !seen.contains(&idx) {
                order.push(idx);
            }
        }
    }
    let mut by_pos: HashMap<usize, TextSpan> = spans.iter().cloned().enumerate().collect();
    for (dst_idx, src_idx) in order.into_iter().enumerate() {
        if let Some(item) = by_pos.remove(&src_idx) {
            spans[dst_idx] = item;
        }
    }
}

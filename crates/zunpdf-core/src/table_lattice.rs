//! Deterministic 2D table lattice reconstruction (ruling-line clustering, merged cells, borderless fallback).

use std::collections::HashMap;

use crate::coords::PdfRect;
use crate::models::TextSpan;
use crate::phase3_models::{StructuredTable, TableCell, TableLineSegments};

const COORD_TOL: f32 = 2.5;
const GAP_MERGE_TOL: f32 = 3.0;
const MIN_SEG_LEN: f32 = 8.0;
const WALL_COVER_RATIO: f32 = 0.55;
const INTERSECT_TOL: f32 = 4.0;
const MAX_SEGMENTS: usize = 2048;
const MAX_GRID_DIM: usize = 256;

fn is_finite_rect(r: PdfRect) -> bool {
    r.left.is_finite() && r.bottom.is_finite() && r.right.is_finite() && r.top.is_finite()
}

type Seg3 = (f32, f32, f32);
type TableCandidate = (PdfRect, u16, u16, Vec<TableCell>);

fn dsu_find(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

fn merge_1d(mut pairs: Vec<(f32, f32)>, tol: f32) -> Vec<(f32, f32)> {
    if pairs.is_empty() {
        return Vec::new();
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
    let mut out = vec![pairs[0]];
    for (s, e) in pairs.into_iter().skip(1) {
        if let Some(last) = out.last_mut()
            && s <= last.1 + tol
        {
            last.1 = last.1.max(e);
        } else {
            out.push((s, e));
        }
    }
    out
}

fn cluster_lines(rects: &[PdfRect], horizontal: bool) -> Vec<Seg3> {
    let mut raw: Vec<Seg3> = rects
        .iter()
        .take(MAX_SEGMENTS)
        .copied()
        .filter(|r| {
            is_finite_rect(*r) && if horizontal { r.width() } else { r.height() } >= MIN_SEG_LEN
        })
        .map(|r| {
            if horizontal {
                (f32::midpoint(r.bottom, r.top), r.left, r.right)
            } else {
                (f32::midpoint(r.left, r.right), r.bottom, r.top)
            }
        })
        .collect();
    raw.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut out = Vec::new();
    let mut start = 0;
    while start < raw.len() {
        let mut end = start + 1;
        while end < raw.len() && (raw[end].0 - raw[start].0).abs() <= COORD_TOL {
            end += 1;
        }
        let mean = raw[start..end].iter().map(|s| s.0).sum::<f32>() / (end - start) as f32;
        let ivs = raw[start..end].iter().map(|s| (s.1, s.2)).collect();
        for (a, b) in merge_1d(ivs, GAP_MERGE_TOL) {
            out.push((mean, a, b));
        }
        start = end;
    }
    out
}

fn partition_components(hs: &[Seg3], vs: &[Seg3]) -> Vec<(Vec<Seg3>, Vec<Seg3>)> {
    let mut parent: Vec<usize> = (0..hs.len() + vs.len()).collect();
    for (hi, &(y, x0, x1)) in hs.iter().enumerate() {
        for (vi, &(x, y0, y1)) in vs.iter().enumerate() {
            if x >= x0 - INTERSECT_TOL
                && x <= x1 + INTERSECT_TOL
                && y >= y0 - INTERSECT_TOL
                && y <= y1 + INTERSECT_TOL
            {
                let (ra, rb) = (
                    dsu_find(&mut parent, hi),
                    dsu_find(&mut parent, hs.len() + vi),
                );
                parent[rb] = ra;
            }
        }
    }
    let mut map: HashMap<usize, (Vec<Seg3>, Vec<Seg3>)> = HashMap::new();
    for (hi, &h) in hs.iter().enumerate() {
        map.entry(dsu_find(&mut parent, hi)).or_default().0.push(h);
    }
    for (vi, &v) in vs.iter().enumerate() {
        map.entry(dsu_find(&mut parent, hs.len() + vi))
            .or_default()
            .1
            .push(v);
    }
    map.into_values()
        .filter(|(h, v)| h.len() >= 2 && v.len() >= 2)
        .collect()
}

fn unique_coords(mut vals: Vec<f32>, descending: bool) -> Vec<f32> {
    vals.sort_by(|a, b| {
        if descending {
            b.total_cmp(a)
        } else {
            a.total_cmp(b)
        }
    });
    let mut out = Vec::new();
    let mut i = 0;
    while i < vals.len() {
        let mut j = i + 1;
        while j < vals.len() && (vals[j] - vals[i]).abs() <= COORD_TOL {
            j += 1;
        }
        out.push(vals[i..j].iter().sum::<f32>() / (j - i) as f32);
        i = j;
    }
    out
}

fn has_wall(segs: &[Seg3], coord: f32, a: f32, b: f32) -> bool {
    let span = (b - a).max(0.0);
    let min_cov = (span * WALL_COVER_RATIO).max(0.25_f32.min(span));
    segs.iter().any(|&(c, s0, s1)| {
        (c - coord).abs() <= COORD_TOL + 0.5 && (s1.min(b) - s0.max(a)) >= min_cov
    })
}

struct LatticeGrid<'a> {
    ys: &'a [f32],
    xs: &'a [f32],
    hs: &'a [Seg3],
    vs: &'a [Seg3],
}

fn expand_cell_span(g: &LatticeGrid<'_>, visited: &[bool], r: usize, c: usize) -> (usize, usize) {
    let (rows, cols) = (g.ys.len() - 1, g.xs.len() - 1);
    let mut cs = 1;
    while c + cs < cols
        && !visited[r * cols + c + cs]
        && !has_wall(g.vs, g.xs[c + cs], g.ys[r + 1], g.ys[r])
    {
        cs += 1;
    }
    let mut rs = 1;
    while r + rs < rows {
        let nr = r + rs;
        let h_open = (0..cs).all(|dc| {
            !visited[nr * cols + c + dc]
                && !has_wall(g.hs, g.ys[nr], g.xs[c + dc], g.xs[c + dc + 1])
        });
        let v_open = (1..cs).all(|dc| !has_wall(g.vs, g.xs[c + dc], g.ys[nr + 1], g.ys[nr]));
        if !h_open || !v_open {
            break;
        }
        rs += 1;
    }
    (rs, cs)
}

fn build_lattice_table(hs: &[Seg3], vs: &[Seg3]) -> Option<TableCandidate> {
    let ys = unique_coords(hs.iter().map(|h| h.0).collect(), true);
    let xs = unique_coords(vs.iter().map(|v| v.0).collect(), false);
    if ys.len() < 2 || xs.len() < 2 {
        return None;
    }
    let (rows, cols) = (ys.len() - 1, xs.len() - 1);
    if (rows < 2 && cols < 2) || rows > MAX_GRID_DIM || cols > MAX_GRID_DIM {
        return None;
    }
    let grid = LatticeGrid {
        ys: &ys,
        xs: &xs,
        hs,
        vs,
    };
    let mut visited = vec![false; rows * cols];
    let mut cells = Vec::with_capacity(rows * cols);
    for r in 0..rows {
        for c in 0..cols {
            if visited[r * cols + c] {
                continue;
            }
            let (rs, cs) = expand_cell_span(&grid, &visited, r, c);
            for dr in 0..rs {
                for dc in 0..cs {
                    visited[(r + dr) * cols + c + dc] = true;
                }
            }
            cells.push(TableCell {
                row: r as u16,
                col: c as u16,
                row_span: rs as u16,
                col_span: cs as u16,
                rect: PdfRect::new(xs[c], ys[r + rs], xs[c + cs], ys[r]),
                text: String::new(),
            });
        }
    }
    (cells.len() >= 2).then(|| {
        (
            PdfRect::new(xs[0], ys[rows], xs[cols], ys[0]),
            rows as u16,
            cols as u16,
            cells,
        )
    })
}

fn median_font(spans: &[&TextSpan]) -> f32 {
    let mut s: Vec<f32> = spans
        .iter()
        .map(|i| i.font_size_pt)
        .filter(|v| v.is_finite() && *v > 1.0)
        .collect();
    if s.is_empty() {
        return 12.0;
    }
    s.sort_by(f32::total_cmp);
    s[s.len() / 2].clamp(6.0, 48.0)
}

fn group_rows<'a>(mut items: Vec<&'a TextSpan>, y_tol: f32) -> Vec<Vec<&'a TextSpan>> {
    items.sort_by(|a, b| {
        f32::midpoint(b.rect.bottom, b.rect.top)
            .total_cmp(&f32::midpoint(a.rect.bottom, a.rect.top))
            .then_with(|| a.rect.left.total_cmp(&b.rect.left))
    });
    let mut rows: Vec<Vec<&'a TextSpan>> = Vec::new();
    let mut anchors: Vec<f32> = Vec::new();
    for item in items {
        let cy = f32::midpoint(item.rect.bottom, item.rect.top);
        if let Some(ly) = anchors.last_mut()
            && (*ly - cy).abs() <= y_tol
            && let Some(row) = rows.last_mut()
        {
            *ly = (*ly * row.len() as f32 + cy) / (row.len() as f32 + 1.0);
            row.push(item);
        } else {
            anchors.push(cy);
            rows.push(vec![item]);
        }
    }
    for r in &mut rows {
        r.sort_by(|a, b| a.rect.left.total_cmp(&b.rect.left));
    }
    rows
}

fn row_chunks(row: &[&TextSpan], gap_tol: f32) -> Vec<(f32, f32, usize)> {
    let mut chunks: Vec<(f32, f32, usize)> = Vec::new();
    for s in row {
        let len = s.text.chars().count();
        if let Some(prev) = chunks.last_mut()
            && s.rect.left - prev.1 <= gap_tol
        {
            prev.1 = prev.1.max(s.rect.right);
            prev.2 += len + 1;
        } else {
            chunks.push((s.rect.left, s.rect.right, len));
        }
    }
    chunks
}

fn row_y_bounds(row: &[&TextSpan]) -> (f32, f32) {
    (
        row.iter()
            .map(|s| s.rect.bottom)
            .fold(f32::INFINITY, f32::min),
        row.iter()
            .map(|s| s.rect.top)
            .fold(f32::NEG_INFINITY, f32::max),
    )
}

fn build_borderless_run(
    run_rows: &[&[&TextSpan]],
    min_gutter: f32,
    chunk_gap: f32,
) -> Option<TableCandidate> {
    if run_rows.len() < 2 {
        return None;
    }
    let mut chunk_rows = Vec::with_capacity(run_rows.len());
    let mut all_iv = Vec::new();
    for row in run_rows {
        let ch = row_chunks(row, chunk_gap);
        if ch.len() < 2 {
            return None;
        }
        all_iv.extend(ch.iter().map(|c| (c.0, c.1)));
        chunk_rows.push(ch);
    }
    let cols_iv = merge_1d(all_iv, min_gutter - 0.01);
    if cols_iv.len() < 2 {
        return None;
    }
    let compact_2col = cols_iv.len() != 2
        || (0..2).any(|ci| {
            chunk_rows
                .iter()
                .filter_map(|chs| {
                    chs.iter()
                        .filter(|c| c.0 >= cols_iv[ci].0 - 1.0 && c.1 <= cols_iv[ci].1 + 1.0)
                        .map(|c| c.2)
                        .max()
                })
                .max()
                .unwrap_or(0)
                <= 32
        });
    if !compact_2col {
        return None;
    }

    let mut xs = vec![cols_iv[0].0 - 1.0];
    xs.extend(cols_iv.windows(2).map(|w| f32::midpoint(w[0].1, w[1].0)));
    xs.push(cols_iv.last()?.1 + 1.0);
    let yb: Vec<(f32, f32)> = run_rows.iter().map(|r| row_y_bounds(r)).collect();
    let mut ys = vec![yb[0].1 + 1.0];
    ys.extend(yb.windows(2).map(|w| f32::midpoint(w[0].0, w[1].1)));
    ys.push(yb.last()?.0 - 1.0);

    let (rows, cols) = (run_rows.len(), cols_iv.len());
    if rows > MAX_GRID_DIM || cols > MAX_GRID_DIM {
        return None;
    }
    let mut cells = Vec::with_capacity(rows * cols);
    for r in 0..rows {
        for c in 0..cols {
            cells.push(TableCell {
                row: r as u16,
                col: c as u16,
                row_span: 1,
                col_span: 1,
                rect: PdfRect::new(xs[c], ys[r + 1], xs[c + 1], ys[r]),
                text: String::new(),
            });
        }
    }
    Some((
        PdfRect::new(xs[0], *ys.last()?, *xs.last()?, ys[0]),
        rows as u16,
        cols as u16,
        cells,
    ))
}

fn detect_borderless(spans: &[&TextSpan]) -> Vec<TableCandidate> {
    if spans.len() < 4 {
        return Vec::new();
    }
    let mf = median_font(spans);
    let rows = group_rows(spans.to_vec(), (mf * 0.55).max(3.5));
    let (chunk_gap, min_gutter, max_gap) = (
        (mf * 1.4).max(8.0),
        (mf * 1.1).max(6.0),
        (mf * 3.0).max(24.0),
    );
    let mut out = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        if row_chunks(&rows[i], chunk_gap).len() < 2 {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < rows.len()
            && row_chunks(&rows[j], chunk_gap).len() >= 2
            && row_y_bounds(&rows[j - 1]).0 - row_y_bounds(&rows[j]).1 <= max_gap
        {
            j += 1;
        }
        let refs: Vec<&[&TextSpan]> = rows[i..j].iter().map(Vec::as_slice).collect();
        if let Some(tbl) = build_borderless_run(&refs, min_gutter, chunk_gap) {
            out.push(tbl);
        }
        i = j;
    }
    out
}

fn format_cell_text(items: Vec<&TextSpan>) -> String {
    if items.is_empty() {
        return String::new();
    }
    let mf = median_font(&items);
    group_rows(items, (mf * 0.55).max(3.0))
        .into_iter()
        .map(|line| {
            let mut s = String::new();
            let mut prev_r = f32::NEG_INFINITY;
            for item in line {
                let txt = item.text.trim();
                if txt.is_empty() {
                    continue;
                }
                if !s.is_empty() && item.rect.left - prev_r > (item.font_size_pt * 0.12).max(1.0) {
                    s.push(' ');
                }
                s.push_str(txt);
                prev_r = prev_r.max(item.rect.right);
            }
            s
        })
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn find_cell(span: &TextSpan, cells: &[TableCell]) -> Option<usize> {
    let (cx, cy, pad) = (
        f32::midpoint(span.rect.left, span.rect.right),
        f32::midpoint(span.rect.bottom, span.rect.top),
        1.5,
    );
    if let Some(idx) = cells.iter().position(|c| {
        cx >= c.rect.left - pad
            && cx <= c.rect.right + pad
            && cy >= c.rect.bottom - pad
            && cy <= c.rect.top + pad
    }) {
        return Some(idx);
    }
    cells
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.rect.intersect(span.rect).map(|x| (i, x.area())))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .filter(|(_, area)| *area > 0.0)
        .map(|(i, _)| i)
}

fn bind_tables(
    cands: Vec<TableCandidate>,
    spans: &mut [TextSpan],
    base: u16,
) -> Vec<StructuredTable> {
    let mut out = Vec::with_capacity(cands.len());
    for (idx, (bounds, rows, cols, mut cells)) in cands.into_iter().enumerate() {
        let tid = base + idx as u16;
        let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); cells.len()];
        for (si, span) in spans.iter_mut().enumerate() {
            if span.table_id.is_some() || span.text.trim().is_empty() || !is_finite_rect(span.rect)
            {
                continue;
            }
            if let Some(ci) = find_cell(span, &cells) {
                span.table_id = Some(tid);
                span.cell_row = Some(cells[ci].row);
                span.cell_col = Some(cells[ci].col);
                span.cell_rect = Some(cells[ci].rect);
                buckets[ci].push(si);
            }
        }
        for (ci, cell) in cells.iter_mut().enumerate() {
            cell.text = format_cell_text(buckets[ci].iter().map(|&si| &spans[si]).collect());
        }
        out.push(StructuredTable {
            table_id: tid,
            bounds,
            rows,
            cols,
            cells,
        });
    }
    out
}

/// Detect 2D tables from PDF ruling segments (with borderless gutter fallback),
/// annotate matching `TextSpan`s in-place, and return structured tables.
pub fn detect_tables(segments: &TableLineSegments, spans: &mut [TextSpan]) -> Vec<StructuredTable> {
    let hs = cluster_lines(&segments.horizontal, true);
    let vs = cluster_lines(&segments.vertical, false);
    let lattice: Vec<TableCandidate> = partition_components(&hs, &vs)
        .into_iter()
        .filter_map(|(h, v)| build_lattice_table(&h, &v))
        .collect();
    let mut tables = bind_tables(lattice, spans, 0);

    let free: Vec<&TextSpan> = spans
        .iter()
        .filter(|s| s.table_id.is_none() && !s.text.trim().is_empty() && is_finite_rect(s.rect))
        .collect();
    let borderless = detect_borderless(&free);
    tables.extend(bind_tables(borderless, spans, tables.len() as u16));

    tables.sort_by(|a, b| {
        b.bounds
            .top
            .total_cmp(&a.bounds.top)
            .then_with(|| a.bounds.left.total_cmp(&b.bounds.left))
    });
    let mut remap = HashMap::new();
    for (idx, tbl) in tables.iter_mut().enumerate() {
        remap.insert(tbl.table_id, idx as u16);
        tbl.table_id = idx as u16;
    }
    for span in spans.iter_mut() {
        if let Some(old) = span.table_id
            && let Some(&new_id) = remap.get(&old)
        {
            span.table_id = Some(new_id);
        }
    }
    tables
}

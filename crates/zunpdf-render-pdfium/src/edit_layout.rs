//! Text object extraction, line/paragraph clustering, wrapping, and rotated baseline geometry.

use pdfium_render::prelude::*;
use unicode_normalization::UnicodeNormalization;
use zunpdf_core::{
    EditableTextBlock, PdfRect, TableLineSegments, TextEditCommit, ZunError, ZunResult,
};

use crate::legacy_vn::{decode_legacy_vn_str, detect_legacy_vn_font};
use crate::text::{to_core_rect, union_rects};
use crate::vector_rules::{clamp_bounds_against_ruling_walls, segment_crosses_vertical_wall};

pub(crate) struct ObjTextPiece {
    pub obj_idx: u32,
    pub rect: PdfRect,
    pub text: String,
    pub font_family: String,
    pub font_size_pt: f32,
    pub style: [bool; 4], // [bold, italic, serif, monospace]
    pub rgb: [u8; 3],
    pub angle_deg: f32,
    pub is_invisible: bool,
    pub along_pos: f32,
    pub along_end: f32,
    pub baseline_y: f32,
}

fn rect_along_span(rect: PdfRect, cos_a: f32, sin_a: f32) -> (f32, f32) {
    let corners = [
        (rect.left, rect.bottom),
        (rect.right, rect.bottom),
        (rect.left, rect.top),
        (rect.right, rect.top),
    ];
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for (x, y) in corners {
        let p = x * cos_a + y * sin_a;
        lo = lo.min(p);
        hi = hi.max(p);
    }
    (lo, hi)
}

pub(crate) fn angle_diff_deg(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

pub(crate) struct LineCluster(pub PdfRect, pub f32, pub Vec<ObjTextPiece>);

pub(crate) struct ParagraphCluster(pub PdfRect, pub Vec<LineCluster>);

pub(crate) struct WrappedLayout {
    pub lines: Vec<String>,
    pub line_widths_pt: Vec<f32>,
    pub font_size_pt: f32,
    pub line_height_pt: f32,
}

pub(crate) fn p_ctx<T, E: std::fmt::Display>(res: Result<T, E>, ctx: &str) -> ZunResult<T> {
    res.map_err(|err| ZunError::PdfOpen(format!("{ctx}: {err}")))
}

pub(crate) const fn pt(val: f32) -> PdfPoints {
    PdfPoints::new(val)
}

fn detect_style_flags(font: &PdfFont<'_>, name: &str, fam: &str) -> [bool; 4] {
    let lc = format!("{name} {fam}").to_ascii_lowercase();
    let has = |keys: &[&str]| keys.iter().any(|k| lc.contains(k));
    let w_bold = font.weight().is_ok_and(|w| {
        use PdfFontWeight as W;
        matches!(
            w,
            W::Weight600 | W::Weight700Bold | W::Weight800 | W::Weight900
        ) || matches!(w, W::Custom(v) if v >= 600)
    });
    let italic = font.is_italic() || font.italic_angle().is_ok_and(|a| a != 0);
    [
        w_bold || font.is_bold_reenforced() || has(&["bold", "black", "heavy", "semibold"]),
        italic || has(&["italic", "oblique"]),
        font.is_serif() || has(&["times", "serif", "georgia", "cambria", "garamond"]),
        font.is_fixed_pitch() || has(&["mono", "courier", "consola"]),
    ]
}

pub(crate) fn extract_text_pieces(page: &PdfPage<'_>) -> Vec<ObjTextPiece> {
    let mut pieces = Vec::new();
    for idx in 0..page.objects().len() {
        let Ok(obj) = page.objects().get(idx) else {
            continue;
        };
        let Some(tobj) = obj.as_text_object() else {
            continue;
        };
        let Ok(bounds) = tobj.bounds() else { continue };
        let (raw_text, rect) = (tobj.text(), to_core_rect(bounds.to_rect()));
        if raw_text.trim().is_empty() || (rect.width() <= 0.05 && rect.height() <= 0.05) {
            continue;
        }
        let font = tobj.font();
        let (fname, ffam) = (font.name(), font.family());
        let enc = detect_legacy_vn_font(&fname).or_else(|| detect_legacy_vn_font(&ffam));
        let text: String = enc
            .map_or_else(|| raw_text.clone(), |e| decode_legacy_vn_str(&raw_text, e))
            .nfc()
            .collect();
        if text.trim().is_empty() {
            continue;
        }
        let style = detect_style_flags(&font, &fname, &ffam);
        let mat = tobj.matrix().unwrap_or(PdfMatrix::IDENTITY);
        let raw_ang = mat.b().atan2(mat.a()).to_degrees();
        let rgb = tobj
            .fill_color()
            .map_or([0, 0, 0], |c| [c.red(), c.green(), c.blue()]);
        let is_invisible = matches!(
            tobj.render_mode(),
            PdfPageTextRenderMode::Invisible | PdfPageTextRenderMode::InvisibleClipping
        );
        let angle_deg = if raw_ang.abs() < 0.1 { 0.0 } else { raw_ang };
        let rad = angle_deg.to_radians();
        let (cos_a, sin_a) = (rad.cos(), rad.sin());
        let (along_pos, along_end) = rect_along_span(rect, cos_a, sin_a);
        pieces.push(ObjTextPiece {
            obj_idx: idx as u32,
            rect,
            text,
            font_family: if ffam.trim().is_empty() { fname } else { ffam },
            font_size_pt: tobj.scaled_font_size().value.max(4.0),
            style,
            rgb,
            angle_deg,
            is_invisible,
            along_pos,
            along_end,
            baseline_y: -mat.e() * sin_a + mat.f() * cos_a,
        });
    }
    pieces
}

fn color_close(a: [u8; 3], b: [u8; 3]) -> bool {
    (i16::from(a[0]) - i16::from(b[0])).abs() <= 24
        && (i16::from(a[1]) - i16::from(b[1])).abs() <= 24
        && (i16::from(a[2]) - i16::from(b[2])).abs() <= 24
}

fn can_join_line(line: &LineCluster, piece: &ObjTextPiece, vertical_walls: &[PdfRect]) -> bool {
    let first = &line.2[0];
    let last = line.2.last().unwrap_or(first);
    let ratio = piece.font_size_pt / first.font_size_pt.max(1.0);
    let max_sz = first.font_size_pt.max(piece.font_size_pt);
    let line_min = line
        .2
        .iter()
        .map(|p| p.along_pos)
        .fold(f32::INFINITY, f32::min);
    let line_max = line
        .2
        .iter()
        .map(|p| p.along_end)
        .fold(f32::NEG_INFINITY, f32::max);
    let along_ok =
        piece.along_pos <= line_max + max_sz * 1.8 && piece.along_end >= line_min - max_sz * 0.6;
    first.is_invisible == piece.is_invisible
        && angle_diff_deg(first.angle_deg, piece.angle_deg) <= 5.0
        && (0.78..=1.28).contains(&ratio)
        && first.style[0] == piece.style[0]
        && first.style[1] == piece.style[1]
        && first.style[3] == piece.style[3]
        && color_close(first.rgb, piece.rgb)
        && (piece.baseline_y - line.1).abs() <= max_sz * 0.45
        && along_ok
        && !segment_crosses_vertical_wall(last.rect, piece.rect, vertical_walls)
}

pub(crate) fn cluster_lines(
    mut pieces: Vec<ObjTextPiece>,
    vertical_walls: &[PdfRect],
) -> Vec<LineCluster> {
    pieces.sort_by(|a, b| {
        a.along_pos
            .total_cmp(&b.along_pos)
            .then(b.baseline_y.total_cmp(&a.baseline_y))
    });
    let mut lines: Vec<LineCluster> = Vec::new();
    for p in pieces {
        if let Some(l) = lines
            .iter_mut()
            .find(|l| can_join_line(l, &p, vertical_walls))
        {
            l.0 = union_rects(&[l.0, p.rect]).unwrap_or(l.0);
            l.2.push(p);
        } else {
            lines.push(LineCluster(p.rect, p.baseline_y, vec![p]));
        }
    }
    for l in &mut lines {
        l.2.sort_by(|a, b| a.along_pos.total_cmp(&b.along_pos));
    }
    lines
}

pub(crate) fn join_line_text(pieces: &[ObjTextPiece]) -> String {
    let (mut out, mut prev_end, mut prev_ws_count) = (String::new(), None::<f32>, 0usize);
    for p in pieces {
        let lead_ws = p.text.chars().take_while(|c| c.is_whitespace()).count();
        let trail_ws = p
            .text
            .chars()
            .rev()
            .take_while(|c| c.is_whitespace())
            .count();
        let t = p.text.trim();
        if t.is_empty() {
            prev_ws_count = prev_ws_count.saturating_add(p.text.chars().count().max(1));
            continue;
        }
        let gap = prev_end.map_or(0.0, |pe| p.along_pos - pe);
        if !out.is_empty() && !out.ends_with(' ') {
            let explicit_ws = prev_ws_count.saturating_add(lead_ws);
            let gap_spaces = if gap > p.font_size_pt * 0.45 {
                ((gap / (p.font_size_pt.max(4.0) * 0.28)).round() as usize).clamp(1, 8)
            } else {
                usize::from(gap > p.font_size_pt * 0.16 || explicit_ws > 0)
            };
            let n_spaces = explicit_ws.max(gap_spaces).clamp(0, 8);
            for _ in 0..n_spaces {
                out.push(' ');
            }
        }
        out.push_str(t);
        prev_end = Some(p.along_end);
        prev_ws_count = trail_ws;
    }
    out
}

fn can_join_paragraph(para: &ParagraphCluster, line: &LineCluster) -> bool {
    let Some(prev) = para.1.last() else {
        return false;
    };
    let (pf, cf) = (&prev.2[0], &line.2[0]);
    let (ratio, sz, gap_y) = (
        cf.font_size_pt / pf.font_size_pt.max(1.0),
        pf.font_size_pt.max(cf.font_size_pt),
        prev.1 - line.1,
    );
    let ov_x = (prev.0.right.min(line.0.right) - prev.0.left.max(line.0.left)).max(0.0);
    let min_w = prev.0.width().min(line.0.width()).max(1.0);
    let aligned = if pf.angle_deg.abs() <= 0.25 {
        (prev.0.left - line.0.left).abs() <= sz * 2.5 || ov_x >= min_w * 0.35
    } else {
        (pf.along_pos - cf.along_pos).abs() <= sz * 2.5
    };
    pf.is_invisible == cf.is_invisible
        && angle_diff_deg(pf.angle_deg, cf.angle_deg) <= 5.0
        && (0.82..=1.22).contains(&ratio)
        && pf.style[0] == cf.style[0]
        && pf.style[1] == cf.style[1]
        && pf.style[3] == cf.style[3]
        && color_close(pf.rgb, cf.rgb)
        && (sz * 0.65..=sz * 1.85).contains(&gap_y)
        && aligned
}

pub(crate) fn cluster_paragraphs(mut lines: Vec<LineCluster>) -> Vec<ParagraphCluster> {
    lines.sort_by(|a, b| {
        b.1.total_cmp(&a.1)
            .then_with(|| a.2[0].along_pos.total_cmp(&b.2[0].along_pos))
    });
    let mut paras: Vec<ParagraphCluster> = Vec::new();
    for line in lines {
        if let Some(target) = paras
            .iter_mut()
            .rev()
            .find(|p| can_join_paragraph(p, &line))
        {
            target.0 = union_rects(&[target.0, line.0]).unwrap_or(target.0);
            target.1.push(line);
        } else {
            paras.push(ParagraphCluster(line.0, vec![line]));
        }
    }
    paras
}

pub(crate) fn compute_collision_bounds(
    blocks: &mut [EditableTextBlock],
    page_box: PdfRect,
    ruling_lines: Option<&TableLineSegments>,
) {
    let rects: Vec<PdfRect> = blocks.iter().map(|b| b.rect).collect();
    for (i, blk) in blocks.iter_mut().enumerate() {
        let max_r = rects
            .iter()
            .enumerate()
            .filter(|&(j, o)| {
                i != j
                    && o.top > blk.rect.bottom - 2.0
                    && o.bottom < blk.rect.top + 2.0
                    && o.left > blk.rect.right - 2.0
            })
            .fold(
                (page_box.right - 12.0).max(blk.rect.right),
                |acc, (_, o)| acc.min(o.left - 4.0),
            )
            .max(blk.rect.right);
        let max_b = rects
            .iter()
            .enumerate()
            .filter(|&(j, o)| {
                i != j
                    && o.right > blk.rect.left - 2.0
                    && o.left < max_r
                    && o.top < blk.rect.bottom + 2.0
            })
            .fold(
                (page_box.bottom + 12.0).min(blk.rect.bottom),
                |acc, (_, o)| acc.max(o.top + 4.0),
            )
            .min(blk.rect.bottom);
        (blk.max_right_pt, blk.max_bottom_pt) = (max_r, max_b);
        if let Some(lines) = ruling_lines {
            clamp_bounds_against_ruling_walls(
                blk.rect,
                &mut blk.max_right_pt,
                &mut blk.max_bottom_pt,
                lines,
            );
        }
    }
}

fn measure_line_width(doc: &PdfDocument<'_>, text: &str, font: PdfFontToken, sz: f32) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    PdfPageTextObject::new(doc, text, font, pt(sz))
        .and_then(|o| o.bounds())
        .map_or_else(
            |_| (text.chars().count() as f32) * sz * 0.52,
            |b| b.width().value,
        )
}

fn tokenize_preserving_spaces(para: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let bytes = para.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ws_start = i;
        while i < bytes.len() && para[i..].chars().next().is_some_and(char::is_whitespace) {
            i += para[i..].chars().next().map_or(1, char::len_utf8);
        }
        let word_start = i;
        while i < bytes.len() && para[i..].chars().next().is_some_and(|c| !c.is_whitespace()) {
            i += para[i..].chars().next().map_or(1, char::len_utf8);
        }
        if i > word_start {
            out.push((&para[ws_start..word_start], &para[word_start..i]));
        }
    }
    out
}

fn push_wrapped_word(
    doc: &PdfDocument<'_>,
    word: &str,
    font: PdfFontToken,
    sz: f32,
    max_w: f32,
    lines: &mut Vec<(String, f32)>,
) -> String {
    if measure_line_width(doc, word, font, sz) <= max_w {
        return word.to_string();
    }
    let mut chunk = String::new();
    for ch in word.chars() {
        let mut cand = chunk.clone();
        cand.push(ch);
        if measure_line_width(doc, &cand, font, sz) <= max_w || chunk.is_empty() {
            chunk = cand;
        } else {
            let w = measure_line_width(doc, &chunk, font, sz);
            lines.push((std::mem::take(&mut chunk), w));
            chunk.push(ch);
        }
    }
    chunk
}

fn wrap_paragraph(
    doc: &PdfDocument<'_>,
    para: &str,
    font: PdfFontToken,
    sz: f32,
    max_w: f32,
) -> Vec<(String, f32)> {
    let trimmed = para.trim();
    if trimmed.is_empty() {
        return vec![(String::new(), 0.0)];
    }
    let (mut lines, mut cur) = (Vec::new(), String::new());
    for (ws, word) in tokenize_preserving_spaces(trimmed) {
        if cur.is_empty() {
            cur = push_wrapped_word(doc, word, font, sz, max_w, &mut lines);
            continue;
        }
        let sep = if ws.is_empty() { " " } else { ws };
        let cand = format!("{cur}{sep}{word}");
        if measure_line_width(doc, &cand, font, sz) <= max_w {
            cur = cand;
        } else {
            let w = measure_line_width(doc, &cur, font, sz);
            lines.push((std::mem::take(&mut cur), w));
            cur = push_wrapped_word(doc, word, font, sz, max_w, &mut lines);
        }
    }
    if !cur.is_empty() {
        let w = measure_line_width(doc, &cur, font, sz);
        lines.push((cur, w));
    }
    lines
}

pub(crate) fn layout_wrapped_text(
    doc: &PdfDocument<'_>,
    text: &str,
    font: PdfFontToken,
    commit: &TextEditCommit,
) -> WrappedLayout {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        let sz = commit.font_size_pt.max(4.0);
        return WrappedLayout {
            lines: Vec::new(),
            line_widths_pt: Vec::new(),
            font_size_pt: sz,
            line_height_pt: sz * 1.22,
        };
    }
    let rad = commit.angle_deg.to_radians();
    let vertical_ish = commit.angle_deg.abs() > 0.25 && rad.sin().abs() > rad.cos().abs();
    let (avail_w, avail_h) = if vertical_ish {
        let span_h = if rad.sin() < 0.0 {
            (commit.orig_rect.top - commit.max_bottom_pt).max(commit.orig_rect.height())
        } else {
            commit.orig_rect.height()
        };
        (
            span_h.max(24.0),
            commit.orig_rect.width().max(commit.font_size_pt * 1.25),
        )
    } else {
        let span_w = if rad.cos() < 0.0 {
            commit.orig_rect.width()
        } else {
            (commit.max_right_pt - commit.orig_rect.left).max(
                commit
                    .orig_rect
                    .width()
                    .min(commit.max_right_pt - commit.orig_rect.left),
            )
        };
        (
            span_w.max(12.0),
            (commit.orig_rect.top - commit.max_bottom_pt)
                .max(commit.orig_rect.height())
                .max(commit.font_size_pt * 1.25),
        )
    };
    let mut last_layout = WrappedLayout {
        lines: Vec::new(),
        line_widths_pt: Vec::new(),
        font_size_pt: commit.font_size_pt.max(4.0),
        line_height_pt: commit.font_size_pt.max(4.0) * 1.22,
    };
    for scale in [1.0_f32, 0.96, 0.92, 0.88, 0.85] {
        let sz = (commit.font_size_pt * scale).max(4.0);
        let lh = sz * 1.22;
        let (mut lines, mut line_widths) = (Vec::new(), Vec::new());
        for para in trimmed.split('\n') {
            for (line, w) in wrap_paragraph(doc, para, font, sz, avail_w) {
                lines.push(line);
                line_widths.push(w);
            }
        }
        last_layout = WrappedLayout {
            lines,
            line_widths_pt: line_widths,
            font_size_pt: sz,
            line_height_pt: lh,
        };
        if (last_layout.lines.len().max(1) as f32) * lh <= avail_h + 1.0 {
            return last_layout;
        }
    }
    last_layout
}

pub(crate) fn measure_first_line_visual_top(
    doc: &PdfDocument<'_>,
    layout: &WrappedLayout,
    font: PdfFontToken,
    ascent_pt: f32,
) -> f32 {
    let Some(first_line) = layout.lines.iter().find(|l| !l.trim().is_empty()) else {
        return ascent_pt;
    };
    PdfPageTextObject::new(doc, first_line, font, pt(layout.font_size_pt))
        .and_then(|o| o.bounds())
        .map(|b| b.top().value)
        .ok()
        .filter(|&v| v.is_finite() && v > 0.5)
        .unwrap_or(ascent_pt)
}

pub(crate) fn rotated_baseline_anchor(
    orig_rect: PdfRect,
    visual_top: f32,
    angle_deg: f32,
) -> (f32, f32) {
    if angle_deg.abs() <= 0.25 {
        return (orig_rect.left, orig_rect.top - visual_top);
    }
    let norm = angle_deg.rem_euclid(360.0);
    if (norm - 90.0).abs() < 1.0 {
        (orig_rect.left + visual_top, orig_rect.bottom)
    } else if (norm - 180.0).abs() < 1.0 {
        (orig_rect.right, orig_rect.bottom + visual_top)
    } else if (norm - 270.0).abs() < 1.0 {
        (orig_rect.right - visual_top, orig_rect.top)
    } else {
        let rad = angle_deg.to_radians();
        let (cos_a, sin_a) = (rad.cos(), rad.sin());
        if sin_a >= 0.0 && cos_a >= 0.0 {
            (orig_rect.left + visual_top * sin_a, orig_rect.bottom)
        } else if sin_a >= 0.0 {
            (orig_rect.right, orig_rect.bottom - visual_top * cos_a)
        } else if cos_a < 0.0 {
            (orig_rect.right + visual_top * sin_a, orig_rect.top)
        } else {
            (orig_rect.left, orig_rect.top - visual_top * cos_a)
        }
    }
}

pub(crate) fn line_step_vector(angle_deg: f32, line_height: f32) -> (f32, f32) {
    if angle_deg.abs() <= 0.25 {
        (0.0, -line_height)
    } else {
        let rad = angle_deg.to_radians();
        (rad.sin() * line_height, -rad.cos() * line_height)
    }
}

pub(crate) fn alignment_box_span(commit: &TextEditCommit) -> f32 {
    let rad = commit.angle_deg.to_radians();
    let vertical_ish = commit.angle_deg.abs() > 0.25 && rad.sin().abs() > rad.cos().abs();
    if vertical_ish {
        if rad.sin() < 0.0 {
            (commit.orig_rect.top - commit.max_bottom_pt).max(commit.orig_rect.height())
        } else {
            commit.orig_rect.height()
        }
    } else if rad.cos() < 0.0 {
        commit.orig_rect.width()
    } else {
        (commit.orig_rect.right.max(commit.max_right_pt) - commit.orig_rect.left).max(0.0)
    }
}

pub(crate) fn line_align_offset(
    layout: &WrappedLayout,
    line_idx: usize,
    commit: &TextEditCommit,
) -> f32 {
    let line_w = layout.line_widths_pt.get(line_idx).copied().unwrap_or(0.0);
    let box_span = alignment_box_span(commit);
    match commit.text_align.as_deref().map(str::trim) {
        Some("center") => ((box_span - line_w) * 0.5).max(0.0),
        Some("right") => (box_span - line_w).max(0.0),
        _ => 0.0,
    }
}

pub(crate) fn line_position_for_index(
    anchor: (f32, f32),
    step: (f32, f32),
    angle_deg: f32,
    line_idx: usize,
    align_offset_pt: f32,
) -> (f32, f32) {
    let idx_f = line_idx as f32;
    let (cos_a, sin_a) = if angle_deg.abs() <= 0.25 {
        (1.0, 0.0)
    } else {
        let rad = angle_deg.to_radians();
        (rad.cos(), rad.sin())
    };
    (
        anchor.0 + idx_f * step.0 + align_offset_pt * cos_a,
        anchor.1 + idx_f * step.1 + align_offset_pt * sin_a,
    )
}

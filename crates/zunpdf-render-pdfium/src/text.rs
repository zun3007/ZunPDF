//! Positioned text spans, Excel TSV table extraction, full-text search, native split, and PNG export.

use std::path::Path;

use image::{ImageFormat, RgbaImage};
use pdfium_render::prelude::*;
use zunpdf_core::{
    OcrTextBlock, PdfRect, PrintPageSubset, RgbaFrame, SearchMatch, SearchOptions,
    TableLineSegments, TextSpan, ZunError, ZunResult, atomic_replace_file,
    cluster_spans_to_tsv_with_lines, detect_tables, order_spans_xy_cut, parse_page_ranges,
};

use crate::legacy_vn::{
    LegacyVnEncoding, decode_tcvn3_char, decode_vni_standalone, detect_legacy_vn_font,
    try_combine_vni_pair, unicode_to_legacy_byte,
};
use crate::render::{TempFileGuard, maybe_reencrypt_source, open_document_path, temp_output_path};
use crate::vector_rules::{extract_page_ruling_lines, segment_crosses_vertical_wall};

type PdfiumRect = pdfium_render::prelude::PdfRect;

pub(crate) fn to_core_rect(r: PdfiumRect) -> PdfRect {
    PdfRect::new(
        r.left().value,
        r.bottom().value,
        r.right().value,
        r.top().value,
    )
}

pub(crate) fn union_rects(rects: &[PdfRect]) -> Option<PdfRect> {
    let mut iter = rects.iter().copied();
    let first = iter.next()?;
    Some(iter.fold(first, |acc, r| {
        PdfRect::new(
            acc.left.min(r.left),
            acc.bottom.min(r.bottom),
            acc.right.max(r.right),
            acc.top.max(r.top),
        )
    }))
}

fn rects_overlap_or_center_inside(span: PdfRect, filter: PdfRect) -> bool {
    let cx = f32::midpoint(span.left, span.right);
    let cy = f32::midpoint(span.bottom, span.top);
    let center_inside =
        cx >= filter.left && cx <= filter.right && cy >= filter.bottom && cy <= filter.top;
    let overlaps = span.left < filter.right
        && span.right > filter.left
        && span.bottom < filter.top
        && span.top > filter.bottom;
    center_inside || overlaps
}

struct CharRunAcc {
    text: String,
    char_boxes: Vec<PdfRect>,
    rect: PdfRect,
    last_char_rect: PdfRect,
    font_size_pt: f32,
    angle_deg: f32,
    last_right: f32,
    baseline_pos: f32,
    pending_vni_base: Option<char>,
}

impl CharRunAcc {
    fn into_span(self, filter_rect: Option<PdfRect>) -> Option<TextSpan> {
        let chars: Vec<char> = self.text.chars().collect();
        let start = chars.iter().position(|c| !c.is_whitespace())?;
        let end = chars.iter().rposition(|c| !c.is_whitespace())? + 1;
        let trimmed_text: String = chars[start..end].iter().collect();
        let trimmed_boxes = self.char_boxes[start..end].to_vec();
        let rect = union_rects(&trimmed_boxes).unwrap_or(self.rect);
        if let Some(filter) = filter_rect
            && !rects_overlap_or_center_inside(rect, filter)
        {
            return None;
        }
        Some(TextSpan {
            text: trimmed_text,
            rect,
            font_size_pt: self.font_size_pt,
            angle_deg: self.angle_deg,
            char_boxes: trimmed_boxes,
            block_id: 0,
            column_id: 0,
            table_id: None,
            cell_row: None,
            cell_col: None,
            cell_rect: None,
        })
    }
}

fn is_vertical_angle(angle_deg: f32) -> bool {
    let norm = angle_deg.rem_euclid(180.0);
    (norm - 90.0).abs() < 25.0
}

fn char_baseline_pos(ch: &PdfPageTextChar<'_>, ch_rect: PdfRect, angle_deg: f32) -> f32 {
    let is_vert = is_vertical_angle(angle_deg);
    if let Ok((ox, oy)) = ch.origin() {
        return if is_vert { ox.value } else { oy.value };
    }
    if is_vert {
        ch_rect.left
    } else {
        ch_rect.bottom
    }
}

fn should_break_char_run(
    run: &CharRunAcc,
    ch_rect: PdfRect,
    baseline_pos: f32,
    font_size: f32,
    angle_deg: f32,
    vertical_walls: &[PdfRect],
) -> bool {
    let raw_diff = (angle_deg - run.angle_deg).rem_euclid(360.0);
    let angle_diff = raw_diff.min(360.0 - raw_diff);
    if angle_diff > 6.0 {
        return true;
    }
    let size_ratio = font_size.max(0.5) / run.font_size_pt.max(0.5);
    if !(0.78..=1.28).contains(&size_ratio) {
        return true;
    }
    let tol_y = run.font_size_pt.max(4.0) * 0.45;
    if (baseline_pos - run.baseline_pos).abs() > tol_y {
        return true;
    }
    let gap_limit = run.font_size_pt.max(4.0) * 1.15;
    if is_vertical_angle(angle_deg) {
        let gap_y =
            (ch_rect.bottom - run.last_char_rect.top).max(run.last_char_rect.bottom - ch_rect.top);
        return gap_y > gap_limit;
    }
    if segment_crosses_vertical_wall(run.last_char_rect, ch_rect, vertical_walls) {
        return true;
    }
    let gap_x = ch_rect.left - run.last_right;
    let backward_jump = ch_rect.right < run.rect.left - font_size * 0.5;
    backward_jump || gap_x > gap_limit
}

fn is_non_degenerate_rect(r: PdfRect) -> bool {
    (r.right - r.left).abs() > 0.01 || (r.top - r.bottom).abs() > 0.01
}

fn clamp_optical_vertical(
    rect: PdfRect,
    ch: &PdfPageTextChar<'_>,
    tight: Option<PdfRect>,
) -> PdfRect {
    let angle_deg = ch.angle_degrees().unwrap_or(0.0);
    if is_vertical_angle(angle_deg) {
        return rect;
    }
    let Ok((_, oy)) = ch.origin() else {
        return rect;
    };
    let sz = ch.scaled_font_size().value.max(2.5);
    let norm_ang = angle_deg.rem_euclid(360.0);
    let (opt_bot, opt_top) = if (norm_ang - 180.0).abs() < 25.0 {
        (oy.value - 0.78 * sz, oy.value + 0.24 * sz)
    } else {
        (oy.value - 0.24 * sz, oy.value + 0.78 * sz)
    };
    let (clamp_bot, clamp_top) = if let Some(t) = tight.filter(|r| (r.top - r.bottom).abs() > 0.01)
    {
        (
            opt_bot.min(t.bottom - 0.03 * sz),
            opt_top.max(t.top + 0.03 * sz),
        )
    } else {
        (opt_bot, opt_top)
    };
    let new_bot = rect.bottom.max(clamp_bot);
    let new_top = rect.top.min(clamp_top);
    if new_top > new_bot + 0.01 {
        PdfRect::new(rect.left, new_bot, rect.right, new_top)
    } else {
        rect
    }
}

/// Canonical per-character glyph cell: `loose_bounds` clamped optically to `origin_y` + `tight_bounds`.
pub(crate) fn char_effective_rect(ch: &PdfPageTextChar<'_>) -> Option<PdfRect> {
    let loose = ch.loose_bounds().ok().map(to_core_rect);
    let tight = ch.tight_bounds().ok().map(to_core_rect);
    let raw = if let Some(l) = loose
        && is_non_degenerate_rect(l)
    {
        if let Some(t) = tight
            && (t.top - t.bottom).abs() > 0.01
        {
            PdfRect::new(l.left, l.bottom.min(t.bottom), l.right, l.top.max(t.top))
        } else {
            l
        }
    } else if let Some(t) = tight
        && is_non_degenerate_rect(t)
    {
        t
    } else {
        return None;
    };
    Some(clamp_optical_vertical(raw, ch, tight))
}

pub(crate) fn is_vni_combinable_base(ch: char) -> bool {
    matches!(
        unicode_to_legacy_byte(ch),
        Some(
            b'A' | b'a'
                | b'E'
                | b'e'
                | b'I'
                | b'i'
                | b'O'
                | b'o'
                | 0xD4
                | 0xF4
                | b'U'
                | b'u'
                | 0xD6
                | 0xF6
                | b'Y'
                | b'y'
        )
    )
}

fn try_merge_vni_in_run(
    run: &mut CharRunAcc,
    uc: char,
    ch_rect: PdfRect,
    baseline_pos: f32,
    font_size: f32,
    angle_deg: f32,
    vertical_walls: &[PdfRect],
) -> bool {
    if should_break_char_run(
        run,
        ch_rect,
        baseline_pos,
        font_size,
        angle_deg,
        vertical_walls,
    ) {
        return false;
    }
    let Some(base) = run.pending_vni_base.take() else {
        return false;
    };
    let Some(combined) = try_combine_vni_pair(base, uc) else {
        return false;
    };
    run.text.pop();
    run.text.push(combined);
    if let Some(last_box) = run.char_boxes.last_mut() {
        *last_box = PdfRect::new(
            last_box.left.min(ch_rect.left),
            last_box.bottom.min(ch_rect.bottom),
            last_box.right.max(ch_rect.right),
            last_box.top.max(ch_rect.top),
        );
    }
    run.rect = PdfRect::new(
        run.rect.left.min(ch_rect.left),
        run.rect.bottom.min(ch_rect.bottom),
        run.rect.right.max(ch_rect.right),
        run.rect.top.max(ch_rect.top),
    );
    run.last_char_rect = PdfRect::new(
        run.last_char_rect.left.min(ch_rect.left),
        run.last_char_rect.bottom.min(ch_rect.bottom),
        run.last_char_rect.right.max(ch_rect.right),
        run.last_char_rect.top.max(ch_rect.top),
    );
    run.last_right = run.last_right.max(ch_rect.right);
    true
}

fn push_non_ws_char(
    spans: &mut Vec<TextSpan>,
    active: &mut Option<CharRunAcc>,
    ch: &PdfPageTextChar<'_>,
    uc: char,
    filter_rect: Option<PdfRect>,
    vertical_walls: &[PdfRect],
) {
    let Some(ch_rect) = char_effective_rect(ch) else {
        if let Some(run) = active.as_mut() {
            run.pending_vni_base = None;
        }
        return;
    };
    let font_size = ch.scaled_font_size().value.max(2.5);
    let angle_deg = ch.angle_degrees().unwrap_or(0.0);
    let baseline_pos = char_baseline_pos(ch, ch_rect, angle_deg);
    let legacy_enc = detect_legacy_vn_font(&ch.font_name());

    if matches!(legacy_enc, Some(LegacyVnEncoding::Vni))
        && let Some(run) = active.as_mut()
        && try_merge_vni_in_run(
            run,
            uc,
            ch_rect,
            baseline_pos,
            font_size,
            angle_deg,
            vertical_walls,
        )
    {
        return;
    }

    let decoded = match legacy_enc {
        Some(LegacyVnEncoding::Tcvn3 { all_caps }) => decode_tcvn3_char(uc, all_caps),
        Some(LegacyVnEncoding::Vni) => decode_vni_standalone(uc),
        None => uc,
    };
    let next_vni_base = (matches!(legacy_enc, Some(LegacyVnEncoding::Vni))
        && is_vni_combinable_base(uc))
    .then_some(uc);

    let break_now = active.as_ref().is_some_and(|run| {
        should_break_char_run(
            run,
            ch_rect,
            baseline_pos,
            font_size,
            angle_deg,
            vertical_walls,
        )
    });
    if break_now && let Some(done) = active.take().and_then(|r| r.into_span(filter_rect)) {
        spans.push(done);
    }
    match active.as_mut() {
        Some(run) => {
            run.rect = PdfRect::new(
                run.rect.left.min(ch_rect.left),
                run.rect.bottom.min(ch_rect.bottom),
                run.rect.right.max(ch_rect.right),
                run.rect.top.max(ch_rect.top),
            );
            run.last_char_rect = ch_rect;
            run.last_right = ch_rect.right;
            run.text.push(decoded);
            run.char_boxes.push(ch_rect);
            run.pending_vni_base = next_vni_base;
        }
        None => {
            *active = Some(CharRunAcc {
                text: decoded.to_string(),
                char_boxes: vec![ch_rect],
                rect: ch_rect,
                last_char_rect: ch_rect,
                font_size_pt: font_size,
                angle_deg,
                last_right: ch_rect.right,
                baseline_pos,
                pending_vni_base: next_vni_base,
            });
        }
    }
}

fn distribute_char_boxes(text: &str, rect: PdfRect, word_boxes: &[[f32; 4]]) -> Vec<PdfRect> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    if !word_boxes.is_empty() && words.len() == word_boxes.len() {
        let mut out = Vec::with_capacity(chars.len());
        let mut word_idx = 0usize;
        let mut char_in_word = 0usize;
        for ch in &chars {
            if ch.is_whitespace() {
                let prev_idx = if char_in_word > 0 {
                    word_idx
                } else {
                    word_idx.saturating_sub(1)
                };
                let next_idx = if char_in_word > 0 {
                    (word_idx + 1).min(word_boxes.len() - 1)
                } else {
                    word_idx.min(word_boxes.len() - 1)
                };
                let prev = word_boxes[prev_idx.min(word_boxes.len() - 1)];
                let next = word_boxes[next_idx];
                let x0 = prev[0].max(prev[2]);
                let x1 = next[0].min(next[2]).max(x0);
                out.push(PdfRect::new(x0, rect.bottom, x1, rect.top));
                if char_in_word > 0 {
                    word_idx = (word_idx + 1).min(word_boxes.len() - 1);
                    char_in_word = 0;
                }
            } else {
                let wb = word_boxes[word_idx.min(word_boxes.len() - 1)];
                let wlen = words[word_idx.min(words.len() - 1)].chars().count().max(1);
                let wl = wb[0].min(wb[2]);
                let wr = wb[0].max(wb[2]);
                let step = (wr - wl) / wlen as f32;
                let cx0 = wl + step * char_in_word as f32;
                let cx1 = wl + step * (char_in_word + 1) as f32;
                out.push(PdfRect::new(cx0, wb[1].min(wb[3]), cx1, wb[1].max(wb[3])));
                char_in_word += 1;
            }
        }
        return out;
    }
    let step = rect.width() / chars.len() as f32;
    (0..chars.len())
        .map(|i| {
            PdfRect::new(
                rect.left + step * i as f32,
                rect.bottom,
                rect.left + step * (i + 1) as f32,
                rect.top,
            )
        })
        .collect()
}

/// Project cached `DocEntry.ocr_blocks` into `TextSpan`s when native page text is empty,
/// and annotate + order all spans via `detect_tables` and `order_spans_xy_cut`.
#[must_use]
pub fn merge_live_ocr_spans(
    mut native_spans: Vec<TextSpan>,
    ocr_blocks: &[OcrTextBlock],
    table_lines: Option<&TableLineSegments>,
    filter_rect: Option<PdfRect>,
) -> Vec<TextSpan> {
    if native_spans.is_empty() && !ocr_blocks.is_empty() {
        for blk in ocr_blocks {
            let trimmed = blk.text.trim();
            if trimmed.is_empty() {
                continue;
            }
            let raw = blk.tight_bbox_pt.unwrap_or(blk.bbox_pt);
            let rect = PdfRect::new(raw[0], raw[1], raw[2], raw[3]);
            if let Some(filter) = filter_rect
                && !rects_overlap_or_center_inside(rect, filter)
            {
                continue;
            }
            let char_boxes = distribute_char_boxes(trimmed, rect, &blk.word_boxes_pt);
            native_spans.push(TextSpan {
                text: trimmed.to_string(),
                rect,
                font_size_pt: (rect.height() * 0.85).clamp(3.0, 144.0),
                angle_deg: blk.angle_deg,
                char_boxes,
                block_id: 0,
                column_id: 0,
                table_id: None,
                cell_row: None,
                cell_col: None,
                cell_rect: None,
            });
        }
    }
    let default_lines = TableLineSegments::default();
    let lines = table_lines.unwrap_or(&default_lines);
    let _ = detect_tables(lines, &mut native_spans);
    order_spans_xy_cut(&mut native_spans);
    native_spans
}

/// Extract raw native `TextSpan`s and effective ruling lines without running table/XY-cut layout twice.
pub(crate) fn extract_page_text_spans_raw_with_lines(
    page: &PdfPage<'_>,
    filter_rect: Option<PdfRect>,
    cached_lines: Option<&TableLineSegments>,
) -> ZunResult<(Vec<TextSpan>, TableLineSegments)> {
    let text_page = page
        .text()
        .map_err(|err| ZunError::PdfOpen(format!("Text load failure: {err}")))?;
    let lines = match cached_lines {
        Some(l) => l.clone(),
        None => extract_page_ruling_lines(page),
    };
    let mut spans = Vec::new();
    let mut active: Option<CharRunAcc> = None;

    for ch in text_page.chars().iter() {
        let Some(uc) = ch.unicode_char() else {
            if let Some(run) = active.as_mut() {
                run.pending_vni_base = None;
            }
            continue;
        };
        if uc == '\r' || uc == '\n' {
            if let Some(done) = active.take().and_then(|r| r.into_span(filter_rect)) {
                spans.push(done);
            }
            continue;
        }
        if uc.is_control() {
            if let Some(run) = active.as_mut() {
                run.pending_vni_base = None;
            }
            continue;
        }
        if uc.is_whitespace() {
            if let Some(run) = active.as_mut() {
                run.pending_vni_base = None;
                if !run.text.ends_with(' ') {
                    let ws_rect = char_effective_rect(&ch).unwrap_or_else(|| {
                        PdfRect::new(
                            run.last_right,
                            run.rect.bottom,
                            run.last_right,
                            run.rect.top,
                        )
                    });
                    run.text.push(' ');
                    run.char_boxes.push(ws_rect);
                }
            }
            continue;
        }
        push_non_ws_char(
            &mut spans,
            &mut active,
            &ch,
            uc,
            filter_rect,
            &lines.vertical,
        );
    }
    if let Some(done) = active.take().and_then(|r| r.into_span(filter_rect)) {
        spans.push(done);
    }
    Ok((spans, lines))
}

/// Extract positioned text runs directly from character stream with ruling-line breaks, table lattice, and XY-cut order.
pub fn extract_page_text_spans_with_lines(
    page: &PdfPage<'_>,
    filter_rect: Option<PdfRect>,
    cached_lines: Option<&TableLineSegments>,
) -> ZunResult<Vec<TextSpan>> {
    let (spans, lines) = extract_page_text_spans_raw_with_lines(page, filter_rect, cached_lines)?;
    Ok(merge_live_ocr_spans(spans, &[], Some(&lines), filter_rect))
}

/// Extract positioned text runs directly from character stream without duplicating overlapping spans.
pub fn extract_page_text_spans(
    page: &PdfPage<'_>,
    filter_rect: Option<PdfRect>,
) -> ZunResult<Vec<TextSpan>> {
    extract_page_text_spans_with_lines(page, filter_rect, None)
}

/// Cluster page (or selection) text spans into tab-separated rows ready for Excel paste.
pub fn extract_table_tsv(page: &PdfPage<'_>, rect: Option<PdfRect>) -> ZunResult<String> {
    extract_table_tsv_with_ocr(page, rect, None, None)
}

/// Cluster page (or live-OCR fallback) text spans into tab-separated rows ready for Excel paste.
pub fn extract_table_tsv_with_ocr(
    page: &PdfPage<'_>,
    rect: Option<PdfRect>,
    ocr_blocks: Option<&[OcrTextBlock]>,
    table_lines: Option<&TableLineSegments>,
) -> ZunResult<String> {
    let (native, lines) = extract_page_text_spans_raw_with_lines(page, rect, table_lines)?;
    let spans = merge_live_ocr_spans(native, ocr_blocks.unwrap_or(&[]), Some(&lines), rect);
    Ok(cluster_spans_to_tsv_with_lines(&spans, Some(&lines)))
}

/// Search a single page and return matches with snippet and segment rects.
pub fn search_page_matches(
    page: &PdfPage<'_>,
    page_index: u32,
    query: &str,
    match_case: bool,
    max_matches: usize,
) -> ZunResult<Vec<SearchMatch>> {
    let options = SearchOptions {
        match_case,
        match_diacritics: true,
        max_matches,
    };
    let (matches, _) = crate::search::search_page_unicode(page, page_index, query, &options)?;
    Ok(matches)
}

fn contiguous_one_based_runs(indices: &[u32]) -> Vec<String> {
    let mut runs = Vec::new();
    let mut idx = 0;
    while idx < indices.len() {
        let start = indices[idx];
        let mut end = start;
        while idx + 1 < indices.len() && indices[idx + 1] == end + 1 {
            idx += 1;
            end = indices[idx];
        }
        if start == end {
            runs.push(format!("{}", start + 1));
        } else {
            runs.push(format!("{}-{}", start + 1, end + 1));
        }
        idx += 1;
    }
    runs
}

/// Losslessly split/extract 1-based page ranges via `PDFium` `FPDF_ImportPages`.
pub fn split_pdf_native(
    pdfium: &Pdfium,
    input: &Path,
    password: Option<&str>,
    range_spec: &str,
    output: &Path,
) -> ZunResult<u32> {
    let src = open_document_path(pdfium, input, password)?;
    let total_pages = src.pages().len().max(0) as u32;
    let selected = parse_page_ranges(range_spec, total_pages, PrintPageSubset::All)?;

    let mut dest = pdfium
        .create_new_pdf()
        .map_err(|err| ZunError::PdfOpen(format!("create_new_pdf failed: {err}")))?;

    for run in contiguous_one_based_runs(&selected) {
        let dest_index = dest.pages().len();
        dest.pages_mut()
            .copy_pages_from_document(&src, &run, dest_index)
            .map_err(|err| {
                ZunError::PdfOpen(format!("FPDF_ImportPages failed for range '{run}': {err}"))
            })?;
    }

    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = dest
        .save_to_bytes()
        .map_err(|err| ZunError::PdfOpen(format!("save_to_bytes failed: {err}")))?;
    drop(dest);
    drop(src);
    let final_bytes = maybe_reencrypt_source(bytes, input, password)?;
    let tmp = temp_output_path(output);
    let mut guard = TempFileGuard::new(tmp.clone());
    std::fs::write(&tmp, final_bytes)?;
    atomic_replace_file(&tmp, output)?;
    guard.disarm();
    Ok(u32::try_from(selected.len()).unwrap_or(u32::MAX))
}

/// Save a rendered RGBA frame directly to a lossless PNG file.
pub fn save_frame_png(frame: &RgbaFrame, out_path: &Path) -> ZunResult<()> {
    let img =
        RgbaImage::from_raw(frame.width, frame.height, frame.pixels.clone()).ok_or_else(|| {
            ZunError::InvalidArgument(format!(
                "Cannot build PNG buffer for {}x{} ({} bytes)",
                frame.width,
                frame.height,
                frame.pixels.len()
            ))
        })?;
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    img.save_with_format(out_path, ImageFormat::Png)
        .map_err(|err| ZunError::InvalidArgument(format!("PNG save failed: {err}")))
}

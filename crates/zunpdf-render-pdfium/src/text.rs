//! Positioned text spans, Excel TSV table extraction, full-text search, native split, and PNG export.

use std::path::Path;

use image::{ImageFormat, RgbaImage};
use pdfium_render::prelude::*;
use zunpdf_core::{
    PdfRect, PrintPageSubset, RgbaFrame, SearchMatch, SearchOptions, TextSpan, ZunError, ZunResult,
    atomic_replace_file, cluster_spans_to_tsv, parse_page_ranges,
};

use crate::legacy_vn::{
    LegacyVnEncoding, decode_tcvn3_char, decode_vni_standalone, detect_legacy_vn_font,
    try_combine_vni_pair, unicode_to_legacy_byte,
};
use crate::render::{TempFileGuard, maybe_reencrypt_source, open_document_path, temp_output_path};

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
    let gap_x = ch_rect.left - run.last_right;
    let backward_jump = ch_rect.right < run.rect.left - font_size * 0.5;
    backward_jump || gap_x > gap_limit
}

fn is_non_degenerate_rect(r: PdfRect) -> bool {
    (r.right - r.left).abs() > 0.01 || (r.top - r.bottom).abs() > 0.01
}

/// Canonical per-character glyph cell: `loose_bounds` unioned vertically with non-degenerate `tight_bounds`.
pub(crate) fn char_effective_rect(ch: &PdfPageTextChar<'_>) -> Option<PdfRect> {
    let loose = ch.loose_bounds().ok().map(to_core_rect);
    let tight = ch.tight_bounds().ok().map(to_core_rect);
    if let Some(l) = loose
        && is_non_degenerate_rect(l)
    {
        if let Some(t) = tight
            && (t.top - t.bottom).abs() > 0.01
        {
            return Some(PdfRect::new(
                l.left,
                l.bottom.min(t.bottom),
                l.right,
                l.top.max(t.top),
            ));
        }
        return Some(l);
    }
    if let Some(t) = tight
        && is_non_degenerate_rect(t)
    {
        return Some(t);
    }
    None
}

fn is_vni_combinable_base(ch: char) -> bool {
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
) -> bool {
    if should_break_char_run(run, ch_rect, baseline_pos, font_size, angle_deg) {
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
        && try_merge_vni_in_run(run, uc, ch_rect, baseline_pos, font_size, angle_deg)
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

    let break_now = active
        .as_ref()
        .is_some_and(|run| should_break_char_run(run, ch_rect, baseline_pos, font_size, angle_deg));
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

/// Extract positioned text runs directly from character stream without duplicating overlapping spans.
pub fn extract_page_text_spans(
    page: &PdfPage<'_>,
    filter_rect: Option<PdfRect>,
) -> ZunResult<Vec<TextSpan>> {
    let text_page = page
        .text()
        .map_err(|err| ZunError::PdfOpen(format!("Text load failure: {err}")))?;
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
        push_non_ws_char(&mut spans, &mut active, &ch, uc, filter_rect);
    }
    if let Some(done) = active.take().and_then(|r| r.into_span(filter_rect)) {
        spans.push(done);
    }
    Ok(spans)
}

/// Cluster page (or selection) text spans into tab-separated rows ready for Excel paste.
pub fn extract_table_tsv(page: &PdfPage<'_>, rect: Option<PdfRect>) -> ZunResult<String> {
    let spans = extract_page_text_spans(page, rect)?;
    Ok(cluster_spans_to_tsv(&spans))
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

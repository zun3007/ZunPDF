//! Positioned text spans, Excel TSV table extraction, full-text search, native split, and PNG export.

use std::path::Path;

use image::{ImageFormat, RgbaImage};
use pdfium_render::prelude::*;
use zunpdf_core::{
    PdfRect, PrintPageSubset, RgbaFrame, SearchMatch, TextSpan, ZunError, ZunResult,
    atomic_replace_file, cluster_spans_to_tsv, parse_page_ranges,
};

use crate::render::{TempFileGuard, maybe_reencrypt_source, open_document_path, temp_output_path};

type PdfiumRect = pdfium_render::prelude::PdfRect;

fn to_core_rect(r: PdfiumRect) -> PdfRect {
    PdfRect::new(
        r.left().value,
        r.bottom().value,
        r.right().value,
        r.top().value,
    )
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
    rect: PdfRect,
    font_size_pt: f32,
    angle_deg: f32,
    last_right: f32,
    baseline_y: f32,
}

impl CharRunAcc {
    fn into_span(self, filter_rect: Option<PdfRect>) -> Option<TextSpan> {
        let trimmed = self.text.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(filter) = filter_rect
            && !rects_overlap_or_center_inside(self.rect, filter)
        {
            return None;
        }
        Some(TextSpan {
            text: trimmed.to_string(),
            rect: self.rect,
            font_size_pt: self.font_size_pt,
            angle_deg: self.angle_deg,
        })
    }
}

fn should_break_char_run(
    run: &CharRunAcc,
    ch_rect: PdfRect,
    font_size: f32,
    angle_deg: f32,
) -> bool {
    let angle_diff = (angle_deg - run.angle_deg).abs();
    if angle_diff > 6.0 {
        return true;
    }
    let size_ratio = font_size.max(0.5) / run.font_size_pt.max(0.5);
    if !(0.78..=1.28).contains(&size_ratio) {
        return true;
    }
    let tol_y = run.font_size_pt.max(4.0) * 0.45;
    let is_vert = (angle_deg - 90.0).abs() < 25.0 || (angle_deg + 90.0).abs() < 25.0;
    if is_vert {
        return (ch_rect.left - run.rect.left).abs() > tol_y;
    }
    if (ch_rect.bottom - run.baseline_y).abs() > tol_y {
        return true;
    }
    let gap_x = ch_rect.left - run.last_right;
    let backward_jump = ch_rect.right < run.rect.left - font_size * 0.5;
    backward_jump || gap_x > run.font_size_pt.max(4.0) * 1.15
}

fn char_effective_rect(ch: &PdfPageTextChar<'_>) -> Option<PdfRect> {
    let raw = ch.tight_bounds().or_else(|_| ch.loose_bounds()).ok()?;
    let r = to_core_rect(raw);
    if (r.right - r.left).abs() > 0.01 || (r.top - r.bottom).abs() > 0.01 {
        return Some(r);
    }
    ch.loose_bounds().ok().map(to_core_rect)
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
            continue;
        };
        if uc == '\r' || uc == '\n' {
            if let Some(done) = active.take().and_then(|r| r.into_span(filter_rect)) {
                spans.push(done);
            }
            continue;
        }
        if uc.is_control() {
            continue;
        }
        let Some(ch_rect) = char_effective_rect(&ch) else {
            continue;
        };
        let font_size = ch.scaled_font_size().value.max(2.5);
        let angle_deg = ch.angle_degrees().unwrap_or(0.0);
        if uc.is_whitespace() {
            if let Some(run) = active.as_mut()
                && !run.text.ends_with(' ')
            {
                run.text.push(' ');
            }
            continue;
        }
        let break_now = active
            .as_ref()
            .is_some_and(|run| should_break_char_run(run, ch_rect, font_size, angle_deg));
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
                run.last_right = ch_rect.right;
                run.text.push(uc);
            }
            None => {
                active = Some(CharRunAcc {
                    text: uc.to_string(),
                    rect: ch_rect,
                    font_size_pt: font_size,
                    angle_deg,
                    last_right: ch_rect.right,
                    baseline_y: ch_rect.bottom,
                });
            }
        }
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

fn clean_snippet(raw: &str, max_chars: usize) -> String {
    let collapsed: String = raw
        .split(['\r', '\n', '\t'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut out = String::new();
    for (idx, ch) in collapsed.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

/// Search a single page and return matches with snippet and segment rects.
pub fn search_page_matches(
    page: &PdfPage<'_>,
    page_index: u32,
    query: &str,
    match_case: bool,
    max_matches: usize,
) -> ZunResult<Vec<SearchMatch>> {
    let trimmed = query.trim();
    if trimmed.is_empty() || max_matches == 0 {
        return Ok(Vec::new());
    }
    let text_page = page
        .text()
        .map_err(|err| ZunError::PdfOpen(format!("Text load failure: {err}")))?;
    let options = PdfSearchOptions::new().match_case(match_case);
    let search = text_page
        .search(trimmed, &options)
        .map_err(|err| ZunError::PdfOpen(format!("Search failure: {err}")))?;

    let mut matches = Vec::new();
    for hit_segments in search.iter(PdfSearchDirection::SearchForward) {
        if matches.len() >= max_matches {
            break;
        }
        let mut rects = Vec::new();
        let mut snippet_parts = Vec::new();
        for seg in hit_segments.iter() {
            rects.push(to_core_rect(seg.bounds()));
            let txt = seg.text();
            if !txt.trim().is_empty() {
                snippet_parts.push(txt);
            }
        }
        let snippet_raw = if snippet_parts.is_empty() {
            trimmed.to_string()
        } else {
            snippet_parts.join(" ")
        };
        matches.push(SearchMatch {
            page_index,
            snippet: clean_snippet(&snippet_raw, 80),
            rects,
        });
    }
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

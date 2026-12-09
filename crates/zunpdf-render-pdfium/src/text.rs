//! Positioned text spans, Excel TSV table extraction, full-text search, native split, and PNG export.

use std::path::Path;

use image::{ImageFormat, RgbaImage};
use pdfium_render::prelude::*;
use zunpdf_core::{
    PdfRect, PrintPageSubset, RgbaFrame, SearchMatch, TextSpan, ZunError, ZunResult,
    cluster_spans_to_tsv, parse_page_ranges,
};

use crate::render::open_document_path;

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

/// Extract positioned text segments from a page, optionally restricted to a PDF-point selection box.
pub fn extract_page_text_spans(
    page: &PdfPage<'_>,
    filter_rect: Option<PdfRect>,
) -> ZunResult<Vec<TextSpan>> {
    let text_page = page
        .text()
        .map_err(|err| ZunError::PdfOpen(format!("Text load failure: {err}")))?;
    let mut spans = Vec::new();
    for seg in text_page.segments().iter() {
        let raw_text = seg.text();
        let trimmed = raw_text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let rect = to_core_rect(seg.bounds());
        if let Some(filter) = filter_rect
            && !rects_overlap_or_center_inside(rect, filter)
        {
            continue;
        }
        spans.push(TextSpan {
            text: trimmed.to_string(),
            rect,
        });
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
    dest.save_to_file(output)
        .map_err(|err| ZunError::PdfOpen(format!("save_to_file failed: {err}")))?;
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

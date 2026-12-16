//! Side-by-side text and visual diff comparison for PDF documents.

use std::collections::BTreeMap;
use std::path::Path;

use pdfium_render::prelude::*;
use zunpdf_core::{CompareReport, PageDiffSummary, RgbaFrame, SafetyPolicy, ZunError, ZunResult};

use crate::render::{extract_page_text, open_document_path, render_page_rgba};

fn diff_text_lines(left: &str, right: &str) -> (Vec<String>, Vec<String>) {
    let mut left_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut right_counts: BTreeMap<String, usize> = BTreeMap::new();
    for line in left.lines().map(str::trim).filter(|l| !l.is_empty()) {
        *left_counts.entry(line.to_string()).or_insert(0) += 1;
    }
    for line in right.lines().map(str::trim).filter(|l| !l.is_empty()) {
        *right_counts.entry(line.to_string()).or_insert(0) += 1;
    }
    let mut added = Vec::new();
    let mut removed = Vec::new();
    for (line, &rc) in &right_counts {
        let lc = left_counts.get(line).copied().unwrap_or(0);
        if rc > lc && added.len() < 12 {
            added.push(line.clone());
        }
    }
    for (line, &lc) in &left_counts {
        let rc = right_counts.get(line).copied().unwrap_or(0);
        if lc > rc && removed.len() < 12 {
            removed.push(line.clone());
        }
    }
    (added, removed)
}

fn sample_or_white(frame: Option<&RgbaFrame>, x: u32, y: u32) -> [u8; 3] {
    let Some(f) = frame else {
        return [255, 255, 255];
    };
    if x >= f.width || y >= f.height {
        return [255, 255, 255];
    }
    let off = ((y as usize) * (f.width as usize) + (x as usize)) * 4;
    [f.pixels[off], f.pixels[off + 1], f.pixels[off + 2]]
}

fn build_visual_diff_frame(
    left: Option<&RgbaFrame>,
    right: Option<&RgbaFrame>,
) -> (RgbaFrame, f32) {
    let w = left
        .map_or(0, |f| f.width)
        .max(right.map_or(0, |f| f.width))
        .max(1);
    let h = left
        .map_or(0, |f| f.height)
        .max(right.map_or(0, |f| f.height))
        .max(1);
    let mut pixels = vec![255_u8; (w as usize) * (h as usize) * 4];
    let mut diff_count = 0_u64;
    let total = u64::from(w) * u64::from(h);

    for y in 0..h {
        for x in 0..w {
            let lpx = sample_or_white(left, x, y);
            let rpx = sample_or_white(right, x, y);
            let delta = (i16::from(lpx[0]) - i16::from(rpx[0])).abs()
                + (i16::from(lpx[1]) - i16::from(rpx[1])).abs()
                + (i16::from(lpx[2]) - i16::from(rpx[2])).abs();
            let off = ((y as usize) * (w as usize) + (x as usize)) * 4;
            if delta > 45 {
                diff_count += 1;
                pixels[off] = 204;
                pixels[off + 1] = 48;
                pixels[off + 2] = 36;
                pixels[off + 3] = 255;
            } else {
                // Dim matched base lines softly so red diffs pop unmistakably.
                let gray = ((u16::from(rpx[0]) + u16::from(rpx[1]) + u16::from(rpx[2])) / 3) as u8;
                let soft = 170 + (gray / 3);
                pixels[off] = soft;
                pixels[off + 1] = soft;
                pixels[off + 2] = soft;
                pixels[off + 3] = 255;
            }
        }
    }
    let pct = if total > 0 {
        (diff_count as f32 / total as f32) * 100.0
    } else {
        0.0
    };
    (
        RgbaFrame {
            width: w,
            height: h,
            stride: w * 4,
            pixels,
        },
        pct,
    )
}

fn compare_page_pair(
    left_doc: &PdfDocument<'_>,
    right_doc: &PdfDocument<'_>,
    idx: u32,
    dpi: f32,
    policy: &SafetyPolicy,
) -> (PageDiffSummary, RgbaFrame) {
    let left_pages = left_doc.pages().len().max(0) as u32;
    let right_pages = right_doc.pages().len().max(0) as u32;
    let lp = (idx < left_pages)
        .then(|| {
            left_doc
                .pages()
                .get(i32::try_from(idx).unwrap_or(i32::MAX))
                .ok()
        })
        .flatten();
    let rp = (idx < right_pages)
        .then(|| {
            right_doc
                .pages()
                .get(i32::try_from(idx).unwrap_or(i32::MAX))
                .ok()
        })
        .flatten();

    let lt = lp
        .as_ref()
        .and_then(|p| extract_page_text(p).ok())
        .unwrap_or_default();
    let rt = rp
        .as_ref()
        .and_then(|p| extract_page_text(p).ok())
        .unwrap_or_default();
    let (added_lines, removed_lines) = diff_text_lines(&lt, &rt);
    let has_text_diff = !added_lines.is_empty() || !removed_lines.is_empty();

    let lf = lp
        .as_ref()
        .and_then(|p| render_page_rgba(p, dpi, policy).ok());
    let rf = rp
        .as_ref()
        .and_then(|p| render_page_rgba(p, dpi, policy).ok());
    let (diff_frame, visual_diff_pct) = build_visual_diff_frame(lf.as_ref(), rf.as_ref());

    (
        PageDiffSummary {
            page_index: idx,
            has_text_diff,
            visual_diff_pct,
            added_lines,
            removed_lines,
        },
        diff_frame,
    )
}

/// File path and optional open password for one side of a PDF comparison.
#[derive(Clone, Copy)]
pub struct CompareSide<'a> {
    pub path: &'a Path,
    pub password: Option<&'a str>,
}

/// Compare two PDFs page-by-page without retaining per-page RGBA buffers in memory.
pub fn compare_documents_summary(
    pdfium: &Pdfium,
    left: CompareSide<'_>,
    right: CompareSide<'_>,
    dpi: f32,
    policy: &SafetyPolicy,
) -> ZunResult<CompareReport> {
    let left_doc = open_document_path(pdfium, left.path, left.password)?;
    let right_doc = open_document_path(pdfium, right.path, right.password)?;
    let left_pages = left_doc.pages().len().max(0) as u32;
    let right_pages = right_doc.pages().len().max(0) as u32;
    let max_pages = left_pages.max(right_pages);

    let mut summaries = Vec::with_capacity(max_pages as usize);
    let mut changed_pages = 0_u32;
    for idx in 0..max_pages {
        let (summary, _) = compare_page_pair(&left_doc, &right_doc, idx, dpi, policy);
        if summary.has_text_diff || summary.visual_diff_pct > 0.05 {
            changed_pages += 1;
        }
        summaries.push(summary);
    }

    Ok(CompareReport {
        left_pages,
        right_pages,
        changed_pages,
        pages: summaries,
    })
}

/// Render only one page's visual diff overlay frame between two PDFs.
pub fn compare_page_diff(
    pdfium: &Pdfium,
    left: CompareSide<'_>,
    right: CompareSide<'_>,
    page_index: u32,
    dpi: f32,
    policy: &SafetyPolicy,
) -> ZunResult<RgbaFrame> {
    let left_doc = open_document_path(pdfium, left.path, left.password)?;
    let right_doc = open_document_path(pdfium, right.path, right.password)?;
    let max_pages =
        (left_doc.pages().len().max(0) as u32).max(right_doc.pages().len().max(0) as u32);
    if page_index >= max_pages {
        return Err(ZunError::InvalidArgument(format!(
            "Page {page_index} not found in comparison (total {max_pages})"
        )));
    }
    let (_, diff_frame) = compare_page_pair(&left_doc, &right_doc, page_index, dpi, policy);
    Ok(diff_frame)
}

/// Compare two PDFs page-by-page, returning structured diffs and per-page visual diff frames.
pub fn compare_documents(
    pdfium: &Pdfium,
    left_path: &Path,
    right_path: &Path,
    dpi: f32,
    policy: &SafetyPolicy,
) -> ZunResult<(CompareReport, Vec<(u32, RgbaFrame)>)> {
    let left_doc = open_document_path(pdfium, left_path, None)?;
    let right_doc = open_document_path(pdfium, right_path, None)?;
    let left_pages = left_doc.pages().len().max(0) as u32;
    let right_pages = right_doc.pages().len().max(0) as u32;
    let max_pages = left_pages.max(right_pages);

    let mut summaries = Vec::with_capacity(max_pages as usize);
    let mut diff_frames = Vec::with_capacity(max_pages as usize);
    let mut changed_pages = 0_u32;

    for idx in 0..max_pages {
        let (summary, diff_frame) = compare_page_pair(&left_doc, &right_doc, idx, dpi, policy);
        if summary.has_text_diff || summary.visual_diff_pct > 0.05 {
            changed_pages += 1;
        }
        diff_frames.push((idx, diff_frame));
        summaries.push(summary);
    }

    Ok((
        CompareReport {
            left_pages,
            right_pages,
            changed_pages,
            pages: summaries,
        },
        diff_frames,
    ))
}

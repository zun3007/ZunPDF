//! Pure-Rust page-range parsing, saddle-stitch booklet ordering, and spatial TSV table clustering.

use std::collections::HashSet;

use crate::error::{ZunError, ZunResult};
use crate::models::{PrintPageSubset, TextSpan};

fn parse_one_based_page(token: &str, page_count: u32) -> ZunResult<u32> {
    let parsed = token
        .trim()
        .parse::<u32>()
        .map_err(|_| ZunError::InvalidArgument(format!("Invalid page number: '{token}'")))?;
    if parsed == 0 || parsed > page_count {
        return Err(ZunError::InvalidArgument(format!(
            "Page {parsed} is out of bounds (1..={page_count})"
        )));
    }
    Ok(parsed - 1)
}

fn push_unique_index(idx: u32, seen: &mut HashSet<u32>, out: &mut Vec<u32>) {
    if seen.insert(idx) {
        out.push(idx);
    }
}

fn filter_subset(indices: Vec<u32>, subset: PrintPageSubset) -> Vec<u32> {
    match subset {
        PrintPageSubset::All => indices,
        PrintPageSubset::Odd => indices.into_iter().filter(|&i| (i + 1) % 2 == 1).collect(),
        PrintPageSubset::Even => indices.into_iter().filter(|&i| (i + 1) % 2 == 0).collect(),
    }
}

/// Parse 1-based inclusive page ranges (e.g. `"1-3, 5, 8-10"`) into deduplicated 0-based indices.
pub fn parse_page_ranges(
    spec: &str,
    page_count: u32,
    subset: PrintPageSubset,
) -> ZunResult<Vec<u32>> {
    if page_count == 0 {
        return Err(ZunError::InvalidArgument(
            "Document has zero pages".to_string(),
        ));
    }
    let trimmed = spec.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("all") {
        let filtered = filter_subset((0..page_count).collect(), subset);
        if filtered.is_empty() {
            return Err(ZunError::InvalidArgument(
                "No pages matched the selected page range and odd/even filter".to_string(),
            ));
        }
        return Ok(filtered);
    }

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw_part in trimmed.split(',') {
        let part = raw_part.trim();
        if part.is_empty() {
            return Err(ZunError::InvalidArgument(format!(
                "Empty segment in page range: '{spec}'"
            )));
        }
        if let Some((start_s, end_s)) = part.split_once('-') {
            let start = parse_one_based_page(start_s, page_count)?;
            let end = parse_one_based_page(end_s, page_count)?;
            if start <= end {
                for idx in start..=end {
                    push_unique_index(idx, &mut seen, &mut out);
                }
            } else {
                for idx in (end..=start).rev() {
                    push_unique_index(idx, &mut seen, &mut out);
                }
            }
        } else {
            let idx = parse_one_based_page(part, page_count)?;
            push_unique_index(idx, &mut seen, &mut out);
        }
    }

    let filtered = filter_subset(out, subset);
    if filtered.is_empty() {
        return Err(ZunError::InvalidArgument(
            "No pages matched the selected page range and odd/even filter".to_string(),
        ));
    }
    Ok(filtered)
}

/// Order pages into saddle-stitch duplex booklet spreads padded to a multiple of 4 (`None` = blank).
#[must_use]
pub fn order_booklet_pages(pages: &[u32]) -> Vec<Option<u32>> {
    if pages.is_empty() {
        return Vec::new();
    }
    let padded_len = pages.len().div_ceil(4) * 4;
    let mut padded: Vec<Option<u32>> = pages.iter().copied().map(Some).collect();
    padded.resize(padded_len, None);

    let mut ordered = Vec::with_capacity(padded_len);
    let mut left = 0;
    let mut right = padded_len - 1;
    while left < right {
        ordered.push(padded[right]);
        ordered.push(padded[left]);
        ordered.push(padded[left + 1]);
        ordered.push(padded[right - 1]);
        left += 2;
        right -= 2;
    }
    ordered
}

fn sanitize_cell_text(raw: &str) -> String {
    raw.split(['\r', '\n', '\t'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone)]
struct SpanItem {
    left: f32,
    right: f32,
    center_y: f32,
    height: f32,
    text: String,
}

fn group_into_rows(items: Vec<SpanItem>) -> Vec<Vec<SpanItem>> {
    let avg_h = (items.iter().map(|i| i.height).sum::<f32>() / items.len() as f32).max(6.0);
    let y_tol = (avg_h * 0.55).max(3.5);
    let mut rows: Vec<Vec<SpanItem>> = Vec::new();
    let mut row_anchor_y: Vec<f32> = Vec::new();

    for item in items {
        if let Some(last_y) = row_anchor_y.last_mut()
            && (*last_y - item.center_y).abs() <= y_tol
            && let Some(row) = rows.last_mut()
        {
            let count = row.len() as f32;
            *last_y = (*last_y * count + item.center_y) / (count + 1.0);
            row.push(item);
            continue;
        }
        row_anchor_y.push(item.center_y);
        rows.push(vec![item]);
    }
    rows
}

fn cluster_column_anchors(rows: &[Vec<SpanItem>]) -> Vec<f32> {
    let mut all_lefts: Vec<f32> = rows
        .iter()
        .flat_map(|row| row.iter().map(|cell| cell.left))
        .collect();
    all_lefts.sort_by(f32::total_cmp);

    let mut anchors: Vec<f32> = Vec::new();
    for x in all_lefts {
        if anchors.last().is_none_or(|&prev| (x - prev).abs() > 14.0) {
            anchors.push(x);
        }
    }
    anchors
}

fn merge_row_cells(mut row: Vec<SpanItem>) -> Vec<SpanItem> {
    row.sort_by(|a, b| a.left.total_cmp(&b.left));
    let mut merged: Vec<SpanItem> = Vec::with_capacity(row.len());
    for item in row {
        let gap_tol = (item.height * 0.45).max(3.5);
        if let Some(prev) = merged.last_mut()
            && item.left - prev.right <= gap_tol
        {
            if !prev.text.is_empty() && !item.text.is_empty() {
                prev.text.push(' ');
            }
            prev.text.push_str(&item.text);
            prev.right = prev.right.max(item.right);
            continue;
        }
        merged.push(item);
    }
    merged
}

fn nearest_column(x: f32, anchors: &[f32]) -> usize {
    anchors
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (x - **a).abs().total_cmp(&(x - **b).abs()))
        .map_or(0, |(idx, _)| idx)
}

/// Cluster positioned PDF text spans into a tab-separated table ready for Excel/Sheets paste.
#[must_use]
pub fn cluster_spans_to_tsv(spans: &[TextSpan]) -> String {
    let mut items: Vec<SpanItem> = spans
        .iter()
        .filter_map(|span| {
            let clean = sanitize_cell_text(&span.text);
            if clean.is_empty() {
                return None;
            }
            Some(SpanItem {
                left: span.rect.left,
                right: span.rect.right,
                center_y: f32::midpoint(span.rect.bottom, span.rect.top),
                height: span.rect.height().abs().max(4.0),
                text: clean,
            })
        })
        .collect();
    if items.is_empty() {
        return String::new();
    }

    // PDF Y increases upward, so higher Y appears earlier on the visual page.
    items.sort_by(|a, b| {
        b.center_y
            .total_cmp(&a.center_y)
            .then_with(|| a.left.total_cmp(&b.left))
    });

    let merged_rows: Vec<Vec<SpanItem>> = group_into_rows(items)
        .into_iter()
        .map(merge_row_cells)
        .collect();
    let anchors = cluster_column_anchors(&merged_rows);
    let col_count = anchors.len().max(1);

    merged_rows
        .into_iter()
        .map(|row| {
            let mut cols = vec![String::new(); col_count];
            for cell in row {
                let col_idx = nearest_column(cell.left, &anchors).min(col_count - 1);
                if !cols[col_idx].is_empty() {
                    cols[col_idx].push(' ');
                }
                cols[col_idx].push_str(&cell.text);
            }
            while cols.last().is_some_and(String::is_empty) && cols.len() > 1 {
                cols.pop();
            }
            cols.join("\t")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coords::PdfRect;

    #[test]
    fn parses_ranges_and_subsets_cleanly() {
        let all = parse_page_ranges("", 5, PrintPageSubset::All).expect("all");
        assert_eq!(all, vec![0, 1, 2, 3, 4]);

        let custom = parse_page_ranges("1-3, 5, 2", 6, PrintPageSubset::All).expect("custom");
        assert_eq!(custom, vec![0, 1, 2, 4]);

        let odd = parse_page_ranges("1-5", 6, PrintPageSubset::Odd).expect("odd");
        assert_eq!(odd, vec![0, 2, 4]);

        let even = parse_page_ranges("1-5", 6, PrintPageSubset::Even).expect("even");
        assert_eq!(even, vec![1, 3]);

        assert!(parse_page_ranges("0-2", 5, PrintPageSubset::All).is_err());
        assert!(parse_page_ranges("1-9", 5, PrintPageSubset::All).is_err());
    }

    #[test]
    fn orders_booklet_pages_in_saddle_stitch_spreads() {
        let pages = vec![0, 1, 2, 3, 4];
        let booklet = order_booklet_pages(&pages);
        assert_eq!(
            booklet,
            vec![
                None,
                Some(0),
                Some(1),
                None,
                None,
                Some(2),
                Some(3),
                Some(4)
            ]
        );
    }

    #[test]
    fn clusters_spans_into_tab_separated_excel_rows() {
        let spans = vec![
            TextSpan {
                text: "STT".to_string(),
                rect: PdfRect::new(40.0, 700.0, 70.0, 712.0),
                font_size_pt: 12.0,
                angle_deg: 0.0,
                char_boxes: Vec::new(),
            },
            TextSpan {
                text: "Nội dung".to_string(),
                rect: PdfRect::new(120.0, 700.0, 200.0, 712.0),
                font_size_pt: 12.0,
                angle_deg: 0.0,
                char_boxes: Vec::new(),
            },
            TextSpan {
                text: "Thành tiền".to_string(),
                rect: PdfRect::new(340.0, 700.0, 410.0, 712.0),
                font_size_pt: 12.0,
                angle_deg: 0.0,
                char_boxes: Vec::new(),
            },
            TextSpan {
                text: "1".to_string(),
                rect: PdfRect::new(40.0, 680.0, 50.0, 692.0),
                font_size_pt: 12.0,
                angle_deg: 0.0,
                char_boxes: Vec::new(),
            },
            TextSpan {
                text: "Giấy A4 Double A".to_string(),
                rect: PdfRect::new(120.0, 680.0, 220.0, 692.0),
                font_size_pt: 12.0,
                angle_deg: 0.0,
                char_boxes: Vec::new(),
            },
            TextSpan {
                text: "1.250.000 đ".to_string(),
                rect: PdfRect::new(340.0, 680.0, 415.0, 692.0),
                font_size_pt: 12.0,
                angle_deg: 0.0,
                char_boxes: Vec::new(),
            },
        ];
        let tsv = cluster_spans_to_tsv(&spans);
        assert_eq!(
            tsv,
            "STT\tNội dung\tThành tiền\n1\tGiấy A4 Double A\t1.250.000 đ"
        );
    }
}

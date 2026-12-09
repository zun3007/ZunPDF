//! Virtual scroll prefix-sum index, spatial memory bookmarks, and 2D strip-coverage calculus.

use serde::{Deserialize, Serialize};

use crate::coords::{PageRotation, PdfRect};

/// Variable-page-height cumulative index supporting `O(log N)` scroll lookups.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrefixSumLayout {
    cumulative_bottoms: Vec<f64>,
    gap: f64,
}

impl PrefixSumLayout {
    /// Build a cumulative layout from ordered page heights and inter-page gap.
    #[must_use]
    pub fn new(page_heights: &[f64], gap: f64) -> Self {
        let safe_gap = gap.max(0.0);
        let mut cumulative_bottoms = Vec::with_capacity(page_heights.len());
        let mut cursor = 0.0;
        for (idx, h) in page_heights.iter().enumerate() {
            cursor += h.max(1.0);
            if idx + 1 < page_heights.len() {
                cursor += safe_gap;
            }
            cumulative_bottoms.push(cursor);
        }
        Self {
            cumulative_bottoms,
            gap: safe_gap,
        }
    }

    /// Total document height across all pages and gaps.
    #[must_use]
    pub fn total_height(&self) -> f64 {
        self.cumulative_bottoms.last().copied().unwrap_or(0.0)
    }

    /// Return the 0-based page index containing vertical coordinate `y` in `O(log N)`.
    #[must_use]
    pub fn page_at_y(&self, y: f64) -> Option<usize> {
        if self.cumulative_bottoms.is_empty() {
            return None;
        }
        let target = y.max(0.0);
        let idx = self
            .cumulative_bottoms
            .partition_point(|&bottom| bottom <= target);
        Some(idx.min(self.cumulative_bottoms.len() - 1))
    }

    /// Return `(top_y, bottom_y)` of page `index` (excluding trailing gap).
    #[must_use]
    pub fn page_span(&self, index: usize) -> Option<(f64, f64)> {
        let bottom = *self.cumulative_bottoms.get(index)?;
        let top = if index == 0 {
            0.0
        } else {
            self.cumulative_bottoms[index - 1]
        };
        let end = if index + 1 < self.cumulative_bottoms.len() {
            (bottom - self.gap).max(top)
        } else {
            bottom
        };
        Some((top, end))
    }
}

/// Resolution-independent reading position persisted per document SHA-256.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SpatialBookmark {
    pub page_index: usize,
    pub norm_u: f32,
    pub norm_v: f32,
    pub zoom: f32,
    pub view_rotation: PageRotation,
}

fn merged_y_span_length(intervals: &mut [(f32, f32)]) -> f32 {
    if intervals.is_empty() {
        return 0.0;
    }
    intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut cur_start = intervals[0].0;
    let mut cur_end = intervals[0].1;
    let mut total = 0.0;
    for &(start, end) in &intervals[1..] {
        if start <= cur_end {
            cur_end = cur_end.max(end);
        } else {
            total += cur_end - cur_start;
            cur_start = start;
            cur_end = end;
        }
    }
    total + (cur_end - cur_start)
}

fn clip_rects_to_page(page_rect: PdfRect, image_rects: &[PdfRect]) -> Vec<PdfRect> {
    image_rects
        .iter()
        .filter_map(|r| page_rect.intersect(*r))
        .collect()
}

/// Compute exact 2D union coverage `[0.0, 1.0]` of image bounding boxes over a page.
#[must_use]
pub fn compute_union_coverage(page_rect: PdfRect, image_rects: &[PdfRect]) -> f32 {
    let page_area = page_rect.area();
    if page_area <= 0.0 {
        return 0.0;
    }
    let clipped = clip_rects_to_page(page_rect, image_rects);
    if clipped.is_empty() {
        return 0.0;
    }

    let mut xs: Vec<f32> = clipped.iter().flat_map(|r| [r.left, r.right]).collect();
    xs.sort_by(f32::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 1e-4);

    let mut covered_area = 0.0_f32;
    let mut y_spans = Vec::with_capacity(clipped.len());
    for pair in xs.windows(2) {
        let (x0, x1) = (pair[0], pair[1]);
        let dx = x1 - x0;
        if dx <= 0.0 {
            continue;
        }
        y_spans.clear();
        for r in &clipped {
            if r.left <= x0 && r.right >= x1 {
                y_spans.push((r.bottom, r.top));
            }
        }
        covered_area += dx * merged_y_span_length(&mut y_spans);
    }

    (covered_area / page_area).clamp(0.0, 1.0)
}

fn count_aligned_dimension(values: &mut [f32]) -> usize {
    if values.is_empty() {
        return 0;
    }
    values.sort_by(f32::total_cmp);
    let median = values[values.len() / 2];
    values.iter().filter(|&&v| (v - median).abs() < 2.0).count()
}

/// Detect strip-sliced raster exports (`>= 4` aligned strips tiling `>= 60%` of the page).
#[must_use]
pub fn detect_strip_slicing(page_rect: PdfRect, image_rects: &[PdfRect]) -> bool {
    let clipped = clip_rects_to_page(page_rect, image_rects);
    if clipped.len() < 4 || compute_union_coverage(page_rect, &clipped) < 0.60 {
        return false;
    }
    let mut widths: Vec<f32> = clipped.iter().map(|r| r.width()).collect();
    let mut heights: Vec<f32> = clipped.iter().map(|r| r.height()).collect();
    count_aligned_dimension(&mut widths) >= 4 || count_aligned_dimension(&mut heights) >= 4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_sum_handles_mixed_page_sizes() {
        let layout = PrefixSumLayout::new(&[800.0, 1200.0, 600.0], 16.0);
        assert_eq!(layout.page_at_y(0.0), Some(0));
        assert_eq!(layout.page_at_y(815.0), Some(0));
        assert_eq!(layout.page_at_y(820.0), Some(1));
        assert_eq!(layout.page_at_y(2500.0), Some(2));
        assert_eq!(layout.page_span(1), Some((816.0, 2016.0)));
    }

    #[test]
    fn union_coverage_detects_26_horizontal_cad_strips() {
        // Mirrors PHARMEDIC-261205.pdf A3 (842 x 1191 pt) sliced into 26 horizontal strips.
        let page = PdfRect::new(0.0, 0.0, 842.0, 1191.0);
        let mut strips = Vec::with_capacity(26);
        let strip_h = 46.1_f32;
        for i in 0..25 {
            let top = 1181.9 - (i as f32) * strip_h;
            strips.push(PdfRect::new(9.0, top - strip_h, 833.0, top));
        }
        strips.push(PdfRect::new(9.0, 8.9, 833.0, 29.4));

        let cov = compute_union_coverage(page, &strips);
        assert!(cov > 0.95 && cov <= 1.0, "expected ~0.964, got {cov}");
        assert!(detect_strip_slicing(page, &strips));
    }

    #[test]
    fn overlapping_rects_are_not_double_counted() {
        let page = PdfRect::new(0.0, 0.0, 100.0, 100.0);
        let r = PdfRect::new(0.0, 0.0, 80.0, 80.0);
        let cov = compute_union_coverage(page, &[r, r, r]);
        assert!((cov - 0.64).abs() < 1e-4, "got {cov}");
        assert!(!detect_strip_slicing(page, &[r, r, r]));
    }
}

//! Engine-agnostic Phase 2 office productivity domain models: compression, redaction,
//! page organization, watermark/numbering, visual stamps, encryption, and compare reports.

use serde::{Deserialize, Serialize};

use crate::coords::PdfRect;

/// Target compression preset tuned for everyday office workflows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CompressPreset {
    EmailSmallest,
    #[default]
    Balanced,
    PrintQuality,
}

/// Configuration for the 4-stage CAD & Vietnamese-safe PDF compressor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompressOptions {
    pub preset: CompressPreset,
    pub strip_metadata: bool,
    pub min_ssim: f32,
}

impl Default for CompressOptions {
    fn default() -> Self {
        Self {
            preset: CompressPreset::Balanced,
            strip_metadata: true,
            min_ssim: 0.90,
        }
    }
}

/// Telemetry & quality guardrail summary returned after compressing a PDF.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompressReport {
    pub original_mb: f64,
    pub compressed_mb: f64,
    pub reduction_pct: f32,
    pub pages_total: u32,
    pub pages_stitched_indexed: u32,
    pub pages_jpeg_recompressed: u32,
    pub duplicate_streams_removed: u32,
    pub min_patch_ssim: f32,
    pub preserved_vector_text: bool,
}

/// Rectangular region scheduled for irreversible true redaction (PDF bottom-left points).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RedactionRegion {
    pub page_index: u32,
    pub rect: PdfRect,
    pub label: Option<String>,
    pub fill_rgb: [u8; 3],
}

/// Independent verification receipt produced after saving & re-auditing a redacted PDF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedactionReceipt {
    pub output_path: String,
    pub sha256_hex: String,
    pub pages_redacted: u32,
    pub regions_applied: u32,
    pub verified_zero_text: bool,
    pub verified_zero_pixel_leak: bool,
    pub metadata_scrubbed: bool,
}

/// Declarative page assembly specification for reorder, rotation, deletion, or external insert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageOpSpec {
    pub source_path: Option<String>,
    pub source_page_index: u32,
    pub rotate_delta: u16,
}

/// Configuration for stamping a diagonal/centered watermark across selected pages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WatermarkOptions {
    pub text: String,
    pub opacity: f32,
    pub font_size: f32,
    pub angle_deg: f32,
    pub color_rgb: [u8; 3],
    pub page_ranges: String,
}

impl Default for WatermarkOptions {
    fn default() -> Self {
        Self {
            text: "NOI BO".to_string(),
            opacity: 0.25,
            font_size: 48.0,
            angle_deg: 38.0,
            color_rgb: [15, 110, 110],
            page_ranges: String::new(),
        }
    }
}

/// Placement anchor for automatic Bates / page numbering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PageNumberPosition {
    #[default]
    BottomCenter,
    BottomRight,
    TopRight,
}

/// Configuration for adding sequential page or Bates numbers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageNumberOptions {
    pub prefix: String,
    pub start_number: u32,
    pub pad_digits: u8,
    pub position: PageNumberPosition,
    pub font_size: f32,
    pub page_ranges: String,
}

impl Default for PageNumberOptions {
    fn default() -> Self {
        Self {
            prefix: "Trang ".to_string(),
            start_number: 1,
            pad_digits: 1,
            position: PageNumberPosition::BottomCenter,
            font_size: 10.5,
            page_ranges: String::new(),
        }
    }
}

/// Placement and optional white-background cutout options for handwritten signatures & red seals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StampPlacement {
    pub page_index: u32,
    pub rect: PdfRect,
    pub remove_white_bg: bool,
    pub white_threshold: u8,
    pub opacity: f32,
}

/// AES-256 PDF protection settings with office-friendly permission flags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtectOptions {
    pub user_password: String,
    pub owner_password: String,
    pub allow_print: bool,
    pub allow_copy: bool,
    pub allow_modify: bool,
}

/// Per-page comparison summary produced by contract compare.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageDiffSummary {
    pub page_index: u32,
    pub has_text_diff: bool,
    pub visual_diff_pct: f32,
    pub added_lines: Vec<String>,
    pub removed_lines: Vec<String>,
}

/// Overall side-by-side comparison summary between two PDFs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompareReport {
    pub left_pages: u32,
    pub right_pages: u32,
    pub changed_pages: u32,
    pub pages: Vec<PageDiffSummary>,
}

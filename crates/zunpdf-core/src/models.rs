//! Core domain models, IPC frame serialization, and engine-agnostic metadata structs.

use serde::{Deserialize, Serialize};

use crate::coords::{PageRotation, PdfRect};
use crate::error::{ZunError, ZunResult};

/// Opaque document handle managed by backend actors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DocumentId(pub u64);

/// Cache key uniquely identifying one rendered tile or full-page proxy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TileKey {
    pub doc_hash: u64,
    pub page_index: u32,
    pub dpi_x10: u16,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub rotation: PageRotation,
}

/// Priority tier for the foreground actor queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RenderPriority {
    Thumbnail = 0,
    Adjacent = 1,
    VisibleViewport = 2,
    Control = 3,
}

/// Raw RGBA pixel frame plus 12-byte little-endian binary IPC framing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaFrame {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub pixels: Vec<u8>,
}

impl RgbaFrame {
    /// Header length (`width: u32`, `height: u32`, `stride: u32`).
    pub const IPC_HEADER_BYTES: usize = 12;

    /// Serialize into `[width_le, height_le, stride_le, ...rgba]` for zero-JSON Tauri IPC.
    #[must_use]
    pub fn encode_ipc_packet(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(Self::IPC_HEADER_BYTES + self.pixels.len());
        out.extend_from_slice(&self.width.to_le_bytes());
        out.extend_from_slice(&self.height.to_le_bytes());
        out.extend_from_slice(&self.stride.to_le_bytes());
        out.extend_from_slice(&self.pixels);
        out
    }

    /// Decode and validate a 12-byte header + raw RGBA IPC payload.
    pub fn decode_ipc_packet(bytes: &[u8]) -> ZunResult<Self> {
        if bytes.len() < Self::IPC_HEADER_BYTES {
            return Err(ZunError::InvalidArgument(
                "IPC frame shorter than 12-byte header".to_string(),
            ));
        }
        let width = u32::from_le_bytes(bytes[0..4].try_into().unwrap_or([0; 4]));
        let height = u32::from_le_bytes(bytes[4..8].try_into().unwrap_or([0; 4]));
        let stride = u32::from_le_bytes(bytes[8..12].try_into().unwrap_or([0; 4]));
        let expected_len = (stride as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| {
                ZunError::InvalidArgument(format!("RGBA frame size overflow {width}x{height}"))
            })?;
        let min_stride = width.checked_mul(4).ok_or_else(|| {
            ZunError::InvalidArgument(format!("RGBA frame stride overflow {width}"))
        })?;
        let payload = &bytes[Self::IPC_HEADER_BYTES..];
        if stride < min_stride || payload.len() != expected_len {
            return Err(ZunError::InvalidArgument(format!(
                "Invalid RGBA frame dimensions {width}x{height} stride={stride} payload={}",
                payload.len()
            )));
        }
        Ok(Self {
            width,
            height,
            stride,
            pixels: payload.to_vec(),
        })
    }

    /// Total occupied heap bytes of pixel data.
    #[must_use]
    pub fn byte_len(&self) -> usize {
        self.pixels.len()
    }
}

/// Geometry and scan telemetry for a single PDF page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageMetrics {
    pub page_index: u32,
    pub media_box: PdfRect,
    pub crop_box: PdfRect,
    pub rotation: PageRotation,
    pub user_unit: f32,
    pub union_img_coverage: f32,
    pub is_strip_sliced: bool,
}

/// Table-of-contents / bookmark node extracted safely with cycle protection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TocEntry {
    pub title: String,
    pub level: u16,
    pub page_index: Option<u32>,
}

/// Optional Content Group (CAD/map layer) state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OcgLayer {
    pub object_id: (u32, u16),
    pub name: String,
    pub visible: bool,
    pub locked: bool,
}

/// Distinct PDF signature classes surfaced to the office UI without false blockers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SignatureClass {
    PadesCms { subfilter: String },
    DocTimestamp,
    LegacyPkcs1 { subfilter: String },
    UsageRightsUr3,
}

/// Structural encryption details read directly from trailer `/Encrypt`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptionInfo {
    pub is_encrypted: bool,
    pub version: Option<i64>,
    pub revision: Option<i64>,
    pub has_eff_filter: bool,
    pub unlocked_with_empty_password: bool,
}

/// Embedded attachment entry (from `/Names/EmbeddedFiles`, `/AF`, or `/Annots`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentInfo {
    pub name: String,
    pub source: String,
    pub size_bytes: Option<u64>,
}

fn default_span_font_pt() -> f32 {
    12.0
}

/// Positioned Unicode text segment in PDF point coordinates (bottom-left origin).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextSpan {
    pub text: String,
    pub rect: PdfRect,
    #[serde(default = "default_span_font_pt")]
    pub font_size_pt: f32,
    #[serde(default)]
    pub angle_deg: f32,
    #[serde(default)]
    pub char_boxes: Vec<PdfRect>,
    #[serde(default)]
    pub block_id: u32,
    #[serde(default)]
    pub column_id: u16,
    #[serde(default)]
    pub table_id: Option<u16>,
    #[serde(default)]
    pub cell_row: Option<u16>,
    #[serde(default)]
    pub cell_col: Option<u16>,
    #[serde(default)]
    pub cell_rect: Option<PdfRect>,
}

/// Full-text search hit with context snippet and PDF-point bounding boxes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchMatch {
    pub page_index: u32,
    pub snippet: String,
    pub rects: Vec<PdfRect>,
}

/// Scaling strategy when preparing sheets for printing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PrintScaleMode {
    Actual,
    #[default]
    FitToPage,
    ShrinkToA4,
    PosterA3To2A4,
}

/// Number of PDF pages composited onto each physical sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PrintNUp {
    #[default]
    One,
    Two,
    Four,
}

/// Filter selecting all, odd, or even 1-based pages from the parsed range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PrintPageSubset {
    #[default]
    All,
    Odd,
    Even,
}

/// Duplex feeding mode when printing multi-page jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PrintDuplexMode {
    #[default]
    Simplex,
    LongEdge,
    ShortEdge,
}

/// Print job settings shared by Desktop Print Dialog and `zunpdf-cli print`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrintOptions {
    pub printer_name: Option<String>,
    pub page_ranges: String,
    pub subset: PrintPageSubset,
    pub copies: u16,
    pub auto_rotate: bool,
    pub grayscale: bool,
    pub scale: PrintScaleMode,
    pub n_up: PrintNUp,
    pub booklet: bool,
    #[serde(default)]
    pub duplex: PrintDuplexMode,
}

impl Default for PrintOptions {
    fn default() -> Self {
        Self {
            printer_name: None,
            page_ranges: String::new(),
            subset: PrintPageSubset::All,
            copies: 1,
            auto_rotate: true,
            grayscale: false,
            scale: PrintScaleMode::FitToPage,
            n_up: PrintNUp::One,
            booklet: false,
            duplex: PrintDuplexMode::Simplex,
        }
    }
}

/// Discovered OS printer entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrinterInfo {
    pub name: String,
    pub is_default: bool,
    pub status: String,
}

/// Tiered Oracle expectation for corpus validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OracleTier {
    MustRender,
    BestEffortRecover,
    MustRejectGracefully,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_ipc_packet_round_trips() {
        let frame = RgbaFrame {
            width: 2,
            height: 2,
            stride: 8,
            pixels: vec![
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
            ],
        };
        let encoded = frame.encode_ipc_packet();
        assert_eq!(encoded.len(), 12 + 16);
        let decoded = RgbaFrame::decode_ipc_packet(&encoded).expect("valid decode");
        assert_eq!(decoded, frame);
    }
}

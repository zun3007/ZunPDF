//! Layer 0 data contracts for Wave 1+ Unicode search, clickable links, and inline text editing.

use serde::{Deserialize, Serialize};

use crate::coords::PdfRect;
use crate::models::SearchMatch;

/// Options controlling Unicode-normalized PDF full-text search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchOptions {
    pub match_case: bool,
    pub match_diacritics: bool,
    pub max_matches: usize,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            match_case: false,
            match_diacritics: true,
            max_matches: 200,
        }
    }
}

/// Document-wide search response including encoding diagnostics and truncation status.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SearchDocumentResponse {
    pub matches: Vec<SearchMatch>,
    pub truncated: bool,
    pub total_doc_chars: usize,
    pub unicode_map_error_ratio: f32,
    pub has_legacy_encoding: bool,
}

/// Clickable link region extracted from a PDF page (internal destination or external URI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PdfLinkRegion {
    pub rect: PdfRect,
    pub dest_page: Option<u32>,
    pub uri: Option<String>,
}

/// Visual backdrop classification guiding how inline text edits erase and repaint underlying PDFs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EditBackdropKind {
    VectorDigital,
    PreOcredScan,
    RawScan,
}

/// Inspectable and editable text block localized to PDF point geometry and styling.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct EditableTextBlock {
    pub block_id: String,
    pub page_index: u32,
    pub rect: PdfRect,
    pub max_right_pt: f32,
    pub max_bottom_pt: f32,
    pub text: String,
    pub font_family: String,
    pub font_size_pt: f32,
    pub line_height_pt: f32,
    pub is_bold: bool,
    pub is_italic: bool,
    pub is_serif: bool,
    pub is_monospace: bool,
    pub text_color_rgb: [u8; 3],
    pub sampled_bg_rgb: [u8; 3],
    #[serde(default)]
    pub angle_deg: f32,
    pub backdrop: EditBackdropKind,
    pub source_object_indices: Vec<u32>,
}

/// Committed inline text replacement payload sent from the editor to the PDF mutation backend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct TextEditCommit {
    pub page_index: u32,
    pub orig_rect: PdfRect,
    pub max_right_pt: f32,
    pub max_bottom_pt: f32,
    pub new_text: String,
    pub font_family: Option<String>,
    pub font_size_pt: f32,
    pub is_bold: bool,
    pub is_italic: bool,
    pub is_serif: bool,
    pub is_monospace: bool,
    pub text_color_rgb: [u8; 3],
    #[serde(default)]
    pub angle_deg: f32,
    #[serde(default)]
    pub preserve_sampled_ink: bool,
    #[serde(default)]
    pub text_align: Option<String>,
    pub backdrop: EditBackdropKind,
    pub source_object_indices: Vec<u32>,
}

/// Mutation/undo/redo status of an opened document session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DocMutationStatus {
    pub is_dirty: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub page_count: u32,
}

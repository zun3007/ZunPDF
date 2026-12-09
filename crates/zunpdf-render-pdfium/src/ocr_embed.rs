//! Embed invisible searchable Unicode (`Tr 3`) text layers via `PDFium` TrueType font subsetting.

use std::collections::HashMap;
use std::path::Path;

use pdfium_render::prelude::*;
use zunpdf_core::{OcrTextBlock, ZunError, ZunResult};

use crate::loader::bind_pdfium;
use crate::office_ops::{load_vietnamese_or_default_font, open_mutable_doc, write_bytes_atomic};
use crate::render::maybe_reencrypt_source;

/// Embed invisible searchable text (`Tr 3`) blocks per 0-based page index and preserve AES-256 encryption.
pub fn embed_invisible_text_layer<S: std::hash::BuildHasher>(
    input_path: &Path,
    password: Option<&str>,
    blocks_by_page: &HashMap<u32, Vec<OcrTextBlock>, S>,
    out_path: &Path,
) -> ZunResult<usize> {
    let pdfium = bind_pdfium()?;
    let mut doc = open_mutable_doc(&pdfium, input_path, password)?;
    let font = load_vietnamese_or_default_font(&mut doc);
    let total_pages = doc.pages().len().max(0) as u32;
    let mut embedded_blocks = 0_usize;

    for (page_idx, blocks) in blocks_by_page {
        if *page_idx >= total_pages || blocks.is_empty() {
            continue;
        }
        let idx_i32 = i32::try_from(*page_idx).unwrap_or(i32::MAX);
        let mut page = doc
            .pages()
            .get(idx_i32)
            .map_err(|e| ZunError::PdfOpen(e.to_string()))?;

        for blk in blocks {
            let trimmed = blk.text.trim();
            if trimmed.is_empty() {
                continue;
            }
            let llx = blk.bbox_pt[0].min(blk.bbox_pt[2]);
            let lly = blk.bbox_pt[1].min(blk.bbox_pt[3]);
            let ury = blk.bbox_pt[1].max(blk.bbox_pt[3]);
            let urx = blk.bbox_pt[0].max(blk.bbox_pt[2]);
            let box_h = (ury - lly).max(8.0);
            let font_size = (box_h * 0.85).clamp(7.0, 48.0);

            let mut obj = page
                .objects_mut()
                .create_text_object(
                    PdfPoints::new(llx),
                    PdfPoints::new(lly),
                    trimmed,
                    font,
                    PdfPoints::new(font_size),
                )
                .map_err(|e| ZunError::PdfOpen(e.to_string()))?;
            if let PdfPageObject::Text(text_obj) = &mut obj {
                let _ = text_obj.set_render_mode(PdfPageTextRenderMode::Invisible);
            }

            let target_w = (urx - llx).max(4.0);
            if let Ok(bounds) = obj.bounds() {
                let cur_w = bounds.width().value.max(1.0);
                if cur_w > 1.0 && target_w > cur_w * 0.35 {
                    let sx = (target_w / cur_w).clamp(0.45, 2.5);
                    let _ = obj.scale(sx, 1.0);
                }
            }
            embedded_blocks += 1;
        }
        page.regenerate_content()
            .map_err(|e| ZunError::PdfOpen(e.to_string()))?;
    }

    let bytes = doc
        .save_to_bytes()
        .map_err(|e| ZunError::PdfOpen(format!("save_to_bytes failed: {e}")))?;
    drop(doc);
    let final_bytes = maybe_reencrypt_source(bytes, input_path, password)?;
    write_bytes_atomic(&final_bytes, out_path)?;
    Ok(embedded_blocks)
}

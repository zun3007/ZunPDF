//! Embed invisible searchable Unicode (`Tr 3`) text layers via `PDFium` TrueType font subsetting.

use std::collections::HashMap;
use std::path::Path;

use pdfium_render::prelude::*;
use zunpdf_core::{OcrTextBlock, ZunError, ZunResult};

use crate::loader::bind_pdfium;
use crate::office_ops::{load_vietnamese_or_default_font, open_mutable_doc, write_bytes_atomic};
use crate::render::maybe_reencrypt_source;

fn embed_single_ocr_block(
    page: &mut PdfPage<'_>,
    font: PdfFontToken,
    page_rot: PdfPageRenderRotation,
    blk: &OcrTextBlock,
) -> ZunResult<bool> {
    let trimmed = blk.text.trim();
    if trimmed.is_empty() {
        return Ok(false);
    }
    let llx = blk.bbox_pt[0].min(blk.bbox_pt[2]);
    let lly = blk.bbox_pt[1].min(blk.bbox_pt[3]);
    let ury = blk.bbox_pt[1].max(blk.bbox_pt[3]);
    let urx = blk.bbox_pt[0].max(blk.bbox_pt[2]);
    let box_w = (urx - llx).max(2.0);
    let box_h = (ury - lly).max(3.5);
    let is_page_rot_90_270 = matches!(
        page_rot,
        PdfPageRenderRotation::Degrees90 | PdfPageRenderRotation::Degrees270
    );
    let is_vertical = ((urx - llx) < (ury - lly) * 0.6
        && (is_page_rot_90_270 || trimmed.chars().count() >= 2 || (ury - lly) > 24.0))
        || (is_page_rot_90_270 && (urx - llx) < (ury - lly));

    let (origin_x, origin_y, font_size) =
        if is_vertical || page_rot == PdfPageRenderRotation::Degrees180 {
            let size = if is_vertical { box_w } else { box_h };
            (0.0, 0.0, (size * 0.85).clamp(3.0, 72.0))
        } else {
            (llx, lly + box_h * 0.16, (box_h * 0.85).clamp(3.0, 72.0))
        };

    let mut obj = page
        .objects_mut()
        .create_text_object(
            PdfPoints::new(origin_x),
            PdfPoints::new(origin_y),
            trimmed,
            font,
            PdfPoints::new(font_size),
        )
        .map_err(|e| ZunError::PdfOpen(e.to_string()))?;
    if let PdfPageObject::Text(text_obj) = &mut obj {
        let _ = text_obj.set_render_mode(PdfPageTextRenderMode::Invisible);
    }

    if let Ok(bounds) = obj.bounds() {
        let cur_w = bounds.width().value.max(0.5);
        if is_vertical {
            let sx = (box_h / cur_w).clamp(0.25, 3.0);
            if page_rot == PdfPageRenderRotation::Degrees270 {
                let _ = obj.transform(0.0, -sx, 1.0, 0.0, llx + box_w * 0.16, ury);
            } else {
                let _ = obj.transform(0.0, sx, -1.0, 0.0, urx - box_w * 0.16, lly);
            }
        } else {
            let sx = (box_w / cur_w).clamp(0.25, 3.0);
            if page_rot == PdfPageRenderRotation::Degrees180 {
                let _ = obj.transform(-sx, 0.0, 0.0, -1.0, urx, ury - box_h * 0.16);
            } else {
                // Scale horizontally in-place around anchor `llx` without origin teleportation.
                let _ = obj.transform(sx, 0.0, 0.0, 1.0, llx * (1.0 - sx), 0.0);
            }
        }
    }
    Ok(true)
}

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

        let page_rot = page.rotation().unwrap_or(PdfPageRenderRotation::None);
        for blk in blocks {
            if embed_single_ocr_block(&mut page, font, page_rot, blk)? {
                embedded_blocks += 1;
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{extract_page_text, open_document_path};
    use crate::text::extract_page_text_spans;

    #[test]
    fn rotated_90_and_270_vertical_bboxes_embed_aligned_invisible_text() {
        let Ok(pdfium) = bind_pdfium() else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("zunpdf_ocr_rot_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let src = dir.join("rot_src.pdf");
        let out = dir.join("rot_out.pdf");

        let mut doc = pdfium.create_new_pdf().expect("create pdf");
        {
            let mut p0 = doc
                .pages_mut()
                .create_page_at_start(PdfPagePaperSize::a4())
                .expect("p0");
            p0.set_rotation(PdfPageRenderRotation::Degrees90);
            let mut p1 = doc
                .pages_mut()
                .create_page_at_end(PdfPagePaperSize::a4())
                .expect("p1");
            p1.set_rotation(PdfPageRenderRotation::Degrees270);
        }
        doc.save_to_file(&src).expect("save rot src");
        drop(doc);

        let mut blocks = HashMap::new();
        blocks.insert(
            0_u32,
            vec![OcrTextBlock {
                text: "Hợp đồng kinh tế".to_string(),
                bbox_pt: [100.0, 140.0, 118.0, 360.0],
                confidence: 0.99,
            }],
        );
        blocks.insert(
            1_u32,
            vec![OcrTextBlock {
                text: "Biên bản nghiệm thu".to_string(),
                bbox_pt: [200.0, 180.0, 218.0, 410.0],
                confidence: 0.99,
            }],
        );

        let embedded = embed_invisible_text_layer(&src, None, &blocks, &out).expect("embed rot");
        assert_eq!(embedded, 2);

        let verify_doc = open_document_path(&pdfium, &out, None).expect("reopen");
        let p0 = verify_doc.pages().get(0).expect("p0");
        let full0 = extract_page_text(&p0).expect("full0");
        assert!(full0.contains("Hợp đồng"), "p0 full text: {full0}");
        let spans0 = extract_page_text_spans(&p0, None).expect("spans0");
        let left_p0 = spans0.iter().map(|s| s.rect.left).fold(f32::MAX, f32::min);
        let right_p0 = spans0.iter().map(|s| s.rect.right).fold(f32::MIN, f32::max);
        let top_p0 = spans0.iter().map(|s| s.rect.top).fold(f32::MIN, f32::max);
        assert!(
            left_p0 >= 90.0 && right_p0 <= 130.0,
            "p0 x bounds: {left_p0}..{right_p0}"
        );
        assert!(
            top_p0 > 240.0,
            "p0 should extend vertically along y: {top_p0}"
        );

        let p1 = verify_doc.pages().get(1).expect("p1");
        let full1 = extract_page_text(&p1).expect("full1");
        assert!(full1.contains("nghiệm thu"), "p1 full text: {full1}");
        let spans1 = extract_page_text_spans(&p1, None).expect("spans1");
        let left_p1 = spans1.iter().map(|s| s.rect.left).fold(f32::MAX, f32::min);
        let right_p1 = spans1.iter().map(|s| s.rect.right).fold(f32::MIN, f32::max);
        let bottom_p1 = spans1
            .iter()
            .map(|s| s.rect.bottom)
            .fold(f32::MAX, f32::min);
        assert!(
            left_p1 >= 190.0 && right_p1 <= 230.0,
            "p1 x bounds: {left_p1}..{right_p1}"
        );
        assert!(
            bottom_p1 < 350.0,
            "p1 should extend vertically downward: {bottom_p1}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}

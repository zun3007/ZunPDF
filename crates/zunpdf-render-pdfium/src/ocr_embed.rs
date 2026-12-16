//! Embed invisible searchable Unicode (`Tr 3`) text layers via `PDFium` TrueType font subsetting.

use std::collections::HashMap;
use std::path::Path;

use pdfium_render::prelude::*;
use zunpdf_core::{OcrTextBlock, ZunError, ZunResult};

use crate::loader::bind_pdfium;
use crate::office_ops::{load_vietnamese_or_default_font, open_mutable_doc, write_bytes_atomic};
use crate::render::maybe_reencrypt_source;

/// Normalized font-unit metrics `(ascent_em, descent_em)` extracted from `PDFium`.
fn font_em_metrics(doc: &PdfDocument<'_>, font: PdfFontToken) -> (f32, f32) {
    doc.fonts()
        .get(font)
        .and_then(|f| {
            let a = f.ascent(PdfPoints::new(1.0)).ok()?.value;
            let d = f.descent(PdfPoints::new(1.0)).ok()?.value;
            Some((a, d))
        })
        .filter(|&(a, d)| a.is_finite() && d.is_finite() && a > 0.2 && (a + d.abs()) > 0.3)
        .map_or((0.78, -0.22), |(a, d)| {
            (a.clamp(0.35, 1.8), d.clamp(-0.9, 0.0))
        })
}

fn create_invisible_segment<'a>(
    page: &mut PdfPage<'a>,
    font: PdfFontToken,
    text: &str,
    font_size: f32,
) -> ZunResult<PdfPageObject<'a>> {
    let mut obj = page
        .objects_mut()
        .create_text_object(
            PdfPoints::ZERO,
            PdfPoints::ZERO,
            text,
            font,
            PdfPoints::new(font_size),
        )
        .map_err(|e| ZunError::PdfOpen(e.to_string()))?;
    if let PdfPageObject::Text(text_obj) = &mut obj {
        let _ = text_obj.set_render_mode(PdfPageTextRenderMode::Invisible);
    }
    Ok(obj)
}

fn sanitize_angle_deg(raw: f32) -> f32 {
    if raw.is_finite() { raw } else { 0.0 }
}

#[derive(Clone, Copy)]
struct SegmentPlacement {
    box_pt: [f32; 4],
    angle_deg: f32,
    flipped_180: bool,
    is_word_box: bool,
    em_metrics: (f32, f32),
}

fn embed_skewed_segment(
    page: &mut PdfPage<'_>,
    font: PdfFontToken,
    text: &str,
    p: SegmentPlacement,
) -> ZunResult<()> {
    let (ascent_em, descent_em) = p.em_metrics;
    let llx = p.box_pt[0].min(p.box_pt[2]);
    let lly = p.box_pt[1].min(p.box_pt[3]);
    let urx = p.box_pt[0].max(p.box_pt[2]);
    let ury = p.box_pt[1].max(p.box_pt[3]);
    let raw_w = (urx - llx).max(1.5);
    let raw_h = (ury - lly).max(3.5);
    let rad = p.angle_deg.to_radians();
    let (sin_t, cos_t) = rad.sin_cos();
    let sin_abs = sin_t.abs();
    let (box_w, tight_h) = if !p.is_word_box && p.angle_deg.abs() > 0.25 && p.angle_deg.abs() < 35.0
    {
        let denom = (cos_t * cos_t - sin_abs * sin_abs).max(0.2);
        let h_est = if raw_h > raw_w * sin_abs + 4.0 {
            ((raw_h * cos_t - raw_w * sin_abs) / denom).clamp(3.5, raw_h)
        } else {
            raw_h
        };
        let w_est = ((raw_w - h_est * sin_abs) / cos_t.max(0.5)).max(raw_w * 0.5);
        (w_est, h_est)
    } else {
        (raw_w, raw_h)
    };
    let em_span = (ascent_em + descent_em.abs()).clamp(0.4, 2.5);
    let font_size = (tight_h / em_span).clamp(3.0, 144.0);
    let descent_pt = font_size * descent_em.abs();
    let ascent_pt = font_size * ascent_em;

    let eff_angle = if p.flipped_180 {
        180.0 + p.angle_deg
    } else {
        p.angle_deg
    };
    let (eff_sin, eff_cos) = eff_angle.to_radians().sin_cos();
    let (origin_x, origin_y) = if p.flipped_180 {
        (urx, ury - descent_pt)
    } else if !p.is_word_box && p.angle_deg < -0.5 {
        (llx, (ury - ascent_pt).max(lly))
    } else {
        (llx, lly + descent_pt)
    };

    let mut obj = create_invisible_segment(page, font, text, font_size)?;
    let cur_w = obj.bounds().map_or(box_w, |b| b.width().value.max(0.5));
    let sx = (box_w / cur_w).clamp(0.25, 4.0);
    let _ = obj.transform(
        sx * eff_cos,
        sx * eff_sin,
        -eff_sin,
        eff_cos,
        origin_x,
        origin_y,
    );
    Ok(())
}

fn embed_vertical_block(
    page: &mut PdfPage<'_>,
    font: PdfFontToken,
    page_rot: PdfPageRenderRotation,
    trimmed: &str,
    box_pt: [f32; 4],
    em_metrics: (f32, f32),
) -> ZunResult<()> {
    let (ascent_em, descent_em) = em_metrics;
    let llx = box_pt[0].min(box_pt[2]);
    let lly = box_pt[1].min(box_pt[3]);
    let urx = box_pt[0].max(box_pt[2]);
    let ury = box_pt[1].max(box_pt[3]);
    let box_w = (urx - llx).max(2.0);
    let box_h = (ury - lly).max(3.5);
    let em_span = (ascent_em + descent_em.abs()).clamp(0.4, 2.5);
    let font_size = (box_w / em_span).clamp(3.0, 144.0);
    let descent_pt = font_size * descent_em.abs();

    let mut obj = create_invisible_segment(page, font, trimmed, font_size)?;
    if let Ok(bounds) = obj.bounds() {
        let sx = (box_h / bounds.width().value.max(0.5)).clamp(0.25, 4.0);
        if matches!(
            page_rot,
            PdfPageRenderRotation::Degrees270 | PdfPageRenderRotation::Degrees180
        ) {
            let _ = obj.transform(0.0, -sx, 1.0, 0.0, llx + descent_pt, ury);
        } else {
            let _ = obj.transform(0.0, sx, -1.0, 0.0, urx - descent_pt, lly);
        }
    }
    Ok(())
}

fn embed_horizontal_block(
    page: &mut PdfPage<'_>,
    font: PdfFontToken,
    flipped_180: bool,
    trimmed: &str,
    tight: [f32; 4],
    blk: &OcrTextBlock,
    em_metrics: (f32, f32),
) -> ZunResult<()> {
    let angle = sanitize_angle_deg(blk.angle_deg);
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    if !blk.word_boxes_pt.is_empty() && words.len() == blk.word_boxes_pt.len() {
        for (idx, (word, &wb)) in words.iter().zip(blk.word_boxes_pt.iter()).enumerate() {
            embed_skewed_segment(
                page,
                font,
                word,
                SegmentPlacement {
                    box_pt: wb,
                    angle_deg: angle,
                    flipped_180,
                    is_word_box: true,
                    em_metrics,
                },
            )?;
            if idx + 1 < words.len() {
                let next_wb = blk.word_boxes_pt[idx + 1];
                let w_urx = wb[0].max(wb[2]);
                let next_llx = next_wb[0].min(next_wb[2]);
                let gap = (next_llx - w_urx).clamp(0.5, 4.0);
                let sp_box = [w_urx, wb[1].min(wb[3]), w_urx + gap, wb[1].max(wb[3])];
                embed_skewed_segment(
                    page,
                    font,
                    " ",
                    SegmentPlacement {
                        box_pt: sp_box,
                        angle_deg: angle,
                        flipped_180,
                        is_word_box: true,
                        em_metrics,
                    },
                )?;
            }
        }
        return Ok(());
    }
    embed_skewed_segment(
        page,
        font,
        trimmed,
        SegmentPlacement {
            box_pt: tight,
            angle_deg: angle,
            flipped_180,
            is_word_box: false,
            em_metrics,
        },
    )
}

fn embed_single_ocr_block(
    page: &mut PdfPage<'_>,
    font: PdfFontToken,
    page_rot: PdfPageRenderRotation,
    blk: &OcrTextBlock,
    ascent_em: f32,
    descent_em: f32,
) -> ZunResult<bool> {
    let trimmed = blk.text.trim();
    if trimmed.is_empty() {
        return Ok(false);
    }
    let tight = blk.tight_bbox_pt.unwrap_or(blk.bbox_pt);
    let (w, h) = (
        (tight[0].max(tight[2]) - tight[0].min(tight[2])),
        (tight[1].max(tight[3]) - tight[1].min(tight[3])),
    );
    let is_rot_90_270 = matches!(
        page_rot,
        PdfPageRenderRotation::Degrees90 | PdfPageRenderRotation::Degrees270
    );
    let is_vertical = (w < h * 0.6 && (is_rot_90_270 || trimmed.chars().count() >= 2 || h > 24.0))
        || (is_rot_90_270 && w < h);
    let em_metrics = (ascent_em, descent_em);

    if is_vertical {
        embed_vertical_block(page, font, page_rot, trimmed, tight, em_metrics)?;
    } else {
        let flipped_180 = page_rot == PdfPageRenderRotation::Degrees180;
        embed_horizontal_block(page, font, flipped_180, trimmed, tight, blk, em_metrics)?;
    }
    Ok(true)
}

/// Embed invisible searchable (`Tr 3`) blocks directly onto an open mutable `PdfDocument`.
pub fn embed_ocr_blocks_on_doc<S: std::hash::BuildHasher>(
    doc: &mut PdfDocument<'_>,
    blocks_by_page: &HashMap<u32, Vec<OcrTextBlock>, S>,
) -> ZunResult<usize> {
    let font = load_vietnamese_or_default_font(doc);
    let (ascent_em, descent_em) = font_em_metrics(doc, font);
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
            if embed_single_ocr_block(&mut page, font, page_rot, blk, ascent_em, descent_em)? {
                embedded_blocks += 1;
            }
        }
        page.regenerate_content()
            .map_err(|e| ZunError::PdfOpen(e.to_string()))?;
    }
    Ok(embedded_blocks)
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
    let embedded_blocks = embed_ocr_blocks_on_doc(&mut doc, blocks_by_page)?;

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
                angle_deg: 0.0,
                tight_bbox_pt: None,
                word_boxes_pt: Vec::new(),
            }],
        );
        blocks.insert(
            1_u32,
            vec![OcrTextBlock {
                text: "Biên bản nghiệm thu".to_string(),
                bbox_pt: [200.0, 180.0, 218.0, 410.0],
                confidence: 0.99,
                angle_deg: 0.0,
                tight_bbox_pt: None,
                word_boxes_pt: Vec::new(),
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

    #[test]
    fn skewed_angle_deg_and_word_boxes_embed_within_sub_point_precision() {
        let Ok(pdfium) = bind_pdfium() else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("zunpdf_ocr_skew_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let src = dir.join("skew_src.pdf");
        let out = dir.join("skew_out.pdf");

        let mut doc = pdfium.create_new_pdf().expect("create pdf");
        {
            let _ = doc
                .pages_mut()
                .create_page_at_start(PdfPagePaperSize::a4())
                .expect("p0");
        }
        doc.save_to_file(&src).expect("save src");
        drop(doc);

        let angle = 6.0_f32;
        let tan_a = angle.to_radians().tan();
        let left_x = 80.0_f32;
        let base_y = 500.0_f32;
        let next_x = 140.0_f32;
        let next_y = base_y + (next_x - left_x) * tan_a;

        let mut blocks = HashMap::new();
        blocks.insert(
            0_u32,
            vec![OcrTextBlock {
                text: "Cộng hòa".to_string(),
                bbox_pt: [left_x, base_y, 210.0, next_y + 16.0],
                confidence: 0.98,
                angle_deg: angle,
                tight_bbox_pt: Some([left_x, base_y, 210.0, next_y + 16.0]),
                word_boxes_pt: vec![
                    [left_x, base_y, 132.0, base_y + 14.0],
                    [next_x, next_y, 200.0, next_y + 14.0],
                ],
            }],
        );

        let embedded = embed_invisible_text_layer(&src, None, &blocks, &out).expect("embed skew");
        assert_eq!(embedded, 1);

        let verify_doc = open_document_path(&pdfium, &out, None).expect("reopen");
        let p0 = verify_doc.pages().get(0).expect("p0");
        let full = extract_page_text(&p0).expect("extract text");
        assert!(full.contains("Cộng hòa"), "extracted: {full}");

        let tpage = p0.text().expect("text page");
        for obj in p0.objects().iter() {
            if let Some(tobj) = obj.as_text_object()
                && let Ok(mat) = tobj.matrix()
            {
                let mat_angle = mat.b().atan2(mat.a()).to_degrees();
                assert!(
                    (mat_angle - angle).abs() < 0.1,
                    "text object matrix angle {mat_angle} drifted from {angle}"
                );
            }
        }
        let mut origins = Vec::new();
        for ch in tpage.chars().iter() {
            if let Some(uc) = ch.unicode_char()
                && !uc.is_whitespace()
                && let Ok((ox, oy)) = ch.origin()
            {
                origins.push((ox.value, oy.value));
            }
        }
        assert!(origins.len() >= 6);
        let (ax, ay) = origins[0];
        let (sin_a, cos_a) = angle.to_radians().sin_cos();
        for (ox, oy) in origins {
            let perp = ((oy - ay) * cos_a - (ox - ax) * sin_a).abs();
            assert!(
                perp < 0.2,
                "skewed char ({ox}, {oy}) deviated {perp}pt from line"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

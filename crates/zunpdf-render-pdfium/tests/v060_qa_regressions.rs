//! Regression tests for QA #2 (AES-256 encrypted `.staging.pdf` WAL) and
//! QA #5 (upright stamp placement under cumulative `total_rotation_deg` = `native + view`).

use std::path::PathBuf;
use std::sync::Mutex;

use image::{DynamicImage, Rgba, RgbaImage};
use pdfium_render::prelude::*;
use zunpdf_core::{
    EditBackdropKind, OcrTextBlock, PageOrientationHint, PdfRect, ProtectOptions, SafetyPolicy,
    StampPlacement, TableLineSegments, TextEditCommit, next_temp_seq,
};
use zunpdf_render_pdfium::render::{
    open_document_path, pdf_rect_to_px_rect, render_page_rgba, rendered_page_transform,
};
use zunpdf_render_pdfium::{PdfiumActor, bind_pdfium, read_staging_wal};

static PDFIUM_QA_LOCK: Mutex<()> = Mutex::new(());

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "zunpdf_qa_{tag}_{}_{}",
        std::process::id(),
        next_temp_seq()
    ));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn build_two_band_stamp_png() -> Vec<u8> {
    let mut stamp = RgbaImage::new(120, 60);
    for y in 0..60 {
        for x in 0..120 {
            let px = if y < 30 {
                Rgba([220, 20, 20, 255])
            } else {
                Rgba([20, 40, 220, 255])
            };
            stamp.put_pixel(x, y, px);
        }
    }
    let mut out = Vec::new();
    DynamicImage::ImageRgba8(stamp)
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .expect("encode stamp png");
    out
}

#[test]
fn staging_wal_is_aes256_encrypted_when_password_or_protect_options_set() {
    let _guard = PDFIUM_QA_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = temp_dir("wal_enc");
    let src_pdf = dir.join("plain.pdf");
    let Ok(pdfium) = bind_pdfium() else {
        return;
    };
    {
        let mut doc = pdfium.create_new_pdf().expect("create pdf");
        let _ = doc
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::a4())
            .expect("p0");
        doc.save_to_file(&src_pdf).expect("save");
    }

    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("actor");
    let opened = actor.open_path(src_pdf.clone(), None).expect("open");
    let opts = ProtectOptions {
        user_password: "wal-user-pw".to_string(),
        owner_password: "wal-owner-pw".to_string(),
        allow_print: true,
        allow_copy: false,
        allow_modify: false,
    };
    let _ = actor
        .stage_protect_options(opened.doc_id, Some(opts))
        .expect("stage protect");
    let _wal_path = actor
        .write_doc_staging_wal(opened.doc_id)
        .expect("write wal");
    let wal_bytes = read_staging_wal(&src_pdf)
        .expect("read wal")
        .expect("wal present");

    assert!(
        pdfium.load_pdf_from_byte_slice(&wal_bytes, None).is_err(),
        "plaintext PDFium load without password must fail on encrypted WAL"
    );
    assert!(
        pdfium
            .load_pdf_from_byte_slice(&wal_bytes, Some("wal-user-pw"))
            .is_ok(),
        "PDFium load with user password must succeed on encrypted WAL"
    );
    assert!(matches!(
        zunpdf_struct::inspect_structure_bytes(&wal_bytes, "wal.pdf", &[]),
        Err(zunpdf_core::ZunError::PasswordRequired)
    ));
    let meta = zunpdf_struct::inspect_structure_bytes(&wal_bytes, "wal.pdf", &["wal-user-pw"])
        .expect("inspect wal with password");
    assert!(meta.encryption.is_encrypted);

    let _ = actor.remove_doc_staging_wal(opened.doc_id);
    let _ = actor.close_doc(opened.doc_id);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stamp_total_rotation_deg_lands_upright_for_view_rotations() {
    let _guard = PDFIUM_QA_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = temp_dir("stamp_view_rot");
    let src_pdf = dir.join("base.pdf");
    let Ok(pdfium) = bind_pdfium() else {
        return;
    };
    {
        let mut doc = pdfium.create_new_pdf().expect("create pdf");
        let _ = doc
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::a4())
            .expect("p0");
        doc.save_to_file(&src_pdf).expect("save");
    }
    let stamp_png = build_two_band_stamp_png();
    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("actor");

    for view_rot in [90_i16, 180, 270] {
        let out_pdf = dir.join(format!("stamped_{view_rot}.pdf"));
        let placement = StampPlacement {
            page_index: 0,
            rect: PdfRect::new(150.0, 250.0, 270.0, 370.0),
            remove_white_bg: false,
            white_threshold: 240,
            opacity: 1.0,
        };
        actor
            .apply_stamp_file_with_rotation(
                src_pdf.clone(),
                None,
                stamp_png.clone(),
                placement.clone(),
                Some(view_rot),
                out_pdf.clone(),
            )
            .expect("apply stamp");

        let mut verify_doc = open_document_path(&pdfium, &out_pdf, None).expect("open stamped");
        {
            let mut vp = verify_doc.pages_mut().get(0).expect("vp");
            let rot = match view_rot {
                90 => PdfPageRenderRotation::Degrees90,
                180 => PdfPageRenderRotation::Degrees180,
                _ => PdfPageRenderRotation::Degrees270,
            };
            vp.set_rotation(rot);
        }
        let vp = verify_doc.pages().get(0).expect("vp read");
        let frame = render_page_rgba(&vp, 72.0, &SafetyPolicy::default()).expect("render");
        let tx = rendered_page_transform(&vp, frame.width, frame.height, 72.0);
        let px_box = pdf_rect_to_px_rect(tx, placement.rect);
        let mid_x = f32::midpoint(px_box.left, px_box.right).round() as u32;
        let top_y = (px_box.top + (px_box.bottom - px_box.top) * 0.25).round() as u32;
        let bot_y = (px_box.top + (px_box.bottom - px_box.top) * 0.75).round() as u32;
        let top_off = ((top_y * frame.width + mid_x) * 4) as usize;
        let bot_off = ((bot_y * frame.width + mid_x) * 4) as usize;
        assert!(
            frame.pixels[top_off] > 180 && frame.pixels[top_off + 2] < 60,
            "view_rot={view_rot}: top half must be RED, got {:?}",
            &frame.pixels[top_off..top_off + 3]
        );
        assert!(
            frame.pixels[bot_off + 2] > 180 && frame.pixels[bot_off] < 60,
            "view_rot={view_rot}: bottom half must be BLUE, got {:?}",
            &frame.pixels[bot_off..bot_off + 3]
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn deskew_undo_and_hybrid_cached_ocr_blocks_preserve_scan_backdrop() {
    let _guard = PDFIUM_QA_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = temp_dir("deskew_hybrid");
    let src_pdf = dir.join("hybrid.pdf");
    let Ok(pdfium) = bind_pdfium() else {
        return;
    };
    {
        let mut doc = pdfium.create_new_pdf().expect("create pdf");
        let font = doc.fonts_mut().helvetica();
        let mut page = doc
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::a4())
            .expect("p0");
        let mut t = PdfPageTextObject::new(&doc, "Digital Header", font, PdfPoints::new(12.0))
            .expect("text");
        t.translate(PdfPoints::new(40.0), PdfPoints::new(760.0))
            .expect("tr");
        page.objects_mut().add_text_object(t).expect("add text");
        let img = RgbaImage::from_pixel(120, 60, Rgba([245, 245, 245, 255]));
        let img_obj = PdfPageImageObject::new_with_size(
            &doc,
            &DynamicImage::ImageRgba8(img),
            PdfPoints::new(120.0),
            PdfPoints::new(60.0),
        )
        .expect("img");
        let mut added = page
            .objects_mut()
            .add_image_object(img_obj)
            .expect("add img");
        added
            .translate(PdfPoints::new(40.0), PdfPoints::new(500.0))
            .expect("move img");
        page.regenerate_content().expect("regen");
        doc.save_to_file(&src_pdf).expect("save");
    }

    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("actor");
    let opened = actor.open_path(src_pdf, None).expect("open");
    actor
        .set_page_ocr_blocks(
            opened.doc_id,
            0,
            vec![OcrTextBlock {
                text: "Partial Scan Line".to_string(),
                bbox_pt: [45.0, 515.0, 150.0, 535.0],
                confidence: 0.96,
                angle_deg: 0.0,
                tight_bbox_pt: Some([45.0, 515.0, 150.0, 535.0]),
                word_boxes_pt: Vec::new(),
            }],
            Some(TableLineSegments::default()),
            Some(PageOrientationHint {
                page_index: 0,
                suggested_rotate_deg: 0,
                confidence: 0.9,
                skew_deg: 2.0,
            }),
        )
        .expect("seed ocr");

    let inspected = actor
        .inspect_editable_blocks(opened.doc_id, 0)
        .expect("inspect hybrid");
    assert!(inspected.iter().any(|b| b.text.contains("Digital Header")));
    let ocr_block = inspected
        .iter()
        .find(|b| b.text == "Partial Scan Line")
        .expect("hybrid cached ocr block must be included");
    assert_ne!(
        ocr_block.backdrop,
        EditBackdropKind::VectorDigital,
        "partial-scan OCR block must never use VectorDigital"
    );

    let _ = actor
        .deskew_scanned_page(opened.doc_id, 0, Some(2.0))
        .expect("deskew");
    assert!(
        actor
            .get_page_ocr_blocks(opened.doc_id, 0)
            .expect("cleared after deskew")
            .is_empty()
    );
    let _ = actor.undo_document(opened.doc_id).expect("undo deskew");
    assert_eq!(
        actor
            .get_page_ocr_blocks(opened.doc_id, 0)
            .expect("restored after deskew undo")
            .len(),
        1
    );
    let _ = actor.close_doc(opened.doc_id);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn inline_text_align_center_and_right_shift_digital_glyph_left() {
    let _guard = PDFIUM_QA_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = temp_dir("text_align");
    let src_pdf = dir.join("align.pdf");
    let Ok(pdfium) = bind_pdfium() else {
        return;
    };
    {
        let mut doc = pdfium.create_new_pdf().expect("create pdf");
        let font = doc.fonts_mut().helvetica();
        let mut page = doc
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::a4())
            .expect("p0");
        let mut t = PdfPageTextObject::new(&doc, "Aligned Title", font, PdfPoints::new(12.0))
            .expect("text");
        t.translate(PdfPoints::new(60.0), PdfPoints::new(740.0))
            .expect("tr");
        page.objects_mut().add_text_object(t).expect("add text");
        page.regenerate_content().expect("regen");
        doc.save_to_file(&src_pdf).expect("save");
    }

    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("actor");
    let opened = actor.open_path(src_pdf, None).expect("open");
    let initial = actor
        .inspect_editable_blocks(opened.doc_id, 0)
        .expect("inspect initial");
    let orig = initial.first().expect("title block");
    let orig_left = orig.rect.left;
    let box_right = orig.max_right_pt;

    let make_commit = |align: &str| TextEditCommit {
        page_index: 0,
        orig_rect: orig.rect,
        max_right_pt: orig.max_right_pt,
        max_bottom_pt: orig.max_bottom_pt,
        new_text: orig.text.clone(),
        font_family: Some(orig.font_family.clone()),
        font_size_pt: orig.font_size_pt,
        is_bold: orig.is_bold,
        is_italic: orig.is_italic,
        is_serif: orig.is_serif,
        is_monospace: orig.is_monospace,
        text_color_rgb: orig.text_color_rgb,
        angle_deg: orig.angle_deg,
        preserve_sampled_ink: false,
        text_align: Some(align.to_string()),
        backdrop: orig.backdrop,
        source_object_indices: orig.source_object_indices.clone(),
    };

    let _ = actor
        .apply_inline_text_edit(opened.doc_id, make_commit("center"))
        .expect("apply center");
    let centered = actor
        .inspect_editable_blocks(opened.doc_id, 0)
        .expect("inspect centered");
    let c_blk = centered.first().expect("centered block");
    assert!(
        c_blk.rect.left > orig_left + 100.0,
        "center align must shift left coordinate rightwards: orig={orig_left}, centered={}",
        c_blk.rect.left
    );
    let c_mid = f32::midpoint(c_blk.rect.left, c_blk.rect.right);
    let box_mid = f32::midpoint(orig_left, box_right);
    assert!(
        (c_mid - box_mid).abs() < 6.0,
        "center align midpoint {c_mid} should align near box midpoint {box_mid}"
    );

    let _ = actor.undo_document(opened.doc_id).expect("undo center");
    let _ = actor
        .apply_inline_text_edit(opened.doc_id, make_commit("right"))
        .expect("apply right");
    let righted = actor
        .inspect_editable_blocks(opened.doc_id, 0)
        .expect("inspect right");
    let r_blk = righted.first().expect("right block");
    assert!(
        r_blk.rect.left > c_blk.rect.left + 100.0,
        "right align must shift left further right than center: center={}, right={}",
        c_blk.rect.left,
        r_blk.rect.left
    );
    assert!(
        (r_blk.rect.right - box_right).abs() < 6.0,
        "right align right edge {} should align near max_right_pt {}",
        r_blk.rect.right,
        box_right
    );

    let _ = actor.close_doc(opened.doc_id);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn inline_text_align_180_deg_stays_inside_orig_rect() {
    let _guard = PDFIUM_QA_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = temp_dir("text_align_180");
    let src_pdf = dir.join("align180.pdf");
    let Ok(pdfium) = bind_pdfium() else {
        return;
    };
    {
        let mut doc = pdfium.create_new_pdf().expect("create pdf");
        let font = doc.fonts_mut().helvetica();
        let mut page = doc
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::a4())
            .expect("p0");
        let mut t = PdfPageTextObject::new(&doc, "Rotated 180 Title", font, PdfPoints::new(12.0))
            .expect("text");
        t.rotate_counter_clockwise_degrees(180.0).expect("rot");
        t.translate(PdfPoints::new(300.0), PdfPoints::new(500.0))
            .expect("tr");
        page.objects_mut().add_text_object(t).expect("add text");
        page.regenerate_content().expect("regen");
        doc.save_to_file(&src_pdf).expect("save");
    }

    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("actor");
    let opened = actor.open_path(src_pdf, None).expect("open");
    let initial = actor
        .inspect_editable_blocks(opened.doc_id, 0)
        .expect("inspect 180");
    let orig = initial.first().expect("180 block");
    assert!(
        orig.max_right_pt > orig.rect.right + 50.0,
        "test requires wide max_right_pt"
    );

    let _ = actor
        .apply_inline_text_edit(
            opened.doc_id,
            TextEditCommit {
                page_index: 0,
                orig_rect: orig.rect,
                max_right_pt: orig.max_right_pt,
                max_bottom_pt: orig.max_bottom_pt,
                new_text: "Hi".to_string(),
                font_family: Some(orig.font_family.clone()),
                font_size_pt: orig.font_size_pt,
                is_bold: orig.is_bold,
                is_italic: orig.is_italic,
                is_serif: orig.is_serif,
                is_monospace: orig.is_monospace,
                text_color_rgb: orig.text_color_rgb,
                angle_deg: orig.angle_deg,
                preserve_sampled_ink: false,
                text_align: Some("right".to_string()),
                backdrop: orig.backdrop,
                source_object_indices: orig.source_object_indices.clone(),
            },
        )
        .expect("apply 180 right");

    let after = actor
        .inspect_editable_blocks(opened.doc_id, 0)
        .expect("inspect after 180");
    let blk = after.first().expect("after 180 block");
    assert!(
        blk.rect.left >= orig.rect.left - 4.0 && blk.rect.right <= orig.rect.right + 4.0,
        "180-deg right-aligned text must stay within orig_rect [{}..{}], got [{}..{}]",
        orig.rect.left,
        orig.rect.right,
        blk.rect.left,
        blk.rect.right
    );

    let _ = actor.close_doc(opened.doc_id);
    let _ = std::fs::remove_dir_all(&dir);
}

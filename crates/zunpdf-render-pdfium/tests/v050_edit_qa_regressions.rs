//! Wave 5 QA regression tests for rotated vector edits, RawScan-to-vector fallback, and explicit black vs sampled scan ink.

use std::io::Cursor;
use std::path::Path;

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ExtendedColorType, Rgba, RgbaImage};
use pdfium_render::prelude::*;
use zunpdf_core::{
    EditBackdropKind, EditableTextBlock, PdfRect, RenderPriority, SafetyPolicy, SearchOptions,
    TextEditCommit,
};
use zunpdf_render_pdfium::{FontMatchSpec, PdfiumActor, bind_pdfium, load_matched_vietnamese_font};

fn commit_from_block(blk: &EditableTextBlock, new_text: &str) -> TextEditCommit {
    TextEditCommit {
        page_index: blk.page_index,
        orig_rect: blk.rect,
        max_right_pt: blk.max_right_pt,
        max_bottom_pt: blk.max_bottom_pt,
        new_text: new_text.to_string(),
        font_family: Some(blk.font_family.clone()),
        font_size_pt: blk.font_size_pt,
        is_bold: blk.is_bold,
        is_italic: blk.is_italic,
        is_serif: blk.is_serif,
        is_monospace: blk.is_monospace,
        text_color_rgb: blk.text_color_rgb,
        angle_deg: blk.angle_deg,
        preserve_sampled_ink: false,
        text_align: None,
        backdrop: blk.backdrop,
        source_object_indices: blk.source_object_indices.clone(),
    }
}

fn build_scan_pdf(scan_pdf: &Path, target_rect: PdfRect, orig_text: &str) {
    let pdfium = bind_pdfium().expect("bind pdfium");
    let (page_w, page_h, img_w, img_h) = (595.0_f32, 842.0_f32, 1240_u32, 1754_u32);
    let mut mask_doc = pdfium.create_new_pdf().expect("mask doc");
    let mask_font = load_matched_vietnamese_font(&mut mask_doc, &FontMatchSpec::default());
    {
        let mut p = mask_doc
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::Custom(
                PdfPoints::new(page_w),
                PdfPoints::new(page_h),
            ))
            .expect("mask page");
        let _ = p
            .objects_mut()
            .create_text_object(
                PdfPoints::new(target_rect.left),
                PdfPoints::new(target_rect.bottom + 4.0),
                orig_text,
                mask_font,
                PdfPoints::new(16.0),
            )
            .expect("mask text");
        p.regenerate_content().expect("mask regen");
    }
    let mask_page = mask_doc.pages().get(0).expect("get mask page");
    let mask_bmp = mask_page
        .render_with_config(
            &PdfRenderConfig::new()
                .set_fixed_size(
                    i32::try_from(img_w).unwrap_or(1240),
                    i32::try_from(img_h).unwrap_or(1754),
                )
                .set_clear_color(PdfColor::WHITE)
                .use_lcd_text_rendering(false),
        )
        .expect("render mask")
        .as_rgba_bytes();

    let mut scan_rgba = RgbaImage::new(img_w, img_h);
    for y in 0..img_h {
        for x in 0..img_w {
            let off = ((y as usize) * (img_w as usize) + (x as usize)) * 4;
            let ink_strength = 1.0 - (f32::from(mask_bmp[off]) / 255.0);
            let r = (244.0 * (1.0 - ink_strength) + 20.0 * ink_strength).round() as u8;
            let g = (240.0 * (1.0 - ink_strength) + 40.0 * ink_strength).round() as u8;
            let b = (231.0 * (1.0 - ink_strength) + 180.0 * ink_strength).round() as u8;
            scan_rgba.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }
    let scan_rgb = DynamicImage::ImageRgba8(scan_rgba).to_rgb8();
    let mut jpeg_buf = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg_buf, 90)
        .encode(scan_rgb.as_raw(), img_w, img_h, ExtendedColorType::Rgb8)
        .expect("encode scan jpeg");

    let mut doc = pdfium.create_new_pdf().expect("scan doc");
    let tr3_font = load_matched_vietnamese_font(&mut doc, &FontMatchSpec::default());
    let mut img_obj =
        PdfPageImageObject::new_from_jpeg_reader(&doc, Cursor::new(&jpeg_buf)).expect("jpeg");
    img_obj
        .reset_matrix(PdfMatrix::new(page_w, 0.0, 0.0, page_h, 0.0, 0.0))
        .expect("img matrix");
    let mut page = doc
        .pages_mut()
        .create_page_at_start(PdfPagePaperSize::Custom(
            PdfPoints::new(page_w),
            PdfPoints::new(page_h),
        ))
        .expect("scan page");
    page.objects_mut()
        .add_image_object(img_obj)
        .expect("add scan img");
    let mut tr3 = page
        .objects_mut()
        .create_text_object(
            PdfPoints::new(target_rect.left),
            PdfPoints::new(target_rect.bottom + 4.0),
            orig_text,
            tr3_font,
            PdfPoints::new(16.0),
        )
        .expect("tr3");
    if let Some(t) = tr3.as_text_object_mut() {
        let _ = t.set_render_mode(PdfPageTextRenderMode::Invisible);
    }
    page.regenerate_content().expect("scan regen");
    doc.save_to_file(scan_pdf).expect("save scan pdf");
}

#[test]
fn qa_wave5_rotated_vector_and_rawscan_fallback() {
    let dir = std::env::temp_dir().join(format!("zunpdf_v050_qa5_rot_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    let vec_pdf = dir.join("vec_rot.pdf");
    let pdfium = bind_pdfium().expect("bind pdfium");
    let mut doc = pdfium.create_new_pdf().expect("new pdf");
    let font = load_matched_vietnamese_font(&mut doc, &FontMatchSpec::default());
    {
        let mut page = doc
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::a4())
            .expect("page");
        let mut t = PdfPageTextObject::new(&doc, "Vertical Label", font, PdfPoints::new(14.0))
            .expect("text");
        t.rotate_counter_clockwise_degrees(90.0).expect("rot");
        t.translate(PdfPoints::new(120.0), PdfPoints::new(300.0))
            .expect("tr");
        page.objects_mut().add_text_object(t).expect("add");
        page.regenerate_content().expect("regen");
    }
    doc.save_to_file(&vec_pdf).expect("save");
    drop(doc);

    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("actor");
    let opened = actor.open_path(vec_pdf, None).expect("open");
    let blks = actor
        .inspect_editable_blocks(opened.doc_id, 0)
        .expect("inspect");
    assert!((blks[0].angle_deg - 90.0).abs() < 0.5);
    actor
        .apply_inline_text_edit(opened.doc_id, commit_from_block(&blks[0], "Nhãn Dọc"))
        .expect("edit rotated");
    let after = actor
        .inspect_editable_blocks(opened.doc_id, 0)
        .expect("inspect after");
    assert!((after[0].angle_deg - 90.0).abs() < 0.5);
    actor
        .apply_inline_text_edit(
            opened.doc_id,
            TextEditCommit {
                page_index: 0,
                orig_rect: PdfRect::new(220.0, 500.0, 400.0, 520.0),
                max_right_pt: 550.0,
                max_bottom_pt: 40.0,
                new_text: "Manual RawScan Fallback".into(),
                font_family: None,
                font_size_pt: 12.0,
                is_bold: false,
                is_italic: false,
                is_serif: false,
                is_monospace: false,
                text_color_rgb: [10, 20, 30],
                angle_deg: 0.0,
                preserve_sampled_ink: false,
                text_align: None,
                backdrop: EditBackdropKind::RawScan,
                source_object_indices: Vec::new(),
            },
        )
        .expect("rawscan fallback on vector page");
    assert_ne!(
        actor
            .search_document_v2(
                opened.doc_id,
                "Manual RawScan Fallback".into(),
                SearchOptions::default()
            )
            .expect("search")
            .matches
            .len(),
        0
    );
    let _ = actor.close_doc(opened.doc_id);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn qa_wave5_explicit_black_vs_sampled_scan_ink() {
    let dir = std::env::temp_dir().join(format!("zunpdf_v050_qa5_ink_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    let scan_pdf = dir.join("scan_black.pdf");
    let rect = PdfRect::new(72.0, 680.0, 320.0, 704.0);
    build_scan_pdf(&scan_pdf, rect, "SCAN INK CHECK");

    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("actor");
    let sc = actor.open_path(scan_pdf, None).expect("open scan");
    let sblk = actor.inspect_editable_blocks(sc.doc_id, 0).expect("sblk")[0].clone();
    let mut black_commit = commit_from_block(&sblk, "EXPLICIT BLACK");
    (
        black_commit.text_color_rgb,
        black_commit.preserve_sampled_ink,
    ) = ([0, 0, 0], false);
    actor
        .apply_inline_text_edit(sc.doc_id, black_commit)
        .expect("explicit black");
    let f_black = actor
        .render_page(sc.doc_id, 0, 150.0, RenderPriority::VisibleViewport, None)
        .expect("render");
    let pure_black = f_black
        .pixels
        .chunks_exact(4)
        .filter(|px| px[0] <= 24 && px[1] <= 24 && px[2] <= 24)
        .count();
    assert!(
        pure_black >= 20,
        "expected pure black pixels, got {pure_black}"
    );
    actor.undo_document(sc.doc_id).expect("undo");
    let mut sampled_commit = commit_from_block(&sblk, "SAMPLED INK");
    (
        sampled_commit.text_color_rgb,
        sampled_commit.preserve_sampled_ink,
    ) = ([0, 0, 0], true);
    actor
        .apply_inline_text_edit(sc.doc_id, sampled_commit)
        .expect("sampled ink");
    let f_sampled = actor
        .render_page(sc.doc_id, 0, 150.0, RenderPriority::VisibleViewport, None)
        .expect("render sampled");
    let sampled_dark_black = f_sampled
        .pixels
        .chunks_exact(4)
        .filter(|px| px[0] <= 24 && px[1] <= 24 && px[2] <= 24)
        .count();
    assert_eq!(sampled_dark_black, 0, "sampled ink must not paint #000");
    let blue_ink = f_sampled
        .pixels
        .chunks_exact(4)
        .filter(|px| px[2] > px[0].saturating_add(25) && px[0] < 160)
        .count();
    assert!(
        blue_ink >= 10,
        "expected sampled blue ink pixels, got {blue_ink}"
    );
    let _ = actor.close_doc(sc.doc_id);
    let _ = std::fs::remove_dir_all(&dir);
}

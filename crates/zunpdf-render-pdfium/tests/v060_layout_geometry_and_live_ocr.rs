//! Wave 3 regression & integration suite: vector rules, 2D Tr3 embed, optical clamp,
//! live `DocEntry.ocr_blocks`, annotation CRUD, 90° stamp uprightness, `base_scan_rasters`, deskew,
//! `CropBox` transforms, and `PrintScaleMode::Actual`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static PDFIUM_TEST_LOCK: Mutex<()> = Mutex::new(());

use image::{DynamicImage, Rgba, RgbaImage};
use pdfium_render::prelude::*;
use zunpdf_core::{
    AnnotationAction, AnnotationKind, AnnotationMutationRequest, AnnotationSpec, EditBackdropKind,
    OcrTextBlock, PdfRect, PrintOptions, PrintScaleMode, SafetyPolicy, SearchOptions,
    StampPlacement, TableLineSegments, TextEditCommit,
};
use zunpdf_render_pdfium::print::prepare_print_frames;
use zunpdf_render_pdfium::render::{
    open_document_path, pdf_rect_to_px_rect, px_rect_to_pdf_rect, render_page_rgba,
    rendered_page_transform,
};
use zunpdf_render_pdfium::{
    PdfiumActor, bind_pdfium, embed_invisible_text_layer, extract_page_ruling_lines,
    extract_page_text_spans, place_stamp_or_signature, read_staging_wal, remove_staging_wal,
    staging_wal_path,
};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zunpdf_v060_{tag}_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn add_stroke_line<'a>(
    doc: &PdfDocument<'a>,
    page: &mut PdfPage<'a>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
) {
    let path = PdfPagePathObject::new(
        doc,
        PdfPoints::new(x0),
        PdfPoints::new(y0),
        Some(PdfColor::BLACK),
        Some(PdfPoints::new(1.0)),
        None,
    )
    .expect("new path");
    let mut path = path;
    path.line_to(PdfPoints::new(x1), PdfPoints::new(y1))
        .expect("line_to");
    page.objects_mut().add_path_object(path).expect("add line");
}

fn build_table_pdf_with_xobject(pdfium: &Pdfium, out: &Path) {
    let mut form_src = pdfium.create_new_pdf().expect("create form src");
    {
        let mut fp = form_src
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::a4())
            .expect("form page");
        // Thin filled horizontal rule (<= 4pt tall) in local coordinates
        let h_bar = PdfPagePathObject::new_rect(
            &form_src,
            pdfium_render::prelude::PdfRect::new_from_values(0.0, 0.0, 2.0, 200.0),
            None,
            None,
            Some(PdfColor::BLACK),
        )
        .expect("h_bar");
        fp.objects_mut().add_path_object(h_bar).expect("add h_bar");
        fp.regenerate_content().expect("regen form");
    }

    let fp0 = form_src.pages().get(0).expect("fp");
    let mut doc = pdfium.create_new_pdf().expect("create table pdf");
    let font = doc.fonts_mut().helvetica();
    // Copy thin filled bar inside an XObjectForm translated to (60, 600)
    let mut form_obj = fp0
        .objects()
        .copy_into_x_object_form_object(&mut doc)
        .expect("copy into form");
    form_obj
        .translate(PdfPoints::new(60.0), PdfPoints::new(600.0))
        .expect("translate form");
    {
        let mut page = doc
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::a4())
            .expect("page 0");
        // Outer table box: x=[60..360], y=[640..720], middle vertical wall at x=180
        add_stroke_line(&doc, &mut page, 60.0, 720.0, 360.0, 720.0);
        add_stroke_line(&doc, &mut page, 60.0, 680.0, 360.0, 680.0);
        add_stroke_line(&doc, &mut page, 60.0, 640.0, 360.0, 640.0);
        add_stroke_line(&doc, &mut page, 60.0, 640.0, 60.0, 720.0);
        add_stroke_line(&doc, &mut page, 180.0, 640.0, 180.0, 720.0);
        add_stroke_line(&doc, &mut page, 360.0, 640.0, 360.0, 720.0);
        page.objects_mut()
            .add_object(form_obj)
            .expect("add form_obj");

        // Adjacent cell text on same baseline separated only by vertical wall x=180
        let mut c1 = PdfPageTextObject::new(&doc, "ColA", font, PdfPoints::new(11.0)).expect("c1");
        c1.translate(PdfPoints::new(150.0), PdfPoints::new(695.0))
            .expect("t1");
        page.objects_mut().add_text_object(c1).expect("add c1");

        let mut c2 = PdfPageTextObject::new(&doc, "ColB", font, PdfPoints::new(11.0)).expect("c2");
        c2.translate(PdfPoints::new(186.0), PdfPoints::new(695.0))
            .expect("t2");
        page.objects_mut().add_text_object(c2).expect("add c2");

        // Cell for non-spill edit test in row 2 col 0
        let mut cell_edit =
            PdfPageTextObject::new(&doc, "Short", font, PdfPoints::new(11.0)).expect("ce");
        cell_edit
            .translate(PdfPoints::new(70.0), PdfPoints::new(655.0))
            .expect("te");
        page.objects_mut()
            .add_text_object(cell_edit)
            .expect("add cell_edit");

        page.regenerate_content().expect("regen");
    }
    doc.save_to_file(out).expect("save table pdf");
}

fn build_scan_pdf(pdfium: &Pdfium, out: &Path, bg: [u8; 3]) {
    let mut img = RgbaImage::from_pixel(600, 800, Rgba([bg[0], bg[1], bg[2], 255]));
    // Paint two dark simulated text bands and an untouched marker patch at bottom-right
    for y in 110..132 {
        for x in 60..240 {
            img.put_pixel(x, y, Rgba([20, 22, 26, 255]));
        }
    }
    for y in 210..232 {
        for x in 60..240 {
            img.put_pixel(x, y, Rgba([20, 22, 26, 255]));
        }
    }
    // High-frequency untouched checkerboard marker in corner (450..490, 680..720)
    for y in 680..720 {
        for x in 450..490 {
            let c = if (x + y) % 2 == 0 { 40 } else { 220 };
            img.put_pixel(x, y, Rgba([c, c, c, 255]));
        }
    }
    let mut doc = pdfium.create_new_pdf().expect("create scan pdf");
    {
        let mut page = doc
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::Custom(
                PdfPoints::new(600.0),
                PdfPoints::new(800.0),
            ))
            .expect("page 0");
        let img_obj = PdfPageImageObject::new_with_size(
            &doc,
            &DynamicImage::ImageRgba8(img),
            PdfPoints::new(600.0),
            PdfPoints::new(800.0),
        )
        .expect("img obj");
        page.objects_mut()
            .add_image_object(img_obj)
            .expect("add img");
        page.regenerate_content().expect("regen");
    }
    doc.save_to_file(out).expect("save scan pdf");
}

#[test]
fn vector_rules_span_break_optical_clamp_and_row8_non_spill() {
    let _guard = PDFIUM_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = temp_dir("rules_spill");
    let pdf_path = dir.join("table.pdf");
    {
        let Ok(pdfium) = bind_pdfium() else {
            return;
        };
        build_table_pdf_with_xobject(&pdfium, &pdf_path);

        let doc = open_document_path(&pdfium, &pdf_path, None).expect("open table");
        let page = doc.pages().get(0).expect("p0");
        let rules = extract_page_ruling_lines(&page);
        assert!(
            rules.horizontal.len() >= 4,
            "expected >= 4 horizontal rules (including XObjectForm filled bar), got {}",
            rules.horizontal.len()
        );
        assert!(
            rules.vertical.len() >= 3,
            "expected >= 3 vertical rules, got {}",
            rules.vertical.len()
        );

        let spans = extract_page_text_spans(&page, None).expect("extract spans");
        let col_a = spans.iter().find(|s| s.text == "ColA").expect("ColA span");
        let col_b = spans.iter().find(|s| s.text == "ColB").expect("ColB span");
        assert!(col_a.rect.right <= 180.5);
        assert!(col_b.rect.left >= 179.5);
        assert_eq!(col_a.table_id, Some(0));
        assert_eq!(col_a.cell_col, Some(0));
        assert_eq!(col_b.cell_col, Some(1));
        assert!(col_a.rect.height() <= col_a.font_size_pt * 1.25);
    }

    // Edit "Short" with very long text and even an oversized caller `max_right_pt = 500.0`:
    // ruling wall at x=180.0 must clamp wrap width so text never bleeds into Col 1!
    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("spawn actor");
    let opened = actor.open_path(pdf_path.clone(), None).expect("open");
    let blocks = actor
        .inspect_editable_blocks(opened.doc_id, 0)
        .expect("inspect blocks");
    let target = blocks
        .iter()
        .find(|b| b.text.contains("Short"))
        .expect("find Short");
    assert!(
        target.max_right_pt < 180.0,
        "inspect_editable_blocks max_right_pt {} must stop before wall x=180",
        target.max_right_pt
    );

    let mut commit = TextEditCommit {
        page_index: 0,
        orig_rect: target.rect,
        max_right_pt: 500.0, // Intentionally loose to verify engine-side wall clamp
        max_bottom_pt: target.max_bottom_pt,
        new_text: "Cộng hòa xã hội chủ nghĩa Việt Nam độc lập tự do hạnh phúc".to_string(),
        font_family: Some(target.font_family.clone()),
        font_size_pt: target.font_size_pt,
        is_bold: target.is_bold,
        is_italic: target.is_italic,
        is_serif: target.is_serif,
        is_monospace: target.is_monospace,
        text_color_rgb: target.text_color_rgb,
        angle_deg: target.angle_deg,
        preserve_sampled_ink: false,
        text_align: None,
        backdrop: target.backdrop,
        source_object_indices: target.source_object_indices.clone(),
    };
    commit.max_right_pt = 500.0;
    let _ = actor
        .apply_inline_text_edit(opened.doc_id, commit)
        .expect("apply edit");
    let updated_spans = actor
        .extract_text_spans(opened.doc_id, 0, None)
        .expect("updated spans");
    for s in &updated_spans {
        if s.text.contains("Cộng") || s.text.contains("hòa") || s.text.contains("Việt") {
            assert!(
                s.rect.right <= 180.0,
                "edited cell text '{}' spilled past x=180 wall (right={})",
                s.text,
                s.rect.right
            );
        }
    }
    let _ = actor.close_doc(opened.doc_id);
    let _ = std::fs::remove_dir_all(&dir);
}

fn sample_table_lines() -> TableLineSegments {
    TableLineSegments {
        horizontal: vec![
            PdfRect::new(50.0, 720.0, 500.0, 721.0),
            PdfRect::new(50.0, 650.0, 500.0, 651.0),
            PdfRect::new(50.0, 580.0, 500.0, 581.0),
        ],
        vertical: vec![
            PdfRect::new(50.0, 580.0, 51.0, 721.0),
            PdfRect::new(250.0, 580.0, 251.0, 721.0),
            PdfRect::new(500.0, 580.0, 501.0, 721.0),
        ],
    }
}

fn sample_live_ocr_blocks() -> Vec<OcrTextBlock> {
    vec![
        OcrTextBlock {
            text: "Hóa đơn giá trị gia tăng".to_string(),
            bbox_pt: [60.0, 670.0, 230.0, 692.0],
            confidence: 0.97,
            angle_deg: 0.0,
            tight_bbox_pt: Some([60.0, 672.0, 228.0, 690.0]),
            word_boxes_pt: Vec::new(),
        },
        OcrTextBlock {
            text: "Số tiền 15.000.000 VND".to_string(),
            bbox_pt: [265.0, 670.0, 440.0, 692.0],
            confidence: 0.96,
            angle_deg: 0.0,
            tight_bbox_pt: Some([265.0, 672.0, 438.0, 690.0]),
            word_boxes_pt: Vec::new(),
        },
    ]
}

#[test]
fn live_doc_entry_ocr_blocks_search_spans_wal_and_save_tr3_sync() {
    let _guard = PDFIUM_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = temp_dir("live_ocr");
    let scan_path = dir.join("scan.pdf");
    let saved_path = dir.join("scan_saved.pdf");
    {
        let Ok(pdfium) = bind_pdfium() else {
            return;
        };
        build_scan_pdf(&pdfium, &scan_path, [248, 245, 238]);
    }

    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("actor");
    let opened = actor.open_path(scan_path.clone(), None).expect("open");
    assert_eq!(
        actor.extract_text(opened.doc_id, 0).expect("empty").trim(),
        ""
    );

    actor
        .set_page_ocr_blocks(
            opened.doc_id,
            0,
            sample_live_ocr_blocks(),
            Some(sample_table_lines()),
            None,
        )
        .expect("set ocr blocks");
    assert!(
        !actor
            .mutation_status(opened.doc_id)
            .expect("status")
            .is_dirty,
        "background OCR must not set is_dirty=true"
    );
    assert_eq!(
        actor
            .get_page_ocr_blocks(opened.doc_id, 0)
            .expect("get")
            .len(),
        2
    );

    let spans = actor
        .extract_text_spans(opened.doc_id, 0, None)
        .expect("spans");
    assert_eq!(spans.len(), 2);
    assert_eq!(spans[0].table_id, Some(0));
    assert_eq!(spans[0].cell_col, Some(0));
    assert_eq!(spans[1].cell_col, Some(1));

    let resp = actor
        .search_document_v2(
            opened.doc_id,
            "gia tang".to_string(),
            SearchOptions {
                match_case: false,
                match_diacritics: false,
                max_matches: 10,
            },
        )
        .expect("live ocr search");
    assert_eq!(resp.matches.len(), 1);
    assert!(resp.matches[0].snippet.contains("giá trị gia tăng"));

    verify_wal_and_save_tr3(&actor, opened.doc_id, &scan_path, &saved_path);
    let _ = std::fs::remove_dir_all(&dir);
}

fn verify_wal_and_save_tr3(
    actor: &PdfiumActor,
    doc_id: zunpdf_core::DocumentId,
    scan_path: &Path,
    saved_path: &Path,
) {
    let wal_path = actor.write_doc_staging_wal(doc_id).expect("wal write");
    assert_eq!(wal_path, staging_wal_path(scan_path));
    let wal_bytes = read_staging_wal(scan_path)
        .expect("wal read")
        .expect("some");
    assert!(wal_bytes.starts_with(b"%PDF"));

    let (live_bytes, _, _) = actor.current_doc_bytes(doc_id).expect("live bytes");
    assert!(live_bytes.starts_with(b"%PDF"));
    remove_staging_wal(scan_path).expect("wal remove");
    assert!(read_staging_wal(scan_path).expect("wal gone").is_none());

    let save_status = actor
        .save_document(doc_id, Some(saved_path.to_path_buf()))
        .expect("save");
    assert!(!save_status.is_dirty);
    let _ = actor.close_doc(doc_id);

    let reopened = actor
        .open_path(saved_path.to_path_buf(), None)
        .expect("reopen saved");
    let extracted = actor
        .extract_text(reopened.doc_id, 0)
        .expect("extracted tr3");
    assert!(
        extracted.contains("Hóa đơn"),
        "saved Tr3 missing: {extracted}"
    );
    assert!(
        extracted.contains("15.000.000"),
        "saved Tr3 missing: {extracted}"
    );
    let _ = actor.close_doc(reopened.doc_id);
}

#[test]
fn annotations_crud_roundtrip() {
    let _guard = PDFIUM_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = temp_dir("annot_crud");
    let pdf_path = dir.join("base.pdf");
    {
        let Ok(pdfium) = bind_pdfium() else {
            return;
        };
        let mut doc = pdfium.create_new_pdf().expect("create");
        let _ = doc
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::a4())
            .expect("p0");
        doc.save_to_file(&pdf_path).expect("save");
    }

    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("actor");
    let opened = actor.open_path(pdf_path, None).expect("open");

    let (st, _) = actor
        .mutate_annotation(
            opened.doc_id,
            AnnotationMutationRequest {
                action: AnnotationAction::Add,
                page_index: 0,
                annotation_id: None,
                spec: Some(AnnotationSpec {
                    page_index: 0,
                    kind: AnnotationKind::Highlight,
                    rect: [72.0, 700.0, 240.0, 720.0],
                    color_rgb: [250, 204, 21],
                    opacity: 0.5,
                    contents: "Highlight 1".to_string(),
                    author: "Tester".to_string(),
                }),
            },
        )
        .expect("add highlight");
    assert!(st.is_dirty);

    let _ = actor
        .mutate_annotation(
            opened.doc_id,
            AnnotationMutationRequest {
                action: AnnotationAction::Add,
                page_index: 0,
                annotation_id: None,
                spec: Some(AnnotationSpec {
                    page_index: 0,
                    kind: AnnotationKind::FreeText,
                    rect: [72.0, 600.0, 260.0, 650.0],
                    color_rgb: [15, 118, 110],
                    opacity: 1.0,
                    contents: "Ghi chú ban đầu".to_string(),
                    author: "Pháp chế".to_string(),
                }),
            },
        )
        .expect("add freetext");

    let list1 = actor
        .list_page_annotations(opened.doc_id, 0)
        .expect("list1");
    assert_eq!(list1.len(), 2);
    verify_annotation_update_and_delete(
        &actor,
        opened.doc_id,
        list1[0].id.clone(),
        list1[1].id.clone(),
    );
    let _ = actor.close_doc(opened.doc_id);
    let _ = std::fs::remove_dir_all(&dir);
}

fn verify_annotation_update_and_delete(
    actor: &PdfiumActor,
    doc_id: zunpdf_core::DocumentId,
    hl_id: String,
    ft_id: String,
) {
    let _ = actor
        .mutate_annotation(
            doc_id,
            AnnotationMutationRequest {
                action: AnnotationAction::Update,
                page_index: 0,
                annotation_id: Some(ft_id),
                spec: Some(AnnotationSpec {
                    page_index: 0,
                    kind: AnnotationKind::FreeText,
                    rect: [100.0, 560.0, 320.0, 620.0],
                    color_rgb: [220, 38, 38],
                    opacity: 1.0,
                    contents: "Ghi chú đã sửa".to_string(),
                    author: "Giám đốc".to_string(),
                }),
            },
        )
        .expect("update freetext");

    let list2 = actor.list_page_annotations(doc_id, 0).expect("list2");
    assert_eq!(list2.len(), 2);
    assert_eq!(list2[1].contents, "Ghi chú đã sửa");
    assert_eq!(list2[1].color_rgb, [220, 38, 38]);
    assert!((list2[1].rect[0] - 100.0).abs() < 1.0);

    let _ = actor
        .mutate_annotation(
            doc_id,
            AnnotationMutationRequest {
                action: AnnotationAction::Delete,
                page_index: 0,
                annotation_id: Some(hl_id),
                spec: None,
            },
        )
        .expect("delete highlight");
    assert_eq!(
        actor.list_page_annotations(doc_id, 0).expect("list3").len(),
        1
    );
    let _ = actor.undo_document(doc_id).expect("undo delete");
    assert_eq!(
        actor.list_page_annotations(doc_id, 0).expect("list4").len(),
        2
    );
}

#[test]
fn rotated_90_stamp_lands_upright() {
    let _guard = PDFIUM_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = temp_dir("stamp_rot90");
    let Ok(pdfium) = bind_pdfium() else {
        return;
    };
    let rot_src = dir.join("rot90.pdf");
    let rot_out = dir.join("rot90_stamped.pdf");
    {
        let mut doc = pdfium.create_new_pdf().expect("create rot90");
        let mut p = doc
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::a4())
            .expect("p0");
        p.set_rotation(PdfPageRenderRotation::Degrees90);
        doc.save_to_file(&rot_src).expect("save rot90");
    }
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
    let mut stamp_png = Vec::new();
    DynamicImage::ImageRgba8(stamp)
        .write_to(
            &mut std::io::Cursor::new(&mut stamp_png),
            image::ImageFormat::Png,
        )
        .expect("encode stamp");

    let placement = StampPlacement {
        page_index: 0,
        rect: PdfRect::new(200.0, 300.0, 260.0, 420.0),
        remove_white_bg: false,
        white_threshold: 240,
        opacity: 1.0,
    };
    place_stamp_or_signature(
        &pdfium, &rot_src, None, &stamp_png, &placement, None, &rot_out,
    )
    .expect("stamp rot90");

    let verify_doc = open_document_path(&pdfium, &rot_out, None).expect("open stamped");
    let vp = verify_doc.pages().get(0).expect("vp");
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
        "top half of upright stamp on 90° page should be RED, got {:?}",
        &frame.pixels[top_off..top_off + 3]
    );
    assert!(
        frame.pixels[bot_off + 2] > 180 && frame.pixels[bot_off] < 60,
        "bottom half of upright stamp on 90° page should be BLUE, got {:?}",
        &frame.pixels[bot_off..bot_off + 3]
    );

    let _ = std::fs::remove_dir_all(&dir);
}

fn make_scan_edit_commit(b: &zunpdf_core::EditableTextBlock, new_text: &str) -> TextEditCommit {
    TextEditCommit {
        page_index: 0,
        orig_rect: b.rect,
        max_right_pt: b.max_right_pt,
        max_bottom_pt: b.max_bottom_pt,
        new_text: new_text.to_string(),
        font_family: Some(b.font_family.clone()),
        font_size_pt: b.font_size_pt,
        is_bold: b.is_bold,
        is_italic: b.is_italic,
        is_serif: b.is_serif,
        is_monospace: b.is_monospace,
        text_color_rgb: b.text_color_rgb,
        angle_deg: 0.0,
        preserve_sampled_ink: true,
        text_align: None,
        backdrop: EditBackdropKind::PreOcredScan,
        source_object_indices: b.source_object_indices.clone(),
    }
}

#[test]
fn base_scan_rasters_and_deskew_preserve_cache() {
    let _guard = PDFIUM_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = temp_dir("scan_deskew");
    let scan_pdf = dir.join("scan.pdf");
    let tr3_scan = dir.join("scan_tr3.pdf");
    {
        let Ok(pdfium) = bind_pdfium() else {
            return;
        };
        build_scan_pdf(&pdfium, &scan_pdf, [244, 240, 231]);
    }

    let mut ocr_map = HashMap::new();
    ocr_map.insert(
        0_u32,
        vec![
            OcrTextBlock {
                text: "CELL ONE".to_string(),
                bbox_pt: [60.0, 668.0, 240.0, 690.0],
                confidence: 0.99,
                angle_deg: 0.0,
                tight_bbox_pt: Some([60.0, 668.0, 240.0, 690.0]),
                word_boxes_pt: Vec::new(),
            },
            OcrTextBlock {
                text: "CELL TWO".to_string(),
                bbox_pt: [60.0, 568.0, 240.0, 590.0],
                confidence: 0.99,
                angle_deg: 0.0,
                tight_bbox_pt: Some([60.0, 568.0, 240.0, 590.0]),
                word_boxes_pt: Vec::new(),
            },
        ],
    );
    embed_invisible_text_layer(&scan_pdf, None, &ocr_map, &tr3_scan).expect("embed tr3");

    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("actor");
    let opened = actor.open_path(tr3_scan, None).expect("open tr3 scan");
    assert!(
        !actor
            .has_base_scan_raster(opened.doc_id, 0)
            .expect("no base yet")
    );

    let blocks = actor
        .inspect_editable_blocks(opened.doc_id, 0)
        .expect("blocks");
    assert_eq!(blocks.len(), 2);
    let b1 = blocks.iter().find(|b| b.text.contains("ONE")).expect("b1");
    let b2 = blocks.iter().find(|b| b.text.contains("TWO")).expect("b2");

    let _ = actor
        .apply_inline_text_edit(opened.doc_id, make_scan_edit_commit(b1, "SỬA Ô MỘT"))
        .expect("edit 1");
    assert!(
        actor
            .has_base_scan_raster(opened.doc_id, 0)
            .expect("base cached")
    );
    let _ = actor
        .apply_inline_text_edit(opened.doc_id, make_scan_edit_commit(b2, "SỬA Ô HAI"))
        .expect("edit 2");

    actor
        .set_page_ocr_blocks(opened.doc_id, 0, ocr_map[&0].clone(), None, None)
        .expect("seed ocr");
    let (dstatus, _) = actor
        .deskew_scanned_page(opened.doc_id, 0, Some(3.0))
        .expect("deskew");
    assert!(dstatus.is_dirty);
    assert!(
        actor
            .get_page_ocr_blocks(opened.doc_id, 0)
            .expect("cleared")
            .is_empty()
    );
    assert!(
        !actor
            .has_base_scan_raster(opened.doc_id, 0)
            .expect("base cleared")
    );
    let _ = actor.close_doc(opened.doc_id);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cropbox_transforms_and_print_actual_scale_do_not_clip() {
    let _guard = PDFIUM_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = temp_dir("crop_print");
    let Ok(pdfium) = bind_pdfium() else {
        return;
    };
    let crop_pdf = dir.join("cropped_letter.pdf");
    {
        let mut doc = pdfium.create_new_pdf().expect("create crop");
        let mut p = doc
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::Custom(
                PdfPoints::new(612.0),
                PdfPoints::new(792.0),
            ))
            .expect("letter");
        p.boundaries_mut()
            .set_crop(pdfium_render::prelude::PdfRect::new_from_values(
                100.0, 72.0, 600.0, 472.0,
            ))
            .expect("set crop");
        let rect_obj = PdfPagePathObject::new_rect(
            &doc,
            pdfium_render::prelude::PdfRect::new_from_values(200.0, 150.0, 260.0, 250.0),
            None,
            None,
            Some(PdfColor::BLACK),
        )
        .expect("black rect");
        p.objects_mut().add_path_object(rect_obj).expect("add rect");
        p.regenerate_content().expect("regen");
        doc.save_to_file(&crop_pdf).expect("save crop");
    }

    let cdoc = open_document_path(&pdfium, &crop_pdf, None).expect("open crop");
    let cp = cdoc.pages().get(0).expect("cp");
    let cframe = render_page_rgba(&cp, 144.0, &SafetyPolicy::default()).expect("render crop");
    let tx = rendered_page_transform(&cp, cframe.width, cframe.height, 144.0);
    let target_pdf = PdfRect::new(150.0, 200.0, 250.0, 260.0);
    let px_rect = pdf_rect_to_px_rect(tx, target_pdf);
    let roundtrip = px_rect_to_pdf_rect(tx, px_rect);
    assert!((roundtrip.left - target_pdf.left).abs() < 0.5);
    assert!((roundtrip.top - target_pdf.top).abs() < 0.5);

    let cx = f32::midpoint(px_rect.left, px_rect.right).round() as u32;
    let cy = f32::midpoint(px_rect.top, px_rect.bottom).round() as u32;
    let off = ((cy * cframe.width + cx) * 4) as usize;
    assert!(
        cframe.pixels[off] < 20,
        "expected black rect at mapped CropBox center"
    );

    let letter_pdf = dir.join("letter.pdf");
    {
        let mut doc = pdfium.create_new_pdf().expect("create letter");
        let _ = doc
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::Custom(
                PdfPoints::new(612.0),
                PdfPoints::new(792.0),
            ))
            .expect("letter");
        doc.save_to_file(&letter_pdf).expect("save letter");
    }
    let ldoc = open_document_path(&pdfium, &letter_pdf, None).expect("open letter");
    let frames = prepare_print_frames(
        &ldoc,
        &PrintOptions {
            scale: PrintScaleMode::Actual,
            auto_rotate: false,
            ..Default::default()
        },
        72.0,
        &SafetyPolicy::default(),
    )
    .expect("print actual");
    assert_eq!(frames.len(), 1);
    assert!(
        frames[0].width >= 612,
        "Letter 612pt must not clip horizontally: {}",
        frames[0].width
    );
    assert!(
        frames[0].height >= 842,
        "Sheet height must preserve A4/Letter: {}",
        frames[0].height
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn undo_redo_preserves_live_ocr_blocks_table_lines_and_orientation() {
    let _guard = PDFIUM_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = temp_dir("undo_ocr");
    let scan_pdf = dir.join("scan_undo.pdf");
    {
        let Ok(pdfium) = bind_pdfium() else {
            return;
        };
        build_scan_pdf(&pdfium, &scan_pdf, [250, 248, 240]);
    }
    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("actor");
    let opened = actor.open_path(scan_pdf.clone(), None).expect("open");
    let ocr_blocks = vec![OcrTextBlock {
        text: "Báo cáo tài chính".to_string(),
        bbox_pt: [60.0, 668.0, 240.0, 690.0],
        confidence: 0.99,
        angle_deg: 1.5,
        tight_bbox_pt: Some([60.0, 668.0, 240.0, 690.0]),
        word_boxes_pt: Vec::new(),
    }];
    let lines = TableLineSegments {
        horizontal: vec![PdfRect::new(50.0, 660.0, 300.0, 661.0)],
        vertical: Vec::new(),
    };
    let hint = zunpdf_core::PageOrientationHint {
        page_index: 0,
        suggested_rotate_deg: 0,
        confidence: 0.95,
        skew_deg: 1.5,
    };
    actor
        .set_page_ocr_blocks(opened.doc_id, 0, ocr_blocks, Some(lines), Some(hint))
        .expect("seed ocr");
    let plain = actor.current_doc_bytes(opened.doc_id).expect("bytes").0;
    let (staged, _) = actor
        .stage_bytes_mutation(opened.doc_id, plain)
        .expect("stage bytes");
    assert!(staged.can_undo);
    assert!(
        actor
            .get_page_ocr_blocks(opened.doc_id, 0)
            .expect("cleared after stage")
            .is_empty()
    );
    let (undone, _) = actor.undo_document(opened.doc_id).expect("undo");
    assert!(undone.can_redo);
    let restored = actor
        .get_page_ocr_blocks(opened.doc_id, 0)
        .expect("restored ocr");
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].text, "Báo cáo tài chính");
    assert!((restored[0].angle_deg - 1.5).abs() < 0.01);
    let (structured, restored_lines) = actor
        .extract_structured_page(opened.doc_id, 0)
        .expect("structured");
    assert!(structured.iter().any(|s| s.text.contains("Báo cáo")));
    assert_eq!(restored_lines.horizontal.len(), 1);
    let _ = actor.redo_document(opened.doc_id).expect("redo");
    assert!(
        actor
            .get_page_ocr_blocks(opened.doc_id, 0)
            .expect("empty after redo")
            .is_empty()
    );
    let _ = actor.close_doc(opened.doc_id);
    let _ = std::fs::remove_dir_all(&dir);
}

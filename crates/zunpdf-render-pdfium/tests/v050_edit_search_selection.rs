//! Integration tests for Wave 1–2 Unicode search, link extraction, vector & scan inline edits,
//! 64 MiB bounded undo/redo, and lock-safe atomic overwrite on Windows.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ExtendedColorType, Rgba, RgbaImage};
use pdfium_render::prelude::*;
use zunpdf_core::{
    EditBackdropKind, EditableTextBlock, PdfRect, ProtectOptions, RenderPriority, SafetyPolicy,
    SearchOptions, TextEditCommit,
};
use zunpdf_render_pdfium::{
    FontMatchSpec, MAX_UNDO_REDO_BYTES, PdfiumActor, bind_pdfium, composite_optical_glyphs,
    estimate_raster_text_style, inpaint_paper_patch, load_matched_vietnamese_font,
    pdf_rect_to_image_px_box, save_frame_png,
};

fn workspace_sample(rel: &str) -> Option<PathBuf> {
    let mut cur = std::env::current_dir().ok()?;
    loop {
        let candidate = cur.join("samples").join(rel);
        if candidate.is_file() {
            return Some(candidate);
        }
        if !cur.pop() {
            return None;
        }
    }
}

fn scratch_proof_path(name: &str) -> Option<PathBuf> {
    let dir = std::env::var_os("ZUNPDF_PROOF_DIR").map(PathBuf::from)?;
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join(name))
}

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

fn build_sample_vector_pdf(pdf_path: &Path) {
    let pdfium = bind_pdfium().expect("bind pdfium");
    let mut doc = pdfium.create_new_pdf().expect("create pdf");
    let font = load_matched_vietnamese_font(
        &mut doc,
        &FontMatchSpec {
            family: Some("Segoe UI"),
            ..Default::default()
        },
    );
    let mut page = doc
        .pages_mut()
        .create_page_at_start(PdfPagePaperSize::a4())
        .expect("page");
    let mut target = page
        .objects_mut()
        .create_text_object(
            PdfPoints::new(60.0),
            PdfPoints::new(700.0),
            "Old Street Address",
            font,
            PdfPoints::new(14.0),
        )
        .expect("target");
    if let Some(t) = target.as_text_object_mut() {
        let _ = t.set_fill_color(PdfColor::new(20, 30, 50, 255));
    }
    let _ = page
        .objects_mut()
        .create_text_object(
            PdfPoints::new(340.0),
            PdfPoints::new(700.0),
            "Right Column Neighbor",
            font,
            PdfPoints::new(14.0),
        )
        .expect("neighbor");
    page.regenerate_content().expect("regen");
    doc.save_to_file(pdf_path).expect("save src");
}

fn build_sample_scan_pdf(scan_pdf: &Path, target_rect: PdfRect, orig_text: &str) {
    let pdfium = bind_pdfium().expect("bind pdfium");
    let (page_w, page_h) = (595.0_f32, 842.0_f32);
    let (img_w, img_h) = (1240_u32, 1754_u32);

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
            let grain = (((x / 2).wrapping_mul(31) ^ (y / 2).wrapping_mul(17)) % 7) as i16 - 3;
            let base_r = f32::from((244 + grain).clamp(0, 255));
            let base_g = f32::from((240 + grain).clamp(0, 255));
            let base_b = f32::from((231 + grain).clamp(0, 255));
            let r = (base_r * (1.0 - ink_strength) + 28.0 * ink_strength).round() as u8;
            let g = (base_g * (1.0 - ink_strength) + 28.0 * ink_strength).round() as u8;
            let b = (base_b * (1.0 - ink_strength) + 32.0 * ink_strength).round() as u8;
            scan_rgba.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }

    let scan_rgb = DynamicImage::ImageRgba8(scan_rgba).to_rgb8();
    let mut jpeg_buf = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg_buf, 90)
        .encode(scan_rgb.as_raw(), img_w, img_h, ExtendedColorType::Rgb8)
        .expect("encode scan jpeg");

    let mut doc = pdfium.create_new_pdf().expect("scan doc");
    let tr3_font = load_matched_vietnamese_font(
        &mut doc,
        &FontMatchSpec {
            family: Some("Verdana"),
            ..Default::default()
        },
    );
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
fn wave1_spans_table_tsv_unicode_search_v2_and_links_work() {
    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("spawn actor");

    if let Some(vi) = workspace_sample("06-multilingual-fonts-and-scripts/vietnamese-lshort-vi.pdf")
    {
        let doc = actor.open_path(vi, None).expect("open lshort-vi");
        let spans = actor
            .extract_text_spans(doc.doc_id, 4, None)
            .expect("spans p5");
        assert_ne!(spans.len(), 0);
        for s in &spans {
            assert_eq!(s.text.chars().count(), s.char_boxes.len());
        }

        let resp_nfd = actor
            .search_document_v2(
                doc.doc_id,
                "L\u{01A1}\u{0300}i m\u{01A1}\u{0309}".to_string(),
                SearchOptions {
                    match_case: false,
                    match_diacritics: true,
                    max_matches: 20,
                },
            )
            .expect("search nfd");
        assert_ne!(resp_nfd.matches.len(), 0);
        assert!(resp_nfd.matches[0].snippet.contains("Lời"));

        let resp_plain = actor
            .search_document_v2(
                doc.doc_id,
                "loi mo dau".to_string(),
                SearchOptions {
                    match_case: false,
                    match_diacritics: false,
                    max_matches: 20,
                },
            )
            .expect("search plain");
        assert_ne!(resp_plain.matches.len(), 0);

        let mut links = Vec::new();
        for p in 0..doc.page_count.min(16) {
            if let Ok(page_links) = actor.extract_page_links(doc.doc_id, p) {
                links.extend(page_links);
            }
        }
        assert_ne!(links.len(), 0, "expected TOC/URI links");
        let _ = actor.close_doc(doc.doc_id);
    }

    if let Some(tbl) = workspace_sample("04-tables-invoices-and-structured/chinese-tables.pdf") {
        let doc = actor.open_path(tbl, None).expect("open chinese-tables");
        let full_spans = actor
            .extract_text_spans(doc.doc_id, 0, None)
            .expect("table spans");
        let filter_rect = full_spans[0].rect;
        let filtered_tsv = actor
            .extract_table_tsv(doc.doc_id, 0, Some(filter_rect))
            .expect("filtered tsv");
        assert_ne!(filtered_tsv.trim(), "");
        let _ = actor.close_doc(doc.doc_id);
    }
}

fn assert_baseline_aligned(
    actor: &PdfiumActor,
    doc_id: zunpdf_core::DocumentId,
    needle_a: &str,
    needle_b: &str,
    max_delta: f32,
) {
    let (edited_bytes, _, _) = actor.current_doc_bytes(doc_id).expect("doc bytes");
    let pdfium = bind_pdfium().expect("bind pdfium");
    let mem_doc = pdfium
        .load_pdf_from_byte_slice(&edited_bytes, None)
        .expect("load mem");
    let pg0 = mem_doc.pages().get(0).expect("pg0");
    let baseline_of = |needle: &str| -> f32 {
        (0..pg0.objects().len())
            .filter_map(|i| pg0.objects().get(i).ok())
            .find_map(|o| {
                let t = o.as_text_object()?;
                t.text()
                    .contains(needle)
                    .then(|| t.matrix().ok().map(|m| m.f()))
                    .flatten()
            })
            .expect("find text baseline")
    };
    let delta = (baseline_of(needle_a) - baseline_of(needle_b)).abs();
    assert!(delta <= max_delta, "baseline delta {delta} > {max_delta}pt");
}

#[test]
fn vector_inline_edit_vietnamese_undo_redo_and_atomic_save_round_trip() {
    let dir = std::env::temp_dir().join(format!("zunpdf_v050_vec_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    let pdf_path = dir.join("vector_edit.pdf");
    build_sample_vector_pdf(&pdf_path);

    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("spawn actor");
    let opened = actor.open_path(pdf_path.clone(), None).expect("open vec");
    let blocks = actor
        .inspect_editable_blocks(opened.doc_id, 0)
        .expect("inspect blocks");
    let target_blk = blocks
        .iter()
        .find(|b| b.text.contains("Old Street"))
        .expect("find target block")
        .clone();
    assert_eq!(target_blk.backdrop, EditBackdropKind::VectorDigital);
    assert!(target_blk.max_right_pt < 340.0);

    let new_vn = "Đường Bùi Công Trừng, Xã Đông Thạnh";
    let (status, _) = actor
        .apply_inline_text_edit(opened.doc_id, commit_from_block(&target_blk, new_vn))
        .expect("apply vector edit");
    assert!(status.is_dirty && status.can_undo && !status.can_redo);
    assert_ne!(
        actor
            .search_document_v2(opened.doc_id, "Đông Thạnh".into(), SearchOptions::default())
            .expect("search new")
            .matches
            .len(),
        0
    );
    assert_eq!(
        actor
            .search_document_v2(
                opened.doc_id,
                "Old Street Address".into(),
                SearchOptions::default()
            )
            .expect("search old")
            .matches
            .len(),
        0
    );
    assert_baseline_aligned(&actor, opened.doc_id, "Đông Thạnh", "Neighbor", 0.8);

    if let Some(proof_path) = scratch_proof_path("v050_edit_digital_after.png") {
        let frame = actor
            .render_page(
                opened.doc_id,
                0,
                150.0,
                RenderPriority::VisibleViewport,
                None,
            )
            .expect("render 150 dpi");
        save_frame_png(&frame, &proof_path).expect("save digital proof png");
    }

    let (undo_status, _) = actor.undo_document(opened.doc_id).expect("undo");
    assert!(!undo_status.is_dirty && !undo_status.can_undo && undo_status.can_redo);
    assert_ne!(
        actor
            .search_document_v2(
                opened.doc_id,
                "Old Street Address".into(),
                SearchOptions::default()
            )
            .expect("search old after undo")
            .matches
            .len(),
        0
    );

    let (redo_status, _) = actor.redo_document(opened.doc_id).expect("redo");
    assert!(redo_status.is_dirty && redo_status.can_undo && !redo_status.can_redo);

    let save_status = actor.save_document(opened.doc_id, None).expect("save");
    assert!(!save_status.is_dirty);
    let _ = actor.close_doc(opened.doc_id);

    let reopened = actor.open_path(pdf_path, None).expect("reopen saved");
    let persisted = actor
        .search_document_v2(
            reopened.doc_id,
            "Đường Bùi Công Trừng".into(),
            SearchOptions::default(),
        )
        .expect("search persisted");
    assert_ne!(persisted.matches.len(), 0);
    let _ = actor.close_doc(reopened.doc_id);
    let _ = std::fs::remove_dir_all(&dir);
}

fn assert_warm_paper_and_glyphs(frame: &zunpdf_core::RgbaFrame, rect: PdfRect) {
    let (mut dark_glyph_px, mut paper_match_px) = (0_u32, 0_u32);
    let x_start = ((rect.left + 2.0) / 595.0 * frame.width as f32) as u32;
    let x_end = ((rect.right - 2.0) / 595.0 * frame.width as f32) as u32;
    let y_start = ((842.0 - rect.top - 2.0) / 842.0 * frame.height as f32) as u32;
    let y_end = ((842.0 - rect.bottom + 2.0) / 842.0 * frame.height as f32) as u32;
    for py in y_start.min(frame.height)..=y_end.min(frame.height.saturating_sub(1)) {
        for px in x_start.min(frame.width)..=x_end.min(frame.width.saturating_sub(1)) {
            let off = ((py as usize) * (frame.width as usize) + (px as usize)) * 4;
            let rgb = [
                frame.pixels[off],
                frame.pixels[off + 1],
                frame.pixels[off + 2],
            ];
            assert_ne!(rgb, [255, 255, 255], "healed paper must NEVER be #FFFFFF");
            let lum = (299 * u32::from(rgb[0]) + 587 * u32::from(rgb[1]) + 114 * u32::from(rgb[2]))
                / 1000;
            if lum < 140 {
                dark_glyph_px += 1;
            } else if (i16::from(rgb[0]) - 244).abs() <= 14
                && (i16::from(rgb[1]) - 240).abs() <= 14
                && (i16::from(rgb[2]) - 231).abs() <= 14
            {
                paper_match_px += 1;
            }
        }
    }
    assert!(
        dark_glyph_px >= 20,
        "expected rendered dark glyphs, got {dark_glyph_px}"
    );
    assert!(
        paper_match_px >= 100,
        "expected warm paper pixels, got {paper_match_px}"
    );
}

#[test]
fn scanned_jpeg_warm_paper_inpaint_preserves_grain_compact_size_and_tr3_sync() {
    let dir = std::env::temp_dir().join(format!("zunpdf_v050_scan_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    let scan_pdf = dir.join("scan_edit.pdf");
    let target_rect = PdfRect::new(72.0, 680.0, 320.0, 704.0);
    build_sample_scan_pdf(&scan_pdf, target_rect, "OLD SCAN TEXT 2024");

    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("spawn actor");
    let opened = actor.open_path(scan_pdf.clone(), None).expect("open scan");
    let blocks = actor
        .inspect_editable_blocks(opened.doc_id, 0)
        .expect("inspect scan");
    assert_eq!(blocks.len(), 1);
    let blk = &blocks[0];
    assert_eq!(blk.backdrop, EditBackdropKind::PreOcredScan);
    assert!((i16::from(blk.sampled_bg_rgb[0]) - 244).abs() <= 10);
    assert!((i16::from(blk.sampled_bg_rgb[1]) - 240).abs() <= 10);
    assert!((i16::from(blk.sampled_bg_rgb[2]) - 231).abs() <= 10);

    let replacement = "Đường Bùi Công Trừng, Xã Đông Thạnh";
    let (status, _) = actor
        .apply_inline_text_edit(opened.doc_id, commit_from_block(blk, replacement))
        .expect("apply scan edit");
    assert!(status.is_dirty);
    assert_ne!(
        actor
            .search_document_v2(opened.doc_id, "Đông Thạnh".into(), SearchOptions::default())
            .expect("search tr3")
            .matches
            .len(),
        0
    );
    assert_eq!(
        actor
            .search_document_v2(
                opened.doc_id,
                "OLD SCAN TEXT".into(),
                SearchOptions::default()
            )
            .expect("search old tr3")
            .matches
            .len(),
        0
    );

    actor.save_document(opened.doc_id, None).expect("save scan");
    let file_len = std::fs::metadata(&scan_pdf).expect("metadata").len();
    assert!(file_len < 500 * 1024, "expected < 500 KB, got {file_len}");

    let frame = actor
        .render_page(
            opened.doc_id,
            0,
            150.0,
            RenderPriority::VisibleViewport,
            None,
        )
        .expect("render scan after");
    if let Some(proof_path) = scratch_proof_path("v050_edit_scan_after.png") {
        save_frame_png(&frame, &proof_path).expect("save scan proof png");
    }
    assert_warm_paper_and_glyphs(&frame, blk.rect);

    let (cur_bytes, _, _) = actor.current_doc_bytes(opened.doc_id).expect("cur bytes");
    let (staged_status, _) = actor
        .stage_bytes_mutation(opened.doc_id, cur_bytes)
        .expect("stage bytes");
    assert!(staged_status.can_undo);
    actor
        .release_path_handles(scan_pdf)
        .expect("release handles");
    let status_saved2 = actor
        .save_document(opened.doc_id, None)
        .expect("save after release");
    assert!(!status_saved2.is_dirty);
    assert_eq!(MAX_UNDO_REDO_BYTES, 64 * 1024 * 1024);

    let _ = actor.close_doc(opened.doc_id);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn encrypted_user_password_and_owner_locked_pdfs_edit_and_preserve_encryption_on_save() {
    let dir = std::env::temp_dir().join(format!("zunpdf_v050_enc_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");

    let pdfium = bind_pdfium().expect("bind pdfium");
    let mut doc = pdfium.create_new_pdf().expect("new pdf");
    let font = load_matched_vietnamese_font(&mut doc, &FontMatchSpec::default());
    {
        let mut page = doc
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::a4())
            .expect("page");
        let _ = page
            .objects_mut()
            .create_text_object(
                PdfPoints::new(72.0),
                PdfPoints::new(720.0),
                "Encrypted Original",
                font,
                PdfPoints::new(14.0),
            )
            .expect("text");
        page.regenerate_content().expect("regen");
    }
    let plain_bytes = doc.save_to_bytes().expect("save plain");
    drop(doc);

    let user_pdf = dir.join("user_locked.pdf");
    let owner_pdf = dir.join("owner_locked.pdf");
    let user_enc = zunpdf_struct::encrypt_pdf_bytes_aes256(
        &plain_bytes,
        &ProtectOptions {
            user_password: "secret".into(),
            owner_password: "secret".into(),
            allow_print: true,
            allow_copy: true,
            allow_modify: true,
        },
    )
    .expect("encrypt user");
    std::fs::write(&user_pdf, user_enc).expect("write user");

    let owner_enc = zunpdf_struct::encrypt_pdf_bytes_aes256(
        &plain_bytes,
        &ProtectOptions {
            user_password: String::new(),
            owner_password: "owner_secret".into(),
            allow_print: true,
            allow_copy: true,
            allow_modify: false,
        },
    )
    .expect("encrypt owner");
    std::fs::write(&owner_pdf, owner_enc).expect("write owner");

    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("actor");
    for (path, pw) in [(&user_pdf, Some("secret".to_string())), (&owner_pdf, None)] {
        let opened = actor.open_path(path.clone(), pw.clone()).expect("open enc");
        let blocks = actor
            .inspect_editable_blocks(opened.doc_id, 0)
            .expect("blocks");
        assert_eq!(blocks.len(), 1);
        actor
            .apply_inline_text_edit(
                opened.doc_id,
                commit_from_block(&blocks[0], "Đã chỉnh sửa mật khẩu"),
            )
            .expect("edit encrypted");
        let saved = actor
            .save_document(opened.doc_id, None)
            .expect("save encrypted");
        assert!(!saved.is_dirty);
        let _ = actor.close_doc(opened.doc_id);

        let pw_slice: Vec<&str> = pw.as_deref().into_iter().collect();
        if !pw_slice.is_empty() {
            assert!(
                zunpdf_struct::inspect_structure(path, &[]).is_err(),
                "{path:?} must reject empty password after save"
            );
        }
        let info = zunpdf_struct::inspect_structure(path, &pw_slice).expect("inspect enc");
        assert!(
            info.encryption.is_encrypted,
            "{path:?} must remain encrypted"
        );
        let reopened = actor.open_path(path.clone(), pw).expect("reopen enc");
        let found = actor
            .search_document_v2(
                reopened.doc_id,
                "chỉnh sửa".into(),
                SearchOptions::default(),
            )
            .expect("search enc");
        assert_ne!(found.matches.len(), 0);
        let _ = actor.close_doc(reopened.doc_id);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn multicolumn_blocks_stale_indices_and_save_as_dirty_tracking() {
    let dir = std::env::temp_dir().join(format!("zunpdf_v050_multi_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    let (src_pdf, copy_pdf) = (dir.join("two_col.pdf"), dir.join("two_col_copy.pdf"));

    let pdfium = bind_pdfium().expect("bind pdfium");
    let mut doc = pdfium.create_new_pdf().expect("new pdf");
    let font = load_matched_vietnamese_font(&mut doc, &FontMatchSpec::default());
    {
        let mut page = doc
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::a4())
            .expect("page");
        let objs = page.objects_mut();
        for (x, y, txt) in [
            (60.0, 720.0, "Left line one"),
            (60.0, 704.0, "Left line two"),
            (320.0, 720.0, "Right line one"),
            (320.0, 704.0, "Right line two"),
        ] {
            let _ = objs
                .create_text_object(
                    PdfPoints::new(x),
                    PdfPoints::new(y),
                    txt,
                    font,
                    PdfPoints::new(12.0),
                )
                .expect("text");
        }
        page.regenerate_content().expect("regen");
    }
    doc.save_to_file(&src_pdf).expect("save src");
    drop(doc);

    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("actor");
    let opened = actor
        .open_path(src_pdf.clone(), None)
        .expect("open two_col");
    let blocks = actor
        .inspect_editable_blocks(opened.doc_id, 0)
        .expect("inspect two_col");
    assert_eq!(
        blocks.len(),
        2,
        "two columns must form 2 multi-line blocks, got {blocks:?}"
    );
    let left_blk = blocks
        .iter()
        .find(|b| b.text.contains("Left"))
        .expect("left blk");
    let right_blk = blocks
        .iter()
        .find(|b| b.text.contains("Right"))
        .expect("right blk");

    let mut left_commit = commit_from_block(
        left_blk,
        "Left wrapped line one two three four five six seven eight nine ten",
    );
    left_commit.max_right_pt = 175.0;
    actor
        .apply_inline_text_edit(opened.doc_id, left_commit)
        .expect("edit left");
    actor
        .apply_inline_text_edit(
            opened.doc_id,
            commit_from_block(right_blk, "Right updated clean"),
        )
        .expect("edit right");

    for old_txt in ["Right line one", "Right line two"] {
        assert_eq!(
            actor
                .search_document_v2(opened.doc_id, old_txt.into(), SearchOptions::default())
                .expect("old")
                .matches
                .len(),
            0,
            "stale index shift must remove {old_txt}"
        );
    }
    assert_ne!(
        actor
            .search_document_v2(
                opened.doc_id,
                "Right updated clean".into(),
                SearchOptions::default()
            )
            .expect("new")
            .matches
            .len(),
        0
    );

    let saved_copy = actor
        .save_document(opened.doc_id, Some(copy_pdf))
        .expect("save as");
    assert!(!saved_copy.is_dirty);
    let (undone, _) = actor.undo_document(opened.doc_id).expect("undo");
    assert!(undone.is_dirty);
    let (redone, _) = actor.redo_document(opened.doc_id).expect("redo");
    assert!(!redone.is_dirty);

    let _ = actor.close_doc(opened.doc_id);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scan_inpaint_degenerate_rotated_ctm_and_clamped_boxes_never_panic() {
    assert_eq!(
        pdf_rect_to_image_px_box(
            &PdfMatrix::new(0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            100,
            100,
            PdfRect::new(10.0, 10.0, 50.0, 50.0)
        ),
        None
    );
    let rot_box = pdf_rect_to_image_px_box(
        &PdfMatrix::new(0.0, 595.0, -842.0, 0.0, 842.0, 0.0),
        595,
        842,
        PdfRect::new(100.0, 100.0, 200.0, 200.0),
    );
    assert!(rot_box.is_some());
    let mut tiny = RgbaImage::from_pixel(16, 16, Rgba([244, 240, 231, 255]));
    let st = estimate_raster_text_style(&tiny, (10, 10, 5, 5));
    inpaint_paper_patch(&mut tiny, (8, 8, 40, 40), &st);
    composite_optical_glyphs(&mut tiny, (8, 8, 24, 24), &[200; 16 * 16], [20, 20, 20]);
}

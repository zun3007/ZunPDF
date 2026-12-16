//! Local on-demand OCR pipeline (`zunpdf-ocr`): scan detection, 4-way orientation,
//! deskew, sliding-window `1536x1536` tiling, `ort` ONNX recognition, and `Tr 3` embedding.

pub mod addon;
pub mod crop_metrics;
pub mod preprocess;
pub mod raster_lines;
pub mod reading_order;
pub mod runtime;

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use image::DynamicImage;
use zunpdf_core::{
    OcrDocumentReport, OcrOptions, OcrPageReport, OcrTextBlock, PageMetrics, PageRotation, PdfRect,
    PrintPageSubset, ZunError, ZunResult, parse_page_ranges,
};
use zunpdf_render_pdfium::{PdfiumActor, embed_invisible_text_layer};

pub use addon::{
    compute_file_sha256_hex, install_addon, install_addon_from_manifest,
    install_addon_with_progress, list_addon_statuses, resolve_addons_root,
    resolve_ort_library_path, validate_official_addon_url, verify_sha256_file,
};
pub use crop_metrics::{
    auto_invert_if_dark_border, compute_paper_p85_luma, compute_rec_crop_box,
    extract_tight_ink_and_word_boxes, find_best_word_gap_x, normalize_rec_crop_p90,
};
pub use preprocess::{
    TileWindow, build_page_orientation_hint, deskew_dynamic_deg, estimate_orientation_4way,
    estimate_skew_angle_deg, extract_probe_line_crops, generate_sliding_tiles,
    heuristic_is_upside_down, map_oriented_px_to_media_pt, merge_tile_boxes_nms,
    normalized_skew_angle_deg, order_blocks_reading_order, order_blocks_reading_order_calibrated,
    order_blocks_reading_order_for_rotation, page_needs_ocr, probe_0_vs_180_with_recognizer,
    rotate_dynamic_cw, rotate_gray_cw,
};
pub use raster_lines::{
    RasterLinePx, RasterLinesPx, clamp_unclipped_box_to_lines, extract_raster_lines,
    extract_raster_lines_from_dynamic, project_raster_lines_to_media_pt,
    project_raster_lines_to_upright_pt,
};
pub use runtime::{
    OcrModelMeta, OcrRuntimeSession, RecLineChunk, compute_det_target_size, ctc_greedy_decode,
    ctc_greedy_decode_with_options, ensure_ort_initialized, extract_boxes_from_prob_map,
    extract_raw_and_unclipped_boxes_from_prob_map, image_to_det_nchw_tensor_array, infer_tile_onnx,
    prepare_rec_chunks, stitch_ocr_chunks,
};

/// Detect which 0-based pages inside an already-opened PDF require OCR (`scan` or `garbled CMap`).
pub fn detect_scanned_pages_open_doc(
    actor: &PdfiumActor,
    doc_id: zunpdf_core::DocumentId,
) -> ZunResult<Vec<u32>> {
    let all_metrics = actor.all_page_metrics(doc_id)?;
    let mut needing = Vec::new();
    for meta in &all_metrics {
        let has_live_ocr = actor
            .get_page_ocr_blocks(doc_id, meta.page_index)
            .is_ok_and(|blocks| !blocks.is_empty());
        if has_live_ocr {
            continue;
        }
        let text = actor
            .extract_text(doc_id, meta.page_index)
            .unwrap_or_default();
        if page_needs_ocr(meta, &text) {
            needing.push(meta.page_index);
        }
    }
    Ok(needing)
}

/// Detect which 0-based pages inside a PDF require OCR (`scan` or `garbled CMap`).
pub fn detect_scanned_pages(
    actor: &PdfiumActor,
    input_path: &Path,
    password: Option<&str>,
) -> ZunResult<Vec<u32>> {
    let opened = actor.open_path(input_path.to_path_buf(), password.map(str::to_string))?;
    let doc_id = opened.doc_id;
    let result = detect_scanned_pages_open_doc(actor, doc_id);
    let _ = actor.close_doc(doc_id);
    result
}

fn ocr_target_box(meta: &PageMetrics) -> PdfRect {
    meta.media_box
        .intersect(meta.crop_box)
        .unwrap_or(meta.media_box)
}

fn effective_ocr_rot(rot_deg: u16, native_rot: PageRotation) -> u16 {
    ((i32::from(rot_deg) + native_rot.as_degrees()).rem_euclid(360)) as u16
}

fn prepare_oriented_page(
    dyn_img: &DynamicImage,
    options: &OcrOptions,
    ocr_session: &mut Option<OcrRuntimeSession>,
) -> ZunResult<(DynamicImage, u16, f32, f32)> {
    let gray = dyn_img.to_luma8();
    let rot_4way = if options.auto_rotate {
        estimate_orientation_4way(&gray)
    } else {
        0
    };
    let mut oriented_img = rotate_dynamic_cw(dyn_img, rot_4way);

    if ocr_session.is_none() {
        *ocr_session = Some(OcrRuntimeSession::load()?);
    }

    let (flip_180, orient_conf) = if options.auto_rotate {
        if let Some(sess) = ocr_session.as_mut() {
            probe_0_vs_180_with_recognizer(&oriented_img, |crop| sess.recognize_line(crop))?
        } else {
            heuristic_is_upside_down(&oriented_img.to_luma8())
        }
    } else {
        (false, 1.0)
    };
    let rot_deg = if flip_180 {
        (rot_4way + 180) % 360
    } else {
        rot_4way
    };
    if flip_180 {
        oriented_img = oriented_img.rotate180();
    }

    let oriented_gray = oriented_img.to_luma8();
    let skew_deg = if options.deskew {
        estimate_skew_angle_deg(&oriented_gray)
    } else {
        0.0
    };
    let ready_img = if options.deskew {
        deskew_dynamic_deg(&oriented_img, skew_deg)
    } else {
        oriented_img
    };
    Ok((ready_img, rot_deg, skew_deg, orient_conf))
}

/// Run OCR on a single already-opened page, returning `(report, blocks, was_tiled)` or `None` if skipped.
pub fn run_ocr_open_page(
    actor: &PdfiumActor,
    doc_id: zunpdf_core::DocumentId,
    page_idx: u32,
    options: &OcrOptions,
    ocr_session: &mut Option<OcrRuntimeSession>,
    skip_if_has_text: bool,
) -> ZunResult<Option<(OcrPageReport, Vec<OcrTextBlock>, bool)>> {
    let meta = actor.page_metrics(doc_id, page_idx)?;
    let existing_text = actor.extract_text(doc_id, page_idx)?;
    let needs = page_needs_ocr(&meta, &existing_text);
    if skip_if_has_text && !needs {
        return Ok(None);
    }
    let dpi = options.render_dpi.clamp(120.0, 400.0);
    // Allow up to 64 MiB per page bitmap for 300 DPI A4 OCR while clamping only extreme A1 sheets.
    let frame = actor.render_page_for_ocr(doc_id, page_idx, dpi)?;
    let rgba = image::RgbaImage::from_raw(frame.width, frame.height, frame.pixels.clone())
        .ok_or_else(|| ZunError::InvalidArgument("Rendered OCR buffer mismatch".into()))?;
    let dyn_img = DynamicImage::ImageRgba8(rgba);
    let (ready_img, rot_deg, skew_deg, orient_conf) =
        prepare_oriented_page(&dyn_img, options, ocr_session)?;

    let raster_lines = extract_raster_lines_from_dynamic(&ready_img);
    let needs_tiling = ready_img.width() > 1280 || ready_img.height() > 1280;
    let tiles = if needs_tiling {
        generate_sliding_tiles(ready_img.width(), ready_img.height(), 1280, 256)
    } else {
        vec![TileWindow {
            x: 0,
            y: 0,
            width: ready_img.width(),
            height: ready_img.height(),
        }]
    };

    let target_box = ocr_target_box(&meta);
    let total_rot = effective_ocr_rot(rot_deg, meta.rotation);
    let mut raw_blocks = Vec::new();
    if let Some(sess) = ocr_session.as_mut() {
        for tile in &tiles {
            raw_blocks.extend(sess.infer_tile_with_lines(
                &ready_img,
                *tile,
                total_rot,
                skew_deg,
                target_box,
                Some(&raster_lines),
            )?);
        }
    }
    let table_lines = project_raster_lines_to_media_pt(
        &raster_lines,
        ready_img.width().max(1) as f32,
        ready_img.height().max(1) as f32,
        total_rot,
        skew_deg,
        target_box,
    );
    let deduped = merge_tile_boxes_nms(raw_blocks, 0.45);
    let merged = order_blocks_reading_order_calibrated(
        deduped,
        &table_lines,
        total_rot,
        skew_deg,
        target_box,
    );
    let preview: String = merged
        .iter()
        .map(|b| b.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(120)
        .collect();

    let orientation_hint = build_page_orientation_hint(page_idx, rot_deg, skew_deg, orient_conf);
    let report = OcrPageReport {
        page_index: page_idx,
        needs_ocr: needs,
        detected_orientation_deg: rot_deg,
        detected_skew_deg: skew_deg,
        tile_count: tiles.len(),
        block_count: merged.len(),
        text_preview: preview,
        table_lines: Some(table_lines),
        orientation_hint: Some(orientation_hint),
    };
    Ok(Some((report, merged, needs_tiling)))
}

/// Run local Vietnamese/English OCR on selected or scanned pages and embed invisible `Tr 3` text.
pub fn run_ocr_document(
    actor: &PdfiumActor,
    input_path: &Path,
    password: Option<&str>,
    options: &OcrOptions,
    out_path: &Path,
) -> ZunResult<OcrDocumentReport> {
    let started = Instant::now();
    ensure_ort_initialized()?;

    let opened = actor.open_path(input_path.to_path_buf(), password.map(str::to_string))?;
    let doc_id = opened.doc_id;
    let total_pages = opened.page_count;

    let run_res = (|| -> ZunResult<_> {
        let selected = parse_page_ranges(&options.page_ranges, total_pages, PrintPageSubset::All)?;
        let mut page_reports = Vec::with_capacity(selected.len());
        let mut blocks_by_page: HashMap<u32, Vec<OcrTextBlock>> = HashMap::new();
        let mut ocr_session: Option<OcrRuntimeSession> = None;
        let mut pages_tiled = 0_usize;
        let mut total_blocks = 0_usize;
        let mut total_chars = 0_usize;

        let skip_if_has_text = options.page_ranges.trim().is_empty();
        for page_idx in &selected {
            if let Some((report, merged, was_tiled)) = run_ocr_open_page(
                actor,
                doc_id,
                *page_idx,
                options,
                &mut ocr_session,
                skip_if_has_text,
            )? {
                if was_tiled {
                    pages_tiled += 1;
                }
                total_blocks += merged.len();
                total_chars += merged.iter().map(|b| b.text.chars().count()).sum::<usize>();
                blocks_by_page.insert(*page_idx, merged);
                page_reports.push(report);
            }
        }
        Ok((
            page_reports,
            blocks_by_page,
            pages_tiled,
            total_blocks,
            total_chars,
        ))
    })();

    let _ = actor.close_doc(doc_id);
    let (page_reports, blocks_by_page, pages_tiled, total_blocks, total_chars) = run_res?;
    let _embedded = embed_invisible_text_layer(input_path, password, &blocks_by_page, out_path)?;

    Ok(OcrDocumentReport {
        output_path: out_path.to_string_lossy().into_owned(),
        pages_processed: page_reports.len(),
        pages_tiled,
        total_blocks,
        total_chars,
        elapsed_ms: started.elapsed().as_millis() as u64,
        engine_mode: "ZunPDF SOTA OCR (PP-OCRv5 + AsterNet ONNX)".to_string(),
        pages: page_reports,
    })
}

#[cfg(test)]
mod tests {
    use image::{GrayImage, Luma};
    use zunpdf_core::{PageMetrics, PageRotation, PdfRect, SafetyPolicy};

    use super::*;

    #[test]
    fn scan_heuristic_detects_strip_sliced_cad_and_skips_digital_text() {
        let cad_metrics = PageMetrics {
            page_index: 0,
            media_box: PdfRect::new(0.0, 0.0, 1190.0, 842.0),
            crop_box: PdfRect::new(0.0, 0.0, 1190.0, 842.0),
            rotation: PageRotation::Deg0,
            user_unit: 1.0,
            union_img_coverage: 0.9639,
            is_strip_sliced: true,
        };
        assert!(page_needs_ocr(&cad_metrics, ""));

        let digital_metrics = PageMetrics {
            union_img_coverage: 0.1,
            is_strip_sliced: false,
            ..cad_metrics
        };
        assert!(!page_needs_ocr(
            &digital_metrics,
            "Hợp đồng kinh tế số 2026/HĐKT giữa Công ty A và B"
        ));

        let partial_scan_metrics = PageMetrics {
            union_img_coverage: 0.25,
            is_strip_sliced: false,
            ..cad_metrics
        };
        assert!(page_needs_ocr(&partial_scan_metrics, "   "));

        let small_logo_metrics = PageMetrics {
            union_img_coverage: 0.15,
            is_strip_sliced: false,
            ..cad_metrics
        };
        assert!(!page_needs_ocr(&small_logo_metrics, ""));
    }

    #[test]
    fn orientation_sliding_tiles_and_nms_handle_large_rotated_sheets() {
        // Horizontal dark text lines => 0 deg; vertical dark columns => 270 deg
        let mut horiz = GrayImage::from_pixel(160, 160, Luma([255]));
        for row in [20, 40, 60, 80, 100] {
            for x in 10..150 {
                horiz.put_pixel(x, row, Luma([0]));
                horiz.put_pixel(x, row + 1, Luma([0]));
            }
        }
        assert_eq!(estimate_orientation_4way(&horiz), 0);
        let vert = rotate_gray_cw(&horiz, 90);
        assert_eq!(estimate_orientation_4way(&vert), 270);
        let vert_270 = rotate_gray_cw(&horiz, 270);
        assert_eq!(estimate_orientation_4way(&vert_270), 90);

        let mapped = map_oriented_px_to_media_pt(
            [100.0, 200.0, 300.0, 240.0],
            1000.0,
            1000.0,
            90,
            0.0,
            PdfRect::new(50.0, 100.0, 500.0, 800.0),
        );
        assert!(mapped[0] >= 50.0 && mapped[2] <= 550.0);
        assert!(mapped[1] >= 100.0 && mapped[3] <= 900.0);

        let tiles = generate_sliding_tiles(3508, 2480, 1536, 128);
        assert!(tiles.len() >= 6);
        assert_eq!(tiles.last().map(|t| t.x + t.width), Some(3508));

        let dedup = merge_tile_boxes_nms(
            vec![
                OcrTextBlock {
                    text: "Điều 1".to_string(),
                    bbox_pt: [10.0, 10.0, 110.0, 30.0],
                    confidence: 0.95,
                    angle_deg: 0.0,
                    tight_bbox_pt: None,
                    word_boxes_pt: Vec::new(),
                },
                OcrTextBlock {
                    text: "Điều 1".to_string(),
                    bbox_pt: [12.0, 10.0, 110.0, 30.0],
                    confidence: 0.80,
                    angle_deg: 0.0,
                    tight_bbox_pt: None,
                    word_boxes_pt: Vec::new(),
                },
                OcrTextBlock {
                    text: "Đi".to_string(),
                    bbox_pt: [14.0, 12.0, 42.0, 28.0],
                    confidence: 0.70,
                    angle_deg: 0.0,
                    tight_bbox_pt: None,
                    word_boxes_pt: Vec::new(),
                },
            ],
            0.45,
        );
        assert_eq!(dedup.len(), 1);
    }

    #[test]
    fn ctc_decode_and_tr3_invisible_layer_roundtrip_vietnamese() {
        let dict = vec![
            "C".into(),
            "ộ".into(),
            "n".into(),
            "g".into(),
            " ".into(),
            "h".into(),
            "ò".into(),
            "a".into(),
        ];
        // 9 classes: 0 blank + 8 chars
        let mut logits = vec![0.0_f32; 9 * 9];
        let seq = [1_usize, 2, 2, 0, 3, 4, 5, 6, 7];
        for (t, &cls) in seq.iter().enumerate() {
            logits[t * 9 + cls] = 0.98;
        }
        let (decoded, conf) = ctc_greedy_decode(&logits, 9, &dict);
        assert_eq!(decoded, "Cộng hò");
        assert!(conf > 0.9);

        let tmp = std::env::temp_dir();
        let src = tmp.join("zunpdf_ocr_src.pdf");
        let out = tmp.join("zunpdf_ocr_tr3.pdf");
        let blank_pdf = zunpdf_struct::build_raster_pdf(&[zunpdf_struct::RasterPagePayload {
            width_pt: 400.0,
            height_pt: 200.0,
            image: zunpdf_struct::EncodedPageImage::Jpeg {
                width: 4,
                height: 4,
                jpeg_bytes: vec![0xFF, 0xD8, 0xFF, 0xD9],
            },
        }])
        .expect("build raster pdf");
        std::fs::write(&src, blank_pdf).expect("write src");

        let mut map = HashMap::new();
        map.insert(
            0_u32,
            vec![OcrTextBlock {
                text: "Cộng hòa Xã hội Chủ nghĩa Việt Nam".to_string(),
                bbox_pt: [24.0, 120.0, 320.0, 140.0],
                confidence: 0.99,
                angle_deg: 0.0,
                tight_bbox_pt: None,
                word_boxes_pt: Vec::new(),
            }],
        );
        let embedded = embed_invisible_text_layer(&src, None, &map, &out).expect("embed Tr3");
        assert_eq!(embedded, 1);

        let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("spawn actor");
        let scan_open = actor.open_path(src.clone(), None).expect("open scan src");
        let scanned_pages =
            detect_scanned_pages_open_doc(&actor, scan_open.doc_id).expect("probe open scan doc");
        assert_eq!(scanned_pages, vec![0]);
        actor
            .set_page_ocr_blocks(scan_open.doc_id, 0, map[&0].clone(), None, None)
            .expect("seed live ocr");
        let after_live_ocr =
            detect_scanned_pages_open_doc(&actor, scan_open.doc_id).expect("probe after live ocr");
        assert_eq!(after_live_ocr, [] as [u32; 0]);
        let _ = actor.close_doc(scan_open.doc_id);

        let opened = actor.open_path(out.clone(), None).expect("open tr3");
        let text = actor.extract_text(opened.doc_id, 0).expect("extract tr3");
        assert!(text.contains("Cộng hòa"), "missing Tr3 Vietnamese: {text}");
        let _ = actor.close_doc(opened.doc_id);

        let statuses = list_addon_statuses();
        assert_eq!(statuses.len(), 1);

        let _ = std::fs::remove_file(src);
        let _ = std::fs::remove_file(out);
    }
}

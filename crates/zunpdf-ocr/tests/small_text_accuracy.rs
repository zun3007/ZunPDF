//! Small-text OCR & Unicode `Tr 3` precision regression tests.

use std::collections::HashMap;
use std::path::Path;

use image::{DynamicImage, Rgb, RgbImage};
use zunpdf_core::{OcrTextBlock, PdfRect, SafetyPolicy};
use zunpdf_ocr::{
    compute_det_target_size, ctc_greedy_decode_with_options, extract_boxes_from_prob_map,
    image_to_det_nchw_tensor_array, merge_tile_boxes_nms, prepare_rec_chunks, stitch_ocr_chunks,
};
use zunpdf_render_pdfium::{PdfiumActor, embed_invisible_text_layer};

#[test]
fn det_bgr_channels_unclip_micro_boxes_and_reading_order_work() {
    let mut rgb = RgbImage::from_pixel(16, 16, Rgb([200, 100, 40]));
    rgb.put_pixel(0, 0, Rgb([250, 128, 10]));
    let tensor = image_to_det_nchw_tensor_array(&rgb);
    // Blue channel (10) lands in plane 0; Red channel (250) lands in plane 2.
    assert!(tensor[[0, 0, 0, 0]] < tensor[[0, 2, 0, 0]]);

    let (dw, dh) = compute_det_target_size(1984, 2807, 1280);
    assert_eq!(dh, 1280);
    assert_eq!(dw, 896); // preserves 1984/2807 aspect rounded to multiple of 32

    // Simulated 6pt text line kernel (height = 4px) on a 128x64 prob map.
    let mut prob = vec![0.0_f32; 128 * 64];
    for y in 20..24 {
        for x in 10..60 {
            prob[y * 128 + x] = 0.85;
        }
    }
    let boxes = extract_boxes_from_prob_map(&prob, 128, 64, 0.25);
    assert_eq!(boxes.len(), 1);
    // DBNet unclip expands both above y=20 and below y=24 so Vietnamese diacritics never clip.
    assert!(boxes[0][1] < 20);
    assert!(boxes[0][3] > 24);

    // Log-probs + trailing space token (PaddleOCR use_space_char=true).
    let dict = vec!["A".to_string(), "B".to_string()];
    let mut logits = vec![-12.0_f32; 4 * 4];
    logits[1] = -0.02; // step 0 -> 'A'
    logits[4 + 3] = -0.03; // step 1 -> trailing space (index 3 == dict.len() + 1)
    logits[8 + 2] = -0.01; // step 2 -> 'B'
    let (txt, conf) = ctc_greedy_decode_with_options(&logits, 4, &dict, true, true);
    assert_eq!(txt, "A B");
    assert!(conf > 0.95);

    // Visual reading order: top Y-band before bottom Y-band, left X before right X.
    let ordered = merge_tile_boxes_nms(
        vec![
            OcrTextBlock {
                text: "Bottom".into(),
                bbox_pt: [20.0, 100.0, 120.0, 114.0],
                confidence: 0.99,
                angle_deg: 0.0,
                tight_bbox_pt: None,
                word_boxes_pt: Vec::new(),
            },
            OcrTextBlock {
                text: "TopRight".into(),
                bbox_pt: [200.0, 700.0, 280.0, 714.0],
                confidence: 0.70,
                angle_deg: 0.0,
                tight_bbox_pt: None,
                word_boxes_pt: Vec::new(),
            },
            OcrTextBlock {
                text: "TopLeft".into(),
                bbox_pt: [40.0, 700.0, 120.0, 714.0],
                confidence: 0.60,
                angle_deg: 0.0,
                tight_bbox_pt: None,
                word_boxes_pt: Vec::new(),
            },
        ],
        0.45,
    );
    let seq: Vec<&str> = ordered.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(seq, vec!["TopLeft", "TopRight", "Bottom"]);
}

#[test]
fn tr3_embedded_bbox_stays_anchored_on_right_half_of_page() {
    let tmp = std::env::temp_dir();
    let src = tmp.join("zunpdf_tr3_anchor_src.pdf");
    let out = tmp.join("zunpdf_tr3_anchor_out.pdf");
    let pdf_bytes = zunpdf_struct::build_raster_pdf(&[zunpdf_struct::RasterPagePayload {
        width_pt: 595.0,
        height_pt: 842.0,
        image: zunpdf_struct::EncodedPageImage::Jpeg {
            width: 4,
            height: 4,
            jpeg_bytes: vec![0xFF, 0xD8, 0xFF, 0xD9],
        },
    }])
    .expect("build pdf");
    std::fs::write(&src, pdf_bytes).expect("write src");

    let mut blocks = HashMap::new();
    blocks.insert(
        0_u32,
        vec![OcrTextBlock {
            text: "Số 125.400.000 VNĐ".to_string(),
            bbox_pt: [350.0, 420.0, 520.0, 434.0],
            confidence: 0.98,
            angle_deg: 0.0,
            tight_bbox_pt: None,
            word_boxes_pt: Vec::new(),
        }],
    );
    let count = embed_invisible_text_layer(&src, None, &blocks, &out).expect("embed Tr 3");
    assert_eq!(count, 1);

    let actor = PdfiumActor::spawn(SafetyPolicy::default(), None).expect("spawn actor");
    let opened = actor.open_path(out.clone(), None).expect("open tr3 out");
    let spans = actor
        .extract_text_spans(opened.doc_id, 0, None)
        .expect("extract spans");
    let joined: String = spans.iter().map(|s| s.text.as_str()).collect();
    assert!(
        joined.contains("125.400.000"),
        "missing right-half text: {joined}"
    );
    let first_left = spans.iter().map(|s| s.rect.left).fold(f32::MAX, f32::min);
    // Previously `obj.scale(sx, 1.0)` teleported llx=350 to ~157 or ~875 pt!
    assert!(
        (first_left - 350.0).abs() <= 6.0,
        "Tr 3 horizontal anchor drifted: expected ~350, got {first_left}"
    );
    let _ = actor.close_doc(opened.doc_id);
    let _ = std::fs::remove_file(src);
    let _ = std::fs::remove_file(out);
}

struct RestoreAddonsEnv(Option<std::ffi::OsString>);
impl Drop for RestoreAddonsEnv {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: single-threaded ignored test cleanup restores process env cleanly.
        unsafe {
            match self.0.take() {
                Some(prev) => std::env::set_var("ZUNPDF_ADDONS_DIR", prev),
                None => std::env::remove_var("ZUNPDF_ADDONS_DIR"),
            }
        }
    }
}

#[allow(unsafe_code)]
#[test]
#[ignore = "runs full det+AsterNet inference on scratch small_text_a4.png"]
fn benchmark_small_text_a4_end_to_end() {
    let base = Path::new(
        r"C:\Users\Admin\.gemini\antigravity\brain\ed31651f-ba7f-4442-94ea-19f7ca8110c2\scratch\addons-v2",
    );
    let temp_root = std::env::temp_dir().join(format!("zunpdf-bench-ocr-{}", std::process::id()));
    let ocr_dir = temp_root.join("ocr");
    std::fs::create_dir_all(&ocr_dir).unwrap();
    std::fs::copy(
        base.join("onnxruntime.dll"),
        ocr_dir.join("onnxruntime.dll"),
    )
    .unwrap();
    std::fs::copy(base.join("det.onnx"), ocr_dir.join("det.onnx")).unwrap();
    std::fs::copy(base.join("asternet.onnx"), ocr_dir.join("rec_vi.onnx")).unwrap();
    let vjson: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(base.join("vocab.json")).unwrap()).unwrap();
    let dict_lines: Vec<String> = vjson["chars"]
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    std::fs::write(ocr_dir.join("dict_vi.txt"), dict_lines.join("\n")).unwrap();

    let _restore_env = RestoreAddonsEnv(std::env::var_os("ZUNPDF_ADDONS_DIR"));

    // SAFETY: ignored isolated benchmark test.
    unsafe {
        std::env::set_var("ZUNPDF_ADDONS_DIR", &temp_root);
    }
    let page = image::open(
        r"C:\Users\Admin\.gemini\antigravity\brain\ed31651f-ba7f-4442-94ea-19f7ca8110c2\scratch\ocr_crops\small_text_a4.png",
    )
    .unwrap();
    let tiles = zunpdf_ocr::generate_sliding_tiles(page.width(), page.height(), 1280, 256);
    let mut sess = zunpdf_ocr::OcrRuntimeSession::load().unwrap();
    let mut raw = Vec::new();
    let media = PdfRect::new(0.0, 0.0, 595.0, 842.0);
    for t in tiles {
        raw.extend(sess.infer_tile(&page, t, 0, 0.0, media).unwrap());
    }
    let merged = merge_tile_boxes_nms(raw, 0.45);
    let all_text: String = merged
        .iter()
        .map(|b| b.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    println!("OCR small_text_a4 ({} blocks):\n{}", merged.len(), all_text);
    assert!(all_text.contains("HỢP ĐỒNG") && all_text.contains("VĂN PHÒNG"));
    assert!(all_text.contains("nghiệm thu") || all_text.contains("thuế GTGT"));
    assert!(all_text.contains("stability") || all_text.contains("Footnote"));
    assert!(all_text.contains("VNPT-CA") || all_text.contains("chứng thư"));
    let _ = std::fs::remove_dir_all(&temp_root);
}

#[test]
fn wide_line_chunking_respects_max_width_and_stitches_cleanly() {
    // 1. Wide 2400x40 image with clean white word gaps near the middle splits on gaps.
    let mut gapped = RgbImage::from_pixel(2400, 40, Rgb([255, 255, 255]));
    for y in 10..30 {
        for x in 20..820 {
            gapped.put_pixel(x, y, Rgb([20, 20, 20]));
        }
        for x in 900..1720 {
            gapped.put_pixel(x, y, Rgb([20, 20, 20]));
        }
        for x in 1800..2360 {
            gapped.put_pixel(x, y, Rgb([20, 20, 20]));
        }
    }
    let chunks_gapped = prepare_rec_chunks(&DynamicImage::ImageRgb8(gapped), 32, 1024);
    assert!(chunks_gapped.len() >= 2);
    assert!(
        chunks_gapped
            .iter()
            .all(|c| (32..=1024).contains(&c.image.width()))
    );
    assert!(chunks_gapped[1..].iter().all(|c| c.clean_cut_before));

    // 2. Continuous unbroken 2400x40 dark stripe falls back to overlapping chunks <= 1024 px.
    let mut unbroken = RgbImage::from_pixel(2400, 40, Rgb([255, 255, 255]));
    for y in 10..30 {
        for x in 10..2390 {
            unbroken.put_pixel(x, y, Rgb([15, 15, 15]));
        }
    }
    let chunks_unbroken = prepare_rec_chunks(&DynamicImage::ImageRgb8(unbroken), 32, 1024);
    assert!(chunks_unbroken.len() >= 2);
    assert!(
        chunks_unbroken
            .iter()
            .all(|c| (32..=1024).contains(&c.image.width()))
    );
    assert!(chunks_unbroken[1..].iter().all(|c| !c.clean_cut_before));

    // 3. Narrow 120x40 crop stays single chunk within [32..=1024].
    let narrow = RgbImage::from_pixel(120, 40, Rgb([255, 255, 255]));
    let chunks_narrow = prepare_rec_chunks(&DynamicImage::ImageRgb8(narrow), 32, 1024);
    assert_eq!(chunks_narrow.len(), 1);
    assert!((32..=1024).contains(&chunks_narrow[0].image.width()));

    // 4. Clean cut join inserts space; overlapping join deduplicates matching boundary chars.
    let (clean_joined, clean_conf) = stitch_ocr_chunks(&[
        ("Cộng hòa".to_string(), 0.95, false),
        ("xã hội".to_string(), 0.90, true),
    ]);
    assert_eq!(clean_joined, "Cộng hòa xã hội");
    assert!(clean_conf > 0.9);

    let (overlap_joined, _) = stitch_ocr_chunks(&[
        ("Hợp đồng dị".to_string(), 0.92, false),
        ("dịch vụ 2026".to_string(), 0.94, false),
    ]);
    assert_eq!(overlap_joined, "Hợp đồng dịch vụ 2026");
}

#[test]
#[ignore = "runs live ONNX det+AsterNet inference on wide >1140px line to prove no pos_encoder crash"]
fn wide_line_above_256_tokens_does_not_crash_pos_encoder() {
    let installed = zunpdf_ocr::resolve_addons_root();
    assert!(
        installed.join("ocr").join("rec_vi.onnx").is_file(),
        "Installed OCR addons not found at {}",
        installed.display()
    );

    let mut sess = zunpdf_ocr::OcrRuntimeSession::load().expect("load live OCR addons");
    // Exact boundary regression: 1140px at height 32 -> T=285 previously crashed `/language_head/pos_encoder/Add`.
    for width in [1140_u32, 1400_u32, 2400_u32] {
        let mut line = RgbImage::from_pixel(width, 32, Rgb([255, 255, 255]));
        for y in 8..24 {
            for x in (12..width.saturating_sub(12)).step_by(3) {
                line.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        let direct = sess.recognize_line(&DynamicImage::ImageRgb8(line));
        assert!(
            direct.is_ok(),
            "direct recognize_line failed at width={width}px: {direct:?}"
        );
    }
    for width in [1600_u32, 2400_u32] {
        // 40px tall dark bar spanning >1140px triggers T > 285 without chunking.
        let mut wide = RgbImage::from_pixel(width, 96, Rgb([255, 255, 255]));
        for y in 30..62 {
            for x in 20..(width - 20) {
                wide.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        let img = DynamicImage::ImageRgb8(wide);
        let tile = zunpdf_ocr::TileWindow {
            x: 0,
            y: 0,
            width,
            height: 96,
        };
        let media = PdfRect::new(0.0, 0.0, 595.0, 40.0);
        let res = sess.infer_tile(&img, tile, 0, 0.0, media);
        assert!(res.is_ok(), "wide {width}px line crashed ONNX: {res:?}");
    }
}

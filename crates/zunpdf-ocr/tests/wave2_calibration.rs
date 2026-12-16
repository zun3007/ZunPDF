//! Wave 2 precision OCR calibration, raster table lines, 0°/180° probe, and reading-order tests.

use image::{DynamicImage, GrayImage, Luma, Rgb, RgbImage};
use zunpdf_core::{OcrTextBlock, PdfRect, TableLineSegments};
use zunpdf_ocr::{
    RasterLinePx, RasterLinesPx, auto_invert_if_dark_border, build_page_orientation_hint,
    clamp_unclipped_box_to_lines, compute_rec_crop_box, extract_probe_line_crops,
    extract_raster_lines, extract_tight_ink_and_word_boxes, find_best_word_gap_x,
    map_oriented_px_to_media_pt, normalized_skew_angle_deg, order_blocks_reading_order,
    order_blocks_reading_order_calibrated, probe_0_vs_180_with_recognizer,
    project_raster_lines_to_media_pt,
};

fn mk_block(text: &str, bbox_pt: [f32; 4], angle_deg: f32) -> OcrTextBlock {
    OcrTextBlock {
        text: text.to_string(),
        bbox_pt,
        confidence: 0.95,
        angle_deg,
        tight_bbox_pt: Some(bbox_pt),
        word_boxes_pt: Vec::new(),
    }
}

#[test]
fn skewed_line_preserves_rotated_center_angle_and_uninflated_dimensions() {
    let media = PdfRect::new(0.0, 0.0, 1000.0, 1000.0);
    // Wide 400x20 text line at 10° skew: naive AABB height would be 20*cos(10) + 400*sin(10) ≈ 89.2 px.
    let skew_deg = 10.0_f32;
    let mapped = map_oriented_px_to_media_pt(
        [200.0, 300.0, 600.0, 320.0],
        1000.0,
        1000.0,
        0,
        skew_deg,
        media,
    );
    let w_pt = mapped[2] - mapped[0];
    let h_pt = mapped[3] - mapped[1];
    assert!((w_pt - 400.0).abs() < 0.2, "width inflated: {w_pt}");
    assert!((h_pt - 20.0).abs() < 0.2, "height inflated: {h_pt}");

    // Center (400, 310) rotated by -10° around (500, 500):
    // fx = -100, fy = -190; sx = -100*cos(-10) - (-190)*sin(-10) + 500 ≈ 368.5
    // sy = -100*sin(-10) + (-190)*cos(-10) + 500 ≈ 330.25 -> media y = 1000 - 330.25 ≈ 669.75
    let cx = f32::midpoint(mapped[0], mapped[2]);
    let cy = f32::midpoint(mapped[1], mapped[3]);
    assert!((cx - 368.52).abs() < 0.5, "rotated center x={cx}");
    assert!((cy - 669.75).abs() < 0.5, "rotated center y={cy}");
    assert!((normalized_skew_angle_deg(skew_deg) - (-10.0)).abs() < 1e-4);
    assert_eq!(normalized_skew_angle_deg(0.2).to_bits(), 0.0_f32.to_bits());
}

#[test]
fn probe_0_vs_180_detects_upside_down_and_upright_pages_accurately() {
    let mut img = RgbImage::from_pixel(400, 200, Rgb([250, 250, 250]));
    // Draw 2 horizontal text-like bands at y=40..58 and y=120..138.
    for (y0, y1) in [(40_u32, 58_u32), (120, 138)] {
        for y in y0..y1 {
            for x in 40..320 {
                if x % 6 < 3 {
                    img.put_pixel(x, y, Rgb([20, 20, 20]));
                }
            }
        }
    }
    let dyn_img = DynamicImage::ImageRgb8(img);
    let crops = extract_probe_line_crops(&dyn_img, 2);
    assert_eq!(crops.len(), 2);

    // Case 1: Page is upside-down -> 0° yields junk, 180° (recognized via rotated crop) yields Vietnamese.
    let mut toggle = 0_usize;
    let (flip_yes, conf_yes) = probe_0_vs_180_with_recognizer(&dyn_img, |_| {
        let is_180_pass = toggle % 2 == 1;
        toggle += 1;
        if is_180_pass {
            Ok(("Hợp đồng kinh tế số 2026".to_string(), 0.94))
        } else {
            Ok(("---..;;".to_string(), 0.35))
        }
    })
    .expect("probe upside-down");
    assert!(flip_yes);
    assert!(conf_yes >= 0.9);
    let hint_180 = build_page_orientation_hint(0, 180, -1.5, conf_yes);
    assert_eq!(hint_180.suggested_rotate_deg, 180);
    assert!((hint_180.skew_deg - (-1.5)).abs() < 1e-4);

    // Case 2: Page is upright -> 0° yields high-confidence Vietnamese.
    let mut toggle_up = 0_usize;
    let (flip_no, conf_no) = probe_0_vs_180_with_recognizer(&dyn_img, |_| {
        let is_0_pass = toggle_up % 2 == 0;
        toggle_up += 1;
        if is_0_pass {
            Ok(("Biên bản nghiệm thu".to_string(), 0.96))
        } else {
            Ok(("...//".to_string(), 0.25))
        }
    })
    .expect("probe upright");
    assert!(!flip_no);
    assert!(conf_no >= 0.9);
}

#[test]
fn raster_lines_clamp_and_table_lattice_prevent_row8_column_interleaving() {
    // 1. Build a 10-row x 2-col table bitmap with crisp ruling lines.
    let (w, h) = (400_u32, 440_u32);
    let mut gray = GrayImage::from_pixel(w, h, Luma([248]));
    let ys: Vec<u32> = (0..=10).map(|r| 20 + r * 40).collect();
    let xs = [20_u32, 200, 380];
    for &y in &ys {
        for x in 20..=380 {
            gray.put_pixel(x, y, Luma([15]));
            gray.put_pixel(x, y + 1, Luma([15]));
        }
    }
    for &x in &xs {
        for y in 20..=421 {
            gray.put_pixel(x, y, Luma([15]));
            gray.put_pixel(x + 1, y, Luma([15]));
        }
    }

    let raster = extract_raster_lines(&gray);
    assert_eq!(raster.horizontal.len(), 11);
    assert_eq!(raster.vertical.len(), 3);

    // Clamping prevents Row 8 Col 0 unclip from crossing vertical divider x=200.
    let r8_top = ys[8] as f32;
    let clamped = clamp_unclipped_box_to_lines(
        [35.0, r8_top + 4.0, 212.0, r8_top + 20.0],
        [40.0, r8_top + 6.0, 195.0, r8_top + 18.0],
        &raster,
    );
    assert!(clamped[2] <= 200.0, "crossed col wall: {clamped:?}");

    let media = PdfRect::new(0.0, 0.0, 400.0, 440.0);
    let table_segs: TableLineSegments =
        project_raster_lines_to_media_pt(&raster, w as f32, h as f32, 0, 0.0, media);
    assert_eq!(table_segs.horizontal.len(), 11);
    assert_eq!(table_segs.vertical.len(), 3);

    // Row 8 in PDF points (+Y up): y in [440 - 380, 440 - 340] = [60, 100].
    // Skew causes Col 1 Line 1 (y=75..87) to sit vertically between Col 0 Line 1 (y=83..95) and Col 0 Line 2 (y=64..76)!
    let interleaved_input = vec![
        mk_block("R8C0-L1", [30.0, 83.0, 170.0, 95.0], -1.5),
        mk_block("R8C1-L1", [215.0, 75.0, 355.0, 87.0], -1.5),
        mk_block("R8C0-L2", [30.0, 64.0, 170.0, 76.0], -1.5),
        mk_block("R8C1-L2", [215.0, 61.0, 355.0, 73.0], -1.5),
    ];

    let ordered = order_blocks_reading_order(interleaved_input, &table_segs);
    let labels: Vec<&str> = ordered.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(
        labels,
        vec!["R8C0-L1", "R8C0-L2", "R8C1-L1", "R8C1-L2"],
        "multi-line skewed cells must stay grouped Row -> Col -> Line"
    );
}

#[test]
fn rec_crop_keeps_vietnamese_underdot_padding_while_tight_ink_excludes_padding() {
    let rec = compute_rec_crop_box([10, 40, 150, 65], 200, 120, None);
    // +0.32 * 25 = +8 px bottom padding for underdots (ự, ệ, ộ)
    assert_eq!(rec, [10, 40, 150, 73]);

    let mut det_crop = RgbImage::from_pixel(140, 25, Rgb([250, 250, 250]));
    for y in 6..18 {
        for x in 15..55 {
            det_crop.put_pixel(x, y, Rgb([20, 20, 20]));
        }
    }
    let (tight, words) = extract_tight_ink_and_word_boxes(&det_crop, (10, 40));
    assert_eq!(words.len(), 1);
    assert!(tight[3] <= 59.0 && tight[1] >= 46.0);
}

#[test]
fn auto_invert_does_not_flip_light_paper_with_black_table_borders() {
    let mut img = RgbImage::from_pixel(160, 40, Rgb([250, 250, 250]));
    for x in 0..160 {
        for y in [0_u32, 1, 38, 39] {
            img.put_pixel(x, y, Rgb([0, 0, 0]));
        }
    }
    for x in 20..120 {
        if x % 8 < 5 {
            for y in 12..28 {
                img.put_pixel(x, y, Rgb([15, 15, 15]));
            }
        }
    }
    auto_invert_if_dark_border(&mut img);
    assert!(
        img.get_pixel(5, 20).0[0] > 200,
        "white paper must not be inverted by outer border lines"
    );

    let mut badge = RgbImage::from_pixel(120, 32, Rgb([20, 20, 20]));
    for x in 20..100 {
        if x % 8 < 3 {
            for y in 10..22 {
                badge.put_pixel(x, y, Rgb([245, 245, 245]));
            }
        }
    }
    auto_invert_if_dark_border(&mut badge);
    assert!(badge.get_pixel(5, 16).0[0] > 200);
}

#[test]
fn word_gap_finder_works_on_aged_gray_paper_luma_220() {
    let mut aged = RgbImage::from_pixel(200, 32, Rgb([220, 220, 220]));
    for y in 8..24 {
        for x in 10..80 {
            aged.put_pixel(x, y, Rgb([30, 30, 30]));
        }
        for x in 115..190 {
            aged.put_pixel(x, y, Rgb([30, 30, 30]));
        }
    }
    let gap = find_best_word_gap_x(&aged, 60, 140, 96);
    assert!(
        gap.is_some_and(|gx| (82..=113).contains(&gx)),
        "expected gap in 82..=113 on luma=220 paper, got {gap:?}"
    );
}

#[test]
fn tight_ink_and_word_boxes_ignore_border_ruling_lines() {
    let mut crop = RgbImage::from_pixel(160, 40, Rgb([250, 250, 250]));
    for x in 0..155 {
        crop.put_pixel(x, 1, Rgb([10, 10, 10]));
        crop.put_pixel(x, 38, Rgb([10, 10, 10]));
    }
    for y in 0..38 {
        crop.put_pixel(2, y, Rgb([10, 10, 10]));
        crop.put_pixel(157, y, Rgb([10, 10, 10]));
    }
    for y in 12..26 {
        for x in 20..55 {
            crop.put_pixel(x, y, Rgb([20, 20, 20]));
        }
        for x in 75..120 {
            crop.put_pixel(x, y, Rgb([20, 20, 20]));
        }
    }
    let (tight, words) = extract_tight_ink_and_word_boxes(&crop, (100, 200));
    assert!(tight[0] >= 119.0 && tight[2] <= 221.0, "tight={tight:?}");
    assert!(tight[1] >= 211.0 && tight[3] <= 227.0, "tight={tight:?}");
    assert_eq!(words.len(), 2, "words={words:?}");
}

#[test]
fn extracts_table_rules_filters_text_strokes_and_handles_20_row_jitter() {
    let mut gray = GrayImage::from_pixel(320, 480, Luma([245]));
    // 20 horizontal 2px-thick rules with 1px start-x jitter across rows to verify merge_adjacent_runs.
    for row in 0..20_u32 {
        let y = 20 + row * 22;
        for x in 20..300 {
            if x != 120 {
                gray.put_pixel(x, y, Luma([20]));
            }
        }
        for x in 21..300 {
            gray.put_pixel(x, y + 1, Luma([20]));
        }
    }
    for x in [20_u32, 21, 160, 161, 298, 299] {
        for y in 20..440 {
            if y != 95 {
                gray.put_pixel(x, y, Luma([20]));
            }
        }
    }
    for x in 45..53 {
        for y in 28..37 {
            gray.put_pixel(x, y, Luma([25]));
        }
    }

    let lines = extract_raster_lines(&gray);
    assert_eq!(lines.horizontal.len(), 20, "got {:?}", lines.horizontal);
    assert_eq!(lines.vertical.len(), 3, "got {:?}", lines.vertical);

    let clamped = clamp_unclipped_box_to_lines(
        [125.0, 44.0, 172.0, 68.0],
        [130.0, 46.0, 156.0, 62.0],
        &lines,
    );
    assert!(clamped[2] <= 160.0, "crossed right wall: {clamped:?}");
    assert!(clamped[3] <= 64.0, "crossed bottom wall: {clamped:?}");
}

#[test]
fn projects_rotated_90_raster_lines_into_media_pt_with_axis_swap() {
    let lines = RasterLinesPx {
        horizontal: vec![RasterLinePx {
            x0: 100.0,
            y0: 200.0,
            x1: 500.0,
            y1: 204.0,
        }],
        vertical: Vec::new(),
    };
    let segs = project_raster_lines_to_media_pt(
        &lines,
        1000.0,
        1000.0,
        90,
        0.0,
        PdfRect::new(0.0, 0.0, 595.0, 842.0),
    );
    assert_eq!(segs.horizontal, []);
    assert_eq!(segs.vertical.len(), 1);
    assert!(segs.vertical[0].height() > segs.vertical[0].width());
}

#[test]
fn calibrated_reading_order_handles_skewed_table_cells_and_interior_vertical_stems() {
    let media = PdfRect::new(0.0, 0.0, 1000.0, 1000.0);
    let skew_deg = 7.5_f32;
    let map_px = |bx: [f32; 4]| map_oriented_px_to_media_pt(bx, 1000.0, 1000.0, 0, skew_deg, media);

    let raster = RasterLinesPx {
        horizontal: vec![
            RasterLinePx {
                x0: 100.0,
                y0: 200.0,
                x1: 900.0,
                y1: 202.0,
            },
            RasterLinePx {
                x0: 100.0,
                y0: 300.0,
                x1: 900.0,
                y1: 302.0,
            },
            RasterLinePx {
                x0: 100.0,
                y0: 400.0,
                x1: 900.0,
                y1: 402.0,
            },
        ],
        vertical: vec![
            RasterLinePx {
                x0: 100.0,
                y0: 200.0,
                x1: 102.0,
                y1: 402.0,
            },
            RasterLinePx {
                x0: 500.0,
                y0: 200.0,
                x1: 502.0,
                y1: 402.0,
            },
            RasterLinePx {
                x0: 900.0,
                y0: 200.0,
                x1: 902.0,
                y1: 402.0,
            },
        ],
    };
    let segs = project_raster_lines_to_media_pt(&raster, 1000.0, 1000.0, 0, skew_deg, media);
    let blocks = vec![
        mk_block("R0C0", map_px([120.0, 220.0, 480.0, 240.0]), -skew_deg),
        mk_block("R1C0-L1", map_px([120.0, 315.0, 480.0, 335.0]), -skew_deg),
        mk_block("R0C1", map_px([520.0, 220.0, 880.0, 240.0]), -skew_deg),
        mk_block("R1C1", map_px([520.0, 325.0, 880.0, 345.0]), -skew_deg),
        mk_block("R1C0-L2", map_px([120.0, 355.0, 480.0, 375.0]), -skew_deg),
    ];
    let ordered = order_blocks_reading_order_calibrated(blocks, &segs, 0, skew_deg, media);
    let labels: Vec<&str> = ordered.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(labels, vec!["R0C0", "R0C1", "R1C0-L1", "R1C0-L2", "R1C1"]);
}

#[test]
fn interior_vertical_stems_border_gaps_thick_rules_and_aged_probe() {
    // Regression: interior tall vertical stems ('1', 'I', 'H') must not be erased.
    let mut stem_crop = RgbImage::from_pixel(100, 24, Rgb([250, 250, 250]));
    for y in 2..22 {
        for x in [25_u32, 26, 40, 41, 60, 61] {
            stem_crop.put_pixel(x, y, Rgb([15, 15, 15]));
        }
    }
    let (stem_tight, stem_words) = extract_tight_ink_and_word_boxes(&stem_crop, (0, 0));
    assert!((stem_tight[2] - stem_tight[0]) < 50.0);
    assert_eq!(stem_words.len(), 3);

    // Regression: aged paper probe crops (paper luma = 165) & border-line gap & thick lower rule.
    let mut dark_border_line = RgbImage::from_pixel(200, 32, Rgb([235, 235, 235]));
    for x in 0..200 {
        for y in [0_u32, 1, 30, 31] {
            dark_border_line.put_pixel(x, y, Rgb([10, 10, 10]));
        }
    }
    for y in 8..24 {
        for x in 10..80 {
            dark_border_line.put_pixel(x, y, Rgb([20, 20, 20]));
        }
        for x in 115..190 {
            dark_border_line.put_pixel(x, y, Rgb([20, 20, 20]));
        }
    }
    assert!(find_best_word_gap_x(&dark_border_line, 70, 125, 97).is_some());

    let thick_lines = RasterLinesPx {
        horizontal: vec![RasterLinePx {
            x0: 0.0,
            y0: 63.0,
            x1: 200.0,
            y1: 66.0,
        }],
        vertical: Vec::new(),
    };
    let rec = compute_rec_crop_box([10, 40, 150, 65], 200, 120, Some(&thick_lines));
    assert_eq!(rec[3], 65);

    let mut aged_page = RgbImage::from_pixel(300, 120, Rgb([165, 165, 165]));
    for y in 40..58 {
        for x in 30..240 {
            if x % 6 < 3 {
                aged_page.put_pixel(x, y, Rgb([25, 25, 25]));
            }
        }
    }
    assert_eq!(
        extract_probe_line_crops(&DynamicImage::ImageRgb8(aged_page), 2).len(),
        1
    );
}

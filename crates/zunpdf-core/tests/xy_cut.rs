use zunpdf_core::{PdfRect, TableLineSegments, TextSpan, detect_tables, order_spans_xy_cut};

fn mk_span(text: &str, l: f32, b: f32, r: f32, t: f32) -> TextSpan {
    TextSpan {
        text: text.to_string(),
        rect: PdfRect::new(l, b, r, t),
        font_size_pt: 11.0,
        angle_deg: 0.0,
        char_boxes: Vec::new(),
        block_id: 0,
        column_id: 0,
        table_id: None,
        cell_row: None,
        cell_col: None,
        cell_rect: None,
    }
}

#[test]
fn separates_header_two_columns_and_footer_in_reading_order() {
    let mut spans = vec![
        mk_span("Footer Page 1", 40.0, 40.0, 540.0, 52.0),
        mk_span("Right P1 L1", 320.0, 650.0, 520.0, 662.0),
        mk_span("Left P1 L1", 40.0, 650.0, 240.0, 662.0),
        mk_span("Document Header Banner", 40.0, 760.0, 540.0, 774.0),
        mk_span("Left P1 L2", 40.0, 634.0, 240.0, 646.0),
        mk_span("Right P1 L2", 320.0, 634.0, 520.0, 646.0),
        mk_span("Left P2 L1", 40.0, 600.0, 240.0, 612.0),
    ];
    order_spans_xy_cut(&mut spans);
    let texts: Vec<&str> = spans.iter().map(|s| s.text.as_str()).collect();
    let expected = [
        "Document Header Banner",
        "Left P1 L1",
        "Left P1 L2",
        "Left P2 L1",
        "Right P1 L1",
        "Right P1 L2",
        "Footer Page 1",
    ];
    assert_eq!(texts, expected);
    assert_eq!(
        (spans[0].column_id, spans[1].column_id, spans[4].column_id),
        (0, 0, 1)
    );
    assert_ne!(spans[1].block_id, spans[3].block_id);
    assert_ne!(spans[3].block_id, spans[4].block_id);

    let mut nan_spans = vec![
        mk_span("NaN", f32::NAN, 10.0, 50.0, 20.0),
        mk_span("Ok", 10.0, 10.0, 50.0, 20.0),
    ];
    order_spans_xy_cut(&mut nan_spans);
    assert_eq!(nan_spans.len(), 2);
}

#[test]
fn isolates_row8_multiline_table_cells_without_interleaving() {
    let segs = TableLineSegments {
        horizontal: [720.0, 695.0, 635.0]
            .into_iter()
            .map(|y| PdfRect::new(40.0, y, 440.0, y + 1.0))
            .collect(),
        vertical: [40.0, 80.0, 240.0, 340.0, 440.0]
            .into_iter()
            .map(|x| PdfRect::new(x, 635.0, x + 1.0, 720.0))
            .collect(),
    };
    let mut spans = vec![
        mk_span("STT", 45.0, 702.0, 70.0, 714.0),
        mk_span("Nội dung", 90.0, 702.0, 160.0, 714.0),
        mk_span("SL", 250.0, 702.0, 270.0, 714.0),
        mk_span("Ghi chú", 350.0, 702.0, 400.0, 714.0),
        mk_span("8", 50.0, 675.0, 60.0, 687.0),
        mk_span("Cột 2 dòng 1", 88.0, 675.0, 180.0, 687.0),
        mk_span("10", 250.0, 675.0, 270.0, 687.0),
        mk_span("Ghi chú dòng 1", 350.0, 675.0, 430.0, 687.0),
        mk_span("Cột 2 dòng 2", 88.0, 658.0, 180.0, 670.0),
        mk_span("Ghi chú dòng 2", 350.0, 658.0, 430.0, 670.0),
        mk_span("Cột 2 dòng 3", 88.0, 641.0, 180.0, 653.0),
    ];
    let _ = detect_tables(&segs, &mut spans);
    order_spans_xy_cut(&mut spans);
    let texts: Vec<&str> = spans.iter().map(|s| s.text.as_str()).collect();
    let expected = [
        "STT",
        "Nội dung",
        "SL",
        "Ghi chú",
        "8",
        "Cột 2 dòng 1",
        "Cột 2 dòng 2",
        "Cột 2 dòng 3",
        "10",
        "Ghi chú dòng 1",
        "Ghi chú dòng 2",
    ];
    assert_eq!(texts, expected);
}

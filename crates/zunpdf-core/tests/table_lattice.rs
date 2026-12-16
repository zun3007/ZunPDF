use zunpdf_core::{PdfRect, TableLineSegments, TextSpan, detect_tables};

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
fn handles_degenerate_and_single_box_inputs() {
    let mut empty = Vec::new();
    assert_eq!(
        detect_tables(&TableLineSegments::default(), &mut empty).len(),
        0
    );
    let single_box = TableLineSegments {
        horizontal: vec![
            PdfRect::new(40.0, 700.0, 200.0, 700.5),
            PdfRect::new(40.0, 680.0, 200.0, 680.5),
        ],
        vertical: vec![
            PdfRect::new(40.0, 680.0, 40.5, 700.0),
            PdfRect::new(200.0, 680.0, 200.5, 700.0),
        ],
    };
    let mut one = vec![mk_span("Box", 50.0, 684.0, 100.0, 696.0)];
    assert_eq!(detect_tables(&single_box, &mut one).len(), 0);
}

#[test]
fn detects_merged_cells_and_multiline_row8_table() {
    let segs = TableLineSegments {
        horizontal: [720.0, 695.0, 635.0, 610.0]
            .into_iter()
            .map(|y| PdfRect::new(40.0, y, 440.0, y + 1.0))
            .collect(),
        vertical: vec![
            PdfRect::new(40.0, 610.0, 41.0, 720.0),
            PdfRect::new(80.0, 610.0, 81.0, 720.0),
            PdfRect::new(240.0, 610.0, 241.0, 695.0),
            PdfRect::new(340.0, 610.0, 341.0, 695.0),
            PdfRect::new(440.0, 610.0, 441.0, 720.0),
        ],
    };
    let mut spans = vec![
        mk_span("STT", 45.0, 702.0, 70.0, 714.0),
        mk_span("Thông tin tổng hợp", 160.0, 702.0, 300.0, 714.0),
        mk_span("8", 50.0, 675.0, 60.0, 687.0),
        mk_span("Dòng 1 cột 2", 88.0, 675.0, 180.0, 687.0),
        mk_span("Dòng 2 cột 2", 88.0, 658.0, 180.0, 670.0),
        mk_span("Dòng 3 cột 2", 88.0, 641.0, 180.0, 653.0),
        mk_span("100.000", 250.0, 675.0, 310.0, 687.0),
        mk_span("Ghi chú", 350.0, 675.0, 410.0, 687.0),
        mk_span("9", 50.0, 617.0, 60.0, 629.0),
        mk_span("Mục cuối", 88.0, 617.0, 150.0, 629.0),
    ];

    let tables = detect_tables(&segs, &mut spans);
    assert_eq!(tables.len(), 1);
    assert_eq!((tables[0].rows, tables[0].cols), (3, 4));
    let merged = tables[0]
        .cells
        .iter()
        .find(|c| c.row == 0 && c.col == 1)
        .expect("merged");
    assert_eq!(
        (merged.col_span, merged.text.as_str()),
        (3, "Thông tin tổng hợp")
    );
    let row8_col2 = tables[0]
        .cells
        .iter()
        .find(|c| c.row == 1 && c.col == 1)
        .expect("row8");
    assert_eq!(row8_col2.text, "Dòng 1 cột 2\nDòng 2 cột 2\nDòng 3 cột 2");
    assert_eq!(
        (spans[4].table_id, spans[4].cell_row, spans[4].cell_col),
        (Some(0), Some(1), Some(1))
    );
}

#[test]
fn detects_borderless_tables_via_gutter_projection() {
    let mut spans = vec![
        mk_span("STT", 40.0, 700.0, 65.0, 712.0),
        mk_span("Nội dung", 110.0, 700.0, 180.0, 712.0),
        mk_span("Số tiền", 300.0, 700.0, 360.0, 712.0),
        mk_span("1", 40.0, 682.0, 48.0, 694.0),
        mk_span("Giấy A4", 110.0, 682.0, 165.0, 694.0),
        mk_span("500.000", 300.0, 682.0, 355.0, 694.0),
    ];
    let tables = detect_tables(&TableLineSegments::default(), &mut spans);
    assert_eq!(tables.len(), 1);
    assert_eq!((tables[0].rows, tables[0].cols), (2, 3));
    assert_eq!(tables[0].cells[4].text, "Giấy A4");
}

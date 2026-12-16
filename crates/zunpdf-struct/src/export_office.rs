//! Pure-Rust OOXML export (`.docx` and `.xlsx`) preserving Vietnamese UTF-8 text safely.

use std::collections::HashSet;
use std::fs::File;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};
use zunpdf_core::{
    TableLineSegments, TextSpan, ZunError, ZunResult, atomic_replace_file, next_temp_seq,
};

pub use crate::export_docx::{export_pages_to_docx, export_structured_to_docx};
pub use crate::export_xlsx::{
    ParsedOfficeNumber, export_structured_to_xlsx, export_tables_to_xlsx, parse_office_number,
    parse_rfc4180_tsv,
};

/// Positioned page input for layout-faithful `.docx` / `.xlsx` OOXML export.
#[derive(Debug, Clone, Default)]
pub struct StructuredPageInput {
    pub name: String,
    pub spans: Vec<TextSpan>,
    pub table_lines: TableLineSegments,
}

struct AtomicTempGuard {
    path: PathBuf,
    committed: bool,
}

impl Drop for AtomicTempGuard {
    fn drop(&mut self) {
        if !self.committed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn temp_sibling_path(target: &Path) -> PathBuf {
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seq = next_temp_seq();
    let name = target.file_name().map_or_else(
        || "export.bin".to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    target.with_file_name(format!(".{name}.{pid}.{nanos}.{seq}.zunpdf.tmp"))
}

pub(crate) fn escape_xml(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 16);
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() && c != '\n' && c != '\r' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

pub(crate) fn write_zip_entries<K: AsRef<str>, V: AsRef<str>>(
    entries: &[(K, V)],
    out_path: &Path,
) -> ZunResult<u64> {
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = temp_sibling_path(out_path);
    let mut guard = AtomicTempGuard {
        path: tmp.clone(),
        committed: false,
    };

    {
        let file = File::create(&tmp)?;
        let mut zip = ZipWriter::new(file);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, body) in entries {
            let entry_name = name.as_ref();
            zip.start_file(entry_name, opts).map_err(|e| {
                ZunError::InvalidArgument(format!("OOXML zip entry {entry_name}: {e}"))
            })?;
            zip.write_all(body.as_ref().as_bytes())?;
        }
        let finished = zip
            .finish()
            .map_err(|e| ZunError::InvalidArgument(format!("OOXML finish failed: {e}")))?;
        finished.sync_all()?;
    }

    atomic_replace_file(&tmp, out_path)?;
    guard.committed = true;
    Ok(std::fs::metadata(out_path)?.len())
}

pub(crate) fn unique_sheet_name(
    raw: &str,
    fallback_idx: usize,
    seen_lower: &mut HashSet<String>,
) -> String {
    let base: String = raw
        .chars()
        .filter(|c| !matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\'))
        .collect::<String>()
        .trim()
        .trim_matches('\'')
        .chars()
        .take(26)
        .collect();
    let stem = if base.is_empty() {
        format!("Trang_{fallback_idx}")
    } else {
        base
    };
    let mut candidate = stem.clone();
    let mut suffix = 2_usize;
    while !seen_lower.insert(candidate.to_lowercase()) {
        candidate = format!("{}_{suffix}", stem.chars().take(24).collect::<String>());
        suffix += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::Read as _;

    use zunpdf_core::{PdfRect, TableLineSegments, TextSpan};

    use super::*;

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
    fn parses_vietnamese_and_us_numbers_and_preserves_codes() {
        assert_eq!(
            parse_office_number("14.500"),
            Some(ParsedOfficeNumber::Integer(14500))
        );
        assert_eq!(
            parse_office_number("1.250.000,75"),
            Some(ParsedOfficeNumber::Decimal(1_250_000.75))
        );
        assert_eq!(
            parse_office_number("-12.500,5"),
            Some(ParsedOfficeNumber::Decimal(-12500.5))
        );
        assert_eq!(
            parse_office_number("12,5"),
            Some(ParsedOfficeNumber::Decimal(12.5))
        );
        assert_eq!(
            parse_office_number("1,234.56"),
            Some(ParsedOfficeNumber::Decimal(1234.56))
        );
        assert_eq!(parse_office_number("00123"), None);
        assert_eq!(parse_office_number("0901234567"), None);
        assert_eq!(parse_office_number("02/2026"), None);
        assert_eq!(parse_office_number("12-34"), None);
        assert_eq!(parse_office_number("12.34.56"), None);
        assert_eq!(parse_office_number("1234567890123456"), None);
        assert_eq!(parse_office_number("Đạt"), None);
    }

    #[test]
    fn exports_valid_docx_and_xlsx_preserving_vietnamese_utf8() {
        let tmp = std::env::temp_dir();
        let docx_path = tmp.join("zunpdf_test_export_w4.docx");
        let xlsx_path = tmp.join("zunpdf_test_export_w4.xlsx");

        let sample = "Cộng hòa Xã hội Chủ nghĩa Việt Nam\nHợp đồng & <Phụ lục> 01".to_string();
        let docx_rep =
            export_pages_to_docx(&[sample, "Trang hai".to_string()], "Hồ sơ", &docx_path)
                .expect("export docx");
        assert_eq!(docx_rep.page_or_sheet_count, 2);

        let mut zip =
            zip::ZipArchive::new(File::open(&docx_path).expect("open docx")).expect("zip");
        let mut doc_xml = String::new();
        zip.by_name("word/document.xml")
            .expect("document.xml")
            .read_to_string(&mut doc_xml)
            .expect("read xml");
        assert!(doc_xml.contains("Cộng hòa Xã hội Chủ nghĩa Việt Nam"));
        assert!(doc_xml.contains("&amp; &lt;Phụ lục&gt;"));
        assert!(!doc_xml.contains("Heading1"));

        let tsv = "Hạng mục\tSố lượng\tĐơn giá\tThành tiền\n\"Bình chữa cháy\nLoại CO2\"\t14.500\t1.250.000,75\t-12.500,5\nMã số\t00123\t0901234567\tĐạt";
        let xlsx_rep =
            export_tables_to_xlsx(&[("PCCC:2026*".to_string(), tsv.to_string())], &xlsx_path)
                .expect("export xlsx");
        assert_eq!(xlsx_rep.page_or_sheet_count, 1);

        let mut xzip =
            zip::ZipArchive::new(File::open(&xlsx_path).expect("open xlsx")).expect("xzip");
        let mut sheet_xml = String::new();
        xzip.by_name("xl/worksheets/sheet1.xml")
            .expect("sheet1")
            .read_to_string(&mut sheet_xml)
            .expect("read sheet");
        let mut styles_xml = String::new();
        xzip.by_name("xl/styles.xml")
            .expect("styles")
            .read_to_string(&mut styles_xml)
            .expect("read styles");

        assert!(styles_xml.contains("wrapText=\"1\""));
        assert!(styles_xml.contains("#,##0"));
        assert!(styles_xml.contains("#,##0.##"));
        assert!(sheet_xml.contains("<cols>"));
        assert!(sheet_xml.contains("Bình chữa cháy\nLoại CO2"));
        assert!(sheet_xml.contains("s=\"3\"><v>14500</v>"));
        assert!(sheet_xml.contains("s=\"4\"><v>1250000.75</v>"));
        assert!(sheet_xml.contains("s=\"4\"><v>-12500.5</v>"));
        assert!(sheet_xml.contains("inlineStr\"><is><t xml:space=\"preserve\">00123</t>"));
        assert!(sheet_xml.contains("inlineStr\"><is><t xml:space=\"preserve\">0901234567</t>"));

        let _ = std::fs::remove_file(docx_path);
        let _ = std::fs::remove_file(xlsx_path);
    }

    #[test]
    fn structured_docx_and_xlsx_handle_merged_cells_multiline_and_reflow() {
        let tmp = std::env::temp_dir();
        let docx_path = tmp.join("zunpdf_test_structured_w4.docx");
        let xlsx_path = tmp.join("zunpdf_test_structured_w4.xlsx");

        // 2x3 lattice table where row 0 col 1..2 are merged horizontally, and col 0 row 0..1?
        // Let's build a 3-row x 3-col lattice with merged header (0,1 col_span=2) + multi-line cell
        let table_lines = TableLineSegments {
            horizontal: vec![
                PdfRect::new(40.0, 700.0, 400.0, 701.0), // top
                PdfRect::new(40.0, 675.0, 400.0, 676.0), // row 0 bottom
                // col 0 horizontal wall missing between row 1 & row 2 -> row_span=2 at (1,0)!
                PdfRect::new(100.0, 625.0, 400.0, 626.0), // row 1 bottom (col 1..2 only)
                PdfRect::new(40.0, 600.0, 400.0, 601.0),  // row 2 bottom
            ],
            vertical: vec![
                PdfRect::new(40.0, 600.0, 41.0, 700.0),   // left
                PdfRect::new(100.0, 600.0, 101.0, 700.0), // col 1
                // col 2 wall missing in row 0 -> col_span=2 at (0,1)!
                PdfRect::new(260.0, 600.0, 261.0, 675.0),
                PdfRect::new(400.0, 600.0, 401.0, 700.0), // right
            ],
        };

        let spans = vec![
            // Narrative paragraph (2 lines close together -> single reflowed <w:p>)
            mk_span(
                "Đây là dòng một của đoạn văn bản",
                40.0,
                740.0,
                300.0,
                752.0,
            ),
            mk_span("và đây là dòng hai nối tiếp.", 40.0, 725.0, 260.0, 737.0),
            // Table cells
            mk_span("Mã", 45.0, 682.0, 80.0, 694.0),
            mk_span("Thông số chi tiết", 120.0, 682.0, 240.0, 694.0),
            mk_span("00123", 45.0, 635.0, 85.0, 647.0),
            mk_span("Máy bơm PCCC", 110.0, 655.0, 220.0, 667.0),
            mk_span("Công suất 15kW", 110.0, 636.0, 220.0, 648.0),
            mk_span("14.500", 280.0, 650.0, 340.0, 662.0),
            mk_span("Cộng", 110.0, 607.0, 150.0, 619.0),
            mk_span("-1.250.000,50", 270.0, 607.0, 370.0, 619.0),
        ];

        let page = StructuredPageInput {
            name: "BaoCao".to_string(),
            spans,
            table_lines,
        };

        export_structured_to_xlsx(std::slice::from_ref(&page), &xlsx_path)
            .expect("structured xlsx");
        export_structured_to_docx(&[page], &docx_path).expect("structured docx");

        let mut xzip =
            zip::ZipArchive::new(File::open(&xlsx_path).expect("open xlsx")).expect("xzip");
        let mut sheet_xml = String::new();
        xzip.by_name("xl/worksheets/sheet1.xml")
            .expect("sheet1")
            .read_to_string(&mut sheet_xml)
            .expect("read sheet1");
        assert!(sheet_xml.contains("<mergeCells"));
        assert!(sheet_xml.contains("<mergeCell ref=\"B3:C3\"/>"));
        assert!(sheet_xml.contains("<mergeCell ref=\"A4:A5\"/>"));
        assert!(sheet_xml.contains("Máy bơm PCCC\nCông suất 15kW"));
        assert!(sheet_xml.contains("<v>14500</v>"));
        assert!(sheet_xml.contains("<v>-1250000.5</v>"));
        assert!(sheet_xml.contains("inlineStr\"><is><t xml:space=\"preserve\">00123</t>"));

        let mut dzip =
            zip::ZipArchive::new(File::open(&docx_path).expect("open docx")).expect("dzip");
        let mut doc_xml = String::new();
        dzip.by_name("word/document.xml")
            .expect("document.xml")
            .read_to_string(&mut doc_xml)
            .expect("read docx");
        assert!(doc_xml.contains("<w:tbl>"));
        assert!(doc_xml.contains("<w:gridSpan w:val=\"2\"/>"));
        assert!(doc_xml.contains("<w:vMerge w:val=\"restart\"/>"));
        assert!(doc_xml.contains("<w:vMerge/>"));
        assert!(doc_xml.contains("Đây là dòng một của đoạn văn bản và đây là dòng hai nối tiếp."));
        assert!(!doc_xml.contains("Heading1"));

        let _ = std::fs::remove_file(docx_path);
        let _ = std::fs::remove_file(xlsx_path);
    }
}

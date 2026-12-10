//! Pure-Rust OOXML export (`.docx` and `.xlsx`) preserving Vietnamese UTF-8 text safely.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs::File;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};
use zunpdf_core::{
    OfficeExportFormat, OfficeExportReport, ZunError, ZunResult, atomic_replace_file, next_temp_seq,
};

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

fn escape_xml(raw: &str) -> String {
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

fn write_zip_entries(entries: &[(&str, String)], out_path: &Path) -> ZunResult<u64> {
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
            zip.start_file(*name, opts)
                .map_err(|e| ZunError::InvalidArgument(format!("OOXML zip entry {name}: {e}")))?;
            zip.write_all(body.as_bytes())?;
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

fn build_docx_document_xml(pages: &[String], title: &str) -> String {
    let mut body = String::with_capacity(pages.iter().map(String::len).sum::<usize>() + 512);
    body.push_str(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:body>"#,
    );

    if !title.trim().is_empty() {
        let _ = write!(
            body,
            "<w:p><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            escape_xml(title.trim())
        );
    }

    if pages.is_empty() {
        body.push_str("<w:p><w:r><w:t></w:t></w:r></w:p>");
    } else {
        for (idx, page_text) in pages.iter().enumerate() {
            if idx > 0 {
                body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
            }
            for line in page_text.lines() {
                let cleaned = line.trim_end();
                if cleaned.is_empty() {
                    body.push_str("<w:p/>");
                } else {
                    let _ = write!(
                        body,
                        "<w:p><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                        escape_xml(cleaned)
                    );
                }
            }
        }
    }

    body.push_str(
        "<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/></w:sectPr></w:body></w:document>",
    );
    body
}

/// Export extracted Unicode text pages into a valid Word `.docx` OOXML package.
pub fn export_pages_to_docx(
    pages: &[String],
    title: &str,
    out_path: &Path,
) -> ZunResult<OfficeExportReport> {
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
</Types>"#.to_string();

    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#.to_string();

    let doc_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#.to_string();

    let styles = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults>
    <w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:cs="Arial"/><w:sz w:val="22"/><w:szCs w:val="22"/></w:rPr></w:rPrDefault>
    <w:pPrDefault><w:pPr><w:spacing w:after="100" w:line="288" w:lineRule="auto"/></w:pPr></w:pPrDefault>
  </w:docDefaults>
  <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:style>
</w:styles>"#.to_string();

    let doc_xml = build_docx_document_xml(pages, title);
    let size_bytes = write_zip_entries(
        &[
            ("[Content_Types].xml", content_types),
            ("_rels/.rels", rels),
            ("word/_rels/document.xml.rels", doc_rels),
            ("word/styles.xml", styles),
            ("word/document.xml", doc_xml),
        ],
        out_path,
    )?;

    Ok(OfficeExportReport {
        format: OfficeExportFormat::Docx,
        output_path: out_path.to_string_lossy().into_owned(),
        page_or_sheet_count: pages.len().max(1),
        output_size_mb: size_bytes as f64 / (1024.0 * 1024.0),
    })
}

fn col_index_to_letters(mut idx_1based: usize) -> String {
    let mut chars = Vec::new();
    while idx_1based > 0 {
        let rem = (idx_1based - 1) % 26;
        chars.push((b'A' + rem as u8) as char);
        idx_1based = (idx_1based - 1) / 26;
    }
    chars.into_iter().rev().collect()
}

fn unique_sheet_name(raw: &str, fallback_idx: usize, seen_lower: &mut HashSet<String>) -> String {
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

fn is_safe_excel_number(trimmed: &str) -> bool {
    if trimmed.starts_with('+') {
        return false;
    }
    let unsigned = trimmed.strip_prefix('-').unwrap_or(trimmed);
    if unsigned.is_empty() {
        return false;
    }
    if unsigned.starts_with('0') && unsigned.len() > 1 && !unsigned.starts_with("0.") {
        return false;
    }
    let sig_digits = unsigned.bytes().filter(u8::is_ascii_digit).count();
    if sig_digits == 0 || sig_digits > 15 {
        return false;
    }
    trimmed.parse::<f64>().is_ok_and(f64::is_finite)
}

fn build_worksheet_xml(tsv: &str) -> String {
    let mut xml = String::with_capacity(tsv.len() * 2 + 256);
    xml.push_str(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
    );

    for (row_idx, line) in tsv.lines().enumerate() {
        let row_num = row_idx + 1;
        let _ = write!(xml, "<row r=\"{row_num}\">");
        for (col_idx, cell) in line.split('\t').enumerate() {
            let trimmed = cell.trim();
            if trimmed.is_empty() {
                continue;
            }
            let cell_ref = format!("{}{}", col_index_to_letters(col_idx + 1), row_num);
            if is_safe_excel_number(trimmed) {
                let _ = write!(xml, "<c r=\"{cell_ref}\"><v>{trimmed}</v></c>");
            } else {
                let _ = write!(
                    xml,
                    "<c r=\"{cell_ref}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                    escape_xml(trimmed)
                );
            }
        }
        xml.push_str("</row>");
    }

    xml.push_str("</sheetData></worksheet>");
    xml
}

/// Export spatial table TSV sheets into a valid Excel `.xlsx` OOXML workbook.
pub fn export_tables_to_xlsx(
    sheets: &[(String, String)],
    out_path: &Path,
) -> ZunResult<OfficeExportReport> {
    let effective: Vec<(String, String)> = if sheets.is_empty() {
        vec![("Bang_1".to_string(), String::new())]
    } else {
        sheets.to_vec()
    };

    let mut content_types = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>"#,
    );
    let mut wb_sheets = String::new();
    let mut wb_rels = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );

    let mut owned_entries: Vec<(String, String)> = Vec::new();
    let mut seen_names = HashSet::new();
    for (idx, (name, tsv)) in effective.iter().enumerate() {
        let num = idx + 1;
        let sheet_name = escape_xml(&unique_sheet_name(name, num, &mut seen_names));
        let _ = writeln!(
            content_types,
            "  <Override PartName=\"/xl/worksheets/sheet{num}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"
        );
        let _ = write!(
            wb_sheets,
            "<sheet name=\"{sheet_name}\" sheetId=\"{num}\" r:id=\"rId{num}\"/>"
        );
        let _ = writeln!(
            wb_rels,
            "  <Relationship Id=\"rId{num}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{num}.xml\"/>"
        );
        owned_entries.push((
            format!("xl/worksheets/sheet{num}.xml"),
            build_worksheet_xml(tsv),
        ));
    }
    content_types.push_str("</Types>");
    wb_rels.push_str("</Relationships>");

    let workbook = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>{wb_sheets}</sheets></workbook>"#
    );
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#.to_string();

    owned_entries.push(("[Content_Types].xml".to_string(), content_types));
    owned_entries.push(("_rels/.rels".to_string(), rels));
    owned_entries.push(("xl/workbook.xml".to_string(), workbook));
    owned_entries.push(("xl/_rels/workbook.xml.rels".to_string(), wb_rels));

    let borrowed: Vec<(&str, String)> = owned_entries
        .iter()
        .map(|(k, v)| (k.as_str(), v.clone()))
        .collect();
    let size_bytes = write_zip_entries(&borrowed, out_path)?;

    Ok(OfficeExportReport {
        format: OfficeExportFormat::Xlsx,
        output_path: out_path.to_string_lossy().into_owned(),
        page_or_sheet_count: effective.len(),
        output_size_mb: size_bytes as f64 / (1024.0 * 1024.0),
    })
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;

    use super::*;

    #[test]
    fn exports_valid_docx_and_xlsx_preserving_vietnamese_utf8() {
        let tmp = std::env::temp_dir();
        let docx_path = tmp.join("zunpdf_test_export.docx");
        let xlsx_path = tmp.join("zunpdf_test_export.xlsx");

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

        let tsv = "Hạng mục\tSố lượng\tĐơn giá\nBình chữa cháy CO2\t12\t450000\nMã số\t00123\tĐạt";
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
        assert!(sheet_xml.contains("Bình chữa cháy CO2"));
        assert!(sheet_xml.contains("<c r=\"B2\"><v>12</v></c>"));
        assert!(sheet_xml.contains("inlineStr\"><is><t xml:space=\"preserve\">00123</t>"));

        let _ = std::fs::remove_file(docx_path);
        let _ = std::fs::remove_file(xlsx_path);
    }
}

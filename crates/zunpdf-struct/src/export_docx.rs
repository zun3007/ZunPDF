//! Pure-Rust Word (`.docx`) OOXML export with `<w:tbl>` (`<w:gridSpan>`, `<w:vMerge>`),
//! `xy_cut` `block_id` paragraph reflow, and zero filename `Heading1` injection.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;

use zunpdf_core::{
    OfficeExportFormat, OfficeExportReport, StructuredTable, TableCell, TextSpan, ZunResult,
    detect_tables, order_spans_xy_cut,
};

use crate::export_office::{StructuredPageInput, escape_xml, write_zip_entries};

fn join_block_spans_reflowed(spans: &[&TextSpan]) -> String {
    if spans.is_empty() {
        return String::new();
    }
    let mut lines: Vec<String> = Vec::new();
    let mut cur_line = String::new();
    let mut prev_cy: Option<f32> = None;

    for s in spans {
        let trimmed = s.text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let cy = f32::midpoint(s.rect.bottom, s.rect.top);
        let y_tol = (s.font_size_pt.max(6.0) * 0.55).max(3.5);
        if let Some(py) = prev_cy
            && (py - cy).abs() > y_tol
            && !cur_line.is_empty()
        {
            lines.push(std::mem::take(&mut cur_line));
        }
        if !cur_line.is_empty() {
            cur_line.push(' ');
        }
        cur_line.push_str(trimmed);
        prev_cy = Some(cy);
    }
    if !cur_line.is_empty() {
        lines.push(cur_line);
    }
    lines.join(" ")
}

fn emit_paragraph_xml(body: &mut String, text: &str) {
    if text.trim().is_empty() {
        return;
    }
    let _ = write!(
        body,
        "<w:p><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
        escape_xml(text)
    );
}

fn emit_cell_paragraphs(body: &mut String, text: &str, is_header: bool) {
    let lines: Vec<&str> = text
        .split('\n')
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() {
        body.push_str("<w:p><w:pPr><w:spacing w:after=\"40\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr></w:p>");
        return;
    }
    for line in lines {
        body.push_str("<w:p><w:pPr><w:spacing w:after=\"40\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:r>");
        if is_header {
            body.push_str("<w:rPr><w:b/></w:rPr>");
        }
        let _ = write!(
            body,
            "<w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            escape_xml(line)
        );
    }
}

fn compute_col_widths_dxa(table: &StructuredTable) -> Vec<u32> {
    let cols = usize::from(table.cols).max(1);
    let mut raw = vec![1.0_f32; cols];
    for cell in &table.cells {
        let cs = usize::from(cell.col_span.max(1));
        let col = usize::from(cell.col);
        if cs == 1 && col < cols {
            let w = cell.rect.width().abs();
            if w.is_finite() && w > 1.0 {
                raw[col] = raw[col].max(w);
            }
        }
    }
    let sum: f32 = raw.iter().sum::<f32>().max(1.0);
    let total_dxa = 9638.0_f32;
    raw.into_iter()
        .map(|w| ((w / sum) * total_dxa).round().max(600.0) as u32)
        .collect()
}

struct TableSpanMaps<'a> {
    by_origin: HashMap<(u16, u16), &'a TableCell>,
    vmerge_cont: HashMap<(u16, u16), u16>,
    covered: HashSet<(u16, u16)>,
}

fn build_table_span_maps(table: &StructuredTable) -> TableSpanMaps<'_> {
    let mut by_origin: HashMap<(u16, u16), &TableCell> = HashMap::with_capacity(table.cells.len());
    let mut vmerge_cont: HashMap<(u16, u16), u16> = HashMap::new();
    let mut covered: HashSet<(u16, u16)> = HashSet::new();

    for cell in &table.cells {
        let rs = cell.row_span.max(1);
        let cs = cell.col_span.max(1);
        by_origin.insert((cell.row, cell.col), cell);
        for dr in 0..rs {
            for dc in 0..cs {
                if (dr != 0 || dc != 0)
                    && let (Some(rr), Some(cc)) =
                        (cell.row.checked_add(dr), cell.col.checked_add(dc))
                {
                    covered.insert((rr, cc));
                }
            }
            if dr > 0
                && let Some(rr) = cell.row.checked_add(dr)
            {
                vmerge_cont.insert((rr, cell.col), cs);
            }
        }
    }
    TableSpanMaps {
        by_origin,
        vmerge_cont,
        covered,
    }
}

fn emit_table_row(body: &mut String, r: usize, rows: usize, cols: usize, maps: &TableSpanMaps<'_>) {
    body.push_str("<w:tr>");
    if r == 0 && rows > 1 {
        body.push_str("<w:trPr><w:tblHeader/></w:trPr>");
    }
    for c in 0..cols {
        let key = (r as u16, c as u16);
        if let Some(cell) = maps.by_origin.get(&key) {
            body.push_str("<w:tc><w:tcPr>");
            if cell.col_span > 1 {
                let _ = write!(body, "<w:gridSpan w:val=\"{}\"/>", cell.col_span);
            }
            if cell.row_span > 1 {
                body.push_str("<w:vMerge w:val=\"restart\"/>");
            }
            if r == 0 {
                body.push_str("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F1F5F9\"/>");
            }
            body.push_str("</w:tcPr>");
            emit_cell_paragraphs(body, &cell.text, r == 0);
            body.push_str("</w:tc>");
        } else if let Some(&span) = maps.vmerge_cont.get(&key) {
            body.push_str("<w:tc><w:tcPr>");
            if span > 1 {
                let _ = write!(body, "<w:gridSpan w:val=\"{span}\"/>");
            }
            body.push_str("<w:vMerge/></w:tcPr><w:p/></w:tc>");
        } else if !maps.covered.contains(&key) {
            body.push_str("<w:tc><w:p/></w:tc>");
        }
    }
    body.push_str("</w:tr>");
}

fn emit_word_table(body: &mut String, table: &StructuredTable) {
    let rows = usize::from(table.rows).max(1);
    let cols = usize::from(table.cols).max(1);
    let col_widths = compute_col_widths_dxa(table);
    let maps = build_table_span_maps(table);

    body.push_str(
        "<w:tbl><w:tblPr>\
         <w:tblW w:w=\"5000\" w:type=\"pct\"/>\
         <w:tblBorders>\
         <w:top w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"CBD5E1\"/>\
         <w:left w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"CBD5E1\"/>\
         <w:bottom w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"CBD5E1\"/>\
         <w:right w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"CBD5E1\"/>\
         <w:insideH w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"CBD5E1\"/>\
         <w:insideV w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"CBD5E1\"/>\
         </w:tblBorders>\
         <w:tblCellMar><w:top w:w=\"80\" w:type=\"dxa\"/><w:left w:w=\"120\" w:type=\"dxa\"/>\
         <w:bottom w:w=\"80\" w:type=\"dxa\"/><w:right w:w=\"120\" w:type=\"dxa\"/></w:tblCellMar>\
         </w:tblPr><w:tblGrid>",
    );
    for w in &col_widths {
        let _ = write!(body, "<w:gridCol w:w=\"{w}\"/>");
    }
    body.push_str("</w:tblGrid>");

    for r in 0..rows {
        emit_table_row(body, r, rows, cols, &maps);
    }
    body.push_str("</w:tbl>");
}

fn render_structured_page_body(body: &mut String, page: &StructuredPageInput) {
    let mut spans = page.spans.clone();
    for s in &mut spans {
        s.table_id = None;
        s.cell_row = None;
        s.cell_col = None;
        s.cell_rect = None;
    }
    let tables = detect_tables(&page.table_lines, &mut spans);
    order_spans_xy_cut(&mut spans);

    let table_by_id: HashMap<u16, &StructuredTable> =
        tables.iter().map(|t| (t.table_id, t)).collect();
    let mut emitted_tables = HashSet::new();
    let mut cur_block_id: Option<u32> = None;
    let mut cur_block_spans: Vec<&TextSpan> = Vec::new();

    for span in &spans {
        if let Some(tid) = span.table_id {
            if !cur_block_spans.is_empty() {
                emit_paragraph_xml(body, &join_block_spans_reflowed(&cur_block_spans));
                cur_block_spans.clear();
                cur_block_id = None;
            }
            if emitted_tables.insert(tid)
                && let Some(tbl) = table_by_id.get(&tid)
            {
                emit_word_table(body, tbl);
            }
            continue;
        }
        if span.text.trim().is_empty() {
            continue;
        }
        if cur_block_id != Some(span.block_id) {
            if !cur_block_spans.is_empty() {
                emit_paragraph_xml(body, &join_block_spans_reflowed(&cur_block_spans));
                cur_block_spans.clear();
            }
            cur_block_id = Some(span.block_id);
        }
        cur_block_spans.push(span);
    }
    if !cur_block_spans.is_empty() {
        emit_paragraph_xml(body, &join_block_spans_reflowed(&cur_block_spans));
    }
}

fn write_docx_package(
    doc_xml: String,
    page_count: usize,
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
</w:styles>"#.to_string();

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
        page_or_sheet_count: page_count.max(1),
        output_size_mb: size_bytes as f64 / (1024.0 * 1024.0),
    })
}

/// Export structured PDF pages (`TextSpan`s + `TableLineSegments`) into `.docx` with genuine
/// `<w:tbl>` tables (`<w:gridSpan>`, `<w:vMerge>`) and `xy_cut` `block_id` narrative reflow.
pub fn export_structured_to_docx(
    pages: &[StructuredPageInput],
    out_path: &Path,
) -> ZunResult<OfficeExportReport> {
    let mut body = String::with_capacity(4096);
    body.push_str(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:body>"#,
    );

    let before_len = body.len();
    for (idx, page) in pages.iter().enumerate() {
        if idx > 0 {
            body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
        }
        render_structured_page_body(&mut body, page);
    }
    if body.len() == before_len {
        body.push_str("<w:p><w:r><w:t></w:t></w:r></w:p>");
    }

    body.push_str(
        "<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/></w:sectPr></w:body></w:document>",
    );
    write_docx_package(body, pages.len(), out_path)
}

fn build_plain_docx_document_xml(pages: &[String]) -> String {
    let mut body = String::with_capacity(pages.iter().map(String::len).sum::<usize>() + 512);
    body.push_str(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:body>"#,
    );

    let before_len = body.len();
    for (idx, page_text) in pages.iter().enumerate() {
        if idx > 0 {
            body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
        }
        let mut para_buf = String::new();
        for line in page_text.lines() {
            let cleaned = line.trim();
            if cleaned.is_empty() {
                if !para_buf.is_empty() {
                    emit_paragraph_xml(&mut body, &para_buf);
                    para_buf.clear();
                }
            } else {
                if !para_buf.is_empty() {
                    para_buf.push(' ');
                }
                para_buf.push_str(cleaned);
            }
        }
        if !para_buf.is_empty() {
            emit_paragraph_xml(&mut body, &para_buf);
        }
    }
    if body.len() == before_len {
        body.push_str("<w:p><w:r><w:t></w:t></w:r></w:p>");
    }

    body.push_str(
        "<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/></w:sectPr></w:body></w:document>",
    );
    body
}

/// Export extracted Unicode text pages into a valid Word `.docx` OOXML package
/// without injecting a fake `Heading1` title from the filename.
pub fn export_pages_to_docx(
    pages: &[String],
    _title: &str,
    out_path: &Path,
) -> ZunResult<OfficeExportReport> {
    let doc_xml = build_plain_docx_document_xml(pages);
    write_docx_package(doc_xml, pages.len(), out_path)
}

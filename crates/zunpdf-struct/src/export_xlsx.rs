//! Pure-Rust Excel (`.xlsx`) OOXML export with `table_lattice`, `xy_cut`,
//! Vietnamese accounting number parsing, `<mergeCells>`, `<cols>`, and `xl/styles.xml`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;

use zunpdf_core::{
    OfficeExportFormat, OfficeExportReport, StructuredTable, TableCell, TextSpan, ZunResult,
    detect_tables, order_spans_xy_cut,
};

use crate::export_office::{StructuredPageInput, escape_xml, unique_sheet_name, write_zip_entries};

/// Parsed numeric value distinguishing integer vs decimal for Excel number formatting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ParsedOfficeNumber {
    Integer(i64),
    Decimal(f64),
}

impl ParsedOfficeNumber {
    #[must_use]
    pub fn as_f64(self) -> f64 {
        match self {
            Self::Integer(i) => i as f64,
            Self::Decimal(f) => f,
        }
    }
}

fn is_valid_grouped_int(parts: &[&str]) -> bool {
    let Some((&first, rest)) = parts.split_first() else {
        return false;
    };
    if first.is_empty()
        || first.len() > 3
        || !first.bytes().all(|b| b.is_ascii_digit())
        || (first.len() > 1 && first.starts_with('0'))
        || (first == "0" && !rest.is_empty())
    {
        return false;
    }
    rest.iter()
        .all(|g| g.len() == 3 && g.bytes().all(|b| b.is_ascii_digit()))
}

fn count_significant_digits(int_digits: &str, frac_digits: &str) -> usize {
    let trimmed_int = int_digits.trim_start_matches('0');
    if frac_digits.is_empty() {
        return trimmed_int.len().max(1);
    }
    let trimmed_frac = frac_digits.trim_end_matches('0');
    if trimmed_int.is_empty() {
        let lead_frac_zeros = frac_digits.bytes().take_while(|&b| b == b'0').count();
        trimmed_frac.len().saturating_sub(lead_frac_zeros)
    } else {
        trimmed_int.len() + trimmed_frac.len()
    }
}

fn normalize_plain_digits(body: &str) -> Option<(String, String)> {
    if body.len() > 1 && body.starts_with('0') {
        return None;
    }
    Some((body.to_string(), String::new()))
}

fn normalize_mixed_separators(
    body: &str,
    last_dot: usize,
    last_comma: usize,
) -> Option<(String, String)> {
    let (int_part, frac_part, group_sep) = if last_comma > last_dot {
        let (i, f) = body.split_at(last_comma);
        (i, &f[1..], '.')
    } else {
        let (i, f) = body.split_at(last_dot);
        (i, &f[1..], ',')
    };
    if frac_part.is_empty() || !frac_part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let groups: Vec<&str> = int_part.split(group_sep).collect();
    if !is_valid_grouped_int(&groups) {
        return None;
    }
    Some((groups.concat(), frac_part.to_string()))
}

fn normalize_dots_only(body: &str, dots: usize) -> Option<(String, String)> {
    let groups: Vec<&str> = body.split('.').collect();
    if dots > 1 {
        if !is_valid_grouped_int(&groups) {
            return None;
        }
        return Some((groups.concat(), String::new()));
    }
    let (left, right) = (groups[0], groups[1]);
    if left.is_empty() || right.is_empty() {
        return None;
    }
    if left.len() > 1 && left.starts_with('0') {
        return None;
    }
    if left != "0" && left.len() <= 3 && right.len() == 3 {
        // Vietnamese accounting thousands dot (e.g. "14.500" -> 14500)
        return Some((format!("{left}{right}"), String::new()));
    }
    Some((left.to_string(), right.to_string()))
}

fn normalize_commas_only(body: &str, commas: usize) -> Option<(String, String)> {
    let groups: Vec<&str> = body.split(',').collect();
    if commas > 1 {
        if !is_valid_grouped_int(&groups) {
            return None;
        }
        return Some((groups.concat(), String::new()));
    }
    let (left, right) = (groups[0], groups[1]);
    if left.is_empty() || right.is_empty() {
        return None;
    }
    if left.len() > 1 && left.starts_with('0') {
        return None;
    }
    if left != "0" && left.len() <= 3 && right.len() == 3 {
        // Ambiguous between VN 3-decimal (1,234) and US thousands (1,234): keep string
        return None;
    }
    Some((left.to_string(), right.to_string()))
}

fn split_signed_body(raw: &str) -> Option<(bool, &str)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('+') {
        return None;
    }
    let (neg, body) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed),
    };
    let valid_chars = !body.is_empty()
        && body
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'.' || b == b',')
        && !body.starts_with(['.', ','])
        && !body.ends_with(['.', ',']);
    valid_chars.then_some((neg, body))
}

fn normalize_office_digits(body: &str) -> Option<(String, String)> {
    let dots = body.bytes().filter(|&b| b == b'.').count();
    let commas = body.bytes().filter(|&b| b == b',').count();
    match (dots, commas) {
        (0, 0) => normalize_plain_digits(body),
        (1.., 1..) => {
            let last_dot = body.rfind('.')?;
            let last_comma = body.rfind(',')?;
            normalize_mixed_separators(body, last_dot, last_comma)
        }
        (1.., 0) => normalize_dots_only(body, dots),
        (0, 1..) => normalize_commas_only(body, commas),
    }
}

/// Parse Vietnamese accounting or US numeric strings while preserving IDs, leading zeros,
/// dates, and codes as strings.
#[must_use]
pub fn parse_office_number(raw: &str) -> Option<ParsedOfficeNumber> {
    let (neg, body) = split_signed_body(raw)?;
    let (int_digits, frac_digits) = normalize_office_digits(body)?;
    if count_significant_digits(&int_digits, &frac_digits) > 15 {
        return None;
    }

    let sign = if neg { "-" } else { "" };
    if frac_digits.is_empty() || frac_digits.bytes().all(|b| b == b'0') {
        if int_digits.trim_start_matches('0').len() > 15 {
            return None;
        }
        let parsed = format!("{sign}{int_digits}")
            .parse::<i64>()
            .ok()
            .map(|v| if v == 0 { 0 } else { v })?;
        return Some(ParsedOfficeNumber::Integer(parsed));
    }

    format!("{sign}{int_digits}.{frac_digits}")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .map(|v| ParsedOfficeNumber::Decimal(if v == 0.0 { 0.0 } else { v }))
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

fn build_styles_xml() -> String {
    r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <numFmts count="2">
    <numFmt numFmtId="164" formatCode="#,##0"/>
    <numFmt numFmtId="165" formatCode="#,##0.##"/>
  </numFmts>
  <fonts count="2">
    <font><sz val="11"/><name val="Calibri"/></font>
    <font><b/><sz val="11"/><name val="Calibri"/></font>
  </fonts>
  <fills count="3">
    <fill><patternFill patternType="none"/></fill>
    <fill><patternFill patternType="gray125"/></fill>
    <fill><patternFill patternType="solid"><fgColor rgb="FFF1F5F9"/></patternFill></fill>
  </fills>
  <borders count="2">
    <border><left/><right/><top/><bottom/><diagonal/></border>
    <border>
      <left style="thin"><color rgb="FFCBD5E1"/></left>
      <right style="thin"><color rgb="FFCBD5E1"/></right>
      <top style="thin"><color rgb="FFCBD5E1"/></top>
      <bottom style="thin"><color rgb="FFCBD5E1"/></bottom>
      <diagonal/>
    </border>
  </borders>
  <cellStyleXfs count="1">
    <xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>
  </cellStyleXfs>
  <cellXfs count="7">
    <xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment wrapText="1" vertical="top"/></xf>
    <xf numFmtId="0" fontId="0" fillId="0" borderId="1" xfId="0" applyBorder="1" applyAlignment="1"><alignment wrapText="1" vertical="top"/></xf>
    <xf numFmtId="0" fontId="1" fillId="2" borderId="1" xfId="0" applyFont="1" applyFill="1" applyBorder="1" applyAlignment="1"><alignment wrapText="1" vertical="center" horizontal="center"/></xf>
    <xf numFmtId="164" fontId="0" fillId="0" borderId="1" xfId="0" applyNumberFormat="1" applyBorder="1" applyAlignment="1"><alignment vertical="top" horizontal="right"/></xf>
    <xf numFmtId="165" fontId="0" fillId="0" borderId="1" xfId="0" applyNumberFormat="1" applyBorder="1" applyAlignment="1"><alignment vertical="top" horizontal="right"/></xf>
    <xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1" applyAlignment="1"><alignment vertical="top" horizontal="right"/></xf>
    <xf numFmtId="165" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1" applyAlignment="1"><alignment vertical="top" horizontal="right"/></xf>
  </cellXfs>
  <cellStyles count="1">
    <cellStyle name="Normal" xfId="0" builtinId="0"/>
  </cellStyles>
</styleSheet>"##.to_string()
}

#[derive(Clone)]
struct SheetCellEntry {
    col_1based: usize,
    text: String,
    is_header: bool,
    is_table: bool,
    is_covered_merge: bool,
}

struct SheetGrid {
    rows: Vec<(usize, Vec<SheetCellEntry>)>,
    merges: Vec<String>,
    col_widths: Vec<f64>,
}

fn update_col_width(col_widths: &mut Vec<f64>, col_0based: usize, text: &str, col_span: usize) {
    let max_line = text
        .split('\n')
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(0);
    let per_col = (max_line as f64 / col_span.max(1) as f64) + 3.0;
    if col_widths.len() <= col_0based {
        col_widths.resize(col_0based + 1, 8.0);
    }
    col_widths[col_0based] = col_widths[col_0based].max(per_col).clamp(8.0, 60.0);
}

fn append_table_to_grid(
    table: &StructuredTable,
    base_row_1based: usize,
    grid: &mut SheetGrid,
) -> usize {
    let rows = usize::from(table.rows).max(1);
    let cols = usize::from(table.cols).max(1);
    let mut cell_map: HashMap<(u16, u16), &TableCell> = HashMap::with_capacity(table.cells.len());
    let mut covered: HashSet<(u16, u16)> = HashSet::new();

    for cell in &table.cells {
        cell_map.insert((cell.row, cell.col), cell);
        let rs = cell.row_span.max(1);
        let cs = cell.col_span.max(1);
        if rs > 1 || cs > 1 {
            let r0 = base_row_1based + usize::from(cell.row);
            let c0 = usize::from(cell.col) + 1;
            let r1 = r0 + usize::from(rs) - 1;
            let c1 = c0 + usize::from(cs) - 1;
            grid.merges.push(format!(
                "{}{r0}:{}{r1}",
                col_index_to_letters(c0),
                col_index_to_letters(c1)
            ));
        }
        for dr in 0..rs {
            for dc in 0..cs {
                if (dr != 0 || dc != 0)
                    && let (Some(rr), Some(cc)) =
                        (cell.row.checked_add(dr), cell.col.checked_add(dc))
                {
                    covered.insert((rr, cc));
                }
            }
        }
    }

    for r in 0..rows {
        let row_num = base_row_1based + r;
        let mut entries = Vec::with_capacity(cols);
        for c in 0..cols {
            let key = (r as u16, c as u16);
            if let Some(cell) = cell_map.get(&key) {
                let text = cell.text.trim().to_string();
                update_col_width(
                    &mut grid.col_widths,
                    c,
                    &text,
                    usize::from(cell.col_span.max(1)),
                );
                entries.push(SheetCellEntry {
                    col_1based: c + 1,
                    text,
                    is_header: r == 0,
                    is_table: true,
                    is_covered_merge: false,
                });
            } else if covered.contains(&key) {
                entries.push(SheetCellEntry {
                    col_1based: c + 1,
                    text: String::new(),
                    is_header: r == 0,
                    is_table: true,
                    is_covered_merge: true,
                });
            }
        }
        grid.rows.push((row_num, entries));
    }
    base_row_1based + rows
}

fn append_narrative_spans(spans: &[&TextSpan], base_row_1based: &mut usize, grid: &mut SheetGrid) {
    let mut by_block: BTreeMap<u32, Vec<&TextSpan>> = BTreeMap::new();
    for s in spans {
        if !s.text.trim().is_empty() {
            by_block.entry(s.block_id).or_default().push(s);
        }
    }
    for block_spans in by_block.into_values() {
        let text = block_spans
            .iter()
            .map(|s| s.text.trim())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if text.is_empty() {
            continue;
        }
        update_col_width(&mut grid.col_widths, 0, &text, 1);
        grid.rows.push((
            *base_row_1based,
            vec![SheetCellEntry {
                col_1based: 1,
                text,
                is_header: false,
                is_table: false,
                is_covered_merge: false,
            }],
        ));
        *base_row_1based += 1;
    }
}

fn build_structured_sheet_grid(page: &StructuredPageInput) -> SheetGrid {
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
    let mut grid = SheetGrid {
        rows: Vec::new(),
        merges: Vec::new(),
        col_widths: Vec::new(),
    };
    let mut next_row = 1_usize;
    let mut emitted_tables = HashSet::new();
    let mut pending_free: Vec<&TextSpan> = Vec::new();

    for span in &spans {
        if let Some(tid) = span.table_id {
            if !pending_free.is_empty() {
                append_narrative_spans(&pending_free, &mut next_row, &mut grid);
                pending_free.clear();
            }
            if emitted_tables.insert(tid)
                && let Some(tbl) = table_by_id.get(&tid)
            {
                if next_row > 1 {
                    next_row += 1;
                }
                next_row = append_table_to_grid(tbl, next_row, &mut grid);
            }
        } else {
            pending_free.push(span);
        }
    }
    if !pending_free.is_empty() {
        append_narrative_spans(&pending_free, &mut next_row, &mut grid);
    }
    grid
}

fn consume_quoted_tsv_char(
    ch: char,
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    cell: &mut String,
    in_quotes: &mut bool,
) {
    if ch == '"' {
        if chars.peek() == Some(&'"') {
            let _ = chars.next();
            cell.push('"');
        } else {
            *in_quotes = false;
        }
    } else if ch != '\r' {
        cell.push(ch);
    }
}

/// Parse RFC 4180 TSV text so quoted multi-line cells remain single cells.
#[must_use]
pub fn parse_rfc4180_tsv(tsv: &str) -> Vec<Vec<String>> {
    if tsv.is_empty() {
        return Vec::new();
    }
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut chars = tsv.chars().peekable();
    let mut in_quotes = false;
    let mut at_cell_start = true;

    while let Some(ch) = chars.next() {
        if in_quotes {
            consume_quoted_tsv_char(ch, &mut chars, &mut cell, &mut in_quotes);
            continue;
        }
        if at_cell_start && ch == '"' {
            in_quotes = true;
            at_cell_start = false;
            continue;
        }
        match ch {
            '\t' => {
                row.push(std::mem::take(&mut cell));
                at_cell_start = true;
            }
            '\n' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
                at_cell_start = true;
            }
            '\r' => {}
            other => {
                cell.push(other);
                at_cell_start = false;
            }
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

fn build_tsv_sheet_grid(tsv: &str) -> SheetGrid {
    let parsed_rows = parse_rfc4180_tsv(tsv);
    let mut grid = SheetGrid {
        rows: Vec::with_capacity(parsed_rows.len()),
        merges: Vec::new(),
        col_widths: Vec::new(),
    };
    for (r_idx, row) in parsed_rows.into_iter().enumerate() {
        let mut entries = Vec::with_capacity(row.len());
        for (c_idx, raw) in row.into_iter().enumerate() {
            let trimmed = raw.trim().to_string();
            if trimmed.is_empty() {
                continue;
            }
            update_col_width(&mut grid.col_widths, c_idx, &trimmed, 1);
            entries.push(SheetCellEntry {
                col_1based: c_idx + 1,
                text: trimmed,
                is_header: r_idx == 0,
                is_table: true,
                is_covered_merge: false,
            });
        }
        if !entries.is_empty() {
            grid.rows.push((r_idx + 1, entries));
        }
    }
    grid
}

fn write_cell_xml(xml: &mut String, row_num: usize, entry: &SheetCellEntry) {
    let cell_ref = format!("{}{}", col_index_to_letters(entry.col_1based), row_num);
    if entry.is_covered_merge || entry.text.is_empty() {
        let style = if entry.is_table {
            if entry.is_header { 2 } else { 1 }
        } else {
            0
        };
        let _ = write!(xml, "<c r=\"{cell_ref}\" s=\"{style}\"/>");
        return;
    }
    if entry.is_header && entry.is_table {
        let _ = write!(
            xml,
            "<c r=\"{cell_ref}\" s=\"2\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
            escape_xml(&entry.text)
        );
        return;
    }
    match parse_office_number(&entry.text) {
        Some(ParsedOfficeNumber::Integer(v)) => {
            let style = if entry.is_table { 3 } else { 5 };
            let _ = write!(xml, "<c r=\"{cell_ref}\" s=\"{style}\"><v>{v}</v></c>");
        }
        Some(ParsedOfficeNumber::Decimal(v)) => {
            let style = if entry.is_table { 4 } else { 6 };
            let _ = write!(xml, "<c r=\"{cell_ref}\" s=\"{style}\"><v>{v}</v></c>");
        }
        None => {
            let style = u8::from(entry.is_table);
            let _ = write!(
                xml,
                "<c r=\"{cell_ref}\" s=\"{style}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                escape_xml(&entry.text)
            );
        }
    }
}

fn render_worksheet_xml(grid: &SheetGrid) -> String {
    let mut xml = String::with_capacity(grid.rows.len() * 128 + 256);
    xml.push_str(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
    );
    if !grid.col_widths.is_empty() {
        xml.push_str("<cols>");
        for (idx, w) in grid.col_widths.iter().enumerate() {
            let col_num = idx + 1;
            let clamped = w.clamp(8.0, 60.0);
            let _ = write!(
                xml,
                "<col min=\"{col_num}\" max=\"{col_num}\" width=\"{clamped:.2}\" customWidth=\"1\"/>"
            );
        }
        xml.push_str("</cols>");
    }
    xml.push_str("<sheetData>");
    for (row_num, entries) in &grid.rows {
        let _ = write!(xml, "<row r=\"{row_num}\">");
        for entry in entries {
            write_cell_xml(&mut xml, *row_num, entry);
        }
        xml.push_str("</row>");
    }
    xml.push_str("</sheetData>");
    if !grid.merges.is_empty() {
        let _ = write!(xml, "<mergeCells count=\"{}\">", grid.merges.len());
        for m in &grid.merges {
            let _ = write!(xml, "<mergeCell ref=\"{m}\"/>");
        }
        xml.push_str("</mergeCells>");
    }
    xml.push_str("</worksheet>");
    xml
}

fn write_xlsx_package(
    sheets: &[(String, SheetGrid)],
    out_path: &Path,
) -> ZunResult<OfficeExportReport> {
    let mut content_types = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>"#,
    );
    let mut wb_sheets = String::new();
    let mut wb_rels = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );

    let mut owned_entries: Vec<(String, String)> = Vec::new();
    let mut seen_names = HashSet::new();
    let sheet_count = sheets.len();
    for (idx, (name, grid)) in sheets.iter().enumerate() {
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
            render_worksheet_xml(grid),
        ));
    }
    let styles_rid = sheet_count + 1;
    let _ = writeln!(
        wb_rels,
        "  <Relationship Id=\"rId{styles_rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>"
    );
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
    owned_entries.push(("xl/styles.xml".to_string(), build_styles_xml()));
    owned_entries.push(("xl/workbook.xml".to_string(), workbook));
    owned_entries.push(("xl/_rels/workbook.xml.rels".to_string(), wb_rels));

    let size_bytes = write_zip_entries(&owned_entries, out_path)?;

    Ok(OfficeExportReport {
        format: OfficeExportFormat::Xlsx,
        output_path: out_path.to_string_lossy().into_owned(),
        page_or_sheet_count: sheet_count,
        output_size_mb: size_bytes as f64 / (1024.0 * 1024.0),
    })
}

/// Export structured PDF pages (`TextSpan`s + `TableLineSegments`) into `.xlsx` using
/// `detect_tables` + `order_spans_xy_cut`, `<mergeCells>`, wrapped cells, and VN number parsing.
pub fn export_structured_to_xlsx(
    pages: &[StructuredPageInput],
    out_path: &Path,
) -> ZunResult<OfficeExportReport> {
    let grids: Vec<(String, SheetGrid)> = if pages.is_empty() {
        vec![(
            "Bang_1".to_string(),
            SheetGrid {
                rows: Vec::new(),
                merges: Vec::new(),
                col_widths: Vec::new(),
            },
        )]
    } else {
        pages
            .iter()
            .enumerate()
            .map(|(idx, p)| {
                let name = if p.name.trim().is_empty() {
                    format!("Trang_{}", idx + 1)
                } else {
                    p.name.clone()
                };
                (name, build_structured_sheet_grid(p))
            })
            .collect()
    };
    write_xlsx_package(&grids, out_path)
}

/// Export spatial table RFC 4180 TSV sheets into a valid Excel `.xlsx` OOXML workbook.
pub fn export_tables_to_xlsx(
    sheets: &[(String, String)],
    out_path: &Path,
) -> ZunResult<OfficeExportReport> {
    let grids: Vec<(String, SheetGrid)> = if sheets.is_empty() {
        vec![(
            "Bang_1".to_string(),
            SheetGrid {
                rows: Vec::new(),
                merges: Vec::new(),
                col_widths: Vec::new(),
            },
        )]
    } else {
        sheets
            .iter()
            .map(|(name, tsv)| (name.clone(), build_tsv_sheet_grid(tsv)))
            .collect()
    };
    write_xlsx_package(&grids, out_path)
}

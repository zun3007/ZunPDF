//! Unicode-normalized Vietnamese full-text search, `AcroForm` `/V` indexing, and clickable links.

use std::collections::HashMap;

use pdfium_render::prelude::*;
use unicode_normalization::UnicodeNormalization;
use zunpdf_core::{
    OcrTextBlock, PdfLinkRegion, PdfRect, SearchDocumentResponse, SearchMatch, SearchOptions,
    TableLineSegments, ZunError, ZunResult,
};

use crate::legacy_vn::{
    LegacyVnEncoding, decode_tcvn3_char, decode_vni_standalone, detect_legacy_vn_font,
    try_combine_vni_pair,
};
use crate::text::{
    char_effective_rect, is_vni_combinable_base, merge_live_ocr_spans, to_core_rect, union_rects,
};
use crate::vector_rules::extract_page_ruling_lines;

/// Per-page character extraction and encoding diagnostics returned alongside search hits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SearchPageStats {
    pub total_chars: usize,
    pub unicode_map_error_chars: usize,
    pub has_legacy_encoding: bool,
}

impl SearchPageStats {
    /// Ratio of characters with missing/broken `ToUnicode` `CMap` entries (`0.0..=1.0`).
    #[must_use]
    pub fn unicode_map_error_ratio(self) -> f32 {
        if self.total_chars == 0 {
            0.0
        } else {
            self.unicode_map_error_chars as f32 / self.total_chars as f32
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct RawIndexedChar {
    ch: char,
    rect: Option<PdfRect>,
}

#[derive(Debug, Clone, Copy)]
struct SearchToken {
    ch: char,
    disp_idx: usize,
    rect: Option<PdfRect>,
}

fn is_combining_mark(ch: char) -> bool {
    matches!(
        ch,
        '\u{0300}'..='\u{036F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}

fn fold_hyphen_char(ch: char) -> char {
    match ch {
        '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2014}' | '\u{2212}' => '-',
        _ => ch,
    }
}

fn strip_vietnamese_diacritics(ch: char, out: &mut Vec<char>) {
    match ch {
        'Đ' => out.push('D'),
        'đ' => out.push('d'),
        'Ł' => out.push('L'),
        'ł' => out.push('l'),
        'Ø' => out.push('O'),
        'ø' => out.push('o'),
        other => {
            for decomposed in other.nfd() {
                if !is_combining_mark(decomposed) {
                    out.push(decomposed);
                }
            }
        }
    }
}

fn push_folded_char(ch: char, match_case: bool, match_diacritics: bool, out: &mut Vec<char>) {
    if ch == '\u{00AD}' {
        return;
    }
    let normalized_ch = fold_hyphen_char(ch);
    let mut base_chars = Vec::with_capacity(2);
    if match_diacritics {
        base_chars.push(normalized_ch);
    } else {
        strip_vietnamese_diacritics(normalized_ch, &mut base_chars);
    }
    for bc in base_chars {
        if match_case {
            out.push(bc);
        } else {
            for lc in bc.to_lowercase() {
                if !is_combining_mark(lc) || match_diacritics {
                    out.push(lc);
                }
            }
        }
    }
}

/// Normalize and fold a search query into comparable characters.
fn fold_query_tokens(query: &str, options: &SearchOptions) -> Vec<char> {
    let mut folded = Vec::new();
    let mut last_was_space = true;
    for ch in query.nfc() {
        if ch == '\u{00AD}' {
            continue;
        }
        if ch.is_whitespace() {
            if !last_was_space {
                folded.push(' ');
                last_was_space = true;
            }
            continue;
        }
        let prev_len = folded.len();
        push_folded_char(
            ch,
            options.match_case,
            options.match_diacritics,
            &mut folded,
        );
        if folded.len() > prev_len {
            last_was_space = false;
        }
    }
    while folded.last() == Some(&' ') {
        folded.pop();
    }
    folded
}

fn push_vni_char(
    raw: &mut Vec<RawIndexedChar>,
    pending_vni_base: &mut Option<char>,
    uc: char,
    rect: Option<PdfRect>,
) {
    if let Some(base) = pending_vni_base.take()
        && let Some(combined) = try_combine_vni_pair(base, uc)
        && let Some(last) = raw.last_mut()
    {
        last.ch = combined;
        last.rect = match (last.rect, rect) {
            (Some(a), Some(b)) => Some(PdfRect::new(
                a.left.min(b.left),
                a.bottom.min(b.bottom),
                a.right.max(b.right),
                a.top.max(b.top),
            )),
            (a, b) => a.or(b),
        };
        return;
    }
    raw.push(RawIndexedChar {
        ch: decode_vni_standalone(uc),
        rect,
    });
    if is_vni_combinable_base(uc) {
        *pending_vni_base = Some(uc);
    }
}

fn push_raw_text_char(
    raw: &mut Vec<RawIndexedChar>,
    pending_vni_base: &mut Option<char>,
    ch: &PdfPageTextChar<'_>,
    stats: &mut SearchPageStats,
) {
    stats.total_chars += 1;
    // Note: pdfium-render 0.9.7 inverts FPDFText_HasUnicodeMapError (1 => Ok(false), 0 => Ok(true)).
    if matches!(ch.has_unicode_map_error(), Ok(false)) || ch.unicode_char().is_none() {
        stats.unicode_map_error_chars += 1;
    }
    let legacy_enc = detect_legacy_vn_font(&ch.font_name());
    if legacy_enc.is_some() {
        stats.has_legacy_encoding = true;
    }
    let Some(uc) = ch.unicode_char() else {
        *pending_vni_base = None;
        raw.push(RawIndexedChar {
            ch: ' ',
            rect: None,
        });
        return;
    };
    let rect = char_effective_rect(ch);
    match legacy_enc {
        Some(LegacyVnEncoding::Tcvn3 { all_caps }) => {
            *pending_vni_base = None;
            raw.push(RawIndexedChar {
                ch: decode_tcvn3_char(uc, all_caps),
                rect,
            });
        }
        Some(LegacyVnEncoding::Vni) => push_vni_char(raw, pending_vni_base, uc, rect),
        None => {
            *pending_vni_base = None;
            raw.push(RawIndexedChar { ch: uc, rect });
        }
    }
}

fn append_live_ocr_chars(
    page: &PdfPage<'_>,
    ocr_blocks: &[OcrTextBlock],
    table_lines: Option<&TableLineSegments>,
    raw: &mut Vec<RawIndexedChar>,
    stats: &mut SearchPageStats,
) {
    let owned_lines;
    let lines = if let Some(l) = table_lines {
        l
    } else {
        owned_lines = extract_page_ruling_lines(page);
        &owned_lines
    };
    let ordered = merge_live_ocr_spans(Vec::new(), ocr_blocks, Some(lines), None);
    for span in ordered {
        if !raw.is_empty() {
            raw.push(RawIndexedChar {
                ch: ' ',
                rect: None,
            });
        }
        for (idx, ch) in span.text.chars().enumerate() {
            let rect = span.char_boxes.get(idx).copied().or(Some(span.rect));
            raw.push(RawIndexedChar { ch, rect });
            stats.total_chars += 1;
        }
    }
}

fn extract_raw_page_chars(
    page: &PdfPage<'_>,
    ocr_blocks: Option<&[OcrTextBlock]>,
    table_lines: Option<&TableLineSegments>,
) -> ZunResult<(Vec<RawIndexedChar>, SearchPageStats)> {
    let text_page = page
        .text()
        .map_err(|err| ZunError::PdfOpen(format!("Text load failure: {err}")))?;
    let mut stats = SearchPageStats::default();
    let mut raw = Vec::new();
    let mut pending_vni_base: Option<char> = None;

    for ch in text_page.chars().iter() {
        push_raw_text_char(&mut raw, &mut pending_vni_base, &ch, &mut stats);
    }

    let has_native_text = raw.iter().any(|r| !r.ch.is_whitespace());
    if !has_native_text
        && let Some(blocks) = ocr_blocks
        && !blocks.is_empty()
    {
        raw.clear();
        stats.total_chars = 0;
        append_live_ocr_chars(page, blocks, table_lines, &mut raw, &mut stats);
    }

    append_acroform_widget_values(page, &mut raw);
    Ok((raw, stats))
}

fn append_acroform_widget_values(page: &PdfPage<'_>, raw: &mut Vec<RawIndexedChar>) {
    for annot in page.annotations().iter() {
        let Some(field) = annot.as_form_field() else {
            continue;
        };
        let val = match field {
            PdfFormField::Text(t) => t.value(),
            PdfFormField::ComboBox(cb) => cb.value(),
            PdfFormField::ListBox(lb) => lb.value(),
            _ => None,
        };
        let Some(text) = val else {
            continue;
        };
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let rect = annot.bounds().ok().map(to_core_rect);
        if !raw.is_empty() {
            raw.push(RawIndexedChar {
                ch: ' ',
                rect: None,
            });
        }
        for ch in trimmed.chars() {
            raw.push(RawIndexedChar { ch, rect });
        }
    }
}

fn normalize_display_chars(raw: &[RawIndexedChar]) -> Vec<RawIndexedChar> {
    let mut disp = Vec::with_capacity(raw.len());
    let mut i = 0;
    let mut cluster = String::with_capacity(4);
    while i < raw.len() {
        let base = raw[i];
        if base.ch == '\u{00AD}' {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < raw.len() && is_combining_mark(raw[j].ch) {
            j += 1;
        }
        if j == i + 1 {
            disp.push(base);
        } else {
            cluster.clear();
            let mut rects = Vec::with_capacity(j - i);
            for item in &raw[i..j] {
                cluster.push(item.ch);
                if let Some(r) = item.rect {
                    rects.push(r);
                }
            }
            let merged_rect = union_rects(&rects);
            for norm_ch in cluster.nfc() {
                disp.push(RawIndexedChar {
                    ch: norm_ch,
                    rect: merged_rect,
                });
            }
        }
        i = j;
    }
    disp
}

fn build_search_tokens(disp: &[RawIndexedChar], options: &SearchOptions) -> Vec<SearchToken> {
    let mut tokens = Vec::with_capacity(disp.len());
    let mut scratch = Vec::with_capacity(2);
    let mut last_was_space = false;

    for (disp_idx, item) in disp.iter().enumerate() {
        if item.ch == '\u{00AD}' || item.ch.is_control() && !item.ch.is_whitespace() {
            continue;
        }
        if item.ch.is_whitespace() {
            if !last_was_space {
                tokens.push(SearchToken {
                    ch: ' ',
                    disp_idx,
                    rect: None,
                });
                last_was_space = true;
            }
            continue;
        }
        last_was_space = false;
        scratch.clear();
        push_folded_char(
            item.ch,
            options.match_case,
            options.match_diacritics,
            &mut scratch,
        );
        for &folded_ch in &scratch {
            tokens.push(SearchToken {
                ch: folded_ch,
                disp_idx,
                rect: item.rect,
            });
        }
    }
    tokens
}

fn merge_line_highlight_rects(tokens: &[SearchToken]) -> Vec<PdfRect> {
    let mut merged: Vec<PdfRect> = Vec::new();
    for tok in tokens {
        let Some(r) = tok.rect else {
            continue;
        };
        if let Some(prev) = merged.last_mut() {
            let min_h = prev.height().min(r.height()).max(1.0);
            let max_h = prev.height().max(r.height()).max(1.0);
            let vert_overlap = (prev.top.min(r.top) - prev.bottom.max(r.bottom)).max(0.0);
            let mid_diff =
                (f32::midpoint(prev.bottom, prev.top) - f32::midpoint(r.bottom, r.top)).abs();
            let same_line = vert_overlap >= min_h * 0.25 || mid_diff <= max_h * 0.55;
            let forward = r.right >= prev.left - max_h * 0.6;
            if same_line && forward {
                *prev = PdfRect::new(
                    prev.left.min(r.left),
                    prev.bottom.min(r.bottom),
                    prev.right.max(r.right),
                    prev.top.max(r.top),
                );
                continue;
            }
        }
        merged.push(r);
    }
    merged
}

fn push_snippet_char(out: &mut String, prev_space: &mut bool, ch: char) {
    if ch == '\u{00AD}' {
        return;
    }
    if ch.is_whitespace() || ch.is_control() {
        if !*prev_space && !out.is_empty() && !out.ends_with('…') {
            out.push(' ');
            *prev_space = true;
        }
    } else {
        out.push(ch);
        *prev_space = false;
    }
}

fn build_context_snippet(disp: &[RawIndexedChar], start_idx: usize, end_idx_incl: usize) -> String {
    const CTX: usize = 45;
    let lo = start_idx.saturating_sub(CTX);
    let hi = (end_idx_incl + 1 + CTX).min(disp.len());
    let mut out = String::new();
    if lo > 0 {
        out.push('…');
    }
    let mut prev_space = false;
    for item in &disp[lo..hi] {
        push_snippet_char(&mut out, &mut prev_space, item.ch);
    }
    if hi < disp.len() {
        while out.ends_with(' ') {
            out.pop();
        }
        out.push('…');
    }
    out.trim().to_string()
}

fn match_tokens_slice(
    disp: &[RawIndexedChar],
    tokens: &[SearchToken],
    query_tokens: &[char],
    page_index: u32,
    max_matches: usize,
) -> Vec<SearchMatch> {
    let q_len = query_tokens.len();
    if q_len == 0 || max_matches == 0 || tokens.len() < q_len {
        return Vec::new();
    }
    let mut matches = Vec::new();
    let mut idx = 0;
    while idx + q_len <= tokens.len() {
        let is_hit = tokens[idx..idx + q_len]
            .iter()
            .zip(query_tokens.iter())
            .all(|(t, &qc)| t.ch == qc);
        if is_hit {
            let slice = &tokens[idx..idx + q_len];
            let disp_start = slice.first().map_or(0, |t| t.disp_idx);
            let disp_end = slice.last().map_or(disp_start, |t| t.disp_idx);
            matches.push(SearchMatch {
                page_index,
                snippet: build_context_snippet(disp, disp_start, disp_end),
                rects: merge_line_highlight_rects(slice),
            });
            if matches.len() >= max_matches {
                break;
            }
            idx += q_len;
        } else {
            idx += 1;
        }
    }
    matches
}

/// Search a single PDF page with `NFC`, Vietnamese case/diacritic folding, legacy encoding decoding, and `AcroForm` `/V`.
pub fn search_page_unicode(
    page: &PdfPage<'_>,
    page_index: u32,
    query: &str,
    options: &SearchOptions,
) -> ZunResult<(Vec<SearchMatch>, SearchPageStats)> {
    search_page_unicode_with_ocr(page, page_index, query, options, None, None)
}

/// Search a single PDF page including cached live OCR blocks ordered via `table_lattice` + `xy_cut` when native text is empty.
pub fn search_page_unicode_with_ocr(
    page: &PdfPage<'_>,
    page_index: u32,
    query: &str,
    options: &SearchOptions,
    ocr_blocks: Option<&[OcrTextBlock]>,
    table_lines: Option<&TableLineSegments>,
) -> ZunResult<(Vec<SearchMatch>, SearchPageStats)> {
    let (raw, stats) = extract_raw_page_chars(page, ocr_blocks, table_lines)?;
    let query_tokens = fold_query_tokens(query, options);
    if query_tokens.is_empty() || options.max_matches == 0 {
        return Ok((Vec::new(), stats));
    }
    let disp = normalize_display_chars(&raw);
    let tokens = build_search_tokens(&disp, options);
    let matches = match_tokens_slice(
        &disp,
        &tokens,
        &query_tokens,
        page_index,
        options.max_matches,
    );
    Ok((matches, stats))
}

/// Search across all pages of an opened `PdfDocument` with diagnostics and exact truncation detection.
pub fn search_document_unicode(
    doc: &PdfDocument<'_>,
    query: &str,
    options: &SearchOptions,
) -> ZunResult<SearchDocumentResponse> {
    let empty_ocr = HashMap::new();
    let empty_lines = HashMap::new();
    search_document_unicode_with_ocr(doc, query, options, &empty_ocr, &empty_lines)
}

/// Search across all pages including cached live `DocEntry.ocr_blocks` ordered via `table_lattice` + `xy_cut`.
pub fn search_document_unicode_with_ocr<S1: std::hash::BuildHasher, S2: std::hash::BuildHasher>(
    doc: &PdfDocument<'_>,
    query: &str,
    options: &SearchOptions,
    ocr_by_page: &HashMap<u32, Vec<OcrTextBlock>, S1>,
    lines_by_page: &HashMap<u32, TableLineSegments, S2>,
) -> ZunResult<SearchDocumentResponse> {
    let query_tokens = fold_query_tokens(query, options);
    if query_tokens.is_empty() || options.max_matches == 0 {
        return Ok(SearchDocumentResponse::default());
    }
    let page_count = doc.pages().len().max(0) as u32;
    let mut matches = Vec::new();
    let mut truncated = false;
    let mut total_doc_chars = 0_usize;
    let mut total_map_errors = 0_usize;
    let mut has_legacy_encoding = false;

    for page_index in 0..page_count {
        let idx_i32 = i32::try_from(page_index).unwrap_or(i32::MAX);
        let page = doc
            .pages()
            .get(idx_i32)
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
        let remaining = options.max_matches.saturating_sub(matches.len());
        let page_opts = SearchOptions {
            max_matches: remaining.saturating_add(1),
            ..*options
        };
        let page_ocr = ocr_by_page.get(&page_index).map(Vec::as_slice);
        let page_lines = lines_by_page.get(&page_index);
        let (mut page_hits, stats) = search_page_unicode_with_ocr(
            &page, page_index, query, &page_opts, page_ocr, page_lines,
        )?;
        total_doc_chars = total_doc_chars.saturating_add(stats.total_chars);
        total_map_errors = total_map_errors.saturating_add(stats.unicode_map_error_chars);
        has_legacy_encoding |= stats.has_legacy_encoding;

        if remaining == 0 {
            if !page_hits.is_empty() {
                truncated = true;
                break;
            }
            continue;
        }
        if page_hits.len() > remaining {
            page_hits.truncate(remaining);
            matches.extend(page_hits);
            truncated = true;
            break;
        }
        matches.extend(page_hits);
    }

    let unicode_map_error_ratio = if total_doc_chars == 0 {
        0.0
    } else {
        total_map_errors as f32 / total_doc_chars as f32
    };

    Ok(SearchDocumentResponse {
        matches,
        truncated,
        total_doc_chars,
        unicode_map_error_ratio,
        has_legacy_encoding,
    })
}

fn is_safe_external_uri(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:")
}

fn resolve_link_target(link: &PdfLink<'_>) -> (Option<u32>, Option<String>) {
    let mut dest_page: Option<u32> = None;
    let mut uri: Option<String> = None;
    match link.action() {
        Some(PdfAction::Uri(uri_act)) => {
            uri = uri_act
                .uri()
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && is_safe_external_uri(s));
        }
        Some(PdfAction::LocalDestination(local_act)) => {
            dest_page = local_act
                .destination()
                .ok()
                .and_then(|d| d.page_index().ok())
                .and_then(|idx| u32::try_from(idx).ok());
        }
        _ => {}
    }
    if dest_page.is_none()
        && uri.is_none()
        && let Some(dest) = link.destination()
    {
        dest_page = dest
            .page_index()
            .ok()
            .and_then(|idx| u32::try_from(idx).ok());
    }
    (dest_page, uri)
}

/// Extract clickable internal page destinations and external URIs from a PDF page.
pub fn extract_page_links(page: &PdfPage<'_>) -> ZunResult<Vec<PdfLinkRegion>> {
    let mut out = Vec::new();
    for link in page.links().iter() {
        let Ok(raw_rect) = link.rect() else {
            continue;
        };
        let rect = to_core_rect(raw_rect);
        if rect.width() <= 0.01 || rect.height() <= 0.01 {
            continue;
        }
        let (dest_page, uri) = resolve_link_target(&link);
        if dest_page.is_some() || uri.is_some() {
            out.push(PdfLinkRegion {
                rect,
                dest_page,
                uri,
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_raw(s: &str) -> Vec<RawIndexedChar> {
        s.chars()
            .enumerate()
            .map(|(idx, ch)| RawIndexedChar {
                ch,
                rect: if ch.is_whitespace() {
                    None
                } else {
                    let x = idx as f32 * 8.0;
                    Some(PdfRect::new(x, 100.0, x + 7.5, 114.0))
                },
            })
            .collect()
    }

    #[test]
    fn folds_vietnamese_nfc_nfd_case_diacritics_and_whitespace() {
        // Mix NFD ("Đường" decomposed) + NBSP + en-dash + uppercase
        let raw = mk_raw("Đu\u{031B}o\u{031B}\u{0300}ng\u{00A0}số\u{2013}1: Cộng hòa xã hội");
        let disp = normalize_display_chars(&raw);

        let exact_ci = SearchOptions {
            match_case: false,
            match_diacritics: true,
            max_matches: 10,
        };
        let exact_tokens = build_search_tokens(&disp, &exact_ci);
        let exact_query = fold_query_tokens("ĐƯỜNG SỐ-1", &exact_ci);
        let hits_ci = match_tokens_slice(&disp, &exact_tokens, &exact_query, 0, 10);
        assert_eq!(hits_ci.len(), 1);
        assert_ne!(hits_ci[0].rects, [] as [zunpdf_core::PdfRect; 0]);

        let no_accents = SearchOptions {
            match_case: false,
            match_diacritics: false,
            max_matches: 10,
        };
        let tokens_plain = build_search_tokens(&disp, &no_accents);
        let q_plain = fold_query_tokens("duong so-1: cong hoa", &no_accents);
        let hits_plain = match_tokens_slice(&disp, &tokens_plain, &q_plain, 0, 10);
        assert_eq!(hits_plain.len(), 1);

        // Case-sensitive rejects wrong case
        let case_sensitive = SearchOptions {
            match_case: true,
            match_diacritics: true,
            max_matches: 10,
        };
        let cs_tokens = build_search_tokens(&disp, &case_sensitive);
        let cs_query = fold_query_tokens("đường", &case_sensitive);
        assert_eq!(
            match_tokens_slice(&disp, &cs_tokens, &cs_query, 0, 10),
            [] as [zunpdf_core::SearchMatch; 0]
        );
    }

    #[test]
    fn snippet_includes_45_chars_context_and_merges_per_line_rects() {
        let prefix = "A".repeat(60);
        let suffix = "B".repeat(60);
        let full = format!("{prefix} mục tiêu {suffix}");
        let raw = mk_raw(&full);
        let disp = normalize_display_chars(&raw);
        let opts = SearchOptions::default();
        let tokens = build_search_tokens(&disp, &opts);
        let q = fold_query_tokens("mục tiêu", &opts);
        let hits = match_tokens_slice(&disp, &tokens, &q, 2, 5);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page_index, 2);
        assert!(hits[0].snippet.starts_with('…'));
        assert!(hits[0].snippet.ends_with('…'));
        assert!(hits[0].snippet.contains("mục tiêu"));
        assert_eq!(hits[0].rects.len(), 1);
    }

    #[test]
    fn external_uri_allowlist_blocks_unsafe_schemes() {
        assert!(is_safe_external_uri("https://zunpdf.example/doc"));
        assert!(is_safe_external_uri("http://intranet.local/guide"));
        assert!(is_safe_external_uri("mailto:support@zunpdf.vn"));
        assert!(!is_safe_external_uri("javascript:alert(1)"));
        assert!(!is_safe_external_uri("data:text/html,<script>1</script>"));
        assert!(!is_safe_external_uri("file:///C:/Windows/win.ini"));
    }
}

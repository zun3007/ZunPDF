//! Privacy-first Vietnamese PII detection & masking before optional AI transmission.

use std::fmt::Write as _;

use zunpdf_core::{AiPrivacyPreview, PiiCategoryCount};

#[derive(Clone, Copy)]
struct ReplacementRule {
    category: &'static str,
    prefix: &'static str,
}

fn is_ascii_boundary(ch: Option<char>) -> bool {
    ch.is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
}

fn find_email_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0_usize;
    while i < bytes.len() {
        if bytes[i] == b'@' {
            let mut left = i;
            while left > 0
                && matches!(bytes[left - 1], b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'_' | b'-' | b'+')
            {
                left -= 1;
            }
            let mut right = i + 1;
            let mut has_dot = false;
            while right < bytes.len()
                && matches!(bytes[right], b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-')
            {
                if bytes[right] == b'.' {
                    has_dot = true;
                }
                right += 1;
            }
            if left < i && has_dot && right > i + 3 {
                spans.push((left, right));
                i = right;
                continue;
            }
        }
        i += 1;
    }
    spans
}

fn find_vn_phone_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut idx = 0_usize;
    while idx < chars.len() {
        let (start_byte, ch) = chars[idx];
        let prev = idx.checked_sub(1).map(|p| chars[p].1);
        let starts_vn = (ch == '+'
            && idx + 2 < chars.len()
            && chars[idx + 1].1 == '8'
            && chars[idx + 2].1 == '4')
            || (ch == '0'
                && is_ascii_boundary(prev)
                && idx + 1 < chars.len()
                && matches!(chars[idx + 1].1, '2' | '3' | '5' | '7' | '8' | '9'));
        if starts_vn {
            let mut end_idx = idx;
            let mut digits = String::new();
            let mut last_digit_end = start_byte;
            while end_idx < chars.len() {
                let (bpos, cur) = chars[end_idx];
                if cur.is_ascii_digit() {
                    digits.push(cur);
                    last_digit_end = bpos + cur.len_utf8();
                } else if cur == '+' && end_idx == idx {
                    // lead plus
                } else if matches!(cur, '.' | ' ' | '-')
                    && digits.len() >= 2
                    && digits.len() < 12
                    && chars
                        .get(end_idx + 1)
                        .is_some_and(|(_, next)| next.is_ascii_digit())
                {
                    // separator allowed only between digit groups
                } else {
                    break;
                }
                end_idx += 1;
                if digits.len() >= 12 {
                    break;
                }
            }
            let valid_len = (digits.starts_with("84") && (10..=12).contains(&digits.len()))
                || (digits.starts_with("02") && digits.len() == 11)
                || (digits.starts_with('0') && digits.len() == 10);
            let next_ch = end_idx.checked_then_char(&chars);
            if valid_len && is_ascii_boundary(next_ch) {
                spans.push((start_byte, last_digit_end));
                idx = end_idx;
                continue;
            }
        }
        idx += 1;
    }
    spans
}

trait CharSliceExt {
    fn checked_then_char(self, chars: &[(usize, char)]) -> Option<char>;
}

impl CharSliceExt for usize {
    fn checked_then_char(self, chars: &[(usize, char)]) -> Option<char> {
        chars.get(self).map(|(_, c)| *c)
    }
}

fn find_cccd_and_contextual_digits(text: &str) -> Vec<(usize, usize, &'static str, &'static str)> {
    let mut out = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut idx = 0_usize;
    while idx < chars.len() {
        let (start_byte, ch) = chars[idx];
        let prev = idx.checked_sub(1).map(|p| chars[p].1);
        if ch.is_ascii_digit() && is_ascii_boundary(prev) {
            let mut end_idx = idx;
            let mut digits = String::new();
            let mut has_dash = false;
            while end_idx < chars.len() {
                let (_, cur) = chars[end_idx];
                if cur.is_ascii_digit() {
                    digits.push(cur);
                } else if cur == '-' && digits.len() == 10 && !has_dash {
                    has_dash = true;
                } else {
                    break;
                }
                end_idx += 1;
            }
            let end_byte = if end_idx < chars.len() {
                chars[end_idx].0
            } else {
                text.len()
            };
            let next_ch = chars.get(end_idx).map(|(_, c)| *c);
            if is_ascii_boundary(next_ch) {
                let lookback_start = chars[idx.saturating_sub(24)].0;
                let prefix_lc = text[lookback_start..start_byte].to_lowercase();
                if digits.len() == 12 && (digits.starts_with('0') || prefix_lc.contains("cccd")) {
                    out.push((start_byte, end_byte, "CCCD/CMND", "CCCD"));
                } else if (9..=15).contains(&digits.len())
                    && (prefix_lc.contains("stk")
                        || prefix_lc.contains("tài khoản")
                        || prefix_lc.contains("tai khoan"))
                {
                    out.push((start_byte, end_byte, "Số tài khoản", "STK"));
                } else if (digits.len() == 10 || (has_dash && digits.len() == 13))
                    && (prefix_lc.contains("mst") || prefix_lc.contains("mã số thuế"))
                {
                    out.push((start_byte, end_byte, "Mã số thuế", "MST"));
                } else if digits.len() == 9
                    && (prefix_lc.contains("cmnd") || prefix_lc.contains("cccd"))
                {
                    out.push((start_byte, end_byte, "CCCD/CMND", "CCCD"));
                }
            }
            idx = end_idx;
            continue;
        }
        idx += 1;
    }
    out
}

fn apply_span_rule(
    input: &str,
    spans: &[(usize, usize)],
    rule: ReplacementRule,
    counts: &mut Vec<PiiCategoryCount>,
) -> String {
    if spans.is_empty() {
        return input.to_string();
    }
    let mut sorted = spans.to_vec();
    sorted.sort_by_key(|s| s.0);
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0_usize;
    let mut n = 0_usize;
    for (s, e) in sorted {
        if s < cursor || e > input.len() || !input.is_char_boundary(s) || !input.is_char_boundary(e)
        {
            continue;
        }
        out.push_str(&input[cursor..s]);
        n += 1;
        let _ = write!(out, "[{}_{n}]", rule.prefix);
        cursor = e;
    }
    out.push_str(&input[cursor..]);
    if n > 0 {
        counts.push(PiiCategoryCount {
            category: rule.category.to_string(),
            count: n,
        });
    }
    out
}

fn apply_contextual_spans(
    input: &str,
    items: &[(usize, usize, &'static str, &'static str)],
    counts: &mut Vec<PiiCategoryCount>,
) -> String {
    if items.is_empty() {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0_usize;
    let mut cccd_n = 0_usize;
    let mut stk_n = 0_usize;
    let mut mst_n = 0_usize;

    for &(s, e, _cat, prefix) in items {
        if s < cursor || e > input.len() || !input.is_char_boundary(s) || !input.is_char_boundary(e)
        {
            continue;
        }
        out.push_str(&input[cursor..s]);
        let idx = match prefix {
            "CCCD" => {
                cccd_n += 1;
                cccd_n
            }
            "STK" => {
                stk_n += 1;
                stk_n
            }
            _ => {
                mst_n += 1;
                mst_n
            }
        };
        let _ = write!(out, "[{prefix}_{idx}]");
        cursor = e;
    }
    out.push_str(&input[cursor..]);
    for (cat, n) in [
        ("CCCD/CMND", cccd_n),
        ("Số tài khoản", stk_n),
        ("Mã số thuế", mst_n),
    ] {
        if n > 0 {
            counts.push(PiiCategoryCount {
                category: cat.to_string(),
                count: n,
            });
        }
    }
    out
}

/// Detect and mask Vietnamese personal/corporate identifiers before sending text off-device.
#[must_use]
pub fn mask_vietnamese_pii(text: &str, custom_terms: &[String]) -> AiPrivacyPreview {
    let original_chars = text.chars().count();
    let mut counts = Vec::new();

    let mut cur = apply_span_rule(
        text,
        &find_email_spans(text),
        ReplacementRule {
            category: "Email",
            prefix: "EMAIL",
        },
        &mut counts,
    );
    let digit_spans = find_cccd_and_contextual_digits(&cur);
    cur = apply_contextual_spans(&cur, &digit_spans, &mut counts);
    let phone_spans = find_vn_phone_spans(&cur);
    cur = apply_span_rule(
        &cur,
        &phone_spans,
        ReplacementRule {
            category: "Số điện thoại",
            prefix: "SDT",
        },
        &mut counts,
    );

    let custom_spans = collect_custom_term_spans(&cur, custom_terms);
    cur = apply_span_rule(
        &cur,
        &custom_spans,
        ReplacementRule {
            category: "Từ khóa tùy chỉnh",
            prefix: "RIENG_TU",
        },
        &mut counts,
    );

    let total_redactions = counts.iter().map(|c| c.count).sum();
    AiPrivacyPreview {
        masked_text: cur,
        total_redactions,
        original_chars,
        counts,
    }
}

fn collect_custom_term_spans(text: &str, custom_terms: &[String]) -> Vec<(usize, usize)> {
    let mut raw: Vec<(usize, usize)> = Vec::new();
    for term in custom_terms {
        let trimmed = term.trim();
        if trimmed.len() < 2 {
            continue;
        }
        for (start, m) in text.match_indices(trimmed) {
            raw.push((start, start + m.len()));
        }
    }
    raw.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
    let mut non_overlapping: Vec<(usize, usize)> = Vec::with_capacity(raw.len());
    let mut last_end = 0_usize;
    for (s, e) in raw {
        if s >= last_end {
            non_overlapping.push((s, e));
            last_end = e;
        }
    }
    non_overlapping
}

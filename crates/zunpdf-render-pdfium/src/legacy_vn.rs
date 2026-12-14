//! Legacy 8-bit Vietnamese font decoding (`TCVN3` `.Vn*` and `VNI-Windows` `VNI-*`).

/// Legacy 8-bit Vietnamese encoding detected from a PDF font name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyVnEncoding {
    /// TCVN 5712:1993 (ABC / `.VnTime`, `.VnArial`, `.VnTimeH`, ...).
    Tcvn3 { all_caps: bool },
    /// VNI-Windows (`VNI-Times`, `VNI-Helve`, ...).
    Vni,
}

fn strip_subset_prefix(font_name: &str) -> &str {
    let bytes = font_name.as_bytes();
    if bytes.len() > 7 && bytes[6] == b'+' && bytes[..6].iter().all(u8::is_ascii_uppercase) {
        &font_name[7..]
    } else {
        font_name
    }
}

/// Detect whether a PDF font name uses legacy 8-bit Vietnamese encoding (`TCVN3` or `VNI`).
#[must_use]
pub fn detect_legacy_vn_font(font_name: &str) -> Option<LegacyVnEncoding> {
    let clean = strip_subset_prefix(font_name.trim());
    let base = clean.split(',').next().unwrap_or(clean).trim();
    let lower = base.to_ascii_lowercase();
    if lower.starts_with(".vn") {
        let stem = base.split(['-', '_', ' ']).next().unwrap_or(base);
        let all_caps = stem.ends_with('H');
        return Some(LegacyVnEncoding::Tcvn3 { all_caps });
    }
    if lower == "vni"
        || lower.starts_with("vni-")
        || lower.starts_with("vni_")
        || lower.starts_with("vni ")
    {
        return Some(LegacyVnEncoding::Vni);
    }
    None
}

/// Return `true` if `font_name` refers to a legacy TCVN3 or VNI font.
#[must_use]
pub fn is_legacy_vn_font(font_name: &str) -> bool {
    detect_legacy_vn_font(font_name).is_some()
}

/// Map a PDFium-decoded `char` (Latin-1 or CP1252) back to its raw 8-bit byte, if applicable.
///
/// Characters outside Latin-1/CP1252 (such as already-Unicode Vietnamese `U+0102..=U+1EF9`)
/// return `None` so modern Unicode `ToUnicode` `CMaps` on `.Vn*`/`VNI-*` fonts pass through intact.
#[must_use]
pub fn unicode_to_legacy_byte(ch: char) -> Option<u8> {
    let cp = u32::from(ch);
    if cp <= 0xFF {
        return Some(cp as u8);
    }
    let mapped = match ch {
        '\u{20AC}' => 0x80,
        '\u{201A}' => 0x82,
        '\u{0192}' => 0x83,
        '\u{201E}' => 0x84,
        '\u{2026}' => 0x85,
        '\u{2020}' => 0x86,
        '\u{2021}' => 0x87,
        '\u{02C6}' => 0x88,
        '\u{2030}' => 0x89,
        '\u{0160}' => 0x8A,
        '\u{2039}' => 0x8B,
        '\u{0152}' => 0x8C,
        '\u{017D}' => 0x8E,
        '\u{2018}' => 0x91,
        '\u{2019}' => 0x92,
        '\u{201C}' => 0x93,
        '\u{201D}' => 0x94,
        '\u{2022}' => 0x95,
        '\u{2013}' => 0x96,
        '\u{2014}' => 0x97,
        '\u{02DC}' => 0x98,
        '\u{2122}' => 0x99,
        '\u{0161}' => 0x9A,
        '\u{203A}' => 0x9B,
        '\u{0153}' => 0x9C,
        '\u{017E}' => 0x9E,
        '\u{0178}' => 0x9F,
        _ => return None,
    };
    Some(mapped)
}

#[rustfmt::skip]
const TCVN3_HIGH_MAP: [Option<char>; 96] = [
    // 0xA0..=0xAF
    None, Some('Ă'), Some('Â'), Some('Ê'), Some('Ô'), Some('Ơ'), Some('Ư'), Some('Đ'),
    Some('ă'), Some('â'), Some('ê'), Some('ô'), Some('ơ'), Some('ư'), Some('đ'), None,
    // 0xB0..=0xBF
    None, None, None, None, None, Some('à'), Some('ả'), Some('ã'),
    Some('á'), Some('ạ'), None, Some('ằ'), Some('ẳ'), Some('ẵ'), Some('ắ'), None,
    // 0xC0..=0xCF
    None, None, None, None, None, None, Some('ặ'), Some('ầ'),
    Some('ẩ'), Some('ẫ'), Some('ấ'), Some('ậ'), Some('è'), None, Some('ẻ'), Some('ẽ'),
    // 0xD0..=0xDF
    Some('é'), Some('ẹ'), Some('ề'), Some('ể'), Some('ễ'), Some('ế'), Some('ệ'), Some('ì'),
    Some('ỉ'), None, None, None, Some('ĩ'), Some('í'), Some('ị'), Some('ò'),
    // 0xE0..=0xEF
    None, Some('ỏ'), Some('õ'), Some('ó'), Some('ọ'), Some('ồ'), Some('ổ'), Some('ỗ'),
    Some('ố'), Some('ộ'), Some('ờ'), Some('ở'), Some('ỡ'), Some('ớ'), Some('ợ'), Some('ù'),
    // 0xF0..=0xFF
    None, Some('ủ'), Some('ũ'), Some('ú'), Some('ụ'), Some('ừ'), Some('ử'), Some('ữ'),
    Some('ứ'), Some('ự'), Some('ỳ'), Some('ỷ'), Some('ỹ'), Some('ý'), Some('ỵ'), None,
];

/// Decode a single TCVN3 (`.Vn*`) character into Unicode, optionally uppercasing `.Vn*H` fonts.
#[must_use]
pub fn decode_tcvn3_char(ch: char, all_caps: bool) -> char {
    let decoded = match unicode_to_legacy_byte(ch) {
        Some(b) if b >= 0xA0 => TCVN3_HIGH_MAP[usize::from(b - 0xA0)].unwrap_or(ch),
        _ => ch,
    };
    if all_caps {
        decoded.to_uppercase().next().unwrap_or(decoded)
    } else {
        decoded
    }
}

/// Decode a standalone VNI-Windows byte (`Đ/đ`, `Ơ/ơ`, `Ư/ư`, `Ỉ/ỉ`, `Ĩ/ĩ`, `Ị/ị`, `Ỵ/ỵ`).
#[must_use]
pub fn decode_vni_standalone(ch: char) -> char {
    let Some(b) = unicode_to_legacy_byte(ch) else {
        return ch;
    };
    match b {
        0xC6 => 'Ỉ',
        0xCE => 'Ỵ',
        0xD1 => 'Đ',
        0xD2 => 'Ị',
        0xD3 => 'Ĩ',
        0xD4 => 'Ơ',
        0xD6 => 'Ư',
        0xE6 => 'ỉ',
        0xEE => 'ỵ',
        0xF1 => 'đ',
        0xF2 => 'ị',
        0xF3 => 'ĩ',
        0xF4 => 'ơ',
        0xF6 => 'ư',
        _ => ch,
    }
}

fn vni_mark_index(mark_byte: u8) -> Option<(usize, bool)> {
    let (idx, is_upper) = match mark_byte {
        0xD8 => (0, true),
        0xD9 => (1, true),
        0xDB => (2, true),
        0xD5 => (3, true),
        0xCF => (4, true),
        0xC2 => (5, true),
        0xC0 => (6, true),
        0xC1 => (7, true),
        0xC5 => (8, true),
        0xC3 => (9, true),
        0xC4 => (10, true),
        0xCA => (11, true),
        0xC8 => (12, true),
        0xC9 => (13, true),
        0xDA => (14, true),
        0xDC => (15, true),
        0xCB => (16, true),
        0xF8 => (0, false),
        0xF9 => (1, false),
        0xFB => (2, false),
        0xF5 => (3, false),
        0xEF => (4, false),
        0xE2 => (5, false),
        0xE0 => (6, false),
        0xE1 => (7, false),
        0xE5 => (8, false),
        0xE3 => (9, false),
        0xE4 => (10, false),
        0xEA => (11, false),
        0xE8 => (12, false),
        0xE9 => (13, false),
        0xFA => (14, false),
        0xFC => (15, false),
        0xEB => (16, false),
        _ => return None,
    };
    Some((idx, is_upper))
}

const VNI_A_UPPER: [char; 17] = [
    'À', 'Á', 'Ả', 'Ã', 'Ạ', 'Â', 'Ầ', 'Ấ', 'Ẩ', 'Ẫ', 'Ậ', 'Ă', 'Ằ', 'Ắ', 'Ẳ', 'Ẵ', 'Ặ',
];
const VNI_A_LOWER: [char; 17] = [
    'à', 'á', 'ả', 'ã', 'ạ', 'â', 'ầ', 'ấ', 'ẩ', 'ẫ', 'ậ', 'ă', 'ằ', 'ắ', 'ẳ', 'ẵ', 'ặ',
];
const VNI_E_UPPER: [char; 11] = ['È', 'É', 'Ẻ', 'Ẽ', 'Ẹ', 'Ê', 'Ề', 'Ế', 'Ể', 'Ễ', 'Ệ'];
const VNI_E_LOWER: [char; 11] = ['è', 'é', 'ẻ', 'ẽ', 'ẹ', 'ê', 'ề', 'ế', 'ể', 'ễ', 'ệ'];
const VNI_I_UPPER: [char; 5] = ['Ì', 'Í', 'Ỉ', 'Ĩ', 'Ị'];
const VNI_I_LOWER: [char; 5] = ['ì', 'í', 'ỉ', 'ĩ', 'ị'];
const VNI_O_UPPER: [char; 11] = ['Ò', 'Ó', 'Ỏ', 'Õ', 'Ọ', 'Ô', 'Ồ', 'Ố', 'Ổ', 'Ỗ', 'Ộ'];
const VNI_O_LOWER: [char; 11] = ['ò', 'ó', 'ỏ', 'õ', 'ọ', 'ô', 'ồ', 'ố', 'ổ', 'ỗ', 'ộ'];
const VNI_OHORN_UPPER: [char; 5] = ['Ờ', 'Ớ', 'Ở', 'Ỡ', 'Ợ'];
const VNI_OHORN_LOWER: [char; 5] = ['ờ', 'ớ', 'ở', 'ỡ', 'ợ'];
const VNI_U_UPPER: [char; 5] = ['Ù', 'Ú', 'Ủ', 'Ũ', 'Ụ'];
const VNI_U_LOWER: [char; 5] = ['ù', 'ú', 'ủ', 'ũ', 'ụ'];
const VNI_UHORN_UPPER: [char; 5] = ['Ừ', 'Ứ', 'Ử', 'Ữ', 'Ự'];
const VNI_UHORN_LOWER: [char; 5] = ['ừ', 'ứ', 'ử', 'ữ', 'ự'];
const VNI_Y_UPPER: [char; 5] = ['Ỳ', 'Ý', 'Ỷ', 'Ỹ', 'Ỵ'];
const VNI_Y_LOWER: [char; 5] = ['ỳ', 'ý', 'ỷ', 'ỹ', 'ỵ'];

/// Try to combine a raw VNI base character with a trailing VNI diacritic/tone character.
#[must_use]
pub fn try_combine_vni_pair(raw_base: char, raw_mark: char) -> Option<char> {
    let base_b = unicode_to_legacy_byte(raw_base)?;
    let mark_b = unicode_to_legacy_byte(raw_mark)?;
    let (idx, mark_upper) = vni_mark_index(mark_b)?;
    match (base_b, mark_upper) {
        (b'A', true) => VNI_A_UPPER.get(idx).copied(),
        (b'a', false) => VNI_A_LOWER.get(idx).copied(),
        (b'E', true) => VNI_E_UPPER.get(idx).copied(),
        (b'e', false) => VNI_E_LOWER.get(idx).copied(),
        (b'I', true) => VNI_I_UPPER.get(idx).copied(),
        (b'i', false) => VNI_I_LOWER.get(idx).copied(),
        (b'O', true) => VNI_O_UPPER.get(idx).copied(),
        (b'o', false) => VNI_O_LOWER.get(idx).copied(),
        (0xD4, true) => VNI_OHORN_UPPER.get(idx).copied(),
        (0xF4, false) => VNI_OHORN_LOWER.get(idx).copied(),
        (b'U', true) => VNI_U_UPPER.get(idx).copied(),
        (b'u', false) => VNI_U_LOWER.get(idx).copied(),
        (0xD6, true) => VNI_UHORN_UPPER.get(idx).copied(),
        (0xF6, false) => VNI_UHORN_LOWER.get(idx).copied(),
        (b'Y', true) => VNI_Y_UPPER.get(idx).copied(),
        (b'y', false) => VNI_Y_LOWER.get(idx).copied(),
        _ => None,
    }
}

/// Decode a raw string encoded in a legacy Vietnamese 8-bit charset into Unicode.
#[must_use]
pub fn decode_legacy_vn_str(raw: &str, enc: LegacyVnEncoding) -> String {
    match enc {
        LegacyVnEncoding::Tcvn3 { all_caps } => raw
            .chars()
            .map(|ch| decode_tcvn3_char(ch, all_caps))
            .collect(),
        LegacyVnEncoding::Vni => {
            let mut out = String::with_capacity(raw.len());
            let mut pending_base: Option<char> = None;
            for ch in raw.chars() {
                if let Some(base) = pending_base.take()
                    && let Some(combined) = try_combine_vni_pair(base, ch)
                {
                    out.pop();
                    out.push(combined);
                    continue;
                }
                let decoded = decode_vni_standalone(ch);
                out.push(decoded);
                if matches!(
                    unicode_to_legacy_byte(ch),
                    Some(
                        b'A' | b'a'
                            | b'E'
                            | b'e'
                            | b'I'
                            | b'i'
                            | b'O'
                            | b'o'
                            | 0xD4
                            | 0xF4
                            | b'U'
                            | b'u'
                            | 0xD6
                            | 0xF6
                            | b'Y'
                            | b'y'
                    )
                ) {
                    pending_base = Some(ch);
                }
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_subset_and_allcaps_legacy_vietnamese_fonts() {
        assert_eq!(
            detect_legacy_vn_font("BAAAAA+.VnTime"),
            Some(LegacyVnEncoding::Tcvn3 { all_caps: false })
        );
        assert_eq!(
            detect_legacy_vn_font("XYZABC+.VnArialH,Bold"),
            Some(LegacyVnEncoding::Tcvn3 { all_caps: true })
        );
        assert_eq!(
            detect_legacy_vn_font(".VnTimeH Bold"),
            Some(LegacyVnEncoding::Tcvn3 { all_caps: true })
        );
        assert_eq!(
            detect_legacy_vn_font(".VnArialH_Italic"),
            Some(LegacyVnEncoding::Tcvn3 { all_caps: true })
        );
        assert_eq!(
            detect_legacy_vn_font("CDEFGH+VNI-Times"),
            Some(LegacyVnEncoding::Vni)
        );
        assert_eq!(detect_legacy_vn_font("TimesNewRomanPSMT"), None);
    }

    #[test]
    fn decodes_tcvn3_and_vni_strings_accurately() {
        // TCVN3: "Cộng hòa Xã hội Chủ nghĩa Việt Nam"
        let tcvn3_raw = "Céng hßa X· héi Chñ nghÜa ViÖt Nam";
        let decoded_tcvn3 =
            decode_legacy_vn_str(tcvn3_raw, LegacyVnEncoding::Tcvn3 { all_caps: false });
        assert_eq!(decoded_tcvn3, "Cộng hòa Xã hội Chủ nghĩa Việt Nam");

        let decoded_caps = decode_legacy_vn_str(
            "Céng hßa ®éc lËp",
            LegacyVnEncoding::Tcvn3 { all_caps: true },
        );
        assert_eq!(decoded_caps, "CỘNG HÒA ĐỘC LẬP");

        // VNI-Windows: "Vieät Nam ñöôïc ñaõ nghó aûnh" -> "Việt Nam được đã nghĩ ảnh"
        let vni_raw = "Vie\u{00E4}t Nam \u{00F1}\u{00F6}\u{00F4}\u{00EF}c \u{00F1}a\u{00F5} ngh\u{00F3} a\u{00FB}nh";
        let decoded_vni = decode_legacy_vn_str(vni_raw, LegacyVnEncoding::Vni);
        assert_eq!(decoded_vni, "Việt Nam được đã nghĩ ảnh");

        // Already-Unicode characters pass through untouched even under legacy font names.
        assert_eq!(
            decode_legacy_vn_str("Tiếng Việt", LegacyVnEncoding::Vni),
            "Tiếng Việt"
        );
    }
}

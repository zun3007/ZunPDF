//! PDF string decoding supporting PDF 2.0 UTF-8 BOM, UTF-16BE/LE, and `PDFDocEncoding`.

const PDFDOC_80_9F: [char; 32] = [
    '\u{2022}', '\u{2020}', '\u{2021}', '\u{2026}', '\u{2014}', '\u{2013}', '\u{0192}', '\u{2044}',
    '\u{2039}', '\u{203A}', '\u{2212}', '\u{2030}', '\u{201E}', '\u{201C}', '\u{201D}', '\u{2018}',
    '\u{2019}', '\u{201A}', '\u{2122}', '\u{FB01}', '\u{FB02}', '\u{0141}', '\u{0152}', '\u{0160}',
    '\u{0178}', '\u{017D}', '\u{0131}', '\u{0142}', '\u{0153}', '\u{0161}', '\u{017E}', '\u{FFFD}',
];

fn decode_utf16_pairs(bytes: &[u8], big_endian: bool) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| {
            if big_endian {
                u16::from_be_bytes([pair[0], pair[1]])
            } else {
                u16::from_le_bytes([pair[0], pair[1]])
            }
        })
        .collect();
    String::from_utf16_lossy(&units)
}

fn decode_pdfdoc_byte(byte: u8) -> char {
    match byte {
        0x80..=0x9F => PDFDOC_80_9F[(byte - 0x80) as usize],
        0xA0 => '\u{20AC}',
        0xAD => '\u{FFFD}',
        _ => char::from(byte),
    }
}

/// Decode a raw PDF string byte slice according to ISO 32000-1 and ISO 32000-2 §7.9.2.2.
#[must_use]
pub fn decode_pdf_string(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return decode_utf16_pairs(rest, true);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return decode_utf16_pairs(rest, false);
    }
    if bytes.iter().any(|&b| b >= 0x80)
        && let Ok(utf8) = std::str::from_utf8(bytes)
    {
        return utf8.to_string();
    }
    bytes.iter().copied().map(decode_pdfdoc_byte).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_pdf20_utf8_bom_utf16_and_pdfdoc() {
        // PDF 2.0 UTF-8 BOM + Vietnamese
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice("Tài liệu PCCC".as_bytes());
        assert_eq!(decode_pdf_string(&bom), "Tài liệu PCCC");

        // UTF-16BE
        let be = [0xFE, 0xFF, 0x00, b'A', 0x00, b'B'];
        assert_eq!(decode_pdf_string(&be), "AB");

        // UTF-16LE
        let le = [0xFF, 0xFE, b'C', 0x00, b'D', 0x00];
        assert_eq!(decode_pdf_string(&le), "CD");

        // PDFDocEncoding Euro (0xA0) and bullet (0x80)
        assert_eq!(decode_pdf_string(&[0x80, 0x20, 0xA0]), "• €");
    }
}

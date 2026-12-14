//! System TrueType Vietnamese font matcher (`CIDType2`) with Base-14 fallback.

use std::path::{Path, PathBuf};

use pdfium_render::prelude::*;

/// Typography descriptor used to resolve the closest Vietnamese-capable system TrueType font.
#[derive(Debug, Clone, Copy, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct FontMatchSpec<'a> {
    pub family: Option<&'a str>,
    pub is_serif: bool,
    pub is_monospace: bool,
    pub is_bold: bool,
    pub is_italic: bool,
}

#[derive(Debug, Clone, Copy)]
struct WinQuad(&'static str, &'static str, &'static str, &'static str);

impl WinQuad {
    const fn pick(self, is_bold: bool, is_italic: bool) -> &'static str {
        [self.0, self.2, self.1, self.3][((is_bold as usize) << 1) | (is_italic as usize)]
    }
}

const fn wq(r: &'static str, b: &'static str, i: &'static str, bi: &'static str) -> WinQuad {
    WinQuad(r, b, i, bi)
}

const WIN_SEGOE: WinQuad = wq(
    "segoeui.ttf",
    "segoeuib.ttf",
    "segoeuii.ttf",
    "segoeuiz.ttf",
);
const WIN_ARIAL: WinQuad = wq("arial.ttf", "arialbd.ttf", "ariali.ttf", "arialbi.ttf");
const WIN_TAHOMA: WinQuad = wq("tahoma.ttf", "tahomabd.ttf", "tahoma.ttf", "tahomabd.ttf");
const WIN_CALIBRI: WinQuad = wq(
    "calibri.ttf",
    "calibrib.ttf",
    "calibrii.ttf",
    "calibriz.ttf",
);
const WIN_VERDANA: WinQuad = wq(
    "verdana.ttf",
    "verdanab.ttf",
    "verdanai.ttf",
    "verdanaz.ttf",
);
const WIN_TIMES: WinQuad = wq("times.ttf", "timesbd.ttf", "timesi.ttf", "timesbi.ttf");
const WIN_GEORGIA: WinQuad = wq(
    "georgia.ttf",
    "georgiab.ttf",
    "georgiai.ttf",
    "georgiaz.ttf",
);
const WIN_CONSOLAS: WinQuad = wq(
    "consola.ttf",
    "consolab.ttf",
    "consolai.ttf",
    "consolaz.ttf",
);
const WIN_COURIER: WinQuad = wq("cour.ttf", "courbd.ttf", "couri.ttf", "courbi.ttf");

fn strip_subset_prefix(raw: &str) -> &str {
    let bytes = raw.as_bytes();
    if bytes.len() > 7 && bytes[6] == b'+' && bytes[..6].iter().all(u8::is_ascii_uppercase) {
        &raw[7..]
    } else {
        raw
    }
}

/// Normalize a PDF font name (removing `ABCDEF+` subset prefixes and style suffixes) to a stem.
#[must_use]
pub fn normalize_font_family_stem(raw: &str) -> String {
    let clean = strip_subset_prefix(raw.trim());
    let base = clean.split(',').next().unwrap_or(clean).trim();
    let lower: String = base
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let mut stem = lower.as_str();
    for suffix in [
        "bolditalic",
        "boldoblique",
        "semibold",
        "demibold",
        "extrabold",
        "regular",
        "medium",
        "oblique",
        "italic",
        "bold",
        "mt",
        "psmt",
    ] {
        if let Some(trimmed) = stem.strip_suffix(suffix)
            && !trimmed.is_empty()
        {
            stem = trimmed;
        }
    }
    stem.to_string()
}

fn windows_font_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for k in ["WINDIR", "SYSTEMROOT"] {
        if let Some(r) = std::env::var_os(k).map(|v| PathBuf::from(v).join("Fonts"))
            && !roots.contains(&r)
        {
            roots.push(r);
        }
    }
    roots
}

fn stem_quad(stem: &str) -> Option<WinQuad> {
    [
        ("times", WIN_TIMES),
        ("georgia", WIN_GEORGIA),
        ("consola", WIN_CONSOLAS),
        ("courier", WIN_COURIER),
        ("cour", WIN_COURIER),
        ("segoe", WIN_SEGOE),
        ("arial", WIN_ARIAL),
        ("helvetica", WIN_ARIAL),
        ("tahoma", WIN_TAHOMA),
        ("calibri", WIN_CALIBRI),
        ("verdana", WIN_VERDANA),
    ]
    .into_iter()
    .find(|(k, _)| stem.contains(k))
    .map(|(_, q)| q)
}

fn style_fallback_quads(spec: &FontMatchSpec<'_>) -> &'static [WinQuad] {
    if spec.is_monospace {
        &[WIN_CONSOLAS, WIN_COURIER, WIN_SEGOE, WIN_ARIAL]
    } else if spec.is_serif {
        &[WIN_TIMES, WIN_GEORGIA, WIN_SEGOE, WIN_ARIAL]
    } else {
        &[WIN_SEGOE, WIN_ARIAL, WIN_CALIBRI, WIN_TAHOMA]
    }
}

fn unix_candidates(spec: &FontMatchSpec<'_>) -> &'static [&'static str] {
    const MONO: [&[&str]; 2] = [
        &[
            "/System/Library/Fonts/Supplemental/Courier New.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        ],
        &[
            "/System/Library/Fonts/Supplemental/Courier New Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf",
        ],
    ];
    const SERIF: [&[&str]; 4] = [
        &[
            "/System/Library/Fonts/Supplemental/Times New Roman.ttf",
            "/usr/share/fonts/truetype/noto/NotoSerif-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf",
        ],
        &[
            "/System/Library/Fonts/Supplemental/Times New Roman Italic.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSerif-Italic.ttf",
        ],
        &[
            "/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSerif-Bold.ttf",
        ],
        &[
            "/System/Library/Fonts/Supplemental/Times New Roman Bold Italic.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSerif-BoldItalic.ttf",
        ],
    ];
    const SANS: [&[&str]; 4] = [
        &[
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/Library/Fonts/Arial Unicode.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ],
        &[
            "/System/Library/Fonts/Supplemental/Arial Italic.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Oblique.ttf",
        ],
        &[
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ],
        &[
            "/System/Library/Fonts/Supplemental/Arial Bold Italic.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-BoldOblique.ttf",
        ],
    ];
    if spec.is_monospace {
        return MONO[usize::from(spec.is_bold)];
    }
    let idx = (usize::from(spec.is_bold) << 1) | usize::from(spec.is_italic);
    if spec.is_serif { SERIF[idx] } else { SANS[idx] }
}

fn append_spec_candidates(out: &mut Vec<PathBuf>, roots: &[PathBuf], spec: &FontMatchSpec<'_>) {
    let mut add = |p: PathBuf| {
        if !out.contains(&p) {
            out.push(p);
        }
    };
    let stem = spec
        .family
        .map(normalize_font_family_stem)
        .unwrap_or_default();
    for root in roots {
        if let Some(matched) = stem_quad(&stem) {
            add(root.join(matched.pick(spec.is_bold, spec.is_italic)));
        }
        for quad in style_fallback_quads(spec) {
            add(root.join(quad.pick(spec.is_bold, spec.is_italic)));
        }
    }
    for path in unix_candidates(spec) {
        add(PathBuf::from(path));
    }
}

/// Build prioritized system TrueType font file candidates without hardcoded user paths.
#[must_use]
pub fn resolve_system_ttf_candidates(spec: &FontMatchSpec<'_>) -> Vec<PathBuf> {
    let (mut out, roots) = (Vec::new(), windows_font_roots());
    append_spec_candidates(&mut out, &roots, spec);
    if spec.is_bold || spec.is_italic {
        let reg = FontMatchSpec {
            family: None,
            is_bold: false,
            is_italic: false,
            ..*spec
        };
        append_spec_candidates(&mut out, &roots, &reg);
    }
    out
}

fn fallback_base14(doc: &mut PdfDocument<'_>, s: &FontMatchSpec<'_>) -> PdfFontToken {
    let f = doc.fonts_mut();
    match (s.is_monospace, s.is_serif, s.is_bold, s.is_italic) {
        (true, _, true, true) => f.courier_bold_oblique(),
        (true, _, true, false) => f.courier_bold(),
        (true, _, false, true) => f.courier_oblique(),
        (true, _, false, false) => f.courier(),
        (false, true, true, true) => f.times_bold_italic(),
        (false, true, true, false) => f.times_bold(),
        (false, true, false, true) => f.times_italic(),
        (false, true, false, false) => f.times_roman(),
        (false, false, true, true) => f.helvetica_bold_oblique(),
        (false, false, true, false) => f.helvetica_bold(),
        (false, false, false, true) => f.helvetica_oblique(),
        (false, false, false, false) => f.helvetica(),
    }
}

/// Load a Vietnamese CID TrueType font matching `spec`, falling back to Base-14.
pub fn load_matched_vietnamese_font(
    doc: &mut PdfDocument<'_>,
    spec: &FontMatchSpec<'_>,
) -> PdfFontToken {
    for candidate in resolve_system_ttf_candidates(spec) {
        if Path::new(&candidate).is_file()
            && let Ok(token) = doc.fonts_mut().load_true_type_from_file(&candidate, true)
        {
            return token;
        }
    }
    fallback_base14(doc, spec)
}

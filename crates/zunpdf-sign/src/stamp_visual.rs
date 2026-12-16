//! Vietnamese visible `PAdES` signature stamp appearance (`/AP /N`) builder.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use underskrift::{
    Arrangement, Border, Color, FontSpec, ImageConfig, ImageFormat, ImageScale, SignatureLayout,
    SignatureRect, Standard14Font, TextAlignment, TextConfig, TextLine, VisibleSignatureConfig,
};
use zunpdf_core::{DigitalSignRequest, ZunError, ZunResult};

const MAX_STAMP_IMAGE_BYTES: usize = 16 * 1024 * 1024;

fn load_vietnamese_font_bytes() -> Option<(Vec<u8>, &'static str)> {
    static CACHED: OnceLock<Option<(Vec<u8>, &'static str)>> = OnceLock::new();
    CACHED
        .get_or_init(|| {
            let mut candidates: Vec<(PathBuf, &'static str)> = Vec::new();
            if cfg!(windows) {
                let win_dir =
                    std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
                let fonts = Path::new(&win_dir).join("Fonts");
                candidates.push((fonts.join("segoeui.ttf"), "SegoeUI"));
                candidates.push((fonts.join("arial.ttf"), "Arial"));
                candidates.push((fonts.join("tahoma.ttf"), "Tahoma"));
            } else if cfg!(target_os = "macos") {
                candidates.push((
                    PathBuf::from("/System/Library/Fonts/Supplemental/Arial.ttf"),
                    "Arial",
                ));
                candidates.push((
                    PathBuf::from("/Library/Fonts/Arial Unicode.ttf"),
                    "ArialUnicodeMS",
                ));
            } else {
                candidates.push((
                    PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
                    "DejaVuSans",
                ));
                candidates.push((
                    PathBuf::from(
                        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
                    ),
                    "LiberationSans",
                ));
                candidates.push((
                    PathBuf::from("/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf"),
                    "NotoSans-Regular",
                ));
            }
            for (path, name) in candidates {
                if let Ok(bytes) = std::fs::read(path) {
                    return Some((bytes, name));
                }
            }
            None
        })
        .clone()
}

pub(crate) fn visible_signature_font() -> FontSpec {
    if let Some((data, name)) = load_vietnamese_font_bytes() {
        return FontSpec::Embedded {
            data,
            name: name.to_string(),
        };
    }
    FontSpec::Standard14(Standard14Font::Helvetica)
}

/// Convert Unix epoch seconds (with +07:00 Vietnam offset) into `DD/MM/YYYY HH:MM:SS (+07)`.
fn format_vietnamese_timestamp_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_i64, |d| i64::try_from(d.as_secs()).unwrap_or(0))
        + 7 * 3600;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;

    // Howard Hinnant civil-from-days algorithm
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);

    format!("{d:02}/{m:02}/{year:04} {hour:02}:{min:02}:{sec:02} (+07)")
}

fn detect_stamp_image_format(bytes: &[u8]) -> ZunResult<ImageFormat> {
    if bytes.len() > MAX_STAMP_IMAGE_BYTES {
        return Err(ZunError::InvalidArgument(
            "Ảnh con dấu chữ ký vượt quá giới hạn 16 MB".to_string(),
        ));
    }
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Ok(ImageFormat::Png);
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Ok(ImageFormat::Jpeg);
    }
    Err(ZunError::InvalidArgument(
        "Ảnh con dấu/chữ ký không hợp lệ (chỉ hỗ trợ PNG hoặc JPEG)".to_string(),
    ))
}

/// Build Vietnamese visible signature stamp configuration when `visible_rect` is present.
pub(crate) fn build_visible_signature(
    req: &DigitalSignRequest,
    signer_label: &str,
) -> ZunResult<Option<VisibleSignatureConfig>> {
    let Some(r) = req.visible_rect else {
        return Ok(None);
    };
    if !r.iter().all(|v| v.is_finite()) {
        return Err(ZunError::InvalidArgument(
            "Tọa độ khung chữ ký không hợp lệ".to_string(),
        ));
    }
    let llx = r[0].min(r[2]);
    let lly = r[1].min(r[3]);
    let urx = r[0].max(r[2]);
    let ury = r[1].max(r[3]);
    if (urx - llx) < 1.0 || (ury - lly) < 1.0 {
        return Err(ZunError::InvalidArgument(
            "Kích thước khung chữ ký quá nhỏ".to_string(),
        ));
    }

    let reason_trimmed = req.reason.as_deref().map_or("", str::trim);
    let location_trimmed = req.location.as_deref().map_or("", str::trim);

    let mut lines = vec![
        TextLine::new(format!("Ký bởi: {signer_label}")).bold(),
        TextLine::new(format!("Ngày ký: {}", format_vietnamese_timestamp_now())),
    ];
    if !reason_trimmed.is_empty() {
        lines.push(TextLine::new(format!("Lý do: {reason_trimmed}")));
    }
    if !location_trimmed.is_empty() {
        lines.push(TextLine::new(format!("Địa điểm: {location_trimmed}")));
    }

    let font_size = if lines.len() >= 4 { 7.5 } else { 8.5 };
    let text = TextConfig {
        lines,
        font: visible_signature_font(),
        font_size,
        color: Color::new(0.06, 0.09, 0.16),
        line_spacing: 1.25,
        alignment: TextAlignment::Left,
        padding: 6.0,
    };

    let layout = match req.stamp_png_bytes.as_deref().filter(|b| !b.is_empty()) {
        Some(img_bytes) => {
            let format = detect_stamp_image_format(img_bytes)?;
            SignatureLayout::ImageAndText {
                image: ImageConfig {
                    data: img_bytes.to_vec(),
                    format,
                    scale: ImageScale::FitPreserveAspect,
                },
                text,
                arrangement: Arrangement::ImageLeftTextRight,
            }
        }
        None => SignatureLayout::TextOnly(text),
    };

    Ok(Some(VisibleSignatureConfig {
        page: req.visible_page_index.unwrap_or(0),
        rect: SignatureRect::Absolute { llx, lly, urx, ury },
        layout,
        background_color: Some(Color::new(0.98, 0.98, 0.97)),
        border: Some(Border {
            color: Color::new(0.06, 0.43, 0.43),
            width: 1.0,
        }),
    }))
}

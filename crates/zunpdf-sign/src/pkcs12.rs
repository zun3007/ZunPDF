//! `PAdES` / PKCS#12 file signing & shared `PdfSigner` execution helper.

use std::fs::File;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use underskrift::{
    Color, CryptoSigner, FontSpec, PadesLevel, PdfSigner, SignatureLayout, SignatureRect,
    SigningOptions, SoftwareSigner, Standard14Font, SubFilter, TextConfig, TextLine,
    VisibleSignatureConfig,
};
use zeroize::Zeroizing;
use zunpdf_core::{
    DigitalSignRequest, DigitalSignResult, ZunError, ZunResult, atomic_replace_file, next_temp_seq,
    resolve_verified_socket_addr, validate_safe_url_str,
};

use crate::verify::extract_cert_names;

struct AtomicTmp {
    path: PathBuf,
    committed: bool,
}

impl Drop for AtomicTmp {
    fn drop(&mut self) {
        if !self.committed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

pub(crate) fn write_bytes_atomic(out_path: &Path, bytes: &[u8]) -> ZunResult<u64> {
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seq = next_temp_seq();
    let name = out_path.file_name().map_or_else(
        || "signed.pdf".to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let tmp = out_path.with_file_name(format!(".{name}.{pid}.{seq}.{nanos}.zunpdf.tmp"));
    let mut guard = AtomicTmp {
        path: tmp.clone(),
        committed: false,
    };

    {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }

    atomic_replace_file(&tmp, out_path)?;
    guard.committed = true;
    Ok(bytes.len() as u64)
}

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

fn visible_signature_font() -> FontSpec {
    if let Some((data, name)) = load_vietnamese_font_bytes() {
        return FontSpec::Embedded {
            data,
            name: name.to_string(),
        };
    }
    FontSpec::Standard14(Standard14Font::Helvetica)
}

fn validate_optional_tsa_url(raw: Option<&str>) -> ZunResult<Option<String>> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let (norm, host, port, is_loopback) = validate_safe_url_str(trimmed, false)?;
    let _ = resolve_verified_socket_addr(&host, port, is_loopback)?;
    Ok(Some(norm))
}

fn build_signing_options(
    req: &DigitalSignRequest,
    signer_label: &str,
) -> ZunResult<SigningOptions> {
    let tsa_url = validate_optional_tsa_url(req.tsa_url.as_deref())?;
    let pades_level = if tsa_url.is_some() {
        PadesLevel::BT
    } else {
        PadesLevel::BB
    };

    let visible_signature = req
        .visible_page_index
        .zip(req.visible_rect)
        .map(|(page, r)| {
            let text = TextConfig {
                lines: vec![
                    TextLine::new(format!("Digitally signed by {signer_label}")).bold(),
                    TextLine::new(if req.reason.trim().is_empty() {
                        "ZunPDF PAdES"
                    } else {
                        req.reason.trim()
                    }),
                ],
                font: visible_signature_font(),
                font_size: 8.5,
                color: Color::new(0.06, 0.09, 0.16),
                line_spacing: 1.25,
                alignment: underskrift::TextAlignment::Left,
                padding: 6.0,
            };
            VisibleSignatureConfig {
                page,
                rect: SignatureRect::Absolute {
                    llx: r[0].min(r[2]),
                    lly: r[1].min(r[3]),
                    urx: r[0].max(r[2]),
                    ury: r[1].max(r[3]),
                },
                layout: SignatureLayout::TextOnly(text),
                background_color: Some(Color::new(0.98, 0.98, 0.97)),
                border: Some(underskrift::Border {
                    color: Color::new(0.06, 0.43, 0.43),
                    width: 1.0,
                }),
            }
        });

    let now_dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let options = SigningOptions {
        sub_filter: SubFilter::Pades,
        pades_level,
        field_name: format!("ZunSig_{}_{}", now_dur.as_secs(), now_dur.subsec_nanos()),
        page: req.visible_page_index.unwrap_or(0),
        reason: (!req.reason.trim().is_empty()).then(|| req.reason.trim().to_string()),
        location: (!req.location.trim().is_empty()).then(|| req.location.trim().to_string()),
        contact_info: None,
        content_size: 16384,
        tsa_url,
        certify: false,
        algorithm_registry: None,
        visible_signature,
        cms_signing_time: None,
        ..Default::default()
    };
    Ok(options)
}

pub(crate) fn run_pdf_signer_blocking(
    input_path: &Path,
    out_path: &Path,
    req: &DigitalSignRequest,
    signer: &dyn CryptoSigner,
) -> ZunResult<DigitalSignResult> {
    let pdf_bytes = std::fs::read(input_path)?;
    let (subject, _, _, _) = extract_cert_names(signer.certificate_der());
    let signer_label = if subject.is_empty() {
        "ZunPDF Digital Signer".to_string()
    } else {
        subject
    };
    let options = build_signing_options(req, &signer_label)?;
    let has_timestamp = options.tsa_url.is_some();

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| ZunError::InvalidArgument(format!("Tokio runtime error: {e}")))?;

    let signed_bytes = rt
        .block_on(async {
            PdfSigner::new()
                .options(options)
                .sign(&pdf_bytes, signer)
                .await
        })
        .map_err(|e| ZunError::InvalidArgument(format!("Ký số thất bại: {e}")))?;

    let size_bytes = write_bytes_atomic(out_path, &signed_bytes)?;
    Ok(DigitalSignResult {
        output_path: out_path.to_string_lossy().into_owned(),
        signer_name: signer_label,
        output_size_mb: size_bytes as f64 / (1024.0 * 1024.0),
        has_timestamp,
    })
}

/// Sign a PDF document using a local `.pfx` / `.p12` PKCS#12 identity file.
pub fn sign_pdf_with_pkcs12(
    input_path: &Path,
    out_path: &Path,
    req: &DigitalSignRequest,
) -> ZunResult<DigitalSignResult> {
    let pfx_path = Path::new(&req.cert_path_or_id);
    if !pfx_path.is_file() {
        return Err(ZunError::InvalidArgument(format!(
            "Không tìm thấy tệp chứng thư PKCS#12: {}",
            pfx_path.display()
        )));
    }
    let pin = Zeroizing::new(req.pin_or_password.clone());
    let signer = SoftwareSigner::from_pkcs12_file(pfx_path, pin.as_str()).map_err(|e| {
        ZunError::InvalidArgument(format!("Không mở được tệp chứng thư (.pfx): {e}"))
    })?;
    drop(pin);
    run_pdf_signer_blocking(input_path, out_path, req, &signer)
}

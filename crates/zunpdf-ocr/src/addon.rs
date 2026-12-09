//! On-demand add-on pack resolver, SHA-256 verifier, and streaming installer.

use std::fs::File;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use zunpdf_core::{
    AddonId, AddonStatus, ZunError, ZunResult, atomic_replace_file, resolve_verified_socket_addr,
    validate_safe_url_str,
};

const ENV_ADDONS_DIR: &str = "ZUNPDF_ADDONS_DIR";
const ENV_ORT_PATH: &str = "ZUNPDF_ORT_PATH";
const ENV_PDFIUM_V8_PATH: &str = "ZUNPDF_PDFIUM_V8_PATH";

pub const OCR_REQUIRED_FILES: &[&str] =
    &["onnxruntime.dll", "det.onnx", "rec_vi.onnx", "dict_vi.txt"];

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AddonDownloadManifest {
    pub files: Vec<AddonRemoteFile>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AddonRemoteFile {
    pub filename: String,
    pub url: String,
    pub sha256: String,
}

/// Resolve OS local data add-ons folder (`%LOCALAPPDATA%/ZunPDF/addons` or XDG data home).
#[must_use]
pub fn resolve_addons_root() -> PathBuf {
    if let Ok(over) = std::env::var(ENV_ADDONS_DIR)
        && !over.trim().is_empty()
    {
        return PathBuf::from(over.trim());
    }
    if cfg!(windows) {
        if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
            return PathBuf::from(local_app).join("ZunPDF").join("addons");
        }
    } else if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        return PathBuf::from(xdg).join("zunpdf").join("addons");
    }
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        return PathBuf::from(home).join(".zunpdf").join("addons");
    }
    std::env::temp_dir().join("zunpdf-addons")
}

/// Resolve `onnxruntime` dynamic library path if installed via OCR add-on or `ZUNPDF_ORT_PATH`.
#[must_use]
pub fn resolve_ort_library_path() -> Option<PathBuf> {
    if let Ok(env_p) = std::env::var(ENV_ORT_PATH) {
        let pb = PathBuf::from(env_p.trim());
        if pb.is_file() {
            return Some(pb);
        }
    }
    let lib_name = if cfg!(windows) {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    };
    let addon_lib = resolve_addons_root().join("ocr").join(lib_name);
    if addon_lib.is_file() {
        return Some(addon_lib);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join(lib_name);
        if sibling.is_file() {
            return Some(sibling);
        }
    }
    None
}

fn dir_size_mb(dir: &Path) -> f64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0.0;
    };
    let bytes: u64 = entries
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(std::fs::Metadata::is_file)
        .map(|m| m.len())
        .sum();
    bytes as f64 / (1024.0 * 1024.0)
}

/// Inspect installation and readiness status for optional on-demand `ZunPDF` packs.
#[must_use]
pub fn list_addon_statuses() -> Vec<AddonStatus> {
    let root = resolve_addons_root();
    let ocr_dir = root.join("ocr");
    let ort_found = resolve_ort_library_path().is_some();
    let ocr_missing: Vec<String> = OCR_REQUIRED_FILES
        .iter()
        .filter(|name| {
            if **name == "onnxruntime.dll" && ort_found {
                return false;
            }
            !ocr_dir.join(name).is_file()
        })
        .map(|s| (*s).to_string())
        .collect();
    let ocr_installed = ort_found && ocr_missing.is_empty();

    let v8_dir = root.join("pdfium-v8");
    let v8_lib_name = if cfg!(windows) {
        "pdfium.dll"
    } else if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else {
        "libpdfium.so"
    };
    let v8_override = std::env::var(ENV_PDFIUM_V8_PATH)
        .ok()
        .map(PathBuf::from)
        .is_some_and(|p| p.is_file());
    let v8_installed = v8_override || v8_dir.join(v8_lib_name).is_file();
    let v8_missing = if v8_installed {
        Vec::new()
    } else {
        vec![v8_lib_name.to_string()]
    };

    vec![
        AddonStatus {
            id: AddonId::OcrVietnamesePack,
            installed: ocr_installed,
            size_mb: dir_size_mb(&ocr_dir),
            install_dir: ocr_dir.to_string_lossy().into_owned(),
            missing_files: ocr_missing,
            active_note: if ocr_installed {
                "Sẵn sàng nhận dạng tiếng Việt cục bộ".to_string()
            } else {
                "Gói tải rời (~22 MB) — chỉ tải khi bạn cần nhận dạng chữ trên bản scan".to_string()
            },
        },
        AddonStatus {
            id: AddonId::InteractiveFormsV8,
            installed: v8_installed,
            size_mb: dir_size_mb(&v8_dir),
            install_dir: v8_dir.to_string_lossy().into_owned(),
            missing_files: v8_missing,
            active_note: if v8_installed {
                "Đã sẵn sàng cho biểu mẫu thuế/kế toán động".to_string()
            } else {
                "Gói tải rời (~12.7 MB) — mở rộng hỗ trợ biểu mẫu điền tự động".to_string()
            },
        },
    ]
}

/// Compute lowercase SHA-256 hex digest of a local file.
pub fn compute_file_sha256_hex(path: &Path) -> ZunResult<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0_u8; 65_536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    Ok(out)
}

/// Verify a file matches an expected SHA-256 hex checksum.
pub fn verify_sha256_file(path: &Path, expected_hex: &str) -> ZunResult<bool> {
    let actual = compute_file_sha256_hex(path)?;
    Ok(actual.eq_ignore_ascii_case(expected_hex.trim()))
}

fn is_valid_sha256_hex(hex: &str) -> bool {
    let trimmed = hex.trim();
    trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_allowed_addon_filename(id: AddonId, name: &str) -> bool {
    match id {
        AddonId::OcrVietnamesePack => {
            OCR_REQUIRED_FILES.contains(&name)
                || name == "libonnxruntime.so"
                || name == "libonnxruntime.dylib"
        }
        AddonId::InteractiveFormsV8 => {
            matches!(name, "pdfium.dll" | "libpdfium.so" | "libpdfium.dylib")
        }
    }
}

fn build_addon_http_client(raw_url: &str) -> ZunResult<(reqwest::Url, reqwest::Client)> {
    let (norm, host, port, is_loopback) = validate_safe_url_str(raw_url, true)?;
    let parsed = reqwest::Url::parse(&norm)
        .map_err(|e| ZunError::InvalidArgument(format!("URL gói mở rộng không hợp lệ: {e}")))?;
    let mut builder = reqwest::Client::builder()
        .user_agent("ZunPDF-Addon-Installer/0.3")
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(180));
    if let Some(addr) = resolve_verified_socket_addr(&host, port, is_loopback)? {
        builder = builder.resolve(&host, addr);
    }
    let client = builder
        .build()
        .map_err(|e| ZunError::InvalidArgument(format!("HTTP client error: {e}")))?;
    Ok((parsed, client))
}

/// Download and SHA-256-verify add-on files from a JSON manifest URL into the local add-ons directory.
pub fn install_addon_from_manifest(id: AddonId, manifest_url: &str) -> ZunResult<AddonStatus> {
    let subdir = match id {
        AddonId::OcrVietnamesePack => "ocr",
        AddonId::InteractiveFormsV8 => "pdfium-v8",
    };
    let dest_dir = resolve_addons_root().join(subdir);
    std::fs::create_dir_all(&dest_dir)?;

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| ZunError::InvalidArgument(format!("Async runtime failed: {e}")))?;

    rt.block_on(async {
        let (parsed_manifest, manifest_client) = build_addon_http_client(manifest_url)?;
        let manifest_bytes = manifest_client
            .get(parsed_manifest)
            .send()
            .await
            .map_err(|e| {
                ZunError::InvalidArgument(format!(
                    "Tải thông tin gói thất bại: {}",
                    e.without_url()
                ))
            })?
            .error_for_status()
            .map_err(|e| {
                ZunError::InvalidArgument(format!("Máy chủ trả lỗi: {}", e.without_url()))
            })?
            .bytes()
            .await
            .map_err(|e| {
                ZunError::InvalidArgument(format!("Đọc manifest thất bại: {}", e.without_url()))
            })?;
        let manifest: AddonDownloadManifest = serde_json::from_slice(&manifest_bytes)
            .map_err(|e| ZunError::InvalidArgument(format!("Manifest JSON không hợp lệ: {e}")))?;

        for item in manifest.files {
            if !is_valid_sha256_hex(&item.sha256) {
                return Err(ZunError::InvalidArgument(format!(
                    "Thiếu chữ ký băm SHA-256 hợp lệ cho {}",
                    item.filename
                )));
            }
            let safe_name = Path::new(&item.filename)
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(|| ZunError::InvalidArgument("Tên tệp không hợp lệ".into()))?;
            if !is_allowed_addon_filename(id, safe_name) {
                return Err(ZunError::InvalidArgument(format!(
                    "Tên tệp không nằm trong danh sách cho phép: {safe_name}"
                )));
            }

            let (file_url, file_client) = build_addon_http_client(&item.url)?;
            let final_path = dest_dir.join(safe_name);
            let tmp_path = dest_dir.join(format!("{safe_name}.{}.tmp", std::process::id()));

            let bytes = file_client
                .get(file_url)
                .send()
                .await
                .map_err(|e| {
                    ZunError::InvalidArgument(format!(
                        "Tải {safe_name} thất bại: {}",
                        e.without_url()
                    ))
                })?
                .error_for_status()
                .map_err(|e| {
                    ZunError::InvalidArgument(format!(
                        "HTTP error {safe_name}: {}",
                        e.without_url()
                    ))
                })?
                .bytes()
                .await
                .map_err(|e| {
                    ZunError::InvalidArgument(format!(
                        "Đọc {safe_name} thất bại: {}",
                        e.without_url()
                    ))
                })?;

            {
                let mut f = File::create(&tmp_path)?;
                f.write_all(&bytes)?;
                f.sync_all()?;
            }
            if !verify_sha256_file(&tmp_path, &item.sha256)? {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(ZunError::InvalidArgument(format!(
                    "Kiểm tra toàn vẹn SHA-256 thất bại cho {safe_name}"
                )));
            }
            atomic_replace_file(&tmp_path, &final_path)?;
        }
        Ok::<(), ZunError>(())
    })?;

    list_addon_statuses()
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| ZunError::InvalidArgument("Không cập nhật được trạng thái gói".into()))
}

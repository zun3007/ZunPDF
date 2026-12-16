//! On-demand add-on pack resolver, SHA-256 verifier, and streaming installer.

use std::fs::File;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use zunpdf_core::{
    AddonId, AddonStatus, ZunError, ZunResult, atomic_replace_file, next_temp_seq,
    resolve_verified_socket_addr, validate_safe_url_str,
};

const ENV_ADDONS_DIR: &str = "ZUNPDF_ADDONS_DIR";
const ENV_ORT_PATH: &str = "ZUNPDF_ORT_PATH";
const MAX_MANIFEST_BYTES: u64 = 512 * 1024;
const MAX_ADDON_FILE_BYTES: u64 = 128 * 1024 * 1024;
const OFFICIAL_ADDON_PREFIX: &str = "https://github.com/zun3007/ZunPDF/releases/download/";
const OFFICIAL_ADDON_PATH_PREFIX: &str = "/zun3007/ZunPDF/releases/download/";

const OCR_MODEL_FILES: &[&str] = &["det.onnx", "rec_vi.onnx", "dict_vi.txt", "model_meta.json"];

fn platform_ort_lib_name() -> &'static str {
    if cfg!(windows) {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    }
}

static ADDON_INSTALL_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AddonDownloadManifest {
    pub files: Vec<AddonRemoteFile>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AddonRemoteFile {
    pub filename: String,
    pub url: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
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
    let lib_name = platform_ort_lib_name();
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
    let mut ocr_missing: Vec<String> = Vec::new();
    if !ort_found {
        ocr_missing.push(platform_ort_lib_name().to_string());
    }
    for name in OCR_MODEL_FILES {
        if !ocr_dir.join(name).is_file() {
            ocr_missing.push((*name).to_string());
        }
    }
    let ocr_installed = ort_found && ocr_missing.is_empty();

    vec![AddonStatus {
        id: AddonId::OcrVietnamesePack,
        installed: ocr_installed,
        size_mb: dir_size_mb(&ocr_dir),
        install_dir: ocr_dir.to_string_lossy().into_owned(),
        missing_files: ocr_missing,
        active_note: if ocr_installed {
            "Sẵn sàng nhận dạng tiếng Việt cục bộ".to_string()
        } else {
            "Gói tải rời (~57 MB) — chỉ tải khi bạn cần nhận dạng chữ trên bản scan".to_string()
        },
    }]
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
            name == platform_ort_lib_name() || OCR_MODEL_FILES.contains(&name)
        }
    }
}

fn has_dot_or_encoded_dot_segment(raw_trimmed: &str) -> bool {
    let Some((_, after_scheme)) = raw_trimmed.split_once("://") else {
        return true;
    };
    let Some(idx) = after_scheme.find('/') else {
        return false;
    };
    let raw_path = &after_scheme[idx..];
    let path_only = raw_path.split(['?', '#']).next().unwrap_or(raw_path);
    let lower_path = path_only.to_ascii_lowercase();
    if lower_path.contains("%2f") || lower_path.contains("%5c") {
        return true;
    }
    lower_path
        .split(['/', '\\'])
        .any(|seg| matches!(seg, "." | ".." | "%2e" | "%2e%2e" | ".%2e" | "%2e."))
}

/// Strictly validate an official `ZunPDF` GitHub Releases add-on URL against dot-segment
/// traversal, userinfo, query/fragment injection, and host spoofing.
pub fn validate_official_addon_url(raw: &str) -> ZunResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().any(char::is_control)
        || trimmed.contains(char::is_whitespace)
        || trimmed.contains('\\')
    {
        return Err(ZunError::InvalidArgument(format!(
            "URL gói mở rộng không hợp lệ (chỉ chấp nhận {OFFICIAL_ADDON_PREFIX})"
        )));
    }
    if has_dot_or_encoded_dot_segment(trimmed) {
        return Err(ZunError::InvalidArgument(format!(
            "URL gói mở rộng chứa thành phần đường dẫn không hợp lệ ({OFFICIAL_ADDON_PREFIX})"
        )));
    }
    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|e| ZunError::InvalidArgument(format!("URL gói mở rộng không hợp lệ: {e}")))?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ZunError::InvalidArgument(format!(
            "URL gói mở rộng không được chứa thông tin xác thực ({OFFICIAL_ADDON_PREFIX})"
        )));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() || trimmed.contains(['?', '#']) {
        return Err(ZunError::InvalidArgument(format!(
            "URL gói mở rộng không được chứa query hoặc fragment ({OFFICIAL_ADDON_PREFIX})"
        )));
    }
    if parsed.scheme() != "https"
        || parsed.host_str() != Some("github.com")
        || parsed.port().is_some()
        || !parsed.path().starts_with(OFFICIAL_ADDON_PATH_PREFIX)
        || parsed
            .path_segments()
            .is_some_and(|mut segs| segs.any(|s| s == "." || s == ".."))
    {
        return Err(ZunError::InvalidArgument(format!(
            "URL gói mở rộng phải thuộc nguồn chính thức ({OFFICIAL_ADDON_PREFIX})"
        )));
    }
    Ok(parsed.into())
}

struct TempFileGuard {
    path: PathBuf,
    disarmed: bool,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            disarmed: false,
        }
    }

    fn disarm(&mut self) {
        self.disarmed = true;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if !self.disarmed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

struct StagedAddonFile {
    guard: TempFileGuard,
    final_path: PathBuf,
}

struct HashingWriter<W> {
    inner: W,
    hasher: Sha256,
}

impl<W: std::io::Write> std::io::Write for HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

fn build_addon_http_client(raw_url: &str) -> ZunResult<(reqwest::Url, reqwest::blocking::Client)> {
    let (norm, host, port, is_loopback) = validate_safe_url_str(raw_url, false)?;
    let parsed = reqwest::Url::parse(&norm)
        .map_err(|e| ZunError::InvalidArgument(format!("URL gói mở rộng không hợp lệ: {e}")))?;
    let mut builder = reqwest::blocking::Client::builder()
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

fn stream_reader_bounded_with_progress<R: std::io::Read, F: FnMut(u64)>(
    reader: R,
    dest: &Path,
    max_bytes: u64,
    label: &str,
    mut on_chunk: F,
) -> ZunResult<String> {
    let file = File::create(dest)?;
    let mut hw = HashingWriter {
        inner: std::io::BufWriter::with_capacity(64 * 1024, file),
        hasher: Sha256::new(),
    };
    let mut limited = reader.take(max_bytes + 1);
    let mut buf = vec![0_u8; 65_536];
    let mut written = 0_u64;
    loop {
        let n = limited.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hw.write_all(&buf[..n])?;
        written += n as u64;
        if written > max_bytes {
            drop(hw);
            let _ = std::fs::remove_file(dest);
            return Err(ZunError::InvalidArgument(format!(
                "Dung lượng {label} vượt giới hạn an toàn ({max_bytes} bytes)"
            )));
        }
        on_chunk(n as u64);
    }
    hw.flush()?;
    let inner = hw
        .inner
        .into_inner()
        .map_err(std::io::IntoInnerError::into_error)?;
    inner.sync_all()?;
    let digest = hw.hasher.finalize();
    Ok(digest.iter().fold(String::with_capacity(64), |mut acc, b| {
        use std::fmt::Write as _;
        let _ = write!(acc, "{b:02x}");
        acc
    }))
}

fn stream_download_bounded_with_progress<F: FnMut(u64, Option<u64>)>(
    resp: reqwest::blocking::Response,
    dest: &Path,
    max_bytes: u64,
    label: &str,
    mut on_progress: F,
) -> ZunResult<String> {
    let content_len = resp.content_length();
    if let Some(len) = content_len
        && len > max_bytes
    {
        return Err(ZunError::InvalidArgument(format!(
            "Dung lượng {label} vượt giới hạn an toàn ({len} > {max_bytes} bytes)"
        )));
    }
    stream_reader_bounded_with_progress(resp, dest, max_bytes, label, |chunk_bytes| {
        on_progress(chunk_bytes, content_len);
    })
}

/// Official HTTPS manifest URLs for one-click automatic add-on installation.
#[must_use]
pub fn default_addon_manifest_url(id: AddonId) -> &'static str {
    match id {
        AddonId::OcrVietnamesePack => {
            "https://github.com/zun3007/ZunPDF/releases/download/addons-v2/addon-ocr-vi-win-x64.json"
        }
    }
}

fn fetch_with_safe_redirects(
    raw_url: &str,
    hops_left: u8,
    label: &str,
) -> ZunResult<reqwest::blocking::Response> {
    let (parsed, client) = build_addon_http_client(raw_url)?;
    let resp = client.get(parsed.clone()).send().map_err(|e| {
        ZunError::InvalidArgument(format!("Tải {label} thất bại: {}", e.without_url()))
    })?;
    if resp.status().is_redirection() {
        if hops_left == 0 {
            return Err(ZunError::InvalidArgument(format!(
                "Quá nhiều chuyển hướng khi tải {label}"
            )));
        }
        let loc = resp
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                ZunError::InvalidArgument(format!("Thiếu địa chỉ chuyển hướng khi tải {label}"))
            })?;
        let next = parsed
            .join(loc)
            .map_err(|e| ZunError::InvalidArgument(format!("Chuyển hướng không hợp lệ: {e}")))?;
        let (safe_next, _, _, is_loopback) = validate_safe_url_str(next.as_str(), false)?;
        if is_loopback {
            return Err(ZunError::InvalidArgument(format!(
                "Chặn chuyển hướng tới máy cục bộ khi tải {label}"
            )));
        }
        return fetch_with_safe_redirects(&safe_next, hops_left - 1, label);
    }
    resp.error_for_status()
        .map_err(|e| ZunError::InvalidArgument(format!("HTTP lỗi {label}: {}", e.without_url())))
}

fn validate_addon_item(id: AddonId, item: &AddonRemoteFile) -> ZunResult<&str> {
    let _ = validate_official_addon_url(&item.url)?;
    if !is_valid_sha256_hex(&item.sha256) {
        return Err(ZunError::InvalidArgument(format!(
            "Thiếu chữ ký băm SHA-256 hợp lệ cho {}",
            item.filename
        )));
    }
    if item.filename.is_empty()
        || item.filename.contains('/')
        || item.filename.contains('\\')
        || item.filename.contains("..")
    {
        return Err(ZunError::InvalidArgument(format!(
            "Tên tệp không hợp lệ: {}",
            item.filename
        )));
    }
    if !is_allowed_addon_filename(id, &item.filename) {
        return Err(ZunError::InvalidArgument(format!(
            "Tên tệp không nằm trong danh sách cho phép: {}",
            item.filename
        )));
    }
    Ok(item.filename.as_str())
}

fn stage_and_verify_item<F: FnMut(u64, Option<u64>)>(
    dest_dir: &Path,
    id: AddonId,
    item: &AddonRemoteFile,
    on_progress: F,
) -> ZunResult<StagedAddonFile> {
    let safe_name = validate_addon_item(id, item)?;
    let final_path = dest_dir.join(safe_name);
    let tmp_path = dest_dir.join(format!(
        ".{safe_name}.{}.{}.tmp",
        std::process::id(),
        next_temp_seq()
    ));
    let guard = TempFileGuard::new(tmp_path.clone());
    let resp = fetch_with_safe_redirects(&item.url, 4, safe_name)?;

    let actual_sha = stream_download_bounded_with_progress(
        resp,
        &tmp_path,
        MAX_ADDON_FILE_BYTES,
        safe_name,
        on_progress,
    )?;
    if !actual_sha.eq_ignore_ascii_case(item.sha256.trim()) {
        return Err(ZunError::InvalidArgument(format!(
            "Kiểm tra toàn vẹn SHA-256 thất bại cho {safe_name}"
        )));
    }
    Ok(StagedAddonFile { guard, final_path })
}

/// Download and SHA-256-verify add-on files with streaming byte-progress `(downloaded, total)`
/// under a single-flight process lock and atomic staging.
pub fn install_addon_with_progress<F>(
    id: AddonId,
    manifest_url: &str,
    mut on_progress: F,
) -> ZunResult<AddonStatus>
where
    F: FnMut(u64, u64) + Send,
{
    let subdir = match id {
        AddonId::OcrVietnamesePack => "ocr",
    };
    let resolved = if manifest_url.trim().is_empty() {
        validate_official_addon_url(default_addon_manifest_url(id))?
    } else {
        validate_official_addon_url(manifest_url)?
    };

    let _single_flight = ADDON_INSTALL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dest_dir = resolve_addons_root().join(subdir);
    std::fs::create_dir_all(&dest_dir)?;

    std::thread::scope(|scope| {
        scope
            .spawn(|| -> ZunResult<()> {
                let manifest_resp = fetch_with_safe_redirects(&resolved, 4, "manifest")?;
                let manifest_tmp = dest_dir.join(format!(
                    ".manifest.{}.{}.tmp",
                    std::process::id(),
                    next_temp_seq()
                ));
                let manifest_guard = TempFileGuard::new(manifest_tmp.clone());
                let _ = stream_download_bounded_with_progress(
                    manifest_resp,
                    &manifest_tmp,
                    MAX_MANIFEST_BYTES,
                    "manifest",
                    |_, _| {},
                )?;
                let manifest_bytes = std::fs::read(&manifest_tmp)?;
                drop(manifest_guard);

                let manifest: AddonDownloadManifest = serde_json::from_slice(&manifest_bytes)
                    .map_err(|e| {
                        ZunError::InvalidArgument(format!("Manifest JSON không hợp lệ: {e}"))
                    })?;

                if manifest.files.is_empty() {
                    return Err(ZunError::InvalidArgument(
                        "Manifest gói mở rộng rỗng, không có tệp để cài đặt".to_string(),
                    ));
                }
                let mut seen_names = std::collections::HashSet::with_capacity(manifest.files.len());
                for item in &manifest.files {
                    let safe_name = validate_addon_item(id, item)?;
                    if !seen_names.insert(safe_name) {
                        return Err(ZunError::InvalidArgument(format!(
                            "Manifest chứa tên tệp trùng lặp: {safe_name}"
                        )));
                    }
                }

                let manifest_known_total: u64 = manifest
                    .files
                    .iter()
                    .filter_map(|item| item.size_bytes)
                    .sum();
                let mut downloaded_total = 0_u64;
                let mut completed_prefix = 0_u64;
                let mut staged = Vec::with_capacity(manifest.files.len());

                for item in &manifest.files {
                    let item_expected = item.size_bytes;
                    let mut item_downloaded = 0_u64;
                    let entry = stage_and_verify_item(&dest_dir, id, item, |chunk, hdr_len| {
                        downloaded_total += chunk;
                        item_downloaded += chunk;
                        let item_est = hdr_len.or(item_expected).unwrap_or(item_downloaded);
                        let est_total = manifest_known_total
                            .max(completed_prefix + item_est)
                            .max(downloaded_total);
                        on_progress(downloaded_total, est_total);
                    })?;
                    completed_prefix += item_downloaded;
                    staged.push(entry);
                }

                for mut entry in staged {
                    atomic_replace_file(&entry.guard.path, &entry.final_path)?;
                    entry.guard.disarm();
                }
                Ok(())
            })
            .join()
            .map_err(|_| ZunError::InvalidArgument("Luồng tải gói mở rộng bị gián đoạn".into()))?
    })?;

    list_addon_statuses()
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| ZunError::InvalidArgument("Không cập nhật được trạng thái gói".into()))
}

/// Download and SHA-256-verify add-on files from `manifest_url` (or official default pack if empty).
pub fn install_addon_from_manifest(id: AddonId, manifest_url: &str) -> ZunResult<AddonStatus> {
    install_addon_with_progress(id, manifest_url, |_, _| {})
}

/// Convenience wrapper installing an add-on pack from `manifest_url` (or default official URL).
pub fn install_addon(id: AddonId, manifest_url: &str) -> ZunResult<AddonStatus> {
    install_addon_with_progress(id, manifest_url, |_, _| {})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_manifest_urls_are_https_and_ssrf_redirects_are_blocked() {
        assert!(
            default_addon_manifest_url(AddonId::OcrVietnamesePack)
                .starts_with(OFFICIAL_ADDON_PREFIX)
        );
        assert!(fetch_with_safe_redirects("http://169.254.169.254/latest", 2, "test").is_err());
        assert!(fetch_with_safe_redirects("https://127.0.0.1/manifest.json", 2, "test").is_err());
        assert!(fetch_with_safe_redirects("file:///etc/passwd", 2, "test").is_err());
    }

    #[test]
    fn rejects_untrusted_urls_path_traversal_and_foreign_platform_libs() {
        let valid_sha = "a".repeat(64);
        let official_file_url = format!("{OFFICIAL_ADDON_PREFIX}addons-v2/det.onnx");

        // Untrusted manifest URL must fail before network access.
        let err = install_addon_from_manifest(
            AddonId::OcrVietnamesePack,
            "https://evil.example.com/manifest.json",
        )
        .expect_err("untrusted manifest url must fail");
        assert!(err.to_string().contains(OFFICIAL_ADDON_PREFIX));

        // Untrusted item.url in manifest.
        let bad_url_item = AddonRemoteFile {
            filename: "det.onnx".to_string(),
            url: "https://evil.example.com/det.onnx".to_string(),
            sha256: valid_sha.clone(),
            size_bytes: None,
        };
        assert!(validate_addon_item(AddonId::OcrVietnamesePack, &bad_url_item).is_err());

        // Dot-segment path traversal & query/fragment/userinfo bypasses must fail.
        for bypass_url in [
            "https://github.com/zun3007/ZunPDF/releases/download/../../../../attacker/repo/releases/download/v1/x.json",
            "https://github.com/zun3007/ZunPDF/releases/download/addons-v2/det.onnx?q=1",
            "https://github.com/zun3007/ZunPDF/releases/download/addons-v2/det.onnx#frag",
            "https://github.com/zun3007/ZunPDF/releases/download/addons-v2/./det.onnx",
            "https://github.com/zun3007/ZunPDF/releases/download/addons-v2/%2e%2e/det.onnx",
            "https://user:pass@github.com/zun3007/ZunPDF/releases/download/addons-v2/det.onnx",
        ] {
            assert!(
                validate_official_addon_url(bypass_url).is_err(),
                "expected validate_official_addon_url rejection for {bypass_url}"
            );
            assert!(
                install_addon_from_manifest(AddonId::OcrVietnamesePack, bypass_url).is_err(),
                "expected install_addon_from_manifest rejection for {bypass_url}"
            );
            let bad_item = AddonRemoteFile {
                filename: "det.onnx".to_string(),
                url: bypass_url.to_string(),
                sha256: valid_sha.clone(),
                size_bytes: None,
            };
            assert!(
                validate_addon_item(AddonId::OcrVietnamesePack, &bad_item).is_err(),
                "expected validate_addon_item rejection for {bypass_url}"
            );
        }

        // Path traversal / separators rejected before allowlist check.
        for bad_name in ["../det.onnx", "sub/det.onnx", r"sub\det.onnx", ".."] {
            let item = AddonRemoteFile {
                filename: bad_name.to_string(),
                url: official_file_url.clone(),
                sha256: valid_sha.clone(),
                size_bytes: None,
            };
            assert!(
                validate_addon_item(AddonId::OcrVietnamesePack, &item).is_err(),
                "expected rejection for {bad_name}"
            );
        }

        // Dynamic libraries restricted to current platform.
        assert!(is_allowed_addon_filename(
            AddonId::OcrVietnamesePack,
            platform_ort_lib_name()
        ));
        let foreign_ort = if cfg!(windows) {
            "libonnxruntime.so"
        } else {
            "onnxruntime.dll"
        };
        assert!(!is_allowed_addon_filename(
            AddonId::OcrVietnamesePack,
            foreign_ort
        ));
    }

    #[test]
    fn temp_file_guard_cleans_up_unless_disarmed() {
        let dir = std::env::temp_dir();
        let tmp_drop = dir.join(format!("zunpdf_guard_drop_{}.tmp", next_temp_seq()));
        std::fs::write(&tmp_drop, b"partial").expect("write tmp");
        {
            let _guard = TempFileGuard::new(tmp_drop.clone());
        }
        assert!(!tmp_drop.exists(), "guard drop must delete temp file");

        let tmp_keep = dir.join(format!("zunpdf_guard_keep_{}.tmp", next_temp_seq()));
        std::fs::write(&tmp_keep, b"final").expect("write tmp");
        {
            let mut guard = TempFileGuard::new(tmp_keep.clone());
            guard.disarm();
        }
        assert!(tmp_keep.exists(), "disarmed guard must preserve file");
        let _ = std::fs::remove_file(&tmp_keep);
    }

    #[test]
    fn streaming_reader_reports_chunked_progress_and_exact_sha256() {
        let payload = vec![0x5A_u8; 140_000];
        let dest = std::env::temp_dir().join(format!("zunpdf_stream_test_{}.bin", next_temp_seq()));
        let mut updates = Vec::new();
        let mut acc = 0_u64;
        let sha = stream_reader_bounded_with_progress(
            std::io::Cursor::new(&payload),
            &dest,
            MAX_ADDON_FILE_BYTES,
            "test-payload",
            |chunk| {
                acc += chunk;
                updates.push(acc);
            },
        )
        .expect("stream payload");

        assert!(
            updates.len() >= 3,
            "expected chunked callbacks, got {updates:?}"
        );
        assert_eq!(updates.last().copied(), Some(payload.len() as u64));
        assert!(verify_sha256_file(&dest, &sha).expect("verify sha256"));
        let _ = std::fs::remove_file(&dest);

        assert!(
            install_addon_with_progress(
                AddonId::OcrVietnamesePack,
                "https://evil.example.com/manifest.json",
                |_, _| {},
            )
            .is_err()
        );
        assert!(
            install_addon(
                AddonId::OcrVietnamesePack,
                "https://evil.example.com/manifest.json",
            )
            .is_err()
        );
    }
}

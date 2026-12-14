//! Shared network URL / SSRF safety guardrails and safe atomic sibling file replacement.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::{ZunError, ZunResult};

static TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Return a monotonically increasing sequence number for collision-free temporary file paths.
#[must_use]
pub fn next_temp_seq() -> u64 {
    TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed)
}

/// Returns `true` if `ip` belongs to loopback, private, link-local, CGNAT, unspecified,
/// documentation, or multicast ranges that must never be reached via remote HTTP redirects or DNS.
#[must_use]
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_blocked_ipv4(mapped);
            }
            let segs = v6.segments();
            // IPv4-compatible IPv6 (`::w.x.y.z`, first 96 bits zero).
            if segs[..6] == [0; 6] {
                let compat = Ipv4Addr::new(
                    (segs[6] >> 8) as u8,
                    segs[6] as u8,
                    (segs[7] >> 8) as u8,
                    segs[7] as u8,
                );
                if is_blocked_ipv4(compat) {
                    return true;
                }
            }
            // 6to4 (`2002::/16`): inspect embedded IPv4 in segments[1..3].
            if segs[0] == 0x2002 {
                let embedded = Ipv4Addr::new(
                    (segs[1] >> 8) as u8,
                    segs[1] as u8,
                    (segs[2] >> 8) as u8,
                    segs[2] as u8,
                );
                if is_blocked_ipv4(embedded) {
                    return true;
                }
            }
            // Teredo (`2001::/32`): block tunnelled IPv6 addresses unconditionally.
            if segs[0] == 0x2001 && segs[1] == 0x0000 {
                return true;
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || is_ipv6_ula(v6)
                || is_ipv6_unicast_link_local(v6)
        }
    }
}

fn is_blocked_ipv4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    let is_cgnat = o[0] == 100 && (o[1] & 0b1100_0000) == 64;
    let is_this_net = o[0] == 0;
    v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_unspecified()
        || v4.is_multicast()
        || is_cgnat
        || is_this_net
}

fn is_ipv6_ula(v6: Ipv6Addr) -> bool {
    (v6.segments()[0] & 0xfe00) == 0xfc00
}

fn is_ipv6_unicast_link_local(v6: Ipv6Addr) -> bool {
    (v6.segments()[0] & 0xffc0) == 0xfe80
}

fn strip_ipv6_brackets(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host)
}

fn is_exact_loopback_name(norm_host: &str) -> bool {
    matches!(norm_host, "localhost" | "127.0.0.1" | "::1")
}

fn is_forbidden_metadata_host(norm_host: &str) -> bool {
    let ext_is_local = Path::new(norm_host)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("local"));
    norm_host == "metadata.google.internal"
        || norm_host == "metadata"
        || norm_host == "instance-data"
        || norm_host.ends_with(".internal")
        || norm_host.ends_with(".localhost")
        || norm_host.ends_with(".localdomain")
        || ext_is_local
}

fn split_authority_host_port(authority: &str, default_port: u16) -> ZunResult<(String, u16)> {
    if authority.is_empty() || authority.contains('@') {
        return Err(ZunError::InvalidArgument(
            "URL không hợp lệ hoặc chứa thông tin xác thực trong authority".to_string(),
        ));
    }
    let (raw_host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let Some(end_bracket) = rest.find(']') else {
            return Err(ZunError::InvalidArgument(
                "Địa chỉ IPv6 không hợp lệ".to_string(),
            ));
        };
        let host_part = &rest[..end_bracket];
        let after = &rest[end_bracket + 1..];
        let port = if let Some(p_str) = after.strip_prefix(':') {
            p_str
                .parse::<u16>()
                .map_err(|_| ZunError::InvalidArgument("Cổng URL không hợp lệ".into()))?
        } else if after.is_empty() {
            default_port
        } else {
            return Err(ZunError::InvalidArgument("URL host không hợp lệ".into()));
        };
        (host_part, port)
    } else if let Some((h, p_str)) = authority.rsplit_once(':') {
        let port = p_str
            .parse::<u16>()
            .map_err(|_| ZunError::InvalidArgument("Cổng URL không hợp lệ".into()))?;
        (h, port)
    } else {
        (authority, default_port)
    };

    if raw_host.ends_with('.') {
        return Err(ZunError::InvalidArgument(
            "Không chấp nhận dấu chấm ở cuối tên máy chủ".into(),
        ));
    }
    let clean_host = strip_ipv6_brackets(raw_host).to_ascii_lowercase();
    if clean_host.is_empty() {
        return Err(ZunError::InvalidArgument("URL thiếu tên máy chủ".into()));
    }
    Ok((clean_host, port))
}

fn validate_raw_url_authority(raw_url: &str) -> ZunResult<&str> {
    let trimmed = raw_url.trim();
    if trimmed.chars().any(char::is_control) || trimmed.contains(char::is_whitespace) {
        return Err(ZunError::InvalidArgument(
            "URL chứa ký tự trắng hoặc điều khiển không hợp lệ".into(),
        ));
    }
    let Some((scheme_raw, rest)) = trimmed.split_once("://") else {
        return Err(ZunError::InvalidArgument("URL thiếu giao thức".into()));
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let raw_authority = &rest[..authority_end];
    if raw_authority.is_empty() || raw_authority.contains('@') {
        return Err(ZunError::InvalidArgument(
            "URL không hợp lệ hoặc chứa thông tin xác thực trong authority".to_string(),
        ));
    }
    if raw_authority.contains('%') {
        return Err(ZunError::InvalidArgument(
            "URL chứa ký tự mã hóa phần trăm không hợp lệ trong tên máy chủ".into(),
        ));
    }
    if scheme_raw.eq_ignore_ascii_case("http") || scheme_raw.eq_ignore_ascii_case("https") {
        let _ = split_authority_host_port(raw_authority, 443)?;
    }
    Ok(trimmed)
}

fn enforce_url_host_policy(scheme: &str, host: &str, allow_loopback_http: bool) -> ZunResult<bool> {
    let is_loopback =
        is_exact_loopback_name(host) || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    if is_loopback && !allow_loopback_http {
        return Err(ZunError::InvalidArgument(
            "Chặn kết nối tới địa chỉ loopback (localhost / 127.0.0.1 / [::1])".into(),
        ));
    }
    if scheme == "http" && !is_loopback {
        return Err(ZunError::InvalidArgument(
            "Kết nối HTTP chỉ cho phép tới localhost / 127.0.0.1 / [::1]".into(),
        ));
    }
    if is_forbidden_metadata_host(host) {
        return Err(ZunError::InvalidArgument(
            "Chặn địa chỉ máy chủ nội bộ hoặc metadata".into(),
        ));
    }
    if !is_loopback
        && let Ok(ip) = host.parse::<IpAddr>()
        && is_blocked_ip(ip)
    {
        return Err(ZunError::InvalidArgument(
            "Chặn địa chỉ IP nội bộ / liên kết cục bộ không an toàn".into(),
        ));
    }
    Ok(is_loopback)
}

/// Strictly validate an outbound `HTTPS` (or optional exact-loopback `HTTP`) URL string.
///
/// Returns `(trimmed_url, normalized_host, port, is_loopback)`.
pub fn validate_safe_url_str(
    raw_url: &str,
    allow_loopback_http: bool,
) -> ZunResult<(String, String, u16, bool)> {
    let trimmed = validate_raw_url_authority(raw_url)?;
    let parsed = url::Url::parse(trimmed)
        .map_err(|e| ZunError::InvalidArgument(format!("URL không hợp lệ: {e}")))?;
    let scheme = parsed.scheme();
    if !matches!(scheme, "https" | "http") {
        return Err(ZunError::InvalidArgument(format!(
            "Giao thức URL '{scheme}' không được hỗ trợ"
        )));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ZunError::InvalidArgument(
            "URL không hợp lệ hoặc chứa thông tin xác thực trong authority".to_string(),
        ));
    }
    let raw_host = parsed
        .host_str()
        .ok_or_else(|| ZunError::InvalidArgument("URL thiếu tên máy chủ".into()))?;
    if raw_host.contains('%') || raw_host.ends_with('.') {
        return Err(ZunError::InvalidArgument(
            "Tên máy chủ URL chứa ký tự hoặc dấu chấm cuối không hợp lệ".into(),
        ));
    }
    let host = strip_ipv6_brackets(raw_host).to_ascii_lowercase();
    if host.is_empty() {
        return Err(ZunError::InvalidArgument("URL thiếu tên máy chủ".into()));
    }
    let port = parsed
        .port_or_known_default()
        .ok_or_else(|| ZunError::InvalidArgument("Cổng URL không hợp lệ".into()))?;
    let is_loopback = enforce_url_host_policy(scheme, &host, allow_loopback_http)?;
    Ok((parsed.into(), host, port, is_loopback))
}

/// Resolve `host:port` via system DNS and verify ALL returned IPs are safe (non-private/metadata).
pub fn resolve_verified_socket_addrs(
    host: &str,
    port: u16,
    is_loopback: bool,
) -> ZunResult<Vec<std::net::SocketAddr>> {
    use std::net::ToSocketAddrs as _;

    if is_loopback {
        return Ok(Vec::new());
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err(ZunError::InvalidArgument(
                "Chặn địa chỉ IP nội bộ / liên kết cục bộ không an toàn".into(),
            ));
        }
        return Ok(Vec::new());
    }
    let addrs: Vec<std::net::SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|e| ZunError::InvalidArgument(format!("Không phân giải được máy chủ: {e}")))?
        .collect();
    if addrs.is_empty() {
        return Err(ZunError::InvalidArgument(
            "Máy chủ không trả về địa chỉ IP hợp lệ".into(),
        ));
    }
    for addr in &addrs {
        if is_blocked_ip(addr.ip()) {
            return Err(ZunError::InvalidArgument(
                "Chặn tên miền trỏ tới địa chỉ IP nội bộ / metadata".into(),
            ));
        }
    }
    Ok(addrs)
}

/// Resolve `host:port` via system DNS and return the first verified public `SocketAddr`.
pub fn resolve_verified_socket_addr(
    host: &str,
    port: u16,
    is_loopback: bool,
) -> ZunResult<Option<std::net::SocketAddr>> {
    Ok(resolve_verified_socket_addrs(host, port, is_loopback)?
        .into_iter()
        .next())
}

fn has_invalid_unc_server_chars(raw_server: &str) -> bool {
    raw_server.is_empty()
        || matches!(raw_server.trim_end(), "." | "..")
        || raw_server.ends_with('.')
        || raw_server.contains([':', '@', '%', '*', '?', '"', '<', '>', '|'])
        || raw_server.chars().any(char::is_whitespace)
}

fn is_blocked_unc_server(raw_server: &str) -> bool {
    if has_invalid_unc_server_chars(raw_server) {
        return true;
    }
    let lower = raw_server.to_ascii_lowercase();
    let is_meta = matches!(
        lower.as_str(),
        "metadata" | "metadata.google.internal" | "instance-data"
    ) || lower.ends_with(".internal");
    if is_meta {
        return true;
    }
    lower.parse::<std::net::Ipv4Addr>().is_ok_and(|v4| {
        v4.is_link_local() || v4.is_unspecified() || v4.is_multicast() || v4.is_broadcast()
    })
}

fn has_invalid_win_segment_chars(seg: &str) -> bool {
    seg.contains(['*', '?', '"', '<', '>', '|', ':'])
}

fn is_invalid_win_segment(seg: &str) -> bool {
    matches!(seg.trim_end(), "" | "." | "..") || has_invalid_win_segment_chars(seg)
}

fn starts_with_unc_or_device_prefix(trimmed: &str) -> bool {
    matches!(trimmed.as_bytes(), [b'\\' | b'/', b'\\' | b'/', ..])
}

fn validate_unc_share(share: &str) -> ZunResult<()> {
    let bad_admin = share.eq_ignore_ascii_case("ipc$")
        || share.eq_ignore_ascii_case("pipe")
        || share.eq_ignore_ascii_case("mailslot");
    if is_invalid_win_segment(share) || bad_admin {
        return Err(ZunError::InvalidArgument(
            "Tên thư mục chia sẻ UNC không hợp lệ".into(),
        ));
    }
    Ok(())
}

fn validate_unc_tail<'a>(parts: impl Iterator<Item = &'a str>) -> ZunResult<Vec<&'a str>> {
    let tail: Vec<&str> = parts.collect();
    if tail.is_empty() || tail.iter().any(|seg| is_invalid_win_segment(seg)) {
        return Err(ZunError::InvalidArgument(
            "Đường dẫn tệp trên UNC không hợp lệ".into(),
        ));
    }
    Ok(tail)
}

fn validate_unc_path(trimmed: &str) -> ZunResult<PathBuf> {
    if !starts_with_unc_or_device_prefix(trimmed) {
        return Err(ZunError::InvalidArgument(
            "Đường dẫn UNC không hợp lệ".into(),
        ));
    }
    let rest = &trimmed[2..];
    if rest.starts_with('.') || rest.starts_with('?') {
        return Err(ZunError::InvalidArgument(
            "Không chấp nhận đường dẫn thiết bị Windows".into(),
        ));
    }
    let mut parts = rest.split(['\\', '/']).filter(|s| !s.is_empty());
    let server = parts
        .next()
        .ok_or_else(|| ZunError::InvalidArgument("Đường dẫn UNC thiếu tên máy chủ".into()))?;
    if is_blocked_unc_server(server) {
        return Err(ZunError::InvalidArgument(
            "Tên máy chủ UNC không hợp lệ hoặc bị chặn".into(),
        ));
    }
    let share = parts.next().ok_or_else(|| {
        ZunError::InvalidArgument("Đường dẫn UNC thiếu tên thư mục chia sẻ".into())
    })?;
    validate_unc_share(share)?;
    let tail = validate_unc_tail(parts)?;
    #[cfg(windows)]
    {
        Ok(PathBuf::from(format!(
            r"\\{server}\{share}\{}",
            tail.join(r"\")
        )))
    }
    #[cfg(not(windows))]
    {
        Ok(PathBuf::from(format!(
            "//{server}/{share}/{}",
            tail.join("/")
        )))
    }
}

/// Validate a local file path or SMB/UNC network share path (`\\server\share\...` or `//server/share/...`).
///
/// Rejects empty inputs, `NUL`/control characters, URL schemes (`file://`, `http://`, ...),
/// Windows device namespaces (`\\.\`, `\\?\`), `IPC$`/pipe shares, metadata/link-local UNC servers,
/// UNC `.`/`..` traversal, invalid drive/ADS colons, and files whose extension does not match
/// `allowed_exts` (when non-empty).
pub fn validate_local_or_unc_file_path(raw: &str, allowed_exts: &[&str]) -> ZunResult<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.chars().any(char::is_control) {
        return Err(ZunError::InvalidArgument(
            "Đường dẫn tệp chứa ký tự không hợp lệ".into(),
        ));
    }
    if trimmed.contains("://") {
        return Err(ZunError::InvalidArgument(
            "Không chấp nhận URL thay cho đường dẫn tệp".into(),
        ));
    }
    let pb = if starts_with_unc_or_device_prefix(trimmed) {
        validate_unc_path(trimmed)?
    } else {
        let has_drive_prefix = trimmed
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
            && trimmed.as_bytes().get(1) == Some(&b':');
        let after_drive = if has_drive_prefix {
            &trimmed[2..]
        } else {
            trimmed
        };
        if has_invalid_win_segment_chars(after_drive) {
            return Err(ZunError::InvalidArgument(
                "Đường dẫn tệp chứa ký tự không hợp lệ".into(),
            ));
        }
        let has_parent_seg = after_drive
            .split(['\\', '/'])
            .any(|seg| seg.trim_end() == "..");
        let pb = PathBuf::from(trimmed);
        if has_parent_seg
            || pb
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(ZunError::InvalidArgument(
                "Đường dẫn tệp không được chứa thành phần '..'".into(),
            ));
        }
        pb
    };
    if !allowed_exts.is_empty() {
        let ext_ok = pb
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| allowed_exts.iter().any(|a| ext.eq_ignore_ascii_case(a)));
        if !ext_ok {
            return Err(ZunError::InvalidArgument(format!(
                "Định dạng tệp không hợp lệ (cần {})",
                allowed_exts.join(", ")
            )));
        }
    }
    Ok(pb)
}

/// Safely replace `dest` with sibling staging file `tmp` without deleting `dest` upfront.
///
/// Precondition: `tmp` MUST reside on the same filesystem/mount as `dest` (typically a sibling
/// temporary file in the same parent directory) so `std::fs::rename` remains atomic and never
/// fails with a cross-device (`EXDEV`) error.
pub fn atomic_replace_file(tmp: &Path, dest: &Path) -> ZunResult<()> {
    match std::fs::rename(tmp, dest) {
        Ok(()) => Ok(()),
        Err(_err) if dest.exists() => {
            let pid = std::process::id();
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos());
            let seq = next_temp_seq();
            let name = dest.file_name().map_or_else(
                || "target.bin".to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            let backup: PathBuf =
                dest.with_file_name(format!(".{name}.{pid}.{nanos}.{seq}.zunpdf.bak"));
            std::fs::rename(dest, &backup)?;
            match std::fs::rename(tmp, dest) {
                Ok(()) => {
                    let _ = std::fs::remove_file(&backup);
                    Ok(())
                }
                Err(rename_err) => {
                    let _ = std::fs::rename(&backup, dest);
                    Err(rename_err.into())
                }
            }
        }
        Err(err) => Err(err.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_ipv6_cgnat_trailing_dot_and_spoofed_localhost() {
        assert!(validate_safe_url_str("https://api.openai.com/v1", true).is_ok());
        assert!(validate_safe_url_str("https://api.openai.com/v1", false).is_ok());
        assert!(validate_safe_url_str("http://127.0.0.1:11434/v1", true).is_ok());
        assert!(validate_safe_url_str("https://127.0.0.1:11434/v1", true).is_ok());
        assert!(validate_safe_url_str("http://[::1]:11434/v1", true).is_ok());
        assert!(validate_safe_url_str("https://localhost:8443/v1", true).is_ok());
        assert!(validate_safe_url_str("http://127.0.0.1:11434/v1", false).is_err());
        assert!(validate_safe_url_str("https://127.0.0.1:11434/v1", false).is_err());
        assert!(validate_safe_url_str("https://localhost:8443/v1", false).is_err());
        assert!(validate_safe_url_str("https://[::1]:11434/v1", false).is_err());

        for bad in [
            "http://localhost.evil.com/manifest.json",
            "https://sub.localhost/v1",
            "https://foo.localdomain/v1",
            "https://[::ffff:169.254.169.254]/latest",
            "https://[::127.0.0.1]/latest",
            "https://[2002:7f00:0001::]/latest",
            "https://[2001::1]/latest",
            "https://evil%2elocal/latest",
            "https://[fe80::1]/secret",
            "https://[fd00:ec2::254]/latest",
            "https://100.64.0.1/admin",
            "https://0.0.0.0/meta",
            "https://metadata.google.internal./computeMetadata",
            "https://api.example.com./v1",
            "https://user:pass@api.openai.com/v1",
            "https://@api.openai.com/v1",
            "file:///C:/Windows/System32/calc.exe",
        ] {
            assert!(
                validate_safe_url_str(bad, true).is_err(),
                "expected rejection for {bad}"
            );
        }
    }

    #[test]
    fn validates_local_and_unc_file_paths_safely() {
        assert!(validate_local_or_unc_file_path(r"C:\docs\hop_dong.pdf", &["pdf"]).is_ok());
        assert!(validate_local_or_unc_file_path("samples/test.PDF", &["pdf"]).is_ok());
        assert!(
            validate_local_or_unc_file_path(r"\\fileserver\shared\KeHoach.pdf", &["pdf"]).is_ok()
        );
        assert!(validate_local_or_unc_file_path("//192.168.1.50/scans/01.png", &["png"]).is_ok());
        assert!(
            validate_local_or_unc_file_path(r"\\nas-01.corp.local\docs\report.pdf", &["pdf"])
                .is_ok()
        );

        for bad in [
            "",
            "   ",
            "C:\\docs\\bad\0.pdf",
            "file:///C:/docs/a.pdf",
            "https://example.com/a.pdf",
            r"\\.\PhysicalDrive0\a.pdf",
            r"\/.\PhysicalDrive0\a.pdf",
            r"\\?\C:\docs\a.pdf",
            r"\\server\IPC$\a.pdf",
            r"/\server\IPC$\a.pdf",
            r"\\server\pipe\a.pdf",
            r"\\169.254.169.254\share\a.pdf",
            r"\/169.254.169.254\share\a.pdf",
            r"\\169.254.169.254.\share\a.pdf",
            r"\\metadata.google.internal\share\a.pdf",
            r"\\metadata.google.internal.\share\a.pdf",
            r"\\server\share\..\..\secret.pdf",
            r"\\server\share\.. \secret.pdf",
            r"\\server\share\. \secret.pdf",
            r"\\server\.. \secret.pdf",
            r"\\server\share",
            "1:ads.pdf",
            ".:evil.pdf",
            r"C:\docs\evil.exe",
            r"C:\docs\..\secret.pdf",
            r"C:\docs\.. \secret.pdf",
            "C:..\\secret.pdf",
            "samples/../secret.pdf",
            "../secret.pdf",
        ] {
            assert!(
                validate_local_or_unc_file_path(bad, &["pdf"]).is_err(),
                "expected rejection for {bad}"
            );
        }
        assert!(validate_local_or_unc_file_path(r"\\server\share\doc.pdf", &["pdf"]).is_ok());
        assert!(validate_local_or_unc_file_path(r"\\server\share\.", &[]).is_err());
    }
}

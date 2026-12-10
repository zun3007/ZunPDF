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

/// Strictly validate an outbound `HTTPS` (or optional exact-loopback `HTTP`) URL string.
///
/// Returns `(trimmed_url, normalized_host, port, is_loopback)`.
pub fn validate_safe_url_str(
    raw_url: &str,
    allow_loopback_http: bool,
) -> ZunResult<(String, String, u16, bool)> {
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
        // Also validate raw authority port syntax cleanly before WHATWG normalization.
        let _ = split_authority_host_port(raw_authority, 443)?;
    }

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
    if raw_host.contains('%') {
        return Err(ZunError::InvalidArgument(
            "URL chứa ký tự mã hóa phần trăm không hợp lệ trong tên máy chủ".into(),
        ));
    }
    if raw_host.ends_with('.') {
        return Err(ZunError::InvalidArgument(
            "Không chấp nhận dấu chấm ở cuối tên máy chủ".into(),
        ));
    }
    let host = strip_ipv6_brackets(raw_host).to_ascii_lowercase();
    if host.is_empty() {
        return Err(ZunError::InvalidArgument("URL thiếu tên máy chủ".into()));
    }
    let port = parsed
        .port_or_known_default()
        .ok_or_else(|| ZunError::InvalidArgument("Cổng URL không hợp lệ".into()))?;
    let is_loopback =
        is_exact_loopback_name(&host) || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());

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
    if is_forbidden_metadata_host(&host) {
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

    Ok((parsed.into(), host, port, is_loopback))
}

/// Resolve `host:port` via system DNS and verify ALL returned IPs are safe (non-private/metadata).
pub fn resolve_verified_socket_addrs(
    host: &str,
    port: u16,
    is_loopback: bool,
) -> ZunResult<Vec<std::net::SocketAddr>> {
    use std::net::ToSocketAddrs as _;

    if is_loopback || host.parse::<IpAddr>().is_ok() {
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
}

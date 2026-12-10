//! Strict `OpenAPI` 3.x HTTP/SSE connector with SSRF & URL scheme guardrails.

use std::time::Duration;

use reqwest::Url;
use serde_json::{Value, json};
use zunpdf_core::{
    AiChatRequest, AiProviderConfig, ZunError, ZunResult, resolve_verified_socket_addrs,
    validate_safe_url_str,
};

/// Maximum HTTP response body size accepted from AI providers (16 MiB).
pub(crate) const MAX_AI_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

/// Read a `reqwest::Response` body up to `max_bytes`, checking `Content-Length` and streaming chunks.
pub(crate) async fn read_bounded_response_bytes(
    mut resp: reqwest::Response,
    max_bytes: usize,
) -> ZunResult<Vec<u8>> {
    if let Some(len) = resp.content_length()
        && len > u64::try_from(max_bytes).unwrap_or(u64::MAX)
    {
        return Err(ZunError::InvalidArgument(format!(
            "Phản hồi AI vượt quá giới hạn ({max_bytes} bytes)"
        )));
    }
    let cap = resp
        .content_length()
        .and_then(|l| usize::try_from(l).ok())
        .map_or(0, |l| l.min(max_bytes));
    let mut buf = Vec::with_capacity(cap);
    while let Some(chunk) = resp.chunk().await.map_err(|e| {
        ZunError::InvalidArgument(format!("Đọc phản hồi AI thất bại: {}", e.without_url()))
    })? {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(ZunError::InvalidArgument(format!(
                "Phản hồi AI vượt quá giới hạn ({max_bytes} bytes)"
            )));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

/// Parsed endpoint specification extracted from an `OpenAPI` 3.x JSON document.
#[derive(Debug, Clone)]
pub struct OpenApiEndpointSpec {
    pub endpoint_url: String,
    pub bearer_header: String,
}

/// Validate that a custom AI endpoint uses `HTTPS` (or loopback `HTTP` for local Ollama/LM Studio)
/// and blocks link-local/IPv6/CGNAT/metadata SSRF addresses.
pub fn validate_endpoint_url(raw_url: &str) -> ZunResult<Url> {
    let (norm_str, _, _, _) = validate_safe_url_str(raw_url, true)?;
    Url::parse(&norm_str)
        .map_err(|e| ZunError::InvalidArgument(format!("URL AI không hợp lệ: {e}")))
}

/// Build an outbound HTTP client pinned to verified DNS IPs with redirects disabled and explicit timeouts.
pub(crate) async fn build_safe_http_client(
    raw_url: &str,
    user_agent: &str,
    timeout_secs: u64,
) -> ZunResult<(Url, reqwest::Client)> {
    let (norm_str, host, port, is_loopback) = validate_safe_url_str(raw_url, true)?;
    let url = Url::parse(&norm_str)
        .map_err(|e| ZunError::InvalidArgument(format!("URL AI không hợp lệ: {e}")))?;
    let mut builder = reqwest::Client::builder()
        .user_agent(user_agent)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(timeout_secs));
    let host_owned = host.clone();
    let addrs = tokio::task::spawn_blocking(move || {
        resolve_verified_socket_addrs(&host_owned, port, is_loopback)
    })
    .await
    .map_err(|e| ZunError::InvalidArgument(format!("DNS verification task failed: {e}")))??;
    if !addrs.is_empty() {
        builder = builder.resolve_to_addrs(&host, &addrs);
    }
    let client = builder
        .build()
        .map_err(|e| ZunError::InvalidArgument(format!("HTTP client error: {e}")))?;
    Ok((url, client))
}

/// Parse an `OpenAPI` 3.x JSON specification to discover the server base URL and first `POST` path.
pub fn parse_openapi_spec(spec_json: &str) -> ZunResult<OpenApiEndpointSpec> {
    let val: Value = serde_json::from_str(spec_json)
        .map_err(|e| ZunError::InvalidArgument(format!("Đặc tả OpenAPI JSON không hợp lệ: {e}")))?;

    let server_url = val
        .get("servers")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|s| s.get("url"))
        .and_then(Value::as_str)
        .ok_or_else(|| ZunError::InvalidArgument("OpenAPI thiếu trường servers[0].url".into()))?;

    let mut chosen_path = None;
    if let Some(paths) = val.get("paths").and_then(Value::as_object) {
        for (path, item) in paths {
            if item.get("post").is_some() {
                chosen_path = Some(path.as_str());
                if path.contains("chat") || path.contains("completion") || path.contains("message")
                {
                    break;
                }
            }
        }
    }
    let path = chosen_path
        .ok_or_else(|| ZunError::InvalidArgument("OpenAPI không có endpoint POST".into()))?;
    let full = format!(
        "{}/{}",
        server_url.trim_end_matches('/'),
        path.trim_start_matches('/')
    );
    let validated = validate_endpoint_url(&full)?;

    Ok(OpenApiEndpointSpec {
        endpoint_url: validated.to_string(),
        bearer_header: "Authorization".to_string(),
    })
}

/// Extract generated delta/text content from a single `SSE` `data:` JSON event line.
#[must_use]
pub fn parse_sse_delta_line(line: &str) -> Option<String> {
    let payload = line.trim().strip_prefix("data:")?.trim();
    if payload.is_empty() || payload == "[DONE]" {
        return None;
    }
    let v: Value = serde_json::from_str(payload).ok()?;
    if let Some(delta) = v
        .pointer("/choices/0/delta/content")
        .and_then(Value::as_str)
    {
        return Some(delta.to_string());
    }
    if let Some(full) = v
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
    {
        return Some(full.to_string());
    }
    if let Some(anth) = v.pointer("/delta/text").and_then(Value::as_str) {
        return Some(anth.to_string());
    }
    if let Some(gem) = v
        .pointer("/candidates/0/content/parts/0/text")
        .and_then(Value::as_str)
    {
        return Some(gem.to_string());
    }
    None
}

fn extract_json_reply(body: &Value) -> Option<String> {
    body.pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .or_else(|| body.pointer("/content/0/text").and_then(Value::as_str))
        .or_else(|| {
            body.pointer("/candidates/0/content/parts/0/text")
                .and_then(Value::as_str)
        })
        .or_else(|| body.get("output_text").and_then(Value::as_str))
        .or_else(|| body.get("text").and_then(Value::as_str))
        .map(str::to_string)
}

/// Execute a chat request against a user-configured Custom `OpenAPI` 3.x HTTP/SSE endpoint.
pub async fn execute_custom_openapi_chat(
    config: &AiProviderConfig,
    req: &AiChatRequest,
    effective_context: &str,
) -> ZunResult<String> {
    let endpoint_url = if let Some(spec) = config
        .openapi_spec_json
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        parse_openapi_spec(spec)?.endpoint_url
    } else if let Some(base) = config.base_url.as_deref().filter(|s| !s.trim().is_empty()) {
        validate_endpoint_url(base)?.to_string()
    } else {
        return Err(ZunError::InvalidArgument(
            "Thiếu đường dẫn máy chủ hoặc đặc tả OpenAPI 3.x".into(),
        ));
    };

    let mut messages = Vec::new();
    if !req.system_prompt.trim().is_empty() {
        messages.push(json!({ "role": "system", "content": req.system_prompt }));
    }
    let combined_user = if effective_context.trim().is_empty() {
        req.user_prompt.clone()
    } else {
        format!(
            "Nội dung tài liệu:\n{effective_context}\n\nYêu cầu:\n{}",
            req.user_prompt
        )
    };
    messages.push(json!({ "role": "user", "content": combined_user }));

    let payload = json!({
        "model": config.model.trim(),
        "messages": messages,
        "temperature": req.temperature.unwrap_or(0.2),
        "stream": false
    });

    let (_verified_url, client) =
        build_safe_http_client(&endpoint_url, "ZunPDF-AI/0.3", 90).await?;
    let mut builder = client.post(&endpoint_url).json(&payload);
    if !config.api_key.trim().is_empty() {
        builder = builder.bearer_auth(config.api_key.trim());
    }
    let resp = builder
        .send()
        .await
        .map_err(|e| {
            ZunError::InvalidArgument(format!("Kết nối AI thất bại: {}", e.without_url()))
        })?
        .error_for_status()
        .map_err(|e| {
            ZunError::InvalidArgument(format!("Máy chủ AI trả lỗi: {}", e.without_url()))
        })?;

    let raw_bytes = read_bounded_response_bytes(resp, MAX_AI_RESPONSE_BYTES).await?;
    let raw_text = String::from_utf8(raw_bytes).map_err(|e| {
        ZunError::InvalidArgument(format!("Phản hồi AI không phải UTF-8 hợp lệ: {e}"))
    })?;

    if raw_text.contains("\ndata:") || raw_text.starts_with("data:") {
        let mut assembled = String::new();
        for line in raw_text.lines() {
            if let Some(chunk) = parse_sse_delta_line(line) {
                assembled.push_str(&chunk);
            }
        }
        if !assembled.is_empty() {
            return Ok(assembled);
        }
    }

    let json_val: Value = serde_json::from_str(&raw_text)
        .map_err(|e| ZunError::InvalidArgument(format!("Phản hồi JSON AI không hợp lệ: {e}")))?;
    extract_json_reply(&json_val).ok_or_else(|| {
        ZunError::InvalidArgument("Không tìm thấy văn bản phản hồi từ OpenAPI".into())
    })
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;

    use super::*;

    fn serve_single_http_response(status_and_headers: &str, body: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let head = status_and_headers.to_string();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut req_buf = [0u8; 512];
                let _ = stream.read(&mut req_buf);
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
                let _ = stream.flush();
            }
        });
        format!("http://{addr}/")
    }

    #[test]
    fn bounded_response_reader_accepts_small_and_rejects_oversized_bodies() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio rt");
        rt.block_on(async {
            let client = reqwest::Client::new();

            let ok_url = serve_single_http_response(
                "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\n",
                b"hello".to_vec(),
            );
            let ok_resp = client.get(ok_url).send().await.expect("send ok");
            let bytes = read_bounded_response_bytes(ok_resp, 16)
                .await
                .expect("within limit");
            assert_eq!(bytes, b"hello");

            let big_header_url = serve_single_http_response(
                "HTTP/1.1 200 OK\r\nContent-Length: 64\r\nConnection: close\r\n\r\n",
                vec![b'x'; 64],
            );
            let big_hdr_resp = client
                .get(big_header_url)
                .send()
                .await
                .expect("send big hdr");
            assert!(read_bounded_response_bytes(big_hdr_resp, 16).await.is_err());

            let big_stream_url = serve_single_http_response(
                "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n",
                vec![b'y'; 32],
            );
            let big_stream_resp = client
                .get(big_stream_url)
                .send()
                .await
                .expect("send big stream");
            assert!(
                read_bounded_response_bytes(big_stream_resp, 16)
                    .await
                    .is_err()
            );
        });
    }
}

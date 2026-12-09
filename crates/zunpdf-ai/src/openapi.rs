//! Strict `OpenAPI` 3.x HTTP/SSE connector with SSRF & URL scheme guardrails.

use std::time::Duration;

use reqwest::Url;
use serde_json::{Value, json};
use zunpdf_core::{
    AiChatRequest, AiProviderConfig, ZunError, ZunResult, resolve_verified_socket_addr,
    validate_safe_url_str,
};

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
pub(crate) fn build_safe_http_client(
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
    if let Some(addr) = resolve_verified_socket_addr(&host, port, is_loopback)? {
        builder = builder.resolve(&host, addr);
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

    let (_verified_url, client) = build_safe_http_client(&endpoint_url, "ZunPDF-AI/0.3", 90)?;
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

    let raw_text = resp.text().await.map_err(|e| {
        ZunError::InvalidArgument(format!("Đọc phản hồi AI thất bại: {}", e.without_url()))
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

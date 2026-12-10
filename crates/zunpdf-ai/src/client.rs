//! Opt-in multi-provider AI client (`genai` + live `/models` discovery + PII gate).

use std::time::Instant;

use genai::adapter::AdapterKind;
use genai::chat::{ChatMessage, ChatOptions, ChatRequest};
use genai::resolver::{AuthData, Endpoint};
use genai::{Client, ModelIden, ServiceTarget};
use serde_json::Value;
use zunpdf_core::{
    AiChatRequest, AiChatResponse, AiProviderConfig, AiProviderKind, ZunError, ZunResult,
};

use crate::openapi::{
    MAX_AI_RESPONSE_BYTES, build_safe_http_client, execute_custom_openapi_chat,
    read_bounded_response_bytes,
};
use crate::pii::mask_vietnamese_pii;

fn sanitize_error_urls(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(pos) = rest.find("http://").or_else(|| rest.find("https://")) {
        out.push_str(&rest[..pos]);
        let url_tail = &rest[pos..];
        let end = url_tail
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ')' | ']' | '>'))
            .unwrap_or(url_tail.len());
        let url_slice = &url_tail[..end];
        if let Some(q) = url_slice.find('?') {
            out.push_str(&url_slice[..q]);
            out.push_str("?[redacted]");
        } else {
            out.push_str(url_slice);
        }
        rest = &url_tail[end..];
    }
    out.push_str(rest);
    out
}

fn default_base_url(kind: AiProviderKind) -> Option<&'static str> {
    match kind {
        AiProviderKind::OpenAi => Some("https://api.openai.com/v1"),
        AiProviderKind::Anthropic => Some("https://api.anthropic.com/v1"),
        AiProviderKind::Gemini => Some("https://generativelanguage.googleapis.com/v1beta"),
        AiProviderKind::DeepSeek => Some("https://api.deepseek.com/v1"),
        AiProviderKind::Groq => Some("https://api.groq.com/openai/v1"),
        AiProviderKind::Ollama => Some("http://127.0.0.1:11434/v1"),
        AiProviderKind::OpenRouter => Some("https://openrouter.ai/api/v1"),
        AiProviderKind::CustomOpenApi => None,
    }
}

fn map_adapter_kind(kind: AiProviderKind) -> AdapterKind {
    match kind {
        AiProviderKind::Anthropic => AdapterKind::Anthropic,
        AiProviderKind::Gemini => AdapterKind::Gemini,
        AiProviderKind::DeepSeek => AdapterKind::DeepSeek,
        AiProviderKind::Groq => AdapterKind::Groq,
        AiProviderKind::Ollama => AdapterKind::Ollama,
        AiProviderKind::OpenAi | AiProviderKind::OpenRouter | AiProviderKind::CustomOpenApi => {
            AdapterKind::OpenAI
        }
    }
}

/// Query live available models from the selected provider endpoint (zero hardcoded model IDs).
pub async fn list_provider_models(config: &AiProviderConfig) -> ZunResult<Vec<String>> {
    let raw_base = config
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| default_base_url(config.provider))
        .ok_or_else(|| ZunError::InvalidArgument("Thiếu địa chỉ máy chủ AI".into()))?;
    let (validated_base, client) = build_safe_http_client(raw_base, "ZunPDF-AI/0.3", 30).await?;
    let base_clean = validated_base.as_str().trim_end_matches('/');

    let mut req = match config.provider {
        AiProviderKind::Gemini => client
            .get(format!("{base_clean}/models"))
            .header("x-goog-api-key", config.api_key.trim()),
        AiProviderKind::Ollama => {
            let root = base_clean.trim_end_matches("/v1");
            client.get(format!("{root}/api/tags"))
        }
        AiProviderKind::Anthropic => client
            .get(format!("{base_clean}/models"))
            .header("x-api-key", config.api_key.trim())
            .header("anthropic-version", "2023-06-01"),
        _ => {
            let b = client.get(format!("{base_clean}/models"));
            if config.api_key.trim().is_empty() {
                b
            } else {
                b.bearer_auth(config.api_key.trim())
            }
        }
    };
    let _ = &mut req;

    let resp = req
        .send()
        .await
        .map_err(|e| {
            ZunError::InvalidArgument(format!(
                "Không tải được danh sách model: {}",
                e.without_url()
            ))
        })?
        .error_for_status()
        .map_err(|e| {
            ZunError::InvalidArgument(format!("Lỗi xác thực hoặc endpoint: {}", e.without_url()))
        })?;
    let body_bytes = read_bounded_response_bytes(resp, MAX_AI_RESPONSE_BYTES).await?;
    let body: Value = serde_json::from_slice(&body_bytes)
        .map_err(|e| ZunError::InvalidArgument(format!("JSON danh sách model lỗi: {e}")))?;

    let mut models = Vec::new();
    for arr_ptr in ["/data", "/models"] {
        if let Some(arr) = body.pointer(arr_ptr).and_then(Value::as_array) {
            for item in arr {
                if let Some(id) = item
                    .get("id")
                    .or_else(|| item.get("name"))
                    .and_then(Value::as_str)
                {
                    let clean = id.strip_prefix("models/").unwrap_or(id).to_string();
                    if !models.contains(&clean) {
                        models.push(clean);
                    }
                }
            }
        }
    }
    models.sort();
    Ok(models)
}

fn prepare_masked_inputs(req: &AiChatRequest) -> (String, String, String, usize) {
    if !req.mask_pii {
        return (
            req.document_context.clone(),
            req.user_prompt.clone(),
            req.system_prompt.clone(),
            0,
        );
    }
    let preview_ctx = mask_vietnamese_pii(&req.document_context, &req.custom_redact_terms);
    let preview_prompt = mask_vietnamese_pii(&req.user_prompt, &req.custom_redact_terms);
    let preview_sys = mask_vietnamese_pii(&req.system_prompt, &req.custom_redact_terms);
    (
        preview_ctx.masked_text,
        preview_prompt.masked_text,
        preview_sys.masked_text,
        preview_ctx.total_redactions
            + preview_prompt.total_redactions
            + preview_sys.total_redactions,
    )
}

fn extract_bounded_genai_reply(res: &genai::chat::ChatResponse) -> ZunResult<String> {
    let total_text_bytes: usize = res
        .content
        .texts()
        .into_iter()
        .fold(0usize, |acc, seg| acc.saturating_add(seg.len()));
    let reasoning_bytes = res.reasoning_content.as_deref().map_or(0, str::len);
    if total_text_bytes.saturating_add(reasoning_bytes) > MAX_AI_RESPONSE_BYTES {
        return Err(ZunError::InvalidArgument(format!(
            "Phản hồi AI vượt quá giới hạn ({MAX_AI_RESPONSE_BYTES} bytes)"
        )));
    }
    let reply_text = res.first_text().ok_or_else(|| {
        ZunError::InvalidArgument("Mô hình AI không trả về nội dung văn bản".into())
    })?;
    if reply_text.len() > MAX_AI_RESPONSE_BYTES {
        return Err(ZunError::InvalidArgument(format!(
            "Phản hồi AI vượt quá giới hạn ({MAX_AI_RESPONSE_BYTES} bytes)"
        )));
    }
    Ok(reply_text.to_string())
}

/// Execute an opt-in AI request across built-in providers (`genai`) or Custom `OpenAPI` 3.x.
pub async fn execute_ai_chat(
    config: &AiProviderConfig,
    req: &AiChatRequest,
) -> ZunResult<AiChatResponse> {
    if config.model.trim().is_empty() && config.provider != AiProviderKind::CustomOpenApi {
        return Err(ZunError::InvalidArgument(
            "Vui lòng nhập hoặc tải tên mô hình AI trước khi gửi".into(),
        ));
    }
    let started = Instant::now();
    let (effective_context, effective_prompt, effective_system, pii_count) =
        prepare_masked_inputs(req);

    if config.provider == AiProviderKind::CustomOpenApi {
        let mut safe_req = req.clone();
        safe_req.user_prompt = effective_prompt;
        safe_req.system_prompt = effective_system;
        let reply = execute_custom_openapi_chat(config, &safe_req, &effective_context).await?;
        return Ok(AiChatResponse {
            reply_text: reply,
            model_used: config.model.clone(),
            pii_redactions_applied: pii_count,
            latency_ms: started.elapsed().as_millis() as u64,
        });
    }

    let raw_target_base = config
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| default_base_url(config.provider))
        .ok_or_else(|| ZunError::InvalidArgument("Thiếu địa chỉ máy chủ AI".into()))?;
    let (validated_url, safe_http) =
        build_safe_http_client(raw_target_base, "ZunPDF-AI/0.3", 120).await?;
    let custom_base = config
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|_| {
            let s = validated_url.to_string();
            if s.ends_with('/') { s } else { format!("{s}/") }
        });
    let adapter = map_adapter_kind(config.provider);
    let api_key = config.api_key.trim().to_string();
    let model_name = config.model.trim().to_string();
    let openrouter_url = (config.provider == AiProviderKind::OpenRouter)
        .then(|| "https://openrouter.ai/api/v1/".to_string());

    let client = Client::builder()
        .with_reqwest(safe_http)
        .with_service_target_resolver_fn(move |mut target: ServiceTarget| {
            target.model = ModelIden::new(adapter, model_name.as_str());
            if !api_key.is_empty() {
                target.auth = AuthData::from_single(api_key.clone());
            }
            if let Some(url) = custom_base.as_ref().or(openrouter_url.as_ref()) {
                target.endpoint = Endpoint::from_owned(url.clone());
            }
            Ok(target)
        })
        .build()
        .map_err(|e| {
            ZunError::InvalidArgument(format!(
                "AI client init failed: {}",
                sanitize_error_urls(&e.to_string())
            ))
        })?;

    let combined_user = if effective_context.trim().is_empty() {
        effective_prompt
    } else {
        format!(
            "Nội dung tài liệu (đã qua duyệt bảo mật):\n{effective_context}\n\nCâu hỏi / Yêu cầu:\n{effective_prompt}",
        )
    };
    if combined_user.len().saturating_add(effective_system.len()) > MAX_AI_RESPONSE_BYTES {
        return Err(ZunError::InvalidArgument(format!(
            "Ngữ cảnh gửi AI vượt quá giới hạn ({MAX_AI_RESPONSE_BYTES} bytes)"
        )));
    }
    let mut chat_req = ChatRequest::new(vec![ChatMessage::user(combined_user)]);
    if !effective_system.trim().is_empty() {
        chat_req = chat_req.with_system(effective_system);
    }
    let chat_opts = req
        .temperature
        .map(|t| ChatOptions::default().with_temperature(f64::from(t)));

    let res = client
        .exec_chat(config.model.trim(), chat_req, chat_opts.as_ref())
        .await
        .map_err(|e| {
            ZunError::InvalidArgument(format!(
                "Yêu cầu AI thất bại: {}",
                sanitize_error_urls(&e.to_string())
            ))
        })?;

    let reply_text = extract_bounded_genai_reply(&res)?;

    Ok(AiChatResponse {
        reply_text,
        model_used: config.model.clone(),
        pii_redactions_applied: pii_count,
        latency_ms: started.elapsed().as_millis() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use genai::chat::{ChatResponse, MessageContent, Usage};

    fn make_response(text: String) -> ChatResponse {
        let model_iden = ModelIden::new(AdapterKind::OpenAI, "gpt-test");
        ChatResponse {
            content: MessageContent::from_text(text),
            reasoning_content: None,
            model_iden: model_iden.clone(),
            provider_model_iden: model_iden,
            stop_reason: None,
            usage: Usage::default(),
            captured_raw_body: None,
            response_id: None,
        }
    }

    #[test]
    fn extract_bounded_genai_reply_accepts_normal_and_rejects_oversized() {
        let ok_resp = make_response("Xin chào".to_string());
        assert_eq!(extract_bounded_genai_reply(&ok_resp).unwrap(), "Xin chào");

        let huge_resp = make_response("a".repeat(MAX_AI_RESPONSE_BYTES + 1));
        assert!(extract_bounded_genai_reply(&huge_resp).is_err());
    }
}

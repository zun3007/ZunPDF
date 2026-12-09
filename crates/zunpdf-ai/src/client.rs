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

use crate::openapi::{build_safe_http_client, execute_custom_openapi_chat};
use crate::pii::mask_vietnamese_pii;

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
    let (validated_base, client) = build_safe_http_client(raw_base, "ZunPDF-AI/0.3", 30)?;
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

    let body: Value = req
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
        })?
        .json()
        .await
        .map_err(|e| {
            ZunError::InvalidArgument(format!("JSON danh sách model lỗi: {}", e.without_url()))
        })?;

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
    let (effective_context, effective_prompt, pii_count) = if req.mask_pii {
        let preview_ctx = mask_vietnamese_pii(&req.document_context, &req.custom_redact_terms);
        let preview_prompt = mask_vietnamese_pii(&req.user_prompt, &req.custom_redact_terms);
        (
            preview_ctx.masked_text,
            preview_prompt.masked_text,
            preview_ctx.total_redactions + preview_prompt.total_redactions,
        )
    } else {
        (req.document_context.clone(), req.user_prompt.clone(), 0)
    };

    if config.provider == AiProviderKind::CustomOpenApi {
        let mut safe_req = req.clone();
        safe_req.user_prompt = effective_prompt;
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
    let (validated_url, safe_http) = build_safe_http_client(raw_target_base, "ZunPDF-AI/0.3", 120)?;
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
        .map_err(|e| ZunError::InvalidArgument(format!("AI client init failed: {e}")))?;

    let combined_user = if effective_context.trim().is_empty() {
        effective_prompt
    } else {
        format!(
            "Nội dung tài liệu (đã qua duyệt bảo mật):\n{effective_context}\n\nCâu hỏi / Yêu cầu:\n{effective_prompt}",
        )
    };
    let mut chat_req = ChatRequest::new(vec![ChatMessage::user(combined_user)]);
    if !req.system_prompt.trim().is_empty() {
        chat_req = chat_req.with_system(req.system_prompt.clone());
    }
    let chat_opts = req
        .temperature
        .map(|t| ChatOptions::default().with_temperature(f64::from(t)));

    let res = client
        .exec_chat(config.model.trim(), chat_req, chat_opts.as_ref())
        .await
        .map_err(|e| ZunError::InvalidArgument(format!("Yêu cầu AI thất bại: {e}")))?;

    let reply_text = res
        .first_text()
        .ok_or_else(|| {
            ZunError::InvalidArgument("Mô hình AI không trả về nội dung văn bản".into())
        })?
        .to_string();

    Ok(AiChatResponse {
        reply_text,
        model_used: config.model.clone(),
        pii_redactions_applied: pii_count,
        latency_ms: started.elapsed().as_millis() as u64,
    })
}

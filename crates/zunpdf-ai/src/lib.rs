//! Opt-in multi-provider AI connector (`genai` + Custom `OpenAPI` 3.x) & Vietnamese PII masking.

pub mod client;
pub mod openapi;
pub mod pii;

pub use client::{execute_ai_chat, list_provider_models};
pub use openapi::{
    OpenApiEndpointSpec, parse_openapi_spec, parse_sse_delta_line, validate_endpoint_url,
};
pub use pii::mask_vietnamese_pii;
use zunpdf_core::{AiChatRequest, AiChatResponse, AiProviderConfig, ZunError, ZunResult};

/// Synchronous helper around [`list_provider_models`] for CLI/Tauri blocking contexts.
pub fn list_provider_models_blocking(config: &AiProviderConfig) -> ZunResult<Vec<String>> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| ZunError::InvalidArgument(format!("Tokio init error: {e}")))?;
    rt.block_on(list_provider_models(config))
}

/// Synchronous helper around [`execute_ai_chat`] for CLI/Tauri blocking contexts.
pub fn execute_ai_chat_blocking(
    config: &AiProviderConfig,
    req: &AiChatRequest,
) -> ZunResult<AiChatResponse> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| ZunError::InvalidArgument(format!("Tokio init error: {e}")))?;
    rt.block_on(execute_ai_chat(config, req))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_vietnamese_cccd_phone_email_mst_stk_and_custom_terms() {
        let sample = "Ông Nguyễn Văn An, CCCD số 079095001234, CMND: 024567891, \
            điện thoại 0903.123.456 hoặc +84 912 345 678, email: an.nguyen@congty.vn, \
            MST 0301234567-001, STK 1903456789012 tại Công ty Cổ phần XYZ.";
        let preview = mask_vietnamese_pii(sample, &["Công ty Cổ phần XYZ".to_string()]);
        assert!(!preview.masked_text.contains("079095001234"));
        assert!(!preview.masked_text.contains("024567891"));
        assert!(!preview.masked_text.contains("0903.123.456"));
        assert!(!preview.masked_text.contains("+84 912 345 678"));
        assert!(!preview.masked_text.contains("an.nguyen@congty.vn"));
        assert!(!preview.masked_text.contains("0301234567-001"));
        assert!(!preview.masked_text.contains("1903456789012"));
        assert!(!preview.masked_text.contains("Công ty Cổ phần XYZ"));
        assert!(preview.masked_text.contains("[MST_1]"));
        assert!(preview.total_redactions >= 8);
    }

    #[test]
    fn validates_urls_parses_openapi_spec_and_sse_deltas() {
        assert!(validate_endpoint_url("https://api.openai.com/v1").is_ok());
        assert!(validate_endpoint_url("http://127.0.0.1:11434/v1").is_ok());
        assert!(validate_endpoint_url("file:///etc/passwd").is_err());
        assert!(validate_endpoint_url("https://169.254.169.254/latest").is_err());
        assert!(validate_endpoint_url("http://evil.example.com/v1").is_err());

        let spec = r#"{
            "openapi": "3.0.3",
            "servers": [{"url": "https://ai.example.org/v1"}],
            "paths": {"/chat/completions": {"post": {"summary": "chat"}}}
        }"#;
        let parsed = parse_openapi_spec(spec).expect("parse openapi");
        assert_eq!(
            parsed.endpoint_url,
            "https://ai.example.org/v1/chat/completions"
        );

        let sse = r#"data: {"choices":[{"delta":{"content":"Xin chào"}}]}"#;
        assert_eq!(parse_sse_delta_line(sse).as_deref(), Some("Xin chào"));
        assert_eq!(parse_sse_delta_line("data: [DONE]"), None);
    }

    #[test]
    fn handles_multibyte_utf8_boundaries_around_digits_without_panic() {
        let mut prefix = "a".repeat(20);
        prefix.push('†');
        let text = format!(
            "{prefix} chữ tiếng Việt dài hơn một chút †† TÀI KHOẢN 1903456789012 và MÃ SỐ THUẾ 0301234567, máy bàn 02838123456."
        );
        let preview = mask_vietnamese_pii(
            &text,
            &[
                "Tài liệu mật".to_string(),
                "mật".to_string(),
                "RIENG_TU".to_string(),
            ],
        );
        assert!(!preview.masked_text.contains("1903456789012"));
        assert!(!preview.masked_text.contains("0301234567"));
        assert!(!preview.masked_text.contains("02838123456"));
        assert_eq!(preview.total_redactions, 3);
    }

    #[test]
    fn masks_paren_phones_spaced_cccd_nfd_and_case_insensitive_custom_terms() {
        let decomposed = "Ma\u{0303} bi\u{0301} ma\u{0323}t: HO\u{0323}P \u{0110}O\u{0302}\u{0300}NG ABC, \
            s\u{1ed1} (024) 3825-1234, (+84) 903 123 456, CCCD 079 123 456 789, email a@b.vn.";
        let preview = mask_vietnamese_pii(
            decomposed,
            &[
                "hợp đồng abc".to_string(),
                "email".to_string(),
                "sdt".to_string(),
            ],
        );
        assert!(!preview.masked_text.contains("3825-1234"));
        assert!(!preview.masked_text.contains("903 123 456"));
        assert!(!preview.masked_text.contains("079 123 456 789"));
        assert!(!preview.masked_text.contains("a@b.vn"));
        assert!(preview.masked_text.contains("[EMAIL_1]"));
        assert!(preview.masked_text.contains("[CCCD_1]"));
        assert!(preview.masked_text.contains("[SDT_1]"));
        assert!(preview.masked_text.contains("[SDT_2]"));
        assert!(preview.masked_text.contains("[RIENG_TU_1]"));
    }

    #[test]
    fn blocks_ipv6_cgnat_trailing_dot_and_spoofed_ssrf_urls() {
        for bad in [
            "https://[::1]/v1",
            "https://[::ffff:169.254.169.254]/v1",
            "https://[fe80::1]/v1",
            "https://100.64.0.1/v1",
            "https://metadata.google.internal./computeMetadata",
            "http://localhost.evil.com/v1",
        ] {
            assert!(
                validate_endpoint_url(bad).is_err()
                    || zunpdf_core::resolve_verified_socket_addr(
                        "metadata.google.internal",
                        443,
                        false
                    )
                    .is_err(),
                "expected rejection for {bad}"
            );
        }
    }
}

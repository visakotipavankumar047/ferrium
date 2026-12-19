use ferrum_types::FerrumError;
use reqwest::StatusCode;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

pub fn map_http_status(status: StatusCode, body: &str, retry_after_secs: Option<u64>) -> FerrumError {
    let sanitized = sanitize_error_body(body);
    match status {
        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => {
            FerrumError::ProviderInvalidResponse(format!("HTTP {}: {sanitized}", status.as_u16()))
        }
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => FerrumError::ProviderAuth(format!(
            "HTTP {} (check OPENAI_API_KEY and model access): {sanitized}",
            status.as_u16()
        )),
        StatusCode::TOO_MANY_REQUESTS => {
            if sanitized.to_ascii_lowercase().contains("insufficient_quota") {
                FerrumError::ProviderAuth(format!("OpenAI quota exceeded: {sanitized}"))
            } else {
                let wait = retry_after_secs.unwrap_or(1);
                FerrumError::ProviderRateLimited(format!("rate limited (retry after {wait}s)"))
            }
        }
        _ if status.is_server_error() || status == StatusCode::REQUEST_TIMEOUT => {
            FerrumError::ProviderUnavailable(format!("HTTP {}: {sanitized}", status.as_u16()))
        }
        _ => FerrumError::ProviderInvalidResponse(format!("HTTP {}: {sanitized}", status.as_u16())),
    }
}

fn sanitize_error_body(body: &str) -> String {
    let trimmed = body.trim();
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed)
        && let Some(msg) = v.get("error").and_then(|e| e.get("message")).and_then(|m| m.as_str())
    {
        return msg.chars().take(240).collect();
    }
    trimmed.chars().take(240).collect()
}

pub async fn backoff_sleep(
    attempt: u32,
    retry_after_secs: Option<u64>,
    cancel: &CancellationToken,
) -> Result<(), FerrumError> {
    let base_ms = if let Some(ra) = retry_after_secs {
        ra.min(8) * 1000
    } else {
        (500u64 << attempt.min(4)).min(8000)
    };
    tokio::select! {
        _ = cancel.cancelled() => Err(FerrumError::Cancelled),
        _ = tokio::time::sleep(Duration::from_millis(base_ms)) => Ok(()),
    }
}

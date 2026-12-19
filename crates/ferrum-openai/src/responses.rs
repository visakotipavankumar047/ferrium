use crate::client::{GenerationRequest, GenerationResponse};
use crate::retry::{backoff_sleep, map_http_status};
use crate::sse::{SseEvent, SseFramer};
use ferrum_types::{FerrumError, UsageMetrics};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

#[derive(Serialize)]
struct ResponsesApiBody<'a> {
    model: &'a str,
    instructions: &'a str,
    input: &'a str,
    max_output_tokens: u32,
    stream: bool,
    store: bool,
}

#[derive(Deserialize)]
struct ResponsesApiOutput {
    status: Option<String>,
    output: Option<Vec<OutputItem>>,
    usage: Option<RespUsage>,
}

#[derive(Deserialize)]
struct OutputItem {
    #[serde(rename = "type")]
    kind: Option<String>,
    content: Option<Vec<ContentPart>>,
}

#[derive(Deserialize)]
struct ContentPart {
    #[serde(rename = "type")]
    kind: Option<String>,
    text: Option<String>,
    refusal: Option<String>,
}

#[derive(Deserialize)]
struct RespUsage {
    input_tokens: Option<usize>,
    output_tokens: Option<usize>,
}

#[allow(clippy::too_many_arguments)]
pub async fn request_generation(
    http: &Client,
    base_url: &str,
    api_key: &str,
    req: &GenerationRequest,
    timeout_secs: u64,
    stream_idle_secs: u64,
    max_retries: u32,
    cancel: &CancellationToken,
) -> Result<GenerationResponse, FerrumError> {
    if req.model.trim().is_empty() {
        return Err(FerrumError::InvalidConfig(
            "OPENAI_GENERATION_MODEL is not configured".into(),
        ));
    }
    let url = format!("{base_url}/responses");
    let body = ResponsesApiBody {
        model: &req.model,
        instructions: &req.instructions,
        input: &req.input,
        max_output_tokens: req.max_output_tokens,
        stream: req.stream,
        store: false,
    };

    if req.stream {
        return stream_generation(http, &url, api_key, &body, stream_idle_secs, cancel).await;
    }

    for attempt in 0..=max_retries {
        if cancel.is_cancelled() {
            return Err(FerrumError::Cancelled);
        }

        let send_fut = http
            .post(&url)
            .bearer_auth(api_key)
            .timeout(Duration::from_secs(timeout_secs))
            .json(&body)
            .send();

        let resp = tokio::select! {
            _ = cancel.cancelled() => return Err(FerrumError::Cancelled),
            res = send_fut => res.map_err(|e| FerrumError::ProviderUnavailable(e.to_string()))?,
        };

        let status = resp.status();
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok());

        if status.is_success() {
            let parsed: ResponsesApiOutput = resp
                .json()
                .await
                .map_err(|e| FerrumError::ProviderInvalidResponse(e.to_string()))?;
            if let Some(st) = parsed.status.as_deref()
                && st != "completed"
            {
                return Err(FerrumError::ProviderInvalidResponse(format!(
                    "response status was '{st}'"
                )));
            }
            let text = extract_text_from_items(parsed.output.unwrap_or_default())?;
            let usage = UsageMetrics {
                prompt_tokens: parsed
                    .usage
                    .as_ref()
                    .and_then(|u| u.input_tokens)
                    .unwrap_or(0),
                completion_tokens: parsed
                    .usage
                    .as_ref()
                    .and_then(|u| u.output_tokens)
                    .unwrap_or(0),
                ..UsageMetrics::default()
            };
            return Ok(GenerationResponse { text, usage });
        }

        let err_body = resp.text().await.unwrap_or_default();
        let err = map_http_status(status, &err_body, retry_after);
        if err.is_retryable() && attempt < max_retries {
            backoff_sleep(attempt, retry_after, cancel).await?;
            continue;
        }
        return Err(err);
    }

    Err(FerrumError::ProviderUnavailable(
        "generation retries exhausted".into(),
    ))
}

async fn stream_generation(
    http: &Client,
    url: &str,
    api_key: &str,
    body: &ResponsesApiBody<'_>,
    stream_idle_secs: u64,
    cancel: &CancellationToken,
) -> Result<GenerationResponse, FerrumError> {
    let send_fut = http
        .post(url)
        .bearer_auth(api_key)
        .json(body)
        .send();

    let mut resp = tokio::select! {
        _ = cancel.cancelled() => return Err(FerrumError::Cancelled),
        res = send_fut => res.map_err(|e| FerrumError::ProviderUnavailable(e.to_string()))?,
    };

    let status = resp.status();
    if !status.is_success() {
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok());
        let err_body = resp.text().await.unwrap_or_default();
        return Err(map_http_status(status, &err_body, retry_after));
    }

    let mut framer = SseFramer::default();
    let mut text = String::new();
    let mut usage = UsageMetrics::default();

    loop {
        let chunk_fut = tokio::time::timeout(
            Duration::from_secs(stream_idle_secs.max(5)),
            resp.chunk(),
        );
        let next = tokio::select! {
            _ = cancel.cancelled() => return Err(FerrumError::Cancelled),
            res = chunk_fut => res.map_err(|_| FerrumError::ProviderUnavailable("SSE stream idle timeout".into()))?,
        };
        let Some(bytes) = next.map_err(|e| FerrumError::ProviderUnavailable(e.to_string()))? else {
            break;
        };
        for ev in framer.push_chunk(&bytes)? {
            match ev {
                SseEvent::Delta(d) => text.push_str(&d),
                SseEvent::Completed {
                    prompt_tokens,
                    completion_tokens,
                } => {
                    usage.prompt_tokens = prompt_tokens;
                    usage.completion_tokens = completion_tokens;
                }
                SseEvent::Failed(msg) => return Err(FerrumError::ProviderInvalidResponse(msg)),
                SseEvent::Ignored => {}
            }
        }
    }

    framer.finish()?;
    Ok(GenerationResponse { text, usage })
}

fn extract_text_from_items(items: Vec<OutputItem>) -> Result<String, FerrumError> {
    let mut out = String::new();
    for item in items {
        if item.kind.as_deref() != Some("message") {
            continue;
        }
        for part in item.content.unwrap_or_default() {
            match part.kind.as_deref() {
                Some("output_text") => {
                    if let Some(t) = part.text {
                        if !out.is_empty() {
                            out.push('\n');
                        }
                        out.push_str(&t);
                    }
                }
                Some("refusal") => {
                    let msg = part.refusal.unwrap_or_else(|| "model refused request".into());
                    return Err(FerrumError::ProviderInvalidResponse(msg));
                }
                _ => {}
            }
        }
    }
    if out.trim().is_empty() {
        return Err(FerrumError::ProviderInvalidResponse(
            "response contained no output_text content".into(),
        ));
    }
    Ok(out)
}

use crate::retry::{backoff_sleep, map_http_status};
use ferrum_types::{EmbeddingSpec, FerrumError, UsageMetrics};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

#[derive(Serialize)]
struct EmbedRequest<'a> {
    model: &'a str,
    input: &'a [String],
    encoding_format: &'a str,
}

#[derive(Deserialize)]
struct EmbedResponse {
    data: Vec<EmbedItem>,
    usage: Option<EmbedUsage>,
}

#[derive(Deserialize)]
struct EmbedItem {
    index: usize,
    embedding: Vec<f32>,
}

#[derive(Deserialize)]
struct EmbedUsage {
    total_tokens: Option<usize>,
}

#[allow(clippy::too_many_arguments)]
pub async fn request_embeddings(
    http: &Client,
    base_url: &str,
    api_key: &str,
    spec: &EmbeddingSpec,
    inputs: &[String],
    timeout_secs: u64,
    max_retries: u32,
    cancel: &CancellationToken,
) -> Result<(Vec<Vec<f32>>, UsageMetrics), FerrumError> {
    if inputs.is_empty() {
        return Ok((Vec::new(), UsageMetrics::default()));
    }
    for text in inputs {
        if text.trim().is_empty() {
            return Err(FerrumError::InvalidQuery(
                "cannot embed empty chunk string".into(),
            ));
        }
    }

    let url = format!("{base_url}/embeddings");
    let body = EmbedRequest {
        model: &spec.model,
        input: inputs,
        encoding_format: "float",
    };

    for attempt in 0..=max_retries {
        if cancel.is_cancelled() {
            return Err(FerrumError::Cancelled);
        }

        let req_fut = http
            .post(&url)
            .bearer_auth(api_key)
            .timeout(Duration::from_secs(timeout_secs))
            .json(&body)
            .send();

        let resp = tokio::select! {
            _ = cancel.cancelled() => return Err(FerrumError::Cancelled),
            res = req_fut => res.map_err(|e| FerrumError::ProviderUnavailable(e.to_string()))?,
        };

        let status = resp.status();
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok());

        if status.is_success() {
            let parsed: EmbedResponse = resp
                .json()
                .await
                .map_err(|e| FerrumError::ProviderInvalidResponse(e.to_string()))?;
            let vectors = validate_and_reorder(parsed.data, inputs.len(), spec.dims)?;
            let usage = UsageMetrics {
                embedding_tokens: parsed.usage.and_then(|u| u.total_tokens).unwrap_or(0),
                ..UsageMetrics::default()
            };
            return Ok((vectors, usage));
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
        "embedding retries exhausted".into(),
    ))
}

fn validate_and_reorder(
    items: Vec<EmbedItem>,
    expected_count: usize,
    expected_dims: usize,
) -> Result<Vec<Vec<f32>>, FerrumError> {
    if items.len() != expected_count {
        return Err(FerrumError::ProviderInvalidResponse(format!(
            "expected {expected_count} embeddings, received {}",
            items.len()
        )));
    }
    let mut ordered: Vec<Option<Vec<f32>>> = vec![None; expected_count];
    for item in items {
        if item.index >= expected_count {
            return Err(FerrumError::ProviderInvalidResponse(format!(
                "embedding index {} out of bounds ({expected_count})",
                item.index
            )));
        }
        if ordered[item.index].is_some() {
            return Err(FerrumError::ProviderInvalidResponse(format!(
                "duplicate embedding index {}",
                item.index
            )));
        }
        if item.embedding.len() != expected_dims {
            return Err(FerrumError::EmbeddingSpecMismatch(format!(
                "expected {expected_dims} dims, received {}",
                item.embedding.len()
            )));
        }
        let mut sq = 0.0_f64;
        for &v in &item.embedding {
            if !v.is_finite() {
                return Err(FerrumError::ProviderInvalidResponse(
                    "non-finite value in embedding".into(),
                ));
            }
            sq += f64::from(v) * f64::from(v);
        }
        if sq == 0.0 {
            return Err(FerrumError::ProviderInvalidResponse(
                "zero-norm embedding returned".into(),
            ));
        }
        ordered[item.index] = Some(item.embedding);
    }
    ordered
        .into_iter()
        .map(|o| {
            o.ok_or_else(|| {
                FerrumError::ProviderInvalidResponse("missing embedding index in response".into())
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reorders_by_index_and_rejects_bad_dims() {
        let items = vec![
            EmbedItem {
                index: 1,
                embedding: vec![0.0, 1.0],
            },
            EmbedItem {
                index: 0,
                embedding: vec![1.0, 0.0],
            },
        ];
        let out = validate_and_reorder(items, 2, 2).unwrap();
        assert_eq!(out[0], vec![1.0, 0.0]);
        assert_eq!(out[1], vec![0.0, 1.0]);

        let bad = vec![EmbedItem {
            index: 0,
            embedding: vec![1.0, 0.0, 0.0],
        }];
        assert!(matches!(
            validate_and_reorder(bad, 1, 2),
            Err(FerrumError::EmbeddingSpecMismatch(_))
        ));
    }
}

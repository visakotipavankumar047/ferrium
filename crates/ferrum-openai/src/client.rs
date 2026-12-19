use crate::embeddings::request_embeddings;
use crate::responses::request_generation;
use crate::secret::ApiKey;
use ferrum_types::{AppConfig, EmbeddingSpec, FerrumError, UsageMetrics};
use reqwest::Client;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
pub type EmbedBatchResult = Result<(Vec<Vec<f32>>, UsageMetrics), FerrumError>;

#[derive(Debug, Clone)]
pub struct GenerationRequest {
    pub model: String,
    pub instructions: String,
    pub input: String,
    pub max_output_tokens: u32,
    pub stream: bool,
}

#[derive(Debug, Clone)]
pub struct GenerationResponse {
    pub text: String,
    pub usage: UsageMetrics,
}

pub trait LlmProvider: Send + Sync {
    fn has_credentials(&self) -> bool;
    fn masked_key(&self) -> Option<String>;
    fn set_api_key(&self, key: Option<ApiKey>);
    fn update_settings(&self, base_url: String, connect_timeout_secs: u64, request_timeout_secs: u64, stream_idle_secs: u64, max_retries: u32);

    fn embed_batch<'a>(
        &'a self,
        texts: &'a [String],
        spec: &'a EmbeddingSpec,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, EmbedBatchResult>;

    fn generate<'a>(
        &'a self,
        req: GenerationRequest,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<GenerationResponse, FerrumError>>;

    fn test_connection(&self, cancel: CancellationToken) -> BoxFuture<'_, Result<String, FerrumError>>;
}

#[derive(Debug, Clone)]
struct ClientSettings {
    base_url: String,
    connect_timeout_secs: u64,
    request_timeout_secs: u64,
    stream_idle_secs: u64,
    max_retries: u32,
}

#[derive(Debug)]
pub struct OpenAiClient {
    http: Client,
    api_key: Arc<RwLock<Option<ApiKey>>>,
    settings: Arc<RwLock<ClientSettings>>,
}

impl OpenAiClient {
    pub fn from_config(cfg: &AppConfig, api_key: Option<ApiKey>) -> Result<Self, FerrumError> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(cfg.connect_timeout_secs.max(1)))
            .build()
            .map_err(|e| FerrumError::Internal(format!("reqwest client init failed: {e}")))?;

        Ok(Self {
            http,
            api_key: Arc::new(RwLock::new(api_key)),
            settings: Arc::new(RwLock::new(ClientSettings {
                base_url: cfg.openai_base_url.clone(),
                connect_timeout_secs: cfg.connect_timeout_secs,
                request_timeout_secs: cfg.request_timeout_secs,
                stream_idle_secs: cfg.stream_idle_timeout_secs,
                max_retries: cfg.max_retries,
            })),
        })
    }

    fn key_or_err(&self) -> Result<String, FerrumError> {
        self.api_key
            .read()
            .unwrap()
            .as_ref()
            .map(|k| k.expose().to_string())
            .ok_or_else(|| {
                FerrumError::ProviderAuth("OPENAI_API_KEY is not configured".into())
            })
    }
}

impl LlmProvider for OpenAiClient {
    fn has_credentials(&self) -> bool {
        self.api_key.read().unwrap().is_some()
    }

    fn masked_key(&self) -> Option<String> {
        self.api_key.read().unwrap().as_ref().map(|k| k.masked())
    }

    fn set_api_key(&self, key: Option<ApiKey>) {
        *self.api_key.write().unwrap() = key;
    }

    fn update_settings(
        &self,
        base_url: String,
        connect_timeout_secs: u64,
        request_timeout_secs: u64,
        stream_idle_secs: u64,
        max_retries: u32,
    ) {
        let mut s = self.settings.write().unwrap();
        s.base_url = base_url.trim_end_matches('/').to_string();
        s.connect_timeout_secs = connect_timeout_secs;
        s.request_timeout_secs = request_timeout_secs;
        s.stream_idle_secs = stream_idle_secs;
        s.max_retries = max_retries;
    }

    fn embed_batch<'a>(
        &'a self,
        texts: &'a [String],
        spec: &'a EmbeddingSpec,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, EmbedBatchResult> {
        Box::pin(async move {
            let key = self.key_or_err()?;
            let s = self.settings.read().unwrap().clone();
            request_embeddings(
                &self.http,
                &s.base_url,
                &key,
                spec,
                texts,
                s.request_timeout_secs,
                s.max_retries,
                &cancel,
            )
            .await
        })
    }

    fn generate<'a>(
        &'a self,
        req: GenerationRequest,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<GenerationResponse, FerrumError>> {
        Box::pin(async move {
            let key = self.key_or_err()?;
            let s = self.settings.read().unwrap().clone();
            request_generation(
                &self.http,
                &s.base_url,
                &key,
                &req,
                s.request_timeout_secs,
                s.stream_idle_secs,
                s.max_retries,
                &cancel,
            )
            .await
        })
    }

    fn test_connection(&self, cancel: CancellationToken) -> BoxFuture<'_, Result<String, FerrumError>> {
        Box::pin(async move {
            let key = self.key_or_err()?;
            let s = self.settings.read().unwrap().clone();
            let url = format!("{}/models", s.base_url);
            let resp = tokio::select! {
                _ = cancel.cancelled() => return Err(FerrumError::Cancelled),
                res = self.http.get(&url).bearer_auth(&key).timeout(Duration::from_secs(s.connect_timeout_secs.max(5))).send() => {
                    res.map_err(|e| FerrumError::ProviderUnavailable(e.to_string()))?
                }
            };
            if resp.status().is_success() {
                Ok("OpenAI API connection verified".to_string())
            } else {
                let st = resp.status();
                let body = resp.text().await.unwrap_or_default();
                Err(crate::retry::map_http_status(st, &body, None))
            }
        })
    }
}

/// Deterministic offline fake provider for tests and offline dry-runs.
#[derive(Debug, Clone)]
pub struct MockProvider {
    pub dims: usize,
    pub canned_answer: String,
}

impl MockProvider {
    pub fn new(dims: usize, canned_answer: impl Into<String>) -> Self {
        Self {
            dims,
            canned_answer: canned_answer.into(),
        }
    }

    fn deterministic_vec(text: &str, dims: usize) -> Vec<f32> {
        let mut v = vec![0.0_f32; dims];
        for (i, b) in text.as_bytes().iter().enumerate() {
            let idx = (i * 31 + *b as usize) % dims;
            v[idx] += 1.0;
        }
        if v.iter().all(|&x| x == 0.0) {
            v[0] = 1.0;
        }
        v
    }
}

impl LlmProvider for MockProvider {
    fn has_credentials(&self) -> bool {
        true
    }

    fn masked_key(&self) -> Option<String> {
        Some("mock-***".to_string())
    }

    fn set_api_key(&self, _key: Option<ApiKey>) {}

    fn update_settings(
        &self,
        _base_url: String,
        _connect_timeout_secs: u64,
        _request_timeout_secs: u64,
        _stream_idle_secs: u64,
        _max_retries: u32,
    ) {
    }

    fn embed_batch<'a>(
        &'a self,
        texts: &'a [String],
        spec: &'a EmbeddingSpec,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, EmbedBatchResult> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(FerrumError::Cancelled);
            }
            if spec.dims != self.dims {
                return Err(FerrumError::EmbeddingSpecMismatch(format!(
                    "mock expected {}, got {}",
                    self.dims, spec.dims
                )));
            }
            let vecs = texts
                .iter()
                .map(|t| Self::deterministic_vec(t, self.dims))
                .collect();
            Ok((
                vecs,
                UsageMetrics {
                    embedding_tokens: texts.iter().map(|t| t.len() / 4 + 1).sum(),
                    ..UsageMetrics::default()
                },
            ))
        })
    }

    fn generate<'a>(
        &'a self,
        req: GenerationRequest,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<GenerationResponse, FerrumError>> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(FerrumError::Cancelled);
            }
            Ok(GenerationResponse {
                text: self.canned_answer.clone(),
                usage: UsageMetrics {
                    estimated_input_tokens: req.input.len() / 4,
                    prompt_tokens: req.input.len() / 4,
                    completion_tokens: self.canned_answer.len() / 4 + 1,
                    embedding_tokens: 0,
                },
            })
        })
    }

    fn test_connection(&self, _cancel: CancellationToken) -> BoxFuture<'_, Result<String, FerrumError>> {
        Box::pin(async move { Ok("Mock provider connected".to_string()) })
    }
}

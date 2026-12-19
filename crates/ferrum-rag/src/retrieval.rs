use crate::context::build_context_sources;
use ferrum_index::IndexSnapshot;
use ferrum_openai::LlmProvider;
use ferrum_types::{
    AppConfig, EmbeddingSpec, FerrumError, ModelComparisonResult, RankedHit, RetrievalTimings,
    SearchConfig, SearchMethod, SourceCitation, UsageMetrics,
};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

pub struct RetrievalOutcome {
    pub hits: Vec<RankedHit>,
    pub sources: Vec<SourceCitation>,
    pub timings: RetrievalTimings,
    pub usage: UsageMetrics,
}

pub async fn run_retrieval(
    snapshot: Arc<IndexSnapshot>,
    provider: Arc<dyn LlmProvider>,
    api_sem: Arc<Semaphore>,
    cfg: &AppConfig,
    search_cfg: &SearchConfig,
    query: &str,
    cancel: &CancellationToken,
) -> Result<RetrievalOutcome, FerrumError> {
    if query.trim().is_empty() {
        return Err(FerrumError::InvalidQuery("query cannot be empty".into()));
    }
    if snapshot.total_chunks() == 0 {
        return Ok(RetrievalOutcome {
            hits: Vec::new(),
            sources: Vec::new(),
            timings: RetrievalTimings::default(),
            usage: UsageMetrics::default(),
        });
    }

    let t_total = Instant::now();
    let needs_dense = matches!(
        search_cfg.method,
        SearchMethod::Exact | SearchMethod::Hnsw | SearchMethod::Hybrid
    );

    let mut query_vec: Option<Vec<f32>> = None;
    let mut query_embed_ms = 0.0;
    let mut usage = UsageMetrics::default();

    if needs_dense {
        let t_emb = Instant::now();
        let spec = EmbeddingSpec::openai_default(&cfg.embedding_model, cfg.embedding_dims);
        let inputs = vec![query.to_string()];
        let _permit = api_sem
            .acquire()
            .await
            .map_err(|_| FerrumError::Internal("semaphore closed".into()))?;
        let res = provider.embed_batch(&inputs, &spec, cancel.clone()).await;
        drop(_permit);
        query_embed_ms = t_emb.elapsed().as_secs_f64() * 1000.0;

        match res {
            Ok((mut vecs, emb_usage)) => {
                query_vec = vecs.pop();
                usage.embedding_tokens = emb_usage.embedding_tokens;
            }
            Err(e) if search_cfg.method == SearchMethod::Hybrid && !matches!(e, FerrumError::Cancelled) => {
                // Explicit BM25 fallback when offline or dense query fails during Hybrid.
                query_vec = None;
            }
            Err(e) => return Err(e),
        }
    }

    let sc = search_cfg.clone();
    let q = query.to_string();
    let snap = Arc::clone(&snapshot);
    let (hits, mut timings, sources) = tokio::task::spawn_blocking(move || {
        let (hits, mut timings) = snap.search(&q, query_vec.as_deref(), &sc)?;
        let tc = Instant::now();
        let sources = build_context_sources(&snap, &hits, sc.context_token_budget);
        timings.context_ms = tc.elapsed().as_secs_f64() * 1000.0;
        Ok::<_, FerrumError>((hits, timings, sources))
    })
    .await
    .map_err(|e| FerrumError::Internal(format!("search join error: {e}")))??;

    timings.query_embed_ms = query_embed_ms;
    timings.total_ms = t_total.elapsed().as_secs_f64() * 1000.0;

    Ok(RetrievalOutcome {
        hits,
        sources,
        timings,
        usage,
    })
}

/// Runs all four retrieval models (Exact KNN, HNSW ANN, BM25 Sparse, Hybrid RRF) over the same
/// immutable snapshot, sharing a single query embedding (or precomputed vector).
#[allow(clippy::too_many_arguments)]
pub async fn run_all_models(
    snapshot: Arc<IndexSnapshot>,
    provider: Arc<dyn LlmProvider>,
    api_sem: Arc<Semaphore>,
    cfg: &AppConfig,
    base_search_cfg: &SearchConfig,
    query: &str,
    precomputed_vec: Option<Vec<f32>>,
    cancel: &CancellationToken,
) -> Result<Vec<ModelComparisonResult>, FerrumError> {
    if query.trim().is_empty() {
        return Err(FerrumError::InvalidQuery("query cannot be empty".into()));
    }
    if snapshot.total_chunks() == 0 {
        return Ok(Vec::new());
    }

    let mut query_vec = precomputed_vec;
    let mut query_embed_ms = 0.0;
    let mut embed_err: Option<String> = None;

    if query_vec.is_none() {
        let t_emb = Instant::now();
        let spec = EmbeddingSpec::openai_default(&cfg.embedding_model, cfg.embedding_dims);
        let inputs = vec![query.to_string()];
        let _permit = api_sem
            .acquire()
            .await
            .map_err(|_| FerrumError::Internal("semaphore closed".into()))?;
        let res = provider.embed_batch(&inputs, &spec, cancel.clone()).await;
        drop(_permit);
        query_embed_ms = t_emb.elapsed().as_secs_f64() * 1000.0;

        match res {
            Ok((mut vecs, _)) => {
                query_vec = vecs.pop();
            }
            Err(FerrumError::Cancelled) => return Err(FerrumError::Cancelled),
            Err(e) => {
                embed_err = Some(e.to_string());
            }
        }
    }

    let sc_base = base_search_cfg.clone();
    let q = query.to_string();
    tokio::task::spawn_blocking(move || {
        let mut results = Vec::with_capacity(SearchMethod::ALL.len());
        for method in SearchMethod::ALL {
            let mut sc = sc_base.clone();
            sc.method = method;
            let t0 = Instant::now();
            match snap_search_one(&snapshot, &q, query_vec.as_deref(), &sc, query_embed_ms, t0) {
                Ok(res) => results.push(res),
                Err(e) => results.push(ModelComparisonResult {
                    method,
                    hits: Vec::new(),
                    timings: RetrievalTimings {
                        query_embed_ms,
                        ..RetrievalTimings::default()
                    },
                    error: Some(embed_err.clone().unwrap_or_else(|| e.to_string())),
                }),
            }
        }
        results
    })
    .await
    .map_err(|e| FerrumError::Internal(format!("all-models search join error: {e}")))
}

fn snap_search_one(
    snapshot: &IndexSnapshot,
    query: &str,
    query_vec: Option<&[f32]>,
    sc: &SearchConfig,
    query_embed_ms: f64,
    t0: Instant,
) -> Result<ModelComparisonResult, FerrumError> {
    let (hits, mut timings) = snapshot.search(query, query_vec, sc)?;
    let tc = Instant::now();
    let sources = build_context_sources(snapshot, &hits, sc.context_token_budget);
    timings.context_ms = tc.elapsed().as_secs_f64() * 1000.0;
    if sc.method != SearchMethod::Bm25 {
        timings.query_embed_ms = query_embed_ms;
    }
    timings.total_ms = t0.elapsed().as_secs_f64() * 1000.0 + timings.query_embed_ms;
    Ok(ModelComparisonResult {
        method: sc.method,
        hits: sources,
        timings,
        error: None,
    })
}

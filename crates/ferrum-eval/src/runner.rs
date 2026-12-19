use crate::metrics::{
    ann_recall_at_k, mrr, ndcg_at_k, nearest_rank_percentile, precision_at_k, recall_at_k,
};
use ferrum_index::IndexSnapshot;
use ferrum_openai::LlmProvider;
use ferrum_store::{Store, now_utc};
use ferrum_types::{
    AnswerStatus, AppConfig, EmbeddingSpec, EvalCase, EvalCaseResult, EvalMetrics, EvalRunId,
    EvalRunSummary, FerrumError, SearchConfig, SearchMethod,
};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

#[allow(clippy::too_many_arguments)]
pub async fn run_retrieval_eval(
    snapshot: Arc<IndexSnapshot>,
    provider: Arc<dyn LlmProvider>,
    store: Arc<Mutex<Store>>,
    app_cfg: &AppConfig,
    search_cfg: &SearchConfig,
    dataset_name: String,
    dataset_digest: String,
    cases: &[EvalCase],
    cancel: CancellationToken,
) -> Result<EvalRunSummary, FerrumError> {
    let needs_dense = matches!(
        search_cfg.method,
        SearchMethod::Exact | SearchMethod::Hnsw | SearchMethod::Hybrid
    );
    let spec = EmbeddingSpec::openai_default(&app_cfg.embedding_model, app_cfg.embedding_dims);

    let mut case_results = Vec::with_capacity(cases.len());
    let mut latencies = Vec::with_capacity(cases.len());

    let mut pos_count = 0usize;
    let mut neg_count = 0usize;
    let mut sum_recall = 0.0;
    let mut sum_prec = 0.0;
    let mut sum_mrr = 0.0;
    let mut sum_ndcg = 0.0;
    let mut sum_ann = 0.0;
    let mut ann_count = 0usize;
    let mut neg_passed = 0usize;

    for case in cases {
        if cancel.is_cancelled() {
            return Err(FerrumError::Cancelled);
        }

        let query_vec = if needs_dense {
            let (mut vecs, _) = provider
                .embed_batch(
                    std::slice::from_ref(&case.question),
                    &spec,
                    cancel.clone(),
                )
                .await?;
            vecs.pop()
        } else {
            None
        };

        let (hits, timings) = snapshot.search(&case.question, query_vec.as_deref(), search_cfg)?;
        latencies.push(timings.local_retrieval_ms);

        let ranked_keys: Vec<String> = hits
            .iter()
            .filter_map(|h| {
                snapshot.chunks.get(&h.chunk_id).map(|m| {
                    let page = m.chunk.page.unwrap_or(1);
                    format!("{}:p{}", m.document_title, page)
                })
            })
            .collect();

        let ann_score = if search_cfg.method == SearchMethod::Hnsw
            && let Some(qv) = query_vec.as_deref()
        {
            let mut exact_cfg = search_cfg.clone();
            exact_cfg.method = SearchMethod::Exact;
            let (exact_hits, _) = snapshot.search(&case.question, Some(qv), &exact_cfg)?;
            let approx_ids: Vec<String> = hits.iter().map(|h| h.chunk_id.to_string()).collect();
            let exact_ids: Vec<String> = exact_hits.iter().map(|h| h.chunk_id.to_string()).collect();
            let score = ann_recall_at_k(&approx_ids, &exact_ids, search_cfg.top_k);
            sum_ann += score;
            ann_count += 1;
            Some(score)
        } else {
            None
        };

        let top_hit_summary = ranked_keys
            .first()
            .cloned()
            .unwrap_or_else(|| "no hits".to_string());

        if case.is_negative {
            neg_count += 1;
            let abstained_clean = hits.is_empty() || hits[0].score < 0.25;
            if abstained_clean {
                neg_passed += 1;
            }
            case_results.push(EvalCaseResult {
                case_id: case.case_id.clone(),
                question: case.question.clone(),
                is_negative: true,
                recall_at_k: 0.0,
                precision_at_k: 0.0,
                mrr: 0.0,
                ndcg_at_k: 0.0,
                ann_recall_at_k: ann_score,
                latency_ms: timings.local_retrieval_ms,
                answer_status: Some(if abstained_clean {
                    AnswerStatus::InsufficientEvidence
                } else {
                    AnswerStatus::Unverified
                }),
                passed: abstained_clean,
                top_hit_summary,
            });
        } else {
            pos_count += 1;
            let target_key = if let Some(p) = case.expected_page {
                format!("{}:p{p}", case.expected_doc)
            } else {
                format!("{}:p1", case.expected_doc)
            };
            let mut rel = HashSet::new();
            rel.insert(target_key);

            let r = recall_at_k(&rel, &ranked_keys, search_cfg.top_k);
            let p = precision_at_k(&rel, &ranked_keys, search_cfg.top_k);
            let m = mrr(&rel, &ranked_keys);
            let n = ndcg_at_k(&rel, &ranked_keys, search_cfg.top_k);
            sum_recall += r;
            sum_prec += p;
            sum_mrr += m;
            sum_ndcg += n;

            case_results.push(EvalCaseResult {
                case_id: case.case_id.clone(),
                question: case.question.clone(),
                is_negative: false,
                recall_at_k: r,
                precision_at_k: p,
                mrr: m,
                ndcg_at_k: n,
                ann_recall_at_k: ann_score,
                latency_ms: timings.local_retrieval_ms,
                answer_status: None,
                passed: r > 0.0,
                top_hit_summary,
            });
        }
    }

    latencies.sort_by(f64::total_cmp);
    let pos_denom = pos_count.max(1) as f64;
    let metrics = EvalMetrics {
        positive_count: pos_count,
        negative_count: neg_count,
        recall_at_k: sum_recall / pos_denom,
        precision_at_k: sum_prec / pos_denom,
        mrr: sum_mrr / pos_denom,
        ndcg_at_k: sum_ndcg / pos_denom,
        ann_recall_at_k: (ann_count > 0).then(|| sum_ann / ann_count as f64),
        abstention_accuracy: (neg_count > 0).then(|| neg_passed as f64 / neg_count as f64),
        p50_ms: nearest_rank_percentile(&latencies, 0.50),
        p95_ms: nearest_rank_percentile(&latencies, 0.95),
    };

    let summary = EvalRunSummary {
        id: EvalRunId::new(),
        dataset_name,
        dataset_digest,
        method: search_cfg.method,
        top_k: search_cfg.top_k,
        metrics,
        cases: case_results,
        created_at: now_utc(),
    };

    let summary_c = summary.clone();
    tokio::task::spawn_blocking(move || {
        if let Ok(mut s) = store.lock() {
            let _ = s.save_eval_run(&summary_c);
        }
    })
    .await
    .ok();

    Ok(summary)
}

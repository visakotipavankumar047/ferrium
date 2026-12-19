mod args;

use args::{CliCommand, parse_args};
use ferrum_eval::{ann_recall_at_k, load_eval_csv, nearest_rank_percentile, run_retrieval_eval};
use ferrum_index::{DenseFlatIndex, HnswIndex, HnswParams};
use ferrum_ingest::{DisabledOcrProvider, chunk_pages, load_document, sha256_hex};
use ferrum_openai::{ApiKey, GenerationRequest, LlmProvider, OpenAiClient};
use ferrum_rag::{build_context_sources, build_prompt, validate_citations};
use ferrum_store::Store;
use ferrum_types::{AppConfig, ChunkId, CollectionId, EmbeddingSpec, FerrumError, SearchConfig, SearchMethod};
use std::fs;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio_util::sync::CancellationToken;

#[tokio::main]
async fn main() -> ExitCode {
    dotenvy::dotenv().ok();
    let parsed = match parse_args(std::env::args()) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            print_help();
            return ExitCode::from(2);
        }
    };

    if matches!(parsed.command, CliCommand::Help) {
        print_help();
        return ExitCode::SUCCESS;
    }

    let mut cfg = AppConfig::from_env();
    if let Some(ws) = &parsed.workspace {
        cfg.database_path = ws.join("ferrum.db");
        cfg.documents_path = ws.join("documents");
        cfg.vector_index_path = ws.join("indexes");
        cfg.cache_path = ws.join("cache");
    }
    if let Some(m) = parsed.method {
        cfg.search.method = m;
    }
    if let Some(k) = parsed.top_k {
        cfg.search.top_k = k;
    }

    if let Err(e) = run(parsed.command, parsed.collection, parsed.json, cfg).await {
        eprintln!("error: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

async fn run(
    cmd: CliCommand,
    collection_name: Option<String>,
    json_out: bool,
    cfg: AppConfig,
) -> Result<(), FerrumError> {
    if let CliCommand::Benchmark {
        count,
        dimension,
        seed,
    } = cmd
    {
        return run_benchmark(count, dimension, seed, json_out);
    }

    let mut store = Store::open(&cfg.database_path)?;
    let default_col = store.ensure_default_collection()?;
    let col_id = resolve_collection(&store, collection_name.as_deref(), default_col)?;

    let spec = EmbeddingSpec::openai_default(&cfg.embedding_model, cfg.embedding_dims);
    let hnsw_params = HnswParams {
        m: cfg.hnsw_m,
        m0: cfg.hnsw_m0,
        ef_construction: cfg.hnsw_ef_construction,
        ef_search: cfg.search.hnsw_ef_search,
        seed: 42,
    };

    match cmd {
        CliCommand::Init => {
            if json_out {
                println!(
                    "{}",
                    serde_json::json!({
                        "database": cfg.database_path,
                        "collection_id": col_id,
                    })
                );
            } else {
                println!("Initialized Ferrum workspace at {}", cfg.database_path.display());
            }
        }
        CliCommand::List => {
            let docs = store.list_documents(Some(&col_id))?;
            if json_out {
                println!("{}", serde_json::to_string_pretty(&docs).unwrap_or_default());
            } else if docs.is_empty() {
                println!("No documents indexed.");
            } else {
                for d in docs {
                    println!(
                        "{} | {} | pages={} chunks={} | v{} ({})",
                        d.id,
                        d.display_name,
                        d.page_count,
                        d.chunk_count,
                        d.version,
                        d.status.as_str()
                    );
                }
            }
        }
        CliCommand::Ingest { paths } => {
            let provider = OpenAiClient::from_config(&cfg, ApiKey::from_env())?;
            let spec_id = store.get_or_create_embedding_spec(&spec)?;
            let config_hash = sha256_hex(
                format!(
                    "{}:{}:{}:{}:{}",
                    cfg.chunk.target_tokens,
                    cfg.chunk.overlap_tokens,
                    cfg.chunk.max_tokens,
                    spec.model,
                    spec.dims
                )
                .as_bytes(),
            );
            for p in paths {
                let ingested = load_document(&p, cfg.max_file_size_mb, cfg.max_pdf_pages, &DisabledOcrProvider)?;
                if store
                    .find_duplicate_document(&col_id, &ingested.sha256, &config_hash)?
                    .is_some()
                {
                    println!("Skipped duplicate: {}", ingested.display_name);
                    continue;
                }
                fs::create_dir_all(&cfg.documents_path)?;
                let managed = cfg.documents_path.join(format!(
                    "{}_{}",
                    &ingested.sha256[..12],
                    ingested.display_name
                ));
                fs::write(&managed, &ingested.raw_bytes)?;
                let (doc_id, gen_id) = store.create_document_and_generation(
                    &col_id,
                    &ingested.display_name,
                    &managed.to_string_lossy(),
                    &ingested.sha256,
                    ingested.raw_bytes.len() as u64,
                    &config_hash,
                    &spec_id,
                )?;
                let chunks = chunk_pages(
                    &doc_id,
                    &gen_id,
                    &ingested.pages,
                    &cfg.chunk,
                    ingested.is_plain_text,
                )?;
                store.stage_pages_and_chunks(&gen_id, &ingested.pages, &chunks)?;
                let mut pairs = Vec::with_capacity(chunks.len());
                for batch in chunks.chunks(cfg.embedding_batch_size.max(1)) {
                    let texts: Vec<String> = batch.iter().map(|c| c.text.clone()).collect();
                    let (vecs, _) = provider
                        .embed_batch(&texts, &spec, CancellationToken::new())
                        .await?;
                    for (c, v) in batch.iter().zip(vecs) {
                        pairs.push((c.id.clone(), v));
                    }
                }
                store.stage_embeddings(&spec_id, &pairs)?;
                let state = store.activate_generation(
                    &col_id,
                    &doc_id,
                    &gen_id,
                    chunks.len(),
                    !ingested.warnings.is_empty(),
                )?;
                println!(
                    "Ingested {} ({} chunks, state={})",
                    ingested.display_name,
                    chunks.len(),
                    state.as_str()
                );
            }
        }
        CliCommand::Rebuild { build_hnsw } => {
            let snap = store.load_index_snapshot(&spec, build_hnsw, hnsw_params)?;
            if let Some(hnsw) = &snap.hnsw {
                hnsw.save_snapshot(&cfg.vector_index_path.join("hnsw.bin"))?;
            }
            println!(
                "Rebuilt snapshot: {} chunks, revision={}, hnsw={}",
                snap.total_chunks(),
                snap.corpus_revision,
                snap.hnsw.is_some()
            );
        }
        CliCommand::Search { query } => {
            let snap = store.load_index_snapshot(&spec, cfg.search.method == SearchMethod::Hnsw, hnsw_params)?;
            let mut sc = cfg.search.clone();
            sc.collection_id = Some(col_id);
            let qvec = if sc.method != SearchMethod::Bm25 {
                let provider = OpenAiClient::from_config(&cfg, ApiKey::from_env())?;
                let (mut vecs, _) = provider
                    .embed_batch(std::slice::from_ref(&query), &spec, CancellationToken::new())
                    .await?;
                vecs.pop()
            } else {
                None
            };
            let (hits, timings) = snap.search(&query, qvec.as_deref(), &sc)?;
            let sources = build_context_sources(&snap, &hits, sc.context_token_budget);
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "timings": timings,
                        "sources": sources,
                    }))
                    .unwrap_or_default()
                );
            } else {
                println!("Local retrieval: {:.2} ms", timings.local_retrieval_ms);
                for s in sources {
                    println!(
                        "[{}] {} (p.{}) score={:.4}\n  {}",
                        s.source_id,
                        s.document_title,
                        s.page.unwrap_or(1),
                        s.score,
                        s.excerpt.chars().take(160).collect::<String>()
                    );
                }
            }
        }
        CliCommand::Ask { question } => {
            let snap = store.load_index_snapshot(&spec, cfg.search.method == SearchMethod::Hnsw, hnsw_params)?;
            let provider = OpenAiClient::from_config(&cfg, ApiKey::from_env())?;
            let mut sc: SearchConfig = cfg.search.clone();
            sc.collection_id = Some(col_id);
            let qvec = if sc.method != SearchMethod::Bm25 {
                let (mut vecs, _) = provider
                    .embed_batch(std::slice::from_ref(&question), &spec, CancellationToken::new())
                    .await?;
                vecs.pop()
            } else {
                None
            };
            let (hits, timings) = snap.search(&question, qvec.as_deref(), &sc)?;
            let sources = build_context_sources(&snap, &hits, sc.context_token_budget);
            if sources.is_empty() {
                println!("Insufficient evidence in indexed corpus.");
                return Ok(());
            }
            let (instructions, input) = build_prompt(&question, &[], &sources);
            let generated = provider
                .generate(
                    GenerationRequest {
                        model: cfg.generation_model.clone(),
                        instructions,
                        input,
                        max_output_tokens: cfg.max_output_tokens,
                        stream: false,
                    },
                    CancellationToken::new(),
                )
                .await?;
            let (status, _, _) = validate_citations(&generated.text, &sources);
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "status": status.as_str(),
                        "answer": generated.text,
                        "timings": timings,
                        "sources": sources,
                    }))
                    .unwrap_or_default()
                );
            } else {
                println!("[{}]\n{}\n", status.as_str(), generated.text);
                for s in &sources {
                    println!(
                        "  [{}] {} p.{}",
                        s.source_id,
                        s.document_title,
                        s.page.unwrap_or(1)
                    );
                }
            }
        }
        CliCommand::Evaluate { dataset } => {
            let (name, digest, cases) = load_eval_csv(&dataset, &cfg.documents_path)?;
            let snap = Arc::new(store.load_index_snapshot(&spec, cfg.search.method == SearchMethod::Hnsw, hnsw_params)?);
            let provider: Arc<dyn LlmProvider> =
                Arc::new(OpenAiClient::from_config(&cfg, ApiKey::from_env())?);
            let store_mtx = Arc::new(Mutex::new(store));
            let mut sc = cfg.search.clone();
            sc.collection_id = Some(col_id);
            let summary = run_retrieval_eval(
                snap,
                provider,
                store_mtx,
                &cfg,
                &sc,
                name,
                digest,
                &cases,
                CancellationToken::new(),
            )
            .await?;
            if json_out {
                println!("{}", serde_json::to_string_pretty(&summary).unwrap_or_default());
            } else {
                println!(
                    "Eval '{}' ({}): Recall@K={:.3} MRR={:.3} nDCG={:.3} p95={:.2}ms",
                    summary.dataset_name,
                    summary.method.as_str(),
                    summary.metrics.recall_at_k,
                    summary.metrics.mrr,
                    summary.metrics.ndcg_at_k,
                    summary.metrics.p95_ms
                );
            }
        }
        CliCommand::Benchmark { .. } | CliCommand::Help => {}
    }

    Ok(())
}

fn resolve_collection(
    store: &Store,
    name: Option<&str>,
    fallback: CollectionId,
) -> Result<CollectionId, FerrumError> {
    let Some(n) = name else {
        return Ok(fallback);
    };
    let cols = store.list_collections()?;
    if let Some(found) = cols.into_iter().find(|c| c.name == n) {
        return Ok(found.id);
    }
    Ok(store.create_collection(n)?.id)
}

fn run_benchmark(count: usize, dims: usize, seed: u64, json_out: bool) -> Result<(), FerrumError> {
    let spec = EmbeddingSpec::openai_default("synthetic", dims);
    let mut flat = DenseFlatIndex::new(spec);
    let t_pop = Instant::now();
    for i in 0..count {
        let v = synth_vec(seed.wrapping_add(i as u64), dims);
        flat.push(ChunkId::from_string(format!("v{i:06}")), &v)?;
    }
    let pop_ms = t_pop.elapsed().as_secs_f64() * 1000.0;

    let t_hnsw = Instant::now();
    let hnsw = HnswIndex::build_from_flat(&flat, HnswParams::default(), 1)?;
    let hnsw_build_ms = t_hnsw.elapsed().as_secs_f64() * 1000.0;

    let queries = 50usize;
    let mut exact_ms = Vec::with_capacity(queries);
    let mut hnsw_ms = Vec::with_capacity(queries);
    let mut recalls = Vec::with_capacity(queries);

    for q_idx in 0..queries {
        let q = synth_vec(seed.wrapping_add(1_000_000 + q_idx as u64), dims);
        let t0 = Instant::now();
        let ex = flat.exact_top_k(&q, None, 10)?;
        exact_ms.push(t0.elapsed().as_secs_f64() * 1000.0);

        let t1 = Instant::now();
        let ap = hnsw.search(&flat, &q, None, 10, 64)?;
        hnsw_ms.push(t1.elapsed().as_secs_f64() * 1000.0);

        let ex_ids: Vec<String> = ex.iter().map(|h| h.chunk_id.to_string()).collect();
        let ap_ids: Vec<String> = ap.iter().map(|h| h.chunk_id.to_string()).collect();
        recalls.push(ann_recall_at_k(&ap_ids, &ex_ids, 10));
    }

    exact_ms.sort_by(f64::total_cmp);
    hnsw_ms.sort_by(f64::total_cmp);
    let mean_recall = recalls.iter().sum::<f64>() / queries as f64;

    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "count": count,
                "dims": dims,
                "seed": seed,
                "flat_load_ms": pop_ms,
                "hnsw_build_ms": hnsw_build_ms,
                "exact_p50_ms": nearest_rank_percentile(&exact_ms, 0.50),
                "exact_p95_ms": nearest_rank_percentile(&exact_ms, 0.95),
                "hnsw_p50_ms": nearest_rank_percentile(&hnsw_ms, 0.50),
                "hnsw_p95_ms": nearest_rank_percentile(&hnsw_ms, 0.95),
                "ann_recall_at_10": mean_recall,
            }))
            .unwrap_or_default()
        );
    } else {
        println!(
            "Synthetic benchmark ({count} vectors x {dims}d, seed={seed}, {queries} queries):"
        );
        println!("  Flat load:  {pop_ms:.1} ms | HNSW build: {hnsw_build_ms:.1} ms");
        println!(
            "  Exact KNN:  p50={:.2} ms  p95={:.2} ms",
            nearest_rank_percentile(&exact_ms, 0.50),
            nearest_rank_percentile(&exact_ms, 0.95)
        );
        println!(
            "  HNSW ef=64: p50={:.2} ms  p95={:.2} ms  ANN Recall@10={:.3}",
            nearest_rank_percentile(&hnsw_ms, 0.50),
            nearest_rank_percentile(&hnsw_ms, 0.95),
            mean_recall
        );
    }
    Ok(())
}

fn synth_vec(seed: u64, dims: usize) -> Vec<f32> {
    let mut x = seed.wrapping_add(1);
    let mut v = Vec::with_capacity(dims);
    for _ in 0..dims {
        x = x
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        v.push(((x >> 40) as f32) / 16_777_216.0 - 0.5);
    }
    v
}

fn print_help() {
    println!(
        "ferrum CLI\n\
         USAGE:\n\
           ferrum init [--workspace DIR]\n\
           ferrum ingest [--workspace DIR] [--collection NAME] <FILE...>\n\
           ferrum list [--workspace DIR] [--collection NAME] [--json]\n\
           ferrum search [--workspace DIR] [--collection NAME] [--method exact|hnsw|bm25|hybrid] [--top-k N] [--json] <QUERY>\n\
           ferrum ask [--workspace DIR] [--collection NAME] [--method exact|hnsw|bm25|hybrid] [--top-k N] [--json] <QUESTION>\n\
           ferrum rebuild [--workspace DIR] [--method hnsw|exact]\n\
           ferrum evaluate [--workspace DIR] [--collection NAME] [--method ...] --dataset <CSV> [--json]\n\
           ferrum benchmark [--count N] [--dimension D] [--seed S] [--json]"
    );
}

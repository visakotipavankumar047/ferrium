use ferrum_index::{HnswParams, IndexSnapshot};
use ferrum_ingest::{chunk_pages, load_document, DisabledOcrProvider};
use ferrum_openai::{GenerationRequest, LlmProvider, MockProvider};
use ferrum_rag::{build_context_sources, build_prompt, run_all_models, validate_citations};
use ferrum_store::Store;
use ferrum_types::{AnswerStatus, ChunkConfig, EmbeddingSpec, SearchConfig, SearchMethod};
use std::fs;
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn end_to_end_ingest_sqlite_vectordb_and_grounded_citations() {
    let dir = std::env::temp_dir().join("ferrum_rag_e2e_test");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let txt_path = dir.join("handbook.txt");
    fs::write(
        &txt_path,
        "Ferrum Policy v1.0\nAnnual leave is 24 days per year.\nError code ERR-422-PDF indicates scan failure.",
    )
    .unwrap();

    let ingested = load_document(&txt_path, 10, 100, &DisabledOcrProvider).unwrap();
    let mut store = Store::open_in_memory().unwrap();
    let col = store.ensure_default_collection().unwrap();
    let spec = EmbeddingSpec::openai_default("text-embedding-3-small", 16);
    let spec_id = store.get_or_create_embedding_spec(&spec).unwrap();

    let (doc_id, gen_id) = store
        .create_document_and_generation(
            &col,
            &ingested.display_name,
            &txt_path.to_string_lossy(),
            &ingested.sha256,
            ingested.raw_bytes.len() as u64,
            "cfg_test",
            &spec_id,
        )
        .unwrap();

    let chunks = chunk_pages(
        &doc_id,
        &gen_id,
        &ingested.pages,
        &ChunkConfig {
            target_tokens: 64,
            overlap_tokens: 8,
            max_tokens: 128,
        },
        true,
    )
    .unwrap();
    assert!(!chunks.is_empty());
    store
        .stage_pages_and_chunks(&gen_id, &ingested.pages, &chunks)
        .unwrap();

    let provider = MockProvider::new(16, "Annual leave is 24 days [S1].");
    let texts: Vec<String> = chunks.iter().map(|c| c.text.clone()).collect();
    let (vecs, _) = provider
        .embed_batch(&texts, &spec, CancellationToken::new())
        .await
        .unwrap();
    let pairs: Vec<_> = chunks
        .iter()
        .map(|c| c.id.clone())
        .zip(vecs.into_iter())
        .collect();
    store.stage_embeddings(&spec_id, &pairs).unwrap();
    store
        .activate_generation(&col, &doc_id, &gen_id, chunks.len(), false)
        .unwrap();

    let snapshot: IndexSnapshot = store
        .load_index_snapshot(&spec, true, HnswParams::default())
        .unwrap();
    assert_eq!(snapshot.total_chunks(), chunks.len());
    assert!(snapshot.hnsw.is_some());

    let (qvecs, _) = provider
        .embed_batch(&["ERR-422-PDF".to_string()], &spec, CancellationToken::new())
        .await
        .unwrap();
    let search_cfg = SearchConfig {
        collection_id: Some(col),
        method: SearchMethod::Hybrid,
        top_k: 3,
        ..SearchConfig::default()
    };
    let (hits, _timings) = snapshot
        .search("ERR-422-PDF", Some(&qvecs[0]), &search_cfg)
        .unwrap();
    assert!(!hits.is_empty());

    let sources = build_context_sources(&snapshot, &hits, 2000);
    let (instructions, input) = build_prompt("What is annual leave?", &[], &sources);
    let generated = provider
        .generate(
            GenerationRequest {
                model: "mock".into(),
                instructions,
                input,
                max_output_tokens: 128,
                stream: false,
            },
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let (status, valid, invalid) = validate_citations(&generated.text, &sources);
    assert_eq!(status, AnswerStatus::Grounded);
    assert_eq!(valid, vec!["S1"]);
    assert!(invalid.is_empty());

    let app_cfg = ferrum_types::AppConfig {
        embedding_dims: 16,
        ..ferrum_types::AppConfig::default()
    };
    let prov_arc: std::sync::Arc<dyn LlmProvider> = std::sync::Arc::new(provider);
    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(2));
    let all_res = run_all_models(
        std::sync::Arc::new(snapshot),
        prov_arc,
        sem,
        &app_cfg,
        &search_cfg,
        "ERR-422-PDF",
        Some(qvecs[0].clone()),
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(all_res.len(), 4);
    for r in &all_res {
        assert!(r.error.is_none(), "unexpected error for {:?}", r.method);
        assert!(!r.hits.is_empty(), "expected hits for {:?}", r.method);
    }

    let _ = fs::remove_dir_all(&dir);
}

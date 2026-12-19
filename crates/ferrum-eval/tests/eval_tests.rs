use ferrum_eval::{load_eval_csv, run_retrieval_eval};
use ferrum_index::{HnswParams};
use ferrum_openai::{LlmProvider, MockProvider};
use ferrum_store::Store;
use ferrum_types::{AppConfig, Chunk, ChunkId, EmbeddingSpec, ExtractionStatus, PageExtraction, SearchConfig, SearchMethod};
use std::fs;
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn loads_csv_rejects_corpus_dir_and_runs_offline_eval() {
    let base = std::env::temp_dir().join("ferrum_eval_integration");
    let _ = fs::remove_dir_all(&base);
    let corpus_dir = base.join("documents");
    fs::create_dir_all(&corpus_dir).unwrap();

    let inside_csv = corpus_dir.join("leak.csv");
    fs::write(&inside_csv, "case_id,question,expected_doc,expected_page\nc1,hi,d.txt,1\n").unwrap();
    assert!(load_eval_csv(&inside_csv, &corpus_dir).is_err());

    let eval_csv = base.join("answer_key.csv");
    fs::write(
        &eval_csv,
        "case_id,question,expected_doc,expected_page,expected_answer,is_negative\n\
         c1,\"What is ERR-422-PDF?\",handbook.txt,1,\"Scan failure\",false\n\
         c2,\"What is the secret password?\",,,\"Abstain\",true\n",
    )
    .unwrap();

    let (name, digest, cases) = load_eval_csv(&eval_csv, &corpus_dir).unwrap();
    assert_eq!(cases.len(), 2);

    let mut store = Store::open_in_memory().unwrap();
    let col = store.ensure_default_collection().unwrap();
    let spec = EmbeddingSpec::openai_default("text-embedding-3-small", 8);
    let spec_id = store.get_or_create_embedding_spec(&spec).unwrap();
    let (doc_id, gen_id) = store
        .create_document_and_generation(&col, "handbook.txt", "/tmp/handbook.txt", "sha", 40, "cfg", &spec_id)
        .unwrap();

    let chunk = Chunk {
        id: ChunkId::new(),
        document_id: doc_id.clone(),
        generation_id: gen_id.clone(),
        page: Some(1),
        ordinal: 0,
        byte_start: 0,
        byte_end: 30,
        line_start: Some(1),
        line_end: Some(1),
        text: "ERR-422-PDF means scan failure".into(),
        text_hash: "h1".into(),
        token_count: 6,
    };
    store
        .stage_pages_and_chunks(
            &gen_id,
            &[PageExtraction {
                page_number: 1,
                normalized_text: chunk.text.clone(),
                status: ExtractionStatus::Extracted,
            }],
            std::slice::from_ref(&chunk),
        )
        .unwrap();

    let provider: Arc<dyn LlmProvider> = Arc::new(MockProvider::new(8, "ok"));
    let (vecs, _) = provider
        .embed_batch(std::slice::from_ref(&chunk.text), &spec, CancellationToken::new())
        .await
        .unwrap();
    store
        .stage_embeddings(&spec_id, &[(chunk.id.clone(), vecs.into_iter().next().unwrap())])
        .unwrap();
    store.activate_generation(&col, &doc_id, &gen_id, 1, false).unwrap();

    let snap = Arc::new(store.load_index_snapshot(&spec, false, HnswParams::default()).unwrap());
    let cfg = AppConfig {
        embedding_dims: 8,
        ..AppConfig::default()
    };
    let sc = SearchConfig {
        collection_id: Some(col),
        method: SearchMethod::Bm25,
        top_k: 3,
        ..SearchConfig::default()
    };

    let summary = run_retrieval_eval(
        snap,
        provider,
        Arc::new(Mutex::new(store)),
        &cfg,
        &sc,
        name,
        digest,
        &cases,
        CancellationToken::new(),
    )
    .await
    .unwrap();

    assert_eq!(summary.metrics.positive_count, 1);
    assert_eq!(summary.metrics.negative_count, 1);
    assert!((summary.metrics.recall_at_k - 1.0).abs() < 1e-9);
    assert_eq!(summary.metrics.abstention_accuracy, Some(1.0));

    let _ = fs::remove_dir_all(&base);
}

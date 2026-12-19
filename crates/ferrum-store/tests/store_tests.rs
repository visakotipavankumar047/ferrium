use ferrum_index::HnswParams;
use ferrum_store::Store;
use ferrum_types::{
    Chunk, ChunkId, EmbeddingSpec, ExtractionStatus, GenerationState, PageExtraction,
};

#[test]
fn staged_activation_delete_and_snapshot_isolation() {
    let mut store = Store::open_in_memory().unwrap();
    let col = store.ensure_default_collection().unwrap();
    let spec = EmbeddingSpec::openai_default("text-embedding-3-small", 4);
    let spec_id = store.get_or_create_embedding_spec(&spec).unwrap();

    let (doc_id, gen_id) = store
        .create_document_and_generation(
            &col,
            "policy.pdf",
            "/tmp/policy.pdf",
            "abc123",
            100,
            "cfg1",
            &spec_id,
        )
        .unwrap();

    let page = PageExtraction {
        page_number: 1,
        normalized_text: "Annual leave is 24 days.".to_string(),
        status: ExtractionStatus::Extracted,
    };
    let chunk_id = ChunkId::new();
    let chunk = Chunk {
        id: chunk_id.clone(),
        document_id: doc_id.clone(),
        generation_id: gen_id.clone(),
        page: Some(1),
        ordinal: 0,
        byte_start: 0,
        byte_end: 24,
        line_start: None,
        line_end: None,
        text: "Annual leave is 24 days.".to_string(),
        text_hash: "h1".to_string(),
        token_count: 6,
    };

    store
        .stage_pages_and_chunks(&gen_id, &[page], std::slice::from_ref(&chunk))
        .unwrap();
    store
        .stage_embeddings(&spec_id, &[(chunk_id.clone(), vec![1.0, 0.0, 0.0, 0.0])])
        .unwrap();

    // Before activation, snapshot must NOT expose staged chunks.
    let pre = store
        .load_index_snapshot(&spec, false, HnswParams::default())
        .unwrap();
    assert_eq!(pre.total_chunks(), 0);

    // Activate generation atomically.
    let state = store
        .activate_generation(&col, &doc_id, &gen_id, 1, false)
        .unwrap();
    assert_eq!(state, GenerationState::Ready);

    let post = store
        .load_index_snapshot(&spec, true, HnswParams::default())
        .unwrap();
    assert_eq!(post.total_chunks(), 1);
    assert!(post.hnsw.is_some());

    // Delete removes from active snapshot and bumps revision.
    store.delete_document(&doc_id).unwrap();
    let after_del = store
        .load_index_snapshot(&spec, false, HnswParams::default())
        .unwrap();
    assert_eq!(after_del.total_chunks(), 0);
    assert!(after_del.corpus_revision > post.corpus_revision);
}

PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS collections (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL UNIQUE,
    corpus_revision INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS documents (
    id TEXT PRIMARY KEY NOT NULL,
    collection_id TEXT NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    display_name TEXT NOT NULL,
    original_path TEXT NOT NULL,
    sha256 TEXT NOT NULL,
    file_bytes INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'current',
    effective_from TEXT,
    effective_to TEXT,
    version TEXT NOT NULL DEFAULT '1.0',
    authority TEXT NOT NULL DEFAULT 'standard',
    active_generation_id TEXT,
    deleted INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS embedding_specs (
    id TEXT PRIMARY KEY NOT NULL,
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    dims INTEGER NOT NULL CHECK (dims > 0),
    preprocessing_version INTEGER NOT NULL,
    norm_policy TEXT NOT NULL,
    UNIQUE(provider, model, dims, preprocessing_version, norm_policy)
);

CREATE TABLE IF NOT EXISTS generations (
    id TEXT PRIMARY KEY NOT NULL,
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    config_hash TEXT NOT NULL,
    embedding_spec_id TEXT NOT NULL REFERENCES embedding_specs(id),
    state TEXT NOT NULL,
    created_at TEXT NOT NULL,
    error_code TEXT
);

CREATE TABLE IF NOT EXISTS pages (
    generation_id TEXT NOT NULL REFERENCES generations(id) ON DELETE CASCADE,
    page_number INTEGER NOT NULL CHECK (page_number >= 1),
    normalized_text TEXT NOT NULL,
    extraction_status TEXT NOT NULL,
    PRIMARY KEY (generation_id, page_number)
);

CREATE TABLE IF NOT EXISTS chunks (
    id TEXT PRIMARY KEY NOT NULL,
    generation_id TEXT NOT NULL REFERENCES generations(id) ON DELETE CASCADE,
    page_number INTEGER,
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    byte_start INTEGER NOT NULL CHECK (byte_start >= 0),
    byte_end INTEGER NOT NULL CHECK (byte_end >= byte_start),
    line_start INTEGER,
    line_end INTEGER,
    text TEXT NOT NULL,
    text_hash TEXT NOT NULL,
    token_count INTEGER NOT NULL CHECK (token_count >= 0),
    UNIQUE(generation_id, ordinal)
);

CREATE TABLE IF NOT EXISTS embeddings (
    chunk_id TEXT PRIMARY KEY NOT NULL REFERENCES chunks(id) ON DELETE CASCADE,
    spec_id TEXT NOT NULL REFERENCES embedding_specs(id),
    dims INTEGER NOT NULL CHECK (dims > 0),
    vector_blob BLOB NOT NULL,
    created_at TEXT NOT NULL,
    CHECK (length(vector_blob) = dims * 4)
);

CREATE TABLE IF NOT EXISTS jobs (
    id TEXT PRIMARY KEY NOT NULL,
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    generation_id TEXT NOT NULL REFERENCES generations(id) ON DELETE CASCADE,
    stage TEXT NOT NULL,
    progress REAL NOT NULL DEFAULT 0.0,
    attempt INTEGER NOT NULL DEFAULT 1,
    warning_json TEXT NOT NULL DEFAULT '[]',
    error_code TEXT,
    error_message TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS conversations (
    id TEXT PRIMARY KEY NOT NULL,
    collection_id TEXT NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS messages (
    id TEXT PRIMARY KEY NOT NULL,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    role TEXT NOT NULL,
    body TEXT NOT NULL,
    status TEXT NOT NULL,
    citations_json TEXT NOT NULL DEFAULT '[]',
    timings_json TEXT,
    usage_json TEXT,
    method TEXT,
    request_id TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS retrieval_runs (
    id TEXT PRIMARY KEY NOT NULL,
    message_id TEXT REFERENCES messages(id) ON DELETE SET NULL,
    collection_id TEXT NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    query TEXT NOT NULL,
    method TEXT NOT NULL,
    config_json TEXT NOT NULL,
    timing_json TEXT NOT NULL,
    usage_json TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS retrieval_hits (
    run_id TEXT NOT NULL REFERENCES retrieval_runs(id) ON DELETE CASCADE,
    chunk_id TEXT REFERENCES chunks(id) ON DELETE SET NULL,
    source_snapshot_json TEXT NOT NULL,
    dense_score REAL,
    sparse_score REAL,
    fused_score REAL NOT NULL,
    dense_rank INTEGER,
    sparse_rank INTEGER,
    final_rank INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS eval_runs (
    id TEXT PRIMARY KEY NOT NULL,
    dataset_name TEXT NOT NULL,
    dataset_digest TEXT NOT NULL,
    config_json TEXT NOT NULL,
    environment_json TEXT NOT NULL,
    metrics_json TEXT NOT NULL,
    state TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS eval_cases (
    run_id TEXT NOT NULL REFERENCES eval_runs(id) ON DELETE CASCADE,
    case_id TEXT NOT NULL,
    expected_sources_json TEXT NOT NULL,
    hits_json TEXT NOT NULL,
    answer_status TEXT,
    metrics_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY NOT NULL,
    value_json TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_documents_collection_status ON documents(collection_id, status);
CREATE INDEX IF NOT EXISTS idx_documents_collection_sha ON documents(collection_id, sha256);
CREATE INDEX IF NOT EXISTS idx_generations_doc_state ON generations(document_id, state);
CREATE INDEX IF NOT EXISTS idx_chunks_gen_ordinal ON chunks(generation_id, ordinal);
CREATE INDEX IF NOT EXISTS idx_chunks_text_hash ON chunks(text_hash);
CREATE INDEX IF NOT EXISTS idx_retrieval_hits_run_rank ON retrieval_hits(run_id, final_rank);
CREATE INDEX IF NOT EXISTS idx_messages_conv_created ON messages(conversation_id, created_at);

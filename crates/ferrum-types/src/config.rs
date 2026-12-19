use crate::{ChunkConfig, FerrumError, SearchConfig, SearchMethod};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub app_name: String,
    pub openai_base_url: String,
    pub embedding_model: String,
    pub embedding_dims: usize,
    pub generation_model: String,
    pub max_output_tokens: u32,
    pub database_path: PathBuf,
    pub documents_path: PathBuf,
    pub vector_index_path: PathBuf,
    pub cache_path: PathBuf,
    pub log_directory: PathBuf,
    pub chunk: ChunkConfig,
    pub max_file_size_mb: u64,
    pub max_pdf_pages: usize,
    pub embedding_batch_size: usize,
    pub search: SearchConfig,
    pub hnsw_m: usize,
    pub hnsw_m0: usize,
    pub hnsw_ef_construction: usize,
    pub connect_timeout_secs: u64,
    pub request_timeout_secs: u64,
    pub stream_idle_timeout_secs: u64,
    pub max_retries: u32,
    pub max_concurrent_requests: usize,
    pub enable_embedding_cache: bool,
    pub enable_streaming: bool,
    pub enable_hnsw: bool,
    pub enable_hybrid_search: bool,
    pub dark_mode: bool,
    pub ui_zoom: f32,
}

impl Default for AppConfig {
    fn default() -> Self {
        let base = default_workspace_root();
        Self {
            app_name: "Ferrum".to_string(),
            openai_base_url: "https://api.openai.com/v1".to_string(),
            embedding_model: "text-embedding-3-small".to_string(),
            embedding_dims: 1536,
            generation_model: "gpt-4.1-mini".to_string(),
            max_output_tokens: 2048,
            database_path: base.join("data/ferrum.db"),
            documents_path: base.join("data/documents"),
            vector_index_path: base.join("data/indexes"),
            cache_path: base.join("data/cache"),
            log_directory: base.join("logs"),
            chunk: ChunkConfig::default(),
            max_file_size_mb: 50,
            max_pdf_pages: 500,
            embedding_batch_size: 32,
            search: SearchConfig::default(),
            hnsw_m: 16,
            hnsw_m0: 32,
            hnsw_ef_construction: 200,
            connect_timeout_secs: 10,
            request_timeout_secs: 60,
            stream_idle_timeout_secs: 30,
            max_retries: 2,
            max_concurrent_requests: 2,
            enable_embedding_cache: true,
            enable_streaming: false,
            enable_hnsw: false,
            enable_hybrid_search: false,
            dark_mode: true,
            ui_zoom: 1.0,
        }
    }
}

impl AppConfig {
    /// Returns macOS `~/Library/Application Support/Ferrum` when running from a `.app` bundle
    /// or Finder (`cwd == /`), or `None` when running from a local project directory.
    pub fn macos_app_support_dir() -> Option<PathBuf> {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        Some(home.join("Library/Application Support/Ferrum"))
    }

    pub fn from_env() -> Self {
        let mut cfg = Self::default();
        if let Ok(v) = std::env::var("APP_NAME")
            && !v.trim().is_empty()
        {
            cfg.app_name = v;
        }
        if let Ok(v) = std::env::var("OPENAI_BASE_URL")
            && !v.trim().is_empty()
        {
            cfg.openai_base_url = v.trim_end_matches('/').to_string();
        }
        if let Ok(v) = std::env::var("OPENAI_EMBEDDING_MODEL")
            && !v.trim().is_empty()
        {
            cfg.embedding_model = v;
        }
        if let Some(v) = env_parse("OPENAI_EMBEDDING_DIMENSIONS") {
            cfg.embedding_dims = v;
        }
        if let Ok(v) = std::env::var("OPENAI_GENERATION_MODEL") {
            cfg.generation_model = v.trim().to_string();
        }
        if let Some(v) = env_parse("OPENAI_MAX_OUTPUT_TOKENS") {
            cfg.max_output_tokens = v;
        }
        if let Ok(v) = std::env::var("DATABASE_PATH")
            && !v.trim().is_empty()
        {
            cfg.database_path = PathBuf::from(v);
        }
        if let Ok(v) = std::env::var("DOCUMENTS_PATH")
            && !v.trim().is_empty()
        {
            cfg.documents_path = PathBuf::from(v);
        }
        if let Ok(v) = std::env::var("VECTOR_INDEX_PATH")
            && !v.trim().is_empty()
        {
            cfg.vector_index_path = PathBuf::from(v);
        }
        if let Ok(v) = std::env::var("CACHE_PATH")
            && !v.trim().is_empty()
        {
            cfg.cache_path = PathBuf::from(v);
        }
        if let Ok(v) = std::env::var("LOG_DIRECTORY")
            && !v.trim().is_empty()
        {
            cfg.log_directory = PathBuf::from(v);
        }
        if let Some(v) = env_parse("CHUNK_SIZE") {
            cfg.chunk.target_tokens = v;
        }
        if let Some(v) = env_parse("CHUNK_OVERLAP") {
            cfg.chunk.overlap_tokens = v;
        }
        if let Some(v) = env_parse("MAX_CHUNK_SIZE") {
            cfg.chunk.max_tokens = v;
        }
        if let Some(v) = env_parse("MAX_FILE_SIZE_MB") {
            cfg.max_file_size_mb = v;
        }
        if let Some(v) = env_parse("MAX_PDF_PAGES") {
            cfg.max_pdf_pages = v;
        }
        if let Some(v) = env_parse("EMBEDDING_BATCH_SIZE") {
            cfg.embedding_batch_size = v;
        }
        if let Ok(v) = std::env::var("RETRIEVAL_METHOD") {
            cfg.search.method = SearchMethod::from_str_opt(&v);
        }
        if let Some(v) = env_parse("TOP_K") {
            cfg.search.top_k = v;
        }
        if let Some(v) = env_parse("DENSE_CANDIDATES") {
            cfg.search.dense_candidates = v;
        }
        if let Some(v) = env_parse("SPARSE_CANDIDATES") {
            cfg.search.sparse_candidates = v;
        }
        if let Some(v) = env_parse("CONTEXT_TOKEN_BUDGET") {
            cfg.search.context_token_budget = v;
        }
        if let Some(v) = env_parse("HNSW_M") {
            cfg.hnsw_m = v;
        }
        if let Some(v) = env_parse("HNSW_M0") {
            cfg.hnsw_m0 = v;
        }
        if let Some(v) = env_parse("HNSW_EF_CONSTRUCTION") {
            cfg.hnsw_ef_construction = v;
        }
        if let Some(v) = env_parse("HNSW_EF_SEARCH") {
            cfg.search.hnsw_ef_search = v;
        }
        if let Some(v) = env_parse("BM25_K1") {
            cfg.search.bm25_k1 = v;
        }
        if let Some(v) = env_parse("BM25_B") {
            cfg.search.bm25_b = v;
        }
        if let Some(v) = env_parse("RRF_K") {
            cfg.search.rrf_k = v;
        }
        if let Some(v) = env_parse("RRF_DENSE_WEIGHT") {
            cfg.search.rrf_dense_weight = v;
        }
        if let Some(v) = env_parse("RRF_SPARSE_WEIGHT") {
            cfg.search.rrf_sparse_weight = v;
        }
        if let Some(v) = env_bool("MMR_ENABLED") {
            cfg.search.mmr_enabled = v;
        }
        if let Some(v) = env_parse("MMR_LAMBDA") {
            cfg.search.mmr_lambda = v;
        }
        if let Some(v) = env_parse("CONNECT_TIMEOUT_SECS") {
            cfg.connect_timeout_secs = v;
        }
        if let Some(v) = env_parse("REQUEST_TIMEOUT_SECS") {
            cfg.request_timeout_secs = v;
        }
        if let Some(v) = env_parse("STREAM_IDLE_TIMEOUT_SECS") {
            cfg.stream_idle_timeout_secs = v;
        }
        if let Some(v) = env_parse("MAX_RETRIES") {
            cfg.max_retries = v;
        }
        if let Some(v) = env_parse("MAX_CONCURRENT_REQUESTS") {
            cfg.max_concurrent_requests = v;
        }
        if let Some(v) = env_bool("ENABLE_EMBEDDING_CACHE") {
            cfg.enable_embedding_cache = v;
        }
        if let Some(v) = env_bool("ENABLE_STREAMING") {
            cfg.enable_streaming = v;
        }
        if let Some(v) = env_bool("ENABLE_HNSW") {
            cfg.enable_hnsw = v;
        }
        if let Some(v) = env_bool("ENABLE_HYBRID_SEARCH") {
            cfg.enable_hybrid_search = v;
        }
        cfg
    }

    pub fn validate(&self) -> Result<(), FerrumError> {
        self.chunk.validate()?;
        if self.embedding_dims == 0 {
            return Err(FerrumError::InvalidConfig(
                "embedding_dims must be > 0".into(),
            ));
        }
        if self.search.top_k == 0 {
            return Err(FerrumError::InvalidConfig("top_k must be > 0".into()));
        }
        if !(0.0..=1.0).contains(&self.search.bm25_b) {
            return Err(FerrumError::InvalidConfig(
                "bm25_b must be in [0, 1]".into(),
            ));
        }
        if self.search.bm25_k1 <= 0.0 {
            return Err(FerrumError::InvalidConfig("bm25_k1 must be > 0".into()));
        }
        if !(0.0..=1.0).contains(&self.search.mmr_lambda) {
            return Err(FerrumError::InvalidConfig(
                "mmr_lambda must be in [0, 1]".into(),
            ));
        }
        if self.hnsw_m < 2 {
            return Err(FerrumError::InvalidConfig("hnsw_m must be >= 2".into()));
        }
        if self.hnsw_ef_construction < self.hnsw_m {
            return Err(FerrumError::InvalidConfig(
                "hnsw_ef_construction must be >= hnsw_m".into(),
            ));
        }
        if self.search.hnsw_ef_search < self.search.dense_candidates {
            return Err(FerrumError::InvalidConfig(
                "hnsw_ef_search must be >= dense_candidates".into(),
            ));
        }
        Ok(())
    }
}

fn default_workspace_root() -> PathBuf {
    let in_bundle = std::env::current_exe()
        .ok()
        .is_some_and(|p| p.to_string_lossy().contains(".app/Contents/MacOS"));
    let cwd_is_root = std::env::current_dir()
        .ok()
        .is_some_and(|p| p == std::path::Path::new("/"));

    if (in_bundle || cwd_is_root)
        && let Some(dir) = AppConfig::macos_app_support_dir()
    {
        return dir;
    }
    PathBuf::from(".")
}

fn env_parse<T: std::str::FromStr>(key: &str) -> Option<T> {
    std::env::var(key).ok()?.trim().parse().ok()
}

fn env_bool(key: &str) -> Option<bool> {
    match std::env::var(key).ok()?.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Some(true),
        "false" | "0" | "no" => Some(false),
        _ => None,
    }
}

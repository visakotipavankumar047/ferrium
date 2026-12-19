use crate::{ChunkId, CollectionId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SearchMethod {
    Exact,
    Hnsw,
    Bm25,
    Hybrid,
}

impl SearchMethod {
    pub const ALL: [SearchMethod; 4] = [
        SearchMethod::Exact,
        SearchMethod::Hnsw,
        SearchMethod::Bm25,
        SearchMethod::Hybrid,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Hnsw => "hnsw",
            Self::Bm25 => "bm25",
            Self::Hybrid => "hybrid",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Exact => "Exact KNN",
            Self::Hnsw => "HNSW ANN",
            Self::Bm25 => "BM25 Sparse",
            Self::Hybrid => "Hybrid RRF",
        }
    }

    pub fn from_str_opt(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "hnsw" => Self::Hnsw,
            "bm25" => Self::Bm25,
            "hybrid" => Self::Hybrid,
            _ => Self::Exact,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchConfig {
    pub collection_id: Option<CollectionId>,
    pub method: SearchMethod,
    pub top_k: usize,
    pub dense_candidates: usize,
    pub sparse_candidates: usize,
    pub hnsw_ef_search: usize,
    pub bm25_k1: f32,
    pub bm25_b: f32,
    pub rrf_k: f32,
    pub rrf_dense_weight: f32,
    pub rrf_sparse_weight: f32,
    pub mmr_enabled: bool,
    pub mmr_lambda: f32,
    pub context_token_budget: usize,
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            collection_id: None,
            method: SearchMethod::Exact,
            top_k: 6,
            dense_candidates: 20,
            sparse_candidates: 20,
            hnsw_ef_search: 64,
            bm25_k1: 1.2,
            bm25_b: 0.75,
            rrf_k: 60.0,
            rrf_dense_weight: 1.0,
            rrf_sparse_weight: 1.0,
            mmr_enabled: false,
            mmr_lambda: 0.75,
            context_token_budget: 6000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RankedHit {
    pub chunk_id: ChunkId,
    pub score: f32,
    pub dense_rank: Option<usize>,
    pub sparse_rank: Option<usize>,
    pub dense_score: Option<f32>,
    pub sparse_score: Option<f32>,
    pub method: SearchMethod,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RetrievalTimings {
    pub query_embed_ms: f64,
    pub dense_ms: f64,
    pub sparse_ms: f64,
    pub fusion_ms: f64,
    pub rerank_ms: f64,
    pub context_ms: f64,
    pub local_retrieval_ms: f64,
    pub generation_ms: f64,
    pub total_ms: f64,
    pub used_bm25_fallback: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelComparisonResult {
    pub method: SearchMethod,
    pub hits: Vec<crate::SourceCitation>,
    pub timings: RetrievalTimings,
    pub error: Option<String>,
}

use crate::dense::DenseFlatIndex;
use crate::fusion::rrf_fuse;
use crate::hnsw::HnswIndex;
use crate::mmr::mmr_rerank;
use crate::sparse::Bm25Index;
use ferrum_types::{
    Chunk, ChunkId, CollectionId, DocumentStatus, FerrumError, RankedHit, RetrievalTimings,
    SearchConfig, SearchMethod,
};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct SnapshotChunkMeta {
    pub chunk: Chunk,
    pub document_title: String,
    pub original_path: String,
    pub collection_id: CollectionId,
    pub document_status: DocumentStatus,
    pub version: String,
    pub effective_from: Option<String>,
    pub effective_to: Option<String>,
}

/// Immutable in-memory retrieval snapshot shared safely across concurrent queries via Arc.
#[derive(Debug)]
pub struct IndexSnapshot {
    pub corpus_revision: u64,
    pub dense: DenseFlatIndex,
    pub hnsw: Option<HnswIndex>,
    pub bm25: Bm25Index,
    pub chunks: HashMap<ChunkId, SnapshotChunkMeta>,
    pub collection_chunks: HashMap<CollectionId, HashSet<ChunkId>>,
}

impl IndexSnapshot {
    pub fn total_chunks(&self) -> usize {
        self.chunks.len()
    }

    pub fn eligible_for(&self, collection_id: Option<&CollectionId>) -> Option<&HashSet<ChunkId>> {
        collection_id.and_then(|cid| self.collection_chunks.get(cid))
    }

    pub fn search(
        &self,
        query_text: &str,
        query_vec: Option<&[f32]>,
        cfg: &SearchConfig,
    ) -> Result<(Vec<RankedHit>, RetrievalTimings), FerrumError> {
        let mut timings = RetrievalTimings::default();
        let t_local = Instant::now();

        let eligible_empty = HashSet::new();
        let eligible = match cfg.collection_id.as_ref() {
            Some(cid) => Some(self.collection_chunks.get(cid).unwrap_or(&eligible_empty)),
            None => None,
        };

        let candidate_k = if cfg.mmr_enabled {
            cfg.top_k.max(cfg.dense_candidates)
        } else {
            cfg.top_k
        };

        let mut hits = match cfg.method {
            SearchMethod::Exact => {
                let qv = query_vec.ok_or_else(|| {
                    FerrumError::ProviderUnavailable(
                        "dense query vector required for Exact KNN".into(),
                    )
                })?;
                let t = Instant::now();
                let res = self.dense.exact_top_k(qv, eligible, candidate_k)?;
                timings.dense_ms = t.elapsed().as_secs_f64() * 1000.0;
                res
            }
            SearchMethod::Hnsw => {
                let qv = query_vec.ok_or_else(|| {
                    FerrumError::ProviderUnavailable(
                        "dense query vector required for HNSW search".into(),
                    )
                })?;
                let t = Instant::now();
                let res = if let Some(hnsw) = &self.hnsw {
                    hnsw.search(&self.dense, qv, eligible, candidate_k, cfg.hnsw_ef_search)?
                } else {
                    let mut exact = self.dense.exact_top_k(qv, eligible, candidate_k)?;
                    for h in &mut exact {
                        h.method = SearchMethod::Exact;
                    }
                    exact
                };
                timings.dense_ms = t.elapsed().as_secs_f64() * 1000.0;
                res
            }
            SearchMethod::Bm25 => {
                let t = Instant::now();
                let res = self.bm25.search(
                    query_text,
                    eligible,
                    candidate_k,
                    cfg.bm25_k1,
                    cfg.bm25_b,
                );
                timings.sparse_ms = t.elapsed().as_secs_f64() * 1000.0;
                res
            }
            SearchMethod::Hybrid => {
                let td = Instant::now();
                let dense_hits = if let Some(qv) = query_vec {
                    if let Some(hnsw) = &self.hnsw {
                        hnsw.search(
                            &self.dense,
                            qv,
                            eligible,
                            cfg.dense_candidates,
                            cfg.hnsw_ef_search,
                        )?
                    } else {
                        self.dense
                            .exact_top_k(qv, eligible, cfg.dense_candidates)?
                    }
                } else {
                    timings.used_bm25_fallback = true;
                    Vec::new()
                };
                timings.dense_ms = td.elapsed().as_secs_f64() * 1000.0;

                let ts = Instant::now();
                let sparse_hits = self.bm25.search(
                    query_text,
                    eligible,
                    cfg.sparse_candidates,
                    cfg.bm25_k1,
                    cfg.bm25_b,
                );
                timings.sparse_ms = ts.elapsed().as_secs_f64() * 1000.0;

                let tf = Instant::now();
                let fused = if timings.used_bm25_fallback {
                    sparse_hits
                } else {
                    rrf_fuse(
                        &dense_hits,
                        &sparse_hits,
                        cfg.rrf_k,
                        cfg.rrf_dense_weight,
                        cfg.rrf_sparse_weight,
                        candidate_k,
                    )
                };
                timings.fusion_ms = tf.elapsed().as_secs_f64() * 1000.0;
                fused
            }
        };

        if cfg.mmr_enabled && hits.len() > 1 {
            let tr = Instant::now();
            hits = mmr_rerank(&hits, &self.dense, cfg.mmr_lambda, cfg.top_k);
            timings.rerank_ms = tr.elapsed().as_secs_f64() * 1000.0;
        } else {
            hits.truncate(cfg.top_k);
        }

        timings.local_retrieval_ms = t_local.elapsed().as_secs_f64() * 1000.0;
        Ok((hits, timings))
    }
}

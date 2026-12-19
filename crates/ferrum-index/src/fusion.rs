use ferrum_types::{ChunkId, RankedHit, SearchMethod};
use std::collections::HashMap;

struct FusedAcc {
    score: f64,
    dense_rank: Option<usize>,
    sparse_rank: Option<usize>,
    dense_score: Option<f32>,
    sparse_score: Option<f32>,
}

/// Reciprocal Rank Fusion: RRF(d) = sum_j w_j / (c + rank_j(d)) with 1-based ranks.
pub fn rrf_fuse(
    dense: &[RankedHit],
    sparse: &[RankedHit],
    c: f32,
    w_dense: f32,
    w_sparse: f32,
    top_k: usize,
) -> Vec<RankedHit> {
    if top_k == 0 {
        return Vec::new();
    }
    let c = f64::from(c.max(1.0));
    let wd = f64::from(w_dense.max(0.0));
    let ws = f64::from(w_sparse.max(0.0));

    let mut acc: HashMap<ChunkId, FusedAcc> = HashMap::new();

    for (idx, hit) in deduplicated(dense).into_iter().enumerate() {
        let rank = idx + 1;
        let contrib = wd / (c + rank as f64);
        let entry = acc.entry(hit.chunk_id.clone()).or_insert(FusedAcc {
            score: 0.0,
            dense_rank: None,
            sparse_rank: None,
            dense_score: None,
            sparse_score: None,
        });
        entry.score += contrib;
        entry.dense_rank = Some(rank);
        entry.dense_score = hit.dense_score.or(Some(hit.score));
    }

    for (idx, hit) in deduplicated(sparse).into_iter().enumerate() {
        let rank = idx + 1;
        let contrib = ws / (c + rank as f64);
        let entry = acc.entry(hit.chunk_id.clone()).or_insert(FusedAcc {
            score: 0.0,
            dense_rank: None,
            sparse_rank: None,
            dense_score: None,
            sparse_score: None,
        });
        entry.score += contrib;
        entry.sparse_rank = Some(rank);
        entry.sparse_score = hit.sparse_score.or(Some(hit.score));
    }

    let mut items: Vec<(ChunkId, FusedAcc)> = acc.into_iter().collect();
    items.sort_by(|(id_a, a), (id_b, b)| {
        (b.score as f32)
            .total_cmp(&(a.score as f32))
            .then_with(|| id_a.cmp(id_b))
    });
    items.truncate(top_k);

    items
        .into_iter()
        .map(|(chunk_id, f)| RankedHit {
            chunk_id,
            score: f.score as f32,
            dense_rank: f.dense_rank,
            sparse_rank: f.sparse_rank,
            dense_score: f.dense_score,
            sparse_score: f.sparse_score,
            method: SearchMethod::Hybrid,
        })
        .collect()
}

fn deduplicated(hits: &[RankedHit]) -> Vec<&RankedHit> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(hits.len());
    for h in hits {
        if seen.insert(&h.chunk_id) {
            out.push(h);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rrf_matches_prd_worked_example() {
        let a = ChunkId::from_string("A");
        let b = ChunkId::from_string("B");
        let c = ChunkId::from_string("C");
        let mk = |id: &ChunkId, s: f32| RankedHit {
            chunk_id: id.clone(),
            score: s,
            dense_rank: None,
            sparse_rank: None,
            dense_score: None,
            sparse_score: None,
            method: SearchMethod::Exact,
        };
        let dense = vec![mk(&a, 0.9), mk(&b, 0.8)];
        let sparse = vec![mk(&c, 5.0), mk(&b, 2.0), mk(&a, 1.0)];
        let fused = rrf_fuse(&dense, &sparse, 60.0, 1.0, 1.0, 3);
        assert_eq!(fused[0].chunk_id, a);
        assert!((fused[0].score - (1.0 / 61.0 + 1.0 / 63.0)).abs() < 1e-6);
    }
}

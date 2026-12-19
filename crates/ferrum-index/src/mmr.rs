use crate::dense::{DenseFlatIndex, dot_normalized};
use ferrum_types::RankedHit;
use std::cmp::Ordering;

/// Maximal Marginal Relevance reranking in O(k * C * d) using a per-candidate max-similarity cache.
pub fn mmr_rerank(
    candidates: &[RankedHit],
    dense: &DenseFlatIndex,
    lambda: f32,
    k: usize,
) -> Vec<RankedHit> {
    if k == 0 || candidates.is_empty() {
        return Vec::new();
    }
    let lambda = lambda.clamp(0.0, 1.0);
    let n = candidates.len();
    let target = k.min(n);

    // Map scores to [0, 1]: dense cosine uses (score+1)/2; sparse/hybrid uses min-max normalized score.
    let min_s = candidates
        .iter()
        .map(|c| c.score)
        .fold(f32::INFINITY, f32::min);
    let max_s = candidates
        .iter()
        .map(|c| c.score)
        .fold(f32::NEG_INFINITY, f32::max);
    let span = (max_s - min_s).max(1e-9);

    let relevance: Vec<f32> = candidates
        .iter()
        .map(|c| {
            if let Some(ds) = c.dense_score
                && c.sparse_score.is_none()
            {
                ((ds + 1.0) * 0.5).clamp(0.0, 1.0)
            } else if (max_s - min_s).abs() < 1e-9 {
                1.0
            } else {
                ((c.score - min_s) / span).clamp(0.0, 1.0)
            }
        })
        .collect();

    let vecs: Vec<Option<&[f32]>> = candidates
        .iter()
        .map(|c| dense.vector_of(&c.chunk_id))
        .collect();

    let mut chosen = vec![false; n];
    let mut max_redundancy = vec![0.0_f32; n];
    let mut selected = Vec::with_capacity(target);

    for step in 0..target {
        let mut best_idx: Option<usize> = None;
        let mut best_val = f32::NEG_INFINITY;

        for i in 0..n {
            if chosen[i] {
                continue;
            }
            let val = if step == 0 {
                relevance[i]
            } else {
                lambda * relevance[i] - (1.0 - lambda) * max_redundancy[i]
            };
            let better = match best_idx {
                None => true,
                Some(bi) => {
                    val.total_cmp(&best_val) == Ordering::Greater
                        || (val.total_cmp(&best_val) == Ordering::Equal
                            && candidates[i].chunk_id < candidates[bi].chunk_id)
                }
            };
            if better {
                best_val = val;
                best_idx = Some(i);
            }
        }

        let Some(picked) = best_idx else {
            break;
        };
        chosen[picked] = true;
        selected.push(candidates[picked].clone());

        if let Some(vp) = vecs[picked] {
            for i in 0..n {
                if chosen[i] {
                    continue;
                }
                if let Some(vi) = vecs[i] {
                    let sim = ((dot_normalized(vi, vp) + 1.0) * 0.5).clamp(0.0, 1.0);
                    if sim > max_redundancy[i] {
                        max_redundancy[i] = sim;
                    }
                }
            }
        }
    }

    selected
}

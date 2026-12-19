use super::graph::HnswIndex;
use crate::dense::{DenseFlatIndex, dot_normalized, normalize_l2};
use ferrum_types::{ChunkId, FerrumError, RankedHit, SearchMethod};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashSet};

#[derive(Clone, Copy, Debug)]
pub(crate) struct NearCandidate {
    pub dist: f32,
    pub id: usize,
}

impl PartialEq for NearCandidate {
    fn eq(&self, other: &Self) -> bool {
        self.dist.total_cmp(&other.dist) == Ordering::Equal && self.id == other.id
    }
}
impl Eq for NearCandidate {}
impl Ord for NearCandidate {
    fn cmp(&self, other: &Self) -> Ordering {
        // Min-heap by distance (nearest on top).
        other
            .dist
            .total_cmp(&self.dist)
            .then_with(|| other.id.cmp(&self.id))
    }
}
impl PartialOrd for NearCandidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FarCandidate {
    pub dist: f32,
    pub id: usize,
}

impl PartialEq for FarCandidate {
    fn eq(&self, other: &Self) -> bool {
        self.dist.total_cmp(&other.dist) == Ordering::Equal && self.id == other.id
    }
}
impl Eq for FarCandidate {}
impl Ord for FarCandidate {
    fn cmp(&self, other: &Self) -> Ordering {
        // Max-heap by distance (worst/furthest on top).
        self.dist
            .total_cmp(&other.dist)
            .then_with(|| self.id.cmp(&other.id))
    }
}
impl PartialOrd for FarCandidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[inline]
pub(crate) fn cosine_dist(a: &[f32], b: &[f32]) -> f32 {
    (1.0 - dot_normalized(a, b)).clamp(0.0, 2.0)
}

impl HnswIndex {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn search_layer(
        &self,
        dense: &DenseFlatIndex,
        query: &[f32],
        entry_points: &[usize],
        ef: usize,
        level: usize,
        visited: &mut Vec<u32>,
        epoch: &mut u32,
    ) -> Vec<NearCandidate> {
        if entry_points.is_empty() || ef == 0 {
            return Vec::new();
        }
        *epoch = epoch.wrapping_add(1);
        if *epoch == 0 {
            visited.fill(0);
            *epoch = 1;
        }
        if visited.len() < self.nodes.len() {
            visited.resize(self.nodes.len(), 0);
        }
        let cur_epoch = *epoch;

        let mut candidates = BinaryHeap::<NearCandidate>::new();
        let mut results = BinaryHeap::<FarCandidate>::new();

        for &ep in entry_points {
            if ep >= self.nodes.len() || visited[ep] == cur_epoch {
                continue;
            }
            visited[ep] = cur_epoch;
            let dist = cosine_dist(query, dense.vector_at(ep));
            candidates.push(NearCandidate { dist, id: ep });
            results.push(FarCandidate { dist, id: ep });
            if results.len() > ef {
                results.pop();
            }
        }

        while let Some(c) = candidates.pop() {
            if let Some(worst) = results.peek()
                && results.len() >= ef
                && c.dist.total_cmp(&worst.dist) == Ordering::Greater
            {
                break;
            }
            let Some(neighbors) = self.nodes[c.id].neighbors.get(level) else {
                continue;
            };
            for &n in neighbors {
                if n >= self.nodes.len() || visited[n] == cur_epoch {
                    continue;
                }
                visited[n] = cur_epoch;
                let dn = cosine_dist(query, dense.vector_at(n));
                let should_push = results.len() < ef
                    || results
                        .peek()
                        .is_some_and(|w| dn.total_cmp(&w.dist) == Ordering::Less);
                if should_push {
                    candidates.push(NearCandidate { dist: dn, id: n });
                    results.push(FarCandidate { dist: dn, id: n });
                    if results.len() > ef {
                        results.pop();
                    }
                }
            }
        }

        let mut out: Vec<NearCandidate> = results
            .into_iter()
            .map(|f| NearCandidate {
                dist: f.dist,
                id: f.id,
            })
            .collect();
        out.sort_by(|a, b| a.dist.total_cmp(&b.dist).then_with(|| a.id.cmp(&b.id)));
        out
    }

    pub fn search(
        &self,
        dense: &DenseFlatIndex,
        query: &[f32],
        eligible: Option<&HashSet<ChunkId>>,
        k: usize,
        ef_search: usize,
    ) -> Result<Vec<RankedHit>, FerrumError> {
        if k == 0 || self.nodes.is_empty() {
            return Ok(Vec::new());
        }
        if query.len() != self.spec.dims {
            return Err(FerrumError::EmbeddingSpecMismatch(format!(
                "query has {} dims, expected {}",
                query.len(),
                self.spec.dims
            )));
        }

        // For narrow filters, exact scan over eligible set is faster and avoids sparse-graph misses.
        if let Some(allowed) = eligible
            && allowed.len() * 4 < self.active_count().max(1)
        {
            let mut hits = dense.exact_top_k(query, Some(allowed), k)?;
            for hit in &mut hits {
                hit.method = SearchMethod::Hnsw;
            }
            return Ok(hits);
        }

        let Some(mut curr) = self.entry_point else {
            return Ok(Vec::new());
        };
        let q = normalize_l2(query)?;
        let mut visited = vec![0u32; self.nodes.len()];
        let mut epoch = 0u32;

        for level in (1..=self.max_level).rev() {
            let best = self.search_layer(dense, &q, &[curr], 1, level, &mut visited, &mut epoch);
            if let Some(top) = best.first() {
                curr = top.id;
            }
        }

        let ef = ef_search.max(k);
        let candidates = self.search_layer(dense, &q, &[curr], ef, 0, &mut visited, &mut epoch);

        let mut ranked: Vec<(f32, ChunkId)> = Vec::new();
        for cand in candidates {
            let node = &self.nodes[cand.id];
            if node.deleted {
                continue;
            }
            if let Some(allowed) = eligible
                && !allowed.contains(&node.chunk_id)
            {
                continue;
            }
            let sim = (1.0 - cand.dist).clamp(-1.0, 1.0);
            ranked.push((sim, node.chunk_id.clone()));
        }

        ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        ranked.truncate(k);

        Ok(ranked
            .into_iter()
            .enumerate()
            .map(|(rank, (score, chunk_id))| RankedHit {
                chunk_id,
                score,
                dense_rank: Some(rank + 1),
                sparse_rank: None,
                dense_score: Some(score),
                sparse_score: None,
                method: SearchMethod::Hnsw,
            })
            .collect())
    }
}

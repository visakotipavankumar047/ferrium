use super::graph::{HnswIndex, HnswNode, HnswParams};
use super::search::{NearCandidate, cosine_dist};
use crate::dense::DenseFlatIndex;
use ferrum_types::FerrumError;
use std::cmp::Ordering;

impl HnswIndex {
    /// Builds an HNSW graph sequentially from all rows in `dense` for reproducible seeded recall.
    pub fn build_from_flat(
        dense: &DenseFlatIndex,
        params: HnswParams,
        corpus_revision: u64,
    ) -> Result<Self, FerrumError> {
        if params.m < 2 || params.ef_construction < params.m {
            return Err(FerrumError::InvalidConfig(
                "HNSW requires M >= 2 and efConstruction >= M".into(),
            ));
        }

        let mut index = Self::new(dense.spec.clone(), params, corpus_revision);
        let mut visited = vec![0u32; dense.len()];
        let mut epoch = 0u32;

        for row in 0..dense.len() {
            index.insert_row(dense, row, &mut visited, &mut epoch);
        }
        Ok(index)
    }

    fn insert_row(
        &mut self,
        dense: &DenseFlatIndex,
        row: usize,
        visited: &mut Vec<u32>,
        epoch: &mut u32,
    ) {
        let level = self.sample_level();
        let node_id = self.nodes.len();
        let chunk_id = dense.chunk_id_at(row).clone();
        self.nodes.push(HnswNode {
            chunk_id,
            max_level: level,
            neighbors: vec![Vec::new(); level + 1],
            deleted: false,
        });

        let Some(mut curr) = self.entry_point else {
            self.entry_point = Some(node_id);
            self.max_level = level;
            return;
        };

        let query = dense.vector_at(row);

        // Greedy descent on upper layers > level.
        for lc in (level + 1..=self.max_level).rev() {
            let best = self.search_layer(dense, query, &[curr], 1, lc, visited, epoch);
            if let Some(top) = best.first() {
                curr = top.id;
            }
        }

        let mut entry = vec![curr];
        let top_connect = level.min(self.max_level);
        for lc in (0..=top_connect).rev() {
            let candidates = self.search_layer(
                dense,
                query,
                &entry,
                self.params.ef_construction,
                lc,
                visited,
                epoch,
            );
            let max_deg = if lc == 0 {
                self.params.m0
            } else {
                self.params.m
            };
            let selected = self.select_neighbors_heuristic(dense, query, &candidates, max_deg);

            self.nodes[node_id].neighbors[lc].clone_from(&selected);

            for &nb in &selected {
                if nb == node_id {
                    continue;
                }
                if !self.nodes[nb].neighbors[lc].contains(&node_id) {
                    self.nodes[nb].neighbors[lc].push(node_id);
                }
                if self.nodes[nb].neighbors[lc].len() > max_deg {
                    let nb_vec = dense.vector_at(nb);
                    let mut nb_cands: Vec<NearCandidate> = self.nodes[nb].neighbors[lc]
                        .iter()
                        .map(|&other| NearCandidate {
                            dist: cosine_dist(nb_vec, dense.vector_at(other)),
                            id: other,
                        })
                        .collect();
                    nb_cands.sort_by(|a, b| a.dist.total_cmp(&b.dist).then_with(|| a.id.cmp(&b.id)));
                    let pruned = self.select_neighbors_heuristic(dense, nb_vec, &nb_cands, max_deg);
                    self.nodes[nb].neighbors[lc] = pruned;
                }
            }

            if !candidates.is_empty() {
                entry = candidates.iter().take(1).map(|c| c.id).collect();
            }
        }

        if level > self.max_level {
            self.max_level = level;
            self.entry_point = Some(node_id);
        }
    }

    fn select_neighbors_heuristic(
        &self,
        dense: &DenseFlatIndex,
        query: &[f32],
        candidates: &[NearCandidate],
        max_neighbors: usize,
    ) -> Vec<usize> {
        let mut sorted = candidates.to_vec();
        sorted.sort_by(|a, b| a.dist.total_cmp(&b.dist).then_with(|| a.id.cmp(&b.id)));

        let mut selected: Vec<usize> = Vec::with_capacity(max_neighbors);
        let mut rejected: Vec<usize> = Vec::new();

        for cand in &sorted {
            if selected.len() >= max_neighbors {
                break;
            }
            if selected.contains(&cand.id) {
                continue;
            }
            let e_vec = dense.vector_at(cand.id);
            let dist_q_e = cosine_dist(query, e_vec);
            let dominated = selected.iter().any(|&s| {
                cosine_dist(e_vec, dense.vector_at(s)).total_cmp(&dist_q_e) == Ordering::Less
            });
            if !dominated {
                selected.push(cand.id);
            } else {
                rejected.push(cand.id);
            }
        }

        for id in rejected {
            if selected.len() >= max_neighbors {
                break;
            }
            selected.push(id);
        }
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrum_types::{ChunkId, EmbeddingSpec};

    fn synthetic_vec(seed: u64, dims: usize) -> Vec<f32> {
        let mut x = seed.wrapping_add(1);
        let mut v = Vec::with_capacity(dims);
        for _ in 0..dims {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let f = ((x >> 40) as f32) / 16_777_216.0 - 0.5;
            v.push(f);
        }
        v
    }

    #[test]
    fn hnsw_matches_exact_recall_on_seeded_vectors() {
        let spec = EmbeddingSpec::openai_default("test", 32);
        let mut flat = DenseFlatIndex::new(spec);
        for i in 0..200u64 {
            flat.push(ChunkId::from_string(format!("c{i:04}")), &synthetic_vec(i, 32))
                .unwrap();
        }

        let params = HnswParams::default();
        let hnsw = HnswIndex::build_from_flat(&flat, params, 1).unwrap();
        assert_eq!(hnsw.len(), 200);

        let mut total_recall = 0.0;
        for q_seed in 1000..1020u64 {
            let q = synthetic_vec(q_seed, 32);
            let exact = flat.exact_top_k(&q, None, 10).unwrap();
            let approx = hnsw.search(&flat, &q, None, 10, 64).unwrap();
            let exact_ids: std::collections::HashSet<_> =
                exact.iter().map(|h| h.chunk_id.clone()).collect();
            let hits = approx
                .iter()
                .filter(|h| exact_ids.contains(&h.chunk_id))
                .count();
            total_recall += hits as f64 / 10.0;
        }
        let mean_recall = total_recall / 20.0;
        assert!(mean_recall >= 0.90, "expected >= 0.90 recall, got {mean_recall}");
    }
}

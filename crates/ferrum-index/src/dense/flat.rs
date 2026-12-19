use super::math::{dot_normalized, normalize_l2};
use ferrum_types::{ChunkId, EmbeddingSpec, FerrumError, RankedHit, SearchMethod};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

#[derive(Clone, Debug)]
struct MinHeapEntry {
    score: f32,
    chunk_id: ChunkId,
}

impl PartialEq for MinHeapEntry {
    fn eq(&self, other: &Self) -> bool {
        self.score.total_cmp(&other.score) == Ordering::Equal && self.chunk_id == other.chunk_id
    }
}

impl Eq for MinHeapEntry {}

// Reverse order for BinaryHeap so the *worst* item (lowest score, or highest ChunkId on tie) is at top.
impl Ord for MinHeapEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .score
            .total_cmp(&self.score)
            .then_with(|| self.chunk_id.cmp(&other.chunk_id))
    }
}

impl PartialOrd for MinHeapEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Contiguous row-major dense vector store holding unit-normalized vectors.
#[derive(Debug, Clone)]
pub struct DenseFlatIndex {
    pub spec: EmbeddingSpec,
    data: Vec<f32>,
    chunk_ids: Vec<ChunkId>,
    row_by_id: HashMap<ChunkId, usize>,
}

impl DenseFlatIndex {
    pub fn new(spec: EmbeddingSpec) -> Self {
        Self {
            spec,
            data: Vec::new(),
            chunk_ids: Vec::new(),
            row_by_id: HashMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.chunk_ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chunk_ids.is_empty()
    }

    pub fn dims(&self) -> usize {
        self.spec.dims
    }

    pub fn vector_of(&self, chunk_id: &ChunkId) -> Option<&[f32]> {
        let &row = self.row_by_id.get(chunk_id)?;
        let start = row * self.spec.dims;
        Some(&self.data[start..start + self.spec.dims])
    }

    pub fn vector_at(&self, row: usize) -> &[f32] {
        let start = row * self.spec.dims;
        &self.data[start..start + self.spec.dims]
    }

    pub fn chunk_id_at(&self, row: usize) -> &ChunkId {
        &self.chunk_ids[row]
    }

    pub fn push(&mut self, chunk_id: ChunkId, vector: &[f32]) -> Result<usize, FerrumError> {
        if vector.len() != self.spec.dims {
            return Err(FerrumError::EmbeddingSpecMismatch(format!(
                "expected {} dims, got {}",
                self.spec.dims,
                vector.len()
            )));
        }
        let unit = normalize_l2(vector)?;
        let row = self.chunk_ids.len();
        self.data.extend_from_slice(&unit);
        self.row_by_id.insert(chunk_id.clone(), row);
        self.chunk_ids.push(chunk_id);
        Ok(row)
    }

    /// Exact top-k cosine scan over eligible chunks (or all chunks when `eligible` is None).
    pub fn exact_top_k(
        &self,
        query: &[f32],
        eligible: Option<&HashSet<ChunkId>>,
        k: usize,
    ) -> Result<Vec<RankedHit>, FerrumError> {
        if k == 0 || self.is_empty() {
            return Ok(Vec::new());
        }
        if query.len() != self.spec.dims {
            return Err(FerrumError::EmbeddingSpecMismatch(format!(
                "query has {} dims, expected {}",
                query.len(),
                self.spec.dims
            )));
        }
        let q = normalize_l2(query)?;
        let mut heap: BinaryHeap<MinHeapEntry> = BinaryHeap::with_capacity(k + 1);

        for (row, chunk_id) in self.chunk_ids.iter().enumerate() {
            if let Some(allowed) = eligible
                && !allowed.contains(chunk_id)
            {
                continue;
            }
            let start = row * self.spec.dims;
            let score = dot_normalized(&q, &self.data[start..start + self.spec.dims]);
            let entry = MinHeapEntry {
                score,
                chunk_id: chunk_id.clone(),
            };
            if heap.len() < k {
                heap.push(entry);
            } else if let Some(worst) = heap.peek()
                && entry < *worst
            {
                heap.pop();
                heap.push(entry);
            }
        }

        let mut sorted: Vec<MinHeapEntry> = heap.into_vec();
        sorted.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.chunk_id.cmp(&b.chunk_id))
        });

        Ok(sorted
            .into_iter()
            .enumerate()
            .map(|(rank, e)| RankedHit {
                chunk_id: e.chunk_id,
                score: e.score,
                dense_rank: Some(rank + 1),
                sparse_rank: None,
                dense_score: Some(e.score),
                sparse_score: None,
                method: SearchMethod::Exact,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_spec(dims: usize) -> EmbeddingSpec {
        EmbeddingSpec::openai_default("test", dims)
    }

    #[test]
    fn exact_top_k_deterministic_ties_and_filter() {
        let mut idx = DenseFlatIndex::new(test_spec(3));
        let c1 = ChunkId::from_string("c1");
        let c2 = ChunkId::from_string("c2");
        let c3 = ChunkId::from_string("c3");
        idx.push(c2.clone(), &[1.0, 0.0, 0.0]).unwrap();
        idx.push(c1.clone(), &[1.0, 0.0, 0.0]).unwrap();
        idx.push(c3.clone(), &[0.0, 1.0, 0.0]).unwrap();

        let hits = idx.exact_top_k(&[1.0, 0.0, 0.0], None, 2).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].chunk_id, c1);
        assert_eq!(hits[1].chunk_id, c2);

        let mut allow = HashSet::new();
        allow.insert(c3.clone());
        let filtered = idx.exact_top_k(&[1.0, 0.0, 0.0], Some(&allow), 5).unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].chunk_id, c3);
    }
}

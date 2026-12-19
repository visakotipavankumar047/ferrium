use ferrum_types::{ChunkId, EmbeddingSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HnswParams {
    pub m: usize,
    pub m0: usize,
    pub ef_construction: usize,
    pub ef_search: usize,
    pub seed: u64,
}

impl Default for HnswParams {
    fn default() -> Self {
        Self {
            m: 16,
            m0: 32,
            ef_construction: 200,
            ef_search: 64,
            seed: 42,
        }
    }
}

#[derive(Debug, Clone)]
pub struct HnswNode {
    pub chunk_id: ChunkId,
    pub max_level: usize,
    pub neighbors: Vec<Vec<usize>>,
    pub deleted: bool,
}

#[derive(Debug, Clone)]
pub struct HnswIndex {
    pub spec: EmbeddingSpec,
    pub params: HnswParams,
    pub corpus_revision: u64,
    pub(crate) nodes: Vec<HnswNode>,
    pub(crate) entry_point: Option<usize>,
    pub(crate) max_level: usize,
    pub(crate) rng_state: u64,
}

impl HnswIndex {
    pub fn new(spec: EmbeddingSpec, params: HnswParams, corpus_revision: u64) -> Self {
        Self {
            spec,
            params,
            corpus_revision,
            nodes: Vec::new(),
            entry_point: None,
            max_level: 0,
            rng_state: params.seed.max(1),
        }
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn active_count(&self) -> usize {
        self.nodes.iter().filter(|n| !n.deleted).count()
    }

    pub fn deleted_ratio(&self) -> f32 {
        if self.nodes.is_empty() {
            return 0.0;
        }
        let deleted = self.nodes.iter().filter(|n| n.deleted).count();
        deleted as f32 / self.nodes.len() as f32
    }

    pub fn mark_deleted(&mut self, chunk_id: &ChunkId) -> bool {
        let mut changed = false;
        for node in &mut self.nodes {
            if &node.chunk_id == chunk_id && !node.deleted {
                node.deleted = true;
                changed = true;
            }
        }
        changed
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        self.rng_state = self.rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub(crate) fn sample_level(&mut self) -> usize {
        let m = self.params.m.max(2) as f64;
        let bits = (self.next_u64() >> 11).max(1);
        let u = (bits as f64) / ((1u64 << 53) as f64);
        let level = (-u.ln() / m.ln()).floor() as usize;
        level.min(16)
    }
}

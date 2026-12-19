use super::postings::Posting;
use super::tokenize::{analyze_terms, unique_query_terms};
use ferrum_types::{ChunkId, RankedHit, SearchMethod};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
pub struct Bm25Index {
    chunk_ids: Vec<ChunkId>,
    doc_lens: Vec<usize>,
    avgdl: f64,
    postings: HashMap<String, Vec<Posting>>,
}

impl Bm25Index {
    pub fn build<'a, I>(items: I) -> Self
    where
        I: IntoIterator<Item = (ChunkId, &'a str)>,
    {
        let mut chunk_ids = Vec::new();
        let mut doc_lens = Vec::new();
        let mut postings: HashMap<String, Vec<Posting>> = HashMap::new();
        let mut total_len = 0usize;

        for (doc_idx, (chunk_id, text)) in items.into_iter().enumerate() {
            let terms = analyze_terms(text);
            let len = terms.len();
            total_len += len;
            chunk_ids.push(chunk_id);
            doc_lens.push(len);

            let mut tf_map: HashMap<String, u32> = HashMap::new();
            for term in terms {
                *tf_map.entry(term).or_insert(0) += 1;
            }
            for (term, tf) in tf_map {
                postings
                    .entry(term)
                    .or_default()
                    .push(Posting { doc_idx, tf });
            }
        }

        let avgdl = if chunk_ids.is_empty() {
            0.0
        } else {
            total_len as f64 / chunk_ids.len() as f64
        };

        Self {
            chunk_ids,
            doc_lens,
            avgdl,
            postings,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.chunk_ids.is_empty() || self.avgdl == 0.0
    }

    pub fn len(&self) -> usize {
        self.chunk_ids.len()
    }

    pub fn search(
        &self,
        query: &str,
        eligible: Option<&HashSet<ChunkId>>,
        k: usize,
        k1: f32,
        b: f32,
    ) -> Vec<RankedHit> {
        if k == 0 || self.is_empty() {
            return Vec::new();
        }
        let query_terms = unique_query_terms(query);
        if query_terms.is_empty() {
            return Vec::new();
        }

        let n = self.chunk_ids.len() as f64;
        let k1 = f64::from(k1);
        let b = f64::from(b);
        let mut scores: HashMap<usize, f64> = HashMap::new();

        for term in query_terms {
            let Some(list) = self.postings.get(&term) else {
                continue;
            };
            let df = list.len() as f64;
            let idf = (1.0 + (n - df + 0.5) / (df + 0.5)).ln();
            for posting in list {
                let cid = &self.chunk_ids[posting.doc_idx];
                if let Some(allowed) = eligible
                    && !allowed.contains(cid)
                {
                    continue;
                }
                let tf = f64::from(posting.tf);
                let dl = self.doc_lens[posting.doc_idx] as f64;
                let denom = tf + k1 * (1.0 - b + b * (dl / self.avgdl));
                let contrib = idf * ((tf * (k1 + 1.0)) / denom);
                *scores.entry(posting.doc_idx).or_insert(0.0) += contrib;
            }
        }

        let mut ranked: Vec<(f32, &ChunkId)> = scores
            .into_iter()
            .map(|(doc_idx, score)| (score as f32, &self.chunk_ids[doc_idx]))
            .collect();

        ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        ranked.truncate(k);

        ranked
            .into_iter()
            .enumerate()
            .map(|(rank, (score, cid))| RankedHit {
                chunk_id: cid.clone(),
                score,
                dense_rank: None,
                sparse_rank: Some(rank + 1),
                dense_score: None,
                sparse_score: Some(score),
                method: SearchMethod::Bm25,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bm25_hand_scored_fixture_and_exact_id() {
        let c1 = ChunkId::from_string("c1");
        let c2 = ChunkId::from_string("c2");
        let idx = Bm25Index::build(vec![
            (c1.clone(), "ERR-422-PDF parse failed on page two"),
            (c2.clone(), "normal handbook leave policy"),
        ]);

        let hits = idx.search("ERR-422-PDF", None, 5, 1.2, 0.75);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].chunk_id, c1);
        assert!(hits[0].score > 0.0);

        let absent = idx.search("nonexistent", None, 5, 1.2, 0.75);
        assert!(absent.is_empty());
    }
}

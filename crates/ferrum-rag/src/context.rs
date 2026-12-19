use ferrum_index::IndexSnapshot;
use ferrum_types::{RankedHit, SourceCitation};
use std::collections::HashSet;

/// Converts ranked hits into bounded, deduplicated `S1..Sn` citations with provenance and neighbor context.
pub fn build_context_sources(
    snapshot: &IndexSnapshot,
    hits: &[RankedHit],
    token_budget: usize,
) -> Vec<SourceCitation> {
    let mut out = Vec::new();
    let mut seen_hashes = HashSet::new();
    let mut used_tokens = 0usize;

    for hit in hits {
        let Some(meta) = snapshot.chunks.get(&hit.chunk_id) else {
            continue;
        };
        if !seen_hashes.insert(meta.chunk.text_hash.clone()) {
            continue;
        }
        if !out.is_empty() && used_tokens.saturating_add(meta.chunk.token_count) > token_budget {
            break;
        }
        used_tokens = used_tokens.saturating_add(meta.chunk.token_count);

        let neighbor_excerpt = find_neighbor_excerpt(snapshot, meta);
        let idx = out.len() + 1;
        out.push(SourceCitation {
            source_id: format!("S{idx}"),
            chunk_id: hit.chunk_id.clone(),
            document_id: meta.chunk.document_id.clone(),
            document_title: meta.document_title.clone(),
            original_path: meta.original_path.clone(),
            page: meta.chunk.page,
            line_start: meta.chunk.line_start,
            line_end: meta.chunk.line_end,
            version: meta.version.clone(),
            effective_from: meta.effective_from.clone(),
            effective_to: meta.effective_to.clone(),
            excerpt: meta.chunk.text.clone(),
            neighbor_excerpt,
            score: hit.score,
            dense_rank: hit.dense_rank,
            sparse_rank: hit.sparse_rank,
            method: hit.method,
            available: true,
        });
    }
    out
}

fn find_neighbor_excerpt(
    snapshot: &IndexSnapshot,
    target: &ferrum_index::SnapshotChunkMeta,
) -> Option<String> {
    let next_ord = target.chunk.ordinal + 1;
    snapshot
        .chunks
        .values()
        .find(|m| {
            m.chunk.generation_id == target.chunk.generation_id && m.chunk.ordinal == next_ord
        })
        .map(|m| m.chunk.text.clone())
}

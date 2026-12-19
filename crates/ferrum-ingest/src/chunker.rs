use crate::hash::sha256_hex;
use crate::tokenizer::{estimate_tokens, unit_byte_spans};
use ferrum_types::{
    Chunk, ChunkConfig, ChunkId, DocumentId, ExtractionStatus, FerrumError, GenerationId,
    PageExtraction,
};

/// Chunks normalized pages into page-local chunks with deterministic ordinals,
/// valid UTF-8 byte ranges, and optional line numbers for plain text files.
pub fn chunk_pages(
    document_id: &DocumentId,
    generation_id: &GenerationId,
    pages: &[PageExtraction],
    cfg: &ChunkConfig,
    is_plain_text: bool,
) -> Result<Vec<Chunk>, FerrumError> {
    cfg.validate()?;
    let mut chunks = Vec::new();
    let mut ordinal: u32 = 0;

    for page in pages {
        if page.status != ExtractionStatus::Extracted {
            continue;
        }
        let text = &page.normalized_text;
        let spans = unit_byte_spans(text);
        if spans.is_empty() {
            continue;
        }

        let mut start_idx = 0usize;
        while start_idx < spans.len() {
            let mut end_idx = start_idx;
            let mut last_good_end = start_idx;

            while end_idx < spans.len() {
                let candidate = &text[spans[start_idx].0..spans[end_idx].1];
                let est = estimate_tokens(candidate);
                if est > cfg.max_tokens {
                    break;
                }
                last_good_end = end_idx;
                if est >= cfg.target_tokens {
                    break;
                }
                end_idx += 1;
            }

            // If a single token/word exceeds max_tokens, split on char boundaries safely.
            if last_good_end == start_idx
                && estimate_tokens(&text[spans[start_idx].0..spans[start_idx].1]) > cfg.max_tokens
            {
                let byte_start = spans[start_idx].0;
                let hard_end = clamp_char_boundary(text, byte_start + cfg.max_tokens * 3);
                let byte_end = hard_end.max(next_char_boundary(text, byte_start));
                let slice = text[byte_start..byte_end].trim();
                if !slice.is_empty() {
                    let (line_start, line_end) = if is_plain_text {
                        line_range(text, byte_start, byte_end)
                    } else {
                        (None, None)
                    };
                    chunks.push(Chunk {
                        id: ChunkId::new(),
                        document_id: document_id.clone(),
                        generation_id: generation_id.clone(),
                        page: if is_plain_text {
                            None
                        } else {
                            Some(page.page_number)
                        },
                        ordinal,
                        byte_start,
                        byte_end,
                        line_start,
                        line_end,
                        text: slice.to_string(),
                        text_hash: sha256_hex(slice.as_bytes()),
                        token_count: estimate_tokens(slice),
                    });
                    ordinal += 1;
                }
                start_idx += 1;
                continue;
            }

            // Prefer sentence or paragraph end near target if available in last 25% of window.
            let chosen_end = prefer_boundary(text, &spans, start_idx, last_good_end);
            let byte_start = spans[start_idx].0;
            let byte_end = spans[chosen_end].1;
            let slice = text[byte_start..byte_end].trim();

            if !slice.is_empty() {
                let (line_start, line_end) = if is_plain_text {
                    line_range(text, byte_start, byte_end)
                } else {
                    (None, None)
                };
                chunks.push(Chunk {
                    id: ChunkId::new(),
                    document_id: document_id.clone(),
                    generation_id: generation_id.clone(),
                    page: if is_plain_text {
                        None
                    } else {
                        Some(page.page_number)
                    },
                    ordinal,
                    byte_start,
                    byte_end,
                    line_start,
                    line_end,
                    text: slice.to_string(),
                    text_hash: sha256_hex(slice.as_bytes()),
                    token_count: estimate_tokens(slice),
                });
                ordinal += 1;
            }

            if chosen_end + 1 >= spans.len() {
                break;
            }

            // Step back by overlap_tokens, guaranteeing forward progress (>= start_idx + 1).
            let mut next_start = chosen_end + 1;
            if cfg.overlap_tokens > 0 {
                let mut back = chosen_end;
                while back > start_idx {
                    let overlap_slice = &text[spans[back].0..spans[chosen_end].1];
                    if estimate_tokens(overlap_slice) >= cfg.overlap_tokens {
                        next_start = back;
                        break;
                    }
                    back -= 1;
                }
            }
            start_idx = next_start.max(start_idx + 1);
        }
    }

    Ok(chunks)
}

fn prefer_boundary(text: &str, spans: &[(usize, usize)], start: usize, end: usize) -> usize {
    if end <= start + 3 {
        return end;
    }
    let lookback_start = start + ((end - start) * 3) / 4;
    for idx in (lookback_start..=end).rev() {
        let word = &text[spans[idx].0..spans[idx].1];
        if word.ends_with('.') || word.ends_with('?') || word.ends_with('!') {
            return idx;
        }
        if idx < end && text[spans[idx].1..spans[idx + 1].0].contains("\n\n") {
            return idx;
        }
    }
    end
}

fn line_range(text: &str, byte_start: usize, byte_end: usize) -> (Option<u32>, Option<u32>) {
    let start_line = text[..byte_start].bytes().filter(|&b| b == b'\n').count() as u32 + 1;
    let end_line = text[..byte_end].bytes().filter(|&b| b == b'\n').count() as u32 + 1;
    (Some(start_line), Some(end_line))
}

fn clamp_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn next_char_boundary(s: &str, start: usize) -> usize {
    s[start..]
        .chars()
        .next()
        .map(|c| start + c.len_utf8())
        .unwrap_or(s.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_overlap() {
        let cfg = ChunkConfig {
            target_tokens: 64,
            overlap_tokens: 64,
            max_tokens: 128,
        };
        let doc = DocumentId::new();
        let gen_id = GenerationId::new();
        let err = chunk_pages(&doc, &gen_id, &[], &cfg, false).unwrap_err();
        assert!(matches!(err, FerrumError::InvalidChunkConfig(_)));
    }

    #[test]
    fn chunks_unicode_without_infinite_loop_and_preserves_provenance() {
        let doc = DocumentId::new();
        let gen_id = GenerationId::new();
        let text = "Hello world. ".repeat(120) + "Café résumé naïve 🚀.";
        let pages = vec![PageExtraction {
            page_number: 2,
            normalized_text: text.clone(),
            status: ExtractionStatus::Extracted,
        }];
        let cfg = ChunkConfig {
            target_tokens: 64,
            overlap_tokens: 16,
            max_tokens: 96,
        };
        let chunks = chunk_pages(&doc, &gen_id, &pages, &cfg, false).unwrap();
        assert!(chunks.len() >= 2);
        for (idx, c) in chunks.iter().enumerate() {
            assert_eq!(c.ordinal as usize, idx);
            assert_eq!(c.page, Some(2));
            assert!(!c.text.trim().is_empty());
            assert_eq!(&text[c.byte_start..c.byte_end], c.text);
        }
    }
}

use ferrum_types::{AnswerStatus, SourceCitation};
use std::collections::HashSet;

/// Extracts `[S#]` citation tokens from generated text and verifies they resolve
/// to valid, active sources in the supplied evidence slice.
pub fn validate_citations(
    answer_text: &str,
    sources: &[SourceCitation],
) -> (AnswerStatus, Vec<String>, Vec<String>) {
    if sources.is_empty() {
        return (AnswerStatus::InsufficientEvidence, Vec::new(), Vec::new());
    }

    let valid_ids: HashSet<&str> = sources
        .iter()
        .filter(|s| s.available)
        .map(|s| s.source_id.as_str())
        .collect();

    let mut cited_valid = Vec::new();
    let mut cited_invalid = Vec::new();
    let mut seen = HashSet::new();

    let bytes = answer_text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'['
            && let Some(rel_end) = answer_text[i + 1..].find(']')
        {
            let inner = &answer_text[i + 1..i + 1 + rel_end];
            for part in inner.split(',') {
                let tok = part.trim();
                if tok.starts_with('S')
                    && tok.len() >= 2
                    && tok[1..].chars().all(|c| c.is_ascii_digit())
                    && seen.insert(tok.to_string())
                {
                    if valid_ids.contains(tok) {
                        cited_valid.push(tok.to_string());
                    } else {
                        cited_invalid.push(tok.to_string());
                    }
                }
            }
            i += rel_end + 2;
            continue;
        }
        i += 1;
    }

    let lower = answer_text.to_ascii_lowercase();
    let abstained = lower.contains("insufficient evidence")
        || lower.contains("not provided in the supplied")
        || lower.contains("do not contain enough information")
        || lower.contains("cannot determine from the provided");

    if abstained && cited_invalid.is_empty() {
        return (AnswerStatus::InsufficientEvidence, cited_valid, cited_invalid);
    }

    if !cited_invalid.is_empty() || cited_valid.is_empty() {
        return (AnswerStatus::Unverified, cited_valid, cited_invalid);
    }

    (AnswerStatus::Grounded, cited_valid, cited_invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrum_types::{ChunkId, DocumentId, SearchMethod};

    fn dummy_source(id: &str) -> SourceCitation {
        SourceCitation {
            source_id: id.to_string(),
            chunk_id: ChunkId::new(),
            document_id: DocumentId::new(),
            document_title: "doc.pdf".into(),
            original_path: "/tmp/doc.pdf".into(),
            page: Some(1),
            line_start: None,
            line_end: None,
            version: "1.0".into(),
            effective_from: None,
            effective_to: None,
            excerpt: "Annual leave is 24 days.".into(),
            neighbor_excerpt: None,
            score: 0.9,
            dense_rank: Some(1),
            sparse_rank: None,
            method: SearchMethod::Exact,
            available: true,
        }
    }

    #[test]
    fn validates_real_and_invented_citations() {
        let s1 = dummy_source("S1");
        let (st, valid, invalid) =
            validate_citations("Leave is 24 days [S1].", std::slice::from_ref(&s1));
        assert_eq!(st, AnswerStatus::Grounded);
        assert_eq!(valid, vec!["S1"]);
        assert!(invalid.is_empty());

        let (st_bad, _, invalid2) =
            validate_citations("Leave is 99 days [S9].", std::slice::from_ref(&s1));
        assert_eq!(st_bad, AnswerStatus::Unverified);
        assert_eq!(invalid2, vec!["S9"]);

        let (st_uncited, _, _) = validate_citations("Leave is 24 days.", &[s1]);
        assert_eq!(st_uncited, AnswerStatus::Unverified);
    }
}

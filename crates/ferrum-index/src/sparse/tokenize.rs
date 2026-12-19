use std::collections::HashSet;

/// Casefolds tokens while keeping compound identifiers intact (e.g. `ERR-422-PDF`, `/v1/query`)
/// alongside decomposed alphanumeric sub-tokens, preserving accents and Rust/API identifiers.
pub fn analyze_terms(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in input.split_whitespace() {
        let trimmed = raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '/' && c != '_');
        if trimmed.is_empty() {
            continue;
        }
        let folded = trimmed.to_lowercase();
        let has_compound_sep = folded.contains('-') || folded.contains('/') || folded.contains('_');
        out.push(folded.clone());

        if has_compound_sep {
            for part in folded.split(|c: char| !c.is_alphanumeric()) {
                if !part.is_empty() && part != folded {
                    out.push(part.to_string());
                }
            }
        }
    }
    out
}

/// Unique query terms in deterministic order for BM25 scoring.
pub fn unique_query_terms(query: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for term in analyze_terms(query) {
        if seen.insert(term.clone()) {
            out.push(term);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_exact_error_codes_and_paths() {
        let terms = analyze_terms("See ERR-422-PDF at /v1/query.");
        assert!(terms.contains(&"err-422-pdf".to_string()));
        assert!(terms.contains(&"422".to_string()));
        assert!(terms.contains(&"/v1/query".to_string()));
        assert!(terms.contains(&"query".to_string()));
    }
}

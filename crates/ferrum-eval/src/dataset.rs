use ferrum_ingest::sha256_hex;
use ferrum_types::{EvalCase, FerrumError};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

pub fn load_eval_csv(
    path: &Path,
    corpus_documents_dir: &Path,
) -> Result<(String, String, Vec<EvalCase>), FerrumError> {
    let canonical = fs::canonicalize(path)?;
    if let Ok(corp_canon) = fs::canonicalize(corpus_documents_dir)
        && canonical.starts_with(&corp_canon)
    {
        return Err(FerrumError::InvalidConfig(
            "evaluation dataset must live outside the corpus ingestion folder".into(),
        ));
    }

    let raw = fs::read_to_string(&canonical)?;
    let digest = sha256_hex(raw.as_bytes());
    let name = canonical
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "eval.csv".to_string());

    let mut lines = raw.lines().filter(|l| !l.trim().is_empty());
    let header_line = lines.next().ok_or_else(|| {
        FerrumError::InvalidConfig("evaluation CSV is empty".into())
    })?;
    let headers = parse_csv_row(header_line);
    let col_idx = |name: &str| {
        headers
            .iter()
            .position(|h| h.trim().eq_ignore_ascii_case(name))
    };

    let idx_id = col_idx("case_id").or_else(|| col_idx("id")).ok_or_else(|| {
        FerrumError::InvalidConfig("CSV missing 'case_id' column".into())
    })?;
    let idx_q = col_idx("question").or_else(|| col_idx("query")).ok_or_else(|| {
        FerrumError::InvalidConfig("CSV missing 'question' column".into())
    })?;
    let idx_doc = col_idx("expected_doc").or_else(|| col_idx("doc"));
    let idx_page = col_idx("expected_page").or_else(|| col_idx("page"));
    let idx_ans = col_idx("expected_answer").or_else(|| col_idx("answer"));
    let idx_neg = col_idx("is_negative").or_else(|| col_idx("negative"));

    let mut cases = Vec::new();
    let mut seen_ids = HashSet::new();

    for line in lines {
        let cols = parse_csv_row(line);
        let case_id = cols.get(idx_id).map(|s| s.trim().to_string()).unwrap_or_default();
        let question = cols.get(idx_q).map(|s| s.trim().to_string()).unwrap_or_default();
        if case_id.is_empty() || question.is_empty() {
            continue;
        }
        if !seen_ids.insert(case_id.clone()) {
            return Err(FerrumError::InvalidConfig(format!(
                "duplicate case_id '{case_id}' in evaluation CSV"
            )));
        }
        let expected_doc = idx_doc
            .and_then(|i| cols.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let expected_page = idx_page
            .and_then(|i| cols.get(i))
            .and_then(|s| s.trim().parse::<u32>().ok());
        let expected_answer = idx_ans
            .and_then(|i| cols.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let is_negative = idx_neg
            .and_then(|i| cols.get(i))
            .map(|s| matches!(s.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes"))
            .unwrap_or_else(|| expected_doc.is_empty());

        cases.push(EvalCase {
            case_id,
            question,
            expected_doc,
            expected_page,
            expected_answer,
            is_negative,
        });
    }

    if cases.is_empty() {
        return Err(FerrumError::InvalidConfig(
            "evaluation CSV has zero valid cases".into(),
        ));
    }

    Ok((name, digest, cases))
}

fn parse_csv_row(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    in_quotes = !in_quotes;
                }
            }
            ',' if !in_quotes => {
                out.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    out.push(cur.trim().to_string());
    out
}

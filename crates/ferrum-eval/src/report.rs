use ferrum_types::{EvalRunSummary, FerrumError};
use std::fs;
use std::path::Path;

pub fn export_eval_json(summary: &EvalRunSummary, path: &Path) -> Result<(), FerrumError> {
    let json = serde_json::to_string_pretty(summary)
        .map_err(|e| FerrumError::Internal(format!("json export failed: {e}")))?;
    fs::write(path, json)?;
    Ok(())
}

pub fn export_eval_csv(summary: &EvalRunSummary, path: &Path) -> Result<(), FerrumError> {
    let mut out = String::from(
        "case_id,is_negative,recall_at_k,precision_at_k,mrr,ndcg_at_k,ann_recall,latency_ms,passed,top_hit_summary\n",
    );
    for c in &summary.cases {
        let ann = c
            .ann_recall_at_k
            .map(|v| format!("{v:.4}"))
            .unwrap_or_default();
        let safe_q = c.top_hit_summary.replace('"', "\"\"");
        out.push_str(&format!(
            "\"{}\",{},{:.4},{:.4},{:.4},{:.4},{},{:.3},{},\"{}\"\n",
            c.case_id,
            c.is_negative,
            c.recall_at_k,
            c.precision_at_k,
            c.mrr,
            c.ndcg_at_k,
            ann,
            c.latency_ms,
            c.passed,
            safe_q
        ));
    }
    fs::write(path, out)?;
    Ok(())
}

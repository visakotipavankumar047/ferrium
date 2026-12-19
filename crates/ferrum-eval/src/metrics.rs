use std::collections::HashSet;

pub fn recall_at_k(relevant: &HashSet<String>, ranked: &[String], k: usize) -> f64 {
    if relevant.is_empty() || k == 0 {
        return 0.0;
    }
    let hits = ranked
        .iter()
        .take(k)
        .filter(|id| relevant.contains(id.as_str()))
        .collect::<HashSet<_>>()
        .len();
    hits as f64 / relevant.len() as f64
}

pub fn precision_at_k(relevant: &HashSet<String>, ranked: &[String], k: usize) -> f64 {
    if k == 0 {
        return 0.0;
    }
    let hits = ranked
        .iter()
        .take(k)
        .filter(|id| relevant.contains(id.as_str()))
        .collect::<HashSet<_>>()
        .len();
    hits as f64 / k as f64
}

pub fn mrr(relevant: &HashSet<String>, ranked: &[String]) -> f64 {
    for (idx, item) in ranked.iter().enumerate() {
        if relevant.contains(item.as_str()) {
            return 1.0 / (idx as f64 + 1.0);
        }
    }
    0.0
}

pub fn ndcg_at_k(relevant: &HashSet<String>, ranked: &[String], k: usize) -> f64 {
    if relevant.is_empty() || k == 0 {
        return 0.0;
    }
    let mut dcg = 0.0;
    let mut seen = HashSet::new();
    for (idx, item) in ranked.iter().take(k).enumerate() {
        if relevant.contains(item.as_str()) && seen.insert(item.as_str()) {
            let pos = (idx + 1) as f64;
            dcg += 1.0 / (pos + 1.0).log2();
        }
    }
    let ideal_hits = relevant.len().min(k);
    let mut idcg = 0.0;
    for idx in 0..ideal_hits {
        let pos = (idx + 1) as f64;
        idcg += 1.0 / (pos + 1.0).log2();
    }
    if idcg == 0.0 { 0.0 } else { dcg / idcg }
}

pub fn ann_recall_at_k(approx: &[String], exact: &[String], k: usize) -> f64 {
    if k == 0 || exact.is_empty() {
        return 0.0;
    }
    let exact_set: HashSet<&str> = exact.iter().take(k).map(|s| s.as_str()).collect();
    let approx_set: HashSet<&str> = approx.iter().take(k).map(|s| s.as_str()).collect();
    let denom = k.min(exact_set.len()).max(1);
    approx_set.intersection(&exact_set).count() as f64 / denom as f64
}

pub fn nearest_rank_percentile(sorted_ms: &[f64], p: f64) -> f64 {
    if sorted_ms.is_empty() {
        return 0.0;
    }
    let n = sorted_ms.len();
    let rank = ((p.clamp(0.0, 1.0) * n as f64).ceil() as usize).max(1);
    sorted_ms[(rank - 1).min(n - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_match_exact_formulas() {
        let rel: HashSet<String> = ["d1:p2".to_string()].into_iter().collect();
        let ranked = vec!["d2:p1".to_string(), "d1:p2".to_string(), "d3:p1".to_string()];
        assert!((recall_at_k(&rel, &ranked, 3) - 1.0).abs() < 1e-9);
        assert!((precision_at_k(&rel, &ranked, 3) - (1.0 / 3.0)).abs() < 1e-9);
        assert!((mrr(&rel, &ranked) - 0.5).abs() < 1e-9);
        assert!((ndcg_at_k(&rel, &ranked, 3) - (1.0 / 3.0_f64.log2())).abs() < 1e-9);
        assert!((nearest_rank_percentile(&[1.0, 2.0, 3.0, 10.0], 0.95) - 10.0).abs() < 1e-9);
    }
}

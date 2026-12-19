//! Evaluation dataset loader, retrieval metrics (Recall@K, MRR, nDCG, ANN Recall), runner, and exporters.

mod dataset;
mod metrics;
mod report;
mod runner;

pub use dataset::load_eval_csv;
pub use metrics::{
    ann_recall_at_k, mrr, ndcg_at_k, nearest_rank_percentile, precision_at_k, recall_at_k,
};
pub use report::{export_eval_csv, export_eval_json};
pub use runner::run_retrieval_eval;

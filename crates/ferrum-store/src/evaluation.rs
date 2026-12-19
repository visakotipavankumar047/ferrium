use crate::db::{Store, map_sql_err};
use ferrum_types::{EvalRunSummary, FerrumError};
use rusqlite::params;

impl Store {
    pub fn save_eval_run(&mut self, run: &EvalRunSummary) -> Result<(), FerrumError> {
        let cfg_json = serde_json::json!({
            "method": run.method.as_str(),
            "top_k": run.top_k,
        })
        .to_string();
        let env_json = serde_json::json!({
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
        })
        .to_string();
        let metrics_json = serde_json::to_string(&run.metrics).unwrap_or_else(|_| "{}".into());

        let tx = self.conn.transaction().map_err(map_sql_err)?;
        tx.execute(
            "INSERT INTO eval_runs (id, dataset_name, dataset_digest, config_json, environment_json, metrics_json, state, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'completed', ?7)",
            params![
                run.id.as_str(),
                run.dataset_name,
                run.dataset_digest,
                cfg_json,
                env_json,
                metrics_json,
                run.created_at
            ],
        )
        .map_err(map_sql_err)?;

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO eval_cases (run_id, case_id, expected_sources_json, hits_json, answer_status, metrics_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )
                .map_err(map_sql_err)?;
            for c in &run.cases {
                let case_metrics = serde_json::to_string(c).unwrap_or_else(|_| "{}".into());
                stmt.execute(params![
                    run.id.as_str(),
                    c.case_id,
                    "{}",
                    c.top_hit_summary,
                    c.answer_status.map(|s| s.as_str()),
                    case_metrics
                ])
                .map_err(map_sql_err)?;
            }
        }
        tx.commit().map_err(map_sql_err)?;
        Ok(())
    }
}

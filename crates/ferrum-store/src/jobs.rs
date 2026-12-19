use crate::db::{Store, map_sql_err, now_utc};
use ferrum_types::{DocumentId, FerrumError, GenerationId, GenerationState, JobId, JobRecord};
use rusqlite::params;

impl Store {
    pub fn upsert_job(&self, job: &JobRecord) -> Result<(), FerrumError> {
        let warning_json =
            serde_json::to_string(&job.warnings).unwrap_or_else(|_| "[]".to_string());
        self.conn
            .execute(
                "INSERT INTO jobs (id, document_id, generation_id, stage, progress, attempt, warning_json, error_code, error_message, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(id) DO UPDATE SET
                   stage = excluded.stage,
                   progress = excluded.progress,
                   attempt = excluded.attempt,
                   warning_json = excluded.warning_json,
                   error_code = excluded.error_code,
                   error_message = excluded.error_message,
                   updated_at = excluded.updated_at",
                params![
                    job.id.as_str(),
                    job.document_id.as_str(),
                    job.generation_id.as_str(),
                    job.stage.as_str(),
                    job.progress,
                    job.attempt as i64,
                    warning_json,
                    job.error_code,
                    job.error_message,
                    job.created_at,
                    now_utc()
                ],
            )
            .map_err(map_sql_err)?;
        Ok(())
    }

    pub fn list_recent_jobs(&self, limit: usize) -> Result<Vec<JobRecord>, FerrumError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, document_id, generation_id, stage, progress, attempt, warning_json, error_code, error_message, created_at, updated_at
                 FROM jobs ORDER BY updated_at DESC LIMIT ?1",
            )
            .map_err(map_sql_err)?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                let warn_str: String = r.get(6)?;
                let warnings: Vec<String> = serde_json::from_str(&warn_str).unwrap_or_default();
                Ok(JobRecord {
                    id: JobId::from_string(r.get::<_, String>(0)?),
                    document_id: DocumentId::from_string(r.get::<_, String>(1)?),
                    generation_id: GenerationId::from_string(r.get::<_, String>(2)?),
                    stage: GenerationState::from_db(&r.get::<_, String>(3)?),
                    progress: r.get(4)?,
                    attempt: r.get::<_, i64>(5)? as u32,
                    warnings,
                    error_code: r.get(7)?,
                    error_message: r.get(8)?,
                    created_at: r.get(9)?,
                    updated_at: r.get(10)?,
                })
            })
            .map_err(map_sql_err)?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(map_sql_err)?);
        }
        Ok(out)
    }
}

use crate::db::{Store, map_sql_err, now_utc};
use ferrum_types::{
    AnswerStatus, ChatMessage, ChatRole, CollectionId, Conversation, ConversationId, FerrumError,
    MessageId, RankedHit, RequestId, RetrievalTimings, RunId, SearchConfig, SearchMethod,
    SourceCitation, UsageMetrics,
};
use rusqlite::{OptionalExtension, params};

impl Store {
    pub fn list_conversations(&self, collection_id: Option<&CollectionId>) -> Result<Vec<Conversation>, FerrumError> {
        let sql = if collection_id.is_some() {
            "SELECT id, collection_id, title, created_at, updated_at FROM conversations
             WHERE collection_id = ?1 ORDER BY updated_at DESC"
        } else {
            "SELECT id, collection_id, title, created_at, updated_at FROM conversations
             ORDER BY updated_at DESC"
        };
        let mut stmt = self.conn.prepare(sql).map_err(map_sql_err)?;
        let map_row = |r: &rusqlite::Row<'_>| {
            Ok(Conversation {
                id: ConversationId::from_string(r.get::<_, String>(0)?),
                collection_id: CollectionId::from_string(r.get::<_, String>(1)?),
                title: r.get(2)?,
                created_at: r.get(3)?,
                updated_at: r.get(4)?,
            })
        };
        let mut out = Vec::new();
        if let Some(cid) = collection_id {
            for r in stmt.query_map(params![cid.as_str()], map_row).map_err(map_sql_err)? {
                out.push(r.map_err(map_sql_err)?);
            }
        } else {
            for r in stmt.query_map([], map_row).map_err(map_sql_err)? {
                out.push(r.map_err(map_sql_err)?);
            }
        }
        Ok(out)
    }

    pub fn create_conversation(&self, collection_id: &CollectionId, title: &str) -> Result<Conversation, FerrumError> {
        let now = now_utc();
        let conv = Conversation {
            id: ConversationId::new(),
            collection_id: collection_id.clone(),
            title: title.to_string(),
            created_at: now.clone(),
            updated_at: now,
        };
        self.conn
            .execute(
                "INSERT INTO conversations (id, collection_id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    conv.id.as_str(),
                    conv.collection_id.as_str(),
                    conv.title,
                    conv.created_at,
                    conv.updated_at
                ],
            )
            .map_err(map_sql_err)?;
        Ok(conv)
    }

    pub fn append_message(&self, msg: &ChatMessage) -> Result<(), FerrumError> {
        let citations_json = serde_json::to_string(&msg.citations).unwrap_or_else(|_| "[]".into());
        let timings_json = msg
            .timings
            .as_ref()
            .and_then(|t| serde_json::to_string(t).ok());
        let usage_json = msg.usage.as_ref().and_then(|u| serde_json::to_string(u).ok());
        let method_str = msg.method.map(|m| m.as_str().to_string());
        let req_str = msg.request_id.as_ref().map(|r| r.as_str().to_string());

        self.conn
            .execute(
                "INSERT INTO messages (id, conversation_id, role, body, status, citations_json, timings_json, usage_json, method, request_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    msg.id.as_str(),
                    msg.conversation_id.as_str(),
                    msg.role.as_str(),
                    msg.body,
                    msg.status.as_str(),
                    citations_json,
                    timings_json,
                    usage_json,
                    method_str,
                    req_str,
                    msg.created_at
                ],
            )
            .map_err(map_sql_err)?;

        self.conn
            .execute(
                "UPDATE conversations SET updated_at = ?1 WHERE id = ?2",
                params![now_utc(), msg.conversation_id.as_str()],
            )
            .map_err(map_sql_err)?;
        Ok(())
    }

    pub fn list_messages(&self, conversation_id: &ConversationId) -> Result<Vec<ChatMessage>, FerrumError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, conversation_id, role, body, status, citations_json, timings_json, usage_json, method, request_id, created_at
                 FROM messages WHERE conversation_id = ?1 ORDER BY created_at ASC",
            )
            .map_err(map_sql_err)?;

        let rows = stmt
            .query_map(params![conversation_id.as_str()], |r| {
                let cit_s: String = r.get(5)?;
                let citations: Vec<SourceCitation> = serde_json::from_str(&cit_s).unwrap_or_default();
                let timings: Option<RetrievalTimings> = r
                    .get::<_, Option<String>>(6)?
                    .and_then(|s| serde_json::from_str(&s).ok());
                let usage: Option<UsageMetrics> = r
                    .get::<_, Option<String>>(7)?
                    .and_then(|s| serde_json::from_str(&s).ok());
                let method = r
                    .get::<_, Option<String>>(8)?
                    .map(|s| SearchMethod::from_str_opt(&s));
                let request_id = r
                    .get::<_, Option<String>>(9)?
                    .map(RequestId::from_string);

                Ok(ChatMessage {
                    id: MessageId::from_string(r.get::<_, String>(0)?),
                    conversation_id: ConversationId::from_string(r.get::<_, String>(1)?),
                    role: ChatRole::from_db(&r.get::<_, String>(2)?),
                    body: r.get(3)?,
                    status: AnswerStatus::from_db(&r.get::<_, String>(4)?),
                    citations,
                    timings,
                    usage,
                    method,
                    request_id,
                    created_at: r.get(10)?,
                })
            })
            .map_err(map_sql_err)?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(map_sql_err)?);
        }
        Ok(out)
    }

    pub fn clear_chat_history(&self) -> Result<(), FerrumError> {
        self.conn
            .execute("DELETE FROM conversations", [])
            .map_err(map_sql_err)?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_retrieval_run(
        &mut self,
        message_id: Option<&MessageId>,
        collection_id: &CollectionId,
        revision: u64,
        query: &str,
        cfg: &SearchConfig,
        timings: &RetrievalTimings,
        hits: &[RankedHit],
        citations: &[SourceCitation],
    ) -> Result<RunId, FerrumError> {
        let run_id = RunId::new();
        let now = now_utc();
        let cfg_json = serde_json::to_string(cfg).unwrap_or_else(|_| "{}".into());
        let timing_json = serde_json::to_string(timings).unwrap_or_else(|_| "{}".into());

        let tx = self.conn.transaction().map_err(map_sql_err)?;
        tx.execute(
            "INSERT INTO retrieval_runs (id, message_id, collection_id, revision, query, method, config_json, timing_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                run_id.as_str(),
                message_id.map(|m| m.as_str()),
                collection_id.as_str(),
                revision as i64,
                query,
                cfg.method.as_str(),
                cfg_json,
                timing_json,
                now
            ],
        )
        .map_err(map_sql_err)?;

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO retrieval_hits (run_id, chunk_id, source_snapshot_json, dense_score, sparse_score, fused_score, dense_rank, sparse_rank, final_rank)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                )
                .map_err(map_sql_err)?;
            for (idx, h) in hits.iter().enumerate() {
                let snap_json = citations
                    .iter()
                    .find(|c| c.chunk_id == h.chunk_id)
                    .and_then(|c| serde_json::to_string(c).ok())
                    .unwrap_or_else(|| "{}".into());
                stmt.execute(params![
                    run_id.as_str(),
                    h.chunk_id.as_str(),
                    snap_json,
                    h.dense_score,
                    h.sparse_score,
                    h.score,
                    h.dense_rank.map(|v| v as i64),
                    h.sparse_rank.map(|v| v as i64),
                    (idx + 1) as i64
                ])
                .map_err(map_sql_err)?;
            }
        }
        tx.commit().map_err(map_sql_err)?;
        Ok(run_id)
    }

    pub fn save_setting(&self, key: &str, value_json: &str) -> Result<(), FerrumError> {
        self.conn
            .execute(
                "INSERT INTO settings (key, value_json) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
                params![key, value_json],
            )
            .map_err(map_sql_err)?;
        Ok(())
    }

    pub fn load_setting(&self, key: &str) -> Result<Option<String>, FerrumError> {
        self.conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_sql_err)
    }
}

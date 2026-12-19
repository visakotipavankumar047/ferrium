use crate::db::{Store, map_sql_err, now_utc};
use ferrum_types::{
    Collection, CollectionId, Document, DocumentId, DocumentStatus, FerrumError, GenerationId,
    GenerationState, SpecId,
};
use rusqlite::{OptionalExtension, params};

impl Store {
    pub fn list_collections(&self) -> Result<Vec<Collection>, FerrumError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, corpus_revision, created_at FROM collections ORDER BY created_at ASC")
            .map_err(map_sql_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Collection {
                    id: CollectionId::from_string(r.get::<_, String>(0)?),
                    name: r.get(1)?,
                    corpus_revision: r.get::<_, i64>(2)? as u64,
                    created_at: r.get(3)?,
                })
            })
            .map_err(map_sql_err)?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(map_sql_err)?);
        }
        Ok(out)
    }

    pub fn create_collection(&self, name: &str) -> Result<Collection, FerrumError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(FerrumError::InvalidConfig(
                "collection name cannot be empty".into(),
            ));
        }
        let c = Collection {
            id: CollectionId::new(),
            name: trimmed.to_string(),
            corpus_revision: 1,
            created_at: now_utc(),
        };
        self.conn
            .execute(
                "INSERT INTO collections (id, name, corpus_revision, created_at) VALUES (?1, ?2, 1, ?3)",
                params![c.id.as_str(), c.name, c.created_at],
            )
            .map_err(map_sql_err)?;
        Ok(c)
    }

    pub fn find_duplicate_document(
        &self,
        collection_id: &CollectionId,
        sha256: &str,
        config_hash: &str,
    ) -> Result<Option<DocumentId>, FerrumError> {
        self.conn
            .query_row(
                "SELECT d.id FROM documents d
                 JOIN generations g ON g.id = d.active_generation_id
                 WHERE d.collection_id = ?1 AND d.sha256 = ?2 AND d.deleted = 0
                   AND g.config_hash = ?3 AND g.state IN ('ready', 'ready_with_warnings')",
                params![collection_id.as_str(), sha256, config_hash],
                |r| r.get::<_, String>(0).map(DocumentId::from_string),
            )
            .optional()
            .map_err(map_sql_err)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_document_and_generation(
        &self,
        collection_id: &CollectionId,
        display_name: &str,
        original_path: &str,
        sha256: &str,
        file_bytes: u64,
        config_hash: &str,
        spec_id: &SpecId,
    ) -> Result<(DocumentId, GenerationId), FerrumError> {
        let existing_doc: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM documents WHERE collection_id = ?1 AND sha256 = ?2 AND deleted = 0 LIMIT 1",
                params![collection_id.as_str(), sha256],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_sql_err)?;

        let now = now_utc();
        let doc_id = match existing_doc {
            Some(id) => DocumentId::from_string(id),
            None => {
                let id = DocumentId::new();
                self.conn
                    .execute(
                        "INSERT INTO documents (id, collection_id, display_name, original_path, sha256, file_bytes, status, version, authority, deleted, created_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'current', '1.0', 'standard', 0, ?7)",
                        params![
                            id.as_str(),
                            collection_id.as_str(),
                            display_name,
                            original_path,
                            sha256,
                            file_bytes as i64,
                            now
                        ],
                    )
                    .map_err(map_sql_err)?;
                id
            }
        };

        let gen_id = GenerationId::new();
        self.conn
            .execute(
                "INSERT INTO generations (id, document_id, config_hash, embedding_spec_id, state, created_at)
                 VALUES (?1, ?2, ?3, ?4, 'queued', ?5)",
                params![
                    gen_id.as_str(),
                    doc_id.as_str(),
                    config_hash,
                    spec_id.as_str(),
                    now_utc()
                ],
            )
            .map_err(map_sql_err)?;

        Ok((doc_id, gen_id))
    }

    pub fn update_generation_state(
        &self,
        generation_id: &GenerationId,
        state: GenerationState,
        error_code: Option<&str>,
    ) -> Result<(), FerrumError> {
        self.conn
            .execute(
                "UPDATE generations SET state = ?1, error_code = ?2 WHERE id = ?3",
                params![state.as_str(), error_code, generation_id.as_str()],
            )
            .map_err(map_sql_err)?;
        Ok(())
    }

    /// Atomically verifies staged chunk & embedding counts, activates generation, and bumps corpus revision.
    pub fn activate_generation(
        &mut self,
        collection_id: &CollectionId,
        document_id: &DocumentId,
        generation_id: &GenerationId,
        expected_chunks: usize,
        has_warnings: bool,
    ) -> Result<GenerationState, FerrumError> {
        let tx = self.conn.transaction().map_err(map_sql_err)?;
        let chunk_count: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM chunks WHERE generation_id = ?1",
                params![generation_id.as_str()],
                |r| r.get(0),
            )
            .map_err(map_sql_err)?;
        let emb_count: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM embeddings e JOIN chunks c ON c.id = e.chunk_id WHERE c.generation_id = ?1",
                params![generation_id.as_str()],
                |r| r.get(0),
            )
            .map_err(map_sql_err)?;

        if chunk_count as usize != expected_chunks || emb_count != chunk_count {
            return Err(FerrumError::Internal(format!(
                "staged count mismatch: chunks={chunk_count}, embeddings={emb_count}, expected={expected_chunks}"
            )));
        }

        let final_state = if has_warnings {
            GenerationState::ReadyWithWarnings
        } else {
            GenerationState::Ready
        };

        tx.execute(
            "UPDATE generations SET state = ?1 WHERE id = ?2",
            params![final_state.as_str(), generation_id.as_str()],
        )
        .map_err(map_sql_err)?;

        tx.execute(
            "UPDATE documents SET active_generation_id = ?1 WHERE id = ?2",
            params![generation_id.as_str(), document_id.as_str()],
        )
        .map_err(map_sql_err)?;

        tx.execute(
            "UPDATE collections SET corpus_revision = corpus_revision + 1 WHERE id = ?1",
            params![collection_id.as_str()],
        )
        .map_err(map_sql_err)?;

        tx.commit().map_err(map_sql_err)?;
        Ok(final_state)
    }

    pub fn list_documents(&self, collection_id: Option<&CollectionId>) -> Result<Vec<Document>, FerrumError> {
        let sql = if collection_id.is_some() {
            "SELECT d.id, d.collection_id, d.display_name, d.original_path, d.sha256, d.file_bytes,
                    d.status, d.effective_from, d.effective_to, d.version, d.authority,
                    d.active_generation_id, g.state,
                    (SELECT COUNT(*) FROM pages p WHERE p.generation_id = COALESCE(d.active_generation_id, g.id)),
                    (SELECT COUNT(*) FROM chunks c WHERE c.generation_id = COALESCE(d.active_generation_id, g.id)),
                    (SELECT COALESCE(json_array_length(j.warning_json), 0) FROM jobs j WHERE j.generation_id = COALESCE(d.active_generation_id, g.id) ORDER BY j.updated_at DESC LIMIT 1),
                    d.created_at
             FROM documents d
             LEFT JOIN generations g ON g.id = COALESCE(d.active_generation_id, (SELECT id FROM generations g2 WHERE g2.document_id = d.id ORDER BY g2.created_at DESC LIMIT 1))
             WHERE d.deleted = 0 AND d.collection_id = ?1
             ORDER BY d.created_at DESC"
        } else {
            "SELECT d.id, d.collection_id, d.display_name, d.original_path, d.sha256, d.file_bytes,
                    d.status, d.effective_from, d.effective_to, d.version, d.authority,
                    d.active_generation_id, g.state,
                    (SELECT COUNT(*) FROM pages p WHERE p.generation_id = COALESCE(d.active_generation_id, g.id)),
                    (SELECT COUNT(*) FROM chunks c WHERE c.generation_id = COALESCE(d.active_generation_id, g.id)),
                    (SELECT COALESCE(json_array_length(j.warning_json), 0) FROM jobs j WHERE j.generation_id = COALESCE(d.active_generation_id, g.id) ORDER BY j.updated_at DESC LIMIT 1),
                    d.created_at
             FROM documents d
             LEFT JOIN generations g ON g.id = COALESCE(d.active_generation_id, (SELECT id FROM generations g2 WHERE g2.document_id = d.id ORDER BY g2.created_at DESC LIMIT 1))
             WHERE d.deleted = 0
             ORDER BY d.created_at DESC"
        };

        let mut stmt = self.conn.prepare(sql).map_err(map_sql_err)?;
        let map_row = |r: &rusqlite::Row<'_>| {
            Ok(Document {
                id: DocumentId::from_string(r.get::<_, String>(0)?),
                collection_id: CollectionId::from_string(r.get::<_, String>(1)?),
                display_name: r.get(2)?,
                original_path: r.get(3)?,
                sha256: r.get(4)?,
                file_bytes: r.get::<_, i64>(5)? as u64,
                status: DocumentStatus::from_db(&r.get::<_, String>(6)?),
                effective_from: r.get(7)?,
                effective_to: r.get(8)?,
                version: r.get(9)?,
                authority: r.get(10)?,
                active_generation_id: r.get::<_, Option<String>>(11)?.map(GenerationId::from_string),
                active_state: r
                    .get::<_, Option<String>>(12)?
                    .map(|s| GenerationState::from_db(&s)),
                page_count: r.get::<_, i64>(13)? as usize,
                chunk_count: r.get::<_, i64>(14)? as usize,
                warning_count: r.get::<_, Option<i64>>(15)?.unwrap_or(0) as usize,
                created_at: r.get(16)?,
            })
        };

        let mut out = Vec::new();
        if let Some(cid) = collection_id {
            let rows = stmt.query_map(params![cid.as_str()], map_row).map_err(map_sql_err)?;
            for r in rows {
                out.push(r.map_err(map_sql_err)?);
            }
        } else {
            let rows = stmt.query_map([], map_row).map_err(map_sql_err)?;
            for r in rows {
                out.push(r.map_err(map_sql_err)?);
            }
        }
        Ok(out)
    }

    pub fn update_document_metadata(
        &self,
        document_id: &DocumentId,
        status: DocumentStatus,
        version: &str,
        authority: &str,
        effective_from: Option<&str>,
        effective_to: Option<&str>,
    ) -> Result<(), FerrumError> {
        self.conn
            .execute(
                "UPDATE documents SET status = ?1, version = ?2, authority = ?3, effective_from = ?4, effective_to = ?5
                 WHERE id = ?6",
                params![
                    status.as_str(),
                    version,
                    authority,
                    effective_from,
                    effective_to,
                    document_id.as_str()
                ],
            )
            .map_err(map_sql_err)?;
        Ok(())
    }

    pub fn delete_document(&mut self, document_id: &DocumentId) -> Result<(), FerrumError> {
        let tx = self.conn.transaction().map_err(map_sql_err)?;
        let col_id: Option<String> = tx
            .query_row(
                "SELECT collection_id FROM documents WHERE id = ?1",
                params![document_id.as_str()],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_sql_err)?;

        tx.execute(
            "UPDATE documents SET deleted = 1, active_generation_id = NULL WHERE id = ?1",
            params![document_id.as_str()],
        )
        .map_err(map_sql_err)?;

        if let Some(cid) = col_id {
            tx.execute(
                "UPDATE collections SET corpus_revision = corpus_revision + 1 WHERE id = ?1",
                params![cid],
            )
            .map_err(map_sql_err)?;
        }
        tx.commit().map_err(map_sql_err)?;
        Ok(())
    }
}

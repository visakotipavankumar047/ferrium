use crate::migrations::run_migrations;
use crate::vectors::decode_vector;
use chrono::Utc;
use ferrum_index::{Bm25Index, DenseFlatIndex, HnswIndex, HnswParams, IndexSnapshot, SnapshotChunkMeta};
use ferrum_types::{
    Chunk, ChunkId, CollectionId, DocumentId, DocumentStatus, EmbeddingSpec, FerrumError,
    GenerationId, SpecId,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

pub struct Store {
    pub(crate) conn: Connection,
}

pub fn now_utc() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn map_sql_err(err: rusqlite::Error) -> FerrumError {
    let msg = err.to_string();
    if msg.contains("database is locked") || msg.contains("SQLITE_BUSY") {
        FerrumError::DbBusy(msg)
    } else {
        FerrumError::Internal(format!("sqlite error: {msg}"))
    }
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, FerrumError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path).map_err(map_sql_err)?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(map_sql_err)?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(map_sql_err)?;
        conn.pragma_update(None, "busy_timeout", 5000)
            .map_err(map_sql_err)?;

        run_migrations(&conn)?;
        let store = Self { conn };
        store.recover_interrupted_jobs()?;
        store.ensure_default_collection()?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self, FerrumError> {
        let conn = Connection::open_in_memory().map_err(map_sql_err)?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(map_sql_err)?;
        run_migrations(&conn)?;
        let store = Self { conn };
        store.ensure_default_collection()?;
        Ok(store)
    }

    fn recover_interrupted_jobs(&self) -> Result<(), FerrumError> {
        let now = now_utc();
        self.conn
            .execute(
                "UPDATE jobs SET stage = 'failed', error_code = 'INTERRUPTED',
                 error_message = 'Job interrupted before commit on previous run', updated_at = ?1
                 WHERE stage NOT IN ('ready', 'ready_with_warnings', 'needs_ocr', 'failed', 'cancelled')",
                params![now],
            )
            .map_err(map_sql_err)?;

        self.conn
            .execute(
                "UPDATE generations SET state = 'failed', error_code = 'INTERRUPTED'
                 WHERE state NOT IN ('ready', 'ready_with_warnings', 'needs_ocr', 'failed', 'cancelled')",
                [],
            )
            .map_err(map_sql_err)?;
        Ok(())
    }

    pub fn ensure_default_collection(&self) -> Result<CollectionId, FerrumError> {
        let existing: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM collections ORDER BY created_at ASC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_sql_err)?;

        if let Some(id) = existing {
            return Ok(CollectionId::from_string(id));
        }

        let id = CollectionId::new();
        self.conn
            .execute(
                "INSERT INTO collections (id, name, corpus_revision, created_at) VALUES (?1, ?2, 1, ?3)",
                params![id.as_str(), "Default Workspace", now_utc()],
            )
            .map_err(map_sql_err)?;
        Ok(id)
    }

    pub fn get_or_create_embedding_spec(&self, spec: &EmbeddingSpec) -> Result<SpecId, FerrumError> {
        let existing: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM embedding_specs
                 WHERE provider = ?1 AND model = ?2 AND dims = ?3 AND preprocessing_version = ?4 AND norm_policy = ?5",
                params![
                    spec.provider,
                    spec.model,
                    spec.dims as i64,
                    spec.preprocessing_version as i64,
                    spec.norm_policy
                ],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_sql_err)?;

        if let Some(id) = existing {
            return Ok(SpecId::from_string(id));
        }

        let id = spec.id.clone();
        self.conn
            .execute(
                "INSERT INTO embedding_specs (id, provider, model, dims, preprocessing_version, norm_policy)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    id.as_str(),
                    spec.provider,
                    spec.model,
                    spec.dims as i64,
                    spec.preprocessing_version as i64,
                    spec.norm_policy
                ],
            )
            .map_err(map_sql_err)?;
        Ok(id)
    }

    /// Rebuilds the in-memory immutable VectorDB + BM25 snapshot from committed ready generations.
    pub fn load_index_snapshot(
        &self,
        spec: &EmbeddingSpec,
        build_hnsw: bool,
        hnsw_params: HnswParams,
    ) -> Result<IndexSnapshot, FerrumError> {
        let spec_id = self.get_or_create_embedding_spec(spec)?;
        let corpus_revision: u64 = self
            .conn
            .query_row(
                "SELECT COALESCE(SUM(corpus_revision), 1) FROM collections",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map_err(map_sql_err)? as u64;

        let mut stmt = self
            .conn
            .prepare(
                "SELECT c.id, c.generation_id, c.page_number, c.ordinal, c.byte_start, c.byte_end,
                        c.line_start, c.line_end, c.text, c.text_hash, c.token_count,
                        d.id, d.collection_id, d.display_name, d.original_path, d.status,
                        d.version, d.effective_from, d.effective_to,
                        e.vector_blob
                 FROM chunks c
                 JOIN generations g ON g.id = c.generation_id
                 JOIN documents d ON d.id = g.document_id AND d.active_generation_id = g.id
                 JOIN embeddings e ON e.chunk_id = c.id AND e.spec_id = ?1
                 WHERE d.deleted = 0 AND g.state IN ('ready', 'ready_with_warnings')
                 ORDER BY c.id ASC",
            )
            .map_err(map_sql_err)?;

        let mut dense = DenseFlatIndex::new(spec.clone());
        let mut chunks_map = HashMap::new();
        let mut collection_chunks: HashMap<CollectionId, HashSet<ChunkId>> = HashMap::new();
        let mut bm25_items: Vec<(ChunkId, String)> = Vec::new();

        let rows = stmt
            .query_map(params![spec_id.as_str()], |row| {
                let chunk_id = ChunkId::from_string(row.get::<_, String>(0)?);
                let generation_id = GenerationId::from_string(row.get::<_, String>(1)?);
                let page: Option<u32> = row.get::<_, Option<i64>>(2)?.map(|v| v as u32);
                let ordinal = row.get::<_, i64>(3)? as u32;
                let byte_start = row.get::<_, i64>(4)? as usize;
                let byte_end = row.get::<_, i64>(5)? as usize;
                let line_start = row.get::<_, Option<i64>>(6)?.map(|v| v as u32);
                let line_end = row.get::<_, Option<i64>>(7)?.map(|v| v as u32);
                let text: String = row.get(8)?;
                let text_hash: String = row.get(9)?;
                let token_count = row.get::<_, i64>(10)? as usize;
                let document_id = DocumentId::from_string(row.get::<_, String>(11)?);
                let collection_id = CollectionId::from_string(row.get::<_, String>(12)?);
                let display_name: String = row.get(13)?;
                let original_path: String = row.get(14)?;
                let status = DocumentStatus::from_db(&row.get::<_, String>(15)?);
                let version: String = row.get(16)?;
                let effective_from: Option<String> = row.get(17)?;
                let effective_to: Option<String> = row.get(18)?;
                let blob: Vec<u8> = row.get(19)?;

                Ok((
                    Chunk {
                        id: chunk_id,
                        document_id,
                        generation_id,
                        page,
                        ordinal,
                        byte_start,
                        byte_end,
                        line_start,
                        line_end,
                        text,
                        text_hash,
                        token_count,
                    },
                    collection_id,
                    display_name,
                    original_path,
                    status,
                    version,
                    effective_from,
                    effective_to,
                    blob,
                ))
            })
            .map_err(map_sql_err)?;

        for r in rows {
            let (
                chunk,
                collection_id,
                document_title,
                original_path,
                document_status,
                version,
                effective_from,
                effective_to,
                blob,
            ) = r.map_err(map_sql_err)?;

            let vec = decode_vector(&blob, spec.dims)?;
            dense.push(chunk.id.clone(), &vec)?;
            bm25_items.push((chunk.id.clone(), chunk.text.clone()));
            collection_chunks
                .entry(collection_id.clone())
                .or_default()
                .insert(chunk.id.clone());
            chunks_map.insert(
                chunk.id.clone(),
                SnapshotChunkMeta {
                    chunk,
                    document_title,
                    original_path,
                    collection_id,
                    document_status,
                    version,
                    effective_from,
                    effective_to,
                },
            );
        }

        let bm25 = Bm25Index::build(bm25_items.iter().map(|(id, t)| (id.clone(), t.as_str())));
        let hnsw = if build_hnsw && !dense.is_empty() {
            Some(HnswIndex::build_from_flat(&dense, hnsw_params, corpus_revision)?)
        } else {
            None
        };

        Ok(IndexSnapshot {
            corpus_revision,
            dense,
            hnsw,
            bm25,
            chunks: chunks_map,
            collection_chunks,
        })
    }
}

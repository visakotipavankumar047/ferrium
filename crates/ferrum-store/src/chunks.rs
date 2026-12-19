use crate::db::{Store, map_sql_err, now_utc};
use crate::vectors::{decode_vector, encode_vector};
use ferrum_types::{Chunk, FerrumError, GenerationId, PageExtraction, SpecId};
use rusqlite::{OptionalExtension, params};

impl Store {
    pub fn stage_pages_and_chunks(
        &mut self,
        generation_id: &GenerationId,
        pages: &[PageExtraction],
        chunks: &[Chunk],
    ) -> Result<(), FerrumError> {
        let tx = self.conn.transaction().map_err(map_sql_err)?;
        {
            let mut page_stmt = tx
                .prepare(
                    "INSERT INTO pages (generation_id, page_number, normalized_text, extraction_status)
                     VALUES (?1, ?2, ?3, ?4)",
                )
                .map_err(map_sql_err)?;
            for p in pages {
                page_stmt
                    .execute(params![
                        generation_id.as_str(),
                        p.page_number as i64,
                        p.normalized_text,
                        p.status.as_str()
                    ])
                    .map_err(map_sql_err)?;
            }

            let mut chunk_stmt = tx
                .prepare(
                    "INSERT INTO chunks (id, generation_id, page_number, ordinal, byte_start, byte_end,
                                         line_start, line_end, text, text_hash, token_count)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                )
                .map_err(map_sql_err)?;
            for c in chunks {
                chunk_stmt
                    .execute(params![
                        c.id.as_str(),
                        generation_id.as_str(),
                        c.page.map(|v| v as i64),
                        c.ordinal as i64,
                        c.byte_start as i64,
                        c.byte_end as i64,
                        c.line_start.map(|v| v as i64),
                        c.line_end.map(|v| v as i64),
                        c.text,
                        c.text_hash,
                        c.token_count as i64
                    ])
                    .map_err(map_sql_err)?;
            }
        }
        tx.commit().map_err(map_sql_err)?;
        Ok(())
    }

    pub fn lookup_cached_embedding(
        &self,
        text_hash: &str,
        spec_id: &SpecId,
        expected_dims: usize,
    ) -> Result<Option<Vec<f32>>, FerrumError> {
        let blob: Option<Vec<u8>> = self
            .conn
            .query_row(
                "SELECT e.vector_blob
                 FROM embeddings e
                 JOIN chunks c ON c.id = e.chunk_id
                 WHERE c.text_hash = ?1 AND e.spec_id = ?2
                 LIMIT 1",
                params![text_hash, spec_id.as_str()],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_sql_err)?;

        match blob {
            Some(b) => Ok(Some(decode_vector(&b, expected_dims)?)),
            None => Ok(None),
        }
    }

    pub fn stage_embeddings(
        &mut self,
        spec_id: &SpecId,
        items: &[(ferrum_types::ChunkId, Vec<f32>)],
    ) -> Result<(), FerrumError> {
        let now = now_utc();
        let tx = self.conn.transaction().map_err(map_sql_err)?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO embeddings (chunk_id, spec_id, dims, vector_blob, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(map_sql_err)?;
            for (chunk_id, vec) in items {
                let blob = encode_vector(vec)?;
                stmt.execute(params![
                    chunk_id.as_str(),
                    spec_id.as_str(),
                    vec.len() as i64,
                    blob,
                    now
                ])
                .map_err(map_sql_err)?;
            }
        }
        tx.commit().map_err(map_sql_err)?;
        Ok(())
    }
}

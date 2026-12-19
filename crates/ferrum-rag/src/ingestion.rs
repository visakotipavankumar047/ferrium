use crate::events::AppEvent;
use ferrum_ingest::{DisabledOcrProvider, chunk_pages, load_document, sha256_hex};
use ferrum_openai::LlmProvider;
use ferrum_store::{Store, now_utc};
use ferrum_types::{
    AppConfig, CollectionId, EmbeddingSpec, FerrumError, GenerationState, JobId, JobRecord,
    RequestId,
};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::{Semaphore, mpsc};
use tokio_util::sync::CancellationToken;

#[allow(clippy::too_many_arguments)]
pub async fn ingest_single_file(
    store: Arc<Mutex<Store>>,
    provider: Arc<dyn LlmProvider>,
    api_sem: Arc<Semaphore>,
    tx: mpsc::UnboundedSender<AppEvent>,
    cfg: AppConfig,
    request_id: RequestId,
    collection_id: CollectionId,
    path: PathBuf,
    cancel: CancellationToken,
) -> Result<(), FerrumError> {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "document".to_string());

    if cancel.is_cancelled() {
        return Err(FerrumError::Cancelled);
    }

    let spec = EmbeddingSpec::openai_default(&cfg.embedding_model, cfg.embedding_dims);
    let config_hash = sha256_hex(
        format!(
            "{}:{}:{}:{}:{}",
            cfg.chunk.target_tokens,
            cfg.chunk.overlap_tokens,
            cfg.chunk.max_tokens,
            spec.model,
            spec.dims
        )
        .as_bytes(),
    );

    // 1. Parse + hash on blocking pool.
    let cfg_clone = cfg.clone();
    let path_clone = path.clone();
    let ingested = tokio::task::spawn_blocking(move || {
        load_document(
            &path_clone,
            cfg_clone.max_file_size_mb,
            cfg_clone.max_pdf_pages,
            &DisabledOcrProvider,
        )
    })
    .await
    .map_err(|e| FerrumError::Internal(format!("ingest join error: {e}")))??;

    if cancel.is_cancelled() {
        return Err(FerrumError::Cancelled);
    }

    // 2. Deduplicate and create staged document/generation in SQLite.
    let sha = ingested.sha256.clone();
    let raw_len = ingested.raw_bytes.len() as u64;
    let disp = ingested.display_name.clone();
    let docs_dir = cfg.documents_path.clone();

    let (doc_id, gen_id, spec_id, job_id) = {
        let store_clone = Arc::clone(&store);
        let col = collection_id.clone();
        let spec_c = spec.clone();
        let cfg_hash = config_hash.clone();
        let raw_bytes = ingested.raw_bytes.clone();
        let warn_c = ingested.warnings.clone();
        tokio::task::spawn_blocking(move || -> Result<_, FerrumError> {
            let s = store_clone.lock().unwrap();
            if let Some(dup_id) = s.find_duplicate_document(&col, &sha, &cfg_hash)? {
                return Err(FerrumError::DuplicateDocument(format!(
                    "{disp} is already indexed (doc {dup_id})"
                )));
            }
            let spec_id = s.get_or_create_embedding_spec(&spec_c)?;
            fs::create_dir_all(&docs_dir)?;
            let managed_name = format!("{}_{}", &sha[..12], sanitize_ext(&disp));
            let managed_path = docs_dir.join(managed_name);
            let tmp = managed_path.with_extension("part");
            fs::write(&tmp, &raw_bytes)?;
            fs::rename(&tmp, &managed_path)?;

            let (doc_id, gen_id) = s.create_document_and_generation(
                &col,
                &disp,
                &managed_path.to_string_lossy(),
                &sha,
                raw_len,
                &cfg_hash,
                &spec_id,
            )?;
            let job = JobRecord {
                id: JobId::new(),
                document_id: doc_id.clone(),
                generation_id: gen_id.clone(),
                stage: GenerationState::Chunking,
                progress: 0.25,
                attempt: 1,
                warnings: warn_c,
                error_code: None,
                error_message: None,
                created_at: now_utc(),
                updated_at: now_utc(),
            };
            s.upsert_job(&job)?;
            s.update_generation_state(&gen_id, GenerationState::Chunking, None)?;
            Ok((doc_id, gen_id, spec_id, job.id))
        })
        .await
        .map_err(|e| FerrumError::Internal(format!("db join error: {e}")))??
    };

    let _ = tx.send(AppEvent::JobProgress {
        request_id: request_id.clone(),
        job_id: job_id.clone(),
        file_name: file_name.clone(),
        stage: GenerationState::Chunking,
        progress: 0.3,
        warnings: ingested.warnings.clone(),
    });

    // 3. Chunk pages.
    let pages = ingested.pages.clone();
    let chunk_cfg = cfg.chunk;
    let is_txt = ingested.is_plain_text;
    let (doc_c, gen_c) = (doc_id.clone(), gen_id.clone());
    let chunks = tokio::task::spawn_blocking(move || {
        chunk_pages(&doc_c, &gen_c, &pages, &chunk_cfg, is_txt)
    })
    .await
    .map_err(|e| FerrumError::Internal(format!("chunk join error: {e}")))??;

    if chunks.is_empty() {
        mark_failed(&store, &gen_id, &job_id, "NEEDS_OCR", "zero chunks produced").await;
        return Err(FerrumError::NeedsOcr(file_name));
    }

    // Stage pages + chunks in SQLite.
    {
        let store_c = Arc::clone(&store);
        let gen_c = gen_id.clone();
        let pages_c = ingested.pages;
        let chunks_c = chunks.clone();
        let job_c = job_id.clone();
        let doc_c = doc_id.clone();
        let warn_c = ingested.warnings.clone();
        tokio::task::spawn_blocking(move || -> Result<(), FerrumError> {
            let mut s = store_c.lock().unwrap();
            s.stage_pages_and_chunks(&gen_c, &pages_c, &chunks_c)?;
            s.update_generation_state(&gen_c, GenerationState::Embedding, None)?;
            s.upsert_job(&JobRecord {
                id: job_c,
                document_id: doc_c,
                generation_id: gen_c,
                stage: GenerationState::Embedding,
                progress: 0.45,
                attempt: 1,
                warnings: warn_c,
                error_code: None,
                error_message: None,
                created_at: now_utc(),
                updated_at: now_utc(),
            })?;
            Ok(())
        })
        .await
        .map_err(|e| FerrumError::Internal(e.to_string()))??;
    }

    // 4. Lookup cached embeddings + batch embed missing chunks via OpenAI.
    let mut staged_vectors: Vec<(ferrum_types::ChunkId, Vec<f32>)> = Vec::with_capacity(chunks.len());
    let mut to_embed: Vec<usize> = Vec::new();

    if cfg.enable_embedding_cache {
        let store_c = Arc::clone(&store);
        let spec_id_c = spec_id.clone();
        let dims = spec.dims;
        let chunks_c = chunks.clone();
        let cached = tokio::task::spawn_blocking(move || -> Result<Vec<Option<Vec<f32>>>, FerrumError> {
            let s = store_c.lock().unwrap();
            let mut res = Vec::with_capacity(chunks_c.len());
            for c in &chunks_c {
                res.push(s.lookup_cached_embedding(&c.text_hash, &spec_id_c, dims)?);
            }
            Ok(res)
        })
        .await
        .map_err(|e| FerrumError::Internal(e.to_string()))??;

        for (i, hit) in cached.into_iter().enumerate() {
            if let Some(vec) = hit {
                staged_vectors.push((chunks[i].id.clone(), vec));
            } else {
                to_embed.push(i);
            }
        }
    } else {
        to_embed.extend(0..chunks.len());
    }

    let batch_size = cfg.embedding_batch_size.clamp(1, 128);
    let total_batches = to_embed.len().div_ceil(batch_size).max(1);
    for (b_idx, idxs) in to_embed.chunks(batch_size).enumerate() {
        if cancel.is_cancelled() {
            mark_cancelled(&store, &gen_id, &job_id, &doc_id).await;
            return Err(FerrumError::Cancelled);
        }

        let _permit = api_sem
            .acquire()
            .await
            .map_err(|_| FerrumError::Internal("semaphore closed".into()))?;
        let texts: Vec<String> = idxs.iter().map(|&i| chunks[i].text.clone()).collect();
        let res = provider.embed_batch(&texts, &spec, cancel.clone()).await;
        drop(_permit);

        let (vecs, _usage) = match res {
            Ok(v) => v,
            Err(FerrumError::Cancelled) => {
                mark_cancelled(&store, &gen_id, &job_id, &doc_id).await;
                return Err(FerrumError::Cancelled);
            }
            Err(e) => {
                mark_failed(&store, &gen_id, &job_id, "EMBED_FAILED", &e.to_string()).await;
                return Err(e);
            }
        };

        for (&chunk_idx, vec) in idxs.iter().zip(vecs) {
            staged_vectors.push((chunks[chunk_idx].id.clone(), vec));
        }

        let pct = 0.45 + 0.40 * ((b_idx + 1) as f32 / total_batches as f32);
        let _ = tx.send(AppEvent::JobProgress {
            request_id: request_id.clone(),
            job_id: job_id.clone(),
            file_name: file_name.clone(),
            stage: GenerationState::Embedding,
            progress: pct,
            warnings: ingested.warnings.clone(),
        });
    }

    // 5. Stage embeddings + atomically activate generation.
    let has_warnings = !ingested.warnings.is_empty();
    let expected_chunks = chunks.len();
    let final_state = {
        let store_c = Arc::clone(&store);
        let col = collection_id.clone();
        let doc_c = doc_id.clone();
        let gen_c = gen_id.clone();
        let spec_id_c = spec_id.clone();
        let job_c = job_id.clone();
        let warn_c = ingested.warnings.clone();
        tokio::task::spawn_blocking(move || -> Result<GenerationState, FerrumError> {
            let mut s = store_c.lock().unwrap();
            s.stage_embeddings(&spec_id_c, &staged_vectors)?;
            let state = s.activate_generation(&col, &doc_c, &gen_c, expected_chunks, has_warnings)?;
            s.upsert_job(&JobRecord {
                id: job_c,
                document_id: doc_c,
                generation_id: gen_c,
                stage: state,
                progress: 1.0,
                attempt: 1,
                warnings: warn_c,
                error_code: None,
                error_message: None,
                created_at: now_utc(),
                updated_at: now_utc(),
            })?;
            Ok(state)
        })
        .await
        .map_err(|e| FerrumError::Internal(e.to_string()))??
    };

    let _ = tx.send(AppEvent::JobFinished {
        request_id,
        job_id,
        file_name,
        state: final_state,
        warnings: ingested.warnings,
    });
    Ok(())
}

fn sanitize_ext(name: &str) -> String {
    let ext = std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("bin");
    let clean: String = ext.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if clean.is_empty() {
        "bin".to_string()
    } else {
        clean
    }
}

async fn mark_failed(
    store: &Arc<Mutex<Store>>,
    gen_id: &ferrum_types::GenerationId,
    job_id: &JobId,
    code: &str,
    msg: &str,
) {
    let store_c = Arc::clone(store);
    let gen_c = gen_id.clone();
    let job_c = job_id.clone();
    let code_s = code.to_string();
    let msg_s = msg.to_string();
    let _ = tokio::task::spawn_blocking(move || {
        if let Ok(s) = store_c.lock() {
            let _ = s.update_generation_state(&gen_c, GenerationState::Failed, Some(&code_s));
            let _ = s.upsert_job(&JobRecord {
                id: job_c,
                document_id: ferrum_types::DocumentId::from_string("unknown"),
                generation_id: gen_c,
                stage: GenerationState::Failed,
                progress: 0.0,
                attempt: 1,
                warnings: Vec::new(),
                error_code: Some(code_s),
                error_message: Some(msg_s),
                created_at: now_utc(),
                updated_at: now_utc(),
            });
        }
    })
    .await;
}

async fn mark_cancelled(
    store: &Arc<Mutex<Store>>,
    gen_id: &ferrum_types::GenerationId,
    job_id: &JobId,
    doc_id: &ferrum_types::DocumentId,
) {
    let store_c = Arc::clone(store);
    let gen_c = gen_id.clone();
    let job_c = job_id.clone();
    let doc_c = doc_id.clone();
    let _ = tokio::task::spawn_blocking(move || {
        if let Ok(s) = store_c.lock() {
            let _ = s.update_generation_state(&gen_c, GenerationState::Cancelled, Some("CANCELLED"));
            let _ = s.upsert_job(&JobRecord {
                id: job_c,
                document_id: doc_c,
                generation_id: gen_c,
                stage: GenerationState::Cancelled,
                progress: 0.0,
                attempt: 1,
                warnings: Vec::new(),
                error_code: Some("CANCELLED".into()),
                error_message: None,
                created_at: now_utc(),
                updated_at: now_utc(),
            });
        }
    })
    .await;
}

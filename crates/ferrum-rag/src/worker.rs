use crate::citations::validate_citations;
use crate::commands::AppCommand;
use crate::events::{AppEvent, IndexSummary};
use crate::ingestion::ingest_single_file;
use crate::prompt::build_prompt;
use crate::retrieval::{run_all_models, run_retrieval};
use ferrum_index::{HnswParams, IndexSnapshot};
use ferrum_openai::{ApiKey, GenerationRequest, LlmProvider, OpenAiClient};
use ferrum_store::{Store, now_utc};
use ferrum_types::{
    AnswerStatus, AppConfig, ChatMessage, ChatRole, EmbeddingSpec, FerrumError, MessageId,
    RequestId,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;
use tokio::sync::{Semaphore, mpsc};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub struct CoordinatorHandle {
    cmd_tx: mpsc::Sender<AppCommand>,
    snapshot: Arc<RwLock<Arc<IndexSnapshot>>>,
    store: Arc<Mutex<Store>>,
    provider: Arc<dyn LlmProvider>,
}

impl CoordinatorHandle {
    pub fn send(&self, cmd: AppCommand) {
        let _ = self.cmd_tx.try_send(cmd);
    }

    pub fn current_snapshot(&self) -> Arc<IndexSnapshot> {
        Arc::clone(&self.snapshot.read().unwrap())
    }

    pub fn store(&self) -> Arc<Mutex<Store>> {
        Arc::clone(&self.store)
    }

    pub fn provider(&self) -> Arc<dyn LlmProvider> {
        Arc::clone(&self.provider)
    }
}

pub fn spawn_coordinator(
    rt: &tokio::runtime::Handle,
    mut initial_cfg: AppConfig,
    repaint: Arc<dyn Fn() + Send + Sync>,
) -> Result<(CoordinatorHandle, mpsc::UnboundedReceiver<AppEvent>), FerrumError> {
    let store = Arc::new(Mutex::new(Store::open(&initial_cfg.database_path)?));
    {
        let s = store.lock().unwrap();
        if let Ok(Some(saved_json)) = s.load_setting("app_config")
            && let Ok(mut saved_cfg) = serde_json::from_str::<AppConfig>(&saved_json)
        {
            // Keep active runtime storage paths so a .app bundle launch never inherits relative ./data paths.
            saved_cfg.database_path = initial_cfg.database_path.clone();
            saved_cfg.documents_path = initial_cfg.documents_path.clone();
            saved_cfg.vector_index_path = initial_cfg.vector_index_path.clone();
            saved_cfg.cache_path = initial_cfg.cache_path.clone();
            saved_cfg.log_directory = initial_cfg.log_directory.clone();
            initial_cfg = saved_cfg;
        }
    }
    let api_key = ApiKey::from_env_or_keychain();
    let provider: Arc<dyn LlmProvider> = Arc::new(OpenAiClient::from_config(&initial_cfg, api_key)?);

    let spec = EmbeddingSpec::openai_default(&initial_cfg.embedding_model, initial_cfg.embedding_dims);
    let hnsw_params = HnswParams {
        m: initial_cfg.hnsw_m,
        m0: initial_cfg.hnsw_m0,
        ef_construction: initial_cfg.hnsw_ef_construction,
        ef_search: initial_cfg.search.hnsw_ef_search,
        seed: 42,
    };
    let initial_snap = {
        let s = store.lock().unwrap();
        load_snapshot_with_disk_hnsw(&s, &initial_cfg, &spec, initial_cfg.enable_hnsw, hnsw_params)?
    };
    let snapshot = Arc::new(RwLock::new(Arc::new(initial_snap)));

    let (cmd_tx, cmd_rx) = mpsc::channel::<AppCommand>(64);
    let (raw_ev_tx, ev_rx) = mpsc::unbounded_channel::<AppEvent>();

    let handle = CoordinatorHandle {
        cmd_tx,
        snapshot: Arc::clone(&snapshot),
        store: Arc::clone(&store),
        provider: Arc::clone(&provider),
    };

    rt.spawn(coordinator_loop(
        cmd_rx,
        raw_ev_tx,
        store,
        provider,
        snapshot,
        initial_cfg,
        repaint,
    ));

    Ok((handle, ev_rx))
}

fn emit(tx: &mpsc::UnboundedSender<AppEvent>, repaint: &Arc<dyn Fn() + Send + Sync>, ev: AppEvent) {
    let _ = tx.send(ev);
    repaint();
}

fn snapshot_summary(snap: &IndexSnapshot) -> IndexSummary {
    IndexSummary {
        corpus_revision: snap.corpus_revision,
        total_chunks: snap.total_chunks(),
        dense_dims: snap.dense.dims(),
        hnsw_built: snap.hnsw.is_some(),
        hnsw_nodes: snap.hnsw.as_ref().map(|h| h.active_count()).unwrap_or(0),
        bm25_docs: snap.bm25.len(),
    }
}

async fn coordinator_loop(
    mut cmd_rx: mpsc::Receiver<AppCommand>,
    ev_tx: mpsc::UnboundedSender<AppEvent>,
    store: Arc<Mutex<Store>>,
    provider: Arc<dyn LlmProvider>,
    snapshot: Arc<RwLock<Arc<IndexSnapshot>>>,
    mut cfg: AppConfig,
    repaint: Arc<dyn Fn() + Send + Sync>,
) {
    let mut api_sem = Arc::new(Semaphore::new(cfg.max_concurrent_requests.max(1)));
    let cancels: Arc<Mutex<HashMap<RequestId, CancellationToken>>> =
        Arc::new(Mutex::new(HashMap::new()));

    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            AppCommand::LoadInitialState => {
                let store_c = Arc::clone(&store);
                let snap_c = Arc::clone(&snapshot);
                let prov_c = Arc::clone(&provider);
                let ev_c = ev_tx.clone();
                let rep_c = Arc::clone(&repaint);
                tokio::task::spawn_blocking(move || {
                    let s = store_c.lock().unwrap();
                    let collections = s.list_collections().unwrap_or_default();
                    let documents = s.list_documents(None).unwrap_or_default();
                    let mut conversations = s.list_conversations(None).unwrap_or_default();
                    if conversations.is_empty()
                        && let Some(first_col) = collections.first()
                        && let Ok(c) = s.create_conversation(&first_col.id, "New Research Session")
                    {
                        conversations.push(c);
                    }
                    let active_conversation_id = conversations.first().map(|c| c.id.clone());
                    let messages = active_conversation_id
                        .as_ref()
                        .and_then(|cid| s.list_messages(cid).ok())
                        .unwrap_or_default();
                    let summary = snapshot_summary(&snap_c.read().unwrap());
                    emit(
                        &ev_c,
                        &rep_c,
                        AppEvent::InitialStateLoaded {
                            collections,
                            documents,
                            conversations,
                            active_conversation_id,
                            messages,
                            index_summary: summary,
                            has_api_key: prov_c.has_credentials(),
                            masked_key: prov_c.masked_key(),
                        },
                    );
                });
            }
            AppCommand::CreateCollection { name } => {
                let store_c = Arc::clone(&store);
                let ev_c = ev_tx.clone();
                let rep_c = Arc::clone(&repaint);
                tokio::task::spawn_blocking(move || {
                    let s = store_c.lock().unwrap();
                    match s.create_collection(&name) {
                        Ok(_) => {
                            let cols = s.list_collections().unwrap_or_default();
                            emit(&ev_c, &rep_c, AppEvent::CollectionsUpdated(cols));
                            emit(
                                &ev_c,
                                &rep_c,
                                AppEvent::StatusNotice {
                                    is_error: false,
                                    message: format!("Created collection '{name}'"),
                                },
                            );
                        }
                        Err(e) => emit(
                            &ev_c,
                            &rep_c,
                            AppEvent::StatusNotice {
                                is_error: true,
                                message: e.to_string(),
                            },
                        ),
                    }
                });
            }
            AppCommand::ImportFiles {
                request_id,
                collection_id,
                paths,
            } => {
                let cancel = CancellationToken::new();
                cancels
                    .lock()
                    .unwrap()
                    .insert(request_id.clone(), cancel.clone());

                let store_c = Arc::clone(&store);
                let prov_c = Arc::clone(&provider);
                let sem_c = Arc::clone(&api_sem);
                let snap_c = Arc::clone(&snapshot);
                let cfg_c = cfg.clone();
                let ev_c = ev_tx.clone();
                let rep_c = Arc::clone(&repaint);
                let cancels_c = Arc::clone(&cancels);

                tokio::spawn(async move {
                    let (fwd_tx, mut fwd_rx) = mpsc::unbounded_channel();
                    let ev_fwd = ev_c.clone();
                    let rep_fwd = Arc::clone(&rep_c);
                    let fwd_task = tokio::spawn(async move {
                        while let Some(ev) = fwd_rx.recv().await {
                            emit(&ev_fwd, &rep_fwd, ev);
                        }
                    });

                    let mut uploaded_names = Vec::new();
                    for path in paths {
                        if cancel.is_cancelled() {
                            emit(
                                &ev_c,
                                &rep_c,
                                AppEvent::Cancelled {
                                    request_id: request_id.clone(),
                                },
                            );
                            break;
                        }
                        let file_name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| "file".into());
                        match ingest_single_file(
                            Arc::clone(&store_c),
                            Arc::clone(&prov_c),
                            Arc::clone(&sem_c),
                            fwd_tx.clone(),
                            cfg_c.clone(),
                            request_id.clone(),
                            collection_id.clone(),
                            path,
                            cancel.clone(),
                        )
                        .await
                        {
                            Ok(()) => uploaded_names.push(file_name),
                            Err(FerrumError::Cancelled) => {
                                emit(
                                    &ev_c,
                                    &rep_c,
                                    AppEvent::Cancelled {
                                        request_id: request_id.clone(),
                                    },
                                );
                            }
                            Err(e) => {
                                emit(
                                    &ev_c,
                                    &rep_c,
                                    AppEvent::JobFailed {
                                        request_id: request_id.clone(),
                                        file_name,
                                        error: e.to_string(),
                                    },
                                );
                            }
                        }
                    }
                    drop(fwd_tx);
                    let _ = fwd_task.await;

                    // Always build Exact + HNSW + BM25 on upload so all 4 retrieval models run automatically.
                    refresh_snapshot_and_docs(&store_c, &snap_c, &cfg_c, true, &ev_c, &rep_c).await;

                    let updated_snap = Arc::clone(&snap_c.read().unwrap());
                    if !uploaded_names.is_empty()
                        && let Some((probe_query, probe_vec)) =
                            pick_probe_for_upload(&updated_snap, &collection_id, &uploaded_names)
                    {
                        let mut probe_cfg = cfg_c.search.clone();
                        probe_cfg.collection_id = Some(collection_id.clone());
                        if let Ok(results) = run_all_models(
                            updated_snap,
                            Arc::clone(&prov_c),
                            Arc::clone(&sem_c),
                            &cfg_c,
                            &probe_cfg,
                            &probe_query,
                            probe_vec,
                            &cancel,
                        )
                        .await
                        {
                            let trigger_label = uploaded_names.join(", ");
                            emit(
                                &ev_c,
                                &rep_c,
                                AppEvent::AllModelsCompared {
                                    request_id: request_id.clone(),
                                    trigger_label,
                                    query: probe_query,
                                    results,
                                },
                            );
                        }
                    }

                    cancels_c.lock().unwrap().remove(&request_id);
                });
            }
            AppCommand::DeleteDocument {
                document_id,
                collection_id: _,
            } => {
                let store_c = Arc::clone(&store);
                let snap_c = Arc::clone(&snapshot);
                let cfg_c = cfg.clone();
                let ev_c = ev_tx.clone();
                let rep_c = Arc::clone(&repaint);
                tokio::spawn(async move {
                    let store_del = Arc::clone(&store_c);
                    let del_res = tokio::task::spawn_blocking(move || {
                        let mut s = store_del.lock().unwrap();
                        s.delete_document(&document_id)
                    })
                    .await;
                    match del_res {
                        Ok(Ok(())) => {
                            let hnsw_on = cfg_c.enable_hnsw
                                || snap_c.read().unwrap().hnsw.is_some();
                            refresh_snapshot_and_docs(&store_c, &snap_c, &cfg_c, hnsw_on, &ev_c, &rep_c).await;
                            emit(
                                &ev_c,
                                &rep_c,
                                AppEvent::StatusNotice {
                                    is_error: false,
                                    message: "Document deleted and index invalidated".into(),
                                },
                            );
                        }
                        Ok(Err(e)) => emit(
                            &ev_c,
                            &rep_c,
                            AppEvent::StatusNotice {
                                is_error: true,
                                message: e.to_string(),
                            },
                        ),
                        Err(e) => emit(
                            &ev_c,
                            &rep_c,
                            AppEvent::StatusNotice {
                                is_error: true,
                                message: e.to_string(),
                            },
                        ),
                    }
                });
            }
            AppCommand::UpdateDocumentMetadata {
                document_id,
                collection_id: _,
                status,
                version,
                authority,
                effective_from,
                effective_to,
            } => {
                let store_c = Arc::clone(&store);
                let snap_c = Arc::clone(&snapshot);
                let cfg_c = cfg.clone();
                let ev_c = ev_tx.clone();
                let rep_c = Arc::clone(&repaint);
                tokio::spawn(async move {
                    let store_upd = Arc::clone(&store_c);
                    let res = tokio::task::spawn_blocking(move || {
                        let s = store_upd.lock().unwrap();
                        s.update_document_metadata(
                            &document_id,
                            status,
                            &version,
                            &authority,
                            effective_from.as_deref(),
                            effective_to.as_deref(),
                        )
                    })
                    .await;
                    if let Ok(Ok(())) = res {
                        let hnsw_on =
                            cfg_c.enable_hnsw || snap_c.read().unwrap().hnsw.is_some();
                        refresh_snapshot_and_docs(&store_c, &snap_c, &cfg_c, hnsw_on, &ev_c, &rep_c).await;
                        emit(
                            &ev_c,
                            &rep_c,
                            AppEvent::StatusNotice {
                                is_error: false,
                                message: "Document metadata updated".into(),
                            },
                        );
                    }
                });
            }
            AppCommand::SearchOnly {
                request_id,
                query,
                config,
            } => {
                let cancel = CancellationToken::new();
                cancels
                    .lock()
                    .unwrap()
                    .insert(request_id.clone(), cancel.clone());
                let snap = Arc::clone(&snapshot.read().unwrap());
                let prov = Arc::clone(&provider);
                let sem = Arc::clone(&api_sem);
                let store_c = Arc::clone(&store);
                let cfg_c = cfg.clone();
                let ev_c = ev_tx.clone();
                let rep_c = Arc::clone(&repaint);
                let cancels_c = Arc::clone(&cancels);

                tokio::spawn(async move {
                    let res =
                        run_retrieval(Arc::clone(&snap), prov, sem, &cfg_c, &config, &query, &cancel)
                            .await;
                    cancels_c.lock().unwrap().remove(&request_id);

                    match res {
                        Ok(outcome) => {
                            if let Some(col_id) = config.collection_id.clone() {
                                let q_c = query.clone();
                                let cfg_sc = config.clone();
                                let tim_c = outcome.timings.clone();
                                let hits_c = outcome.hits.clone();
                                let src_c = outcome.sources.clone();
                                let rev = snap.corpus_revision;
                                let _ = tokio::task::spawn_blocking(move || {
                                    if let Ok(mut s) = store_c.lock() {
                                        let _ = s.record_retrieval_run(
                                            None, &col_id, rev, &q_c, &cfg_sc, &tim_c, &hits_c,
                                            &src_c,
                                        );
                                    }
                                })
                                .await;
                            }
                            emit(
                                &ev_c,
                                &rep_c,
                                AppEvent::SearchCompleted {
                                    request_id,
                                    query,
                                    hits: outcome.sources,
                                    timings: outcome.timings,
                                },
                            );
                        }
                        Err(FerrumError::Cancelled) => {
                            emit(&ev_c, &rep_c, AppEvent::Cancelled { request_id });
                        }
                        Err(e) => {
                            emit(
                                &ev_c,
                                &rep_c,
                                AppEvent::SearchFailed {
                                    request_id,
                                    error: e.to_string(),
                                },
                            );
                        }
                    }
                });
            }
            AppCommand::CompareAllModels {
                request_id,
                query,
                config,
            } => {
                let cancel = CancellationToken::new();
                cancels
                    .lock()
                    .unwrap()
                    .insert(request_id.clone(), cancel.clone());
                let snap = Arc::clone(&snapshot.read().unwrap());
                let prov = Arc::clone(&provider);
                let sem = Arc::clone(&api_sem);
                let cfg_c = cfg.clone();
                let ev_c = ev_tx.clone();
                let rep_c = Arc::clone(&repaint);
                let cancels_c = Arc::clone(&cancels);

                tokio::spawn(async move {
                    let res = run_all_models(
                        snap,
                        prov,
                        sem,
                        &cfg_c,
                        &config,
                        &query,
                        None,
                        &cancel,
                    )
                    .await;
                    cancels_c.lock().unwrap().remove(&request_id);

                    match res {
                        Ok(results) => emit(
                            &ev_c,
                            &rep_c,
                            AppEvent::AllModelsCompared {
                                request_id,
                                trigger_label: "Retrieval Lab".to_string(),
                                query,
                                results,
                            },
                        ),
                        Err(FerrumError::Cancelled) => {
                            emit(&ev_c, &rep_c, AppEvent::Cancelled { request_id });
                        }
                        Err(e) => {
                            emit(
                                &ev_c,
                                &rep_c,
                                AppEvent::SearchFailed {
                                    request_id,
                                    error: e.to_string(),
                                },
                            );
                        }
                    }
                });
            }
            AppCommand::Ask {
                request_id,
                conversation_id,
                query,
                config,
            } => {
                let cancel = CancellationToken::new();
                cancels
                    .lock()
                    .unwrap()
                    .insert(request_id.clone(), cancel.clone());
                let snap = Arc::clone(&snapshot.read().unwrap());
                let prov = Arc::clone(&provider);
                let sem = Arc::clone(&api_sem);
                let store_c = Arc::clone(&store);
                let cfg_c = cfg.clone();
                let ev_c = ev_tx.clone();
                let rep_c = Arc::clone(&repaint);
                let cancels_c = Arc::clone(&cancels);

                tokio::spawn(async move {
                    if query.trim().is_empty() {
                        cancels_c.lock().unwrap().remove(&request_id);
                        emit(
                            &ev_c,
                            &rep_c,
                            AppEvent::AnswerFailed {
                                request_id,
                                conversation_id,
                                error: "Question cannot be empty.".into(),
                            },
                        );
                        return;
                    }

                    // Persist user turn first.
                    let user_msg = ChatMessage {
                        id: MessageId::new(),
                        conversation_id: conversation_id.clone(),
                        role: ChatRole::User,
                        body: query.clone(),
                        status: AnswerStatus::Grounded,
                        citations: Vec::new(),
                        timings: None,
                        usage: None,
                        method: Some(config.method),
                        request_id: Some(request_id.clone()),
                        created_at: now_utc(),
                    };
                    let history = {
                        let store_h = Arc::clone(&store_c);
                        let conv_c = conversation_id.clone();
                        let u_c = user_msg.clone();
                        tokio::task::spawn_blocking(move || {
                            let s = store_h.lock().unwrap();
                            let _ = s.append_message(&u_c);
                            s.list_messages(&conv_c).unwrap_or_default()
                        })
                        .await
                        .unwrap_or_default()
                    };

                    let retrieval = match run_retrieval(
                        Arc::clone(&snap),
                        Arc::clone(&prov),
                        Arc::clone(&sem),
                        &cfg_c,
                        &config,
                        &query,
                        &cancel,
                    )
                    .await
                    {
                        Ok(r) => r,
                        Err(FerrumError::Cancelled) => {
                            cancels_c.lock().unwrap().remove(&request_id);
                            emit(&ev_c, &rep_c, AppEvent::Cancelled { request_id });
                            return;
                        }
                        Err(e) => {
                            cancels_c.lock().unwrap().remove(&request_id);
                            emit(
                                &ev_c,
                                &rep_c,
                                AppEvent::AnswerFailed {
                                    request_id,
                                    conversation_id,
                                    error: e.to_string(),
                                },
                            );
                            return;
                        }
                    };

                    if retrieval.sources.is_empty() {
                        let msg = ChatMessage {
                            id: MessageId::new(),
                            conversation_id: conversation_id.clone(),
                            role: ChatRole::Assistant,
                            body: "Insufficient evidence: no indexed passages matched this query in the selected collection.".into(),
                            status: AnswerStatus::InsufficientEvidence,
                            citations: Vec::new(),
                            timings: Some(retrieval.timings),
                            usage: Some(retrieval.usage),
                            method: Some(config.method),
                            request_id: Some(request_id.clone()),
                            created_at: now_utc(),
                        };
                        let store_m = Arc::clone(&store_c);
                        let msg_c = msg.clone();
                        let _ = tokio::task::spawn_blocking(move || {
                            let s = store_m.lock().unwrap();
                            let _ = s.append_message(&msg_c);
                        })
                        .await;
                        cancels_c.lock().unwrap().remove(&request_id);
                        emit(
                            &ev_c,
                            &rep_c,
                            AppEvent::AnswerCompleted {
                                request_id,
                                message: msg,
                            },
                        );
                        return;
                    }

                    let (instructions, input) = build_prompt(&query, &history, &retrieval.sources);
                    let t_gen = Instant::now();
                    let gen_req = GenerationRequest {
                        model: cfg_c.generation_model.clone(),
                        instructions,
                        input,
                        max_output_tokens: cfg_c.max_output_tokens,
                        stream: cfg_c.enable_streaming,
                    };
                    let gen_res = {
                        let _permit = sem.acquire().await;
                        prov.generate(gen_req, cancel.clone()).await
                    };
                    cancels_c.lock().unwrap().remove(&request_id);

                    match gen_res {
                        Ok(resp) => {
                            let mut timings = retrieval.timings;
                            timings.generation_ms = t_gen.elapsed().as_secs_f64() * 1000.0;
                            timings.total_ms += timings.generation_ms;

                            let mut usage = retrieval.usage;
                            usage.prompt_tokens = resp.usage.prompt_tokens;
                            usage.completion_tokens = resp.usage.completion_tokens;

                            let (status, _valid, _invalid) =
                                validate_citations(&resp.text, &retrieval.sources);

                            let msg = ChatMessage {
                                id: MessageId::new(),
                                conversation_id: conversation_id.clone(),
                                role: ChatRole::Assistant,
                                body: resp.text,
                                status,
                                citations: retrieval.sources.clone(),
                                timings: Some(timings.clone()),
                                usage: Some(usage),
                                method: Some(config.method),
                                request_id: Some(request_id.clone()),
                                created_at: now_utc(),
                            };

                            let store_save = Arc::clone(&store_c);
                            let msg_c = msg.clone();
                            let col_opt = config.collection_id.clone();
                            let rev = snap.corpus_revision;
                            let q_c = query.clone();
                            let cfg_sc = config.clone();
                            let hits_c = retrieval.hits.clone();
                            let src_c = retrieval.sources.clone();
                            let _ = tokio::task::spawn_blocking(move || {
                                let mut s = store_save.lock().unwrap();
                                let _ = s.append_message(&msg_c);
                                if let Some(col_id) = col_opt {
                                    let _ = s.record_retrieval_run(
                                        Some(&msg_c.id),
                                        &col_id,
                                        rev,
                                        &q_c,
                                        &cfg_sc,
                                        &timings,
                                        &hits_c,
                                        &src_c,
                                    );
                                }
                            })
                            .await;

                            emit(
                                &ev_c,
                                &rep_c,
                                AppEvent::AnswerCompleted {
                                    request_id,
                                    message: msg,
                                },
                            );
                        }
                        Err(FerrumError::Cancelled) => {
                            emit(&ev_c, &rep_c, AppEvent::Cancelled { request_id });
                        }
                        Err(e) => {
                            emit(
                                &ev_c,
                                &rep_c,
                                AppEvent::AnswerFailed {
                                    request_id,
                                    conversation_id,
                                    error: e.to_string(),
                                },
                            );
                        }
                    }
                });
            }
            AppCommand::RebuildIndex {
                request_id: _,
                build_hnsw,
            } => {
                let store_c = Arc::clone(&store);
                let snap_c = Arc::clone(&snapshot);
                let cfg_c = cfg.clone();
                let ev_c = ev_tx.clone();
                let rep_c = Arc::clone(&repaint);
                tokio::spawn(async move {
                    refresh_snapshot_and_docs(&store_c, &snap_c, &cfg_c, build_hnsw, &ev_c, &rep_c)
                        .await;
                    emit(
                        &ev_c,
                        &rep_c,
                        AppEvent::StatusNotice {
                            is_error: false,
                            message: if build_hnsw {
                                "Rebuilt VectorDB (Exact + HNSW + BM25) snapshot".into()
                            } else {
                                "Refreshed VectorDB (Exact + BM25) snapshot".into()
                            },
                        },
                    );
                });
            }
            AppCommand::CreateConversation {
                collection_id,
                title,
            } => {
                let store_c = Arc::clone(&store);
                let ev_c = ev_tx.clone();
                let rep_c = Arc::clone(&repaint);
                tokio::task::spawn_blocking(move || {
                    let s = store_c.lock().unwrap();
                    if let Ok(conv) = s.create_conversation(&collection_id, &title) {
                        let conversations = s.list_conversations(None).unwrap_or_default();
                        emit(
                            &ev_c,
                            &rep_c,
                            AppEvent::ConversationsUpdated {
                                conversations,
                                active_id: Some(conv.id.clone()),
                            },
                        );
                        emit(
                            &ev_c,
                            &rep_c,
                            AppEvent::MessagesLoaded {
                                conversation_id: conv.id,
                                messages: Vec::new(),
                            },
                        );
                    }
                });
            }
            AppCommand::SelectConversation { conversation_id } => {
                let store_c = Arc::clone(&store);
                let ev_c = ev_tx.clone();
                let rep_c = Arc::clone(&repaint);
                tokio::task::spawn_blocking(move || {
                    let s = store_c.lock().unwrap();
                    let messages = s.list_messages(&conversation_id).unwrap_or_default();
                    emit(
                        &ev_c,
                        &rep_c,
                        AppEvent::MessagesLoaded {
                            conversation_id,
                            messages,
                        },
                    );
                });
            }
            AppCommand::ClearChatHistory => {
                let store_c = Arc::clone(&store);
                let ev_c = ev_tx.clone();
                let rep_c = Arc::clone(&repaint);
                tokio::task::spawn_blocking(move || {
                    let s = store_c.lock().unwrap();
                    let _ = s.clear_chat_history();
                    let cols = s.list_collections().unwrap_or_default();
                    let mut conversations = Vec::new();
                    if let Some(first) = cols.first()
                        && let Ok(c) = s.create_conversation(&first.id, "New Research Session")
                    {
                        conversations.push(c);
                    }
                    let active_id = conversations.first().map(|c| c.id.clone());
                    emit(
                        &ev_c,
                        &rep_c,
                        AppEvent::ConversationsUpdated {
                            conversations,
                            active_id: active_id.clone(),
                        },
                    );
                    if let Some(cid) = active_id {
                        emit(
                            &ev_c,
                            &rep_c,
                            AppEvent::MessagesLoaded {
                                conversation_id: cid,
                                messages: Vec::new(),
                            },
                        );
                    }
                });
            }
            AppCommand::TestConnection { request_id } => {
                let cancel = CancellationToken::new();
                cancels
                    .lock()
                    .unwrap()
                    .insert(request_id.clone(), cancel.clone());
                let prov = Arc::clone(&provider);
                let ev_c = ev_tx.clone();
                let rep_c = Arc::clone(&repaint);
                let cancels_c = Arc::clone(&cancels);
                tokio::spawn(async move {
                    let res = prov.test_connection(cancel).await;
                    cancels_c.lock().unwrap().remove(&request_id);
                    match res {
                        Ok(msg) => emit(
                            &ev_c,
                            &rep_c,
                            AppEvent::ConnectionTested {
                                request_id,
                                ok: true,
                                message: msg,
                            },
                        ),
                        Err(e) => emit(
                            &ev_c,
                            &rep_c,
                            AppEvent::ConnectionTested {
                                request_id,
                                ok: false,
                                message: e.to_string(),
                            },
                        ),
                    }
                });
            }
            AppCommand::SetApiKey { raw_key } => {
                let parsed = raw_key.and_then(ApiKey::new);
                if let Some(k) = &parsed {
                    k.save_to_keychain();
                } else {
                    ApiKey::clear_keychain();
                }
                provider.set_api_key(parsed);
                emit(
                    &ev_tx,
                    &repaint,
                    AppEvent::CredentialsUpdated {
                        has_api_key: provider.has_credentials(),
                        masked_key: provider.masked_key(),
                    },
                );
            }
            AppCommand::UpdateConfig { config } => {
                if let Err(e) = config.validate() {
                    emit(
                        &ev_tx,
                        &repaint,
                        AppEvent::StatusNotice {
                            is_error: true,
                            message: e.to_string(),
                        },
                    );
                    continue;
                }
                provider.update_settings(
                    config.openai_base_url.clone(),
                    config.connect_timeout_secs,
                    config.request_timeout_secs,
                    config.stream_idle_timeout_secs,
                    config.max_retries,
                );
                api_sem = Arc::new(Semaphore::new(config.max_concurrent_requests.max(1)));
                cfg = *config;
                if let Ok(json) = serde_json::to_string(&cfg) {
                    let store_s = Arc::clone(&store);
                    let _ = tokio::task::spawn_blocking(move || {
                        if let Ok(s) = store_s.lock() {
                            let _ = s.save_setting("app_config", &json);
                        }
                    })
                    .await;
                }
                emit(
                    &ev_tx,
                    &repaint,
                    AppEvent::StatusNotice {
                        is_error: false,
                        message: "Settings saved and applied".into(),
                    },
                );
            }
            AppCommand::Cancel { request_id } => {
                if let Some(tok) = cancels.lock().unwrap().get(&request_id) {
                    tok.cancel();
                }
            }
        }
    }
}

async fn refresh_snapshot_and_docs(
    store: &Arc<Mutex<Store>>,
    snapshot: &Arc<RwLock<Arc<IndexSnapshot>>>,
    cfg: &AppConfig,
    build_hnsw: bool,
    ev_tx: &mpsc::UnboundedSender<AppEvent>,
    repaint: &Arc<dyn Fn() + Send + Sync>,
) {
    let store_c = Arc::clone(store);
    let cfg_c = cfg.clone();
    let res = tokio::task::spawn_blocking(move || -> Result<_, FerrumError> {
        let s = store_c.lock().unwrap();
        let spec = EmbeddingSpec::openai_default(&cfg_c.embedding_model, cfg_c.embedding_dims);
        let hnsw_params = HnswParams {
            m: cfg_c.hnsw_m,
            m0: cfg_c.hnsw_m0,
            ef_construction: cfg_c.hnsw_ef_construction,
            ef_search: cfg_c.search.hnsw_ef_search,
            seed: 42,
        };
        let snap = load_snapshot_with_disk_hnsw(&s, &cfg_c, &spec, build_hnsw, hnsw_params)?;
        let docs = s.list_documents(None)?;
        Ok((snap, docs))
    })
    .await;

    if let Ok(Ok((new_snap, docs))) = res {
        let summary = snapshot_summary(&new_snap);
        *snapshot.write().unwrap() = Arc::new(new_snap);
        emit(ev_tx, repaint, AppEvent::DocumentsUpdated(docs));
        emit(ev_tx, repaint, AppEvent::IndexStatsUpdated(summary));
    }
}

fn load_snapshot_with_disk_hnsw(
    store: &Store,
    cfg: &AppConfig,
    spec: &EmbeddingSpec,
    build_hnsw: bool,
    hnsw_params: HnswParams,
) -> Result<IndexSnapshot, FerrumError> {
    if !build_hnsw {
        return store.load_index_snapshot(spec, false, hnsw_params);
    }
    let mut snap = store.load_index_snapshot(spec, false, hnsw_params)?;
    if snap.dense.is_empty() {
        return Ok(snap);
    }
    let hnsw_path = cfg.vector_index_path.join("hnsw.bin");
    if let Ok(loaded) = ferrum_index::HnswIndex::load_snapshot(&hnsw_path, spec, snap.corpus_revision)
        && loaded.len() == snap.dense.len()
    {
        snap.hnsw = Some(loaded);
        return Ok(snap);
    }
    let built = ferrum_index::HnswIndex::build_from_flat(&snap.dense, hnsw_params, snap.corpus_revision)?;
    let _ = built.save_snapshot(&hnsw_path);
    snap.hnsw = Some(built);
    Ok(snap)
}

fn pick_probe_for_upload(
    snap: &IndexSnapshot,
    collection_id: &ferrum_types::CollectionId,
    uploaded_names: &[String],
) -> Option<(String, Option<Vec<f32>>)> {
    let eligible = snap.collection_chunks.get(collection_id)?;
    let mut best: Option<&ferrum_index::SnapshotChunkMeta> = None;
    for cid in eligible {
        let Some(meta) = snap.chunks.get(cid) else {
            continue;
        };
        if !uploaded_names.iter().any(|n| n == &meta.document_title) {
            continue;
        }
        let replace = match best {
            None => true,
            Some(cur) => meta.chunk.ordinal < cur.chunk.ordinal,
        };
        if replace {
            best = Some(meta);
        }
    }
    let chosen = best.or_else(|| eligible.iter().find_map(|cid| snap.chunks.get(cid)))?;
    let words: Vec<&str> = chosen.chunk.text.split_whitespace().take(12).collect();
    if words.is_empty() {
        return None;
    }
    let probe_query = words.join(" ");
    let probe_vec = snap.dense.vector_of(&chosen.chunk.id).map(|v| v.to_vec());
    Some((probe_query, probe_vec))
}

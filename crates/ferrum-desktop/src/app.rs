use crate::state::{ActiveJobView, AppState, BannerNotice, Route};
use crate::theme::{
    apply_theme, bold, install_figtree_fonts, medium, pill_badge, semibold,
};
use crate::views::evaluation::{EvalChannel, show_evaluation};
use crate::views::{chat::show_chat, documents::show_documents, lab::show_lab, settings::show_settings};
use crate::widgets::{error_banner::show_banner, progress::show_jobs_panel, source_card::show_source_inspector};
use egui::{CornerRadius, Margin, Stroke};
use ferrum_rag::{AppCommand, AppEvent, CoordinatorHandle};
use ferrum_types::{AppConfig, GenerationState, RequestId};
use tokio::sync::mpsc;

pub struct FerrumApp {
    state: AppState,
    coord: CoordinatorHandle,
    ev_rx: mpsc::UnboundedReceiver<AppEvent>,
    rt: tokio::runtime::Handle,
    eval_ch: EvalChannel,
    fonts_installed: bool,
}

impl FerrumApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        config: AppConfig,
        coord: CoordinatorHandle,
        ev_rx: mpsc::UnboundedReceiver<AppEvent>,
        rt: tokio::runtime::Handle,
    ) -> Self {
        install_figtree_fonts(&cc.egui_ctx);
        coord.send(AppCommand::LoadInitialState);
        Self {
            state: AppState::new(config),
            coord,
            ev_rx,
            rt,
            eval_ch: EvalChannel::default(),
            fonts_installed: true,
        }
    }

    fn drain_events(&mut self) {
        for _ in 0..32 {
            let Ok(ev) = self.ev_rx.try_recv() else {
                break;
            };
            match ev {
                AppEvent::InitialStateLoaded {
                    collections,
                    documents,
                    conversations,
                    active_conversation_id,
                    messages,
                    index_summary,
                    has_api_key,
                    masked_key,
                } => {
                    if self.state.selected_collection_id.is_none() {
                        self.state.selected_collection_id = collections.first().map(|c| c.id.clone());
                    }
                    self.state.collections = collections;
                    self.state.documents = documents;
                    self.state.conversations = conversations;
                    self.state.active_conversation_id = active_conversation_id;
                    self.state.messages = messages;
                    self.state.index_summary = index_summary;
                    self.state.has_api_key = has_api_key;
                    self.state.masked_key = masked_key;
                }
                AppEvent::CollectionsUpdated(cols) => {
                    if self.state.selected_collection_id.is_none() {
                        self.state.selected_collection_id = cols.first().map(|c| c.id.clone());
                    }
                    self.state.collections = cols;
                }
                AppEvent::DocumentsUpdated(docs) => {
                    self.state.documents = docs;
                }
                AppEvent::ConversationsUpdated {
                    conversations,
                    active_id,
                } => {
                    self.state.conversations = conversations;
                    self.state.active_conversation_id = active_id;
                }
                AppEvent::MessagesLoaded {
                    conversation_id,
                    messages,
                } => {
                    if self.state.active_conversation_id.as_ref() == Some(&conversation_id) {
                        self.state.messages = messages;
                    }
                }
                AppEvent::IndexStatsUpdated(summary) => {
                    self.state.index_summary = summary;
                }
                AppEvent::JobProgress {
                    request_id,
                    job_id,
                    file_name,
                    stage,
                    progress,
                    warnings,
                } => {
                    if let Some(j) = self
                        .state
                        .active_jobs
                        .iter_mut()
                        .find(|j| j.request_id == request_id && j.file_name == file_name)
                    {
                        j.job_id = Some(job_id);
                        j.stage = stage;
                        j.progress = progress;
                        j.warnings = warnings;
                    } else {
                        self.state.active_jobs.push(ActiveJobView {
                            request_id,
                            job_id: Some(job_id),
                            file_name,
                            stage,
                            progress,
                            warnings,
                        });
                    }
                }
                AppEvent::JobFinished {
                    request_id,
                    job_id: _,
                    file_name,
                    state: gen_state,
                    warnings,
                } => {
                    self.state
                        .active_jobs
                        .retain(|j| !(j.request_id == request_id && j.file_name == file_name));
                    self.state.pending_requests.remove(&request_id);
                    if !warnings.is_empty() {
                        self.state.banner = Some(BannerNotice {
                            is_error: false,
                            message: format!(
                                "Ingested '{file_name}' ({}) with {} warning(s): {}",
                                gen_state.as_str(),
                                warnings.len(),
                                warnings[0]
                            ),
                        });
                    } else {
                        self.state.banner = Some(BannerNotice {
                            is_error: false,
                            message: format!("Ingested '{file_name}' into VectorDB & SQLite."),
                        });
                    }
                }
                AppEvent::JobFailed {
                    request_id,
                    file_name,
                    error,
                } => {
                    self.state
                        .active_jobs
                        .retain(|j| !(j.request_id == request_id && j.file_name == file_name));
                    self.state.pending_requests.remove(&request_id);
                    self.state.banner = Some(BannerNotice {
                        is_error: true,
                        message: format!("{file_name}: {error}"),
                    });
                }
                AppEvent::SearchCompleted {
                    request_id,
                    query: _,
                    hits,
                    timings,
                } => {
                    self.state.pending_requests.remove(&request_id);
                    if self.state.pending_lab_request.as_ref() == Some(&request_id) {
                        self.state.pending_lab_request = None;
                        self.state.lab_hits = hits;
                        self.state.lab_timings = Some(timings);
                    }
                }
                AppEvent::AllModelsCompared {
                    request_id,
                    trigger_label,
                    query,
                    results,
                } => {
                    self.state.pending_requests.remove(&request_id);
                    if self.state.pending_lab_request.as_ref() == Some(&request_id) {
                        self.state.pending_lab_request = None;
                    }
                    if self.state.lab_query.trim().is_empty() {
                        self.state.lab_query = query.clone();
                    }
                    if self.state.inspected_source.is_none()
                        && let Some(first_hit) = results.iter().find_map(|r| r.hits.first())
                    {
                        self.state.inspected_source = Some(first_hit.clone());
                    }
                    self.state.comparison_label = trigger_label;
                    self.state.comparison_query = query;
                    self.state.comparison_results = results;
                }
                AppEvent::SearchFailed { request_id, error } => {
                    self.state.pending_requests.remove(&request_id);
                    if self.state.pending_lab_request.as_ref() == Some(&request_id) {
                        self.state.pending_lab_request = None;
                    }
                    self.state.banner = Some(BannerNotice {
                        is_error: true,
                        message: error,
                    });
                }
                AppEvent::AnswerCompleted {
                    request_id,
                    message,
                } => {
                    self.state.pending_requests.remove(&request_id);
                    if self.state.pending_chat_request.as_ref() == Some(&request_id) {
                        self.state.pending_chat_request = None;
                    }
                    if self.state.active_conversation_id.as_ref() == Some(&message.conversation_id) {
                        self.coord.send(AppCommand::SelectConversation {
                            conversation_id: message.conversation_id.clone(),
                        });
                    }
                    if let Some(first_src) = message.citations.first() {
                        self.state.inspected_source = Some(first_src.clone());
                    }
                }
                AppEvent::AnswerFailed {
                    request_id,
                    conversation_id,
                    error,
                } => {
                    self.state.pending_requests.remove(&request_id);
                    if self.state.pending_chat_request.as_ref() == Some(&request_id) {
                        self.state.pending_chat_request = None;
                    }
                    self.coord.send(AppCommand::SelectConversation { conversation_id });
                    self.state.banner = Some(BannerNotice {
                        is_error: true,
                        message: error,
                    });
                }
                AppEvent::ConnectionTested {
                    request_id,
                    ok,
                    message,
                } => {
                    self.state.pending_requests.remove(&request_id);
                    self.state.connection_status = Some((ok, message));
                }
                AppEvent::CredentialsUpdated {
                    has_api_key,
                    masked_key,
                } => {
                    self.state.has_api_key = has_api_key;
                    self.state.masked_key = masked_key;
                }
                AppEvent::Cancelled { request_id } => {
                    self.state.pending_requests.remove(&request_id);
                    if self.state.pending_chat_request.as_ref() == Some(&request_id) {
                        self.state.pending_chat_request = None;
                    }
                    self.state.active_jobs.retain(|j| j.request_id != request_id);
                    self.state.banner = Some(BannerNotice {
                        is_error: false,
                        message: "Operation cancelled.".into(),
                    });
                }
                AppEvent::StatusNotice { is_error, message } => {
                    self.state.banner = Some(BannerNotice { is_error, message });
                }
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        let paths: Vec<_> = dropped.into_iter().map(|f| f.path().to_path_buf()).collect();
        if paths.is_empty() {
            return;
        }
        let Some(col_id) = self.state.selected_collection_id.clone() else {
            return;
        };
        let req_id = RequestId::new();
        for path in &paths {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "file".into());
            self.state.active_jobs.push(ActiveJobView {
                request_id: req_id.clone(),
                job_id: None,
                file_name: name,
                stage: GenerationState::Queued,
                progress: 0.05,
                warnings: Vec::new(),
            });
        }
        self.state.pending_requests.insert(req_id.clone());
        self.coord.send(AppCommand::ImportFiles {
            request_id: req_id,
            collection_id: col_id,
            paths,
        });
        self.state.route = Route::Documents;
    }
}

impl eframe::App for FerrumApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.fonts_installed {
            install_figtree_fonts(&ctx);
            self.fonts_installed = true;
        }
        self.drain_events();
        self.handle_dropped_files(&ctx);

        let p = apply_theme(&ctx, self.state.config.dark_mode, self.state.config.ui_zoom);

        // Bottom Status Bar.
        egui::Panel::bottom("status_bar")
            .exact_size(30.0)
            .frame(
                egui::Frame::new()
                    .fill(p.bg_sidebar)
                    .stroke(Stroke::new(1.0, p.border_subtle))
                    .inner_margin(Margin::symmetric(14, 5)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let dot_color = if self.state.has_api_key {
                        p.success
                    } else {
                        p.warning
                    };
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 4.0, dot_color);

                    let provider_txt = if self.state.has_api_key {
                        "OpenAI Ready"
                    } else {
                        "API Key Missing"
                    };
                    ui.label(medium(provider_txt, 11.5, p.text_secondary));
                    ui.separator();

                    let idx = &self.state.index_summary;
                    let hnsw_txt = if idx.hnsw_built {
                        format!("HNSW {} nodes", idx.hnsw_nodes)
                    } else {
                        "HNSW off".to_string()
                    };
                    ui.label(medium(
                        format!(
                            "VectorDB: {} chunks ({}d) · {} · BM25 {} docs · rev {}",
                            idx.total_chunks,
                            idx.dense_dims,
                            hnsw_txt,
                            idx.bm25_docs,
                            idx.corpus_revision
                        ),
                        11.5,
                        p.text_secondary,
                    ));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(medium(
                            format!("SQLite: {}", self.state.config.database_path.display()),
                            11.5,
                            p.text_muted,
                        ));
                        if !self.state.active_jobs.is_empty() {
                            ui.separator();
                            ui.label(medium(
                                format!("Jobs: {}", self.state.active_jobs.len()),
                                11.5,
                                p.info,
                            ));
                        }
                    });
                });
            });

        // Left Navigation Rail.
        egui::Panel::left("nav_sidebar")
            .exact_size(226.0)
            .frame(
                egui::Frame::new()
                    .fill(p.bg_sidebar)
                    .stroke(Stroke::new(1.0, p.border_subtle))
                    .inner_margin(Margin::same(14)),
            )
            .show(ui, |ui| {
                // Brand Mark + Wordmark.
                ui.horizontal(|ui| {
                    let (icon_rect, _) =
                        ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(icon_rect, CornerRadius::same(7), p.accent_soft);
                    painter.rect_stroke(
                        icon_rect,
                        CornerRadius::same(7),
                        Stroke::new(1.2, p.accent),
                        egui::StrokeKind::Inside,
                    );
                    let c = icon_rect.center();
                    painter.line_segment(
                        [egui::pos2(c.x - 6.0, c.y - 5.0), egui::pos2(c.x + 6.0, c.y - 5.0)],
                        Stroke::new(2.0, p.copper),
                    );
                    painter.line_segment(
                        [egui::pos2(c.x - 6.0, c.y - 5.0), egui::pos2(c.x - 6.0, c.y + 6.0)],
                        Stroke::new(2.0, p.text_primary),
                    );
                    painter.line_segment(
                        [egui::pos2(c.x - 6.0, c.y + 0.5), egui::pos2(c.x + 3.5, c.y + 0.5)],
                        Stroke::new(2.0, p.accent),
                    );

                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(bold("Ferrum", 17.5, p.text_primary));
                        ui.label(medium("Local RAG & VectorDB", 11.0, p.text_muted));
                    });
                });

                ui.add_space(12.0);

                // Collection Picker.
                ui.label(medium("COLLECTION", 10.5, p.text_muted));
                ui.add_space(3.0);
                let col_name = self
                    .state
                    .active_collection()
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| "All Collections".to_string());
                egui::ComboBox::from_id_salt("sidebar_collection")
                    .selected_text(col_name)
                    .width(196.0)
                    .show_ui(ui, |ui| {
                        for col in &self.state.collections {
                            let sel = self.state.selected_collection_id.as_ref() == Some(&col.id);
                            if ui.selectable_label(sel, &col.name).clicked() {
                                self.state.selected_collection_id = Some(col.id.clone());
                            }
                        }
                    });

                ui.add_space(14.0);
                ui.label(medium("WORKSPACE", 10.5, p.text_muted));
                ui.add_space(4.0);

                for route in Route::ALL {
                    let selected = self.state.route == route;
                    let fill = if selected {
                        p.accent_soft
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    let stroke = if selected {
                        Stroke::new(1.0, p.accent)
                    } else {
                        Stroke::NONE
                    };
                    let text_col = if selected {
                        p.text_primary
                    } else {
                        p.text_secondary
                    };

                    let btn = egui::Button::new(semibold(route.label(), 13.5, text_col))
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(8))
                        .min_size(egui::vec2(196.0, 34.0));

                    if ui.add(btn).clicked() {
                        self.state.route = route;
                    }
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    if let Some(cancel_req) =
                        show_jobs_panel(ui, &p, &self.state.active_jobs)
                    {
                        self.coord.send(AppCommand::Cancel {
                            request_id: cancel_req,
                        });
                    }
                });
            });

        // Right Collapsible Source Inspector.
        if self.state.inspector_open {
            egui::Panel::right("source_inspector")
                .resizable(true)
                .default_size(320.0)
                .min_size(250.0)
                .max_size(480.0)
                .frame(
                    egui::Frame::new()
                        .fill(p.bg_sidebar)
                        .stroke(Stroke::new(1.0, p.border_subtle))
                        .inner_margin(Margin::same(14)),
                )
                .show(ui, |ui| {
                    show_source_inspector(ui, &p, self.state.inspected_source.as_ref());
                });
        }

        // Main Center Workspace.
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.bg_canvas)
                    .inner_margin(Margin::same(16)),
            )
            .show(ui, |ui| {
                // Header bar.
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(bold(self.state.route.label(), 20.0, p.text_primary));
                        ui.label(medium(self.state.route.subtitle(), 12.0, p.text_muted));
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let insp_label = if self.state.inspector_open {
                            "Hide Inspector"
                        } else {
                            "Show Inspector"
                        };
                        if ui.button(insp_label).clicked() {
                            self.state.inspector_open = !self.state.inspector_open;
                        }
                        let theme_label = if self.state.config.dark_mode {
                            "Light Theme"
                        } else {
                            "Dark Theme"
                        };
                        if ui.button(theme_label).clicked() {
                            self.state.config.dark_mode = !self.state.config.dark_mode;
                        }
                        if !self.state.pending_requests.is_empty() {
                            pill_badge(ui, "Working...", p.info, p.info_soft);
                        }
                    });
                });

                ui.add_space(10.0);
                show_banner(ui, &p, &mut self.state.banner);

                match self.state.route {
                    Route::Chat => show_chat(ui, &p, &mut self.state, &self.coord),
                    Route::Documents => show_documents(ui, &p, &mut self.state, &self.coord),
                    Route::RetrievalLab => show_lab(ui, &p, &mut self.state, &self.coord),
                    Route::Evaluation => show_evaluation(
                        ui,
                        &p,
                        &mut self.state,
                        &self.coord,
                        &self.rt,
                        &self.eval_ch,
                    ),
                    Route::Settings => show_settings(ui, &p, &mut self.state, &self.coord),
                }
            });
    }
}

use crate::state::AppState;
use crate::theme::{FerrumPalette, card_frame, medium, pill_badge, semibold};
use egui::CornerRadius;
use ferrum_rag::{AppCommand, CoordinatorHandle};
use ferrum_types::RequestId;

pub fn show_settings(
    ui: &mut egui::Ui,
    p: &FerrumPalette,
    state: &mut AppState,
    coord: &CoordinatorHandle,
) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        // 1. OpenAI Credentials.
        card_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(semibold("OpenAI Provider & Credentials", 15.0, p.text_primary));
                if state.has_api_key {
                    pill_badge(
                        ui,
                        state.masked_key.as_deref().unwrap_or("Configured"),
                        p.success,
                        p.success_soft,
                    );
                } else {
                    pill_badge(ui, "API Key Missing", p.warning, p.warning_soft);
                }
            });
            ui.add_space(6.0);
            ui.label(medium(
                "Selected query text and evidence chunks are transmitted to OpenAI over HTTPS (store=false). Keys are never saved to SQLite or logs.",
                12.0,
                p.text_muted,
            ));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut state.api_key_draft)
                        .password(true)
                        .hint_text("Enter session OPENAI_API_KEY (overrides .env for this session)...")
                        .desired_width(300.0),
                );
                if ui.button("Apply Key").clicked() && !state.api_key_draft.trim().is_empty() {
                    let key = state.api_key_draft.trim().to_string();
                    state.api_key_draft.clear();
                    coord.send(AppCommand::SetApiKey { raw_key: Some(key) });
                }
                if ui.button("Clear Key").clicked() {
                    coord.send(AppCommand::SetApiKey { raw_key: None });
                }
                if ui.button("Test Connection").clicked() {
                    let req_id = RequestId::new();
                    state.pending_requests.insert(req_id.clone());
                    coord.send(AppCommand::TestConnection { request_id: req_id });
                }
            });
            if let Some((ok, msg)) = &state.connection_status {
                ui.add_space(6.0);
                pill_badge(
                    ui,
                    msg,
                    if *ok { p.success } else { p.danger },
                    if *ok { p.success_soft } else { p.danger_soft },
                );
            }
        });

        ui.add_space(10.0);

        // 2. Models & Ingestion Limits.
        card_frame(p).show(ui, |ui| {
            ui.label(semibold("Models, Chunking & Limits", 15.0, p.text_primary));
            ui.add_space(8.0);

            egui::Grid::new("settings_grid")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    ui.label(medium("Base URL", 12.5, p.text_secondary));
                    ui.add(egui::TextEdit::singleline(&mut state.config.openai_base_url).desired_width(300.0));
                    ui.end_row();

                    ui.label(medium("Embedding Model", 12.5, p.text_secondary));
                    ui.add(egui::TextEdit::singleline(&mut state.config.embedding_model).desired_width(240.0));
                    ui.end_row();

                    ui.label(medium("Generation Model", 12.5, p.text_secondary));
                    ui.add(egui::TextEdit::singleline(&mut state.config.generation_model).desired_width(240.0));
                    ui.end_row();

                    ui.label(medium("Chunk Target / Overlap / Max", 12.5, p.text_secondary));
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut state.config.chunk.target_tokens).range(64..=2048));
                        ui.add(egui::DragValue::new(&mut state.config.chunk.overlap_tokens).range(0..=512));
                        ui.add(egui::DragValue::new(&mut state.config.chunk.max_tokens).range(64..=4096));
                    });
                    ui.end_row();

                    ui.label(medium("Max File MB / Max PDF Pages", 12.5, p.text_secondary));
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut state.config.max_file_size_mb).range(1..=500));
                        ui.add(egui::DragValue::new(&mut state.config.max_pdf_pages).range(1..=5000));
                    });
                    ui.end_row();
                });

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut state.config.enable_embedding_cache, "Embedding Cache");
                ui.checkbox(&mut state.config.enable_hnsw, "Build HNSW Graph");
                ui.checkbox(&mut state.config.enable_streaming, "Stream Responses (SSE)");
            });

            ui.add_space(8.0);
            let apply_btn = egui::Button::new(medium("Apply Settings", 13.0, egui::Color32::WHITE))
                .fill(p.accent)
                .corner_radius(CornerRadius::same(8));
            if ui.add(apply_btn).clicked() {
                coord.send(AppCommand::UpdateConfig {
                    config: Box::new(state.config.clone()),
                });
            }
        });

        ui.add_space(10.0);

        // 3. Appearance & Workspace Storage.
        card_frame(p).show(ui, |ui| {
            ui.label(semibold("Appearance & Local Storage", 15.0, p.text_primary));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut state.config.dark_mode, "Obsidian Dark Theme");
                ui.separator();
                ui.add(egui::Slider::new(&mut state.config.ui_zoom, 0.85..=1.30).text("UI Zoom"));
            });
            ui.add_space(6.0);
            ui.label(medium(
                format!("SQLite DB: {}", state.config.database_path.display()),
                12.0,
                p.text_secondary,
            ));
            ui.label(medium(
                format!("Managed Originals: {}", state.config.documents_path.display()),
                12.0,
                p.text_secondary,
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Rebuild VectorDB").clicked() {
                    coord.send(AppCommand::RebuildIndex {
                        request_id: RequestId::new(),
                        build_hnsw: state.config.enable_hnsw,
                    });
                }
                if ui.button("Clear Chat History").clicked() {
                    coord.send(AppCommand::ClearChatHistory);
                }
            });
        });
    });
}

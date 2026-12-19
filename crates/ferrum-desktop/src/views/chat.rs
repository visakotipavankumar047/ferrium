use crate::state::{AppState, Route};
use crate::theme::{FerrumPalette, card_frame, medium, pill_badge, semibold};
use egui::{CornerRadius, Margin, Stroke};
use ferrum_rag::{AppCommand, CoordinatorHandle};
use ferrum_types::{AnswerStatus, ChatRole, RequestId, SearchMethod};

pub fn show_chat(
    ui: &mut egui::Ui,
    p: &FerrumPalette,
    state: &mut AppState,
    coord: &CoordinatorHandle,
) {
    // Top bar: conversation switcher + search mode pills.
    egui::Frame::new()
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let active_title = state
                    .conversations
                    .iter()
                    .find(|c| Some(&c.id) == state.active_conversation_id.as_ref())
                    .map(|c| c.title.clone())
                    .unwrap_or_else(|| "Select session".to_string());

                egui::ComboBox::from_id_salt("conv_picker")
                    .selected_text(active_title)
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        for conv in &state.conversations {
                            let selected = Some(&conv.id) == state.active_conversation_id.as_ref();
                            if ui.selectable_label(selected, &conv.title).clicked() {
                                state.active_conversation_id = Some(conv.id.clone());
                                coord.send(AppCommand::SelectConversation {
                                    conversation_id: conv.id.clone(),
                                });
                            }
                        }
                    });

                if ui.button("+ New Chat").clicked()
                    && let Some(col_id) = state.selected_collection_id.clone()
                {
                    let n = state.conversations.len() + 1;
                    coord.send(AppCommand::CreateConversation {
                        collection_id: col_id,
                        title: format!("Session {n}"),
                    });
                }

                ui.separator();

                for method in [
                    SearchMethod::Exact,
                    SearchMethod::Hnsw,
                    SearchMethod::Bm25,
                    SearchMethod::Hybrid,
                ] {
                    let active = state.config.search.method == method;
                    let btn = egui::Button::new(medium(
                        method.label(),
                        12.0,
                        if active { egui::Color32::WHITE } else { p.text_secondary },
                    ))
                    .fill(if active { p.accent } else { p.bg_elevated })
                    .corner_radius(CornerRadius::same(7));
                    if ui.add(btn).clicked() {
                        state.config.search.method = method;
                    }
                }

                ui.checkbox(&mut state.config.search.mmr_enabled, "MMR");
            });
        });

    ui.add_space(10.0);

    // Reserve composer height at bottom, scroll messages above.
    let composer_height = 104.0;
    let avail_h = (ui.available_height() - composer_height).max(160.0);

    egui::ScrollArea::vertical()
        .id_salt("chat_scroll")
        .max_height(avail_h)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            if state.messages.is_empty() {
                card_frame(p).show(ui, |ui| {
                    ui.label(semibold("Ask grounded questions across your local corpus", 16.0, p.text_primary));
                    ui.add_space(4.0);
                    ui.label(medium(
                        "Every answer cites exact [S#] passages with original PDF page numbers. Inspect any source chip in the right panel.",
                        13.0,
                        p.text_secondary,
                    ));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if state.documents.is_empty()
                            && ui.button("Import PDF / TXT Documents").clicked()
                        {
                            state.route = Route::Documents;
                        }
                        if !state.has_api_key && ui.button("Configure OpenAI Key").clicked() {
                            state.route = Route::Settings;
                        }
                    });
                });
                return;
            }

            let mut retry_query: Option<String> = None;
            for (msg_idx, msg) in state.messages.iter().enumerate() {
                match msg.role {
                    ChatRole::User => {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                            egui::Frame::new()
                                .fill(p.accent_soft)
                                .stroke(Stroke::new(1.0, p.accent))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(14, 10))
                                .show(ui, |ui| {
                                    ui.set_max_width(ui.available_width() * 0.78);
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&msg.body)
                                                .size(13.5)
                                                .color(p.text_primary),
                                        )
                                        .selectable(true)
                                        .wrap(),
                                    );
                                });
                        });
                    }
                    ChatRole::Assistant => {
                        card_frame(p).show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                let (st_label, fg, bg) = match msg.status {
                                    AnswerStatus::Grounded => ("Grounded", p.success, p.success_soft),
                                    AnswerStatus::InsufficientEvidence => {
                                        ("Insufficient Evidence", p.warning, p.warning_soft)
                                    }
                                    AnswerStatus::Unverified => {
                                        ("Unverified Citations", p.warning, p.warning_soft)
                                    }
                                    AnswerStatus::Cancelled => ("Cancelled", p.text_muted, p.bg_elevated),
                                    AnswerStatus::Failed => ("Failed", p.danger, p.danger_soft),
                                };
                                pill_badge(ui, st_label, fg, bg);

                                if let Some(m) = msg.method {
                                    pill_badge(ui, m.label(), p.accent, p.accent_soft);
                                }
                                if let Some(t) = &msg.timings {
                                    ui.label(medium(
                                        format!(
                                            "local {:.1}ms · embed {:.0}ms · gen {:.0}ms",
                                            t.local_retrieval_ms, t.query_embed_ms, t.generation_ms
                                        ),
                                        11.5,
                                        p.text_muted,
                                    ));
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button("Copy").clicked() {
                                        ui.ctx().copy_text(msg.body.clone());
                                    }
                                    if state.pending_chat_request.is_none()
                                        && ui.small_button("Retry").clicked()
                                        && let Some(prev_user) = state.messages[..msg_idx]
                                            .iter()
                                            .rev()
                                            .find(|m| m.role == ChatRole::User)
                                    {
                                        retry_query = Some(prev_user.body.clone());
                                    }
                                });
                            });

                            ui.add_space(8.0);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&msg.body)
                                        .size(13.5)
                                        .color(p.text_primary),
                                )
                                .selectable(true)
                                .wrap(),
                            );

                            if !msg.citations.is_empty() {
                                ui.add_space(10.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(medium("Sources:", 12.0, p.text_secondary));
                                    for src in &msg.citations {
                                        let loc = src
                                            .page
                                            .map(|pg| format!("p.{pg}"))
                                            .unwrap_or_else(|| "txt".into());
                                        let label = format!(
                                            "[{}] {} ({})",
                                            src.source_id, src.document_title, loc
                                        );
                                        let selected = state
                                            .inspected_source
                                            .as_ref()
                                            .is_some_and(|s| s.chunk_id == src.chunk_id);
                                        let chip = egui::Button::new(medium(
                                            label,
                                            11.5,
                                            if selected { egui::Color32::WHITE } else { p.copper },
                                        ))
                                        .fill(if selected { p.copper } else { p.copper_soft })
                                        .stroke(Stroke::new(1.0, p.copper))
                                        .corner_radius(CornerRadius::same(6));
                                        if ui.add(chip).clicked() {
                                            state.inspected_source = Some(src.clone());
                                            state.inspector_open = true;
                                        }
                                    }
                                });
                            }
                        });
                    }
                }
                ui.add_space(8.0);
            }

            if let Some(q) = retry_query
                && let Some(conv_id) = state.active_conversation_id.clone()
            {
                let req_id = RequestId::new();
                let mut cfg = state.config.search.clone();
                cfg.collection_id = state.selected_collection_id.clone();
                state.pending_requests.insert(req_id.clone());
                state.pending_chat_request = Some(req_id.clone());
                coord.send(AppCommand::Ask {
                    request_id: req_id,
                    conversation_id: conv_id,
                    query: q,
                    config: cfg,
                });
            }
        });

    ui.add_space(8.0);

    // Bottom composer card.
    egui::Frame::new()
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            let mut submit = false;
            ui.horizontal_top(|ui| {
                let text_edit = egui::TextEdit::multiline(&mut state.chat_input)
                    .hint_text("Ask a question grounded in your documents (Enter to send, Shift+Enter for newline)...")
                    .desired_rows(2)
                    .desired_width((ui.available_width() - 115.0).max(200.0));
                let resp = ui.add(text_edit);
                if resp.has_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift)
                {
                    submit = true;
                }

                ui.vertical(|ui| {
                    if let Some(req_id) = state.pending_chat_request.clone() {
                        let stop = egui::Button::new(medium("Stop", 13.0, egui::Color32::WHITE))
                            .fill(p.danger)
                            .min_size(egui::vec2(96.0, 36.0));
                        if ui.add(stop).clicked() {
                            coord.send(AppCommand::Cancel { request_id: req_id });
                        }
                    } else {
                        let ask = egui::Button::new(medium("Ask", 13.0, egui::Color32::WHITE))
                            .fill(p.accent)
                            .min_size(egui::vec2(96.0, 36.0));
                        if ui.add(ask).clicked() {
                            submit = true;
                        }
                    }
                });
            });

            if submit && state.pending_chat_request.is_none() {
                let query = state.chat_input.trim().to_string();
                if !query.is_empty()
                    && let Some(conv_id) = state.active_conversation_id.clone()
                {
                    let req_id = RequestId::new();
                    let mut cfg = state.config.search.clone();
                    cfg.collection_id = state.selected_collection_id.clone();
                    state.pending_requests.insert(req_id.clone());
                    state.pending_chat_request = Some(req_id.clone());
                    state.chat_input.clear();
                    coord.send(AppCommand::Ask {
                        request_id: req_id,
                        conversation_id: conv_id,
                        query,
                        config: cfg,
                    });
                }
            }
        });
}

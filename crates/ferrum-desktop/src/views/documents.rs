use crate::state::{ActiveJobView, AppState, MetadataEditor, Route};
use crate::theme::{FerrumPalette, card_frame, medium, pill_badge, semibold};
use crate::widgets::charts;
use egui::{CornerRadius, Margin, Stroke};
use ferrum_rag::{AppCommand, CoordinatorHandle};
use ferrum_types::{DocumentStatus, GenerationState, RequestId};

pub fn show_documents(
    ui: &mut egui::Ui,
    p: &FerrumPalette,
    state: &mut AppState,
    coord: &CoordinatorHandle,
) {
    // Top action toolbar.
    card_frame(p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            let import_btn = egui::Button::new(medium("+ Import PDF / TXT", 13.0, egui::Color32::WHITE))
                .fill(p.accent)
                .corner_radius(CornerRadius::same(8));
            if ui.add(import_btn).clicked()
                && let Some(col_id) = state.selected_collection_id.clone()
                && let Some(paths) = rfd::FileDialog::new()
                    .add_filter("Documents", &["pdf", "txt", "md"])
                    .pick_files()
                && !paths.is_empty()
            {
                let req_id = RequestId::new();
                for path in &paths {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "file".into());
                    state.active_jobs.push(ActiveJobView {
                        request_id: req_id.clone(),
                        job_id: None,
                        file_name: name,
                        stage: GenerationState::Queued,
                        progress: 0.05,
                        warnings: Vec::new(),
                    });
                }
                state.pending_requests.insert(req_id.clone());
                coord.send(AppCommand::ImportFiles {
                    request_id: req_id,
                    collection_id: col_id,
                    paths,
                });
            }

            ui.add(
                egui::TextEdit::singleline(&mut state.doc_search_filter)
                    .hint_text("Filter by filename, hash, or version...")
                    .desired_width(220.0),
            );

            ui.separator();

            ui.add(
                egui::TextEdit::singleline(&mut state.new_collection_name)
                    .hint_text("New collection name...")
                    .desired_width(150.0),
            );
            if ui.button("Create Collection").clicked() && !state.new_collection_name.trim().is_empty()
            {
                let name = state.new_collection_name.trim().to_string();
                state.new_collection_name.clear();
                coord.send(AppCommand::CreateCollection { name });
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Rebuild All Indexes").clicked() {
                    coord.send(AppCommand::RebuildIndex {
                        request_id: RequestId::new(),
                        build_hnsw: true,
                    });
                }
            });
        });

        ui.add_space(4.0);
        ui.label(medium(
            "Tip: Drag and drop PDF or UTF-8 TXT files anywhere onto Ferrum — all 4 retrieval models (Exact KNN, HNSW, BM25, Hybrid RRF) build and run automatically on upload.",
            11.5,
            p.text_muted,
        ));
    });

    ui.add_space(10.0);

    // Automatic All-Models Comparison card (populated automatically on document upload).
    if !state.comparison_results.is_empty() {
        card_frame(p).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                pill_badge(ui, "AUTO-RUN", p.success, p.success_soft);
                ui.label(semibold(
                    format!("All Models · {}", state.comparison_label),
                    14.0,
                    p.text_primary,
                ));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Open Full Comparison in Lab").clicked() {
                        state.route = Route::RetrievalLab;
                    }
                });
            });
            ui.add_space(3.0);
            ui.label(medium(
                format!("Probe query: \"{}\"", state.comparison_query),
                12.0,
                p.text_secondary,
            ));
            ui.add_space(8.0);

            charts::show_model_comparison_charts(ui, p, &state.comparison_results);
            ui.add_space(8.0);

            ui.columns(state.comparison_results.len().clamp(1, 4), |cols| {
                for (i, res) in state.comparison_results.iter().enumerate() {
                    let ui = &mut cols[i];
                    egui::Frame::new()
                        .fill(p.bg_elevated)
                        .stroke(Stroke::new(1.0, p.border_subtle))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                pill_badge(ui, res.method.label(), p.accent, p.accent_soft);
                                ui.label(medium(
                                    format!("{:.2} ms", res.timings.local_retrieval_ms),
                                    11.5,
                                    p.success,
                                ));
                            });
                            ui.add_space(4.0);
                            if let Some(err) = &res.error {
                                ui.label(medium(err, 11.5, p.danger));
                            } else if let Some(top) = res.hits.first() {
                                ui.label(medium(
                                    format!(
                                        "#1 {} (p.{}) · {:.4}",
                                        top.document_title,
                                        top.page.unwrap_or(1),
                                        top.score
                                    ),
                                    12.0,
                                    p.text_primary,
                                ));
                                let preview: String = top.excerpt.chars().take(90).collect();
                                ui.label(medium(preview, 11.5, p.text_muted));
                                if ui.small_button("Inspect #1").clicked() {
                                    state.inspected_source = Some(top.clone());
                                    state.inspector_open = true;
                                }
                            } else {
                                ui.label(medium("No hits", 11.5, p.text_muted));
                            }
                        });
                }
            });
        });
        ui.add_space(10.0);
    }

    // Inline metadata editor modal card when open.
    if let Some(mut ed) = state.metadata_editor.clone() {
        let mut close_editor = false;
        egui::Frame::new()
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0, p.accent))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.label(semibold(
                    format!("Edit Metadata · {}", ed.display_name),
                    14.0,
                    p.text_primary,
                ));
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(medium("Status:", 12.0, p.text_secondary));
                    for st in [
                        DocumentStatus::Current,
                        DocumentStatus::Archive,
                        DocumentStatus::Draft,
                        DocumentStatus::Unknown,
                    ] {
                        ui.selectable_value(&mut ed.status, st, st.as_str());
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(medium("Version:", 12.0, p.text_secondary));
                    ui.add(egui::TextEdit::singleline(&mut ed.version).desired_width(90.0));
                    ui.label(medium("Authority:", 12.0, p.text_secondary));
                    ui.add(egui::TextEdit::singleline(&mut ed.authority).desired_width(110.0));
                    ui.label(medium("From (YYYY-MM-DD):", 12.0, p.text_secondary));
                    ui.add(egui::TextEdit::singleline(&mut ed.effective_from).desired_width(105.0));
                    ui.label(medium("To:", 12.0, p.text_secondary));
                    ui.add(egui::TextEdit::singleline(&mut ed.effective_to).desired_width(105.0));
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Save Metadata").clicked() {
                        coord.send(AppCommand::UpdateDocumentMetadata {
                            document_id: ed.document_id.clone(),
                            collection_id: state.selected_collection_id.clone(),
                            status: ed.status,
                            version: ed.version.clone(),
                            authority: ed.authority.clone(),
                            effective_from: (!ed.effective_from.trim().is_empty())
                                .then(|| ed.effective_from.trim().to_string()),
                            effective_to: (!ed.effective_to.trim().is_empty())
                                .then(|| ed.effective_to.trim().to_string()),
                        });
                        close_editor = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close_editor = true;
                    }
                });
            });
        state.metadata_editor = (!close_editor).then_some(ed);
        ui.add_space(8.0);
    }

    let filter_lc = state.doc_search_filter.trim().to_ascii_lowercase();
    let sel_col = state.selected_collection_id.clone();

    egui::ScrollArea::vertical().show(ui, |ui| {
        let filtered: Vec<_> = state
            .documents
            .iter()
            .filter(|d| sel_col.as_ref().is_none_or(|c| &d.collection_id == c))
            .filter(|d| {
                filter_lc.is_empty()
                    || d.display_name.to_ascii_lowercase().contains(&filter_lc)
                    || d.sha256.to_ascii_lowercase().contains(&filter_lc)
                    || d.version.to_ascii_lowercase().contains(&filter_lc)
            })
            .cloned()
            .collect();

        if filtered.is_empty() {
            card_frame(p).show(ui, |ui| {
                ui.label(semibold("No documents in this collection yet", 15.0, p.text_primary));
                ui.label(medium(
                    "Import PDFs or UTF-8 TXT files above to build your local SQLite & VectorDB corpus.",
                    12.5,
                    p.text_muted,
                ));
            });
            return;
        }

        for doc in filtered {
            card_frame(p).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(semibold(&doc.display_name, 14.5, p.text_primary));

                    let (st_label, fg, bg) = match doc.active_state {
                        Some(GenerationState::Ready) => ("Ready", p.success, p.success_soft),
                        Some(GenerationState::ReadyWithWarnings) => {
                            ("Ready (Warnings)", p.warning, p.warning_soft)
                        }
                        Some(GenerationState::NeedsOcr) => ("Needs OCR", p.warning, p.warning_soft),
                        Some(GenerationState::Failed) => ("Failed", p.danger, p.danger_soft),
                        Some(other) => (other.as_str(), p.info, p.info_soft),
                        None => ("Pending", p.text_muted, p.bg_elevated),
                    };
                    pill_badge(ui, st_label, fg, bg);

                    let ver_fg = match doc.status {
                        DocumentStatus::Current => p.accent,
                        DocumentStatus::Archive => p.copper,
                        _ => p.text_secondary,
                    };
                    pill_badge(
                        ui,
                        &format!("{} · v{}", doc.status.as_str(), doc.version),
                        ver_fg,
                        p.bg_elevated,
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if state.confirm_delete_doc.as_ref() == Some(&doc.id) {
                            if ui
                                .add(
                                    egui::Button::new(medium("Confirm Delete", 12.0, egui::Color32::WHITE))
                                        .fill(p.danger),
                                )
                                .clicked()
                            {
                                coord.send(AppCommand::DeleteDocument {
                                    document_id: doc.id.clone(),
                                    collection_id: state.selected_collection_id.clone(),
                                });
                                state.confirm_delete_doc = None;
                            }
                            if ui.small_button("Cancel").clicked() {
                                state.confirm_delete_doc = None;
                            }
                        } else if ui.small_button("Delete").clicked() {
                            state.confirm_delete_doc = Some(doc.id.clone());
                        }

                        if ui.small_button("Metadata").clicked() {
                            state.metadata_editor = Some(MetadataEditor {
                                document_id: doc.id.clone(),
                                display_name: doc.display_name.clone(),
                                status: doc.status,
                                version: doc.version.clone(),
                                authority: doc.authority.clone(),
                                effective_from: doc.effective_from.clone().unwrap_or_default(),
                                effective_to: doc.effective_to.clone().unwrap_or_default(),
                            });
                        }
                    });
                });

                ui.add_space(4.0);
                let sha_short = &doc.sha256[..doc.sha256.len().min(12)];
                let kb = doc.file_bytes as f64 / 1024.0;
                ui.label(medium(
                    format!(
                        "{} pages · {} chunks · {:.1} KB · sha256:{} · warnings: {}",
                        doc.page_count, doc.chunk_count, kb, sha_short, doc.warning_count
                    ),
                    12.0,
                    p.text_secondary,
                ));
            });
            ui.add_space(6.0);
        }
    });
}

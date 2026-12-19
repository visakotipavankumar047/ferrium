use crate::state::AppState;
use crate::theme::{FerrumPalette, card_frame, medium, pill_badge, semibold};
use crate::widgets::charts;
use egui::{CornerRadius, Margin, Stroke};
use ferrum_rag::{AppCommand, CoordinatorHandle};
use ferrum_types::RequestId;

pub fn show_lab(
    ui: &mut egui::Ui,
    p: &FerrumPalette,
    state: &mut AppState,
    coord: &CoordinatorHandle,
) {
    card_frame(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            let enter_hit = ui
                .add(
                    egui::TextEdit::singleline(&mut state.lab_query)
                        .hint_text("Enter query to run Exact KNN, HNSW ANN, BM25 Sparse, and Hybrid RRF together...")
                        .desired_width((ui.available_width() - 285.0).max(200.0)),
                )
                .lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter));

            let run_all_btn =
                egui::Button::new(medium("Run All 4 Models", 13.0, egui::Color32::WHITE))
                    .fill(p.accent)
                    .corner_radius(CornerRadius::same(8));
            if (ui.add(run_all_btn).clicked() || enter_hit) && !state.lab_query.trim().is_empty() {
                let req_id = RequestId::new();
                let mut cfg = state.config.search.clone();
                cfg.collection_id = state.selected_collection_id.clone();
                state.pending_requests.insert(req_id.clone());
                state.pending_lab_request = Some(req_id.clone());
                coord.send(AppCommand::CompareAllModels {
                    request_id: req_id,
                    query: state.lab_query.trim().to_string(),
                    config: cfg,
                });
            }

            if ui.button("Rebuild HNSW").clicked() {
                state.config.enable_hnsw = true;
                coord.send(AppCommand::RebuildIndex {
                    request_id: RequestId::new(),
                    build_hnsw: true,
                });
            }
        });

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut state.config.search.mmr_enabled, "MMR Rerank");
            ui.separator();
            ui.add(egui::Slider::new(&mut state.config.search.top_k, 1..=20).text("Top-K"));
            ui.add(
                egui::Slider::new(&mut state.config.search.dense_candidates, 5..=60)
                    .text("Dense Cands"),
            );
            ui.add(
                egui::Slider::new(&mut state.config.search.sparse_candidates, 5..=60)
                    .text("Sparse Cands"),
            );
            ui.add(
                egui::Slider::new(&mut state.config.search.hnsw_ef_search, 16..=256)
                    .text("efSearch"),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Slider::new(&mut state.config.search.bm25_k1, 0.2..=3.0).text("BM25 k1"));
            ui.add(egui::Slider::new(&mut state.config.search.bm25_b, 0.0..=1.0).text("BM25 b"));
            ui.add(egui::Slider::new(&mut state.config.search.rrf_k, 10.0..=120.0).text("RRF c"));
            ui.add(
                egui::Slider::new(&mut state.config.search.mmr_lambda, 0.0..=1.0).text("MMR lambda"),
            );
        });
    });

    ui.add_space(10.0);

    if state.comparison_results.is_empty() {
        card_frame(p).show(ui, |ui| {
            ui.label(semibold("All-Models Retrieval Comparison", 15.0, p.text_primary));
            ui.label(medium(
                "Upload a document (runs all 4 models automatically) or enter any query above to compare Exact KNN, HNSW ANN, BM25 Sparse, and Hybrid RRF side by side.",
                13.0,
                p.text_muted,
            ));
        });
        return;
    }

    card_frame(p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            pill_badge(ui, &state.comparison_label, p.copper, p.copper_soft);
            ui.label(semibold(
                format!("Query: \"{}\"", state.comparison_query),
                13.5,
                p.text_primary,
            ));
        });
    });
    ui.add_space(8.0);

    egui::ScrollArea::vertical().show(ui, |ui| {
        charts::show_model_comparison_charts(ui, p, &state.comparison_results);
        ui.add_space(8.0);

        for pair in state.comparison_results.chunks(2) {
            ui.columns(pair.len(), |cols| {
                for (col_idx, res) in pair.iter().enumerate() {
                    let ui = &mut cols[col_idx];
                    card_frame(p).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            pill_badge(ui, res.method.label(), p.accent, p.accent_soft);
                            pill_badge(
                                ui,
                                &format!("Local {:.2} ms", res.timings.local_retrieval_ms),
                                p.success,
                                p.success_soft,
                            );
                            if res.timings.query_embed_ms > 0.0 {
                                ui.label(medium(
                                    format!("embed {:.0}ms", res.timings.query_embed_ms),
                                    11.5,
                                    p.text_muted,
                                ));
                            }
                            if res.timings.used_bm25_fallback {
                                pill_badge(ui, "BM25 Fallback", p.warning, p.warning_soft);
                            }
                        });

                        ui.add_space(6.0);
                        if let Some(err) = &res.error {
                            ui.label(medium(err, 12.0, p.danger));
                            return;
                        }
                        if res.hits.is_empty() {
                            ui.label(medium("No matching chunks.", 12.5, p.text_muted));
                            return;
                        }

                        for (rank, hit) in res.hits.iter().enumerate() {
                            let selected = state
                                .inspected_source
                                .as_ref()
                                .is_some_and(|s| s.chunk_id == hit.chunk_id);
                            let row_frame = egui::Frame::new()
                                .fill(if selected { p.bg_elevated } else { p.bg_input })
                                .stroke(Stroke::new(
                                    1.0,
                                    if selected { p.accent } else { p.border_subtle },
                                ))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(9));

                            let resp = row_frame
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        pill_badge(
                                            ui,
                                            &format!("#{}", rank + 1),
                                            p.copper,
                                            p.copper_soft,
                                        );
                                        ui.label(semibold(&hit.document_title, 12.5, p.text_primary));
                                        if let Some(pg) = hit.page {
                                            ui.label(medium(format!("p.{pg}"), 11.5, p.text_secondary));
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(semibold(
                                                    format!("{:.4}", hit.score),
                                                    12.0,
                                                    p.success,
                                                ));
                                            },
                                        );
                                    });
                                    let preview: String = hit.excerpt.chars().take(130).collect();
                                    ui.label(medium(preview, 11.5, p.text_secondary));
                                })
                                .response;

                            if resp.interact(egui::Sense::click()).clicked() {
                                state.inspected_source = Some(hit.clone());
                                state.inspector_open = true;
                            }
                            ui.add_space(4.0);
                        }
                    });
                }
            });
            ui.add_space(8.0);
        }
    });
}

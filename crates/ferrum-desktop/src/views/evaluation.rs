use crate::state::{AppState, BannerNotice};
use crate::theme::{FerrumPalette, bold, card_frame, medium, pill_badge, semibold};
use crate::widgets::charts;
use egui::CornerRadius;
use ferrum_eval::{export_eval_csv, export_eval_json, load_eval_csv, run_retrieval_eval};
use ferrum_rag::CoordinatorHandle;
use ferrum_types::{EvalRunSummary, SearchMethod};
use std::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub struct EvalChannel {
    pub tx: mpsc::Sender<Result<EvalRunSummary, String>>,
    pub rx: mpsc::Receiver<Result<EvalRunSummary, String>>,
}

impl Default for EvalChannel {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { tx, rx }
    }
}

pub fn show_evaluation(
    ui: &mut egui::Ui,
    p: &FerrumPalette,
    state: &mut AppState,
    coord: &CoordinatorHandle,
    rt: &tokio::runtime::Handle,
    eval_ch: &EvalChannel,
) {
    while let Ok(res) = eval_ch.rx.try_recv() {
        state.eval_running = false;
        match res {
            Ok(summary) => {
                state.eval_summary = Some(summary);
                state.banner = Some(BannerNotice {
                    is_error: false,
                    message: "Evaluation completed and saved to SQLite.".into(),
                });
            }
            Err(err) => {
                state.banner = Some(BannerNotice {
                    is_error: true,
                    message: err,
                });
            }
        }
    }

    card_frame(p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Load Evaluation CSV").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("CSV", &["csv"])
                    .pick_file()
            {
                match load_eval_csv(&path, &state.config.documents_path) {
                    Ok((name, digest, cases)) => {
                        state.eval_dataset_path = Some(path);
                        state.eval_dataset_name = name;
                        state.eval_dataset_digest = digest;
                        state.eval_cases = cases;
                    }
                    Err(e) => {
                        state.banner = Some(BannerNotice {
                            is_error: true,
                            message: e.to_string(),
                        });
                    }
                }
            }

            for m in [
                SearchMethod::Exact,
                SearchMethod::Hnsw,
                SearchMethod::Bm25,
                SearchMethod::Hybrid,
            ] {
                ui.selectable_value(&mut state.config.search.method, m, m.label());
            }

            let can_run = !state.eval_cases.is_empty() && !state.eval_running;
            let run_btn = egui::Button::new(medium(
                if state.eval_running {
                    "Running..."
                } else {
                    "Run Evaluation"
                },
                13.0,
                egui::Color32::WHITE,
            ))
            .fill(if can_run { p.accent } else { p.bg_elevated })
            .corner_radius(CornerRadius::same(8));

            if ui.add_enabled(can_run, run_btn).clicked() {
                state.eval_running = true;
                let snap = coord.current_snapshot();
                let prov = coord.provider();
                let store = coord.store();
                let app_cfg = state.config.clone();
                let mut search_cfg = state.config.search.clone();
                search_cfg.collection_id = state.selected_collection_id.clone();
                let name = state.eval_dataset_name.clone();
                let digest = state.eval_dataset_digest.clone();
                let cases = state.eval_cases.clone();
                let tx = eval_ch.tx.clone();
                let ctx = ui.ctx().clone();

                rt.spawn(async move {
                    let res = run_retrieval_eval(
                        snap,
                        prov,
                        store,
                        &app_cfg,
                        &search_cfg,
                        name,
                        digest,
                        &cases,
                        CancellationToken::new(),
                    )
                    .await
                    .map_err(|e| e.to_string());
                    let _ = tx.send(res);
                    ctx.request_repaint();
                });
            }

            if let Some(summary) = &state.eval_summary {
                if ui.button("Export CSV").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name("ferrum_eval.csv")
                        .save_file()
                    && let Err(e) = export_eval_csv(summary, &path)
                {
                    state.banner = Some(BannerNotice {
                        is_error: true,
                        message: e.to_string(),
                    });
                }
                if ui.button("Export JSON").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name("ferrum_eval.json")
                        .save_file()
                    && let Err(e) = export_eval_json(summary, &path)
                {
                    state.banner = Some(BannerNotice {
                        is_error: true,
                        message: e.to_string(),
                    });
                }
            }
        });

        if !state.eval_cases.is_empty() {
            ui.add_space(6.0);
            let digest_short = &state.eval_dataset_digest[..state.eval_dataset_digest.len().min(12)];
            ui.label(medium(
                format!(
                    "Loaded '{}' · {} cases · sha256:{}",
                    state.eval_dataset_name,
                    state.eval_cases.len(),
                    digest_short
                ),
                12.0,
                p.text_secondary,
            ));
        }
    });

    ui.add_space(10.0);

    let Some(summary) = &state.eval_summary else {
        card_frame(p).show(ui, |ui| {
            ui.label(semibold("Offline & Held-Out Evaluation", 15.0, p.text_primary));
            ui.label(medium(
                "Load a CSV with columns: case_id, question, expected_doc, expected_page, expected_answer, is_negative (kept outside the corpus folder).",
                12.5,
                p.text_muted,
            ));
        });
        return;
    };

    // Metric cards row.
    let m = &summary.metrics;
    ui.horizontal_wrapped(|ui| {
        metric_card(ui, p, "Recall@K", format!("{:.3}", m.recall_at_k), p.success);
        metric_card(ui, p, "MRR", format!("{:.3}", m.mrr), p.accent);
        metric_card(ui, p, "nDCG@K", format!("{:.3}", m.ndcg_at_k), p.info);
        metric_card(ui, p, "Precision@K", format!("{:.3}", m.precision_at_k), p.copper);
        metric_card(
            ui,
            p,
            "p95 Local",
            format!("{:.2} ms", m.p95_ms),
            p.text_primary,
        );
        if let Some(ann) = m.ann_recall_at_k {
            metric_card(ui, p, "ANN Recall", format!("{ann:.3}"), p.accent);
        }
        if let Some(abs) = m.abstention_accuracy {
            metric_card(ui, p, "Abstention", format!("{abs:.3}"), p.warning);
        }
    });

    ui.add_space(8.0);
    charts::show_eval_metrics_chart(ui, p, m);
    ui.add_space(10.0);

    egui::ScrollArea::vertical().show(ui, |ui| {
        for c in &summary.cases {
            card_frame(p).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if c.passed {
                        pill_badge(ui, "PASS", p.success, p.success_soft);
                    } else {
                        pill_badge(ui, "MISS", p.danger, p.danger_soft);
                    }
                    if c.is_negative {
                        pill_badge(ui, "Negative", p.warning, p.warning_soft);
                    }
                    ui.label(semibold(&c.case_id, 13.0, p.text_primary));
                    ui.label(medium(&c.question, 13.0, p.text_secondary));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(medium(
                            format!(
                                "R {:.2} · MRR {:.2} · {:.2}ms · {}",
                                c.recall_at_k, c.mrr, c.latency_ms, c.top_hit_summary
                            ),
                            11.5,
                            p.text_muted,
                        ));
                    });
                });
            });
            ui.add_space(5.0);
        }
    });
}

fn metric_card(
    ui: &mut egui::Ui,
    p: &FerrumPalette,
    title: &str,
    val: String,
    color: egui::Color32,
) {
    egui::Frame::new()
        .fill(p.bg_surface)
        .stroke(egui::Stroke::new(1.0, p.border_subtle))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_min_width(110.0);
            ui.label(medium(title, 11.5, p.text_muted));
            ui.label(bold(val, 20.0, color));
        });
}

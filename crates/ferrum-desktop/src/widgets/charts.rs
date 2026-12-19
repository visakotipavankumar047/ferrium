use crate::theme::{FONT_MEDIUM, FerrumPalette, card_frame, medium, semibold};
use egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Stroke, Vec2};
use ferrum_types::{EvalMetrics, ModelComparisonResult, SearchMethod};

fn method_color(p: &FerrumPalette, method: SearchMethod) -> Color32 {
    match method {
        SearchMethod::Exact => p.accent,
        SearchMethod::Hnsw => p.info,
        SearchMethod::Bm25 => p.copper,
        SearchMethod::Hybrid => p.success,
    }
}

pub fn show_model_comparison_charts(
    ui: &mut egui::Ui,
    p: &FerrumPalette,
    results: &[ModelComparisonResult],
) {
    if results.is_empty() {
        return;
    }

    ui.columns(2, |cols| {
        show_latency_bar_card(&mut cols[0], p, results);
        show_score_curve_card(&mut cols[1], p, results);
    });
}

pub fn show_latency_bar_card(
    ui: &mut egui::Ui,
    p: &FerrumPalette,
    results: &[ModelComparisonResult],
) {
    card_frame(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(semibold("Local Retrieval Latency (ms)", 13.5, p.text_primary));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(medium("lower is faster", 11.0, p.text_muted));
            });
        });
        ui.add_space(6.0);

        let rows: Vec<(&str, f32, Color32, String)> = results
            .iter()
            .map(|r| {
                let ms = r.timings.local_retrieval_ms as f32;
                let note = if r.error.is_some() {
                    "err".to_string()
                } else {
                    format!("{ms:.2} ms · {} hits", r.hits.len())
                };
                (r.method.label(), ms, method_color(p, r.method), note)
            })
            .collect();

        draw_horizontal_bars(ui, p, &rows, None);
    });
}

fn show_score_curve_card(
    ui: &mut egui::Ui,
    p: &FerrumPalette,
    results: &[ModelComparisonResult],
) {
    card_frame(p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(semibold("Rank Score Profile (#1..#K)", 13.5, p.text_primary));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(medium("per-method normalized", 11.0, p.text_muted));
            });
        });
        ui.add_space(4.0);

        // Legend row with top-1 raw score per method.
        ui.horizontal_wrapped(|ui| {
            for r in results {
                let col = method_color(p, r.method);
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.5, col);
                let top_txt = r
                    .hits
                    .first()
                    .map(|h| format!("{} ({:.3})", r.method.label(), h.score))
                    .unwrap_or_else(|| format!("{} (0)", r.method.label()));
                ui.label(medium(top_txt, 11.0, p.text_secondary));
            }
        });
        ui.add_space(6.0);

        let max_k = results.iter().map(|r| r.hits.len()).max().unwrap_or(0).max(2);
        let desired = Vec2::new(ui.available_width().max(180.0), 124.0);
        let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
        let painter = ui.painter_at(rect);

        painter.rect_filled(rect, CornerRadius::same(8), p.bg_input);
        painter.rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0, p.border_subtle),
            egui::StrokeKind::Inside,
        );

        let plot = rect.shrink2(Vec2::new(28.0, 18.0));
        if plot.width() <= 10.0 || plot.height() <= 10.0 {
            return;
        }

        // Horizontal reference gridlines at 0%, 50%, 100%.
        let font = FontId::new(10.0, FontFamily::Name(FONT_MEDIUM.into()));
        for (frac, lbl) in [(0.0, "1.0"), (0.5, "0.5"), (1.0, "0.0")] {
            let y = plot.top() + plot.height() * frac;
            painter.line_segment(
                [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
                Stroke::new(1.0, p.border_subtle),
            );
            painter.text(
                Pos2::new(plot.left() - 4.0, y),
                Align2::RIGHT_CENTER,
                lbl,
                font.clone(),
                p.text_muted,
            );
        }

        // X-axis rank ticks (#1 .. #K).
        for rank in 0..max_k {
            let x = if max_k <= 1 {
                plot.left()
            } else {
                plot.left() + plot.width() * (rank as f32 / (max_k - 1) as f32)
            };
            painter.text(
                Pos2::new(x, plot.bottom() + 9.0),
                Align2::CENTER_CENTER,
                format!("#{}", rank + 1),
                font.clone(),
                p.text_muted,
            );
        }

        // Plot each retrieval model curve (normalized to its own max positive score so scales compare cleanly).
        for res in results {
            if res.hits.is_empty() {
                continue;
            }
            let max_s = res
                .hits
                .iter()
                .map(|h| h.score.max(0.0))
                .fold(0.0_f32, f32::max)
                .max(1e-6);
            let col = method_color(p, res.method);

            let pts: Vec<Pos2> = res
                .hits
                .iter()
                .enumerate()
                .map(|(idx, h)| {
                    let x = if max_k <= 1 {
                        plot.left()
                    } else {
                        plot.left() + plot.width() * (idx as f32 / (max_k - 1) as f32)
                    };
                    let norm = (h.score.max(0.0) / max_s).clamp(0.0, 1.0);
                    let y = plot.bottom() - plot.height() * norm;
                    Pos2::new(x, y)
                })
                .collect();

            for seg in pts.windows(2) {
                painter.line_segment([seg[0], seg[1]], Stroke::new(2.0, col));
            }
            for pt in pts {
                painter.circle_filled(pt, 3.2, col);
            }
        }
    });
}

pub fn show_eval_metrics_chart(ui: &mut egui::Ui, p: &FerrumPalette, m: &EvalMetrics) {
    card_frame(p).show(ui, |ui| {
        ui.label(semibold("Evaluation Metrics Overview (0.00 - 1.00)", 13.5, p.text_primary));
        ui.add_space(6.0);

        let mut rows = vec![
            (
                "Recall@K",
                m.recall_at_k as f32,
                p.success,
                format!("{:.3}", m.recall_at_k),
            ),
            ("MRR", m.mrr as f32, p.accent, format!("{:.3}", m.mrr)),
            (
                "nDCG@K",
                m.ndcg_at_k as f32,
                p.info,
                format!("{:.3}", m.ndcg_at_k),
            ),
            (
                "Precision@K",
                m.precision_at_k as f32,
                p.copper,
                format!("{:.3}", m.precision_at_k),
            ),
        ];
        if let Some(ann) = m.ann_recall_at_k {
            rows.push(("ANN Recall", ann as f32, p.accent, format!("{ann:.3}")));
        }
        if let Some(abs) = m.abstention_accuracy {
            rows.push(("Abstention", abs as f32, p.warning, format!("{abs:.3}")));
        }

        draw_horizontal_bars(ui, p, &rows, Some(1.0));
    });
}

fn draw_horizontal_bars(
    ui: &mut egui::Ui,
    p: &FerrumPalette,
    rows: &[(&str, f32, Color32, String)],
    fixed_max: Option<f32>,
) {
    let max_val = fixed_max.unwrap_or_else(|| {
        rows.iter()
            .map(|r| r.1.max(0.0))
            .fold(0.0_f32, f32::max)
            .max(0.05)
    });

    let row_h = 26.0;
    let total_h = (rows.len() as f32) * row_h + 4.0;
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().max(180.0), total_h),
        egui::Sense::hover(),
    );
    let painter = ui.painter_at(rect);
    let label_font = FontId::new(11.5, FontFamily::Name(FONT_MEDIUM.into()));

    let label_w = 92.0;
    let val_w = 98.0;
    let bar_left = rect.left() + label_w;
    let bar_max_w = (rect.width() - label_w - val_w).max(40.0);

    for (idx, (label, val, col, val_text)) in rows.iter().enumerate() {
        let cy = rect.top() + (idx as f32) * row_h + row_h * 0.5;
        painter.text(
            Pos2::new(rect.left(), cy),
            Align2::LEFT_CENTER,
            *label,
            label_font.clone(),
            p.text_secondary,
        );

        let track = Rect::from_min_size(
            Pos2::new(bar_left, cy - 6.0),
            Vec2::new(bar_max_w, 12.0),
        );
        painter.rect_filled(track, CornerRadius::same(4), p.bg_input);

        let frac = (val.max(0.0) / max_val).clamp(0.0, 1.0);
        let fill_w = (bar_max_w * frac).max(if *val > 0.0 { 4.0 } else { 0.0 });
        if fill_w > 0.0 {
            let fill = Rect::from_min_size(track.min, Vec2::new(fill_w, 12.0));
            painter.rect_filled(fill, CornerRadius::same(4), *col);
        }

        painter.text(
            Pos2::new(rect.right(), cy),
            Align2::RIGHT_CENTER,
            val_text,
            label_font.clone(),
            p.text_primary,
        );
    }
}

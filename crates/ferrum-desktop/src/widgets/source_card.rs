use crate::theme::{FerrumPalette, medium, pill_badge, semibold};
use egui::{CornerRadius, Margin, Stroke};
use ferrum_types::SourceCitation;

pub fn show_source_inspector(
    ui: &mut egui::Ui,
    p: &FerrumPalette,
    source: Option<&SourceCitation>,
) {
    ui.horizontal(|ui| {
        ui.label(semibold("Source Inspector", 15.0, p.text_primary));
    });
    ui.add_space(6.0);

    let Some(src) = source else {
        egui::Frame::new()
            .fill(p.bg_surface)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.label(medium(
                    "Select a [S#] citation chip or a Retrieval Lab row to inspect exact page provenance, score breakdown, and neighboring context.",
                    12.5,
                    p.text_muted,
                ));
            });
        return;
    };

    egui::ScrollArea::vertical().show(ui, |ui| {
        egui::Frame::new()
            .fill(p.bg_surface)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    pill_badge(ui, &src.source_id, p.copper, p.copper_soft);
                    pill_badge(ui, src.method.label(), p.accent, p.accent_soft);
                    if !src.available {
                        pill_badge(ui, "Deleted", p.danger, p.danger_soft);
                    }
                });
                ui.add_space(8.0);
                ui.label(semibold(&src.document_title, 14.0, p.text_primary));

                let loc = match (src.page, src.line_start, src.line_end) {
                    (Some(pg), _, _) => format!("Page {pg} · v{}", src.version),
                    (None, Some(ls), Some(le)) => {
                        format!("Lines {ls}-{le} · v{}", src.version)
                    }
                    _ => format!("v{}", src.version),
                };
                ui.label(medium(loc, 12.0, p.text_secondary));

                if src.effective_from.is_some() || src.effective_to.is_some() {
                    let from = src.effective_from.as_deref().unwrap_or("?");
                    let to = src.effective_to.as_deref().unwrap_or("present");
                    ui.label(medium(
                        format!("Effective: {from} -> {to}"),
                        11.5,
                        p.text_muted,
                    ));
                }

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.label(medium(format!("Score: {:.4}", src.score), 12.0, p.accent));
                    if let Some(dr) = src.dense_rank {
                        ui.label(medium(format!("Dense #{dr}"), 11.5, p.text_secondary));
                    }
                    if let Some(sr) = src.sparse_rank {
                        ui.label(medium(format!("BM25 #{sr}"), 11.5, p.text_secondary));
                    }
                });

                ui.add_space(8.0);
                ui.label(semibold("Matched Passage", 12.5, p.text_secondary));
                ui.add_space(4.0);
                egui::Frame::new()
                    .fill(p.bg_input)
                    .stroke(Stroke::new(1.0, p.border_subtle))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&src.excerpt)
                                    .size(12.5)
                                    .color(p.text_primary),
                            )
                            .selectable(true)
                            .wrap(),
                        );
                    });

                if let Some(neigh) = &src.neighbor_excerpt {
                    ui.add_space(10.0);
                    ui.label(semibold("Following Context", 12.5, p.text_secondary));
                    ui.add_space(4.0);
                    egui::Frame::new()
                        .fill(p.bg_elevated)
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(neigh)
                                        .size(12.0)
                                        .color(p.text_secondary),
                                )
                                .selectable(true)
                                .wrap(),
                            );
                        });
                }

                ui.add_space(10.0);
                if ui.button("Open Original File").clicked() {
                    let _ = std::process::Command::new("open")
                        .arg(&src.original_path)
                        .spawn();
                }
            });
    });
}

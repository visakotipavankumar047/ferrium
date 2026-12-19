use crate::state::ActiveJobView;
use crate::theme::{FerrumPalette, medium, pill_badge};
use egui::{CornerRadius, Margin, Stroke};
use ferrum_types::RequestId;

pub fn show_jobs_panel(
    ui: &mut egui::Ui,
    p: &FerrumPalette,
    jobs: &[ActiveJobView],
) -> Option<RequestId> {
    let mut cancel_req = None;
    if jobs.is_empty() {
        return None;
    }

    egui::Frame::new()
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.label(medium("Active Jobs", 12.0, p.text_secondary));
            ui.add_space(4.0);
            for job in jobs {
                ui.horizontal(|ui| {
                    ui.label(medium(&job.file_name, 12.0, p.text_primary));
                    pill_badge(ui, job.stage.as_str(), p.info, p.info_soft);
                });
                ui.add(
                    egui::ProgressBar::new(job.progress.clamp(0.0, 1.0))
                        .desired_height(6.0)
                        .fill(p.accent),
                );
                ui.horizontal(|ui| {
                    ui.label(medium(
                        format!("{:.0}%", job.progress * 100.0),
                        11.0,
                        p.text_muted,
                    ));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Cancel").clicked() {
                            cancel_req = Some(job.request_id.clone());
                        }
                    });
                });
                ui.add_space(4.0);
            }
        });
    cancel_req
}

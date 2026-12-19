use crate::state::BannerNotice;
use crate::theme::{FerrumPalette, medium};
use egui::{CornerRadius, Margin, Stroke};

pub fn show_banner(ui: &mut egui::Ui, p: &FerrumPalette, banner: &mut Option<BannerNotice>) {
    let Some(b) = banner.clone() else {
        return;
    };
    let (bg, border, fg, tag) = if b.is_error {
        (p.danger_soft, p.danger, p.danger, "ERROR")
    } else {
        (p.info_soft, p.info, p.info, "NOTICE")
    };

    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(medium(tag, 11.5, fg));
                ui.label(medium(&b.message, 12.5, p.text_primary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Dismiss").clicked() {
                        *banner = None;
                    }
                });
            });
        });
    ui.add_space(6.0);
}

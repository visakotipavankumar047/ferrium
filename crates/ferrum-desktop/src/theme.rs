use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke, TextStyle, Visuals};
use std::sync::Arc;

pub const FONT_MEDIUM: &str = "figtree-medium";
pub const FONT_SEMIBOLD: &str = "figtree-semibold";
pub const FONT_BOLD: &str = "figtree-bold";

#[derive(Debug, Clone, Copy)]
pub struct FerrumPalette {
    pub bg_canvas: Color32,
    pub bg_sidebar: Color32,
    pub bg_surface: Color32,
    pub bg_elevated: Color32,
    pub bg_input: Color32,
    pub border_subtle: Color32,
    pub border_focus: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub copper: Color32,
    pub copper_soft: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub info: Color32,
    pub info_soft: Color32,
}

impl FerrumPalette {
    pub fn dark() -> Self {
        Self {
            bg_canvas: Color32::from_rgb(13, 16, 23),
            bg_sidebar: Color32::from_rgb(18, 22, 31),
            bg_surface: Color32::from_rgb(23, 29, 41),
            bg_elevated: Color32::from_rgb(30, 38, 54),
            bg_input: Color32::from_rgb(15, 19, 27),
            border_subtle: Color32::from_rgb(41, 50, 68),
            border_focus: Color32::from_rgb(109, 118, 255),
            text_primary: Color32::from_rgb(238, 242, 249),
            text_secondary: Color32::from_rgb(158, 171, 192),
            text_muted: Color32::from_rgb(104, 117, 138),
            accent: Color32::from_rgb(105, 114, 255),
            accent_hover: Color32::from_rgb(128, 136, 255),
            accent_soft: Color32::from_rgb(31, 36, 68),
            copper: Color32::from_rgb(232, 138, 92),
            copper_soft: Color32::from_rgb(56, 35, 28),
            success: Color32::from_rgb(34, 197, 148),
            success_soft: Color32::from_rgb(18, 54, 46),
            warning: Color32::from_rgb(245, 178, 64),
            warning_soft: Color32::from_rgb(58, 44, 20),
            danger: Color32::from_rgb(244, 96, 108),
            danger_soft: Color32::from_rgb(60, 24, 30),
            info: Color32::from_rgb(76, 185, 240),
            info_soft: Color32::from_rgb(21, 47, 66),
        }
    }

    pub fn light() -> Self {
        Self {
            bg_canvas: Color32::from_rgb(245, 247, 250),
            bg_sidebar: Color32::from_rgb(235, 239, 246),
            bg_surface: Color32::from_rgb(255, 255, 255),
            bg_elevated: Color32::from_rgb(248, 250, 253),
            bg_input: Color32::from_rgb(255, 255, 255),
            border_subtle: Color32::from_rgb(216, 222, 233),
            border_focus: Color32::from_rgb(79, 70, 229),
            text_primary: Color32::from_rgb(17, 24, 39),
            text_secondary: Color32::from_rgb(75, 85, 99),
            text_muted: Color32::from_rgb(130, 140, 156),
            accent: Color32::from_rgb(79, 70, 229),
            accent_hover: Color32::from_rgb(67, 56, 202),
            accent_soft: Color32::from_rgb(233, 235, 255),
            copper: Color32::from_rgb(198, 92, 48),
            copper_soft: Color32::from_rgb(253, 237, 229),
            success: Color32::from_rgb(16, 145, 100),
            success_soft: Color32::from_rgb(220, 248, 236),
            warning: Color32::from_rgb(196, 122, 14),
            warning_soft: Color32::from_rgb(254, 243, 214),
            danger: Color32::from_rgb(214, 48, 65),
            danger_soft: Color32::from_rgb(253, 229, 232),
            info: Color32::from_rgb(14, 132, 194),
            info_soft: Color32::from_rgb(222, 243, 253),
        }
    }
}

pub fn install_figtree_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    fonts.font_data.insert(
        "figtree-regular".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Figtree-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        FONT_MEDIUM.to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Figtree-Medium.ttf"
        ))),
    );
    fonts.font_data.insert(
        FONT_SEMIBOLD.to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Figtree-SemiBold.ttf"
        ))),
    );
    fonts.font_data.insert(
        FONT_BOLD.to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Figtree-Bold.ttf"
        ))),
    );

    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.insert(0, "figtree-regular".to_owned());
    }
    fonts.families.insert(
        FontFamily::Name(FONT_MEDIUM.into()),
        vec![FONT_MEDIUM.to_owned(), "figtree-regular".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Name(FONT_SEMIBOLD.into()),
        vec![FONT_SEMIBOLD.to_owned(), "figtree-regular".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Name(FONT_BOLD.into()),
        vec![FONT_BOLD.to_owned(), FONT_SEMIBOLD.to_owned()],
    );

    ctx.set_fonts(fonts);
}

pub fn apply_theme(ctx: &egui::Context, dark: bool, zoom: f32) -> FerrumPalette {
    let p = if dark {
        FerrumPalette::dark()
    } else {
        FerrumPalette::light()
    };

    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.panel_fill = p.bg_canvas;
    visuals.window_fill = p.bg_surface;
    visuals.extreme_bg_color = p.bg_input;
    visuals.faint_bg_color = p.bg_elevated;
    visuals.override_text_color = Some(p.text_primary);
    visuals.selection.bg_fill = p.accent_soft;
    visuals.selection.stroke = Stroke::new(1.2, p.border_focus);

    visuals.widgets.noninteractive.bg_fill = p.bg_surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border_subtle);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text_secondary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = p.bg_elevated;
    visuals.widgets.inactive.weak_bg_fill = p.bg_elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border_subtle);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = p.accent_soft;
    visuals.widgets.hovered.weak_bg_fill = p.accent_soft;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.bg_fill = p.accent;
    visuals.widgets.active.weak_bg_fill = p.accent;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, p.accent_hover);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    let egui_theme = if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_theme(egui_theme);
    ctx.set_visuals_of(egui_theme, visuals);
    ctx.set_zoom_factor(zoom.clamp(0.85, 1.35));

    ctx.style_mut_of(egui_theme, |style| {
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 7.0);
        style.spacing.window_margin = Margin::same(16);
        style.spacing.interact_size.y = 30.0;
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(19.0, FontFamily::Name(FONT_SEMIBOLD.into())),
        );
        style.text_styles.insert(
            TextStyle::Body,
            FontId::new(13.5, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(13.0, FontFamily::Name(FONT_MEDIUM.into())),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(11.5, FontFamily::Name(FONT_MEDIUM.into())),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(12.0, FontFamily::Monospace),
        );
    });

    p
}

pub fn semibold(text: impl Into<String>, size: f32, color: Color32) -> egui::RichText {
    egui::RichText::new(text)
        .font(FontId::new(size, FontFamily::Name(FONT_SEMIBOLD.into())))
        .color(color)
}

pub fn bold(text: impl Into<String>, size: f32, color: Color32) -> egui::RichText {
    egui::RichText::new(text)
        .font(FontId::new(size, FontFamily::Name(FONT_BOLD.into())))
        .color(color)
}

pub fn medium(text: impl Into<String>, size: f32, color: Color32) -> egui::RichText {
    egui::RichText::new(text)
        .font(FontId::new(size, FontFamily::Name(FONT_MEDIUM.into())))
        .color(color)
}

pub fn card_frame(p: &FerrumPalette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
}

pub fn pill_badge(ui: &mut egui::Ui, label: &str, fg: Color32, bg: Color32) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(medium(label, 11.5, fg));
        });
}

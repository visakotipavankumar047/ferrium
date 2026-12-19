mod app;
mod state;
mod theme;
mod views;
mod widgets;

use app::FerrumApp;
use ferrum_rag::spawn_coordinator;
use ferrum_types::AppConfig;
use std::sync::Arc;

fn main() -> eframe::Result<()> {
    dotenvy::dotenv().ok();
    if let Some(support_dir) = AppConfig::macos_app_support_dir() {
        dotenvy::from_path(support_dir.join(".env")).ok();
    }
    let config = AppConfig::from_env();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to initialize Tokio runtime");

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Ferrum — Document Intelligence & Retrieval Engine")
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([960.0, 640.0]),
        ..Default::default()
    };

    let rt_handle = rt.handle().clone();
    eframe::run_native(
        "Ferrum",
        native_options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            let repaint = Arc::new(move || ctx.request_repaint());
            let (coord, ev_rx) = spawn_coordinator(&rt_handle, config.clone(), repaint)
                .map_err(|e| Box::<dyn std::error::Error + Send + Sync>::from(e.to_string()))?;
            Ok(Box::new(FerrumApp::new(cc, config, coord, ev_rx, rt_handle)))
        }),
    )
}

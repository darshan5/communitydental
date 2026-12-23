#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod recorder;

fn main() -> eframe::Result {
    let config = std::env::args_os().nth(1).map(Into::into).or_else(cd_core::config::default_path);
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_inner_size([1360.0, 880.0]).with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native("Community Dental", options, Box::new(|cc| {
        app::apply_style(&cc.egui_ctx);
        Ok(Box::new(app::App::new(config.as_deref())))
    }))
}

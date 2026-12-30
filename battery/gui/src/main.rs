//! Window with the battery data of the Panasonic Toughbook CF-31.

mod app;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_title("CF-31 Battery")
            // Name of the desktop file, which provides the icon.
            .with_app_id("cf31-battery")
            .with_inner_size([640.0, 680.0])
            .with_min_inner_size([480.0, 400.0]),
        ..Default::default()
    };
    eframe::run_native("cf31-battery", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

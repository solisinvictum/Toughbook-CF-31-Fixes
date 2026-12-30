//! Touchscreen calibration for the Panasonic Toughbook CF-31.

mod app;
mod kwin;
mod lang;
mod save;
mod session;
mod touch;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_title("CF-31 Touchscreen")
            // Name of the desktop file, which provides the icon.
            .with_app_id("cf31-touchscreen")
            .with_inner_size([620.0, 600.0])
            .with_min_inner_size([520.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native(
        "cf31-touchscreen",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}

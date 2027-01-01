//! Display scaling for the Panasonic Toughbook CF-31.

mod app;
mod command;
mod fonts;
mod lang;
mod screen;
mod sharp;
mod signals;
mod touch;

use eframe::egui;

fn main() -> eframe::Result {
    if let Err(e) = signals::watch() {
        eprintln!("{e}");
    }
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_title("CF-31 Display")
            // Name of the desktop file, which provides the icon.
            .with_app_id("cf31-display")
            .with_inner_size([680.0, 660.0])
            .with_min_inner_size([520.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "cf31-display",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}

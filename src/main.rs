#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod api;
mod artwork;
mod backup;
mod categories;
#[cfg(windows)]
mod desktop;
mod manual_cache;
mod model;
mod player;
mod ui;
#[cfg(windows)]
mod video;
use eframe::egui;
fn main() -> eframe::Result<()> {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap();
    eframe::run_native(
        "YesPlayMusic",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_decorations(!cfg!(windows))
                .with_app_id("kkmusic-rust")
                .with_icon(icon)
                .with_inner_size([1440., 840.])
                .with_min_inner_size([1080., 720.]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(ui::App::new(cc)))),
    )
}

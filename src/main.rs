#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod cli;
mod config;
mod conn;
mod i18n;
#[allow(dead_code)]
mod icons;
mod import;
mod logo;
mod secret;
mod tab;
mod term;
mod theme;
mod ui;
mod update;
mod win;

fn main() -> eframe::Result {
    let launch = cli::parse(std::env::args().skip(1));
    let (rgba, size) = logo::icon(64);
    let viewport = egui::ViewportBuilder::default()
        .with_title("KiTTY")
        .with_app_id("kitty-rust")
        .with_decorations(false)
        .with_inner_size([1180.0, 740.0])
        .with_min_inner_size(app::MIN_SIZE)
        .with_icon(egui::IconData { rgba, width: size, height: size });
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    eframe::run_native("KiTTY", options, Box::new(|cc| Ok(Box::new(app::App::new(cc, config::Store::open(), launch)))))
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod codec;
mod data;
mod logger;
mod maxroll;
mod preview;
mod profiles;
mod proto;
mod updater;

use app::D4FilterApp;
use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Diablo 4 Loot Filter Builder (Rust)")
            .with_inner_size([1120.0, 760.0])
            .with_min_inner_size([860.0, 580.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Diablo 4 Loot Filter Builder",
        options,
        Box::new(|cc| Ok(Box::new(D4FilterApp::new(cc)))),
    )
}

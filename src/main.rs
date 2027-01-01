#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backup;
mod catalog;
mod chipset_catalog;
mod driver_scanner;
mod i18n;
mod installer;
mod mcp;
mod models;
mod runtimes;
mod tools;
mod ui;
mod utils;
mod vendor_catalog;

use eframe::egui;
use std::sync::Arc;

fn load_app_icon() -> egui::IconData {
    const ICON_RGBA: &[u8] = include_bytes!("../assets/icon_256.rgba");
    egui::IconData {
        rgba: ICON_RGBA.to_vec(),
        width: 256,
        height: 256,
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().skip(1).any(|a| a == "--mcp") {
        std::process::exit(mcp::run());
    }
    if let Some(pos) = args.iter().position(|a| a == "--mcp-elevated") {
        std::process::exit(mcp::run_elevated_helper(&args[(pos + 1)..]));
    }
    if !utils::is_elevated() {
        let _ = utils::relaunch_as_admin();
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("BurrowDriverUpdater {}", env!("CARGO_PKG_VERSION")))
            .with_icon(Arc::new(load_app_icon()))
            .with_decorations(false)
            .with_inner_size([980.0, 630.0])
            .with_min_inner_size([860.0, 560.0]),
        ..Default::default()
    };

    eframe::run_native(
        "BurrowDriverUpdater",
        options,
        Box::new(|cc| Ok(Box::new(ui::BurrowDriverUpdaterApp::new(cc)))),
    )
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! `mapcomposer`: abre a janela principal. Os argumentos são imagens a abrir no arranque; `--escuro` usa o tema escuro.

use mc_app::app::MapComposerApp;
use std::path::PathBuf;

fn main() -> eframe::Result {
    let mut escuro = false;
    let mut ficheiros = Vec::new();
    for a in std::env::args().skip(1) {
        if a == "--escuro" {
            escuro = true;
        } else {
            ficheiros.push(PathBuf::from(a));
        }
    }
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([1200.0, 800.0])
        .with_min_inner_size([640.0, 420.0])
        .with_title("MapComposer")
        .with_drag_and_drop(true);
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    eframe::run_native(
        "MapComposer",
        options,
        Box::new(move |cc| {
            mc_app::tema::aplicar(&cc.egui_ctx, escuro);
            Ok(Box::new(MapComposerApp::novo(ficheiros, escuro)))
        }),
    )
}

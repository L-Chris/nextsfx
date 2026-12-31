//! nextsfx — 轻量音效逆向合成桌面工具。
//!
//! 用法：`nextsfx [file.wav|file.sfx|file.json]`，首参数为启动时打开的文件。

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod audio;
mod fonts;
mod panels;
mod plots;
mod state;
mod theme;
mod util;
mod workers;

use std::path::PathBuf;

use eframe::egui;

struct NextSfxApp {
    state: state::AppState,
}

impl NextSfxApp {
    fn new(cc: &eframe::CreationContext<'_>, initial: Option<PathBuf>) -> Self {
        theme::setup(&cc.egui_ctx);
        fonts::install_cjk_fallback_async(cc.egui_ctx.clone());
        Self {
            state: state::AppState::new(&cc.egui_ctx, initial),
        }
    }
}

impl eframe::App for NextSfxApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.state.tick(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        panels::render(ui, &mut self.state);
    }
}

fn main() {
    let initial = std::env::args_os().nth(1).map(PathBuf::from).filter(|p| {
        if p.exists() {
            true
        } else {
            eprintln!("nextsfx: file not found: {}", p.display());
            false
        }
    });

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([880.0, 560.0])
            .with_title("nextsfx — tiny SFX inverse studio"),
        ..Default::default()
    };

    if let Err(e) = eframe::run_native(
        "nextsfx",
        options,
        Box::new(move |cc| Ok(Box::new(NextSfxApp::new(cc, initial)))),
    ) {
        eprintln!("nextsfx: failed to start UI: {e}");
        std::process::exit(1);
    }
}

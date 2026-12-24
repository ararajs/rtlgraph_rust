//! The rtlgraph window.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod canvas;
mod code;
mod panels;
mod png;
mod scene;
mod script;
mod table;

use eframe::egui;

pub fn rgb(c: u32) -> egui::Color32 {
    egui::Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Exit code that tells the command-line program to carry on without a window.
const NO_WINDOW: i32 = 3;

fn main() {
    let start = app::Start::from_args(std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1500.0, 920.0]).with_title("rtlgraph"),
        ..Default::default()
    };
    if let Err(e) = eframe::run_native("rtlgraph", options, Box::new(|cc| Ok(Box::new(app::App::new(cc, start))))) {
        eprintln!("rtlgraph-gui: {e}");
        std::process::exit(NO_WINDOW);
    }
}

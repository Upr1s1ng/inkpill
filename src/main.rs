#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(clippy::too_many_arguments, clippy::upper_case_acronyms, clippy::type_complexity)]

mod config;
mod json_mini;
mod modules;
mod os;
mod snapshot;
mod state;
mod ui;
mod util;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        let dir = args.get(i + 1).cloned().unwrap_or_else(|| "snapshots".into());
        if let Err(err) = snapshot::run(&dir) {
            eprintln!("snapshot failed: {err:?}");
        }
        return;
    }
    if let Err(err) = os::window::NotchWindow::run() {
        eprintln!("Islet failed to initialize: {err:?}");
    }
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(clippy::too_many_arguments, clippy::upper_case_acronyms, clippy::type_complexity)]

mod config;
mod json_mini;
mod modules;
mod os;
mod state;
mod ui;
mod util;

fn main() {
    if let Err(err) = os::window::NotchWindow::run() {
        eprintln!("Notch failed to initialize: {err:?}");
    }
}

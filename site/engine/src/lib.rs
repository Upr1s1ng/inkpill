//! Inkpill's interface, running in a browser: the app's own drawing code, springs, command bar and
//! timers (see `build.rs`), with a canvas in place of Direct2D and pretend data in place of a PC.
#![allow(dead_code, unused_imports, clippy::too_many_arguments, clippy::upper_case_acronyms, clippy::type_complexity)]

include!(concat!(env!("OUT_DIR"), "/app.rs"));

#[path = "../../../src/config.rs"]
mod config;
#[path = "../../../src/hotkeys.rs"]
mod hotkeys;
#[path = "../../../src/i18n.rs"]
mod i18n;
#[path = "../../../src/json_mini.rs"]
mod json_mini;
#[path = "../../../src/ui/mod.rs"]
mod ui;
mod covers;
mod demo;
mod os {
    pub mod d2d;
}
mod legacy {
    pub fn data_dir(base: &std::path::Path) -> std::path::PathBuf {
        base.join("Inkpill")
    }
}
mod log {
    pub fn info(_: &str) {}
    pub fn warn(_: &str) {}
}

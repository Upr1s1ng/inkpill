#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(
    clippy::too_many_arguments,
    clippy::upper_case_acronyms,
    clippy::type_complexity
)]

mod config;
mod hotkeys;
mod i18n;
mod json_mini;
mod legacy;
mod log;
mod modules;
mod os;
mod snapshot;
mod state;
mod ui;
mod util;

/// Append panics to `crash.log` (capped at 64 KiB) so a crash leaves a trace. A panic on the
/// UI thread ends the process, so no topmost zombie window can outlive it.
fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let path = config::app_data_dir().join("crash.log");
        let big = std::fs::metadata(&path)
            .map(|m| m.len() > 64 * 1024)
            .unwrap_or(false);
        let thread = std::thread::current();
        let line = format!(
            "[v{}] thread '{}': {info}\n",
            env!("CARGO_PKG_VERSION"),
            thread.name().unwrap_or("?")
        );
        use std::io::Write;
        let mut opts = std::fs::OpenOptions::new();
        opts.create(true);
        if big {
            opts.write(true).truncate(true);
        } else {
            opts.append(true);
        }
        if let Ok(mut f) = opts.open(&path) {
            let _ = f.write_all(line.as_bytes());
        }
        if thread.name() == Some("main") {
            std::process::exit(101);
        }
        default(info);
    }));
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // Run by an AI agent at every step, so before anything that takes time.
    match args.get(1).map(String::as_str) {
        Some("--hook") => {
            let agent = args.get(2).and_then(|a| modules::agents::Agent::from_key(a));
            modules::agent_hook::run(agent.unwrap_or_default())
        }
        Some("--ask") => modules::question::run(&args[1..]),
        Some("--statusline") => modules::agent_hook::status_line(args.get(2).map(String::as_str)),
        _ => {}
    }
    install_panic_hook();
    let plain_start = !args.iter().any(|a| a == "--snapshot") && !modules::live::is_cli(&args);
    if plain_start && legacy::take_over(std::env::var_os("INKPILL_MULTI").is_some()) {
        return;
    }
    log::init(args.iter().any(|a| a == "--verbose"));
    log::info("starting");
    modules::net::start();
    if let Some(ok) = modules::live::run_cli(&args) {
        std::process::exit(if ok { 0 } else { 1 });
    }
    if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        let dir = args
            .get(i + 1)
            .cloned()
            .unwrap_or_else(|| "snapshots".into());
        if let Err(err) = snapshot::run(&dir) {
            eprintln!("snapshot failed: {err:?}");
        }
        return;
    }
    if let Err(err) = os::window::IslandWindow::run() {
        eprintln!("Inkpill failed to initialize: {err:?}");
    }
}

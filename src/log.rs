//! Tiny file logger: `%LOCALAPPDATA%\Inkpill\logs\inkpill.log`, rotated at 256 KiB (one `.old` copy).
//! Warnings and errors are always written; info lines only with `--verbose`.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};

static VERBOSE: AtomicBool = AtomicBool::new(false);
const MAX_BYTES: u64 = 256 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Info,
    Warn,
    Error,
}

pub fn init(verbose: bool) {
    VERBOSE.store(verbose, Ordering::Relaxed);
}

fn enabled(level: Level, verbose: bool) -> bool {
    level != Level::Info || verbose
}

fn tag(level: Level) -> &'static str {
    match level {
        Level::Info => "INFO ",
        Level::Warn => "WARN ",
        Level::Error => "ERROR",
    }
}

pub fn write(level: Level, msg: &str) {
    if !enabled(level, VERBOSE.load(Ordering::Relaxed)) {
        return;
    }
    let dir = crate::config::app_data_dir().join("logs");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("inkpill.log");
    if std::fs::metadata(&path).map(|m| m.len() > MAX_BYTES).unwrap_or(false) {
        let _ = std::fs::rename(&path, dir.join("inkpill.old.log"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let t = crate::util::local_now();
        let _ = writeln!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {} {}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, tag(level), msg.replace('\n', " | ")
        );
    }
}

/// Last `n` lines of the log.
pub fn tail(n: usize) -> Vec<String> {
    let text = std::fs::read(crate::config::app_data_dir().join("logs").join("inkpill.log")).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].iter().map(|l| l.chars().take(110).collect()).collect()
}

pub fn info(msg: &str) {
    write(Level::Info, msg);
}
pub fn warn(msg: &str) {
    write(Level::Warn, msg);
}
#[allow(dead_code)]
pub fn error(msg: &str) {
    write(Level::Error, msg);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_needs_verbose() {
        assert!(!enabled(Level::Info, false));
        assert!(enabled(Level::Info, true));
        assert!(enabled(Level::Warn, false));
        assert!(enabled(Level::Error, false));
    }
}

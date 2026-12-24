//! Live Activities: other programs push peeks into Inkpill through the local named pipe
//! `\\.\pipe\inkpill` (current user only, no remote clients). One command per line:
//!
//! ```text
//! notify <title>|<subtitle>
//! progress <0-100> <label>
//! timer <minutes> <label>
//! status <text>
//! clear
//! ```
//!
//! `progress` and `status` stay on the island until 100, `clear`, or 15 minutes without an update.
//!
//! `inkpill.exe --notify "Build done" "all green"` and `inkpill.exe --progress 40 "Export"` write
//! to the pipe, so no extra binary is needed.

use std::sync::mpsc::{self, Receiver};

use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE, LPARAM, WPARAM};
use windows::Win32::Storage::FileSystem::{ReadFile, PIPE_ACCESS_INBOUND};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// The off-screen test instance listens on its own pipe.
pub fn pipe_name() -> &'static str {
    if std::env::var_os("INKPILL_OFFSCREEN").is_some() { r"\\.\pipe\inkpill-test" } else { r"\\.\pipe\inkpill" }
}
const MAX_REQUEST: usize = 4096;
const MAX_TEXT: usize = 80;

#[derive(Clone, Debug, PartialEq)]
pub enum LiveMsg {
    Notify { title: String, sub: String },
    Progress { pct: u8, label: String },
    Timer { secs: u64, label: String },
    Status(String),
    Clear,
}

fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(MAX_TEXT).collect::<String>().trim().to_string()
}

/// Parses one protocol line; unknown or malformed lines yield `None`.
pub fn parse_line(line: &str) -> Option<LiveMsg> {
    let line = line.trim();
    let (cmd, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    match cmd.to_ascii_lowercase().as_str() {
        "notify" => {
            let (t, s) = rest.split_once('|').unwrap_or((rest, ""));
            let title = clean(t);
            (!title.is_empty()).then(|| LiveMsg::Notify { title, sub: clean(s) })
        }
        "progress" => {
            let rest = rest.trim_start();
            let (n, label) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let pct: f64 = n.trim_end_matches('%').parse().ok()?;
            pct.is_finite().then(|| LiveMsg::Progress { pct: pct.clamp(0.0, 100.0).round() as u8, label: clean(label) })
        }
        "timer" => {
            let rest = rest.trim_start();
            let (n, label) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let mins: f64 = n.parse().ok()?;
            // Up to a day, in minutes ("0.5" = 30 s).
            (mins > 0.0 && mins <= 1440.0).then(|| LiveMsg::Timer { secs: (mins * 60.0).round().max(1.0) as u64, label: clean(label) })
        }
        "status" => {
            let t = clean(rest);
            (!t.is_empty()).then_some(LiveMsg::Status(t))
        }
        "clear" => Some(LiveMsg::Clear),
        _ => None,
    }
}

pub struct LiveFeed {
    rx: Receiver<LiveMsg>,
}

impl LiveFeed {
    pub fn spawn(hwnd: HWND, msg: u32) -> Self {
        let (tx, rx) = mpsc::channel();
        let raw = hwnd.0 as isize;
        std::thread::Builder::new()
            .name("inkpill-live".into())
            .spawn(move || unsafe {
                loop {
                    let pipe = CreateNamedPipeW(
                        &HSTRING::from(pipe_name()),
                        PIPE_ACCESS_INBOUND,
                        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                        PIPE_UNLIMITED_INSTANCES,
                        0,
                        MAX_REQUEST as u32,
                        0,
                        None,
                    );
                    if pipe == INVALID_HANDLE_VALUE {
                        std::thread::sleep(std::time::Duration::from_secs(5));
                        continue;
                    }
                    if ConnectNamedPipe(pipe, None).is_ok() || windows::Win32::Foundation::GetLastError() == windows::Win32::Foundation::ERROR_PIPE_CONNECTED {
                        let mut data = Vec::new();
                        let mut buf = [0u8; 512];
                        while data.len() < MAX_REQUEST {
                            let mut n = 0u32;
                            if ReadFile(pipe, Some(&mut buf), Some(&mut n), None).is_err() || n == 0 {
                                break;
                            }
                            data.extend_from_slice(&buf[..n as usize]);
                        }
                        let mut any = false;
                        for line in String::from_utf8_lossy(&data).lines().take(8) {
                            if let Some(m) = parse_line(line) {
                                let _ = tx.send(m);
                                any = true;
                            }
                        }
                        if any {
                            let _ = PostMessageW(Some(HWND(raw as *mut _)), msg, WPARAM(0), LPARAM(0));
                        }
                        let _ = DisconnectNamedPipe(pipe);
                    }
                    let _ = CloseHandle(pipe);
                }
            })
            .ok();
        Self { rx }
    }

    pub fn drain(&self) -> Vec<LiveMsg> {
        self.rx.try_iter().collect()
    }
}

/// Client side (`inkpill.exe --notify ...`): write one line to the running instance.
pub fn send(line: &str) -> bool {
    use std::io::Write;
    std::fs::OpenOptions::new().write(true).open(pipe_name()).and_then(|mut f| f.write_all(line.as_bytes())).is_ok()
}

/// Handles `--notify <title> [sub]` / `--progress <pct> [label]` / `--timer <minutes> [label]` / `--status <text>` / `--clear`; returns true if the args were a live command.
/// Is this start only a message to the running copy?
pub fn is_cli(args: &[String]) -> bool {
    args.get(1).is_some_and(|a| ["--notify", "--progress", "--timer", "--status", "--clear"].contains(&a.as_str()))
}

pub fn run_cli(args: &[String]) -> Option<bool> {
    let line = match args.get(1).map(String::as_str)? {
        "--notify" => format!("notify {}|{}", args.get(2)?, args.get(3).map(String::as_str).unwrap_or("")),
        "--progress" => format!("progress {} {}", args.get(2)?, args.get(3).map(String::as_str).unwrap_or("")),
        "--timer" => format!("timer {} {}", args.get(2)?, args.get(3).map(String::as_str).unwrap_or("")),
        "--status" => format!("status {}", args.get(2)?),
        "--clear" => "clear".to_string(),
        _ => return None,
    };
    Some(send(&line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notify_parses() {
        assert_eq!(parse_line("notify Build done|all green"), Some(LiveMsg::Notify { title: "Build done".into(), sub: "all green".into() }));
        assert_eq!(parse_line("NOTIFY  Hi"), Some(LiveMsg::Notify { title: "Hi".into(), sub: "".into() }));
        assert_eq!(parse_line("notify |x"), None);
    }

    #[test]
    fn progress_parses_and_clamps() {
        assert_eq!(parse_line("progress 40 Export"), Some(LiveMsg::Progress { pct: 40, label: "Export".into() }));
        assert_eq!(parse_line("progress 250%"), Some(LiveMsg::Progress { pct: 100, label: "".into() }));
        assert_eq!(parse_line("progress -5 x"), Some(LiveMsg::Progress { pct: 0, label: "x".into() }));
        assert_eq!(parse_line("progress abc"), None);
        assert_eq!(parse_line("progress NaN"), None);
    }

    #[test]
    fn timer_parses_minutes() {
        assert_eq!(parse_line("timer 5 Tea"), Some(LiveMsg::Timer { secs: 300, label: "Tea".into() }));
        assert_eq!(parse_line("timer 0.5"), Some(LiveMsg::Timer { secs: 30, label: "".into() }));
        for bad in ["timer 0", "timer -3", "timer 99999", "timer NaN", "timer x"] {
            assert_eq!(parse_line(bad), None, "{bad}");
        }
    }

    #[test]
    fn status_and_clear_parse() {
        assert_eq!(parse_line("status Deploying"), Some(LiveMsg::Status("Deploying".into())));
        assert_eq!(parse_line("status"), None);
        assert_eq!(parse_line("clear"), Some(LiveMsg::Clear));
    }

    #[test]
    fn junk_and_control_chars_are_dropped() {
        assert_eq!(parse_line("rm -rf /"), None);
        assert_eq!(parse_line(""), None);
        let long = format!("notify {}", "x".repeat(500));
        if let Some(LiveMsg::Notify { title, .. }) = parse_line(&long) {
            assert_eq!(title.len(), MAX_TEXT);
        } else {
            panic!();
        }
        assert_eq!(parse_line("notify a\u{7}b"), Some(LiveMsg::Notify { title: "ab".into(), sub: "".into() }));
    }

    /// Round trip through the real pipe (no window): `cargo test live_pipe -- --ignored`.
    #[test]
    #[ignore]
    fn live_pipe_round_trip() {
        let feed = LiveFeed::spawn(HWND::default(), 0);
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(send("notify Hello|World\nprogress 55 Copy"));
        std::thread::sleep(std::time::Duration::from_millis(300));
        let got = feed.drain();
        assert_eq!(got.len(), 2, "{got:?}");
    }
}

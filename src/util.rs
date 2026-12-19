//! Small local-time helpers (no chrono dependency).

use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::SystemInformation::GetLocalTime;

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn local_now() -> SYSTEMTIME {
    unsafe { GetLocalTime() }
}

/// Local calendar day as YYYYMMDD.
pub fn local_day_key() -> u32 {
    let t = local_now();
    t.wYear as u32 * 10_000 + t.wMonth as u32 * 100 + t.wDay as u32
}

/// Seconds elapsed since local midnight.
pub fn local_secs_of_day() -> u32 {
    let t = local_now();
    t.wHour as u32 * 3600 + t.wMinute as u32 * 60 + t.wSecond as u32
}

/// Unix timestamp of the next local occurrence of HH:MM (today if still ahead, else tomorrow),
/// plus whether that occurrence is tomorrow.
pub fn next_local_hhmm(h: u32, m: u32) -> (u64, bool) {
    let now = unix_now();
    let since_midnight = local_secs_of_day() as i64;
    let target = (h * 3600 + m * 60) as i64;
    let mut delta = target - since_midnight;
    let tomorrow = delta <= 0;
    if tomorrow {
        delta += 86_400;
    }
    (now + delta as u64, tomorrow)
}

/// Local HH:MM of a unix timestamp that lies within the next ~48h.
pub fn local_hhmm_of(ts: u64) -> String {
    let now = unix_now() as i64;
    let secs = (local_secs_of_day() as i64 + (ts as i64 - now)).rem_euclid(86_400);
    format!("{:02}:{:02}", secs / 3600, (secs / 60) % 60)
}

/// Local due-time label for a timestamp, relative to today:
/// "15:30", "Tmrw 09:00", "Yday 18:00", or "Fri 09:00" within the week.
pub fn due_label_of(ts: u64) -> String {
    let now = unix_now() as i64;
    let since_midnight = local_secs_of_day() as i64;
    let rel = since_midnight + (ts as i64 - now);
    let day = rel.div_euclid(86_400);
    let secs = rel.rem_euclid(86_400);
    let hhmm = format!("{:02}:{:02}", secs / 3600, (secs / 60) % 60);
    match day {
        0 => hhmm,
        1 => format!("Tmrw {hhmm}"),
        -1 => format!("Yday {hhmm}"),
        2..=6 => {
            let wd = (local_now().wDayOfWeek as i64 + day).rem_euclid(7) as usize;
            format!("{} {hhmm}", &WEEKDAYS[wd][..3])
        }
        _ => hhmm,
    }
}

pub const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
pub const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September",
    "October", "November", "December",
];

/// e.g. "Wednesday, 16 December"
pub fn long_date() -> String {
    let t = local_now();
    format!(
        "{}, {} {}",
        WEEKDAYS[(t.wDayOfWeek as usize) % 7],
        t.wDay,
        MONTHS[((t.wMonth as usize).max(1) - 1) % 12]
    )
}

/// Formats seconds as M:SS or H:MM:SS.
pub fn fmt_duration(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_labels_are_relative_to_today() {
        let now = unix_now();
        let into_day = local_secs_of_day() as u64;
        let today_noonish = now - into_day + 12 * 3600 + 30 * 60;
        assert_eq!(due_label_of(today_noonish), "12:30");
        assert_eq!(due_label_of(today_noonish + 86_400), "Tmrw 12:30");
        assert_eq!(due_label_of(today_noonish - 86_400), "Yday 12:30");
        assert!(due_label_of(today_noonish + 3 * 86_400).ends_with(" 12:30"));
    }

    #[test]
    fn durations() {
        assert_eq!(fmt_duration(0.0), "0:00");
        assert_eq!(fmt_duration(65.9), "1:05");
        assert_eq!(fmt_duration(3725.0), "1:02:05");
        assert_eq!(fmt_duration(-5.0), "0:00");
    }

    #[test]
    fn next_hhmm_is_within_a_day_and_round_trips() {
        for (h, m) in [(0, 0), (9, 5), (23, 59)] {
            let (ts, _) = next_local_hhmm(h, m);
            let now = unix_now();
            assert!(ts > now && ts <= now + 86_400);
            assert_eq!(local_hhmm_of(ts), format!("{h:02}:{m:02}"));
        }
    }
}

/// Writes a file via a temp file + rename, so a crash or power loss mid-save
/// never leaves a truncated file behind (which would load as empty defaults).
pub fn write_atomic(path: impl AsRef<std::path::Path>, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    let path = path.as_ref();
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, contents)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod fuzz_smoke {
    /// Adversarial inputs must never panic any hand-written parser.
    #[test]
    fn parsers_never_panic() {
        let seeds = [
            "", " ", "(", ")))", "((1+", "1/0", "0/0", "1e999999", "99999999999999999999999*9999999999999", "1,5+2,5", "-", "--5", "%", "5%of", "1 usd to", "to to to",
            "in 999999999999999999999h", "in -5m", "tomorrow 25:99", "😀 café 日本語 مرحبا", "[00:00.00]", "[99:99.999]x[", "[offset:abc]", "\u{0}\u{1}", "{\"a\":", "[1,2", "\"\\u12", "\"\\ud800\"",
            "t 0m", "t 99999999999h", "sw", "open ", "? ", "2^2^2^2^2^2^2^2", "5!", "√",
        ];
        for s in seeds {
            let _ = crate::json_mini::parse(s);
            let _ = crate::modules::command::eval(s);
            let _ = crate::modules::command::parse(s, &[]);
            let _ = crate::modules::lyrics::parse_lrc(s);
            let _ = crate::modules::tasks::parse_due(s);
            let _ = crate::modules::updater::is_newer(s, "0.1.0");
        }
    }
}

/// Text block for the "Copy debug info" button. Contains no tokens, paths or account data.
pub fn debug_report(version: &str, monitors: i32, dpi: f32, cfg: &str, crash_log: &str) -> String {
    let tail: Vec<&str> = crash_log.lines().rev().take(12).collect();
    let tail = tail.into_iter().rev().collect::<Vec<_>>().join("\n");
    format!("Islet v{version}\nMonitors: {monitors}\nDPI scale: {dpi:.2}\nConfig: {cfg}\nLast crash log lines:\n{}", if tail.is_empty() { "(none)" } else { &tail })
}

#[cfg(test)]
mod debug_tests {
    use super::debug_report;
    #[test]
    fn report_has_version_and_tail() {
        let log: String = (0..30).map(|i| format!("l{i}\n")).collect();
        let r = debug_report("1.2.3", 2, 1.5, "a=b", &log);
        assert!(r.contains("Islet v1.2.3") && r.contains("l29") && !r.contains("l5\n"));
        assert!(debug_report("1", 1, 1.0, "", "").contains("(none)"));
    }
}

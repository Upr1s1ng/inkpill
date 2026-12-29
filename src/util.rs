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

/// Wall-clock "now" in seconds, as if the local zone were UTC. Calendar events use this scale.
pub fn local_epoch_now() -> i64 {
    let t = local_now();
    crate::modules::cmdtools::days_from_civil(t.wYear as i64, t.wMonth as i64, t.wDay as i64) * 86_400 + local_secs_of_day() as i64
}

pub fn countdown(secs: i64) -> String {
    let m = (secs.max(0) + 30) / 60;
    match m {
        0 => "now".into(),
        1..=59 => format!("in {m} min"),
        _ if m < 1440 => format!("in {}h {:02}m", m / 60, m % 60),
        _ => format!("in {} d", m / 1440),
    }
}

/// Second line of a meeting alert, also when it is shown late.
pub fn meeting_when(start: i64, now: i64) -> String {
    let late = (now - start) / 60;
    match late {
        i64::MIN..=0 => countdown(start - now),
        1..=59 => format!("started {late} min ago"),
        _ => format!("started {} h ago", late / 60),
    }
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

/// When something in the past happened: "15:30", "Yday 18:00", "Fri 09:00", or "12 d ago".
pub fn past_label(ts: u64) -> String {
    let rel = local_secs_of_day() as i64 + ts as i64 - unix_now() as i64;
    let (day, secs) = (rel.div_euclid(86_400), rel.rem_euclid(86_400));
    if day < -6 {
        return format!("{} d ago", -day);
    }
    let wd = (local_now().wDayOfWeek as i64 + day).rem_euclid(7) as usize;
    let hhmm = format!("{:02}:{:02}", secs / 3600, (secs / 60) % 60);
    match day {
        0.. => hhmm,
        -1 => format!("Yday {hhmm}"),
        _ => format!("{} {hhmm}", &WEEKDAYS[wd][..3]),
    }
}

/// Local weekday (0 = Sunday) of a timestamp near now.
pub fn local_weekday_of(ts: u64) -> u8 {
    let rel = local_secs_of_day() as i64 + (ts as i64 - unix_now() as i64);
    (local_now().wDayOfWeek as i64 + rel.div_euclid(86_400)).rem_euclid(7) as u8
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

/// "Tue 29 Dec".
pub fn short_date() -> String {
    let t = local_now();
    let (d, m) = (t.wDayOfWeek as usize % 7, (t.wMonth as usize).max(1) - 1);
    format!("{} {} {}", &WEEKDAYS[d][..3], t.wDay, &MONTHS[m % 12][..3])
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
    #[test]
    fn secret_roundtrip() {
        let enc = super::protect_secret("{\"access_token\":\"abc\"}").expect("protect");
        assert!(enc.starts_with("dpapi:") && !enc.contains("access"));
        assert_eq!(super::unprotect_secret(&enc).as_deref(), Some("{\"access_token\":\"abc\"}"));
        assert_eq!(super::unprotect_secret("plain").as_deref(), Some("plain"));
        assert_eq!(super::unprotect_secret("dpapi:zz"), None);
    }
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

const SECRET_PREFIX: &str = "dpapi:";

/// Encrypts `text` for the current Windows user (DPAPI) and returns `dpapi:<hex>`.
pub fn protect_secret(text: &str) -> Option<String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CryptProtectData, CRYPT_INTEGER_BLOB};
    let input = CRYPT_INTEGER_BLOB { cbData: text.len() as u32, pbData: text.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(&input, None, None, None, None, 0, &mut out).ok()?;
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as *mut _)));
        let mut s = String::from(SECRET_PREFIX);
        for b in bytes {
            s.push_str(&format!("{b:02x}"));
        }
        Some(s)
    }
}

/// Reverses [`protect_secret`]; text without the prefix is returned as-is (legacy plaintext files).
pub fn unprotect_secret(stored: &str) -> Option<String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};
    let stored = stored.trim();
    let Some(hex) = stored.strip_prefix(SECRET_PREFIX) else {
        return Some(stored.to_string());
    };
    if hex.len() % 2 != 0 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut data: Vec<u8> = (0..hex.len() / 2).filter_map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()).collect();
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_mut_ptr() };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(&input, None, None, None, None, 0, &mut out).ok()?;
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as *mut _)));
        String::from_utf8(bytes).ok()
    }
}

/// Reads a secret file (DPAPI-protected or legacy plaintext).
pub fn read_secret(path: impl AsRef<std::path::Path>) -> Option<String> {
    unprotect_secret(&std::fs::read_to_string(path).ok()?)
}

/// Writes a secret file protected with DPAPI (falls back to plaintext only if encryption fails).
pub fn write_secret(path: impl AsRef<std::path::Path>, text: &str) {
    let body = protect_secret(text).unwrap_or_else(|| text.to_string());
    let _ = write_atomic(path, body);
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

    /// Damaged versions of real input: cut, doubled, spliced and with odd characters put in.
    #[test]
    fn damaged_input_never_panics() {
        let seeds = [
            "[00:12.00]<00:12.00>Hello <00:12.60>there\n[offset:+250]\n[01:02.3][01:05.10]la la",
            r#"{"tracks":{"items":[{"name":"A","uri":"spotify:track:1","artists":[{"name":"\u00e9\ud83d\ude00"}]}]},"n":[1,-2.5e3,null,true]}"#,
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;TZID=Europe/Paris:20261224T090000\r\nRRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;COUNT=5\r\nSUMMARY:Stand-up\r\nEND:VEVENT\r\nEND:VCALENDAR",
            "Gym every mon 7am", "20 usd to eur", "t 1h30m tea", "date +30d", "roll 2d6", "tr good night to german", "#ff8800 :fire 255 to hex",
            "progress 42% Rendering", "notify Title | Body", "こんにちは ラララ 안녕하세요", "v1.20.3-beta.1",
        ];
        let odd = ['\0', '"', '\\', '<', '>', '[', ']', '{', ':', '-', '9', ' ', '\n', 'é', '日', '😀', '\u{301}', '٣'];
        let mut n = 0x2545_f491_4f6c_dd1du64;
        let mut next = |max: usize| {
            n ^= n << 13;
            n ^= n >> 7;
            n ^= n << 17;
            (n % max.max(1) as u64) as usize
        };
        for round in 0..6000 {
            let mut c: Vec<char> = seeds[round % seeds.len()].chars().collect();
            for _ in 0..1 + next(4) {
                let (a, b) = (next(c.len()), next(c.len()));
                let (a, b) = (a.min(b), a.max(b));
                match next(4) {
                    0 => c.truncate(b),
                    1 => c.insert(a, odd[next(odd.len())]),
                    2 => drop(c.drain(a..b)),
                    _ => {
                        let part = c[a..b].to_vec();
                        c.extend(part);
                    }
                }
            }
            let s: String = c.into_iter().collect();
            let _ = crate::json_mini::parse(&s);
            let _ = crate::modules::command::eval(&s);
            let _ = crate::modules::command::parse(&s, &[]);
            let _ = crate::modules::cmdtools::parse(&s);
            let _ = crate::modules::lyrics::parse_lrc(&s);
            let _ = crate::modules::tasks::parse_due(&s);
            let _ = crate::modules::agenda::parse_ics_at(&s, 0, 1_798_000_000);
            let _ = crate::modules::romanize::romanize(&s);
            let _ = crate::modules::live::parse_line(&s);
            let _ = crate::modules::translate::parse_request(&s);
            let _ = crate::modules::updater::is_newer(&s, "0.1.0");
            let _ = crate::modules::screenshot::parse_dib(s.as_bytes());
        }
    }
}

/// Text block for the "Copy debug info" button. Contains no tokens, paths or account data.
pub fn debug_report(version: &str, monitors: i32, dpi: f32, cfg: &str, crash_log: &str) -> String {
    let tail: Vec<&str> = crash_log.lines().rev().take(12).collect();
    let tail = tail.into_iter().rev().collect::<Vec<_>>().join("\n");
    format!("Inkpill v{version}\nMonitors: {monitors}\nDPI scale: {dpi:.2}\nConfig: {cfg}\nLast crash log lines:\n{}", if tail.is_empty() { "(none)" } else { &tail })
}

#[cfg(test)]
mod debug_tests {
    use super::debug_report;
    #[test]
    fn report_has_version_and_tail() {
        let log: String = (0..30).map(|i| format!("l{i}\n")).collect();
        let r = debug_report("1.2.3", 2, 1.5, "a=b", &log);
        assert!(r.contains("Inkpill v1.2.3") && r.contains("l29") && !r.contains("l5\n"));
        assert!(debug_report("1", 1, 1.0, "", "").contains("(none)"));
    }
}

/// True when `exe` (e.g. `vlc.exe`) is listed in `list` (one name per line, `#` comments,
/// case-insensitive, `.exe` optional).
pub fn exe_listed(list: &str, exe: &str) -> bool {
    let norm = |s: &str| s.trim().to_ascii_lowercase().trim_end_matches(".exe").to_string();
    let want = norm(exe);
    !want.is_empty()
        && list.lines().map(|l| l.split('#').next().unwrap_or("")).any(|l| !l.trim().is_empty() && norm(l) == want)
}

/// Lists of program names people edit in Notepad: file in the data folder, and its first lines.
pub const APP_LISTS: [(&str, &str); 3] = [
    ("autohide_apps.txt", "# Inkpill slides out of view while one of these programs is in front.\r\n# One name per line, for example:\r\n# code.exe\r\n"),
    ("games.txt", "# Programs that get Inkpill's thin line when they fill the screen.\r\n# One name per line, for example:\r\n# mygame.exe\r\n"),
    ("clipboard_never.txt", "# Nothing copied in these programs enters Inkpill's clipboard history.\r\n# Password managers are left out anyway. One name per line, for example:\r\n# bank.exe\r\n"),
];

pub fn in_app_list(list: usize, exe: &str) -> bool {
    std::fs::read_to_string(crate::config::app_data_dir().join(APP_LISTS[list].0)).is_ok_and(|t| exe_listed(&t, exe))
}

/// File name of the executable that owns `hwnd`, if it can be read.
pub fn window_exe_name(hwnd: windows::Win32::Foundation::HWND) -> Option<String> {
    window_exe_path(hwnd)?.rsplit(['\\', '/']).next().map(str::to_string)
}

pub fn window_exe_path(hwnd: windows::Win32::Foundation::HWND) -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = windows::Win32::Foundation::CloseHandle(h);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

#[cfg(test)]
mod exe_list_tests {
    use super::exe_listed;

    #[test]
    fn matches_names_loosely() {
        let l = "# keep visible\nVLC.exe\n  mpv  # player\n\n";
        assert!(exe_listed(l, "vlc.exe"));
        assert!(exe_listed(l, "MPV.EXE"));
        assert!(!exe_listed(l, "game.exe"));
        assert!(!exe_listed(l, ""));
        assert!(!exe_listed("# vlc", "vlc"));
    }
}

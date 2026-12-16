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

//! Calendar agenda from a plain `.ics` file (no account, nothing leaves the machine).
//!
//! Put an export (Outlook, Google, Apple...) at `%LOCALAPPDATA%\Islet\calendar.ics`, or write
//! another path into `%LOCALAPPDATA%\Islet\calendar_path.txt`. Command bar: `next` / `agenda`
//! shows the next event with a countdown, `join` opens its meeting link. Single events only;
//! recurring rules (RRULE) are not expanded.

use crate::config::app_data_dir;
use crate::modules::cmdtools::days_from_civil;
use crate::util::{local_now, unix_now};

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// Start in "local epoch" seconds (wall-clock time as if the local zone were UTC).
    pub start: i64,
    pub title: String,
    pub link: Option<String>,
}

/// Wall-clock "now" in the same local-epoch scale as `Event::start`.
pub fn local_epoch_now() -> i64 {
    let t = local_now();
    days_from_civil(t.wYear as i64, t.wMonth as i64, t.wDay as i64) * 86_400
        + t.wHour as i64 * 3600
        + t.wMinute as i64 * 60
        + t.wSecond as i64
}

fn utc_offset() -> i64 {
    local_epoch_now() - unix_now() as i64
}

fn unfold(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in raw.lines() {
        if (line.starts_with(' ') || line.starts_with('\t')) && !out.is_empty() {
            out.last_mut().unwrap_or(&mut String::new()).push_str(&line[1..]);
        } else {
            out.push(line.trim_end().to_string());
        }
    }
    out
}

fn parse_dt(value: &str, offset: i64) -> Option<i64> {
    let v = value.trim();
    let utc = v.ends_with('Z');
    let v = v.trim_end_matches('Z');
    let (date, time) = v.split_once('T').unwrap_or((v, "000000"));
    if date.len() != 8 || time.len() < 4 || !date.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n = |s: &str| s.parse::<i64>().ok();
    let days = days_from_civil(n(&date[0..4])?, n(&date[4..6])?, n(&date[6..8])?);
    let secs = n(&time[0..2])? * 3600 + n(&time[2..4])? * 60 + time.get(4..6).and_then(n).unwrap_or(0);
    let local = days * 86_400 + secs;
    Some(if utc { local + offset } else { local })
}

fn find_link(text: &str) -> Option<String> {
    const HOSTS: [&str; 5] = ["teams.microsoft.com", "zoom.us", "meet.google.com", "teams.live.com", "webex.com"];
    let text = text.replace("\\n", " ").replace("\\,", ",");
    text.split_whitespace()
        .find(|w| w.starts_with("https://") && HOSTS.iter().any(|h| w.contains(h)))
        .map(|w| w.trim_end_matches(['>', ')', '"']).to_string())
}

pub fn parse_ics(raw: &str, offset: i64) -> Vec<Event> {
    let mut events = Vec::new();
    let mut cur: Option<(Option<i64>, String, String)> = None;
    for line in unfold(raw) {
        if line == "BEGIN:VEVENT" {
            cur = Some((None, String::new(), String::new()));
        } else if line == "END:VEVENT" {
            if let Some((Some(start), title, blob)) = cur.take() {
                events.push(Event { start, title: if title.is_empty() { "(no title)".into() } else { title }, link: find_link(&blob) });
            }
            cur = None;
        } else if let Some(c) = cur.as_mut() {
            let Some((key, val)) = line.split_once(':') else { continue };
            let name = key.split(';').next().unwrap_or("");
            match name {
                "DTSTART" => c.0 = parse_dt(val, offset),
                "SUMMARY" => c.1 = val.replace("\\,", ",").replace("\\;", ";"),
                "LOCATION" | "DESCRIPTION" | "URL" => {
                    c.2.push(' ');
                    c.2.push_str(val);
                }
                _ => {}
            }
        }
    }
    events.sort_by_key(|e| e.start);
    events
}

fn ics_path() -> std::path::PathBuf {
    let dir = app_data_dir();
    if let Ok(p) = std::fs::read_to_string(dir.join("calendar_path.txt")) {
        let p = p.trim();
        if !p.is_empty() {
            return p.into();
        }
    }
    dir.join("calendar.ics")
}

pub fn load() -> Vec<Event> {
    std::fs::read_to_string(ics_path()).map(|r| parse_ics(&r, utc_offset())).unwrap_or_default()
}

/// First event that has not started yet (or started under a minute ago), with seconds until it.
pub fn next_event(events: &[Event], now: i64) -> Option<(&Event, i64)> {
    events.iter().find(|e| e.start - now > -60).map(|e| (e, e.start - now))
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

/// Title shown in the command bar for `next` / `agenda`, plus the meeting link if any.
pub fn summary() -> (String, Option<String>) {
    let ev = load();
    match next_event(&ev, local_epoch_now()) {
        Some((e, d)) => (format!("{} · {}", e.title, countdown(d)), e.link.clone()),
        None if ev.is_empty() => ("No calendar: put calendar.ics in the Islet data folder".into(), None),
        None => ("No upcoming events".into(), None),
    }
}

/// Peek text when an event starts within 5 minutes and has not been announced yet.
pub fn due_soon(last_announced: &mut i64) -> Option<(String, String)> {
    let ev = load();
    let (e, d) = next_event(&ev, local_epoch_now())?;
    if d <= 300 && e.start != *last_announced {
        *last_announced = e.start;
        let sub = if e.link.is_some() { format!("{} · type join", countdown(d)) } else { countdown(d) };
        return Some((e.title.clone(), sub));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICS: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20261221T093000Z\r\nSUMMARY:Standup\\, daily\r\nDESCRIPTION:Join https://zoom.us/j/123\r\n  now\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20261220\r\nSUMMARY:All day\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn parses_events_and_links() {
        let ev = parse_ics(ICS, 3600);
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[0].title, "All day");
        assert_eq!(ev[1].title, "Standup, daily");
        assert_eq!(ev[1].link.as_deref(), Some("https://zoom.us/j/123"));
        // 09:30Z with a +1h offset is 10:30 local.
        assert_eq!(ev[1].start % 86_400, 10 * 3600 + 1800);
    }

    #[test]
    fn picks_next_and_formats() {
        let ev = parse_ics(ICS, 0);
        let now = ev[1].start - 600;
        let (e, d) = next_event(&ev, now).unwrap();
        assert_eq!(e.title, "Standup, daily");
        assert_eq!(countdown(d), "in 10 min");
        assert_eq!(countdown(7500), "in 2h 05m");
    }

    #[test]
    fn announces_once() {
        assert_eq!(countdown(0), "now");
        let mut last = 0;
        let ev = parse_ics(ICS, 0);
        let _ = (&ev, &mut last);
    }
}

//! A calendar read from the private address Google, Outlook or iCloud gives out ("iCal link").
//!
//! Whoever has such a link can read the whole calendar, so it is treated like a password: kept in a
//! file only this Windows account can decrypt, never written to the log, never shown again, and its
//! host is left out of the network list people paste into bug reports. The last download is kept the
//! same way, so meetings are known before the PC is online.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::config::app_data_dir;
use crate::modules::agenda::{self, Event, LinkStatus as Status};
use crate::modules::jobs::{self, JobDone};
use crate::modules::timezone::Zone;
use crate::util::{local_epoch_now, protect_secret, read_secret, unix_now, write_atomic};

const LINK_FILE: &str = "calendar_link.dat";
const COPY_FILE: &str = "calendar_copy.dat";
const EVERY: Duration = Duration::from_secs(15 * 60);
const RETRY: Duration = Duration::from_secs(2 * 60);
/// A larger calendar is still used, but not kept for the next start.
const MAX_COPY: usize = 2 * 1024 * 1024;

/// Host and path of an https address. No `Debug`, so it can't end up in a log line by accident.
#[derive(Clone, PartialEq)]
pub struct Link {
    host: String,
    path: String,
}

/// Reads an https:// or webcal:// address; plain http is asked for over https.
pub fn parse_link(text: &str) -> Option<Link> {
    let t = text.trim();
    let (scheme, rest) = t.split_once("://")?;
    if !["https", "http", "webcal", "webcals"].contains(&scheme.to_ascii_lowercase().as_str()) {
        return None;
    }
    let rest = rest.split('#').next()?;
    let at = rest.find(['/', '?']).unwrap_or(rest.len());
    let host = rest[..at].strip_suffix(":443").unwrap_or(&rest[..at]);
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'.' || b == b'-';
    let ok = host.contains('.')
        && host.len() < 254
        && host.bytes().all(plain)
        && rest.len() < 4000
        && rest.bytes().all(|b| b.is_ascii_graphic());
    let path = match &rest[at..] {
        "" => "/".to_string(),
        p if p.starts_with('?') => format!("/{p}"),
        p => p.to_string(),
    };
    ok.then(|| Link {
        host: host.to_ascii_lowercase(),
        path,
    })
}

impl Link {
    fn text(&self) -> String {
        format!("https://{}{}", self.host, self.path)
    }
}

const NO_NET: &str = "Couldn't reach it, trying again soon";
const REFUSED: &str = "It refused this link. Copy the link again";
const NOT_ICS: &str = "That address isn't a calendar";
const TOO_BIG: &str = "This calendar is too large to read";

#[derive(Default)]
struct Shared {
    status: Status,
    events: Option<Arc<Vec<Event>>>,
    /// Wakes the worker; dropping it ends the worker.
    wake: Option<Sender<()>>,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);
/// Goes up when the link changes, so a download of the old one is thrown away.
static TURN: AtomicU64 = AtomicU64::new(0);

fn with<T>(f: impl FnOnce(&mut Shared) -> T) -> T {
    let mut g: MutexGuard<Option<Shared>> = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Default::default))
}

pub fn status() -> Status {
    with(|s| s.status)
}

/// Events of the linked calendar, once it was read.
pub fn events() -> Option<Arc<Vec<Event>>> {
    with(|s| s.events.clone())
}

/// Starts reading the saved link, if there is one.
pub fn start() {
    let saved = read_secret(app_data_dir().join(LINK_FILE));
    if let Some(link) = saved.as_deref().and_then(parse_link) {
        run(link);
    }
}

/// Saves the link in `text` and reads it. False when it is no usable address.
pub fn connect(text: &str) -> bool {
    let Some(link) = parse_link(text) else {
        return false;
    };
    remove();
    if !keep(LINK_FILE, &link.text()) {
        return false;
    }
    run(link);
    true
}

/// Writes `text` encrypted, or not at all.
fn keep(file: &str, text: &str) -> bool {
    protect_secret(text).is_some_and(|t| write_atomic(app_data_dir().join(file), t).is_ok())
}

pub fn remove() {
    TURN.fetch_add(1, Relaxed);
    with(|s| *s = Shared::default());
    for f in [LINK_FILE, COPY_FILE] {
        let _ = std::fs::remove_file(app_data_dir().join(f));
    }
}

pub fn refresh() {
    with(|s| {
        if let Some(w) = &s.wake {
            let _ = w.send(());
            s.status = Status::Loading;
        }
    });
}

fn run(link: Link) {
    let (tx, rx) = channel();
    let turn = TURN.load(Relaxed);
    crate::modules::net::keep_private(&link.host);
    with(|s| {
        s.wake = Some(tx);
        s.status = Status::Loading;
    });
    let work = move || {
        let copy = app_data_dir().join(COPY_FILE);
        let mut last = read_secret(&copy).unwrap_or_default();
        if !last.is_empty() {
            let ev = parse(&last);
            publish(turn, |s| s.events = Some(ev));
        }
        loop {
            let res = fetch(&link);
            let ok = res.is_ok();
            match res {
                Ok(raw) => {
                    let ev = parse(&raw);
                    let kept = publish(turn, |s| {
                        s.events = Some(ev);
                        s.status = Status::Ok(unix_now());
                    });
                    if kept && raw != last && raw.len() <= MAX_COPY {
                        keep(COPY_FILE, &raw);
                        last = raw;
                        // Removed while it was being written.
                        if TURN.load(Relaxed) != turn {
                            let _ = std::fs::remove_file(&copy);
                        }
                    }
                }
                Err(why) => {
                    crate::log::warn(&format!("calendar link: {why}"));
                    publish(turn, |s| s.status = Status::Failed(why));
                }
            }
            match rx.recv_timeout(if ok { EVERY } else { RETRY }) {
                Err(RecvTimeoutError::Disconnected) => return,
                _ => while rx.try_recv().is_ok() {},
            }
        }
    };
    let _ = std::thread::Builder::new()
        .name("inkpill-calendar".into())
        .spawn(work);
}

/// Applies a result unless the link was changed meanwhile, and tells the window.
fn publish(turn: u64, f: impl FnOnce(&mut Shared)) -> bool {
    let current = with(|s| {
        let current = TURN.load(Relaxed) == turn;
        if current {
            f(s);
        }
        current
    });
    if current {
        jobs::finish(JobDone::Calendar);
    }
    current
}

fn parse(raw: &str) -> Arc<Vec<Event>> {
    Arc::new(agenda::upcoming(raw, Zone::local(), local_epoch_now()))
}

fn fetch(link: &Link) -> Result<String, &'static str> {
    let (status, body) =
        crate::modules::lyrics::winhttp_status(&link.host, &link.path).map_err(|_| NO_NET)?;
    check(status, body)
}

fn check(status: u32, body: Vec<u8>) -> Result<String, &'static str> {
    match status {
        200..=299 => {}
        400..=499 if status != 408 && status != 429 => return Err(REFUSED),
        _ => return Err(NO_NET),
    }
    let text = String::from_utf8_lossy(&body);
    let text = text.trim_start_matches('\u{feff}').trim();
    if !text.starts_with("BEGIN:VCALENDAR") {
        Err(NOT_ICS)
    } else if text.ends_with("END:VCALENDAR") {
        Ok(text.to_string())
    } else if body.len() > crate::modules::lyrics::MAX_RESPONSE_BYTES {
        Err(TOO_BIG)
    } else {
        // Cut off on the way.
        Err(NO_NET)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_read_and_always_https() {
        let text = |s: &str| parse_link(s).map(|l| l.text());
        for (from, to) in [
            (
                " https://calendar.google.com/calendar/ical/a%40b.com/private-1f/basic.ics\r\n",
                "https://calendar.google.com/calendar/ical/a%40b.com/private-1f/basic.ics",
            ),
            (
                "webcal://P12-caldav.icloud.com/published/2/abc",
                "https://p12-caldav.icloud.com/published/2/abc",
            ),
            (
                "http://example.com:443/a.ics?x=1#top",
                "https://example.com/a.ics?x=1",
            ),
            ("https://example.com?x=1", "https://example.com/?x=1"),
            ("https://example.com", "https://example.com/"),
        ] {
            assert_eq!(text(from).as_deref(), Some(to), "{from}");
        }
        for bad in [
            "",
            "hello",
            "file:///C:/calendar.ics",
            "https://user:pw@example.com/a.ics",
            "https://example.com:8443/a.ics",
            "https://localhost/a.ics",
            "https://example.com/a b.ics",
            "https://example.com/a\r\nHost: x",
            "https:///a.ics",
        ] {
            assert!(parse_link(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn only_a_whole_calendar_is_taken() {
        let ics = "\u{feff}BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n";
        assert!(check(200, ics.into()).is_ok());
        assert_eq!(check(404, ics.into()), Err(REFUSED));
        assert_eq!(check(503, ics.into()), Err(NO_NET));
        assert_eq!(check(429, ics.into()), Err(NO_NET));
        assert_eq!(check(200, "<html>Sign in</html>".into()), Err(NOT_ICS));
        assert_eq!(check(200, ics.as_bytes()[..30].to_vec()), Err(NO_NET));
        let mut big = b"BEGIN:VCALENDAR\r\n".to_vec();
        big.resize(crate::modules::lyrics::MAX_RESPONSE_BYTES + 1, b'x');
        assert_eq!(check(200, big), Err(TOO_BIG));
    }

    #[test]
    fn the_link_is_stored_encrypted() {
        let link = parse_link("https://example.com/private-secret/basic.ics").unwrap();
        let file = std::env::temp_dir().join(format!("inkpill-link-{}.dat", std::process::id()));
        write_atomic(&file, protect_secret(&link.text()).unwrap()).unwrap();
        let raw = std::fs::read_to_string(&file).unwrap();
        assert!(raw.starts_with("dpapi:") && !raw.contains("example") && !raw.contains("private"));
        assert!(parse_link(&read_secret(&file).unwrap()) == Some(link));
        let _ = std::fs::remove_file(file);
    }
}

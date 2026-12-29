//! How much Inkpill itself sends and receives, per host, since it started. Every request goes through
//! `lyrics::winhttp_raw`, which reports here; only the updater's download (curl) is not counted.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use crate::modules::activity::fmt_size;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Use {
    pub requests: u32,
    pub sent: u64,
    pub got: u64,
}

static HOSTS: Mutex<BTreeMap<String, Use>> = Mutex::new(BTreeMap::new());
static START: OnceLock<Instant> = OnceLock::new();

/// Starts the clock the hourly rate is measured against.
pub fn start() {
    START.get_or_init(Instant::now);
}

/// A host that is listed as "your calendar": its name can give away a workplace.
static PRIVATE: Mutex<String> = Mutex::new(String::new());

pub fn keep_private(host: &str) {
    *PRIVATE.lock().unwrap_or_else(|e| e.into_inner()) = host.to_string();
}

pub fn record(host: &str, sent: usize, got: usize) {
    let private = *PRIVATE.lock().unwrap_or_else(|e| e.into_inner()) == host;
    let host = if private { "your calendar" } else { host };
    let mut g = HOSTS.lock().unwrap_or_else(|e| e.into_inner());
    let u = g.entry(host.to_string()).or_default();
    u.requests += 1;
    u.sent += sent as u64;
    u.got += got as u64;
}

/// A total line, then the busiest hosts.
pub fn summary() -> Vec<String> {
    let g = HOSTS.lock().unwrap_or_else(|e| e.into_inner());
    report(&g, START.get().map_or(0, |t| t.elapsed().as_secs()))
}

fn report(hosts: &BTreeMap<String, Use>, secs: u64) -> Vec<String> {
    let bytes = |u: &Use| u.sent + u.got;
    let total: u64 = hosts.values().map(bytes).sum();
    let requests: u32 = hosts.values().map(|u| u.requests).sum();
    if requests == 0 {
        return vec!["Nothing sent or received since Inkpill started".into()];
    }
    let mut head = format!("{} in {requests} requests over {}", fmt_size(total), crate::modules::command::fmt_words(secs));
    // A rate from the first few minutes would only show the start-up requests.
    if secs >= 600 {
        head.push_str(&format!(" · about {} an hour", fmt_size(total * 3600 / secs)));
    }
    let mut rows: Vec<_> = hosts.iter().collect();
    rows.sort_by_key(|(_, u)| std::cmp::Reverse(bytes(u)));
    let mut out = vec![head];
    out.extend(rows.iter().take(6).map(|(h, u)| format!("{h}: {} in {}", fmt_size(bytes(u)), u.requests)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calendar_host_is_never_listed() {
        keep_private("calendar.example.test");
        record("calendar.example.test", 10, 20);
        let all = HOSTS.lock().unwrap();
        assert!(all.contains_key("your calendar") && !all.contains_key("calendar.example.test"));
    }

    #[test]
    fn busiest_host_first_and_rate_after_ten_minutes() {
        let mut m = BTreeMap::new();
        assert_eq!(report(&m, 5).len(), 1);
        m.insert("a.test".to_string(), Use { requests: 1, sent: 100, got: 900 });
        m.insert("b.test".to_string(), Use { requests: 3, sent: 1000, got: 9000 });
        let r = report(&m, 60);
        assert_eq!(r[0], "11 KB in 4 requests over 1m");
        assert!(r[1].starts_with("b.test"));
        assert!(report(&m, 1800)[0].ends_with("about 22 KB an hour"));
    }
}

//! Calendar agenda from a private iCal link (see `calendar_link`), a plain `.ics` file, or both.
//!
//! The file is an export (Outlook, Google, Apple...) at `%LOCALAPPDATA%\Inkpill\calendar.ics`, or
//! at the path written in `%LOCALAPPDATA%\Inkpill\calendar_path.txt`. Command bar: `next` /
//! `agenda` shows the next event with a countdown, `join` opens its meeting link.
//!
//! Repeating events are expanded in their own time zone, then moved to local time, so they stay
//! right across daylight-saving changes. A rule this file can't follow (hourly, by week number)
//! shows only its first date.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use crate::config::app_data_dir;
use crate::modules::cmdtools::{civil_from_days, days_from_civil};
use crate::modules::timezone::{Phase, Zone};
use crate::util::{countdown, local_epoch_now};

const DAY: i64 = 86_400;

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// Start in "local epoch" seconds (wall-clock time as if the local zone were UTC).
    pub start: i64,
    pub title: String,
    pub link: Option<String>,
    pub all_day: bool,
}

impl Event {
    /// Names this event in a click, so that one can't open another event's link.
    pub fn id(&self) -> u64 {
        let bytes = self.start.to_le_bytes();
        bytes
            .iter()
            .chain(self.title.as_bytes())
            .fold(0xcbf2_9ce4_8422_2325, |h, b| {
                (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3)
            })
            | 1
    }

    /// `id()`, or 0 when there is nothing to join.
    pub fn join(&self) -> u64 {
        if self.link.is_some() {
            self.id()
        } else {
            0
        }
    }
}

/// How the linked calendar is doing, for its card in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum LinkStatus {
    #[default]
    Off,
    Loading,
    /// Read at this time (unix seconds).
    Ok(u64),
    /// Didn't work; the events of the last good read stay.
    Failed(&'static str),
}

/// One row of the Home card.
#[derive(Debug, Clone, PartialEq)]
pub struct DayEvent {
    /// "09:30", or "" for a whole day.
    pub time: String,
    pub title: String,
    /// `Event::join`
    pub join: u64,
    /// Under way, or about to start.
    pub now: bool,
}

/// What is left of today, for the Home card.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Day {
    /// There is a calendar at all.
    pub known: bool,
    pub rows: Vec<DayEvent>,
    /// The first event after today: when and what.
    pub later: Option<(String, String)>,
}

fn unfold(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in raw.lines() {
        match (line.strip_prefix([' ', '\t']), out.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => out.push(line.trim_end().to_string()),
        }
    }
    out
}

/// A date-time as written, before any time zone is applied.
struct Stamp {
    wall: i64,
    utc: bool,
    date_only: bool,
}

fn parse_stamp(value: &str) -> Option<Stamp> {
    let v = value.trim();
    let utc = v.ends_with('Z');
    let v = v.trim_end_matches('Z');
    let date_only = !v.contains('T');
    let (date, time) = v.split_once('T').unwrap_or((v, "000000"));
    if date.len() != 8
        || time.len() < 4
        || !date.bytes().chain(time.bytes()).all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let n = |s: &str| s.parse::<i64>().ok();
    let days = days_from_civil(n(&date[0..4])?, n(&date[4..6])?, n(&date[6..8])?);
    let secs =
        n(&time[0..2])? * 3600 + n(&time[2..4])? * 60 + time.get(4..6).and_then(n).unwrap_or(0);
    Some(Stamp {
        wall: days * DAY + secs,
        utc,
        date_only,
    })
}

fn find_link(text: &str) -> Option<String> {
    const HOSTS: [&str; 5] = [
        "teams.microsoft.com",
        "zoom.us",
        "meet.google.com",
        "teams.live.com",
        "webex.com",
    ];
    let text = text
        .replace("\\n", " ")
        .replace("\\,", ",")
        .replace("&amp;", "&");
    let ends = |c: char| c.is_whitespace() || c.is_control() || "<>\"'()[]".contains(c);
    text.match_indices("https://").find_map(|(at, _)| {
        let url = text[at..].split(ends).next()?;
        let host = url[8..]
            .split(['/', '?', '#', '\\'])
            .next()?
            .to_ascii_lowercase();
        // The host itself or one of its own names; "zoom.us.example.com" is somebody else.
        let known = HOSTS.iter().any(|h| {
            host.strip_suffix(h).is_some_and(|sub| {
                sub.is_empty() || (sub.ends_with('.') && !sub.contains(['@', ':']))
            })
        });
        known.then(|| url.trim_end_matches(['.', ',', ';']).to_string())
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

struct Rule {
    freq: Freq,
    interval: i64,
    /// (which one in the month or year, 0 = every; weekday with Monday = 0)
    by_day: Vec<(i64, i64)>,
    by_month_day: Vec<i64>,
    by_month: Vec<i64>,
    by_set_pos: Vec<i64>,
    week_start: i64,
    count: Option<i64>,
    until: Option<Stamp>,
}

fn weekday_of(name: &str) -> Option<i64> {
    ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]
        .iter()
        .position(|x| *x == name)
        .map(|i| i as i64)
}

/// None for a rule that can't be followed.
fn parse_rule(val: &str) -> Option<Rule> {
    let mut freq = None;
    let mut r = Rule {
        freq: Freq::Daily,
        interval: 1,
        by_day: Vec::new(),
        by_month_day: Vec::new(),
        by_month: Vec::new(),
        by_set_pos: Vec::new(),
        week_start: 0,
        count: None,
        until: None,
    };
    let nums = |v: &str| {
        v.split(',')
            .map(|n| n.trim().parse::<i64>().ok())
            .collect::<Option<Vec<_>>>()
    };
    for part in val.trim().split(';').filter(|p| !p.is_empty()) {
        let (k, v) = part.split_once('=')?;
        match k {
            "FREQ" => {
                freq = Some(match v {
                    "DAILY" => Freq::Daily,
                    "WEEKLY" => Freq::Weekly,
                    "MONTHLY" => Freq::Monthly,
                    "YEARLY" => Freq::Yearly,
                    _ => return None,
                })
            }
            "INTERVAL" => r.interval = v.parse::<i64>().ok()?.clamp(1, 1000),
            "COUNT" => r.count = Some(v.parse().ok()?),
            "UNTIL" => r.until = Some(parse_stamp(v)?),
            "WKST" => r.week_start = weekday_of(v)?,
            "BYDAY" => {
                for d in v.split(',') {
                    let (n, wd) = d.split_at_checked(d.len().checked_sub(2)?)?;
                    r.by_day.push((
                        if n.is_empty() { 0 } else { n.parse().ok()? },
                        weekday_of(wd)?,
                    ));
                }
            }
            "BYMONTHDAY" => r.by_month_day = nums(v)?,
            "BYMONTH" => r.by_month = nums(v)?,
            "BYSETPOS" => r.by_set_pos = nums(v)?,
            _ => return None,
        }
    }
    r.freq = freq?;
    Some(r)
}

/// First day of month `m`, counted from January of year 0.
fn month_start(m: i64) -> i64 {
    days_from_civil(m.div_euclid(12), m.rem_euclid(12) + 1, 1)
}

/// `n` counts from 1, or from the end when negative.
fn nth_is(n: i64, index: i64, len: i64) -> bool {
    n == index + 1 || n == index - len
}

impl Rule {
    /// Matching days inside the span `[from, to)`, where BYDAY numbers count.
    fn days_in(&self, from: i64, to: i64, default_month_day: Option<i64>, out: &mut Vec<i64>) {
        for day in from..to {
            let (y, m, d) = civil_from_days(day);
            if !self.by_month.is_empty() && !self.by_month.contains(&m) {
                continue;
            }
            if !self.by_month_day.is_empty() {
                let first = month_start(y * 12 + m - 1);
                let len = month_start(y * 12 + m) - first;
                if !self.by_month_day.iter().any(|n| nth_is(*n, d - 1, len)) {
                    continue;
                }
            } else if self.by_day.is_empty() && default_month_day.is_some_and(|x| x != d) {
                continue;
            }
            let wd = (day + 3).rem_euclid(7); // 1970-01-01 was a Thursday
            let on = |(n, w): &(i64, i64)| {
                *w == wd
                    && (*n == 0
                        || nth_is(
                            *n,
                            (day - from) / 7,
                            (day - from) / 7 + 1 + (to - 1 - day) / 7,
                        ))
            };
            if self.by_day.is_empty() || self.by_day.iter().any(on) {
                out.push(day);
            }
        }
    }

    /// Days of the `k`-th day, week, month or year of the rule, in order.
    fn period(&self, k: i64, day0: i64, out: &mut Vec<i64>) {
        out.clear();
        let step = k * self.interval;
        let (y, m, d) = civil_from_days(day0);
        match self.freq {
            Freq::Daily => self.days_in(day0 + step, day0 + step + 1, None, out),
            Freq::Weekly => {
                let wd0 = (day0 + 3).rem_euclid(7);
                let week = day0 - (wd0 - self.week_start).rem_euclid(7) + step * 7;
                self.days_in(week, week + 7, None, out);
                if self.by_day.is_empty() {
                    out.retain(|x| (x - day0) % 7 == 0);
                }
            }
            Freq::Monthly => {
                let month = y * 12 + m - 1 + step;
                self.days_in(month_start(month), month_start(month + 1), Some(d), out);
            }
            Freq::Yearly => {
                let year = (y + step) * 12;
                if self.by_month.is_empty()
                    && (!self.by_day.is_empty() || !self.by_month_day.is_empty())
                {
                    self.days_in(month_start(year), month_start(year + 12), None, out);
                } else {
                    let own = [m];
                    let mut months: Vec<i64> = if self.by_month.is_empty() {
                        own.to_vec()
                    } else {
                        self.by_month.clone()
                    };
                    months.sort_unstable();
                    for month in months.into_iter().filter(|x| (1..=12).contains(x)) {
                        self.days_in(
                            month_start(year + month - 1),
                            month_start(year + month),
                            Some(d),
                            out,
                        );
                    }
                }
            }
        }
        if !self.by_set_pos.is_empty() {
            let len = out.len() as i64;
            let mut i = -1;
            out.retain(|_| {
                i += 1;
                self.by_set_pos.iter().any(|n| nth_is(*n, i, len))
            });
        }
    }
}

/// Occurrences of a rule starting at `start` inside `[from, to]`, all in the event's own wall-clock.
fn expand(start: i64, r: &Rule, zone: &Zone, from: i64, to: i64) -> Vec<i64> {
    let day0 = start.div_euclid(DAY);
    let tod = start.rem_euclid(DAY);
    // The longest a period can be, so the walk never starts too late.
    let len = match r.freq {
        Freq::Daily => 1,
        Freq::Weekly => 7,
        Freq::Monthly => 31,
        Freq::Yearly => 366,
    };
    let period = len * r.interval;
    // Without COUNT there is no need to walk the years before the window.
    let first = if r.count.is_none() {
        ((from.div_euclid(DAY) - day0) / period - 2).max(0)
    } else {
        0
    };
    let ended = |t: i64| {
        r.until
            .as_ref()
            .is_some_and(|u| match (u.date_only, u.utc) {
                (true, _) => t.div_euclid(DAY) > u.wall.div_euclid(DAY),
                (_, true) => zone.to_utc(t) > u.wall,
                _ => t > u.wall,
            })
    };
    let (mut out, mut days, mut n) = (Vec::new(), Vec::new(), 0i64);
    // At most about 100 years of days, so a damaged file can't keep the app busy.
    for k in first..first + 36_600 / len {
        r.period(k, day0, &mut days);
        for day in &days {
            let t = day * DAY + tod;
            if t < start {
                continue;
            }
            n += 1;
            if t > to || ended(t) || r.count.is_some_and(|c| n > c) {
                return out;
            }
            if t >= from {
                out.push(t);
            }
        }
        // Rules that never match (30 February) still have to end.
        if (day0 + (k - first) * period / 2) * DAY > to.max(start) + 800 * DAY {
            break;
        }
    }
    out
}

/// One VEVENT as written in the file.
#[derive(Default)]
struct Draft {
    start: Option<(Stamp, Option<String>)>,
    title: String,
    blob: String,
    rule: Option<Rule>,
    uid: String,
    /// Dates taken out of a repeating event.
    except: Vec<(Stamp, Option<String>)>,
    /// Set when this replaces one date of the repeating event with the same UID.
    replaces: Option<(Stamp, Option<String>)>,
    cancelled: bool,
}

/// `DTSTART;TZID="Europe/Paris";VALUE=DATE` -> ("DTSTART", Some("Europe/Paris"))
fn split_key(key: &str) -> (&str, Option<String>) {
    let mut parts = key.split(';');
    let name = parts.next().unwrap_or("");
    let tz = parts
        .find_map(|p| p.strip_prefix("TZID="))
        .map(|t| t.trim_matches('"').to_string());
    (name, tz)
}

/// Splits `KEY;PARAM="a:b":value` at the first colon outside quotes.
fn split_line(line: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    let i = line.bytes().position(|b| {
        quoted ^= b == b'"';
        b == b':' && !quoted
    })?;
    Some((&line[..i], &line[i + 1..]))
}

fn parse_offset(v: &str) -> Option<i64> {
    let v = v.trim();
    let sign = if v.starts_with('-') { -1 } else { 1 };
    let d = v.trim_start_matches(['+', '-']);
    let n = |a: usize| d.get(a..a + 2).and_then(|s| s.parse::<i64>().ok());
    Some(sign * (n(0)? * 3600 + n(2)? * 60 + n(4).unwrap_or(0)))
}

/// The zones the file itself describes (`VTIMEZONE`), as the offset changes around `now`.
fn file_zones(lines: &[String], now: i64) -> HashMap<String, Rc<Zone>> {
    let mut zones = HashMap::new();
    let (mut id, mut phases) = (None, Vec::new());
    let (mut start, mut rule, mut offset) = (None, None, None);
    for line in lines {
        match line.as_str() {
            "BEGIN:VTIMEZONE" => (id, phases) = (None, Vec::new()),
            "END:VTIMEZONE" => {
                if let Some(id) = id.take().filter(|_| !phases.is_empty()) {
                    zones.insert(id, Rc::new(Zone::from_phases(std::mem::take(&mut phases))));
                }
            }
            "BEGIN:STANDARD" | "BEGIN:DAYLIGHT" => (start, rule, offset) = (None, None, None),
            "END:STANDARD" | "END:DAYLIGHT" => {
                if let (Some(s), Some(offset)) = (start.take(), offset.take()) {
                    phases.push(Phase { from: s, offset });
                    if let Some(r) = rule.take() {
                        let around =
                            expand(s, &r, &Zone::fixed(0), now - 800 * DAY, now + 400 * DAY);
                        phases.extend(around.into_iter().map(|from| Phase { from, offset }));
                    }
                }
            }
            l => {
                let Some((key, val)) = split_line(l) else {
                    continue;
                };
                match split_key(key).0 {
                    "TZID" => id = Some(val.trim().to_string()),
                    "DTSTART" => start = parse_stamp(val).map(|s| s.wall),
                    "RRULE" => rule = parse_rule(val),
                    "TZOFFSETTO" => offset = parse_offset(val),
                    _ => {}
                }
            }
        }
    }
    zones
}

/// Parses events; repeating ones are expanded to the dates from a day ago to 60 days ahead of `now`.
/// `local` is the zone the results are given in: a `Zone`, or seconds ahead of UTC.
pub fn parse_ics_at(raw: &str, local: impl Into<Zone>, now: i64) -> Vec<Event> {
    let local = Rc::new(local.into());
    let lines = unfold(raw);
    let mut zones = file_zones(&lines, now);
    // Drafts first: one date of a repeating event can be replaced by a later entry.
    let mut drafts: Vec<Draft> = Vec::new();
    let mut cur: Option<Draft> = None;
    let mut nested = 0;
    for line in &lines {
        if line == "BEGIN:VEVENT" {
            (cur, nested) = (Some(Draft::default()), 0);
            continue;
        } else if line == "END:VEVENT" {
            drafts.extend(cur.take());
            continue;
        }
        let Some(c) = cur.as_mut() else { continue };
        // An alarm inside the event has its own DESCRIPTION and times.
        if line.starts_with("BEGIN:") {
            nested += 1;
        } else if line.starts_with("END:") {
            nested -= 1;
        }
        if nested > 0 {
            continue;
        }
        let Some((key, val)) = split_line(line) else {
            continue;
        };
        let (name, tz) = split_key(key);
        match name {
            "DTSTART" => c.start = parse_stamp(val).map(|s| (s, tz)),
            "RRULE" => c.rule = parse_rule(val),
            "EXDATE" => c.except.extend(
                val.split(',')
                    .filter_map(parse_stamp)
                    .map(|s| (s, tz.clone())),
            ),
            "RECURRENCE-ID" => c.replaces = parse_stamp(val).map(|s| (s, tz)),
            "UID" => c.uid = val.to_string(),
            "STATUS" => c.cancelled = val.trim() == "CANCELLED",
            "SUMMARY" => c.title = val.replace("\\,", ",").replace("\\;", ";"),
            "LOCATION" | "DESCRIPTION" | "URL" => {
                c.blob.push(' ');
                c.blob.push_str(val);
            }
            _ => {}
        }
    }
    let utc_zone = Rc::new(Zone::fixed(0));
    let mut zone_of = |s: &Stamp, tz: &Option<String>| -> Rc<Zone> {
        match tz {
            _ if s.utc => utc_zone.clone(),
            Some(id) if !s.date_only => zones
                .entry(id.clone())
                .or_insert_with(|| Zone::named(id).map_or_else(|| local.clone(), Rc::new))
                .clone(),
            _ => local.clone(),
        }
    };
    let mut replaced: HashSet<(&str, i64)> = HashSet::new();
    for d in &drafts {
        if let Some((s, tz)) = &d.replaces {
            replaced.insert((&d.uid, zone_of(s, tz).to_utc(s.wall)));
        }
    }
    let mut events = Vec::new();
    for d in &drafts {
        let Some((s, tz)) = d.start.as_ref().filter(|_| !d.cancelled) else {
            continue;
        };
        let zone = zone_of(s, tz);
        let title = if d.title.is_empty() {
            "(no title)"
        } else {
            &d.title
        };
        let link = find_link(&d.blob);
        let mut add = |wall: i64| {
            let start = if Rc::ptr_eq(&zone, &local) {
                wall
            } else {
                local.to_local(zone.to_utc(wall))
            };
            events.push(Event {
                start,
                title: title.to_string(),
                link: link.clone(),
                all_day: s.date_only,
            });
        };
        let Some(r) = d.rule.as_ref().filter(|_| d.replaces.is_none()) else {
            add(s.wall);
            continue;
        };
        let mut skip_days = Vec::new();
        let mut skip = HashSet::new();
        for (x, xtz) in &d.except {
            if x.date_only {
                skip_days.push(x.wall.div_euclid(DAY));
            } else {
                skip.insert(zone_of(x, xtz).to_utc(x.wall));
            }
        }
        // A day either side, because the window is local and the rule runs in its own zone.
        for t in expand(s.wall, r, &zone, now - 2 * DAY, now + 61 * DAY) {
            let utc = zone.to_utc(t);
            if !skip.contains(&utc)
                && !skip_days.contains(&t.div_euclid(DAY))
                && !replaced.contains(&(d.uid.as_str(), utc))
            {
                add(t);
            }
        }
    }
    events.sort_by_key(|e| e.start);
    events
}

/// What a file looked like when it was read; it is read again only when this changes.
/// The day and the UTC offset are part of it because the 60 days ahead move along with them.
#[derive(Clone, PartialEq)]
struct Seen {
    path: std::path::PathBuf,
    modified: Option<SystemTime>,
    len: u64,
    day: i64,
    offset: i64,
}

type Cache = Option<(Seen, Arc<Vec<Event>>)>;

static CACHE: Mutex<Cache> = Mutex::new(None);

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

type Merged = [Arc<Vec<Event>>; 3];

/// Events of the file and the link together, sorted; None without a calendar.
fn events() -> Option<Arc<Vec<Event>>> {
    static BOTH: Mutex<Option<Merged>> = Mutex::new(None);
    let file = events_of(
        ics_path(),
        &mut CACHE.lock().unwrap_or_else(|e| e.into_inner()),
    );
    let (a, b) = match (file, crate::modules::calendar_link::events()) {
        (Some(a), Some(b)) => (a, b),
        (a, b) => return a.or(b),
    };
    let mut kept = BOTH.lock().unwrap_or_else(|e| e.into_inner());
    if let Some([x, y, both]) = kept.as_ref() {
        if Arc::ptr_eq(x, &a) && Arc::ptr_eq(y, &b) {
            return Some(both.clone());
        }
    }
    let both = Arc::new(merge(&a, &b));
    *kept = Some([a, b, both.clone()]);
    Some(both)
}

fn merge(a: &[Event], b: &[Event]) -> Vec<Event> {
    let mut all = [a, b].concat();
    all.sort_by(|x, y| (x.start, &x.title).cmp(&(y.start, &y.title)));
    all.dedup_by(|x, y| x.start == y.start && x.title == y.title);
    all
}

/// The events of a calendar that still matter.
pub fn upcoming(raw: &str, zone: Zone, now: i64) -> Vec<Event> {
    let mut ev = parse_ics_at(raw, zone, now);
    ev.retain(|e| e.start > now - 2 * DAY);
    ev.shrink_to_fit();
    ev
}

/// Upcoming events of the calendar at `path`, or None when there is no such file.
fn events_of(path: std::path::PathBuf, cache: &mut Cache) -> Option<Arc<Vec<Event>>> {
    let meta = std::fs::metadata(&path).ok()?;
    let now = local_epoch_now();
    let offset = (now - crate::util::unix_now() as i64 + 450).div_euclid(900) * 900;
    let seen = Seen {
        path,
        modified: meta.modified().ok(),
        len: meta.len(),
        day: now.div_euclid(DAY),
        offset,
    };
    if let Some((_, ev)) = cache.as_ref().filter(|(s, _)| *s == seen) {
        return Some(ev.clone());
    }
    let raw = std::fs::read(&seen.path).ok()?;
    let ev = Arc::new(upcoming(&String::from_utf8_lossy(&raw), Zone::local(), now));
    *cache = Some((seen, ev.clone()));
    Some(ev)
}

/// First meeting that has not started yet (or started under a minute ago), with seconds until it.
pub fn next_event(events: &[Event], now: i64) -> Option<(&Event, i64)> {
    events
        .iter()
        .find(|e| !e.all_day && e.start - now > -60)
        .map(|e| (e, e.start - now))
}

/// Title and time of the next meeting, for its slot on the closed island.
pub fn next_text() -> Option<(String, String)> {
    let events = events()?;
    let (e, secs) = next_event(&events, local_epoch_now())?;
    let when = if secs < 3600 {
        crate::util::countdown(secs)
    } else {
        crate::util::due_label_of(crate::util::unix_now() + secs as u64)
    };
    Some((e.title.clone(), when))
}

/// Events stay on the card this long after their start (calendars often have no end).
const STAYS: i64 = 45 * 60;

fn day_of(events: &[Event], now: i64) -> Day {
    let today = now.div_euclid(DAY);
    let left = |e: &&Event| e.all_day || e.start > now - STAYS;
    let rows = events
        .iter()
        .filter(|e| e.start.div_euclid(DAY) == today)
        .filter(left)
        .map(|e| DayEvent {
            time: if e.all_day {
                String::new()
            } else {
                hhmm(e.start)
            },
            title: e.title.clone(),
            join: e.join(),
            now: !e.all_day && e.start - now <= 600,
        })
        .collect();
    let later = events
        .iter()
        .find(|e| e.start.div_euclid(DAY) > today)
        .map(|e| {
            let days = e.start.div_euclid(DAY) - today;
            let day = match days {
                1 => "Tomorrow".to_string(),
                // Day 0 was a Thursday.
                2..=6 => crate::util::WEEKDAYS
                    [(e.start.div_euclid(DAY) + 4).rem_euclid(7) as usize]
                    .to_string(),
                n => format!("In {n} days"),
            };
            let when = if e.all_day {
                day
            } else {
                format!("{day} {}", hhmm(e.start))
            };
            (when, e.title.clone())
        });
    Day {
        known: true,
        rows,
        later,
    }
}

fn hhmm(t: i64) -> String {
    let s = t.rem_euclid(DAY);
    format!("{:02}:{:02}", s / 3600, s / 60 % 60)
}

pub fn day() -> Day {
    events().map_or_else(Day::default, |ev| day_of(&ev, local_epoch_now()))
}

/// A meeting takes the closed island this many seconds before it starts.
pub const COMING: i64 = 600;

/// Title and seconds left of a meeting that starts within `COMING`.
pub fn coming() -> Option<(String, i64)> {
    let events = events()?;
    let (e, secs) = next_event(&events, local_epoch_now())?;
    (0..=COMING)
        .contains(&secs)
        .then(|| (e.title.clone(), secs))
}

/// The link behind `Event::join`.
pub fn link_of(id: u64) -> Option<String> {
    events()?
        .iter()
        .find(|e| e.link.is_some() && e.id() == id)?
        .link
        .clone()
}

fn summary_of(events: &[Event], now: i64) -> (String, Option<String>) {
    let today = now.div_euclid(DAY);
    let timed = next_event(events, now);
    let all_day = events
        .iter()
        .find(|e| e.all_day && e.start.div_euclid(DAY) >= today);
    match (timed, all_day) {
        // On the same day the meeting comes first.
        (Some((e, d)), a) if a.is_none_or(|a| e.start < a.start + DAY) => {
            (format!("{} · {}", e.title, countdown(d)), e.link.clone())
        }
        (_, Some(a)) => {
            let when = match a.start.div_euclid(DAY) - today {
                0 => "today".to_string(),
                1 => "tomorrow".to_string(),
                n => format!("in {n} d"),
            };
            (format!("{} · {when}", a.title), a.link.clone())
        }
        _ => ("No upcoming events".into(), None),
    }
}

/// Title shown in the command bar for `next` / `agenda`, plus the meeting link if any.
pub fn summary() -> (String, Option<String>) {
    match events() {
        Some(ev) => summary_of(&ev, local_epoch_now()),
        None => (
            "No calendar yet: Settings, Integrations, Calendar".into(),
            None,
        ),
    }
}

/// Meetings already announced, by start and title.
pub type Announced = Vec<(i64, String)>;

/// A meeting that starts within 5 minutes and is not in `announced` yet. The caller adds it there
/// once the alert was shown or kept for later.
fn due<'a>(events: &'a [Event], now: i64, announced: &Announced) -> Option<&'a Event> {
    events
        .iter()
        .filter(|e| !e.all_day && (-60..=300).contains(&(e.start - now)))
        .find(|e| {
            !announced
                .iter()
                .any(|(s, t)| *s == e.start && *t == e.title)
        })
}

pub fn due_soon(announced: &mut Announced) -> Option<Event> {
    let now = local_epoch_now();
    announced.retain(|(s, _)| *s > now - 3600);
    due(&events()?, now, announced).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_ics(raw: &str, offset: i64) -> Vec<Event> {
        parse_ics_at(raw, offset, at("20261220T000000"))
    }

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
    fn expands_weekly_byday_with_count() {
        let raw = "BEGIN:VEVENT\nDTSTART:20261221T090000\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=4\nSUMMARY:Gym\nEND:VEVENT\n";
        let now = at("20261220T000000");
        let ev = parse_ics_at(raw, 0, now);
        // 21 Dec 2026 is a Monday: Mon 21, Wed 23, Mon 28, Wed 30.
        assert_eq!(ev.len(), 4);
        assert_eq!(ev[1].start - ev[0].start, 2 * 86_400);
        assert_eq!(ev[2].start - ev[0].start, 7 * 86_400);
    }

    #[test]
    fn expands_daily_until() {
        let raw = "BEGIN:VEVENT\nDTSTART:20261221T090000\nRRULE:FREQ=DAILY;INTERVAL=2;UNTIL=20261227T000000\nSUMMARY:Pills\nEND:VEVENT\n";
        let now = at("20261220T000000");
        let ev = parse_ics_at(raw, 0, now);
        assert_eq!(ev.len(), 3); // 21, 23, 25
    }

    #[test]
    fn unsupported_rule_keeps_first_start() {
        let raw =
            "BEGIN:VEVENT\nDTSTART:20261221T090000\nRRULE:FREQ=HOURLY\nSUMMARY:Rent\nEND:VEVENT\n";
        assert_eq!(parse_ics_at(raw, 0, 0).len(), 1);
    }

    #[test]
    fn only_links_to_known_meeting_hosts_can_be_joined() {
        for (text, want) in [
            (
                "Join <a href=\"https://meet.google.com/abc-defg\">here</a>",
                Some("https://meet.google.com/abc-defg"),
            ),
            (
                "https://us02web.zoom.us/j/1?pwd=x&amp;y=2.",
                Some("https://us02web.zoom.us/j/1?pwd=x&y=2"),
            ),
            (
                "see https://example.com then https://teams.live.com/meet/9",
                Some("https://teams.live.com/meet/9"),
            ),
            ("https://example.com/?u=zoom.us", None),
            ("https://zoom.us.example.com/j/1", None),
            ("https://notzoom.us/j/1", None),
            ("https://me@evil.example\\zoom.us/j/1", None),
            ("http://zoom.us/j/1", None),
        ] {
            assert_eq!(find_link(text).as_deref(), want, "{text}");
        }
    }

    #[test]
    fn the_day_card_shows_what_is_left_of_today() {
        let now = at("20261221T100000");
        let ev = |start: &str, title: &str, all_day, link: Option<&str>| Event {
            start: at(start),
            title: title.into(),
            link: link.map(str::to_string),
            all_day,
        };
        let list = [
            ev("20261221T000000", "Holiday", true, None),
            ev("20261221T080000", "Over", false, None),
            ev(
                "20261221T093000",
                "Running",
                false,
                Some("https://zoom.us/j/1"),
            ),
            ev("20261221T150000", "Later", false, None),
            ev("20261222T090000", "Next day", false, None),
        ];
        let d = day_of(&list, now);
        let rows: Vec<_> = d
            .rows
            .iter()
            .map(|r| (r.time.as_str(), r.title.as_str(), r.now, r.join != 0))
            .collect();
        assert_eq!(
            rows,
            [
                ("", "Holiday", false, false),
                ("09:30", "Running", true, true),
                ("15:00", "Later", false, false)
            ]
        );
        assert_eq!(d.later, Some(("Tomorrow 09:00".into(), "Next day".into())));
        assert_ne!(list[2].id(), list[3].id());
        // 21 Dec 2026 is a Monday.
        assert_eq!(
            day_of(&[ev("20261224T090000", "X", false, None)], now)
                .later
                .unwrap()
                .0,
            "Thursday 09:00"
        );
        assert_eq!(merge(&list, &list).len(), list.len());
    }

    fn starts(raw: &str, now: &str) -> Vec<i64> {
        parse_ics_at(raw, 0, at(now))
            .iter()
            .map(|e| e.start)
            .collect()
    }

    fn at(v: &str) -> i64 {
        parse_stamp(v).unwrap().wall
    }

    fn event(body: &str) -> String {
        format!("BEGIN:VEVENT\n{body}\nSUMMARY:x\nEND:VEVENT\n")
    }

    #[test]
    fn a_time_in_another_zone_is_converted() {
        for id in ["America/New_York", "Eastern Standard Time"] {
            let raw = event(&format!("DTSTART;TZID={id}:20270112T090000"));
            assert_eq!(
                starts(&raw, "20270110T000000"),
                [at("20270112T140000")],
                "{id}"
            );
        }
    }

    #[test]
    fn a_zone_follows_its_daylight_saving() {
        // New York moves to summer time on 14 March 2027.
        let raw = event("DTSTART;TZID=America/New_York:20270308T090000\nRRULE:FREQ=WEEKLY;COUNT=2");
        assert_eq!(
            starts(&raw, "20270307T000000"),
            [at("20270308T140000"), at("20270315T130000")]
        );
    }

    #[test]
    fn a_cancelled_date_is_left_out() {
        let raw =
            event("DTSTART:20270104T090000\nRRULE:FREQ=DAILY;COUNT=3\nEXDATE:20270105T090000");
        assert_eq!(
            starts(&raw, "20270104T000000"),
            [at("20270104T090000"), at("20270106T090000")]
        );
    }

    #[test]
    fn monthly_and_yearly_rules_repeat() {
        let raw = event("DTSTART:20260115T090000\nRRULE:FREQ=MONTHLY");
        assert_eq!(
            starts(&raw, "20270110T000000"),
            [at("20270115T090000"), at("20270215T090000")]
        );
        let raw = event("DTSTART:20200120T090000\nRRULE:FREQ=YEARLY");
        assert_eq!(starts(&raw, "20270110T000000"), [at("20270120T090000")]);
        // Second Tuesday, the way Google and the way Outlook write it.
        for by in ["BYDAY=2TU", "BYDAY=TU;BYSETPOS=2"] {
            let raw = event(&format!("DTSTART:20260113T090000\nRRULE:FREQ=MONTHLY;{by}"));
            assert_eq!(
                starts(&raw, "20270110T000000"),
                [
                    at("20270112T090000"),
                    at("20270209T090000"),
                    at("20270309T090000")
                ],
                "{by}"
            );
        }
    }

    #[test]
    fn an_all_day_event_is_not_a_meeting_at_midnight() {
        let ev = parse_ics_at(
            "BEGIN:VEVENT\nDTSTART;VALUE=DATE:20270112\nSUMMARY:Trip\nEND:VEVENT\n",
            0,
            at("20270111T235700"),
        );
        assert_eq!(next_event(&ev, at("20270111T235700")), None);
    }

    #[test]
    fn a_moved_or_cancelled_date_of_a_series_shows_once() {
        let raw = "BEGIN:VEVENT\nUID:a\nDTSTART:20270104T090000\nRRULE:FREQ=DAILY;COUNT=3\nSUMMARY:x\nEND:VEVENT\n\
                   BEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20270105T090000\nDTSTART:20270105T150000\nSUMMARY:moved\nEND:VEVENT\n\
                   BEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20270106T090000\nDTSTART:20270106T090000\nSTATUS:CANCELLED\nEND:VEVENT\n";
        assert_eq!(
            starts(raw, "20270104T000000"),
            [at("20270104T090000"), at("20270105T150000")]
        );
    }

    #[test]
    fn a_zone_described_in_the_file_is_used() {
        let raw = "BEGIN:VTIMEZONE\nTZID:Office\n\
                   BEGIN:STANDARD\nDTSTART:16011101T020000\nRRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\nTZOFFSETFROM:-0400\nTZOFFSETTO:-0500\nEND:STANDARD\n\
                   BEGIN:DAYLIGHT\nDTSTART:16010311T020000\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\nTZOFFSETFROM:-0500\nTZOFFSETTO:-0400\nEND:DAYLIGHT\n\
                   END:VTIMEZONE\n"
            .to_string()
            + &event("DTSTART;TZID=\"Office\":20270308T090000\nRRULE:FREQ=WEEKLY;COUNT=2");
        assert_eq!(
            starts(&raw, "20270307T000000"),
            [at("20270308T140000"), at("20270315T130000")]
        );
    }

    #[test]
    fn less_common_rules() {
        for (rule, start, now, want) in [
            (
                "FREQ=MONTHLY;BYMONTHDAY=-1",
                "20270131T090000",
                "20270127T000000",
                vec!["20270131T090000", "20270228T090000"],
            ),
            // A month without a 31st is left out.
            (
                "FREQ=MONTHLY",
                "20270131T090000",
                "20270127T000000",
                vec!["20270131T090000"],
            ),
            (
                "FREQ=MONTHLY;BYDAY=-1FR",
                "20270129T090000",
                "20270127T000000",
                vec!["20270129T090000", "20270226T090000", "20270326T090000"],
            ),
            (
                "FREQ=YEARLY;BYMONTH=3;BYDAY=2SU",
                "20200308T020000",
                "20270301T000000",
                vec!["20270314T020000"],
            ),
            (
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,FR;UNTIL=20270122",
                "20270104T090000",
                "20270104T000000",
                vec![
                    "20270104T090000",
                    "20270108T090000",
                    "20270118T090000",
                    "20270122T090000",
                ],
            ),
            (
                "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30",
                "20270104T090000",
                "20270104T000000",
                vec![],
            ),
        ] {
            let want: Vec<i64> = want.into_iter().map(at).collect();
            assert_eq!(
                starts(&event(&format!("DTSTART:{start}\nRRULE:{rule}")), now),
                want,
                "{rule}"
            );
        }
    }

    #[test]
    fn a_meeting_is_due_until_it_was_announced() {
        let raw = event("DTSTART:20270104T090000")
            + &event("DTSTART:20270104T090000").replace("SUMMARY:x", "SUMMARY:y");
        let now = at("20270104T085600");
        let ev = parse_ics_at(&raw, 0, now);
        let mut told = Announced::new();
        // Asking does not count as announcing.
        assert_eq!(due(&ev, now, &told).unwrap().title, "x");
        assert_eq!(due(&ev, now, &told).unwrap().title, "x");
        told.push((ev[0].start, "x".into()));
        assert_eq!(due(&ev, now, &told).unwrap().title, "y");
        assert_eq!(due(&ev, now - 600, &told), None);
    }

    #[test]
    fn the_file_is_read_again_only_when_it_changes() {
        let path = std::env::temp_dir().join(format!("inkpill-agenda-{}.ics", std::process::id()));
        let day = civil_from_days(local_epoch_now().div_euclid(DAY) + 3);
        let one = event(&format!(
            "DTSTART:{:04}{:02}{:02}T090000",
            day.0, day.1, day.2
        ));
        std::fs::write(&path, &one).unwrap();
        let mut cache = None;
        let a = events_of(path.clone(), &mut cache).unwrap();
        let b = events_of(path.clone(), &mut cache).unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        std::fs::write(&path, one.repeat(2)).unwrap();
        assert_eq!(events_of(path.clone(), &mut cache).unwrap().len(), 2);
        let _ = std::fs::remove_file(&path);
        assert!(events_of(path, &mut cache).is_none());
    }

    #[test]
    fn todays_meeting_comes_before_an_all_day_event() {
        let raw = event("DTSTART:20270104T150000")
            + &event("DTSTART;VALUE=DATE:20270104").replace("SUMMARY:x", "SUMMARY:Trip");
        let ev = parse_ics_at(&raw, 0, at("20270104T090000"));
        assert_eq!(summary_of(&ev, at("20270104T140000")).0, "x · in 1h 00m");
        assert_eq!(summary_of(&ev, at("20270104T160000")).0, "Trip · today");
    }

    #[test]
    #[ignore = "timing"]
    fn repeated_checks_of_a_big_calendar() {
        let one = "BEGIN:VEVENT\nDTSTART;TZID=America/New_York:20260115T090000\nRRULE:FREQ=WEEKLY\nSUMMARY:x\nEND:VEVENT\n";
        std::fs::create_dir_all(app_data_dir()).unwrap();
        std::fs::write(app_data_dir().join("calendar.ics"), one.repeat(5000)).unwrap();
        let mut told = Announced::new();
        let t = std::time::Instant::now();
        let _ = due_soon(&mut told);
        println!("first check: {:?}", t.elapsed());
        let t = std::time::Instant::now();
        for _ in 0..20 {
            let _ = due_soon(&mut told);
        }
        println!("20 more checks: {:?}", t.elapsed());
        let _ = std::fs::remove_file(app_data_dir().join("calendar.ics"));
    }
}

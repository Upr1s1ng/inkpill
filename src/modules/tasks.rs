use std::collections::BTreeMap;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config::app_data_dir;
use crate::json_mini::{self, JsonVal};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskFilter {
    Today,
    Upcoming,
    Completed,
}

#[derive(Debug, Clone)]
pub struct TaskItem {
    pub id: u64,
    pub title: String,
    pub done: bool,
    pub due_label: String,
    pub due_ts: Option<u64>,
    pub reminder_fired: bool,
    pub repeat: Repeat,
}

/// How a task comes back after it is completed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    None,
    Daily,
    Weekdays,
    /// Weekly on this weekday (0 = Sunday).
    Weekly(u8),
}

impl Repeat {
    fn key(self) -> String {
        match self {
            Repeat::None => String::new(),
            Repeat::Daily => "daily".into(),
            Repeat::Weekdays => "weekdays".into(),
            Repeat::Weekly(d) => format!("weekly:{d}"),
        }
    }
    fn from_key(s: &str) -> Repeat {
        match s {
            "daily" => Repeat::Daily,
            "weekdays" => Repeat::Weekdays,
            _ => s
                .strip_prefix("weekly:")
                .and_then(|d| d.parse::<u8>().ok())
                .filter(|d| *d < 7)
                .map_or(Repeat::None, Repeat::Weekly),
        }
    }
}

/// "Gym every mon" -> ("Gym", Weekly(1)); "Pills daily" -> ("Pills", Daily); no match keeps the text.
pub fn parse_repeat(text: &str) -> (String, Repeat) {
    let t = text.trim();
    let low = t.to_ascii_lowercase();
    let days = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
    let cut = |n: usize| t[..t.len() - n].trim_end().to_string();
    for (suffix, rep) in [(" every day", Repeat::Daily), (" daily", Repeat::Daily), (" every weekday", Repeat::Weekdays), (" weekdays", Repeat::Weekdays)] {
        if low.len() > suffix.len() && low.ends_with(suffix) {
            return (cut(suffix.len()), rep);
        }
    }
    if let Some(i) = low.rfind(" every ") {
        let word = low[i + 7..].trim();
        if i > 0 {
            if let Some(d) = days.iter().position(|d| word.len() >= 3 && word.len() <= 9 && word.starts_with(d)) {
                return (t[..i].trim_end().to_string(), Repeat::Weekly(d as u8));
            }
        }
    }
    (t.to_string(), Repeat::None)
}

/// Next occurrence after `ts` (and after `now`) for a repeating task; `wd_of` maps a timestamp to its weekday.
pub fn next_repeat_ts(ts: u64, rep: Repeat, now: u64, wd_of: impl Fn(u64) -> u8) -> Option<u64> {
    let mut next = ts;
    for _ in 0..800 {
        next += match rep {
            Repeat::None => return None,
            Repeat::Weekly(_) => 7 * 86_400,
            _ => 86_400,
        };
        let wd = wd_of(next);
        let ok = match rep {
            Repeat::Weekdays => (1..=5).contains(&wd),
            _ => true,
        };
        if next > now && ok {
            return Some(next);
        }
    }
    None
}

impl TaskItem {
    /// Due label computed now (a stored "Tmrw 09:00" would be wrong after midnight).
    pub fn due_text(&self) -> String {
        match self.due_ts {
            Some(ts) => crate::util::due_label_of(ts),
            None => self.due_label.clone(),
        }
    }
}

static MD_SEEN: AtomicU64 = AtomicU64::new(0);

fn md_stamp(p: &std::path::Path) -> u64 {
    fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// `- [ ] title` / `- [x] title`, one per task, with the due label after an em dash.
pub fn to_markdown(items: &[TaskItem]) -> String {
    let mut out = String::new();
    for t in items {
        out.push_str(&format!("- [{}] {}\n", if t.done { "x" } else { " " }, t.title));
    }
    out
}

/// Checklist lines of a markdown file as (done, title).
pub fn parse_markdown(text: &str) -> Vec<(bool, String)> {
    let mut v = Vec::new();
    for line in text.lines() {
        let l = line.trim_start();
        let l = l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")).unwrap_or(l);
        let (done, rest) = if let Some(r) = l.strip_prefix("[ ]") {
            (false, r)
        } else if let Some(r) = l.strip_prefix("[x]").or_else(|| l.strip_prefix("[X]")) {
            (true, r)
        } else {
            continue;
        };
        let title = rest.trim();
        if !title.is_empty() {
            v.push((done, title.to_string()));
        }
    }
    v
}

pub struct TaskManager {
    pub items: Vec<TaskItem>,
    next_id: u64,
    last_reminded: Option<u64>,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Parses an optional trailing due time from quick-add text:
/// "Call Alex 15:30", "Standup 9:05am", "Stretch in 20m", "Laundry in 1h".
/// Returns (title, due unix ts, display label).
pub fn parse_due(raw: &str) -> (String, Option<u64>, String) {
    let text = raw.trim();
    let Some((left, last)) = text.rsplit_once(' ') else {
        return (text.to_string(), None, String::new());
    };
    let left = left.trim();
    if left.is_empty() {
        return (text.to_string(), None, String::new());
    }
    let last_l = last.to_ascii_lowercase();

    // Relative: "in 20m", "in 2h", "in 90min"
    if let Some((title, in_kw)) = left.rsplit_once(' ').map(|(a, b)| (a.trim(), b)).or(Some(("", left))) {
        if in_kw.eq_ignore_ascii_case("in") && !title.is_empty() {
            let digits: String = last_l.chars().take_while(|c| c.is_ascii_digit()).collect();
            let unit = &last_l[digits.len()..];
            if let Ok(n) = digits.parse::<u64>() {
                let secs = match unit {
                    "m" | "min" | "mins" => n.checked_mul(60),
                    "h" | "hr" | "hrs" => n.checked_mul(3600),
                    _ => None,
                };
                if let Some(s) = secs.filter(|s| *s > 0 && *s <= 7 * 86_400) {
                    let due = now_unix() + s;
                    return (title.to_string(), Some(due), crate::util::local_hhmm_of(due));
                }
            }
        }
    }

    // Absolute: "15:30", "9:05am", "7pm"
    let (clock, pm, am) = if let Some(c) = last_l.strip_suffix("pm") {
        (c.to_string(), true, false)
    } else if let Some(c) = last_l.strip_suffix("am") {
        (c.to_string(), false, true)
    } else {
        (last_l.clone(), false, false)
    };
    let (hh, mm) = match clock.split_once(':') {
        Some((h, m)) => (h.to_string(), m.to_string()),
        None if am || pm => (clock.clone(), "0".to_string()),
        None => return (text.to_string(), None, String::new()),
    };
    if let (Ok(mut h), Ok(m)) = (hh.parse::<u32>(), mm.parse::<u32>()) {
        if am || pm {
            if !(1..=12).contains(&h) {
                return (text.to_string(), None, String::new());
            }
            h %= 12;
            if pm {
                h += 12;
            }
        }
        if h < 24 && m < 60 {
            let (title, forced) = strip_tomorrow(left);
            let (mut due, mut tomorrow) = crate::util::next_local_hhmm(h, m);
            if forced && !tomorrow {
                due += 86_400;
                tomorrow = true;
            }
            let label = if tomorrow {
                format!("Tmrw {h:02}:{m:02}")
            } else {
                format!("{h:02}:{m:02}")
            };
            return (strip_at(&title), Some(due), label);
        }
    }
    (text.to_string(), None, String::new())
}

/// "Dentist tomorrow" -> ("Dentist", true); keeps the title when the word is absent or alone.
fn strip_tomorrow(title: &str) -> (String, bool) {
    let t = title.trim_end();
    for word in [" tomorrow", " tmrw", " tmr"] {
        if t.len() > word.len() && t.to_ascii_lowercase().ends_with(word) {
            return (t[..t.len() - word.len()].trim_end().to_string(), true);
        }
    }
    (t.to_string(), false)
}

/// "Call Alex at" -> "Call Alex" (the time word already went into the due date).
fn strip_at(title: &str) -> String {
    let t = title.trim_end();
    for suffix in [" at", " @", " by"] {
        if t.len() > suffix.len() && t.to_ascii_lowercase().ends_with(suffix) {
            return t[..t.len() - suffix.len()].trim_end().to_string();
        }
    }
    t.to_string()
}

impl TaskManager {
    pub fn load() -> Self {
        let path = app_data_dir().join("tasks.json");
        let Ok(raw) = fs::read_to_string(path) else {
            return Self {
                items: Vec::new(),
                next_id: 1,
                last_reminded: None,
            };
        };
        let Ok(JsonVal::Arr(arr)) = json_mini::parse(&raw) else {
            return Self {
                items: Vec::new(),
                next_id: 1,
                last_reminded: None,
            };
        };
        let mut items = Vec::new();
        let mut max_id = 0u64;
        for entry in arr {
            if let Some(map) = entry.as_obj() {
                let id = map.get("id").and_then(JsonVal::as_f64).unwrap_or(0.0) as u64;
                let title = map
                    .get("title")
                    .and_then(JsonVal::as_str)
                    .unwrap_or("")
                    .to_string();
                let done = map.get("done").and_then(JsonVal::as_bool).unwrap_or(false);
                let due_label = map
                    .get("due_label")
                    .and_then(JsonVal::as_str)
                    .unwrap_or("")
                    .to_string();
                let due_ts = map
                    .get("due_ts")
                    .and_then(JsonVal::as_f64)
                    .map(|n| n as u64);
                let reminder_fired = map
                    .get("reminder_fired")
                    .and_then(JsonVal::as_bool)
                    .unwrap_or(false);
                let repeat = Repeat::from_key(map.get("repeat").and_then(JsonVal::as_str).unwrap_or(""));
                if id > 0 && !title.is_empty() {
                    max_id = max_id.max(id);
                    items.push(TaskItem {
                        id,
                        title,
                        done,
                        due_label,
                        due_ts,
                        reminder_fired,
                        repeat,
                    });
                }
            }
        }
        Self {
            items,
            next_id: max_id + 1,
            last_reminded: None,
        }
    }

    pub fn save(&self) {
        let arr: Vec<JsonVal> = self
            .items
            .iter()
            .map(|t| {
                let mut m = BTreeMap::new();
                m.insert("id".into(), JsonVal::Num(t.id as f64));
                m.insert("title".into(), JsonVal::Str(t.title.clone()));
                m.insert("done".into(), JsonVal::Bool(t.done));
                m.insert("due_label".into(), JsonVal::Str(t.due_label.clone()));
                if let Some(ts) = t.due_ts {
                    m.insert("due_ts".into(), JsonVal::Num(ts as f64));
                }
                m.insert("reminder_fired".into(), JsonVal::Bool(t.reminder_fired));
                if t.repeat != Repeat::None {
                    m.insert("repeat".into(), JsonVal::Str(t.repeat.key()));
                }
                JsonVal::Obj(m)
            })
            .collect();
        let path = app_data_dir().join("tasks.json");
        let _ = crate::util::write_atomic(path, json_mini::to_string_pretty(&JsonVal::Arr(arr)));

        let md = app_data_dir().join("tasks.md");
        let _ = crate::util::write_atomic(&md, to_markdown(&self.items));
        MD_SEEN.store(md_stamp(&md), Ordering::Relaxed);
    }

    /// Picks up edits made to `tasks.md` in a text editor: new checklist lines become tasks,
    /// ticked / unticked boxes update existing ones. Never deletes. True when anything changed.
    pub fn sync_from_md(&mut self) -> bool {
        let md = app_data_dir().join("tasks.md");
        let stamp = md_stamp(&md);
        if stamp == 0 || stamp == MD_SEEN.load(Ordering::Relaxed) {
            return false;
        }
        MD_SEEN.store(stamp, Ordering::Relaxed);
        let Ok(text) = fs::read_to_string(&md) else {
            return false;
        };
        let changed = self.merge_markdown(&text);
        if changed {
            self.save();
        }
        changed
    }

    fn merge_markdown(&mut self, text: &str) -> bool {
        let mut changed = false;
        for (done, title) in parse_markdown(text) {
            let found = self.items.iter().position(|t| t.title.eq_ignore_ascii_case(&title));
            match found {
                Some(i) => {
                    if self.items[i].done != done && self.items[i].repeat == Repeat::None {
                        self.items[i].done = done;
                        changed = true;
                    }
                }
                None if !done => {
                    self.add_quick(&title);
                    changed = true;
                }
                None => {}
            }
        }
        changed
    }

    pub fn add_quick(&mut self, raw: &str) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        let (parsed, mut due_ts, due_label) = parse_due(trimmed);
        let (title, mut repeat) = parse_repeat(&parsed);
        if repeat != Repeat::None && due_ts.is_none() {
            // A repeat needs a time of day to anchor to; keep the words as a plain task.
            repeat = Repeat::None;
        }
        let title = if repeat == Repeat::None { parsed } else { title };
        if let (Repeat::Weekly(d), Some(ts)) = (repeat, due_ts) {
            let mut n = ts;
            for _ in 0..7 {
                if crate::util::local_weekday_of(n) == d && n > now_unix() {
                    break;
                }
                n += 86_400;
            }
            due_ts = Some(n);
        }
        let id = self.next_id;
        self.next_id += 1;
        self.items.push(TaskItem {
            id,
            title,
            done: false,
            due_label,
            due_ts,
            reminder_fired: false,
            repeat,
        });
        self.save();
    }

    /// Pushes a reminder that just fired back by `mins` minutes.
    pub fn snooze_last(&mut self, mins: u64) {
        if let Some(id) = self.last_reminded {
            if let Some(t) = self.items.iter_mut().find(|t| t.id == id && !t.done) {
                t.due_ts = Some(now_unix() + mins * 60);
                t.reminder_fired = false;
                self.save();
            }
        }
    }

    pub fn toggle_done(&mut self, id: u64) {
        if let Some(t) = self.items.iter_mut().find(|t| t.id == id) {
            let next = match (t.done, t.due_ts) {
                (false, Some(ts)) if t.repeat != Repeat::None => {
                    next_repeat_ts(ts, t.repeat, now_unix(), crate::util::local_weekday_of)
                }
                _ => None,
            };
            if let Some(n) = next {
                // Repeating task: completing it schedules the next occurrence instead.
                t.due_ts = Some(n);
                t.reminder_fired = false;
            } else {
                t.done = !t.done;
            }
            self.save();
        }
    }

    pub fn delete(&mut self, id: u64) {
        self.items.retain(|t| t.id != id);
        self.save();
    }

    pub fn clear_completed(&mut self) {
        self.items.retain(|t| !t.done);
        self.save();
    }

    pub fn open_count(&self) -> usize {
        self.items.iter().filter(|t| !t.done).count()
    }

    /// Next open task with a reminder still ahead, soonest first.
    pub fn next_due(&self) -> Option<&TaskItem> {
        let now = now_unix();
        self.items
            .iter()
            .filter(|t| !t.done && t.due_ts.map(|d| d > now).unwrap_or(false))
            .min_by_key(|t| t.due_ts)
    }

    pub fn filtered(&self, filter: TaskFilter) -> Vec<&TaskItem> {
        let now = now_unix();
        let mut v: Vec<&TaskItem> = self
            .items
            .iter()
            .filter(|t| match filter {
                TaskFilter::Today => !t.done,
                TaskFilter::Upcoming => !t.done && t.due_ts.map(|d| d > now).unwrap_or(false),
                TaskFilter::Completed => t.done,
            })
            .collect();
        // Timed tasks first (soonest), then untimed in insertion order.
        v.sort_by_key(|t| (t.due_ts.is_none(), t.due_ts.unwrap_or(0)));
        v
    }

    pub fn pop_due_reminder(&mut self) -> Option<String> {
        let now = now_unix();
        for t in &mut self.items {
            if !t.done && !t.reminder_fired {
                if let Some(ts) = t.due_ts {
                    if ts <= now {
                        t.reminder_fired = true;
                        let title = t.title.clone();
                        self.last_reminded = Some(t.id);
                        self.save();
                        return Some(title);
                    }
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn markdown_roundtrip() {
        let md = "# my list\n- [ ] Buy milk\n- [x] Call Alex\n* [X] Old one\nplain text\n- [ ]\n";
        let v = super::parse_markdown(md);
        assert_eq!(v, vec![(false, "Buy milk".to_string()), (true, "Call Alex".to_string()), (true, "Old one".to_string())]);
    }

    use super::*;

    #[test]
    fn repeat_parsing() {
        assert_eq!(parse_repeat("Gym every mon"), ("Gym".to_string(), Repeat::Weekly(1)));
        assert_eq!(parse_repeat("Gym every Monday"), ("Gym".to_string(), Repeat::Weekly(1)));
        assert_eq!(parse_repeat("Pills daily"), ("Pills".to_string(), Repeat::Daily));
        assert_eq!(parse_repeat("Standup every weekday"), ("Standup".to_string(), Repeat::Weekdays));
        assert_eq!(parse_repeat("Go every where"), ("Go every where".to_string(), Repeat::None));
        assert_eq!(parse_repeat("daily"), ("daily".to_string(), Repeat::None));
        for r in [Repeat::Daily, Repeat::Weekdays, Repeat::Weekly(3), Repeat::None] {
            assert_eq!(Repeat::from_key(&r.key()), r);
        }
    }

    #[test]
    fn repeat_next() {
        // 1970-01-01 is a Thursday (4); weekday of ts = (days + 4) % 7.
        let wd = |ts: u64| ((ts / 86_400 + 4) % 7) as u8;
        let fri = 86_400; // Fri 1970-01-02 00:00
        assert_eq!(next_repeat_ts(fri, Repeat::Daily, 0, wd), Some(2 * 86_400));
        // Friday -> next weekday skips Sat/Sun, lands Monday.
        assert_eq!(next_repeat_ts(fri, Repeat::Weekdays, 0, wd), Some(4 * 86_400));
        assert_eq!(next_repeat_ts(fri, Repeat::Weekly(5), 0, wd), Some(8 * 86_400));
        // Result is always in the future even if the task is long overdue.
        assert!(next_repeat_ts(fri, Repeat::Daily, 50 * 86_400, wd).unwrap() > 50 * 86_400);
        assert_eq!(next_repeat_ts(fri, Repeat::None, 0, wd), None);
    }

    #[test]
    fn tomorrow_keyword() {
        assert_eq!(strip_tomorrow("Dentist tomorrow"), ("Dentist".to_string(), true));
        assert_eq!(strip_tomorrow("tomorrow"), ("tomorrow".to_string(), false));
        let (t, due, label) = parse_due("Dentist tomorrow 5pm");
        assert_eq!(t, "Dentist");
        assert!(due.is_some());
        assert!(label.starts_with("Tmrw"));
    }

    #[test]
    fn plain_title_has_no_due() {
        assert_eq!(parse_due("Buy milk"), ("Buy milk".into(), None, String::new()));
        assert_eq!(parse_due("Room 101"), ("Room 101".into(), None, String::new()));
    }

    #[test]
    fn absolute_times() {
        let (t, due, label) = parse_due("Call Alex at 15:30");
        assert_eq!(t, "Call Alex");
        assert!(due.is_some());
        assert!(label.ends_with("15:30"));
        let (_, _, l2) = parse_due("Gym 7pm");
        assert!(l2.ends_with("19:00"));
        let (_, _, l3) = parse_due("Standup 12am");
        assert!(l3.ends_with("00:00"));
        assert_eq!(parse_due("Bad 13pm").1, None);
        assert_eq!(parse_due("Bad 25:00").1, None);
    }

    #[test]
    fn relative_times() {
        let now = now_unix();
        let (t, due, _) = parse_due("Stretch in 20m");
        assert_eq!(t, "Stretch");
        let d = due.unwrap() - now;
        assert!((1199..=1201).contains(&d));
        let (_, due2, _) = parse_due("Ship it in 2h");
        assert!((due2.unwrap() - now).abs_diff(7200) <= 1);
        assert_eq!(parse_due("in 20m").1, None);
        // Huge counts must not overflow (debug panic / release wrap-around).
        assert_eq!(parse_due("Nap in 9999999999999999999m").1, None);
        assert_eq!(parse_due("Nap in 9999999999999999h").1, None);
    }
}

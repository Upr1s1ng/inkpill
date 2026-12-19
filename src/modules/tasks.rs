use std::collections::BTreeMap;
use std::fs;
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

pub struct TaskManager {
    pub items: Vec<TaskItem>,
    next_id: u64,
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
            };
        };
        let Ok(JsonVal::Arr(arr)) = json_mini::parse(&raw) else {
            return Self {
                items: Vec::new(),
                next_id: 1,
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
                if id > 0 && !title.is_empty() {
                    max_id = max_id.max(id);
                    items.push(TaskItem {
                        id,
                        title,
                        done,
                        due_label,
                        due_ts,
                        reminder_fired,
                    });
                }
            }
        }
        Self {
            items,
            next_id: max_id + 1,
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
                JsonVal::Obj(m)
            })
            .collect();
        let path = app_data_dir().join("tasks.json");
        let _ = crate::util::write_atomic(path, json_mini::to_string_pretty(&JsonVal::Arr(arr)));

        let mut lines = Vec::new();
        for t in &self.items {
            let mark = if t.done { "x" } else { " " };
            lines.push(format!("[{}] {}", mark, t.title));
        }
        let _ = crate::util::write_atomic(app_data_dir().join("tasks.txt"), lines.join("\n"));
    }

    pub fn add_quick(&mut self, raw: &str) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        let (title, due_ts, due_label) = parse_due(trimmed);
        let id = self.next_id;
        self.next_id += 1;
        self.items.push(TaskItem {
            id,
            title,
            done: false,
            due_label,
            due_ts,
            reminder_fired: false,
        });
        self.save();
    }

    pub fn toggle_done(&mut self, id: u64) {
        if let Some(t) = self.items.iter_mut().find(|t| t.id == id) {
            t.done = !t.done;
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
    use super::*;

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

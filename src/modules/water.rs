use std::collections::BTreeMap;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config::app_data_dir;
use crate::json_mini::{self, JsonVal};

#[derive(Debug, Clone)]
pub struct WaterState {
    pub goal_ml: u32,
    pub bottle_ml: u32,
    pub taken_ml: u32,
    pub start_hour: u32, // e.g. 8 (8:00 AM)
    pub end_hour: u32,   // e.g. 20 (8:00 PM)
    pub last_drink_ts: u64,
    pub snooze_until_ts: u64,
    pub day_key: u32, // YYYYMMDD
    pub enabled: bool,
}

impl Default for WaterState {
    fn default() -> Self {
        Self {
            goal_ml: 1500,
            bottle_ml: 500,
            taken_ml: 0,
            start_hour: 8,
            end_hour: 20,
            last_drink_ts: 0,
            snooze_until_ts: 0,
            day_key: today_key(),
            enabled: true,
        }
    }
}

pub struct WaterTracker {
    pub state: WaterState,
    started_ts: u64,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn today_key() -> u32 {
    crate::util::local_day_key()
}

impl WaterTracker {
    pub fn load() -> Self {
        let path = app_data_dir().join("water.json");
        let today = today_key();
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self {
                state: WaterState::default(),
                started_ts: now_unix(),
            };
        };
        let Ok(JsonVal::Obj(map)) = json_mini::parse(&raw) else {
            return Self {
                state: WaterState::default(),
                started_ts: now_unix(),
            };
        };

        let mut st = WaterState::default();
        if let Some(n) = map.get("goal_ml").and_then(JsonVal::as_f64) {
            st.goal_ml = n as u32;
        }
        if let Some(n) = map.get("bottle_ml").and_then(JsonVal::as_f64) {
            st.bottle_ml = n as u32;
        }
        if let Some(n) = map.get("day_key").and_then(JsonVal::as_f64) {
            st.day_key = n as u32;
        }
        if let Some(b) = map.get("enabled").and_then(JsonVal::as_bool) {
            st.enabled = b;
        }
        if let Some(n) = map.get("last_drink_ts").and_then(JsonVal::as_f64) {
            st.last_drink_ts = n as u64;
        }
        if let Some(n) = map.get("snooze_until_ts").and_then(JsonVal::as_f64) {
            st.snooze_until_ts = n as u64;
        }
        if let Some(n) = map.get("start_hour").and_then(JsonVal::as_f64) {
            st.start_hour = (n as u32).min(23);
        }
        if let Some(n) = map.get("end_hour").and_then(JsonVal::as_f64) {
            st.end_hour = (n as u32).clamp(1, 24);
        }

        // Reset taken if it's a new day
        if st.day_key == today {
            if let Some(n) = map.get("taken_ml").and_then(JsonVal::as_f64) {
                st.taken_ml = n as u32;
            }
        } else {
            st.taken_ml = 0;
            st.day_key = today;
        }

        Self {
            state: st,
            started_ts: now_unix(),
        }
    }

    pub fn save(&self) {
        let mut map = BTreeMap::new();
        map.insert(
            "goal_ml".into(),
            JsonVal::Num(self.state.goal_ml as f64),
        );
        map.insert(
            "bottle_ml".into(),
            JsonVal::Num(self.state.bottle_ml as f64),
        );
        map.insert(
            "taken_ml".into(),
            JsonVal::Num(self.state.taken_ml as f64),
        );
        map.insert(
            "day_key".into(),
            JsonVal::Num(self.state.day_key as f64),
        );
        map.insert("enabled".into(), JsonVal::Bool(self.state.enabled));
        map.insert("last_drink_ts".into(), JsonVal::Num(self.state.last_drink_ts as f64));
        map.insert("snooze_until_ts".into(), JsonVal::Num(self.state.snooze_until_ts as f64));
        map.insert("start_hour".into(), JsonVal::Num(self.state.start_hour as f64));
        map.insert("end_hour".into(), JsonVal::Num(self.state.end_hour as f64));
        let path = app_data_dir().join("water.json");
        let _ = fs::write(path, json_mini::to_string_pretty(&JsonVal::Obj(map)));

    }

    pub fn add_drink(&mut self, ml: u32) {
        self.state.taken_ml = self.state.taken_ml.saturating_add(ml);
        self.state.last_drink_ts = now_unix();
        self.save();
    }

    pub fn drink_bottle(&mut self) {
        self.add_drink(self.state.bottle_ml);
    }

    pub fn reset_day(&mut self) {
        self.state.taken_ml = 0;
        self.state.day_key = today_key();
        self.save();
    }

    pub fn snooze(&mut self, minutes: u32) {
        self.state.snooze_until_ts = now_unix() + (minutes as u64) * 60;
        self.save();
    }

    /// Rolls the counter over at local midnight while the app keeps running.
    pub fn roll_day(&mut self) -> bool {
        let today = today_key();
        if self.state.day_key != today {
            self.state.day_key = today;
            self.state.taken_ml = 0;
            self.save();
            return true;
        }
        false
    }

    /// Undo for an accidental tap.
    pub fn remove_drink(&mut self, ml: u32) {
        self.state.taken_ml = self.state.taken_ml.saturating_sub(ml);
        self.save();
    }

    pub fn progress_ratio(&self) -> f32 {
        if self.state.goal_ml == 0 {
            return 1.0;
        }
        (self.state.taken_ml as f32 / self.state.goal_ml as f32).clamp(0.0, 1.0)
    }

    pub fn should_remind(&self) -> bool {
        if !self.state.enabled {
            return false;
        }
        let now = now_unix();
        if now < self.state.snooze_until_ts {
            return false;
        }
        // If daily goal already met, no reminder needed
        if self.state.taken_ml >= self.state.goal_ml {
            return false;
        }
        // Only nag during the configured active hours (local time).
        let hour = crate::util::local_secs_of_day() / 3600;
        if hour < self.state.start_hour || hour >= self.state.end_hour {
            return false;
        }
        // Remind when nothing was logged for an hour (app start counts as the baseline).
        now.saturating_sub(self.state.last_drink_ts.max(self.started_ts)) >= 3600
    }
}

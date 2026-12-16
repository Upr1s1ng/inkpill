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
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn today_key() -> u32 {
    let now = now_unix();
    // Rough local day computation or UTC day
    let days = now / 86400;
    days as u32
}

impl WaterTracker {
    pub fn load() -> Self {
        let path = app_data_dir().join("water.json");
        let today = today_key();
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self {
                state: WaterState::default(),
            };
        };
        let Ok(JsonVal::Obj(map)) = json_mini::parse(&raw) else {
            return Self {
                state: WaterState::default(),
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

        // Reset taken if it's a new day
        if st.day_key == today {
            if let Some(n) = map.get("taken_ml").and_then(JsonVal::as_f64) {
                st.taken_ml = n as u32;
            }
        } else {
            st.taken_ml = 0;
            st.day_key = today;
        }

        Self { state: st }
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
        let path = app_data_dir().join("water.json");
        let _ = fs::write(path, json_mini::to_string_pretty(&JsonVal::Obj(map)));

        let txt = format!(
            "bottle={}\ngoal={}\nstart={}\nend={}\nday={}\ntaken={}\ninb={}\nfired=0\nvis=1\nhours=0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0\non=1\n",
            self.state.bottle_ml,
            self.state.goal_ml,
            self.state.start_hour * 60,
            self.state.end_hour * 60,
            self.state.day_key,
            self.state.taken_ml,
            self.state.bottle_ml,
        );
        let _ = fs::write(app_data_dir().join("water.txt"), txt);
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
        // Remind every 60 minutes if no drink recorded
        if self.state.last_drink_ts == 0 {
            return true;
        }
        now.saturating_sub(self.state.last_drink_ts) >= 3600
    }
}

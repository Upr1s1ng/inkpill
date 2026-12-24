//! Opt-in weather for the command bar (`weather colombo`) and the Home card (`set city colombo`). Only
//! the city the user types is sent
//! (Open-Meteo geocoding + forecast, no key, no IP lookup). Results are cached for 15 minutes.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::json_mini;
use crate::modules::cmdtools::url_encode;
use crate::modules::lyrics::winhttp_get;
use crate::util::unix_now;

const MAX_AGE: u64 = 900;

static NOTIFY: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static NOTIFY_MSG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Window + message to repaint when a fetch finishes.
pub fn set_notify(hwnd: isize, msg: u32) {
    NOTIFY.store(hwnd, std::sync::atomic::Ordering::Relaxed);
    NOTIFY_MSG.store(msg, std::sync::atomic::Ordering::Relaxed);
}

/// One city's forecast.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub name: String,
    pub temp: f64,
    pub code: i64,
    pub wind: f64,
    /// (temperature, chance of rain in %) for the coming hours, this hour first.
    pub hours: Vec<(f32, f32)>,
}

impl Report {
    /// Hours until rain is likely (60% or more) within the next 7 (0 = this hour).
    pub fn rain_in(&self) -> Option<usize> {
        self.hours.iter().take(7).position(|h| h.1 >= 60.0)
    }

    fn text(&self) -> String {
        let rain = match self.rain_in() {
            Some(0) => " · rain now".to_string(),
            Some(h) => format!(" · rain likely in {h}h"),
            None => String::new(),
        };
        format!("{}: {:.0}\u{b0}C · {} · wind {:.0} km/h{rain}", self.name, self.temp, code_text(self.code), self.wind)
    }
}

#[derive(Default)]
struct Entry {
    /// The last good answer stays on show while a newer one loads.
    done: Option<(u64, Report)>,
    pending: u64,
    failed: u64,
}

static CACHE: Mutex<Option<HashMap<String, Entry>>> = Mutex::new(None);

fn lock() -> MutexGuard<'static, Option<HashMap<String, Entry>>> {
    CACHE.lock().unwrap_or_else(|e| e.into_inner())
}

/// WMO weather code -> words.
pub fn code_text(c: i64) -> &'static str {
    match c {
        0 => "Clear",
        1 | 2 => "Mostly clear",
        3 => "Overcast",
        45 | 48 => "Fog",
        51..=57 => "Drizzle",
        61..=67 => "Rain",
        71..=77 => "Snow",
        80..=82 => "Showers",
        85 | 86 => "Snow showers",
        95..=99 => "Thunderstorm",
        _ => "Unsettled",
    }
}

/// The newest report for `city`, if any; starts a background fetch when it is missing or old.
/// The flag says whether that fetch is still running.
pub fn current(city: &str) -> (Option<Report>, bool) {
    let key = city.trim().to_lowercase();
    if key.is_empty() {
        return (None, false);
    }
    let now = unix_now();
    let mut g = lock();
    let e = g.get_or_insert_with(HashMap::new).entry(key.clone()).or_default();
    let have = e.done.as_ref().map(|d| d.1.clone());
    if e.done.as_ref().is_some_and(|d| now.saturating_sub(d.0) < MAX_AGE) || now.saturating_sub(e.failed) < 60 {
        return (have, false);
    }
    if now.saturating_sub(e.pending) < 30 {
        return (have, true);
    }
    e.pending = now;
    drop(g);
    let spawned = std::thread::Builder::new().name("inkpill-weather".into()).spawn(move || {
        let res = fetch(&key);
        {
            let mut g = lock();
            let e = g.get_or_insert_with(HashMap::new).entry(key).or_default();
            e.pending = 0;
            match res {
                Some(r) => e.done = Some((unix_now(), r)),
                None => e.failed = unix_now(),
            }
        }
        use std::sync::atomic::Ordering::Relaxed;
        unsafe {
            let _ = PostMessageW(Some(HWND(NOTIFY.load(Relaxed) as *mut _)), NOTIFY_MSG.load(Relaxed), WPARAM(0), LPARAM(0));
        }
    });
    (have, spawned.is_ok())
}

/// Text for the command bar, and whether it is final.
pub fn lookup_city(city: &str) -> (String, bool) {
    match current(city) {
        (Some(r), _) => (r.text(), true),
        (None, true) => (format!("Fetching weather for {city}…"), false),
        (None, false) => (format!("No weather found for {city}"), true),
    }
}

fn fetch(city: &str) -> Option<Report> {
    let geo = winhttp_get("geocoding-api.open-meteo.com", &format!("/v1/search?count=1&name={}", url_encode(city))).ok()?;
    let (lat, lon, name) = parse_geo(&geo)?;
    let fc = winhttp_get(
        "api.open-meteo.com",
        &format!("/v1/forecast?latitude={lat:.3}&longitude={lon:.3}&current=temperature_2m,weather_code,wind_speed_10m&hourly=temperature_2m,precipitation_probability&forecast_hours=12&timezone=auto"),
    )
    .ok()?;
    parse_forecast(&name, &fc)
}

pub fn parse_geo(body: &str) -> Option<(f64, f64, String)> {
    let root = json_mini::parse(body).ok()?;
    let first = match root.as_obj()?.get("results")? {
        json_mini::JsonVal::Arr(a) => a.first()?,
        _ => return None,
    };
    let o = first.as_obj()?;
    let (lat, lon) = (o.get("latitude")?.as_f64()?, o.get("longitude")?.as_f64()?);
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    Some((lat, lon, o.get("name")?.as_str()?.to_string()))
}

pub fn parse_forecast(name: &str, body: &str) -> Option<Report> {
    let root = json_mini::parse(body).ok()?;
    let cur = root.as_obj()?.get("current")?.as_obj()?;
    let series = |key: &str| -> Vec<f32> {
        let arr = root.as_obj().and_then(|r| r.get("hourly")).and_then(|h| h.as_obj()).and_then(|h| h.get(key));
        match arr {
            Some(json_mini::JsonVal::Arr(a)) => a.iter().take(24).map(|v| v.as_f64().unwrap_or(0.0) as f32).collect(),
            _ => Vec::new(),
        }
    };
    let (t, p) = (series("temperature_2m"), series("precipitation_probability"));
    let temp = cur.get("temperature_2m")?.as_f64()?;
    let hours = (0..t.len().max(p.len()))
        .map(|i| (t.get(i).copied().unwrap_or(temp as f32), p.get(i).copied().unwrap_or(0.0)))
        .collect();
    Some(Report {
        name: name.chars().take(40).collect(),
        temp,
        code: cur.get("weather_code").and_then(|v| v.as_f64()).unwrap_or(-1.0) as i64,
        wind: cur.get("wind_speed_10m").and_then(|v| v.as_f64()).unwrap_or(0.0),
        hours,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rain_soon_detected() {
        let b = r#"{"current":{"temperature_2m":28.0,"weather_code":3},"hourly":{"precipitation_probability":[5,10,70,90]}}"#;
        assert!(parse_forecast("X", b).unwrap().text().ends_with("rain likely in 2h"));
        let dry = r#"{"current":{"temperature_2m":28.0},"hourly":{"precipitation_probability":[5,10]}}"#;
        assert!(!parse_forecast("X", dry).unwrap().text().contains("rain"));
    }

    #[test]
    fn parses_geo_and_forecast() {
        let g = r#"{"results":[{"name":"Colombo","latitude":6.93,"longitude":79.85}]}"#;
        assert_eq!(parse_geo(g).unwrap().2, "Colombo");
        assert!(parse_geo(r#"{"results":[{"name":"X","latitude":99,"longitude":0}]}"#).is_none());
        assert!(parse_geo("{}").is_none());
        let f = r#"{"current":{"temperature_2m":27.4,"weather_code":61,"wind_speed_10m":12.0}}"#;
        assert_eq!(parse_forecast("Colombo", f).unwrap().text(), "Colombo: 27\u{b0}C · Rain · wind 12 km/h");
    }
}

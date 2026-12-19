//! Opt-in weather for the command bar: `weather colombo`. Only the city the user types is sent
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

pub fn lookup_city(city: &str) -> (String, bool) {
    lookup(city, NOTIFY.load(std::sync::atomic::Ordering::Relaxed), NOTIFY_MSG.load(std::sync::atomic::Ordering::Relaxed))
}

#[derive(Clone)]
enum Entry {
    Pending(u64),
    Done(u64, String),
    Failed(u64),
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

/// What to show for `city` right now: a result, a "fetching" note, or a failure.
/// Starts a background fetch when nothing fresh is cached. Returns (text, done).
pub fn lookup(city: &str, hwnd: isize, msg: u32) -> (String, bool) {
    let key = city.trim().to_ascii_lowercase();
    let now = unix_now();
    {
        let mut g = lock();
        let map = g.get_or_insert_with(HashMap::new);
        match map.get(&key) {
            Some(Entry::Done(t, s)) if now.saturating_sub(*t) < MAX_AGE => return (s.clone(), true),
            Some(Entry::Pending(t)) if now.saturating_sub(*t) < 30 => return (format!("Fetching weather for {city}…"), false),
            Some(Entry::Failed(t)) if now.saturating_sub(*t) < 60 => return (format!("No weather found for {city}"), true),
            _ => {}
        }
        map.insert(key.clone(), Entry::Pending(now));
    }
    let k = key.clone();
    let spawned = std::thread::Builder::new().name("islet-weather".into()).spawn(move || {
        let res = fetch(&k);
        {
            let mut g = lock();
            let map = g.get_or_insert_with(HashMap::new);
            map.insert(k, match res {
                Some(s) => Entry::Done(unix_now(), s),
                None => Entry::Failed(unix_now()),
            });
        }
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(0));
        }
    });
    if spawned.is_err() {
        lock().get_or_insert_with(HashMap::new).remove(&key);
    }
    (format!("Fetching weather for {city}…"), false)
}

fn fetch(city: &str) -> Option<String> {
    let geo = winhttp_get("geocoding-api.open-meteo.com", &format!("/v1/search?count=1&name={}", url_encode(city))).ok()?;
    let (lat, lon, name) = parse_geo(&geo)?;
    let fc = winhttp_get(
        "api.open-meteo.com",
        &format!("/v1/forecast?latitude={lat:.3}&longitude={lon:.3}&current=temperature_2m,weather_code,wind_speed_10m&hourly=precipitation_probability&forecast_hours=7&timezone=auto"),
    )
    .ok()?;
    format_forecast(&name, &fc)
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

/// Hours until the hourly precipitation probability first reaches 60% (0 = this hour).
pub fn rain_soon(root: &json_mini::JsonVal) -> Option<usize> {
    let h = root.as_obj()?.get("hourly")?.as_obj()?;
    match h.get("precipitation_probability")? {
        json_mini::JsonVal::Arr(a) => a.iter().position(|v| v.as_f64().is_some_and(|p| p >= 60.0)),
        _ => None,
    }
}

pub fn format_forecast(name: &str, body: &str) -> Option<String> {
    let root = json_mini::parse(body).ok()?;
    let cur = root.as_obj()?.get("current")?.as_obj()?;
    let t = cur.get("temperature_2m")?.as_f64()?;
    let code = cur.get("weather_code").and_then(|v| v.as_f64()).unwrap_or(-1.0) as i64;
    let wind = cur.get("wind_speed_10m").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let rain = rain_soon(&root).map(|h| if h == 0 { " · rain now".to_string() } else { format!(" · rain likely in {h}h") }).unwrap_or_default();
    Some(format!("{name}: {t:.0}\u{b0}C · {} · wind {wind:.0} km/h{rain}", code_text(code)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rain_soon_detected() {
        let b = r#"{"current":{"temperature_2m":28.0,"weather_code":3},"hourly":{"precipitation_probability":[5,10,70,90]}}"#;
        assert!(format_forecast("X", b).unwrap().ends_with("rain likely in 2h"));
        let dry = r#"{"current":{"temperature_2m":28.0},"hourly":{"precipitation_probability":[5,10]}}"#;
        assert!(!format_forecast("X", dry).unwrap().contains("rain"));
    }

    #[test]
    fn parses_geo_and_forecast() {
        let g = r#"{"results":[{"name":"Colombo","latitude":6.93,"longitude":79.85}]}"#;
        assert_eq!(parse_geo(g).unwrap().2, "Colombo");
        assert!(parse_geo(r#"{"results":[{"name":"X","latitude":99,"longitude":0}]}"#).is_none());
        assert!(parse_geo("{}").is_none());
        let f = r#"{"current":{"temperature_2m":27.4,"weather_code":61,"wind_speed_10m":12.0}}"#;
        assert_eq!(format_forecast("Colombo", f).unwrap(), "Colombo: 27\u{b0}C · Rain · wind 12 km/h");
    }
}

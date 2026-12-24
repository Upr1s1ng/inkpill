//! Exchange rates for the command bar ("100 usd to eur").
//!
//! Rates come from frankfurter.dev (European Central Bank data, no API key).
//! Nothing is requested until the user actually types a currency conversion,
//! the table is cached on disk, and it is refreshed at most every 12 hours.
//! The request carries no user data.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, MutexGuard};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::config::app_data_dir;
use crate::json_mini::{self, JsonVal};
use crate::modules::lyrics::winhttp_get;
use crate::util::unix_now;

const HOST: &str = "api.frankfurter.dev";
const PATH: &str = "/v1/latest?base=USD";
const MAX_AGE_SECS: u64 = 12 * 3600;
/// Don't retry a failed fetch more often than this (offline, DNS trouble...).
const RETRY_SECS: u64 = 120;

/// Currencies the ECB publishes (plus the USD base).
pub const CODES: &[&str] = &[
    "USD", "AUD", "BRL", "CAD", "CHF", "CNY", "CZK", "DKK", "EUR", "GBP", "HKD", "HUF", "IDR", "ILS", "INR", "ISK",
    "JPY", "KRW", "MXN", "MYR", "NOK", "NZD", "PHP", "PLN", "RON", "SEK", "SGD", "THB", "TRY", "ZAR",
];

#[derive(Clone, Debug, PartialEq)]
struct Table {
    fetched: u64,
    per_usd: HashMap<String, f64>,
}

struct State {
    table: Option<Table>,
    disk_loaded: bool,
    fetching: bool,
    last_attempt: u64,
}

static STATE: Mutex<State> = Mutex::new(State { table: None, disk_loaded: false, fetching: false, last_attempt: 0 });

fn lock() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn is_currency(code: &str) -> bool {
    CODES.contains(&code)
}

/// Converts between two ISO codes with the cached table, if there is one.
pub fn convert(amount: f64, from: &str, to: &str) -> Option<f64> {
    let mut g = lock();
    load_disk(&mut g);
    convert_with(g.table.as_ref()?, amount, from, to)
}

fn convert_with(t: &Table, amount: f64, from: &str, to: &str) -> Option<f64> {
    let rate = |c: &str| if c == "USD" { Some(1.0) } else { t.per_usd.get(c).copied().filter(|r| *r > 0.0) };
    Some(amount / rate(from)? * rate(to)?)
}

/// Starts a background refresh when the table is missing or older than 12 h.
/// Cheap to call often; posts `msg` to `hwnd` when new rates arrive.
pub fn ensure_fresh(hwnd: isize, msg: u32) {
    let now = unix_now();
    {
        let mut g = lock();
        load_disk(&mut g);
        let fresh = g.table.as_ref().is_some_and(|t| now.saturating_sub(t.fetched) < MAX_AGE_SECS);
        if fresh || g.fetching || now.saturating_sub(g.last_attempt) < RETRY_SECS {
            return;
        }
        g.fetching = true;
        g.last_attempt = now;
    }
    let spawned = std::thread::Builder::new().name("inkpill-rates".into()).spawn(move || {
        let parsed = winhttp_get(HOST, PATH).ok().and_then(|body| parse_response(&body));
        {
            let mut g = lock();
            g.fetching = false;
            if let Some(per_usd) = parsed {
                let table = Table { fetched: unix_now(), per_usd };
                save_disk(&table);
                g.table = Some(table);
            }
        }
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(0));
        }
    });
    if spawned.is_err() {
        lock().fetching = false;
    }
}

/// `{"base":"USD","rates":{"EUR":0.93,...}}` -> code -> rate per 1 USD.
fn parse_response(body: &str) -> Option<HashMap<String, f64>> {
    let root = json_mini::parse(body).ok()?;
    rates_from(root.as_obj()?.get("rates")?.as_obj()?)
}

fn rates_from(rates: &BTreeMap<String, JsonVal>) -> Option<HashMap<String, f64>> {
    let map: HashMap<String, f64> = rates
        .iter()
        .filter_map(|(k, v)| v.as_f64().filter(|r| r.is_finite() && *r > 0.0).map(|r| (k.to_ascii_uppercase(), r)))
        .collect();
    if map.len() >= 5 {
        Some(map)
    } else {
        None
    }
}

fn cache_path() -> std::path::PathBuf {
    app_data_dir().join("rates.json")
}

fn load_disk(st: &mut State) {
    if st.disk_loaded {
        return;
    }
    st.disk_loaded = true;
    if let Ok(raw) = std::fs::read_to_string(cache_path()) {
        st.table = table_from_json(&raw);
    }
}

fn save_disk(t: &Table) {
    let _ = crate::util::write_atomic(cache_path(), table_to_json(t));
}

fn table_to_json(t: &Table) -> String {
    let rates: BTreeMap<String, JsonVal> = t.per_usd.iter().map(|(k, v)| (k.clone(), JsonVal::Num(*v))).collect();
    let mut root = BTreeMap::new();
    root.insert("fetched".to_string(), JsonVal::Num(t.fetched as f64));
    root.insert("rates".to_string(), JsonVal::Obj(rates));
    json_mini::to_string_pretty(&JsonVal::Obj(root))
}

fn table_from_json(raw: &str) -> Option<Table> {
    let root = json_mini::parse(raw).ok()?;
    let obj = root.as_obj()?;
    let fetched = obj.get("fetched")?.as_f64()? as u64;
    let per_usd = rates_from(obj.get("rates")?.as_obj()?)?;
    Some(Table { fetched, per_usd })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"amount":1.0,"base":"USD","date":"2026-12-17","rates":{"AUD":1.5527,"EUR":0.93362,"GBP":0.78282,"JPY":161.19,"INR":92.3}}"#;

    #[test]
    fn parses_the_api_response() {
        let m = parse_response(SAMPLE).unwrap();
        assert_eq!(m["EUR"], 0.93362);
        assert_eq!(m.len(), 5);
    }

    #[test]
    fn rejects_garbage_and_tiny_tables() {
        assert!(parse_response("<html>502</html>").is_none());
        assert!(parse_response(r#"{"rates":{"EUR":0.9}}"#).is_none());
        assert!(parse_response(r#"{"rates":{"EUR":0,"GBP":-1,"JPY":1,"INR":1,"AUD":1,"CAD":1}}"#).is_none());
    }

    #[test]
    fn converts_through_usd() {
        let t = Table { fetched: 1, per_usd: parse_response(SAMPLE).unwrap() };
        let usd_eur = convert_with(&t, 100.0, "USD", "EUR").unwrap();
        assert!((usd_eur - 93.362).abs() < 1e-9);
        // Cross rate: 100 EUR -> GBP = 100 / 0.93362 * 0.78282
        let eur_gbp = convert_with(&t, 100.0, "EUR", "GBP").unwrap();
        assert!((eur_gbp - 100.0 / 0.93362 * 0.78282).abs() < 1e-9);
        assert_eq!(convert_with(&t, 5.0, "USD", "USD"), Some(5.0));
        assert!(convert_with(&t, 5.0, "USD", "XXX").is_none());
    }

    #[test]
    fn cache_round_trips() {
        let t = Table { fetched: 1_700_000_000, per_usd: parse_response(SAMPLE).unwrap() };
        let back = table_from_json(&table_to_json(&t)).unwrap();
        assert_eq!(back, t);
    }

    #[test]
    fn code_list_has_the_majors() {
        for c in ["USD", "EUR", "GBP", "JPY", "INR"] {
            assert!(is_currency(c));
        }
        assert!(!is_currency("MIN"));
    }
}

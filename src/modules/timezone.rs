//! Time zones for the calendar: Windows' own zone data, or offset changes read from the file.

use windows::core::{s, w, HSTRING};
use windows::Win32::Foundation::{FreeLibrary, SYSTEMTIME};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY};
use windows::Win32::System::Time::{
    GetDynamicTimeZoneInformation, SystemTimeToTzSpecificLocalTimeEx,
    TzSpecificLocalTimeToSystemTimeEx, DYNAMIC_TIME_ZONE_INFORMATION,
};

use crate::modules::cmdtools::{civil_from_days, days_from_civil};

/// From this wall-clock time on, local time is `offset` seconds ahead of UTC.
pub struct Phase {
    pub from: i64,
    pub offset: i64,
}

pub enum Zone {
    Fixed(i64),
    Windows(Box<DYNAMIC_TIME_ZONE_INFORMATION>),
    Phases(Vec<Phase>),
}

impl From<i64> for Zone {
    fn from(offset: i64) -> Self {
        Zone::Fixed(offset)
    }
}

fn to_system(secs: i64) -> SYSTEMTIME {
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let s = secs.rem_euclid(86_400);
    SYSTEMTIME {
        wYear: y.clamp(1601, 30_000) as u16,
        wMonth: m as u16,
        wDay: d as u16,
        wHour: (s / 3600) as u16,
        wMinute: (s / 60 % 60) as u16,
        wSecond: (s % 60) as u16,
        ..Default::default()
    }
}

fn from_system(t: &SYSTEMTIME) -> i64 {
    days_from_civil(t.wYear as i64, t.wMonth as i64, t.wDay as i64) * 86_400
        + t.wHour as i64 * 3600
        + t.wMinute as i64 * 60
        + t.wSecond as i64
}

impl Zone {
    pub fn fixed(offset: i64) -> Self {
        Zone::Fixed(offset)
    }

    pub fn from_phases(mut p: Vec<Phase>) -> Self {
        p.sort_by_key(|p| p.from);
        Zone::Phases(p)
    }

    /// The zone this PC is set to.
    pub fn local() -> Self {
        let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
        unsafe { GetDynamicTimeZoneInformation(&mut z) };
        Zone::Windows(Box::new(z))
    }

    /// Looks up a Windows name ("Eastern Standard Time") or an IANA one ("America/New_York").
    pub fn named(id: &str) -> Option<Self> {
        if matches!(id, "UTC" | "GMT" | "Etc/UTC" | "Etc/GMT") {
            return Some(Zone::Fixed(0));
        }
        windows_zone(id)
            .or_else(|| windows_zone(&windows_name(id)?))
            .map(|z| Zone::Windows(Box::new(z)))
    }

    pub fn to_utc(&self, wall: i64) -> i64 {
        match self {
            Zone::Fixed(o) => wall - o,
            Zone::Phases(p) => {
                wall - p
                    .iter()
                    .rev()
                    .find(|p| p.from <= wall)
                    .or(p.first())
                    .map_or(0, |p| p.offset)
            }
            Zone::Windows(z) => {
                let mut out = SYSTEMTIME::default();
                match unsafe {
                    TzSpecificLocalTimeToSystemTimeEx(Some(&**z), &to_system(wall), &mut out)
                } {
                    Ok(()) => from_system(&out),
                    Err(_) => wall + z.Bias as i64 * 60,
                }
            }
        }
    }

    pub fn to_local(&self, utc: i64) -> i64 {
        match self {
            Zone::Fixed(o) => utc + o,
            Zone::Phases(p) => {
                utc + p
                    .iter()
                    .rev()
                    .find(|p| p.from - p.offset <= utc)
                    .or(p.first())
                    .map_or(0, |p| p.offset)
            }
            Zone::Windows(z) => {
                let mut out = SYSTEMTIME::default();
                match unsafe {
                    SystemTimeToTzSpecificLocalTimeEx(Some(&**z), &to_system(utc), &mut out)
                } {
                    Ok(()) => from_system(&out),
                    Err(_) => utc - z.Bias as i64 * 60,
                }
            }
        }
    }
}

/// Reads a zone by its Windows name. `EnumDynamicTimeZoneInformation` gives the same data but takes
/// a quarter of a second to go through them all.
fn windows_zone(name: &str) -> Option<DYNAMIC_TIME_ZONE_INFORMATION> {
    /// `TZI` as Windows stores it (REG_TZI_FORMAT).
    #[repr(C)]
    #[derive(Default)]
    struct Tzi {
        bias: i32,
        standard_bias: i32,
        daylight_bias: i32,
        standard: SYSTEMTIME,
        daylight: SYSTEMTIME,
    }
    let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
    let key: Vec<u16> = name.encode_utf16().collect();
    if key.is_empty() || key.len() >= z.TimeZoneKeyName.len() || name.contains(['\\', '\0']) {
        return None;
    }
    let path = HSTRING::from(format!(
        "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Time Zones\\{name}"
    ));
    let mut t = Tzi::default();
    let mut size = std::mem::size_of::<Tzi>() as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &path,
            w!("TZI"),
            RRF_RT_REG_BINARY,
            None,
            Some(&mut t as *mut _ as *mut _),
            Some(&mut size),
        )
    };
    if r.is_err() || size as usize != std::mem::size_of::<Tzi>() {
        return None;
    }
    (z.Bias, z.StandardBias, z.DaylightBias) = (t.bias, t.standard_bias, t.daylight_bias);
    (z.StandardDate, z.DaylightDate) = (t.standard, t.daylight);
    // With the name set, Windows also applies the rules of earlier and later years.
    z.TimeZoneKeyName[..key.len()].copy_from_slice(&key);
    Some(z)
}

/// IANA name to Windows name, asked from the ICU library that comes with Windows 10 1903 and later.
/// It is large, so it is loaded only for this question.
fn windows_name(iana: &str) -> Option<String> {
    type GetWindowsId = unsafe extern "C" fn(*const u16, i32, *mut u16, i32, *mut i32) -> i32;
    let id: Vec<u16> = iana.encode_utf16().collect();
    let mut out = [0u16; 128];
    let mut status = 0i32;
    let len = unsafe {
        let lib = LoadLibraryExW(w!("icu.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let len = GetProcAddress(lib, s!("ucal_getWindowsTimeZoneID")).map(|f| {
            let f: GetWindowsId = std::mem::transmute(f);
            f(
                id.as_ptr(),
                id.len() as i32,
                out.as_mut_ptr(),
                out.len() as i32,
                &mut status,
            )
        });
        let _ = FreeLibrary(lib);
        len?
    };
    (status <= 0 && len > 0)
        .then(|| String::from_utf16_lossy(&out[..(len as usize).min(out.len())]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i64, m: i64, d: i64, h: i64) -> i64 {
        days_from_civil(y, m, d) * 86_400 + h * 3600
    }

    #[test]
    fn zones_by_either_name_follow_the_seasons() {
        for id in ["Europe/Paris", "Romance Standard Time"] {
            let z = Zone::named(id).unwrap();
            assert_eq!(z.to_utc(at(2027, 1, 12, 9)), at(2027, 1, 12, 8), "{id}");
            assert_eq!(z.to_utc(at(2027, 7, 12, 9)), at(2027, 7, 12, 7), "{id}");
            assert_eq!(z.to_local(at(2027, 7, 12, 7)), at(2027, 7, 12, 9), "{id}");
        }
        // Half-hour zone without summer time.
        assert_eq!(
            Zone::named("Asia/Colombo")
                .unwrap()
                .to_utc(at(2027, 1, 12, 9)),
            at(2027, 1, 12, 3) + 1800
        );
    }

    #[test]
    fn unknown_names_are_refused() {
        for id in ["", "Nope/Nope", "..\\Time Zones", "a\0b", &"x".repeat(300)] {
            assert!(Zone::named(id).is_none(), "{id}");
        }
    }
}

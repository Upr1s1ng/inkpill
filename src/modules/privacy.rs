//! Microphone / camera in-use detection (like the iOS orange and green dots).
//! Windows records per-app sensor use under CapabilityAccessManager\ConsentStore:
//! an app is currently using the sensor when LastUsedTimeStart > 0 and LastUsedTimeStop == 0.

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
};

const BASE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SensorUse {
    pub mic: bool,
    pub camera: bool,
}

pub fn sensors_in_use() -> SensorUse {
    SensorUse { mic: capability_in_use("microphone"), camera: capability_in_use("webcam") }
}

fn open(parent: HKEY, path: &str) -> Option<HKEY> {
    let mut k = HKEY::default();
    let p = HSTRING::from(path);
    unsafe { RegOpenKeyExW(parent, PCWSTR(p.as_ptr()), Some(0), KEY_READ, &mut k).is_ok().then_some(k) }
}

fn read_u64(key: HKEY, name: &str) -> u64 {
    let n = HSTRING::from(name);
    let mut v = 0u64;
    let mut sz = 8u32;
    unsafe {
        let _ = RegQueryValueExW(key, PCWSTR(n.as_ptr()), None, None, Some(&mut v as *mut u64 as *mut u8), Some(&mut sz));
    }
    v
}

/// Calls `f` with each direct subkey; stops early when `f` returns true.
fn any_subkey(key: HKEY, f: &mut dyn FnMut(HKEY, &str) -> bool) -> bool {
    let mut i = 0u32;
    loop {
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let r = unsafe { RegEnumKeyExW(key, i, Some(windows::core::PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None) };
        if r.is_err() {
            return false;
        }
        i += 1;
        let name = String::from_utf16_lossy(&buf[..len as usize]);
        if let Some(sub) = open(key, &name) {
            let hit = f(sub, &name);
            unsafe {
                let _ = RegCloseKey(sub);
            }
            if hit {
                return true;
            }
        }
        if i > 512 {
            return false;
        }
    }
}

fn active(key: HKEY) -> bool {
    read_u64(key, "LastUsedTimeStart") > 0 && read_u64(key, "LastUsedTimeStop") == 0
}

fn capability_in_use(cap: &str) -> bool {
    let Some(root) = open(HKEY_CURRENT_USER, &format!(r"{BASE}\{cap}")) else {
        return false;
    };
    let hit = any_subkey(root, &mut |k, name| {
        if name.eq_ignore_ascii_case("NonPackaged") {
            any_subkey(k, &mut |app, _| active(app))
        } else {
            active(k)
        }
    });
    unsafe {
        let _ = RegCloseKey(root);
    }
    hit
}

//! Window switcher for the command bar: `win chrome` lists visible top-level windows whose
//! title contains the text; Enter brings the best match to the front.

use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow,
    ShowWindow, GWL_EXSTYLE, SW_RESTORE, WS_EX_TOOLWINDOW,
};

unsafe extern "system" fn collect(h: HWND, lp: LPARAM) -> BOOL {
    let out = unsafe { &mut *(lp.0 as *mut Vec<(isize, String)>) };
    unsafe {
        if !IsWindowVisible(h).as_bool() || GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
            return BOOL(1);
        }
        // Store apps keep hidden windows around that count as visible.
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if cloaked != 0 || pid == std::process::id() {
            return BOOL(1);
        }
        let n = GetWindowTextLengthW(h);
        if n > 0 {
            let mut buf = vec![0u16; n as usize + 1];
            let got = GetWindowTextW(h, &mut buf) as usize;
            out.push((h.0 as isize, String::from_utf16_lossy(&buf[..got])));
        }
    }
    BOOL(1)
}

pub fn list() -> Vec<(isize, String)> {
    let mut v: Vec<(isize, String)> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut v as *mut _ as isize));
    }
    v.retain(|(_, t)| t != "Program Manager");
    v
}

pub fn filter(all: &[(isize, String)], q: &str) -> Option<(isize, String)> {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    all.iter().find(|(_, t)| t.to_lowercase().contains(&q)).cloned()
}

pub fn focus(h: isize) -> bool {
    let h = HWND(h as *mut _);
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h).as_bool()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_case_insensitively() {
        let v = vec![(1, "Inbox - Mail".to_string()), (2, "Notes".to_string())];
        assert_eq!(filter(&v, "mail").unwrap().0, 1);
        assert!(filter(&v, "").is_none());
        assert!(filter(&v, "zzz").is_none());
    }
}

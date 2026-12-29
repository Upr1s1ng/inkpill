//! Tray icon and menu, the app icon, chime and autostart.

use super::*;
use windows::core::HSTRING;

impl WindowInner {
    pub(super) fn add_tray_icon(&mut self) {
        if offscreen() {
            return;
        }
        unsafe {
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: WM_TRAY,
                hIcon: self.tray_icon,
                ..Default::default()
            };
            let tip: Vec<u16> = "Inkpill".encode_utf16().collect();
            nid.szTip[..tip.len()].copy_from_slice(&tip);
            self.tray_added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        }
    }

    pub(super) fn remove_tray_icon(&mut self) {
        if !self.tray_added {
            return;
        }
        unsafe {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: 1,
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            self.tray_added = false;
        }
    }

    pub(super) fn show_tray_menu(&self) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };
            let keys = |i| crate::hotkeys::combo(&self.cfg, i).short();
            let toggle = HSTRING::from(format!("Open / close\t{}", keys(crate::hotkeys::EXPAND)));
            let hide = HSTRING::from(format!("Hide Inkpill\t{}", keys(crate::hotkeys::HIDE)));
            let _ = AppendMenuW(menu, MF_STRING, IDM_TOGGLE, &toggle);
            let _ = AppendMenuW(menu, MF_STRING, IDM_SETTINGS, w!("Settings"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(
                menu,
                MF_STRING | check(self.sm.manual_hidden),
                IDM_HIDE,
                &hide,
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING | check(self.autostart),
                IDM_AUTOSTART,
                w!("Start with Windows"),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING | check(self.cfg.exclude_from_capture),
                IDM_PRIVACY,
                w!("Hide from screen capture"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, IDM_EXIT, w!("Quit Inkpill"));
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            // TPM_RETURNCMD: the window state is borrowed right now, so re-post the
            // choice instead of letting the menu send WM_COMMAND into a busy wndproc.
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                pt.x,
                pt.y,
                Some(0),
                self.hwnd,
                None,
            );
            let _ = PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            if cmd.0 != 0 {
                let _ = PostMessageW(
                    Some(self.hwnd),
                    WM_COMMAND,
                    WPARAM(cmd.0 as usize),
                    LPARAM(0),
                );
            }
        }
    }
}

/// Builds the tray/window icon at runtime: a white pill with two "eyes".
pub(super) fn make_app_icon() -> HICON {
    // The app icon linked into the exe (assets/icon.res); the drawn pill below is the fallback.
    unsafe {
        if let Ok(h) = windows::Win32::System::LibraryLoader::GetModuleHandleW(None) {
            if let Ok(icon) = windows::Win32::UI::WindowsAndMessaging::LoadIconW(
                Some(h.into()),
                windows::core::PCWSTR(std::ptr::dangling::<u16>()),
            ) {
                return icon;
            }
        }
    }
    const S: i32 = 32;
    let mut px = vec![0u32; (S * S) as usize];
    let (cx, cy, hw, hh) = (16.0f32, 16.0f32, 14.0f32, 7.5f32);
    for y in 0..S {
        for x in 0..S {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            // Signed distance to a capsule
            let qx = ((fx - cx).abs() - (hw - hh)).max(0.0);
            let qy = (fy - cy).abs();
            let d = (qx * qx + qy * qy).sqrt() - hh;
            let mut a = (0.5 - d).clamp(0.0, 1.0);
            // Eyes (cut out)
            for ex in [11.5f32, 20.5] {
                let de = ((fx - ex).powi(2) / 4.0 + (fy - cy).powi(2) / 9.0).sqrt() - 1.0;
                a *= (de * 2.0 + 0.5).clamp(0.0, 1.0);
            }
            let v = (a * 255.0) as u32;
            px[(y * S + x) as usize] = (v << 24) | (v << 16) | (v << 8) | v;
        }
    }
    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: S,
                biHeight: -S,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(color) = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            return HICON::default();
        };
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u32, px.len());
        let mask_bits = vec![0u8; (S * S / 8) as usize];
        let mask = CreateBitmap(S, S, 1, 1, Some(mask_bits.as_ptr() as *const _));
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(HGDIOBJ(color.0));
        let _ = DeleteObject(HGDIOBJ(mask.0));
        icon
    }
}

pub(super) fn play_chime() {
    unsafe {
        let _ = windows::Win32::Media::Audio::PlaySoundW(
            w!("Notification.Default"),
            None,
            windows::Win32::Media::Audio::SND_ALIAS | windows::Win32::Media::Audio::SND_ASYNC,
        );
    }
}

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

fn has_run_value(path: PCWSTR, name: PCWSTR) -> bool {
    unsafe {
        let mut key = Default::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            path,
            Some(0),
            KEY_READ,
            &mut key,
        )
        .is_err()
        {
            return false;
        }
        let ok = RegQueryValueExW(key, name, None, None, None, None).is_ok();
        let _ = RegCloseKey(key);
        ok
    }
}

pub(super) fn is_autostart_enabled() -> bool {
    has_run_value(RUN, w!("Inkpill"))
}

pub(super) fn toggle_autostart() {
    set_autostart(RUN, !is_autostart_enabled());
}

fn set_autostart(path: PCWSTR, on: bool) {
    unsafe {
        let mut key = Default::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            path,
            Some(0),
            KEY_READ | KEY_WRITE,
            &mut key,
        )
        .is_err()
        {
            return;
        }
        if !on {
            let _ = RegDeleteValueW(key, w!("Inkpill"));
        } else if let Ok(exe) = std::env::current_exe() {
            let val = format!("\"{}\"", exe.display());
            let wide: Vec<u16> = val.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            let _ = RegSetValueExW(key, w!("Inkpill"), Some(0), REG_SZ, Some(bytes));
        }
        for old in crate::legacy::RUN_VALUES {
            let _ = RegDeleteValueW(key, old);
        }
        let _ = RegCloseKey(key);
    }
}

/// Autostart set up under an old name moves to the new name and program file.
pub(super) fn carry_over_autostart() {
    move_autostart(RUN);
}

fn move_autostart(path: PCWSTR) {
    if crate::legacy::RUN_VALUES.iter().any(|v| has_run_value(path, *v)) {
        set_autostart(path, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{RegCreateKeyW, RegDeleteTreeW};

    #[test]
    fn autostart_moves_to_the_new_name() {
        let path = w!("Software\\InkpillAutostartTest");
        unsafe {
            let mut key = Default::default();
            assert!(RegCreateKeyW(HKEY_CURRENT_USER, path, &mut key).is_ok());
            move_autostart(path);
            assert!(!has_run_value(path, w!("Inkpill")), "stays off when it was off");
            for v in crate::legacy::RUN_VALUES {
                let _ = RegSetValueExW(key, v, Some(0), REG_SZ, Some(&[b'x', 0, 0, 0]));
            }
            move_autostart(path);
            assert!(has_run_value(path, w!("Inkpill")));
            assert!(crate::legacy::RUN_VALUES.iter().all(|v| !has_run_value(path, *v)));
            set_autostart(path, false);
            assert!(!has_run_value(path, w!("Inkpill")));
            let _ = RegCloseKey(key);
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, path);
        }
    }
}

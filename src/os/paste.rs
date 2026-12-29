//! Click to paste: hands the keyboard back to the window the user was in and presses Ctrl+V there.
//! Keys are only sent after a click on a clip, and only while that very window is in front.

use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId,
};

/// What pressing Ctrl+V in a window would do.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Target {
    Ready,
    /// Nothing there takes text: the desktop, the taskbar or ourselves.
    Nowhere,
    /// Windows drops keys sent to a program with more rights.
    Elevated,
}

fn judge(class: &str, ours: bool, elevated: bool, we_elevated: bool) -> Target {
    if class.is_empty()
        || ours
        || matches!(
            class,
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        )
    {
        Target::Nowhere
    } else if elevated && !we_elevated {
        Target::Elevated
    } else {
        Target::Ready
    }
}

fn elevated(process: HANDLE) -> Option<bool> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let mut t = TOKEN_ELEVATION::default();
        let mut len = 0;
        let size = std::mem::size_of::<TOKEN_ELEVATION>() as u32;
        let r = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut t as *mut _ as *mut _),
            size,
            &mut len,
        );
        let _ = CloseHandle(token);
        r.ok()?;
        Some(t.TokenIsElevated != 0)
    }
}

pub fn look_at(hwnd: HWND) -> Target {
    unsafe {
        let mut buf = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut buf).max(0) as usize;
        let class = String::from_utf16_lossy(&buf[..len]);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let high = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(p) => {
                let r = elevated(p);
                let _ = CloseHandle(p);
                // A program that will not even tell has more rights than we do.
                r.unwrap_or(true)
            }
            Err(_) => true,
        };
        judge(
            &class,
            pid == std::process::id(),
            high,
            elevated(GetCurrentProcess()).unwrap_or(false),
        )
    }
}

/// Presses Ctrl+V as soon as `target` is in front; gives up quietly after half a second.
pub fn into(target: HWND) {
    let target = target.0 as isize;
    std::thread::spawn(move || {
        for _ in 0..12 {
            // The window needs a moment to take the keyboard back.
            std::thread::sleep(Duration::from_millis(40));
            let front = unsafe { GetForegroundWindow() }.0 as isize == target;
            // With another key held down it would be a different shortcut.
            let held = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
                .iter()
                .any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0);
            if front && !held {
                press_ctrl_v();
                return;
            }
        }
    });
}

fn press_ctrl_v() {
    let key = |vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let down = KEYBD_EVENT_FLAGS(0);
    let keys = [
        key(VK_CONTROL, down),
        key(VK_V, down),
        key(VK_V, KEYEVENTF_KEYUP),
        key(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    unsafe {
        SendInput(&keys, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Is Shift down right now? The island never has the keyboard, so window messages do not say.
pub fn shift_down() -> bool {
    unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) < 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_only_go_where_they_can_land() {
        assert_eq!(judge("Notepad", false, false, false), Target::Ready);
        assert_eq!(judge("Notepad", false, true, false), Target::Elevated);
        assert_eq!(judge("Notepad", false, true, true), Target::Ready);
        assert_eq!(judge("Notepad", true, false, false), Target::Nowhere);
        assert_eq!(judge("Progman", false, false, false), Target::Nowhere);
        assert_eq!(judge("", false, false, false), Target::Nowhere);
    }

    #[test]
    fn looking_at_no_window_is_safe() {
        assert_eq!(look_at(HWND::default()), Target::Nowhere);
    }
}

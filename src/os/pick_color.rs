//! `pick` in the command bar: a see-through sheet over every display takes one click, and the colour
//! under it is reported. Right-click (or 20 s without a click) cancels.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC, CLR_INVALID};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics, LoadCursorW,
    PostQuitMessage, RegisterClassExW, SetLayeredWindowAttributes, SetTimer, ShowWindow, IDC_CROSS, LWA_ALPHA, MSG,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_HIDE, SW_SHOWNOACTIVATE, WM_DESTROY,
    WM_LBUTTONUP, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::modules::jobs::{finish, JobDone};

static OPEN: AtomicBool = AtomicBool::new(false);

pub fn start() {
    if OPEN.swap(true, Relaxed) {
        return;
    }
    let spawned = std::thread::Builder::new().name("inkpill-pick".into()).spawn(|| {
        let _ = unsafe { run() };
        OPEN.store(false, Relaxed);
    });
    if spawned.is_err() {
        OPEN.store(false, Relaxed);
    }
}

unsafe fn run() -> windows::core::Result<()> {
    let hinst = GetModuleHandleW(None)?;
    let class = w!("InkpillPickWindow");
    RegisterClassExW(&WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(proc),
        hInstance: hinst.into(),
        hCursor: LoadCursorW(None, IDC_CROSS)?,
        lpszClassName: class,
        ..Default::default()
    });
    let m = |i| GetSystemMetrics(i);
    let hwnd = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        class,
        w!("Inkpill colour picker"),
        WS_POPUP,
        m(SM_XVIRTUALSCREEN),
        m(SM_YVIRTUALSCREEN),
        m(SM_CXVIRTUALSCREEN),
        m(SM_CYVIRTUALSCREEN),
        None,
        None,
        Some(hinst.into()),
        None,
    )?;
    // Alpha 1 of 255: invisible, but it still receives the click.
    SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA)?;
    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    SetTimer(Some(hwnd), 1, 20_000, None);
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        DispatchMessageW(&msg);
    }
    Ok(())
}

/// GDI's 0x00BBGGRR to 0xRRGGBB.
fn rgb(c: u32) -> u32 {
    (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16) & 0xFF
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONUP => {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            // Take the sheet away first so it cannot tint the pixel.
            let _ = ShowWindow(hwnd, SW_HIDE);
            let _ = DwmFlush();
            let _ = DwmFlush();
            let dc = GetDC(None);
            let c = GetPixel(dc, p.x, p.y);
            ReleaseDC(None, dc);
            if c.0 != CLR_INVALID {
                finish(JobDone::Color(rgb(c.0)));
            }
            let _ = DestroyWindow(hwnd);
        }
        WM_RBUTTONUP | WM_TIMER => {
            let _ = DestroyWindow(hwnd);
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn channel_order() {
        assert_eq!(super::rgb(0x00_33_22_11), 0x11_22_33);
    }
}

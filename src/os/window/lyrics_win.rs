//! Full-screen lyrics: one black window over the island's display with the song's lines, the sung
//! one large in the middle. Click a line to jump there; Esc, a click beside the text or the end
//! of the music's session closes it.

use super::*;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, ShowWindow, SW_SHOW, WINDOW_EX_STYLE, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_PAINT, WM_TIMER,
};

const TIMER_BIG: usize = 78;

impl WindowInner {
    pub(super) fn open_big_lyrics(&mut self) {
        if self.big_hwnd.is_some() {
            return;
        }
        unsafe {
            let Ok(hinst) = GetModuleHandleW(None) else { return };
            let class = w!("InkpillLyricsWindow");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(big_wndproc),
                hInstance: hinst.into(),
                hIcon: self.tray_icon,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassExW(&wc);
            let m = self.mon_rect;
            let (ww, wh) = (m.right - m.left, m.bottom - m.top);
            let x = if offscreen() { -30_000 } else { m.left };
            let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("Inkpill Lyrics"), WS_POPUP, x, m.top, ww, wh, None, None, Some(hinst.into()), None)
            else {
                return;
            };
            // A whole screen of pixels is the one place where the graphics card is worth its memory.
            let Ok(d) = D2dRenderer::new_gpu(h, ww as u32, wh as u32, self.dpi) else {
                let _ = DestroyWindow(h);
                return;
            };
            self.big_hwnd = Some(h);
            self.big_d2d = Some(d);
            SetTimer(Some(h), TIMER_BIG, 33, None);
            let _ = ShowWindow(h, if offscreen() { SW_SHOWNOACTIVATE } else { SW_SHOW });
            take_foreground(h);
            self.paint_big();
        }
    }

    fn paint_big(&mut self) {
        let (Some(h), Some(d2d)) = (self.big_hwnd, self.big_d2d.as_ref()) else { return };
        if !self.media_snap.has_track() {
            unsafe {
                let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            return;
        }
        let m = self.mon_rect;
        let s = self.dpi / 96.0;
        let size = ((m.right - m.left) as f32 / s, (m.bottom - m.top) as f32 / s);
        let (r, g, b) = self.accent_rgb();
        d2d.begin_draw();
        crate::ui::shell::draw_big_lyrics(d2d, &self.media_snap, &self.lyrics_res, rgba(r, g, b, 1.0), size, &mut self.big_hits);
        if let Err(true) = d2d.end_draw() {
            if let Some(d) = self.big_d2d.as_mut() {
                d.recreate();
            }
        }
    }
}

unsafe extern "system" fn big_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        _ => {}
    }
    let rc = ACTIVE_WINDOW.with(|s| s.borrow().clone());
    if let Some(mut w) = rc.as_ref().and_then(|rc| rc.try_borrow_mut().ok()) {
        let s = w.dpi / 96.0;
        let at = (((lparam.0 & 0xFFFF) as i16) as f32 / s, (((lparam.0 >> 16) & 0xFFFF) as i16) as f32 / s);
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                w.paint_big();
                let _ = EndPaint(hwnd, &ps);
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_BIG => {
                w.paint_big();
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                w.big_hits.mouse = Some(at);
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                match w.big_hits.hit_test(at.0, at.1) {
                    Some(a) => w.handle_action(a),
                    None => {
                        // The borrow must be gone before WM_DESTROY arrives.
                        drop(w);
                        let _ = DestroyWindow(hwnd);
                    }
                }
                return LRESULT(0);
            }
            WM_KEYDOWN if wparam.0 == VK_SPACE.0 as usize => {
                w.handle_action(UiAction::MediaTogglePlay);
                return LRESULT(0);
            }
            WM_DESTROY => {
                let _ = KillTimer(Some(hwnd), TIMER_BIG);
                w.big_hwnd = None;
                w.big_d2d = None;
                return LRESULT(0);
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

//! The standalone Settings window: the same settings page the island used to host, in a normal
//! window of its own (own title bar, taskbar-less, dark). It draws with its own Direct2D target
//! and routes clicks through `WindowInner::handle_action`, so every setting behaves the same.

use super::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GetClientRect, IsWindow, WINDOW_EX_STYLE, IsIconic, ShowWindow, SW_RESTORE, SW_SHOW, WM_CLOSE, WM_DESTROY,
    WM_ERASEBKGND, WM_KEYDOWN, WM_KILLFOCUS, WM_SYSCHAR, WM_SYSKEYDOWN, WM_MOUSEWHEEL, WM_PAINT, WM_SIZE, WM_TIMER, WS_CAPTION, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
};

/// Client size in DIPs.
const SET_W: f32 = crate::ui::shell::SETTINGS_W;
const SET_H: f32 = crate::ui::shell::SETTINGS_H;
const TIMER_SETTINGS: usize = 77;

impl WindowInner {
    /// Step 1-3 of the setup, or its end with 0.
    pub(super) fn go_to_setup(&mut self, step: u8) {
        if step > 0 {
            self.live_info.setup = step.min(3);
            self.live_info.find.clear();
            self.settings_scroll = 0;
            self.settings_hits.nav = None;
        } else if let Some(h) = self.settings_hwnd {
            // Not right here: closing it needs what is borrowed for this click.
            let _ = unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
    }

    /// The first run. The window comes up without taking the keyboard from anybody.
    pub(super) fn open_setup(&mut self) {
        self.live_info.setup = 1;
        self.show_settings_window(false);
    }

    fn setup_ended(&mut self) {
        if std::mem::take(&mut self.live_info.setup) == 0 {
            return;
        }
        let keys = crate::hotkeys::combo(&self.cfg, crate::hotkeys::SEARCH).text();
        let how = if self.cfg.open_click { "Click the island to open it" } else { "Rest the pointer on the island to open it" };
        let cfg = self.cfg.clone();
        self.sm.show_peek(PeekKind::Info, "All set", format!("{}\n{}: {keys}", crate::i18n::tr(how), crate::i18n::tr("Search")), &cfg);
        self.tick();
    }

    pub(super) fn open_settings_window(&mut self) {
        self.show_settings_window(true);
    }

    fn show_settings_window(&mut self, activate: bool) {
        unsafe {
            if let Some(h) = self.settings_hwnd {
                if IsWindow(Some(h)).as_bool() {
                    self.bind_hotkeys();
                    let _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW });
                    take_foreground(h);
                    return;
                }
                self.settings_hwnd = None;
                self.settings_d2d = None;
            }
            let Ok(hinst) = GetModuleHandleW(None) else { return };
            let class = w!("InkpillSettingsWindow");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(settings_wndproc),
                hInstance: hinst.into(),
                hIcon: self.tray_icon,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassExW(&wc);
            let dpi = self.dpi.max(96.0);
            let s = dpi / 96.0;
            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let mut rc = RECT { left: 0, top: 0, right: (SET_W * s) as i32, bottom: (SET_H * s) as i32 };
            let _ = AdjustWindowRectExForDpi(&mut rc, style, false, WINDOW_EX_STYLE(0), dpi as u32);
            let (ow, oh) = (rc.right - rc.left, rc.bottom - rc.top);
            let m = self.mon_rect;
            let x = m.left + ((m.right - m.left) - ow) / 2;
            let y = (m.top + ((m.bottom - m.top) - oh) / 2).max(m.top);
            let x = if offscreen() { -30_000 } else { x };
            let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("Inkpill Settings"), style, x, y, ow, oh, None, None, Some(hinst.into()), None) else {
                return;
            };
            let dark = 1i32;
            let _ = DwmSetWindowAttribute(h, DWMWINDOWATTRIBUTE(20), &dark as *const i32 as *const _, 4);
            self.settings_hwnd = Some(h);
            self.live_info.find.clear();
            self.settings_hits.nav = None;
            let dpi_w = GetDpiForWindow(h).max(96) as f32;
            if let Ok(d) = D2dRenderer::new(h, (SET_W * dpi_w / 96.0) as u32, (SET_H * dpi_w / 96.0) as u32, dpi_w) {
                self.settings_d2d = Some(d);
            }
            // Another app may have taken or freed a shortcut since the start.
            self.bind_hotkeys();
            SetTimer(Some(h), TIMER_SETTINGS, 400, None);
            let _ = ShowWindow(h, if offscreen() || !activate { SW_SHOWNOACTIVATE } else { SW_SHOW });
            if activate {
                take_foreground(h);
            }
            self.paint_settings();
        }
    }

    pub(super) fn paint_settings(&mut self) {
        let Some(h) = self.settings_hwnd else { return };
        if self.settings_d2d.is_none() || unsafe { IsIconic(h).as_bool() } {
            return;
        }
        let f = self.frame();
        let mut hits = std::mem::take(&mut self.settings_hits);
        // The pictures belong to the island's renderer.
        let data = ShellData {
            art: None,
            prev_art: None,
            shot: None,
            accent: rgba(132, 118, 255, 1.0),
            scroll: self.settings_scroll,
            ..self.shell_data(&f, &[])
        };
        let Some(d2d) = self.settings_d2d.as_ref() else { return };
        d2d.begin_draw();
        draw_settings_window(d2d, &self.cfg, &data, SET_W, SET_H, &mut hits);
        drop(data);
        self.settings_hits = hits;
        let d2d = self.settings_d2d.as_ref().unwrap();
        let over = self.settings_scroll > self.settings_hits.scroll_max;
        if over {
            self.settings_scroll = self.settings_hits.scroll_max;
        }
        if let Err(true) = d2d.end_draw() {
            if let Some(d) = self.settings_d2d.as_mut() {
                d.recreate();
            }
        }
    }

    /// Tab / arrows move the ring, Enter or Space presses what it is on.
    fn settings_key(&mut self, vk: u16) {
        use crate::ui::shell::NavItem;
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_DOWN, VK_SHIFT, VK_TAB, VK_UP};
        let items = self.settings_hits.nav_items();
        let cur = self.settings_hits.nav.filter(|i| *i < items.len());
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        if vk == VK_TAB.0 || vk == VK_DOWN.0 || vk == VK_UP.0 {
            let back = if vk == VK_TAB.0 { shift } else { vk == VK_UP.0 };
            // Walking off the end of the view scrolls it before the ring wraps around.
            let edge = cur == Some(if back { 0 } else { items.len().saturating_sub(1) });
            let max = self.settings_hits.scroll_max;
            if edge && (if back { self.settings_scroll > 0 } else { self.settings_scroll < max }) {
                self.settings_scroll =
                    if back { self.settings_scroll.saturating_sub(280) } else { (self.settings_scroll + 280).min(max) };
                self.paint_settings();
                let n = self.settings_hits.nav_items().len();
                self.settings_hits.nav = cur.map(|c| c.min(n.saturating_sub(1)));
            } else {
                self.settings_hits.nav = input::step_focus(cur, items.len(), back);
            }
        } else if vk == VK_RETURN.0 || (vk == VK_SPACE.0 && self.live_info.find.is_empty()) {
            if let Some(NavItem::Act(a)) = cur.map(|i| items[i].1) {
                self.handle_action(a);
            }
        } else {
            return;
        }
        self.paint_settings();
        if let (Some(h), Some(t)) = (self.settings_hwnd, self.settings_hits.nav_label()) {
            crate::os::accessibility::announce(h, &t);
        }
    }

    /// A key went down while a shortcut is being recorded.
    fn record_key(&mut self, vk: u16) {
        use crate::hotkeys::{press, Press, ALT, CTRL, SHIFT, WIN};
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT};
        let Some(i) = self.live_info.key_rec else { return };
        let down = |v: VIRTUAL_KEY| unsafe { GetKeyState(v.0 as i32) } < 0;
        let mods = [(VK_CONTROL, CTRL), (VK_MENU, ALT), (VK_SHIFT, SHIFT), (VK_LWIN, WIN), (VK_RWIN, WIN)]
            .into_iter()
            .filter(|(v, _)| down(*v))
            .fold(0, |m, (_, bit)| m | bit);
        let i = i as usize;
        match press(&self.cfg, i, mods, vk) {
            Press::Wait => return,
            Press::Refuse(why) => self.live_info.key_note = why,
            Press::Cancel => self.stop_recording(),
            Press::Default => {
                self.cfg.hotkeys[i] = None;
                self.cfg.save();
                self.stop_recording();
            }
            Press::Set(c) => {
                self.cfg.hotkeys[i] = Some(c);
                self.cfg.save();
                self.stop_recording();
            }
        }
        self.paint_settings();
    }

    pub(super) fn stop_recording(&mut self) {
        if self.live_info.key_rec.take().is_some() {
            self.live_info.key_note = "";
            self.bind_hotkeys();
        }
    }

    fn settings_resize(&mut self) {
        let (Some(h), Some(d)) = (self.settings_hwnd, self.settings_d2d.as_mut()) else { return };
        unsafe {
            let mut rc = RECT::default();
            if GetClientRect(h, &mut rc).is_ok() && rc.right > 0 && rc.bottom > 0 {
                d.resize(rc.right as u32, rc.bottom as u32, GetDpiForWindow(h).max(96) as f32);
            }
        }
    }

    fn settings_dip(&self, lparam: LPARAM) -> (f32, f32) {
        let s = self.settings_hwnd.map(|h| unsafe { GetDpiForWindow(h) }.max(96) as f32 / 96.0).unwrap_or(1.0);
        (((lparam.0 & 0xFFFF) as i16) as f32 / s, (((lparam.0 >> 16) & 0xFFFF) as i16) as f32 / s)
    }
}

unsafe extern "system" fn settings_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        _ => {}
    }
    let rc = ACTIVE_WINDOW.with(|s| s.borrow().clone());
    if let Some(rc) = rc {
        if let Ok(mut w) = rc.try_borrow_mut() {
            match msg {
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    BeginPaint(hwnd, &mut ps);
                    w.paint_settings();
                    let _ = EndPaint(hwnd, &ps);
                    return LRESULT(0);
                }
                WM_SIZE => {
                    w.settings_resize();
                    w.paint_settings();
                    return LRESULT(0);
                }
                WM_TIMER if wparam.0 == TIMER_SETTINGS => {
                    w.paint_settings();
                    return LRESULT(0);
                }
                WM_MOUSEMOVE => {
                    let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut tme);
                    w.settings_hits.mouse = Some(w.settings_dip(lparam));
                    w.paint_settings();
                    return LRESULT(0);
                }
                WM_MOUSELEAVE => {
                    w.settings_hits.mouse = None;
                    w.paint_settings();
                    return LRESULT(0);
                }
                WM_MOUSEWHEEL => {
                    let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
                    let step = (delta as f32 / 120.0 * 56.0) as i32;
                    let max = w.settings_hits.scroll_max as i32;
                    w.settings_scroll = (w.settings_scroll as i32 - step).clamp(0, max) as usize;
                    w.paint_settings();
                    return LRESULT(0);
                }
                WM_LBUTTONUP => {
                    let (px, py) = w.settings_dip(lparam);
                    if let Some(act) = w.settings_hits.hit_test(px, py) {
                        w.handle_action(act);
                    }
                    w.paint_settings();
                    return LRESULT(0);
                }
                WM_KEYDOWN | WM_SYSKEYDOWN if w.live_info.key_rec.is_some() => {
                    w.record_key(wparam.0 as u16);
                    w.key_eaten = true;
                    return LRESULT(0);
                }
                // The character of a recorded key: not for the search box or the window menu.
                WM_CHAR | WM_SYSCHAR if w.key_eaten => return LRESULT(0),
                WM_KEYDOWN | WM_SYSKEYDOWN if w.key_eaten => {
                    w.key_eaten = false;
                    drop(w);
                    return settings_wndproc(hwnd, msg, wparam, lparam);
                }
                WM_KILLFOCUS => {
                    w.stop_recording();
                    w.paint_settings();
                }
                WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
                    if w.live_info.find.is_empty() {
                        // The borrow must be gone before WM_DESTROY arrives.
                        drop(w);
                        let _ = DestroyWindow(hwnd);
                    } else {
                        w.live_info.find.clear();
                        w.paint_settings();
                    }
                    return LRESULT(0);
                }
                WM_KEYDOWN => {
                    w.settings_key(wparam.0 as u16);
                    return LRESULT(0);
                }
                WM_CHAR if w.live_info.setup > 0 => return LRESULT(0),
                WM_CHAR => {
                    let find = &mut w.live_info.find;
                    match char::from_u32(wparam.0 as u32) {
                        Some('\u{8}') => {
                            find.pop();
                        }
                        // A leading space is the "press this" key, not a search.
                        Some(c) if !c.is_control() && !(c == ' ' && find.is_empty()) && find.chars().count() < 40 => {
                            find.push(c)
                        }
                        _ => return LRESULT(0),
                    }
                    w.settings_scroll = 0;
                    w.settings_hits.nav = None;
                    w.paint_settings();
                    return LRESULT(0);
                }
                WM_DESTROY => {
                    let _ = KillTimer(Some(hwnd), TIMER_SETTINGS);
                    w.stop_recording();
                    w.settings_hwnd = None;
                    w.settings_d2d = None;
                    w.setup_ended();
                    return LRESULT(0);
                }
                _ => {}
            }
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

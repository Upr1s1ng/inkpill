//! Getting out of the way: when the pointer reaches the resting island but something clickable
//! (a browser tab, a toolbar button) lies underneath, the island fades and lets the click
//! through. Over the desktop or an empty title bar it behaves as usual. Holding Ctrl, or
//! resting the pointer against the very top edge of the screen, brings it back.

use super::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindow, IsIconic, IsWindowVisible, SendMessageTimeoutW, GW_HWNDNEXT, HTBOTTOMRIGHT,
    HTCAPTION, HTLEFT, SMTO_ABORTIFHUNG, SMTO_BLOCK, WS_EX_TRANSPARENT,
};

const FADED: f32 = 0.16;
const TICK_MS: u32 = 30;
const PROBE_EVERY: Duration = Duration::from_millis(30);
/// Rest against the top edge this long to bring the island back.
const EDGE_DWELL: Duration = Duration::from_millis(500);

pub(super) struct Aside {
    pub(super) on: bool,
    alpha: f32,
    edge: Option<(Instant, i32)>,
    last_probe: Option<Instant>,
    last_tick: Option<Instant>,
    /// Asked back by the user: stay solid until the pointer leaves.
    pub(super) hold: bool,
}

impl Default for Aside {
    fn default() -> Self {
        Self {
            on: false,
            alpha: 1.0,
            edge: None,
            last_probe: None,
            last_tick: None,
            hold: false,
        }
    }
}

/// Does a hit-test answer mean "something here wants the click"? Empty title bars and resize
/// borders don't; tabs, page content and caption buttons do. No answer (elevated or hung app)
/// counts as yes, so the island never blocks it.
fn wants_click(hit: Option<u32>) -> bool {
    match hit {
        Some(h) => h != HTCAPTION && !(HTLEFT..=HTBOTTOMRIGHT).contains(&h),
        None => true,
    }
}

fn held(vk: i32) -> bool {
    unsafe { GetAsyncKeyState(vk) < 0 }
}

/// The first real window under `pt` below `own`, or None when only the desktop is there.
unsafe fn window_beneath(own: HWND, pt: POINT) -> Option<HWND> {
    let mut cur = GetWindow(own, GW_HWNDNEXT).ok();
    while let Some(h) = cur {
        cur = GetWindow(h, GW_HWNDNEXT).ok();
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            continue;
        }
        let mut rc = RECT::default();
        if GetWindowRect(h, &mut rc).is_err()
            || pt.x < rc.left
            || pt.x >= rc.right
            || pt.y < rc.top
            || pt.y >= rc.bottom
        {
            continue;
        }
        // Click-through overlays and windows on other virtual desktops aren't really there.
        if GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0 {
            continue;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
        if cloaked != 0 {
            continue;
        }
        let mut cls = [0u16; 32];
        let n = GetClassNameW(h, &mut cls) as usize;
        let class = String::from_utf16_lossy(&cls[..n]);
        return (class != "Progman" && class != "WorkerW").then_some(h);
    }
    None
}

unsafe fn covers_something(own: HWND, pt: POINT) -> bool {
    let Some(h) = window_beneath(own, pt) else {
        return false;
    };
    let packed = (pt.x as u16 as u32 | ((pt.y as u16 as u32) << 16)) as isize;
    let mut hit = 0usize;
    let ok = SendMessageTimeoutW(
        h,
        WM_NCHITTEST,
        WPARAM(0),
        LPARAM(packed),
        SMTO_ABORTIFHUNG | SMTO_BLOCK,
        25,
        Some(&mut hit),
    );
    wants_click((ok.0 != 0).then_some(hit as u32))
}

impl WindowInner {
    /// Called for every pointer move over the island. True = the island stepped aside.
    pub(super) fn step_aside_if_covering(&mut self) -> bool {
        if !self.cfg.step_aside
            || self.aside.on
            || self.aside.hold
            || self.sm.state != IslandState::Collapsed
            || self.drag.is_some()
            // A click on it leads to the agent.
            || self.agent_calls()
            || held(VK_CONTROL.0 as i32)
        {
            return self.aside.on;
        }
        if self.aside.last_probe.is_some_and(|t| t.elapsed() < PROBE_EVERY) {
            return false;
        }
        self.aside.last_probe = Some(Instant::now());
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt).is_err() || !covers_something(self.hwnd, pt) } {
            return false;
        }
        self.aside.on = true;
        self.aside.edge = None;
        self.set_click_through(true);
        self.hits.mouse = None;
        self.tracking_mouse = false;
        let cfg = self.cfg.clone();
        self.sm.on_hover_change(false, &cfg);
        self.tick();
        unsafe { SetTimer(Some(self.hwnd), TIMER_ASIDE_ID, TICK_MS, None) };
        true
    }

    pub(super) fn set_click_through(&self, on: bool) {
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let bit = WS_EX_TRANSPARENT.0 as isize;
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, if on { ex | bit } else { ex & !bit });
        }
    }

    /// WM_TIMER only fires on an empty queue, so chained lyric frames starve it: they drive the
    /// step-aside logic too.
    pub(super) fn aside_pump(&mut self) {
        let active = self.aside.on || self.aside.hold || self.aside.alpha < 1.0;
        let due = Duration::from_millis(TICK_MS as u64 - 5);
        if active && self.aside.last_tick.is_none_or(|t| t.elapsed() >= due) {
            self.aside_tick();
        }
    }

    /// Fades, and watches for the pointer leaving or the user asking for the island back.
    pub(super) fn aside_tick(&mut self) {
        self.aside.last_tick = Some(Instant::now());
        let mut pt = POINT::default();
        if (self.aside.on || self.aside.hold) && unsafe { GetCursorPos(&mut pt) }.is_ok() {
            let mut rc = RECT::default();
            let _ = unsafe { GetWindowRect(self.hwnd, &mut rc) };
            let r = self.last_region;
            let pad = (6.0 * self.scale()) as i32;
            let inside = pt.x >= rc.left + r.0 - pad
                && pt.x < rc.left + r.2 + pad
                && pt.y >= rc.top
                && pt.y < rc.top + r.3 + pad;
            if self.aside.hold {
                if !inside && self.drag.is_none() {
                    self.aside.hold = false;
                    self.hits.mouse = None;
                    let cfg = self.cfg.clone();
                    self.sm.on_hover_change(false, &cfg);
                    self.tick();
                }
                return self.fade();
            }
            let pressed = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
                .iter()
                .any(|b| held(b.0 as i32));
            let resting = match self.aside.edge {
                Some((t, x)) if pt.y <= rc.top && !pressed && (pt.x - x).abs() <= 4 => {
                    t.elapsed() >= EDGE_DWELL
                }
                _ => {
                    self.aside.edge =
                        (pt.y <= rc.top && !pressed).then(|| (Instant::now(), pt.x));
                    false
                }
            };
            let recalled = inside && (resting || held(VK_CONTROL.0 as i32));
            if !inside || recalled || self.sm.state == IslandState::Expanded || !self.visible {
                self.aside.on = false;
                self.aside.hold = recalled;
                self.set_click_through(false);
                if recalled {
                    self.resume_hover(pt);
                }
            }
        }
        self.fade();
    }

    fn fade(&mut self) {
        let goal = if self.aside.on { FADED } else { 1.0 };
        let step = 0.28;
        self.aside.alpha += (goal - self.aside.alpha).clamp(-step, step);
        unsafe {
            let a = (self.aside.alpha * 255.0).round() as u8;
            let _ = SetLayeredWindowAttributes(self.hwnd, COLORREF(0), a, LWA_ALPHA);
            if !self.aside.on && !self.aside.hold && self.aside.alpha >= 1.0 {
                let _ = KillTimer(Some(self.hwnd), TIMER_ASIDE_ID);
            }
        }
    }

    /// The pointer is already over the island: no WM_MOUSEMOVE will come until it moves.
    fn resume_hover(&mut self, pt: POINT) {
        let mut c = pt;
        unsafe {
            let _ = ScreenToClient(self.hwnd, &mut c);
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);
        }
        self.tracking_mouse = true;
        let s = self.scale();
        let (px, py) = (c.x as f32 / s, c.y as f32 / s);
        self.hits.mouse = Some((px, py));
        if self.pointer_on_island(px, py) {
            let cfg = self.cfg.clone();
            self.sm.on_hover_change(true, &cfg);
        }
        self.tick();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{HTCLOSE, HTTOP};
    #[test]
    fn only_empty_title_bars_keep_the_island_solid() {
        assert!(!wants_click(Some(HTCAPTION)));
        assert!(!wants_click(Some(HTTOP)));
        assert!(wants_click(Some(HTCLIENT)));
        assert!(wants_click(Some(HTCLOSE)));
        assert!(wants_click(None));
    }
}

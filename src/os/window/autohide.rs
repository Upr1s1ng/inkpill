//! Auto-hide (`Pick::AutoHide`): the resting island slides out of view and comes back when the
//! pointer rests against the top edge of the screen. Alerts still show.

use super::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    GetGUIThreadInfo, IsZoomed, GUITHREADINFO, GUI_INMOVESIZE,
};

/// The pointer has to rest at the edge: people throw it up there to reach their tabs.
const DWELL: Duration = Duration::from_millis(250);
/// How long the island waits after the pointer left it.
const GRACE: Duration = Duration::from_millis(700);

#[derive(Default)]
pub(super) struct Tuck {
    /// Pointer at the edge since when, and where.
    edge: Option<(Instant, i32)>,
    /// Called back by the pointer.
    called: bool,
    left: Option<Instant>,
    /// Last answer about the window in front, for when it is one of ours or the taskbar.
    last: bool,
    /// Listed or not, by window (`Pick::AutoHide` 3).
    app: Option<(isize, bool)>,
}

impl Tuck {
    /// Whether the island should be out of view. `edge`: pointer x while it touches the edge
    /// above the island; `on_it`: the island is in use.
    fn step(&mut self, hide: bool, edge: Option<i32>, on_it: bool, now: Instant) -> bool {
        if !hide {
            (self.edge, self.called, self.left) = (None, false, None);
            return false;
        }
        if self.called {
            if on_it {
                self.left = None;
            } else if now.duration_since(*self.left.get_or_insert(now)) >= GRACE {
                (self.called, self.left) = (false, None);
            }
            return !self.called;
        }
        match (edge, self.edge) {
            (Some(x), Some((t, x0))) if (x - x0).abs() <= 12 => {
                if now.duration_since(t) >= DWELL {
                    (self.edge, self.called) = (None, true);
                }
            }
            (Some(x), _) => self.edge = Some((now, x)),
            (None, _) => self.edge = None,
        }
        !self.called
    }
}

impl WindowInner {
    /// Runs on the 100 ms timer.
    pub(super) fn auto_hide(&mut self) {
        if (self.cfg.pick(Pick::AutoHide) == 0 && !self.sm.tucked)
            || self.sm.state == IslandState::Hidden
        {
            return;
        }
        let hide = self.hide_wanted();
        let mut pt = POINT::default();
        let mut rc = RECT::default();
        if unsafe { GetCursorPos(&mut pt).is_err() || GetWindowRect(self.hwnd, &mut rc).is_err() } {
            return;
        }
        let s = self.scale();
        let mid = (rc.left + rc.right) / 2;
        let half = ((self
            .sm
            .live_width
            .unwrap_or(0.0)
            .max(self.cfg.collapsed_width)
            * 0.5
            + 12.0)
            * s) as i32;
        let above = (pt.x - mid).abs() <= half;
        // Dragging a window to the top edge is about that window; dragging a file is not.
        let moving = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0 && window_is_moving();
        let edge = (above && pt.y <= self.mon_rect.top && !moving).then_some(pt.x);
        let bottom =
            self.hang_y + ((self.sm.height.value + self.cfg.top_margin_px + 12.0) * s) as i32;
        let on_it =
            self.sm.state != IslandState::Collapsed || self.drag_active || (above && pt.y < bottom);
        let tuck = self.tuck.step(hide, edge, on_it, Instant::now());
        if tuck == self.sm.tucked {
            return;
        }
        let cfg = self.cfg.clone();
        self.sm.set_tucked(tuck, &cfg);
        if !tuck && hide && self.cfg.step_aside {
            // Asked for by hand: don't step aside for the tabs it now covers.
            self.aside.hold = true;
            unsafe { SetTimer(Some(self.hwnd), TIMER_ASIDE_ID, 30, None) };
        }
        self.tick();
        self.paint();
    }

    fn hide_wanted(&mut self) -> bool {
        let mode = self.cfg.pick(Pick::AutoHide);
        if mode <= 1 {
            return mode == 1;
        }
        let fg = unsafe { GetForegroundWindow() };
        let mut cls = [0u16; 32];
        let n = unsafe { GetClassNameW(fg, &mut cls) } as usize;
        let class = String::from_utf16_lossy(&cls[..n]);
        // The taskbar, Start and our own windows say nothing about the app underneath.
        if fg.is_invalid()
            || class.starts_with("Inkpill")
            || matches!(
                &*class,
                "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow"
            )
        {
            return self.tuck.last;
        }
        self.tuck.last = if mode == 2 {
            (unsafe { IsZoomed(fg) }).as_bool() && displays::monitor_of(fg) == Some(self.mon_rect)
        } else {
            let id = fg.0 as isize;
            match self.tuck.app {
                Some((h, listed)) if h == id && !self.slow_ticks.is_multiple_of(3) => listed,
                _ => {
                    let listed = crate::util::window_exe_name(fg)
                        .is_some_and(|e| crate::util::in_app_list(0, &e));
                    self.tuck.app = Some((id, listed));
                    listed
                }
            }
        };
        self.tuck.last
    }
}

fn window_is_moving() -> bool {
    let mut g = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetGUIThreadInfo(0, &mut g) }.is_ok() && g.flags.0 & GUI_INMOVESIZE.0 != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_comes_back_at_the_edge_and_leaves_again() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut t = Tuck::default();
        assert!(
            !t.step(false, Some(5), false, at(0)),
            "nothing to hide from"
        );
        assert!(t.step(true, None, false, at(100)));
        // Sweeping along the edge is not resting.
        for i in 0..6 {
            assert!(t.step(true, Some(i * 40), false, at(200 + 100 * i as u64)));
        }
        assert!(t.step(true, Some(204), false, at(900)));
        assert!(!t.step(true, Some(204), false, at(1000)));
        // Stays while in use, and a moment longer.
        assert!(!t.step(true, None, true, at(5000)));
        assert!(!t.step(true, None, false, at(5100)));
        assert!(!t.step(true, None, false, at(5700)));
        assert!(t.step(true, None, false, at(5900)));
        // The window was restored: no reason to hide any more.
        assert!(!t.step(false, None, false, at(6000)));
    }
}

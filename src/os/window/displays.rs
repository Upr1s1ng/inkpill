//! More than one display: the island can follow the pointer. One island on each was tried and left
//! out: every extra window took 12 to 17 MB while music played.

use super::*;
use windows::Win32::Graphics::Gdi::{
    MonitorFromPoint, MonitorFromWindow, MONITOR_DEFAULTTONEAREST,
};

/// `Pick::Monitor` value after the numbered displays.
pub(super) const FOLLOW: usize = 4;

pub(super) fn under_pointer() -> Option<RECT> {
    let mut pt = POINT::default();
    unsafe {
        GetCursorPos(&mut pt).ok()?;
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut mi)
            .as_bool()
            .then_some(mi.rcMonitor)
    }
}

pub(super) fn monitor_of(h: HWND) -> Option<RECT> {
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi) }
        .as_bool()
        .then_some(mi.rcMonitor)
}

impl WindowInner {
    /// Moves to the display the pointer is on, unless the island is in use.
    pub(super) fn follow_pointer(&mut self) {
        if (self.cfg.pick(Pick::Monitor) as usize) < FOLLOW
            || !matches!(self.sm.state, IslandState::Collapsed | IslandState::Hidden)
            || self.drag.is_some()
            || self.press.is_some()
            || self.aside.on
        {
            return;
        }
        if under_pointer().is_some_and(|r| r != self.mon_rect) {
            self.relayout();
            self.check_fullscreen();
            self.paint();
        }
    }
}

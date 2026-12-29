//! Keyboard navigation and pointer gestures (swipe a peek away, drag the bar to seek).

use super::*;
use crate::ui::shell::NavItem;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_DOWN, VK_LEFT, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};

/// `focused_input` value while the panel is driven by the keyboard rather than a text box.
pub(super) const NAV: u8 = 9;
const SWIPE: f32 = 12.0;
const SCRUB_START: f32 = 10.0;

/// A press on the collapsed island or a peek that may turn into a gesture.
pub(super) struct Press {
    x: f32,
    y: f32,
    /// Song position (0..1) when a horizontal drag began.
    scrub: Option<f32>,
    /// The gesture already did its job: ignore the rest of the press.
    done: bool,
}

/// Where the ring goes for a key press: `cur` of `n` items, wrapping.
pub(super) fn step_focus(cur: Option<usize>, n: usize, back: bool) -> Option<usize> {
    if n == 0 {
        return None;
    }
    Some(match (cur, back) {
        (None, false) => 0,
        (None, true) => n - 1,
        (Some(i), false) => (i + 1) % n,
        (Some(i), true) => (i + n - 1) % n,
    })
}

impl WindowInner {
    /// Keys while the panel has keyboard focus. Text boxes keep every key but Tab, Enter and Esc.
    pub(super) fn on_nav_key(&mut self, vk: u16) {
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        let tab = vk == VK_TAB.0;
        if self.focused_input != Some(NAV) && !tab {
            return;
        }
        let items = self.hits.nav_items();
        let cur = self.hits.nav.filter(|i| *i < items.len());
        let slider = match cur.map(|i| items[i].1) {
            Some(NavItem::Slider(k, id)) => Some((k, id)),
            _ => None,
        };
        if tab || vk == VK_DOWN.0 || vk == VK_UP.0 {
            let back = if tab { shift } else { vk == VK_UP.0 };
            self.hits.nav = step_focus(cur, items.len(), back);
            // Leaves the text box but keeps the keyboard.
            self.focused_input = Some(NAV);
        } else if vk == VK_LEFT.0 || vk == VK_RIGHT.0 {
            let right = vk == VK_RIGHT.0;
            if let Some((k, id)) = slider {
                let v = self.slider_value(k, id) + if right { 0.05 } else { -0.05 };
                self.apply_slider(k, id, v, true);
            } else {
                self.hits.nav = step_focus(cur, items.len(), !right);
            }
        } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
            if let Some(NavItem::Act(a)) = cur.map(|i| items[i].1) {
                self.handle_action(a);
            }
        }
        self.paint();
        self.announce_focus();
    }

    fn announce_focus(&self) {
        if let Some(t) = self.hits.nav_label() {
            crate::os::accessibility::announce(self.hwnd, &t);
        }
    }

    /// Current 0..1 value of a slider.
    pub(super) fn slider_value(&self, kind: u8, id: u32) -> f32 {
        match kind {
            SLIDER_SEEK if self.media_snap.duration_secs > 0.0 => {
                (self.media_snap.live_position_secs() / self.media_snap.duration_secs) as f32
            }
            SLIDER_VOLUME => self.master_vol,
            SLIDER_BRIGHTNESS => self.bright_state.level,
            SLIDER_SRC => self.src_vol.map(|v| v.0).unwrap_or(0.5),
            SLIDER_DC_IN => self.discord.snapshot().input_vol / 100.0,
            SLIDER_DC_OUT => self.discord.snapshot().output_vol / 200.0,
            SLIDER_DC_USER => self
                .discord
                .snapshot()
                .users
                .get(id as usize)
                .map(|u| u.volume / 200.0)
                .unwrap_or(0.5),
            _ => self
                .app_sessions
                .iter()
                .find(|s| s.pid == id)
                .map(|s| s.volume)
                .unwrap_or(0.5),
        }
    }

    pub(super) fn begin_press(&mut self, x: f32, y: f32) {
        if matches!(self.sm.state, IslandState::Collapsed | IslandState::Peek) {
            self.press = Some(Press { x, y, scrub: None, done: false });
            unsafe { SetCapture(self.hwnd) };
        }
    }

    /// Pointer moved with the button down. True = the move belongs to a gesture.
    pub(super) fn drag_press(&mut self, x: f32, y: f32) -> bool {
        let Some(p) = &mut self.press else {
            return false;
        };
        if p.done {
            return true;
        }
        let (dx, dy) = (x - p.x, y - p.y);
        match self.sm.state {
            IslandState::Peek if dy < -SWIPE => {
                p.done = true;
                self.dismiss_peek();
                true
            }
            IslandState::Collapsed => {
                // Holding the button is a gesture, not a wish to open the panel.
                self.sm.restart_hover_dwell();
                let m = &self.media_snap;
                if p.scrub.is_none() && dx.abs() > SCRUB_START && m.has_track() && m.duration_secs > 0.0 {
                    p.scrub = Some((m.live_position_secs() / m.duration_secs) as f32);
                }
                let Some(from) = p.scrub else { return false };
                let r = (from + dx / self.sm.width.value.max(1.0)).clamp(0.0, 1.0);
                self.seek_preview = Some(r);
                self.paint();
                true
            }
            _ => false,
        }
    }

    /// Button released. True = a gesture ended, so this was not a click.
    pub(super) fn end_press(&mut self) -> bool {
        let Some(p) = self.press.take() else {
            return false;
        };
        unsafe {
            let _ = ReleaseCapture();
        }
        match (p.scrub, self.seek_preview.take()) {
            (Some(_), Some(r)) => {
                self.apply_slider(SLIDER_SEEK, 0, r, true);
                self.paint();
                true
            }
            _ => p.done,
        }
    }

    /// A global shortcut was pressed.
    pub(super) fn on_hotkey(&mut self, id: i32) {
        let cfg = self.cfg.clone();
        match id {
            HOTKEY_TOGGLE_HIDE => {
                self.sm.toggle_manual_hide(&cfg);
                self.tick();
                self.paint();
            }
            HOTKEY_SEARCH => {
                if self.sm.manual_hidden {
                    self.sm.toggle_manual_hide(&cfg);
                }
                self.select_tab(ExpandedTab::Today);
                self.tick();
                self.paint();
                self.set_smart_focus(Some(0));
            }
            HOTKEY_EXPAND => {
                if self.sm.manual_hidden {
                    self.sm.toggle_manual_hide(&cfg);
                }
                self.handle_action(UiAction::ToggleExpand);
                if self.sm.state == IslandState::Expanded {
                    // The panel takes the keyboard: Tab, arrows and Enter work until Esc.
                    self.set_smart_focus(Some(input::NAV));
                } else {
                    self.set_smart_focus(None);
                }
            }
            HOTKEY_PREV_TAB | HOTKEY_NEXT_TAB => {
                if self.sm.manual_hidden {
                    self.sm.toggle_manual_hide(&cfg);
                }
                let tabs = ExpandedTab::visible_ordered(cfg.hidden_tabs, &cfg.tab_order);
                let n = tabs.len().max(1);
                let cur = if self.sm.state == IslandState::Expanded {
                    tabs.iter().position(|t| *t == self.sm.active_tab).unwrap_or(0)
                } else {
                    0
                };
                let next = if id == HOTKEY_NEXT_TAB { (cur + 1) % n } else { (cur + n - 1) % n };
                let first_open = self.sm.state != IslandState::Expanded;
                self.select_tab(tabs[if first_open { cur } else { next }]);
                if first_open && !self.sm.hover_active {
                    self.sm.arm_auto_collapse(Duration::from_secs(4));
                }
                self.tick();
                self.paint();
            }
            HOTKEY_PLAY => {
                if self.media_snap.has_session {
                    self.handle_action(UiAction::MediaTogglePlay);
                }
            }
            HOTKEY_MUTE => self.handle_action(UiAction::DiscordMute),
            HOTKEY_MIC => self.handle_action(UiAction::MicMute),
            HOTKEY_FOCUS => {
                self.timer.toggle();
                self.focus_mode = FocusMode::Pomodoro;
                let t = if self.timer.running { "Focus started" } else { "Focus paused" };
                self.sm.show_peek(PeekKind::Info, t, self.timer.label.clone(), &cfg);
                self.update_live_width();
                self.tick();
                self.paint();
            }
            _ => {}
        }
    }

    pub(super) fn dismiss_peek(&mut self) {
        let cfg = self.cfg.clone();
        self.sm.dismiss_peek(&cfg);
        self.tick();
        self.paint();
    }
}

#[cfg(test)]
mod tests {
    use super::step_focus;

    #[test]
    fn focus_wraps_both_ways() {
        assert_eq!(step_focus(None, 3, false), Some(0));
        assert_eq!(step_focus(None, 3, true), Some(2));
        assert_eq!(step_focus(Some(2), 3, false), Some(0));
        assert_eq!(step_focus(Some(0), 3, true), Some(2));
        assert_eq!(step_focus(Some(0), 0, false), None);
    }
}

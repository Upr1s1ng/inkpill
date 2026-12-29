//! What the quick controls and the notification list do.

use super::*;
use crate::modules::notifications;
use crate::modules::quick::{self, Awake, Radios, SoundView};

impl WindowInner {
    fn controls_open(&self) -> bool {
        self.sm.state == IslandState::Expanded && self.sm.active_tab == ExpandedTab::HUD
    }

    /// Reads what the Controls tab is about to show.
    pub(super) fn look_at_quick(&mut self) {
        let q = &mut self.live_info.quick;
        q.dark = !crate::state::windows_uses_light();
        q.mic_muted = self.audio.mic_muted();
        match q.view {
            SoundView::Output => q.outputs = self.audio.outputs(),
            SoundView::Mic => q.mics = self.audio.microphones(),
            _ => {}
        }
        if Instant::now() >= self.radio_hold {
            quick::read_radios();
        }
    }

    pub(super) fn on_radios(&mut self, r: Radios) {
        // Whatever was asked before the last click is old by now.
        if Instant::now() >= self.radio_hold {
            (self.live_info.quick.wifi, self.live_info.quick.bluetooth) = (r.wifi, r.bluetooth);
        }
    }

    /// Once a second: things change behind the open tab, and "keep awake" may be over.
    pub(super) fn quick_slow(&mut self) {
        let open = self.controls_open();
        if open && (!self.quick_open || self.slow_ticks.is_multiple_of(2)) {
            self.look_at_quick();
        }
        self.quick_open = open;
        if self
            .live_info
            .quick
            .awake
            .is_some_and(|a| a.over(crate::util::unix_now()))
        {
            self.set_awake(None);
            let cfg = self.cfg.clone();
            self.sm.show_peek(
                PeekKind::Info,
                "No longer kept awake",
                "The PC may go to sleep again",
                &cfg,
            );
        }
    }

    fn set_awake(&mut self, awake: Option<Awake>) {
        quick::keep_awake(awake.is_some());
        self.live_info.quick.awake = awake;
        self.live_info.quick.view = SoundView::Apps;
        self.update_live_width();
    }

    pub(super) fn quick_action(&mut self, act: UiAction) {
        let q = &mut self.live_info.quick;
        match act {
            UiAction::ToggleRadio(wifi) => {
                let slot = if wifi { &mut q.wifi } else { &mut q.bluetooth };
                if let Some(on) = *slot {
                    // Shown at once; Windows needs a second or two and then has the last word.
                    *slot = Some(!on);
                    self.radio_hold = Instant::now() + Duration::from_secs(4);
                    quick::set_radio(wifi, !on);
                }
            }
            UiAction::MicMute => {
                if let Some(muted) = self.audio.mic_muted() {
                    self.audio.set_mic_muted(!muted);
                    q.mic_muted = self.audio.mic_muted();
                    let cfg = self.cfg.clone();
                    self.sm.show_peek(
                        PeekKind::Mic(q.mic_muted == Some(true)),
                        "Microphone",
                        "",
                        &cfg,
                    );
                }
            }
            UiAction::DarkMode => {
                quick::set_dark(!q.dark);
                q.dark = !crate::state::windows_uses_light();
                self.cfg.apply_globals();
            }
            UiAction::QuickView(v) => {
                q.view = v;
                self.scroll = 0;
                self.look_at_quick();
            }
            UiAction::UseOutput(i) => {
                if let Some(d) = q.outputs.get(i as usize) {
                    self.audio.use_device(&d.id);
                    self.audio.refresh_device();
                    (self.master_vol, self.master_muted) = self.audio.get_master_volume();
                    self.look_at_quick();
                }
            }
            UiAction::UseMic(i) => {
                if let Some(d) = q.mics.get(i as usize) {
                    self.audio.use_device(&d.id);
                    self.look_at_quick();
                }
            }
            UiAction::KeepAwake(mins) => {
                self.set_awake(Some(Awake::starting(crate::util::unix_now(), mins)))
            }
            UiAction::AwakeOff => self.set_awake(None),
            _ => {}
        }
    }

    /// Starts or stops reading notifications; stopping forgets them.
    pub(super) fn mirror_toasts(&mut self) {
        let on = self.cfg.on(Flag::MirrorToasts);
        self.toasts.set_enabled(on);
        if !on {
            self.live_info.toasts.clear();
            self.sm.drop_toasts(|_| true);
            if self.sm.active_tab == ExpandedTab::Alerts {
                self.sm.active_tab = ExpandedTab::Today;
            }
        }
    }

    /// Ends the peek about notification `id`, if that is what is on screen.
    fn end_toast_peek(&mut self, id: u32) {
        self.sm.drop_toasts(|t| t == id);
        if self
            .sm
            .peek
            .as_ref()
            .is_some_and(|p| p.kind == PeekKind::Toast(id))
        {
            let cfg = self.cfg.clone();
            self.sm.dismiss_peek(&cfg);
        }
    }

    pub(super) fn on_toast_click(&mut self, act: UiAction, id: u32) {
        let Some(t) = self.live_info.toasts.get(id) else {
            return self.end_toast_peek(id);
        };
        match act {
            UiAction::ToastMute(_) => notifications::mute_app(&t.app),
            UiAction::ToastOpen(_) => {
                if !notifications::open_app(&t.aumid) {
                    return;
                }
                notifications::dismiss(id);
                self.live_info.toasts.remove(id);
                if self.sm.state == IslandState::Expanded && !self.sm.pinned_open {
                    let cfg = self.cfg.clone();
                    self.sm.collapse(&cfg);
                }
            }
            _ => self.live_info.toasts.remove(id),
        }
        self.end_toast_peek(id);
    }

    /// Copies the code out of a notification. It is never shown again or written anywhere.
    pub(super) fn copy_code(&mut self, id: u32) {
        let Some(code) = self
            .live_info
            .toasts
            .get(id)
            .and_then(|t| t.code.as_deref())
        else {
            return;
        };
        self.clipboard.copy_private(self.hwnd, code);
        self.live_info.copied = Some(id);
        self.end_toast_peek(id);
        let cfg = self.cfg.clone();
        self.sm.show_peek(
            PeekKind::Copied,
            "Code copied",
            "Kept out of the clipboard history",
            &cfg,
        );
    }
}

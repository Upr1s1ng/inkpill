//! Quick controls of the Controls tab: Wi-Fi and Bluetooth, dark mode, and keeping the PC awake.

use windows::core::{w, PCWSTR};
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
};

use crate::modules::audio::SoundDevice;
use crate::modules::jobs::{self, JobDone};

/// What the lower card of the Controls tab lists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SoundView {
    #[default]
    Apps,
    Output,
    Mic,
    /// How long to keep the PC awake.
    Awake,
}

/// Minutes to stay awake; 0 = until it is switched off.
pub const AWAKE_MINS: [u32; 5] = [30, 60, 120, 240, 0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Awake {
    /// Unix seconds.
    pub until: Option<u64>,
}

impl Awake {
    pub fn starting(now: u64, mins: u32) -> Self {
        Self {
            until: (mins > 0).then(|| now + mins as u64 * 60),
        }
    }

    pub fn over(&self, now: u64) -> bool {
        self.until.is_some_and(|t| now >= t)
    }
}

/// State behind the quick controls.
#[derive(Default)]
pub struct Quick {
    /// `None` = the PC has none, or it was not asked yet.
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub mic_muted: Option<bool>,
    pub dark: bool,
    pub awake: Option<Awake>,
    pub view: SoundView,
    pub outputs: Vec<SoundDevice>,
    pub mics: Vec<SoundDevice>,
}

/// Wi-Fi and Bluetooth, on or off.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Radios {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
}

fn all_radios() -> Vec<Radio> {
    Radio::GetRadiosAsync()
        .and_then(|o| o.join())
        .map(|v| v.into_iter().collect())
        .unwrap_or_default()
}

fn read() -> Radios {
    let mut out = Radios::default();
    for r in all_radios() {
        let on = r.State().ok().map(|s| s == RadioState::On);
        match r.Kind() {
            Ok(RadioKind::WiFi) => out.wifi = out.wifi.max(on),
            Ok(RadioKind::Bluetooth) => out.bluetooth = out.bluetooth.max(on),
            _ => {}
        }
    }
    out
}

/// Asks in the background; the answer comes back as `JobDone::Radios`.
pub fn read_radios() {
    std::thread::spawn(|| jobs::finish(JobDone::Radios(read())));
}

/// Switches Wi-Fi (`true`) or Bluetooth, then reports what it is now.
pub fn set_radio(wifi: bool, on: bool) {
    std::thread::spawn(move || {
        let kind = if wifi {
            RadioKind::WiFi
        } else {
            RadioKind::Bluetooth
        };
        let state = if on { RadioState::On } else { RadioState::Off };
        let allowed =
            Radio::RequestAccessAsync().and_then(|o| o.join()) == Ok(RadioAccessStatus::Allowed);
        if allowed {
            for r in all_radios().iter().filter(|r| r.Kind() == Ok(kind)) {
                if r.SetStateAsync(state).and_then(|o| o.join()) != Ok(RadioAccessStatus::Allowed) {
                    crate::log::warn("Windows refused to switch a radio");
                }
            }
        } else {
            // "Let apps control radios" is off: only the user can change that.
            crate::modules::command::launch("ms-settings:privacy-radios");
        }
        jobs::finish(JobDone::Radios(read()));
    });
}

const PERSONALIZE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

/// Windows' dark or light mode, for apps and for the taskbar.
pub fn set_dark(dark: bool) {
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PERSONALIZE,
            Some(0),
            KEY_SET_VALUE,
            &mut k,
        )
        .is_err()
        {
            return;
        }
        let light = (!dark as u32).to_le_bytes();
        for name in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
            let _ = RegSetValueExW(k, name, Some(0), REG_DWORD, Some(&light));
        }
        let _ = RegCloseKey(k);
    }
    // Tells every open window; a busy one must not hold up the island.
    std::thread::spawn(|| unsafe {
        let what = w!("ImmersiveColorSet");
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(what.0 as isize),
            SMTO_ABORTIFHUNG,
            200,
            None,
        );
    });
}

/// Keeps the PC and its screen from going to sleep. Belongs to the calling thread, and Windows
/// drops it by itself when the app ends.
pub fn keep_awake(on: bool) {
    let flags = if on {
        ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    unsafe {
        SetThreadExecutionState(flags);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn awake_ends_on_time_or_not_at_all() {
        let a = Awake::starting(1000, 30);
        assert_eq!(a.until, Some(2800));
        assert!(!a.over(2799) && a.over(2800) && a.over(99_999));
        assert!(!Awake::starting(1000, 0).over(u64::MAX));
    }

    #[test]
    fn keep_awake_reaches_windows_and_lets_go() {
        // The call returns the state before it.
        let now = || unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        std::thread::spawn(move || {
            keep_awake(true);
            assert_eq!(
                now(),
                ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
            );
            keep_awake(true);
            keep_awake(false);
            assert_eq!(now(), ES_CONTINUOUS);
        })
        .join()
        .unwrap();
    }

    /// `cargo test radios_live -- --ignored --nocapture`: only looks.
    #[test]
    #[ignore]
    fn radios_live() {
        println!(
            "access {:?}, {:?}",
            Radio::RequestAccessAsync().and_then(|o| o.join()),
            read()
        );
    }
}

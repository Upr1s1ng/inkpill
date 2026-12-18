//! Discord voice awareness and mute/deafen control, without OAuth.
//!
//! A background thread checks whether Discord is running and whether it holds an
//! *active microphone capture session* on any input device, which is a reliable
//! signal that the user is in a voice call.
//!
//! Discord's own mute/deafen can only be toggled through its keybinds (its window
//! exposes nothing to automation and its RPC needs an approved app). So Notch sends
//! a key (by default F13 / F14, which no game or app uses) and the user binds
//! those once in Discord › Settings › Keybinds (“Toggle Mute”, “Toggle Deafen”).
//! The keys carry scan codes and are held briefly so Discord's low-level keyboard
//! hook accepts them. Discord never reports its mute state back, so the on/off
//! state shown here is Notch's own count of toggles during the call.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::core::Interface;
use windows::Win32::Media::Audio::{
    eCapture, AudioSessionStateActive, AudioSessionStateExpired, EDataFlow, IAudioSessionControl2,
    IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC,
    VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_SHIFT,
};

use crate::config::AppConfig;

#[derive(Debug, Clone, Default)]
pub struct DiscordVoiceState {
    pub discord_running: bool,
    pub in_call: bool,
    /// Our count of mute toggles during this call (Discord does not report it).
    pub muted: bool,
    pub deafened: bool,
}

/// PIDs of all running Discord processes (stable, PTB, Canary).
fn discord_pids() -> Vec<u32> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut pe = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                let end = pe
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(pe.szExeFile.len());
                let name = String::from_utf16_lossy(&pe.szExeFile[..end]).to_ascii_lowercase();
                if name == "discord.exe" || name == "discordptb.exe" || name == "discordcanary.exe" {
                    out.push(pe.th32ProcessID);
                }
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = windows::Win32::Foundation::CloseHandle(snap);
    }
    out
}

/// Every active endpoint of one direction; Discord may use any input, not just the default.
fn endpoints(en: &IMMDeviceEnumerator, flow: EDataFlow) -> Vec<IMMDevice> {
    let mut out = Vec::new();
    unsafe {
        let Ok(col) = en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else {
            return out;
        };
        for i in 0..col.GetCount().unwrap_or(0) {
            if let Ok(d) = col.Item(i) {
                out.push(d);
            }
        }
    }
    out
}

/// True when one of `pids` holds an active session on `dev`.
fn has_active_session(dev: &IMMDevice, pids: &[u32]) -> bool {
    unsafe {
        let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
            return false;
        };
        let Ok(list) = mgr.GetSessionEnumerator() else {
            return false;
        };
        for i in 0..list.GetCount().unwrap_or(0) {
            let Ok(ctrl) = list.GetSession(i) else { continue };
            match ctrl.GetState() {
                Ok(s) if s == AudioSessionStateActive => {}
                Ok(s) if s == AudioSessionStateExpired => continue,
                _ => continue,
            }
            if let Ok(c2) = ctrl.cast::<IAudioSessionControl2>() {
                if pids.contains(&c2.GetProcessId().unwrap_or(0)) {
                    return true;
                }
            }
        }
    }
    false
}

/// True when Discord holds an active capture (microphone) session on any input device.
fn has_active_capture(en: &IMMDeviceEnumerator, pids: &[u32]) -> bool {
    endpoints(en, eCapture).iter().any(|d| has_active_session(d, pids))
}

fn enumerator() -> Option<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok() }
}

/// Parses "Ctrl+Shift+F13" style combos into virtual keys.
fn parse_combo(combo: &str) -> Option<Vec<VIRTUAL_KEY>> {
    let mut vks = Vec::new();
    for p in combo.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        let vk = match p.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => VK_CONTROL,
            "shift" => VK_SHIFT,
            "alt" => VK_MENU,
            "win" => VK_LWIN,
            s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => VIRTUAL_KEY(s.as_bytes()[0].to_ascii_uppercase() as u16),
            s if s.starts_with('f') && s[1..].parse::<u16>().map(|n| (1..=24).contains(&n)).unwrap_or(false) => {
                VIRTUAL_KEY(0x70 + s[1..].parse::<u16>().unwrap_or(1) - 1)
            }
            _ => return None,
        };
        vks.push(vk);
    }
    (!vks.is_empty()).then_some(vks)
}

/// Presses and releases a key combo with real scan codes, holding it for ~40 ms.
/// Runs on its own thread so the UI never waits.
pub fn send_hotkey_combo(combo: &str) -> bool {
    let Some(vks) = parse_combo(combo) else {
        return false;
    };
    std::thread::spawn(move || {
        let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) } as u16,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                    ..Default::default()
                },
            },
        };
        let size = std::mem::size_of::<INPUT>() as i32;
        let down: Vec<INPUT> = vks.iter().map(|&vk| key(vk, false)).collect();
        let up: Vec<INPUT> = vks.iter().rev().map(|&vk| key(vk, true)).collect();
        unsafe {
            SendInput(&down, size);
            std::thread::sleep(Duration::from_millis(40));
            SendInput(&up, size);
        }
    });
    true
}

pub struct DiscordController {
    pub state: Arc<Mutex<DiscordVoiceState>>,
    stop_flag: Arc<AtomicBool>,
    mute_hotkey: Arc<Mutex<String>>,
    deafen_hotkey: Arc<Mutex<String>>,
}

impl DiscordController {
    pub fn new(cfg: &AppConfig) -> Self {
        Self {
            state: Arc::new(Mutex::new(DiscordVoiceState::default())),
            stop_flag: Arc::new(AtomicBool::new(false)),
            mute_hotkey: Arc::new(Mutex::new(cfg.discord_mute_hotkey.clone())),
            deafen_hotkey: Arc::new(Mutex::new(cfg.discord_deafen_hotkey.clone())),
        }
    }

    pub fn start(&self) {
        let st = self.state.clone();
        let stop = self.stop_flag.clone();
        std::thread::Builder::new()
            .name("notch-discord".into())
            .spawn(move || {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                }
                let en = enumerator();
                while !stop.load(Ordering::Relaxed) {
                    let pids = discord_pids();
                    let running = !pids.is_empty();
                    let in_call = running && en.as_ref().map(|e| has_active_capture(e, &pids)).unwrap_or(false);
                    if let Ok(mut g) = st.lock() {
                        g.discord_running = running;
                        if g.in_call && !in_call {
                            // Call ended: Discord keeps mute across calls, but our count is only a guess.
                            g.muted = false;
                            g.deafened = false;
                        }
                        g.in_call = in_call;
                    }
                    std::thread::sleep(Duration::from_millis(1500));
                }
            })
            .ok();
    }

    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> DiscordVoiceState {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn mute_key(&self) -> String {
        self.mute_hotkey.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn deafen_key(&self) -> String {
        self.deafen_hotkey.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn toggle_mute(&self) {
        if send_hotkey_combo(&self.mute_key()) {
            if let Ok(mut g) = self.state.lock() {
                g.muted = !g.muted;
            }
        }
    }

    pub fn toggle_deafen(&self) {
        if send_hotkey_combo(&self.deafen_key()) {
            if let Ok(mut g) = self.state.lock() {
                g.deafened = !g.deafened;
                // Discord deafen also mutes the mic.
                if g.deafened {
                    g.muted = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos_parse() {
        assert_eq!(parse_combo("F13").unwrap(), vec![VIRTUAL_KEY(0x7C)]);
        assert_eq!(parse_combo("Ctrl+Shift+M").unwrap().len(), 3);
        assert!(parse_combo("Ctrl+Banana").is_none());
        assert!(parse_combo("").is_none());
    }

    /// Live probe: `cargo test discord_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn discord_live() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let en = enumerator().expect("enumerator");
        let pids = discord_pids();
        println!("discord pids: {pids:?}");
        println!("capture endpoints: {}", endpoints(&en, eCapture).len());
        println!("in call: {}", has_active_capture(&en, &pids));
    }
}

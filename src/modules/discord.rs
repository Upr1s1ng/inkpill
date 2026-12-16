//! Discord voice awareness without OAuth.
//!
//! A background thread checks whether Discord is running and whether it holds
//! an *active microphone capture session* — a reliable signal that the user is
//! in a voice call. Mute/deafen are performed by sending the user's Discord
//! keybinds (configured in Discord → Settings → Keybinds).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::core::Interface;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, AudioSessionStateActive, IAudioSessionControl2,
    IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
    VK_CONTROL, VK_LWIN, VK_MENU, VK_SHIFT,
};

use crate::config::AppConfig;

#[derive(Debug, Clone, Default)]
pub struct DiscordVoiceState {
    pub discord_running: bool,
    pub in_call: bool,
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

/// True when any of `pids` has an active capture (microphone) session.
fn has_active_capture(en: &IMMDeviceEnumerator, pids: &[u32]) -> bool {
    for role in [eCommunications, eConsole] {
        unsafe {
            let Ok(dev) = en.GetDefaultAudioEndpoint(eCapture, role) else {
                continue;
            };
            let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(list) = mgr.GetSessionEnumerator() else {
                continue;
            };
            for i in 0..list.GetCount().unwrap_or(0) {
                let Ok(ctrl) = list.GetSession(i) else { continue };
                if ctrl.GetState().map(|s| s != AudioSessionStateActive).unwrap_or(true) {
                    continue;
                }
                if let Ok(c2) = ctrl.cast::<IAudioSessionControl2>() {
                    if pids.contains(&c2.GetProcessId().unwrap_or(0)) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

pub fn send_hotkey_combo(combo: &str) -> bool {
    let mut vks = Vec::new();
    for p in combo.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        let vk = match p.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => VK_CONTROL,
            "shift" => VK_SHIFT,
            "alt" => VK_MENU,
            "win" => VK_LWIN,
            s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => {
                VIRTUAL_KEY(s.as_bytes()[0].to_ascii_uppercase() as u16)
            }
            s if s.starts_with('f') && s[1..].parse::<u16>().map(|n| (1..=24).contains(&n)).unwrap_or(false) => {
                VIRTUAL_KEY(0x70 + s[1..].parse::<u16>().unwrap_or(1) - 1)
            }
            _ => return false,
        };
        vks.push(vk);
    }
    if vks.is_empty() {
        return false;
    }
    let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                ..Default::default()
            },
        },
    };
    let mut inputs: Vec<INPUT> = vks.iter().map(|&vk| key(vk, false)).collect();
    inputs.extend(vks.iter().rev().map(|&vk| key(vk, true)));
    unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) as usize == inputs.len() }
}

pub struct DiscordController {
    pub state: Arc<Mutex<DiscordVoiceState>>,
    stop_flag: Arc<AtomicBool>,
    mute_hotkey: String,
    deafen_hotkey: String,
}

impl DiscordController {
    pub fn new(cfg: &AppConfig) -> Self {
        Self {
            state: Arc::new(Mutex::new(DiscordVoiceState::default())),
            stop_flag: Arc::new(AtomicBool::new(false)),
            mute_hotkey: cfg.discord_mute_hotkey.clone(),
            deafen_hotkey: cfg.discord_deafen_hotkey.clone(),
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
                let en: Option<IMMDeviceEnumerator> =
                    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok() };
                while !stop.load(Ordering::Relaxed) {
                    let pids = discord_pids();
                    let running = !pids.is_empty();
                    let in_call = running && en.as_ref().map(|e| has_active_capture(e, &pids)).unwrap_or(false);
                    if let Ok(mut g) = st.lock() {
                        g.discord_running = running;
                        if g.in_call && !in_call {
                            // Call ended: our guessed toggle state no longer applies.
                            g.muted = false;
                            g.deafened = false;
                        }
                        g.in_call = in_call;
                    }
                    std::thread::sleep(Duration::from_secs(3));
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

    pub fn toggle_mute(&self) {
        if send_hotkey_combo(&self.mute_hotkey) {
            if let Ok(mut g) = self.state.lock() {
                g.muted = !g.muted;
            }
        }
    }

    pub fn toggle_deafen(&self) {
        if send_hotkey_combo(&self.deafen_hotkey) {
            if let Ok(mut g) = self.state.lock() {
                g.deafened = !g.deafened;
                g.muted = g.deafened;
            }
        }
    }
}

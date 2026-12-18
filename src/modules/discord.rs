//! Discord voice awareness without OAuth.
//!
//! A background thread checks whether Discord is running and whether it holds
//! an *active microphone capture session* — a reliable signal that the user is
//! in a voice call. Mute/deafen act on Windows audio directly (no Discord
//! keybinds needed, and the state shown is read back from the real devices):
//! Mute silences the default communications microphone, Deafen additionally
//! mutes Discord's own output.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::core::Interface;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eRender, AudioSessionStateActive, AudioSessionStateExpired,
    IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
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

fn enumerator() -> Option<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok() }
}

/// The default communications microphone's endpoint volume.
fn mic_endpoint(en: &IMMDeviceEnumerator) -> Option<IAudioEndpointVolume> {
    unsafe {
        let dev = en
            .GetDefaultAudioEndpoint(eCapture, eCommunications)
            .or_else(|_| en.GetDefaultAudioEndpoint(eCapture, eConsole))
            .ok()?;
        dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
    }
}

fn mic_muted(en: &IMMDeviceEnumerator) -> Option<bool> {
    let ep = mic_endpoint(en)?;
    unsafe { ep.GetMute().ok().map(|b| b.as_bool()) }
}

fn set_mic_muted(en: &IMMDeviceEnumerator, mute: bool) -> bool {
    mic_endpoint(en).map(|ep| unsafe { ep.SetMute(mute, std::ptr::null()).is_ok() }).unwrap_or(false)
}

/// Mutes (or reads) every Discord playback session on the default output.
/// Returns whether all found sessions are muted, or None when Discord has no session.
fn discord_output(en: &IMMDeviceEnumerator, set: Option<bool>) -> Option<bool> {
    let pids = discord_pids();
    if pids.is_empty() {
        return None;
    }
    let mut found = false;
    let mut all_muted = true;
    unsafe {
        let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let mgr = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).ok()?;
        let list = mgr.GetSessionEnumerator().ok()?;
        for i in 0..list.GetCount().unwrap_or(0) {
            let Ok(ctrl) = list.GetSession(i) else { continue };
            if ctrl.GetState().map(|s| s == AudioSessionStateExpired).unwrap_or(false) {
                continue;
            }
            let Ok(c2) = ctrl.cast::<IAudioSessionControl2>() else { continue };
            if !pids.contains(&c2.GetProcessId().unwrap_or(0)) {
                continue;
            }
            let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() else { continue };
            found = true;
            if let Some(m) = set {
                let _ = vol.SetMute(m, std::ptr::null());
            }
            if !vol.GetMute().map(|b| b.as_bool()).unwrap_or(false) {
                all_muted = false;
            }
        }
    }
    found.then_some(all_muted)
}

pub struct DiscordController {
    pub state: Arc<Mutex<DiscordVoiceState>>,
    stop_flag: Arc<AtomicBool>,
}

impl DiscordController {
    pub fn new(_cfg: &AppConfig) -> Self {
        Self {
            state: Arc::new(Mutex::new(DiscordVoiceState::default())),
            stop_flag: Arc::new(AtomicBool::new(false)),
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
                    // Mute state comes from the real devices, so it also follows changes made elsewhere.
                    let muted = en.as_ref().and_then(mic_muted).unwrap_or(false);
                    let deaf = running && en.as_ref().and_then(|e| discord_output(e, None)).unwrap_or(false);
                    if let Ok(mut g) = st.lock() {
                        g.discord_running = running;
                        g.in_call = in_call;
                        g.muted = muted;
                        g.deafened = deaf;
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

    pub fn toggle_mute(&self) {
        let Some(en) = enumerator() else { return };
        let now = mic_muted(&en).unwrap_or(false);
        // Un-muting while deafened would leave you listening-deaf, so lift both together.
        if now {
            let _ = discord_output(&en, Some(false));
        }
        let ok = set_mic_muted(&en, !now);
        if let Ok(mut g) = self.state.lock() {
            if ok {
                g.muted = !now;
            }
            if now {
                g.deafened = false;
            }
        }
    }

    pub fn toggle_deafen(&self) {
        let Some(en) = enumerator() else { return };
        let deaf = discord_output(&en, None).unwrap_or(false);
        let next = !deaf;
        let found = discord_output(&en, Some(next)).is_some();
        let _ = set_mic_muted(&en, next);
        if let Ok(mut g) = self.state.lock() {
            g.deafened = next && found;
            g.muted = next;
        }
    }
}

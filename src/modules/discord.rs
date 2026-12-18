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
    eCapture, eRender, AudioSessionStateActive, AudioSessionStateExpired, EDataFlow, IAudioSessionControl2,
    IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
    DEVICE_STATE_ACTIVE,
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

/// Every active endpoint of one direction. Discord may use any of them, not just the default.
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

/// Sessions of `pids` on one endpoint, as (control, simple volume).
fn discord_sessions(dev: &IMMDevice, pids: &[u32]) -> Vec<(IAudioSessionControl2, ISimpleAudioVolume, bool)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
            return out;
        };
        let Ok(list) = mgr.GetSessionEnumerator() else {
            return out;
        };
        for i in 0..list.GetCount().unwrap_or(0) {
            let Ok(ctrl) = list.GetSession(i) else { continue };
            let state = ctrl.GetState().ok();
            if state == Some(AudioSessionStateExpired) {
                continue;
            }
            let Ok(c2) = ctrl.cast::<IAudioSessionControl2>() else { continue };
            if !pids.contains(&c2.GetProcessId().unwrap_or(0)) {
                continue;
            }
            let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() else { continue };
            out.push((c2, vol, state == Some(AudioSessionStateActive)));
        }
    }
    out
}

/// True when Discord holds an active capture (microphone) session on any input device.
fn has_active_capture(en: &IMMDeviceEnumerator, pids: &[u32]) -> bool {
    endpoints(en, eCapture)
        .iter()
        .any(|d| discord_sessions(d, pids).iter().any(|(_, _, active)| *active))
}

fn enumerator() -> Option<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok() }
}

/// True when every microphone is muted (None if there are none).
fn mic_muted(en: &IMMDeviceEnumerator) -> Option<bool> {
    let devs = endpoints(en, eCapture);
    let mut seen = false;
    let mut all = true;
    for d in &devs {
        let Ok(ep) = (unsafe { d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) }) else { continue };
        seen = true;
        if !unsafe { ep.GetMute().map(|b| b.as_bool()).unwrap_or(false) } {
            all = false;
        }
    }
    seen.then_some(all)
}

/// Mutes or unmutes every microphone so it works whichever one Discord is using.
fn set_mic_muted(en: &IMMDeviceEnumerator, mute: bool) -> bool {
    let mut ok = false;
    for d in endpoints(en, eCapture) {
        if let Ok(ep) = unsafe { d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) } {
            ok |= unsafe { ep.SetMute(mute, std::ptr::null()).is_ok() };
        }
    }
    ok
}

/// Mutes (or reads) Discord's playback sessions on every output device.
/// Returns whether all sessions found are muted, or None when Discord has none.
fn discord_output(en: &IMMDeviceEnumerator, set: Option<bool>) -> Option<bool> {
    let pids = discord_pids();
    if pids.is_empty() {
        return None;
    }
    let mut found = false;
    let mut all_muted = true;
    for dev in endpoints(en, eRender) {
        for (_, vol, _) in discord_sessions(&dev, &pids) {
            found = true;
            unsafe {
                if let Some(m) = set {
                    let _ = vol.SetMute(m, std::ptr::null());
                }
                if !vol.GetMute().map(|b| b.as_bool()).unwrap_or(false) {
                    all_muted = false;
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Live probe: `cargo test discord_live -- --ignored --nocapture`. Mutes every mic for a blink and restores it.
    #[test]
    #[ignore]
    fn discord_live() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let en = enumerator().expect("enumerator");
        println!("capture endpoints: {}", endpoints(&en, eCapture).len());
        println!("render endpoints: {}", endpoints(&en, eRender).len());
        let pids = discord_pids();
        println!("discord pids: {pids:?}");
        let before = mic_muted(&en);
        println!("mic muted before: {before:?}");
        println!("set mute -> {}", set_mic_muted(&en, true));
        println!("mic muted now: {:?}", mic_muted(&en));
        println!("restore -> {}", set_mic_muted(&en, before.unwrap_or(false)));
        println!("mic muted after: {:?}", mic_muted(&en));
        println!("discord output muted: {:?}", discord_output(&en, None));
        println!("in call: {}", has_active_capture(&en, &pids));
    }
}

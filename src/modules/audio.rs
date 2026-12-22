use std::cell::RefCell;

use windows::core::Interface;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::AUDIO_VOLUME_NOTIFICATION_DATA;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows_core::implement;
use windows::Win32::Media::Audio::{
    eConsole, eRender, AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionManager2,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

/// Tells the window that the master volume or mute changed. Windows calls this on its own
/// thread, so it only posts a message.
#[implement(IAudioEndpointVolumeCallback)]
struct VolumeEvents {
    hwnd: HWND,
    msg: u32,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeEvents_Impl {
    fn OnNotify(&self, _data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        unsafe { PostMessageW(Some(self.hwnd), self.msg, WPARAM(0), LPARAM(0)) }
    }
}

#[derive(Debug, Clone)]
pub struct AppAudioSession {
    pub pid: u32,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
}

/// Core Audio access for the default render device.
///
/// The endpoint interface is cached and reports volume changes through `VolumeEvents`;
/// `refresh_device` swaps it when the default output device changes.
pub struct AudioController {
    enumerator: Option<IMMDeviceEnumerator>,
    endpoint: RefCell<Option<IAudioEndpointVolume>>,
    events: IAudioEndpointVolumeCallback,
    device_id: RefCell<String>,
    /// Per-app volume interfaces from the last `list_app_sessions`, so dragging
    /// an app slider doesn't re-enumerate every session on each mouse move.
    session_cache: RefCell<Vec<(u32, ISimpleAudioVolume)>>,
    /// Volume interfaces of the app currently being played from (media source), with when they were found.
    source_cache: RefCell<Option<(String, std::time::Instant, Vec<ISimpleAudioVolume>)>>,
}

impl AudioController {
    pub fn new(hwnd: HWND, msg: u32) -> Self {
        let enumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok() };
        let me = Self {
            enumerator,
            endpoint: RefCell::new(None),
            events: VolumeEvents { hwnd, msg }.into(),
            device_id: RefCell::new(String::new()),
            session_cache: RefCell::new(Vec::new()),
            source_cache: RefCell::new(None),
        };
        me.refresh_device();
        me
    }

    /// Re-resolves the default output device; cheap, call every second or two.
    /// Returns the new device's friendly name when the default output changed
    /// (not on the first resolution), e.g. headphones connecting.
    pub fn refresh_device(&self) -> Option<String> {
        let en = self.enumerator.as_ref()?;
        unsafe {
            let Ok(dev) = en.GetDefaultAudioEndpoint(eRender, eConsole) else {
                *self.endpoint.borrow_mut() = None;
                self.device_id.borrow_mut().clear();
                return None;
            };
            let id = dev
                .GetId()
                .ok()
                .map(|p| {
                    let s = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0 as *const _));
                    s
                })
                .unwrap_or_default();
            if id != *self.device_id.borrow() || self.endpoint.borrow().is_none() {
                let had_device = !self.device_id.borrow().is_empty();
                let changed = had_device && id != *self.device_id.borrow();
                let ep: Option<IAudioEndpointVolume> = dev.Activate(CLSCTX_ALL, None).ok();
                if let Some(ep) = &ep {
                    let _ = ep.RegisterControlChangeNotify(&self.events);
                }
                if let Some(old) = std::mem::replace(&mut *self.endpoint.borrow_mut(), ep) {
                    let _ = old.UnregisterControlChangeNotify(&self.events);
                }
                *self.device_id.borrow_mut() = id;
                if changed {
                    return Some(device_name(&dev).unwrap_or_else(|| "Audio output".into()));
                }
            }
        }
        None
    }


    fn session_manager(&self) -> Option<IAudioSessionManager2> {
        unsafe {
            let dev = self
                .enumerator
                .as_ref()?
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()?;
            dev.Activate(CLSCTX_ALL, None).ok()
        }
    }

    pub fn get_master_volume(&self) -> (f32, bool) {
        let ep = self.endpoint.borrow().clone();
        let Some(ep) = ep else {
            return (0.5, false);
        };
        unsafe {
            let vol = ep.GetMasterVolumeLevelScalar().unwrap_or(0.5);
            let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            (vol.clamp(0.0, 1.0), muted)
        }
    }

    pub fn set_master_volume(&self, ratio: f32) {
        if let Some(ep) = self.endpoint.borrow().as_ref() {
            unsafe {
                let r = ratio.clamp(0.0, 1.0);
                let _ = ep.SetMasterVolumeLevelScalar(r, std::ptr::null());
                // Raising the volume implies the user wants to hear it.
                if r > 0.0 && ep.GetMute().map(|b| b.as_bool()).unwrap_or(false) {
                    let _ = ep.SetMute(false, std::ptr::null());
                }
            }
        }
    }

    pub fn toggle_master_mute(&self) -> bool {
        let Some(ep) = self.endpoint.borrow().clone() else {
            return false;
        };
        unsafe {
            let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let next = !muted;
            let _ = ep.SetMute(next, std::ptr::null());
            next
        }
    }

    fn for_each_session(&self, mut f: impl FnMut(u32, &IAudioSessionControl2, &ISimpleAudioVolume) -> bool) {
        let Some(mgr) = self.session_manager() else {
            return;
        };
        let Ok(en) = (unsafe { mgr.GetSessionEnumerator() }) else {
            return;
        };
        let count = unsafe { en.GetCount().unwrap_or(0) };
        for i in 0..count {
            unsafe {
                let Ok(ctrl) = en.GetSession(i) else { continue };
                if ctrl.GetState().map(|s| s == AudioSessionStateExpired).unwrap_or(false) {
                    continue;
                }
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else { continue };
                let pid = ctrl2.GetProcessId().unwrap_or(0);
                if pid == 0 {
                    continue;
                }
                let Ok(simple) = ctrl.cast::<ISimpleAudioVolume>() else { continue };
                if !f(pid, &ctrl2, &simple) {
                    return;
                }
            }
        }
    }

    pub fn list_app_sessions(&self) -> Vec<AppAudioSession> {
        let names = snapshot_process_names();
        let mut out: Vec<AppAudioSession> = Vec::new();
        let mut cache = Vec::new();
        self.for_each_session(|pid, _, simple| {
            cache.push((pid, simple.clone()));
            if out.iter().any(|s| s.pid == pid) {
                return true;
            }
            let (vol, muted) = unsafe {
                (
                    simple.GetMasterVolume().unwrap_or(1.0),
                    simple.GetMute().map(|b| b.as_bool()).unwrap_or(false),
                )
            };
            let exe = names
                .iter()
                .find(|(p, _)| *p == pid)
                .map(|(_, n)| n.clone())
                .unwrap_or_else(|| format!("PID {pid}"));
            out.push(AppAudioSession {
                pid,
                name: pretty_exe(&exe),
                volume: vol.clamp(0.0, 1.0),
                muted,
            });
            true
        });
        *self.session_cache.borrow_mut() = cache;
        out
    }

    pub fn set_app_volume(&self, target_pid: u32, ratio: f32) {
        let ratio = ratio.clamp(0.0, 1.0);
        let mut hit = false;
        for (pid, simple) in self.session_cache.borrow().iter() {
            if *pid == target_pid {
                // A cached session that has since closed just returns an error.
                hit |= unsafe { simple.SetMasterVolume(ratio, std::ptr::null()) }.is_ok();
            }
        }
        if hit {
            return;
        }
        self.for_each_session(|pid, _, simple| {
            if pid == target_pid {
                unsafe {
                    let _ = simple.SetMasterVolume(ratio.clamp(0.0, 1.0), std::ptr::null());
                }
            }
            true
        });
    }

    /// Audio sessions belonging to the media source app ("Spotify.exe", a Store app id, a browser…).
    fn source_sessions(&self, app_id: &str) -> Vec<ISimpleAudioVolume> {
        if let Some((id, at, v)) = self.source_cache.borrow().as_ref() {
            if id == app_id && at.elapsed().as_millis() < if v.is_empty() { 1500 } else { 3000 } {
                return v.clone();
            }
        }
        let token = app_token(app_id);
        let mut found = Vec::new();
        if token.len() >= 3 {
            let names = snapshot_process_names();
            self.for_each_session(|pid, _, simple| {
                let hit = names.iter().any(|(p, n)| {
                    if *p != pid {
                        return false;
                    }
                    let exe = n.to_ascii_lowercase();
                    let exe = exe.trim_end_matches(".exe");
                    exe.len() >= 3 && (exe.contains(&token) || token.contains(exe))
                });
                if hit {
                    found.push(simple.clone());
                }
                true
            });
        }
        *self.source_cache.borrow_mut() = Some((app_id.to_string(), std::time::Instant::now(), found.clone()));
        found
    }

    /// (volume, muted) of the app that is playing the current media, if it has an audio session.
    pub fn source_volume(&self, app_id: &str) -> Option<(f32, bool)> {
        let sessions = self.source_sessions(app_id);
        let first = sessions.first()?;
        unsafe {
            let vol = first.GetMasterVolume().ok()?;
            let muted = first.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            Some((vol.clamp(0.0, 1.0), muted))
        }
    }

    /// Sets the playing app's own volume (Spotify's slider), not the PC master volume.
    pub fn set_source_volume(&self, app_id: &str, ratio: f32) -> bool {
        let mut ok = false;
        for s in self.source_sessions(app_id) {
            unsafe {
                ok |= s.SetMasterVolume(ratio.clamp(0.0, 1.0), std::ptr::null()).is_ok();
                if ratio > 0.0 {
                    let _ = s.SetMute(false, std::ptr::null());
                }
            }
        }
        if !ok {
            *self.source_cache.borrow_mut() = None;
        }
        ok
    }

    pub fn toggle_source_mute(&self, app_id: &str) -> Option<bool> {
        let sessions = self.source_sessions(app_id);
        let now = unsafe { sessions.first()?.GetMute().map(|b| b.as_bool()).unwrap_or(false) };
        for s in &sessions {
            unsafe {
                let _ = s.SetMute(!now, std::ptr::null());
            }
        }
        Some(!now)
    }

    pub fn toggle_app_mute(&self, target_pid: u32) -> Option<bool> {
        let mut result = None;
        self.for_each_session(|pid, _, simple| {
            if pid == target_pid {
                unsafe {
                    let next = !simple.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    let _ = simple.SetMute(next, std::ptr::null());
                    result = Some(next);
                }
            }
            true
        });
        result
    }
}

/// Lowercase name to look for in process names: "Spotify.exe" -> "spotify",
/// "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify" -> "spotify".
fn app_token(app_id: &str) -> String {
    let id = app_id.rsplit('!').next().unwrap_or(app_id).to_ascii_lowercase();
    let id = id.rsplit(['\\', '/']).next().unwrap_or(&id).to_string();
    id.trim_end_matches(".exe").to_string()
}

/// "msedge.exe" -> "Msedge", "Spotify.exe" -> "Spotify", with a few well-known names.
pub fn pretty_exe(exe: &str) -> String {
    let base = exe
        .strip_suffix(".exe")
        .or_else(|| exe.strip_suffix(".EXE"))
        .unwrap_or(exe);
    let l = base.to_ascii_lowercase();
    let known = [
        ("msedge", "Edge"),
        ("chrome", "Chrome"),
        ("firefox", "Firefox"),
        ("vivaldi", "Vivaldi"),
        ("discord", "Discord"),
        ("spotify", "Spotify"),
        ("steamwebhelper", "Steam"),
        ("vlc", "VLC"),
        ("potplayermini64", "PotPlayer"),
        ("valorant-win64-shipping", "VALORANT"),
        ("riotclientux", "Riot Client"),
        ("whatsapp", "WhatsApp"),
        ("ms-teams", "Teams"),
        ("obs64", "OBS"),
    ];
    for (needle, name) in known {
        if l == needle {
            return name.to_string();
        }
    }
    let mut c = base.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => exe.to_string(),
    }
}

fn snapshot_process_names() -> Vec<(u32, String)> {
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
                out.push((
                    pe.th32ProcessID,
                    String::from_utf16_lossy(&pe.szExeFile[..end]),
                ));
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = windows::Win32::Foundation::CloseHandle(snap);
    }
    out
}

fn device_name(dev: &windows::Win32::Media::Audio::IMMDevice) -> Option<String> {
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
    use windows::Win32::System::Com::STGM_READ;
    unsafe {
        let store = dev.OpenPropertyStore(STGM_READ).ok()?;
        let v = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
        let p = PropVariantToStringAlloc(&v).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.filter(|s| !s.is_empty())
    }
}

/// Heuristic: does this output look like headphones/earbuds?
pub fn looks_like_headphones(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["head", "buds", "airpods", "earphone", "hands-free", "wh-", "wf-", "bluetooth"]
        .iter()
        .any(|k| n.contains(k))
}

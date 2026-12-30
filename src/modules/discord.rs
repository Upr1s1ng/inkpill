//! Discord voice awareness and mute/deafen control through Discord's local RPC.
//!
//! Inkpill talks to the running Discord client over its named pipe (`discord-ipc-N`),
//! the same interface overlays and Stream Deck plugins use. It needs a free Discord
//! application of the user's own (client id + secret in `discord.json`) and a one-time
//! "Authorize" click inside Discord. After that Mute/Deafen are real Discord commands
//! (no keybinds, no focus changes) and the state shown is read back from Discord itself.
//!
//! A second thread-free helper detects whether the user is in a voice call by looking for
//! an active microphone session owned by Discord.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::core::Interface;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Pipes::PeekNamedPipe;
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

use crate::config::{app_data_dir, AppConfig};
use crate::json_mini::{self, JsonVal};
use crate::modules::lyrics::{url_encode, winhttp_post_form};

/// Where the RPC connection stands; drives what the Discord bar offers.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum RpcStatus {
    /// No client id / secret yet (`discord.json`).
    #[default]
    NeedsSetup,
    /// Discord is not running or the pipe is not up yet.
    Offline,
    /// Waiting for the user to press Authorize inside Discord.
    Authorizing,
    Ready,
    Error(String),
}

/// Someone in the voice channel the user is connected to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VoiceUser {
    pub id: String,
    pub name: String,
    /// Discord's per-user volume for this person, 0..=200 (100 = normal).
    pub volume: f32,
    /// Muted for the user only (not for the room).
    pub muted: bool,
    /// They muted / deafened themselves (or were server-muted).
    pub self_mute: bool,
    pub self_deaf: bool,
    pub is_me: bool,
    /// Currently talking (from Discord's SPEAKING_START / SPEAKING_STOP events).
    pub speaking: bool,
    /// Discord avatar hash (empty = default avatar).
    pub avatar: String,
}

/// A decoded avatar (premultiplied BGRA).
pub struct AvatarImg {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

static AVATARS: Mutex<Option<std::collections::HashMap<String, Option<Arc<AvatarImg>>>>> = Mutex::new(None);

/// Cache key for a user's avatar.
pub fn avatar_key(u: &VoiceUser) -> String {
    format!("{}/{}", u.id, u.avatar)
}

/// Returns the avatar once downloaded; the first call starts the download in the background.
pub fn avatar_for(u: &VoiceUser) -> Option<Arc<AvatarImg>> {
    let key = avatar_key(u);
    {
        let mut g = AVATARS.lock().ok()?;
        let map = g.get_or_insert_with(Default::default);
        if let Some(v) = map.get(&key) {
            return v.clone();
        }
        map.insert(key.clone(), None); // pending / failed: never retried this run
    }
    let (id, hash) = (u.id.clone(), u.avatar.clone());
    std::thread::spawn(move || {
        let path = if hash.is_empty() {
            let n = id.parse::<u64>().map(|v| (v >> 22) % 6).unwrap_or(0);
            format!("/embed/avatars/{n}.png")
        } else {
            format!("/avatars/{id}/{hash}.png?size=64")
        };
        let Some(bytes) = crate::modules::lyrics::winhttp_bytes("cdn.discordapp.com", &path) else { return };
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let wic: Result<windows::Win32::Graphics::Imaging::IWICImagingFactory, _> =
                CoCreateInstance(&windows::Win32::Graphics::Imaging::CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER);
            let Ok(wic) = wic else { return };
            if let Some((w, h, bgra)) = crate::modules::media::decode_image(&wic, &bytes, 64) {
                if let Ok(mut g) = AVATARS.lock() {
                    g.get_or_insert_with(Default::default).insert(key, Some(Arc::new(AvatarImg { w, h, bgra })));
                }
            }
        }
    });
    None
}

#[derive(Debug, Clone, Default)]
pub struct DiscordVoiceState {
    pub discord_running: bool,
    /// Heuristic: Discord holds an active microphone session (used before RPC is linked).
    pub in_call: bool,
    /// Real Discord state (read back over RPC).
    pub muted: bool,
    pub deafened: bool,
    pub rpc: RpcStatus,
    /// Voice channel the user is in (`Some` as soon as RPC reports one).
    pub channel: Option<String>,
    pub users: Vec<VoiceUser>,
    /// Discord's own mic (0..=100) and speaker (0..=200) volume sliders.
    pub input_vol: f32,
    pub output_vol: f32,
}

impl DiscordVoiceState {
    /// In a voice call: from Discord itself once linked, else from the mic-session heuristic.
    pub fn in_voice(&self) -> bool {
        if self.rpc == RpcStatus::Ready {
            self.channel.is_some()
        } else {
            self.in_call
        }
    }
}

/// Id of the channel in a `GET_SELECTED_VOICE_CHANNEL` reply (empty when not in one).
fn channel_id(v: &JsonVal) -> String {
    jget(v, "data").and_then(|d| jget(d, "id")).and_then(JsonVal::as_str).unwrap_or("").to_string()
}

/// Parses a `GET_SELECTED_VOICE_CHANNEL` reply: channel name and everyone connected to it.
fn parse_channel(v: &JsonVal, my_id: &str) -> (Option<String>, Vec<VoiceUser>) {
    let Some(d) = jget(v, "data") else { return (None, Vec::new()) };
    if jget(d, "id").and_then(JsonVal::as_str).is_none() {
        return (None, Vec::new());
    }
    let name = jget(d, "name").and_then(JsonVal::as_str).map(str::trim).filter(|n| !n.is_empty());
    let mut users = Vec::new();
    if let Some(JsonVal::Arr(list)) = jget(d, "voice_states") {
        for e in list {
            let Some(u) = jget(e, "user") else { continue };
            let Some(id) = jget(u, "id").and_then(JsonVal::as_str) else { continue };
            let pick = |o: &JsonVal, k: &str| jget(o, k).and_then(JsonVal::as_str).map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
            let name = pick(e, "nick").or_else(|| pick(u, "global_name")).or_else(|| pick(u, "username")).unwrap_or_else(|| "Unknown".into());
            let vs = jget(e, "voice_state");
            let flag = |k: &str| vs.and_then(|o| jget(o, k)).and_then(JsonVal::as_bool).unwrap_or(false);
            users.push(VoiceUser {
                id: id.to_string(),
                name,
                volume: jget(e, "volume").and_then(JsonVal::as_f64).unwrap_or(100.0) as f32,
                muted: jget(e, "mute").and_then(JsonVal::as_bool).unwrap_or(false),
                self_mute: flag("self_mute") || flag("mute"),
                self_deaf: flag("self_deaf") || flag("deaf"),
                is_me: id == my_id,
                speaking: false,
                avatar: pick(u, "avatar").unwrap_or_default(),
            });
        }
    }
    users.sort_by(|a, b| b.is_me.cmp(&a.is_me).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    let title = name.map(str::to_string).unwrap_or_else(|| "Private call".into());
    (Some(title), users)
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


// ---- RPC ----------------------------------------------------------------------

const REDIRECT: &str = "http://localhost";

pub fn setup_path() -> std::path::PathBuf {
    app_data_dir().join("discord.json")
}

fn token_path() -> std::path::PathBuf {
    app_data_dir().join("discord_token.json")
}

/// Creates a template `discord.json` when missing and returns its path.
pub fn ensure_setup_file() -> std::path::PathBuf {
    let p = setup_path();
    if !p.exists() {
        let _ = fs::create_dir_all(app_data_dir());
        let _ = fs::write(&p, "{\n  \"client_id\": \"\",\n  \"client_secret\": \"\"\n}\n");
    }
    p
}

fn jget<'a>(v: &'a JsonVal, k: &str) -> Option<&'a JsonVal> {
    match v {
        JsonVal::Obj(m) => m.get(k),
        _ => None,
    }
}

fn load_creds() -> Option<(String, String)> {
    let raw = fs::read_to_string(setup_path()).ok()?;
    let v = json_mini::parse(&raw).ok()?;
    let id = jget(&v, "client_id")?.as_str()?.trim().to_string();
    let secret = jget(&v, "client_secret")?.as_str()?.trim().to_string();
    // Tolerate pasted quotes/spaces; a Discord client id is all digits.
    let id = id.trim_matches(|c: char| c == '"' || c.is_whitespace()).to_string();
    let secret = secret.trim_matches(|c: char| c == '"' || c.is_whitespace()).to_string();
    (id.len() >= 15 && id.bytes().all(|b| b.is_ascii_digit()) && !secret.is_empty()).then_some((id, secret))
}

#[derive(Clone)]
struct Token {
    access: String,
    refresh: String,
    expires_at: u64,
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn load_token() -> Option<Token> {
    let v = json_mini::parse(&crate::util::read_secret(token_path())?).ok()?;
    Some(Token {
        access: jget(&v, "access_token")?.as_str()?.to_string(),
        refresh: jget(&v, "refresh_token").and_then(JsonVal::as_str).unwrap_or("").to_string(),
        expires_at: jget(&v, "expires_at").and_then(JsonVal::as_f64).unwrap_or(0.0) as u64,
    })
}

fn save_token(t: &Token) {
    let body = format!(
        "{{\"access_token\":\"{}\",\"refresh_token\":\"{}\",\"expires_at\":{}}}",
        t.access, t.refresh, t.expires_at
    );
    crate::util::write_secret(token_path(), &body);
}

/// Exchanges an authorization code or refresh token for tokens.
fn token_request(id: &str, secret: &str, grant: &str, key: &str, value: &str) -> Result<Token, String> {
    if grant != "authorization_code" {
        return token_request_with(id, secret, grant, key, value, REDIRECT);
    }
    // Discord compares the redirect string literally; accept either spelling in the portal.
    match token_request_with(id, secret, grant, key, value, REDIRECT) {
        Err(e) if e.to_lowercase().contains("redirect") => {
            token_request_with(id, secret, grant, key, value, "http://localhost/")
                .map_err(|_| "Redirect mismatch: add http://localhost under OAuth2 > Redirects and save".to_string())
        }
        r => r,
    }
}

fn token_request_with(id: &str, secret: &str, grant: &str, key: &str, value: &str, redirect: &str) -> Result<Token, String> {
    let mut body = format!(
        "client_id={}&client_secret={}&grant_type={}&{}={}",
        url_encode(id),
        url_encode(secret),
        grant,
        key,
        url_encode(value)
    );
    if grant == "authorization_code" {
        body.push_str(&format!("&redirect_uri={}", url_encode(redirect)));
    }
    let resp = winhttp_post_form("discord.com", "/api/oauth2/token", &body)?;
    let v = json_mini::parse(&resp).map_err(|_| "bad token response".to_string())?;
    if let Some(e) = jget(&v, "error_description").or_else(|| jget(&v, "error")).and_then(JsonVal::as_str) {
        return Err(e.to_string());
    }
    let access = jget(&v, "access_token").and_then(JsonVal::as_str).ok_or("no access token")?.to_string();
    let refresh = jget(&v, "refresh_token").and_then(JsonVal::as_str).unwrap_or("").to_string();
    let ttl = jget(&v, "expires_in").and_then(JsonVal::as_f64).unwrap_or(600_000.0) as u64;
    Ok(Token { access, refresh, expires_at: now_secs() + ttl.saturating_sub(300) })
}

fn write_frame(f: &mut File, op: u32, json: &str) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(8 + json.len());
    buf.extend_from_slice(&op.to_le_bytes());
    buf.extend_from_slice(&(json.len() as u32).to_le_bytes());
    buf.extend_from_slice(json.as_bytes());
    f.write_all(&buf)?;
    f.flush()
}

fn read_frame(f: &mut File) -> std::io::Result<(u32, String)> {
    let mut head = [0u8; 8];
    f.read_exact(&mut head)?;
    let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    if len > 1 << 20 {
        return Err(std::io::Error::other("oversized frame"));
    }
    let mut body = vec![0u8; len];
    f.read_exact(&mut body)?;
    Ok((op, String::from_utf8_lossy(&body).into_owned()))
}

struct Rpc {
    f: File,
    nonce: u64,
    /// The pipe broke or Discord closed it: the session must end (a mere rejected command must not).
    dead: bool,
    /// Ids of the people talking right now, kept current from dispatched speaking events.
    speaking: std::collections::HashSet<String>,
    /// Channel whose speaking events we are subscribed to.
    subbed: String,
}

impl Rpc {
    /// Sends a command and waits for its reply, skipping unrelated dispatch events.
    fn call(&mut self, cmd: &str, args: &str) -> Result<JsonVal, String> {
        self.call_evt(cmd, None, args)
    }

    /// Tracks SPEAKING_START / SPEAKING_STOP dispatches; returns true when the set changed.
    fn note_event(&mut self, v: &JsonVal) -> bool {
        let evt = jget(v, "evt").and_then(JsonVal::as_str).unwrap_or("");
        let uid = jget(v, "data").and_then(|d| jget(d, "user_id")).and_then(JsonVal::as_str);
        match (evt, uid) {
            ("SPEAKING_START", Some(u)) => self.speaking.insert(u.to_string()),
            ("SPEAKING_STOP", Some(u)) => self.speaking.remove(u),
            _ => false,
        }
    }

    /// Reads whatever frames are already waiting on the pipe (never blocks when it is empty).
    fn drain_events(&mut self) -> bool {
        let mut changed = false;
        loop {
            let mut avail = 0u32;
            let h = HANDLE(self.f.as_raw_handle());
            if unsafe { PeekNamedPipe(h, None, 0, None, Some(&mut avail), None) }.is_err() {
                self.dead = true;
                return changed;
            }
            if avail < 8 {
                return changed;
            }
            match read_frame(&mut self.f) {
                Ok((1, body)) => {
                    if let Ok(v) = json_mini::parse(&body) {
                        changed |= self.note_event(&v);
                    }
                }
                Ok((3, body)) => {
                    let _ = write_frame(&mut self.f, 4, &body);
                }
                Ok((2, _)) | Err(_) => {
                    self.dead = true;
                    return changed;
                }
                Ok(_) => {}
            }
        }
    }

    fn call_evt(&mut self, cmd: &str, evt: Option<&str>, args: &str) -> Result<JsonVal, String> {
        self.nonce += 1;
        let n = format!("n{}", self.nonce);
        let evt_part = evt.map(|e| format!(",\"evt\":\"{e}\"")).unwrap_or_default();
        let msg = format!("{{\"cmd\":\"{cmd}\"{evt_part},\"args\":{args},\"nonce\":\"{n}\"}}");
        if let Err(e) = write_frame(&mut self.f, 1, &msg) {
            self.dead = true;
            return Err(e.to_string());
        }
        loop {
            let (op, body) = match read_frame(&mut self.f) {
                Ok(r) => r,
                Err(e) => {
                    self.dead = true;
                    return Err(e.to_string());
                }
            };
            match op {
                2 => {
                    self.dead = true;
                    return Err(close_reason(&body));
                }
                3 => {
                    let _ = write_frame(&mut self.f, 4, &body);
                }
                1 => {
                    let Ok(v) = json_mini::parse(&body) else { continue };
                    self.note_event(&v);
                    if jget(&v, "nonce").and_then(JsonVal::as_str) == Some(n.as_str()) {
                        if jget(&v, "evt").and_then(JsonVal::as_str) == Some("ERROR") {
                            let m = jget(&v, "data").and_then(|d| jget(d, "message")).and_then(JsonVal::as_str).unwrap_or("rejected");
                            return Err(m.to_string());
                        }
                        return Ok(v);
                    }
                }
                _ => {}
            }
        }
    }
}

fn close_reason(body: &str) -> String {
    json_mini::parse(body)
        .ok()
        .and_then(|v| jget(&v, "message").and_then(JsonVal::as_str).map(str::to_string))
        .unwrap_or_else(|| "Discord closed the connection".into())
}

fn open_pipe() -> Option<File> {
    (0..10).find_map(|i| OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{i}")).ok())
}

enum Cmd {
    /// Absolute (mute, deaf) target, taken from the optimistic UI state: sending a toggle would
    /// be computed against the already-flipped state and cancel itself out.
    SetVoice(bool, bool),
    Leave,
    UserVolume(String, f32),
    UserMute(String, bool),
    InputVol(f32),
    OutputVol(f32),
}

impl Cmd {
    /// Commands that only matter in their latest form (slider drags): later ones replace earlier.
    fn key(&self) -> Option<String> {
        match self {
            Cmd::UserVolume(id, _) => Some(format!("uv{id}")),
            Cmd::UserMute(id, _) => Some(format!("um{id}")),
            Cmd::InputVol(_) => Some("in".into()),
            Cmd::OutputVol(_) => Some("out".into()),
            Cmd::SetVoice(..) => Some("voice".into()),
            _ => None,
        }
    }
}

/// Drops superseded slider commands, keeping order otherwise.
fn coalesce(cmds: Vec<Cmd>) -> Vec<Cmd> {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<Cmd> = cmds
        .into_iter()
        .rev()
        .filter(|c| c.key().map(|k| seen.insert(k)).unwrap_or(true))
        .collect();
    out.reverse();
    out
}

/// One connection's lifetime: handshake, authorize if needed, then poll/command until it breaks.
fn session(
    id: &str,
    secret: &str,
    st: &Arc<Mutex<DiscordVoiceState>>,
    rx: &std::sync::mpsc::Receiver<Cmd>,
    stop: &AtomicBool,
    reset: &AtomicBool,
) -> Result<(), String> {
    let set_rpc = |r: RpcStatus| {
        if let Ok(mut g) = st.lock() {
            g.rpc = r;
        }
    };
    reset.store(false, Ordering::Relaxed);
    let Some(f) = open_pipe() else {
        set_rpc(RpcStatus::Offline);
        return Ok(());
    };
    let mut rpc = Rpc { f, nonce: 0, dead: false, speaking: Default::default(), subbed: String::new() };
    write_frame(&mut rpc.f, 0, &format!("{{\"v\":1,\"client_id\":\"{id}\"}}")).map_err(|e| e.to_string())?;
    // READY (or a CLOSE explaining why not, e.g. an invalid client id).
    loop {
        let (op, body) = read_frame(&mut rpc.f).map_err(|e| e.to_string())?;
        if op == 2 {
            return Err(close_reason(&body));
        }
        if json_mini::parse(&body).ok().and_then(|v| jget(&v, "evt").and_then(JsonVal::as_str).map(|s| s == "READY")) == Some(true) {
            break;
        }
    }

    // Authenticate with a stored token (refreshing it when stale), else ask for authorization.
    let mut token = load_token();
    if let Some(t) = &token {
        if t.expires_at <= now_secs() && !t.refresh.is_empty() {
            token = token_request(id, secret, "refresh_token", "refresh_token", &t.refresh).ok();
            if let Some(t) = &token {
                save_token(t);
            }
        }
    }
    let user_id = |v: &JsonVal| jget(v, "data").and_then(|d| jget(d, "user")).and_then(|u| jget(u, "id")).and_then(JsonVal::as_str).unwrap_or("").to_string();
    let mut my_id = String::new();
    let mut authed = false;
    if let Some(t) = &token {
        if let Ok(v) = rpc.call("AUTHENTICATE", &format!("{{\"access_token\":\"{}\"}}", t.access)) {
            my_id = user_id(&v);
            authed = true;
        }
    }
    if !authed {
        set_rpc(RpcStatus::Authorizing);
        let resp = rpc.call("AUTHORIZE", &format!("{{\"client_id\":\"{id}\",\"scopes\":[\"rpc\",\"rpc.voice.read\",\"rpc.voice.write\"]}}"))?;
        let code = jget(&resp, "data").and_then(|d| jget(d, "code")).and_then(JsonVal::as_str).ok_or("no authorization code")?.to_string();
        let t = token_request(id, secret, "authorization_code", "code", &code)?;
        save_token(&t);
        my_id = user_id(&rpc.call("AUTHENTICATE", &format!("{{\"access_token\":\"{}\"}}", t.access))?);
    }
    set_rpc(RpcStatus::Ready);

    let apply = |v: &JsonVal| {
        if let Some(d) = jget(v, "data") {
            if let Ok(mut g) = st.lock() {
                if let Some(JsonVal::Bool(b)) = jget(d, "mute") {
                    g.muted = *b;
                }
                if let Some(JsonVal::Bool(b)) = jget(d, "deaf") {
                    g.deafened = *b;
                }
                if let Some(x) = jget(d, "input").and_then(|i| jget(i, "volume")).and_then(JsonVal::as_f64) {
                    g.input_vol = x as f32;
                }
                if let Some(x) = jget(d, "output").and_then(|i| jget(i, "volume")).and_then(JsonVal::as_f64) {
                    g.output_vol = x as f32;
                }
            }
        }
    };
    // Voice settings plus the channel and its people. A rejected channel query (no call, or a
    // scope Discord withheld) just means "nobody to show"; only a broken pipe ends the session.
    let refresh = |rpc: &mut Rpc| -> Result<(), String> {
        let v = rpc.call("GET_VOICE_SETTINGS", "{}")?;
        apply(&v);
        let mut chan_reply = JsonVal::Null;
        let (channel, users) = match rpc.call("GET_SELECTED_VOICE_CHANNEL", "{}") {
            Ok(v) => {
                let r = parse_channel(&v, &my_id);
                chan_reply = v;
                r
            }
            Err(e) if rpc.dead => return Err(e),
            Err(_) => (None, Vec::new()),
        };
        // Follow the channel with the speaking subscriptions (Discord drops them on leave).
        let cid = channel_id(&chan_reply);
        if cid != rpc.subbed {
            rpc.speaking.clear();
            if !cid.is_empty() {
                for evt in ["SPEAKING_START", "SPEAKING_STOP"] {
                    let _ = rpc.call_evt("SUBSCRIBE", Some(evt), &format!("{{\"channel_id\":\"{cid}\"}}"));
                }
            }
            rpc.subbed = cid;
        }
        let mut users = users;
        for u in &mut users {
            u.speaking = rpc.speaking.contains(&u.id);
        }
        if let Ok(mut g) = st.lock() {
            g.channel = channel;
            g.users = users;
        }
        Ok(())
    };
    refresh(&mut rpc)?;
    let mut last_refresh = std::time::Instant::now();
    while !stop.load(Ordering::Relaxed) {
        if reset.swap(false, Ordering::Relaxed) {
            return Ok(());
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(first) => {
                let mut batch = vec![first];
                while let Ok(c) = rx.try_recv() {
                    batch.push(c);
                }
                for cmd in coalesce(batch) {
                    let (name, args) = match &cmd {
                        Cmd::SetVoice(m, d) => ("SET_VOICE_SETTINGS", format!("{{\"mute\":{m},\"deaf\":{d}}}")),
                        Cmd::Leave => ("SELECT_VOICE_CHANNEL", "{\"channel_id\":null,\"force\":true}".to_string()),
                        Cmd::UserVolume(id, v) => ("SET_USER_VOICE_SETTINGS", format!("{{\"user_id\":\"{id}\",\"volume\":{}}}", v.round() as i32)),
                        Cmd::UserMute(id, b) => ("SET_USER_VOICE_SETTINGS", format!("{{\"user_id\":\"{id}\",\"mute\":{b}}}")),
                        Cmd::InputVol(v) => ("SET_VOICE_SETTINGS", format!("{{\"input\":{{\"volume\":{}}}}}", v.round() as i32)),
                        Cmd::OutputVol(v) => ("SET_VOICE_SETTINGS", format!("{{\"output\":{{\"volume\":{}}}}}", v.round() as i32)),
                    };
                    match rpc.call(name, &args) {
                        Ok(v) if name == "SET_VOICE_SETTINGS" => apply(&v),
                        Ok(_) => {}
                        Err(e) if rpc.dead => return Err(e),
                        Err(_) => {}
                    }
                }
                refresh(&mut rpc)?;
                last_refresh = std::time::Instant::now();
            }
            Err(RecvTimeoutError::Timeout) => {
                // Cheap path every 100 ms: pick up speaking events; the full poll stays at 700 ms.
                let changed = rpc.drain_events();
                if rpc.dead {
                    return Err("Discord closed the connection".into());
                }
                if last_refresh.elapsed() >= Duration::from_millis(700) {
                    refresh(&mut rpc)?;
                    last_refresh = std::time::Instant::now();
                } else if changed {
                    if let Ok(mut g) = st.lock() {
                        for u in &mut g.users {
                            u.speaking = rpc.speaking.contains(&u.id);
                        }
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
    Ok(())
}

pub struct DiscordController {
    pub state: Arc<Mutex<DiscordVoiceState>>,
    stop_flag: Arc<AtomicBool>,
    reset_flag: Arc<AtomicBool>,
    tx: Mutex<Option<Sender<Cmd>>>,
    rx: Mutex<Option<std::sync::mpsc::Receiver<Cmd>>>,
}

impl DiscordController {
    pub fn new(_cfg: &AppConfig) -> Self {
        let (tx, rx) = channel();
        Self {
            state: Arc::new(Mutex::new(DiscordVoiceState::default())),
            stop_flag: Arc::new(AtomicBool::new(false)),
            reset_flag: Arc::new(AtomicBool::new(false)),
            tx: Mutex::new(Some(tx)),
            rx: Mutex::new(Some(rx)),
        }
    }

    pub fn start(&self) {
        // Presence / in-call detection.
        let st = self.state.clone();
        let stop = self.stop_flag.clone();
        std::thread::Builder::new()
            .name("inkpill-discord".into())
            .spawn(move || {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                }
                let en = enumerator();
                while !stop.load(Ordering::Relaxed) {
                    let pids = discord_pids();
                    let running = !pids.is_empty();
                    // Discord itself says it once it is linked.
                    let linked = st.lock().is_ok_and(|g| g.rpc == RpcStatus::Ready);
                    let in_call = running && !linked && en.as_ref().is_some_and(|e| has_active_capture(e, &pids));
                    if let Ok(mut g) = st.lock() {
                        g.discord_running = running;
                        g.in_call = in_call;
                    }
                    // Looking at every process and microphone was half of the idle processor time.
                    std::thread::sleep(Duration::from_secs(5));
                }
            })
            .ok();

        // RPC connection.
        let Some(rx) = self.rx.lock().ok().and_then(|mut g| g.take()) else { return };
        let st = self.state.clone();
        let stop = self.stop_flag.clone();
        let reset = self.reset_flag.clone();
        std::thread::Builder::new()
            .name("inkpill-discord-rpc".into())
            .spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let Some((id, secret)) = load_creds() else {
                        if let Ok(mut g) = st.lock() {
                            g.rpc = RpcStatus::NeedsSetup;
                        }
                        std::thread::sleep(Duration::from_secs(2));
                        continue;
                    };
                    match session(&id, &secret, &st, &rx, &stop, &reset) {
                        Ok(()) => {}
                        Err(e) => {
                            if let Ok(mut g) = st.lock() {
                                g.rpc = RpcStatus::Error(e);
                            }
                        }
                    }
                    // Commands queued while disconnected would fire later by surprise.
                    while rx.try_recv().is_ok() {}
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

    fn send(&self, c: Cmd) {
        if let Some(tx) = self.tx.lock().ok().and_then(|g| g.clone()) {
            let _ = tx.send(c);
        }
    }

    /// Flips the shown state at once (the real Discord reply corrects it a moment later), so the
    /// buttons feel instant instead of waiting on the RPC round trip.
    pub fn toggle_mute(&self) {
        if let Ok(mut g) = self.state.lock() {
            if g.deafened && g.muted {
                g.deafened = false;
                g.muted = false;
            } else {
                g.muted = !g.muted;
            }
        }
        let (m, d) = self.state.lock().map(|g| (g.muted, g.deafened)).unwrap_or((false, false));
        self.send(Cmd::SetVoice(m, d));
    }

    pub fn toggle_deafen(&self) {
        if let Ok(mut g) = self.state.lock() {
            g.deafened = !g.deafened;
            g.muted = g.deafened;
        }
        let (m, d) = self.state.lock().map(|g| (g.muted, g.deafened)).unwrap_or((false, false));
        self.send(Cmd::SetVoice(m, d));
    }

    pub fn leave_call(&self) {
        self.send(Cmd::Leave);
    }

    /// Discord's per-user volume, 0..=200.
    pub fn set_user_volume(&self, id: &str, vol: f32) {
        self.send(Cmd::UserVolume(id.to_string(), vol.clamp(0.0, 200.0)));
        if let Ok(mut g) = self.state.lock() {
            if let Some(u) = g.users.iter_mut().find(|u| u.id == id) {
                u.volume = vol.clamp(0.0, 200.0);
            }
        }
    }

    pub fn set_user_muted(&self, id: &str, mute: bool) {
        self.send(Cmd::UserMute(id.to_string(), mute));
        if let Ok(mut g) = self.state.lock() {
            if let Some(u) = g.users.iter_mut().find(|u| u.id == id) {
                u.muted = mute;
            }
        }
    }

    /// Discord's own microphone volume, 0..=100.
    pub fn set_input_volume(&self, vol: f32) {
        let v = vol.clamp(0.0, 100.0);
        self.send(Cmd::InputVol(v));
        if let Ok(mut g) = self.state.lock() {
            g.input_vol = v;
        }
    }

    /// Discord's own speaker volume, 0..=200.
    pub fn set_output_volume(&self, vol: f32) {
        let v = vol.clamp(0.0, 200.0);
        self.send(Cmd::OutputVol(v));
        if let Ok(mut g) = self.state.lock() {
            g.output_vol = v;
        }
    }

    /// Forgets the stored authorization and the app credentials; setup starts over.
    pub fn unlink(&self) {
        let _ = fs::remove_file(token_path());
        let _ = fs::remove_file(setup_path());
        self.reset_flag.store(true, Ordering::Relaxed);
        if let Ok(mut g) = self.state.lock() {
            g.rpc = RpcStatus::NeedsSetup;
            g.channel = None;
            g.users.clear();
        }
    }

    /// Opens the Discord developer portal and the credentials file.
    pub fn open_setup(&self) {
        let p = ensure_setup_file();
        let _ = std::process::Command::new("notepad.exe").arg(&p).spawn();
        let _ = std::process::Command::new("cmd")
            .args(["/c", "start", "", "https://discord.com/developers/applications"])
            .spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip_layout() {
        // 8-byte header: opcode + length, little endian.
        let mut buf = Vec::new();
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&2u32.to_le_bytes());
        buf.extend_from_slice(b"{}");
        assert_eq!(buf.len(), 10);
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
        println!("in call: {}", has_active_capture(&en, &pids));
        println!("pipe: {}", open_pipe().is_some());
        println!("creds: {}", load_creds().is_some());
        // Framing check: a made-up client id must be answered with a readable CLOSE/ERROR.
        if let Some(mut f) = open_pipe() {
            write_frame(&mut f, 0, "{\"v\":1,\"client_id\":\"123456789012345678\"}").unwrap();
            let r = read_frame(&mut f);
            println!("handshake reply: {r:?}");
        }
    }

    /// Live probe with the stored credentials/token: prints what Discord answers.
    /// `cargo test discord_rpc_live -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn discord_rpc_live() {
        let (id, _secret) = load_creds().expect("creds");
        let f = open_pipe().expect("pipe");
        let mut rpc = Rpc { f, nonce: 0, dead: false, speaking: Default::default(), subbed: String::new() };
        write_frame(&mut rpc.f, 0, &format!("{{\"v\":1,\"client_id\":\"{id}\"}}")).unwrap();
        loop {
            let (op, body) = read_frame(&mut rpc.f).unwrap();
            println!("hello: op {op} {}", &body[..body.len().min(160)]);
            if body.contains("READY") || op == 2 {
                break;
            }
        }
        let t = load_token().expect("token");
        println!("token expires_at {} now {}", t.expires_at, now_secs());
        println!("AUTH: {:?}", rpc.call("AUTHENTICATE", &format!("{{\"access_token\":\"{}\"}}", t.access)).map(|v| format!("{v:?}").chars().take(200).collect::<String>()));
        println!("VOICE: {:?}", rpc.call("GET_VOICE_SETTINGS", "{}").map(|v| format!("{v:?}").chars().take(300).collect::<String>()));
        println!("MUTE: {:?}", rpc.call("SET_VOICE_SETTINGS", "{\"mute\":true}").map(|v| format!("{v:?}").chars().take(120).collect::<String>()));
        println!("UNMUTE: {:?}", rpc.call("SET_VOICE_SETTINGS", "{\"mute\":false}").map(|v| format!("{v:?}").chars().take(120).collect::<String>()));
        println!("OUTVOL: {:?}", rpc.call("SET_VOICE_SETTINGS", "{\"output\":{\"volume\":100}}").map(|v| format!("{v:?}").chars().take(120).collect::<String>()));
        println!("CHANNEL: {:?}", rpc.call("GET_SELECTED_VOICE_CHANNEL", "{}").map(|v| format!("{v:?}").chars().take(600).collect::<String>()));
    }
}

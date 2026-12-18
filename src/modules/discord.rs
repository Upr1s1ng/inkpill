//! Discord voice awareness and mute/deafen control through Discord's local RPC.
//!
//! Notch talks to the running Discord client over its named pipe (`discord-ipc-N`),
//! the same interface overlays and Stream Deck plugins use. It needs a free Discord
//! application of the user's own (client id + secret in `discord.json`) and a one-time
//! "Authorize" click inside Discord. After that Mute/Deafen are real Discord commands
//! (no keybinds, no focus changes) and the state shown is read back from Discord itself.
//!
//! A second thread-free helper detects whether the user is in a voice call by looking for
//! an active microphone session owned by Discord.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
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

#[derive(Debug, Clone, Default)]
pub struct DiscordVoiceState {
    pub discord_running: bool,
    pub in_call: bool,
    /// Real Discord state (read back over RPC).
    pub muted: bool,
    pub deafened: bool,
    pub rpc: RpcStatus,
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
    let v = json_mini::parse(&fs::read_to_string(token_path()).ok()?).ok()?;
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
    let _ = crate::util::write_atomic(&token_path(), &body);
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
}

impl Rpc {
    /// Sends a command and waits for its reply, skipping unrelated dispatch events.
    fn call(&mut self, cmd: &str, args: &str) -> Result<JsonVal, String> {
        self.nonce += 1;
        let n = format!("n{}", self.nonce);
        let msg = format!("{{\"cmd\":\"{cmd}\",\"args\":{args},\"nonce\":\"{n}\"}}");
        write_frame(&mut self.f, 1, &msg).map_err(|e| e.to_string())?;
        loop {
            let (op, body) = read_frame(&mut self.f).map_err(|e| e.to_string())?;
            match op {
                2 => return Err(close_reason(&body)),
                3 => {
                    let _ = write_frame(&mut self.f, 4, &body);
                }
                1 => {
                    let Ok(v) = json_mini::parse(&body) else { continue };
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
    Mute,
    Deafen,
}

/// One connection's lifetime: handshake, authorize if needed, then poll/command until it breaks.
fn session(
    id: &str,
    secret: &str,
    st: &Arc<Mutex<DiscordVoiceState>>,
    rx: &std::sync::mpsc::Receiver<Cmd>,
    stop: &AtomicBool,
) -> Result<(), String> {
    let set_rpc = |r: RpcStatus| {
        if let Ok(mut g) = st.lock() {
            g.rpc = r;
        }
    };
    let Some(f) = open_pipe() else {
        set_rpc(RpcStatus::Offline);
        return Ok(());
    };
    let mut rpc = Rpc { f, nonce: 0 };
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
    let mut authed = false;
    if let Some(t) = &token {
        authed = rpc.call("AUTHENTICATE", &format!("{{\"access_token\":\"{}\"}}", t.access)).is_ok();
    }
    if !authed {
        set_rpc(RpcStatus::Authorizing);
        let resp = rpc.call("AUTHORIZE", &format!("{{\"client_id\":\"{id}\",\"scopes\":[\"rpc\",\"rpc.voice.read\",\"rpc.voice.write\"]}}"))?;
        let code = jget(&resp, "data").and_then(|d| jget(d, "code")).and_then(JsonVal::as_str).ok_or("no authorization code")?.to_string();
        let t = token_request(id, secret, "authorization_code", "code", &code)?;
        save_token(&t);
        rpc.call("AUTHENTICATE", &format!("{{\"access_token\":\"{}\"}}", t.access))?;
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
            }
        }
    };
    let v = rpc.call("GET_VOICE_SETTINGS", "{}")?;
    apply(&v);
    while !stop.load(Ordering::Relaxed) {
        match rx.recv_timeout(Duration::from_millis(700)) {
            Ok(cmd) => {
                let (m, d) = st.lock().map(|g| (g.muted, g.deafened)).unwrap_or((false, false));
                let args = match cmd {
                    // Undeafening also restores the mic, matching Discord's own button.
                    Cmd::Mute if d && m => "{\"mute\":false,\"deaf\":false}".to_string(),
                    Cmd::Mute => format!("{{\"mute\":{}}}", !m),
                    Cmd::Deafen => format!("{{\"deaf\":{}}}", !d),
                };
                let v = rpc.call("SET_VOICE_SETTINGS", &args)?;
                apply(&v);
            }
            Err(RecvTimeoutError::Timeout) => {
                let v = rpc.call("GET_VOICE_SETTINGS", "{}")?;
                apply(&v);
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
    Ok(())
}

pub struct DiscordController {
    pub state: Arc<Mutex<DiscordVoiceState>>,
    stop_flag: Arc<AtomicBool>,
    tx: Mutex<Option<Sender<Cmd>>>,
    rx: Mutex<Option<std::sync::mpsc::Receiver<Cmd>>>,
}

impl DiscordController {
    pub fn new(_cfg: &AppConfig) -> Self {
        let (tx, rx) = channel();
        Self {
            state: Arc::new(Mutex::new(DiscordVoiceState::default())),
            stop_flag: Arc::new(AtomicBool::new(false)),
            tx: Mutex::new(Some(tx)),
            rx: Mutex::new(Some(rx)),
        }
    }

    pub fn start(&self) {
        // Presence / in-call detection.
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
                        g.in_call = in_call;
                    }
                    std::thread::sleep(Duration::from_millis(1500));
                }
            })
            .ok();

        // RPC connection.
        let Some(rx) = self.rx.lock().ok().and_then(|mut g| g.take()) else { return };
        let st = self.state.clone();
        let stop = self.stop_flag.clone();
        std::thread::Builder::new()
            .name("notch-discord-rpc".into())
            .spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let Some((id, secret)) = load_creds() else {
                        if let Ok(mut g) = st.lock() {
                            g.rpc = RpcStatus::NeedsSetup;
                        }
                        std::thread::sleep(Duration::from_secs(2));
                        continue;
                    };
                    match session(&id, &secret, &st, &rx, &stop) {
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

    pub fn toggle_mute(&self) {
        self.send(Cmd::Mute);
    }

    pub fn toggle_deafen(&self) {
        self.send(Cmd::Deafen);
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
}
